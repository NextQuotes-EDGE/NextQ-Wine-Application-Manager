use crate::applications::ApplicationArchitecture;
use crate::{ManagerDb, ManagerError};
use rusqlite::params;
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
use uuid::Uuid;

const MAX_REGISTRY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DISCOVERY_ENTRIES: usize = 2_000;
const MAX_DISCOVERY_DEPTH: usize = 4;
const MAX_EXECUTABLE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const SCAN_TIME_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryReport {
    pub scanned_prefixes: usize,
    pub discovered: usize,
    pub needs_review: usize,
    pub marked_missing: usize,
    pub warnings: Vec<String>,
    pub completed_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalWineApplication {
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub architecture: ApplicationArchitecture,
    pub prefix_name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalWineDiscoveryReport {
    pub scanned_prefixes: usize,
    pub applications: Vec<ExternalWineApplication>,
    pub warnings: Vec<String>,
}

pub fn scan_flatpak_wine_applications(
    data_directory: &Path,
) -> Result<ExternalWineDiscoveryReport, ManagerError> {
    let mut report = ExternalWineDiscoveryReport {
        scanned_prefixes: 0,
        applications: Vec::new(),
        warnings: Vec::new(),
    };
    let metadata = match fs::symlink_metadata(data_directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(report),
        Err(error) => {
            return Err(ManagerError::InvalidInput(format!(
                "Cannot inspect the Flatpak Wine data directory: {error}"
            )));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() || !owned_file(&metadata) {
        return Err(ManagerError::InvalidInput(
            "The Flatpak Wine data directory must be a current-user-owned directory, not a symlink."
                .to_owned(),
        ));
    }
    let data_root = data_directory.canonicalize().map_err(|error| {
        ManagerError::InvalidInput(format!(
            "Cannot resolve the Flatpak Wine data directory: {error}"
        ))
    })?;
    let started = Instant::now();
    let entries = fs::read_dir(&data_root).map_err(|error| {
        ManagerError::InvalidInput(format!(
            "Cannot list the Flatpak Wine data directory: {error}"
        ))
    })?;
    let mut applications = BTreeMap::new();
    for entry in entries.take(128) {
        if started.elapsed() > SCAN_TIME_LIMIT {
            report
                .warnings
                .push("External Wine discovery stopped at its time limit.".to_owned());
            break;
        }
        let entry = entry.map_err(|error| {
            ManagerError::InvalidInput(format!(
                "Cannot inspect a Flatpak Wine data entry: {error}"
            ))
        })?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("wine-")
            || name.len() <= 5
            || name.len() > 128
            || !name[5..]
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        {
            continue;
        }
        let prefix_path = entry.path();
        let metadata = match fs::symlink_metadata(&prefix_path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                report
                    .warnings
                    .push(format!("Could not inspect external prefix {name}; it was skipped."));
                continue;
            }
        };
        if !owned_file(&metadata) {
            report.warnings.push(format!(
                "External prefix {name} is not owned by the current user; it was skipped."
            ));
            continue;
        }
        let prefix_root = match prefix_path.canonicalize() {
            Ok(path) if path.starts_with(&data_root) => path,
            _ => {
                report.warnings.push(format!(
                    "External prefix {name} resolves outside Flatpak Wine data; it was skipped."
                ));
                continue;
            }
        };
        let system_registry = match read_registry(&prefix_root.join("system.reg")) {
            Ok(registry) => registry,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                report.warnings.push(format!(
                    "External prefix {name}/system.reg could not be read."
                ));
                continue;
            }
        };
        let Some(architecture) = registry_architecture(&system_registry) else {
            report.warnings.push(format!(
                "External prefix {name} has no supported Wine architecture marker."
            ));
            continue;
        };
        report.scanned_prefixes += 1;

        for registry_name in ["system.reg", "user.reg", "userdef.reg"] {
            if started.elapsed() > SCAN_TIME_LIMIT {
                report
                    .warnings
                    .push("External Wine discovery stopped at its time limit.".to_owned());
                break;
            }
            let registry = if registry_name == "system.reg" {
                system_registry.clone()
            } else {
                match read_registry(&prefix_root.join(registry_name)) {
                    Ok(registry) => registry,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(_) => {
                        report.warnings.push(format!(
                            "External prefix {name}/{registry_name} could not be read."
                        ));
                        continue;
                    }
                }
            };
            let parsed = parse_uninstall_registry(
                &prefix_root,
                &prefix_root,
                &name,
                architecture,
                &registry,
                started,
            );
            if !parsed.complete {
                report.warnings.push(format!(
                    "External prefix {name}/{registry_name} reached a discovery bound."
                ));
            }
            for candidate in parsed.candidates {
                applications
                    .entry(candidate.identity_key.clone())
                    .or_insert_with(|| ExternalWineApplication {
                        id: candidate.identity_key,
                        name: candidate.name,
                        publisher: candidate.publisher,
                        version: candidate.version,
                        architecture: candidate.architecture,
                        prefix_name: name.clone(),
                    });
            }
        }
    }
    report.applications = applications.into_values().collect();
    Ok(report)
}

fn read_registry(path: &Path) -> std::io::Result<String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || !owned_file(&metadata) || metadata.len() > MAX_REGISTRY_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "registry file failed ownership, type, or size validation",
        ));
    }
    let mut content = String::with_capacity(metadata.len() as usize);
    file.take(MAX_REGISTRY_BYTES + 1).read_to_string(&mut content)?;
    if content.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "registry file grew beyond the scan limit",
        ));
    }
    Ok(content)
}

#[derive(Debug, Clone)]
struct Candidate {
    identity_key: String,
    name: String,
    description: Option<String>,
    publisher: Option<String>,
    version: Option<String>,
    architecture: ApplicationArchitecture,
    source: &'static str,
    prefix_id: Option<String>,
    executable_relpath: String,
    installation_type: &'static str,
    state: &'static str,
}

#[derive(Debug, Default)]
struct RegistryRecord {
    key: String,
    values: BTreeMap<String, String>,
}

struct RegistryParse {
    candidates: Vec<Candidate>,
    complete: bool,
}

impl ManagerDb {
    pub fn discover_runtime_applications(
        &mut self,
        data_root: &Path,
    ) -> Result<DiscoveryReport, ManagerError> {
        let started = Instant::now();
        let mut report = DiscoveryReport {
            scanned_prefixes: 0,
            discovered: 0,
            needs_review: 0,
            marked_missing: 0,
            warnings: Vec::new(),
            completed_at: String::new(),
        };

        let root_meta = match fs::symlink_metadata(data_root) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                report.warnings.push("The parrot-wine32 data directory does not exist yet.".to_owned());
                report.completed_at = now_timestamp();
                return Ok(report);
            }
            Err(error) => {
                return Err(ManagerError::InvalidInput(format!(
                    "Cannot inspect the parrot-wine32 data directory: {error}"
                )));
            }
        };
        if root_meta.file_type().is_symlink() || !root_meta.is_dir() || !owned_private(&root_meta) {
            return Err(ManagerError::InvalidInput(
                "The parrot-wine32 data directory must be a current-user-owned private directory, not a symlink."
                    .to_owned(),
            ));
        }
        let root = data_root.canonicalize().map_err(|error| {
            ManagerError::InvalidInput(format!("Cannot resolve runtime data directory: {error}"))
        })?;
        let mut scan_targets = vec![
            (
                "prefix32".to_owned(),
                root.join("prefix32"),
                "win32".to_owned(),
                "prefix32".to_owned(),
            ),
            (
                "prefix64".to_owned(),
                root.join("prefix64"),
                "win64".to_owned(),
                "prefix64".to_owned(),
            ),
        ];
        {
            let mut statement = self.connection.prepare(
                "SELECT id, relative_path, architecture FROM prefixes
                 WHERE kind = 'managed' AND state = 'ready'",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (id, relative_path, architecture) = row?;
                if Uuid::parse_str(&id).is_ok()
                    && relative_path == format!("managed-prefixes/{id}")
                    && matches!(architecture.as_str(), "win32" | "win64")
                {
                    scan_targets.push((
                        id.clone(),
                        root.join(relative_path),
                        architecture,
                        format!("managed prefix {id}"),
                    ));
                }
            }
        }
        let mut candidates = Vec::new();
        let mut scanned_prefix_ids = Vec::new();
        let mut complete_prefix_ids = Vec::new();
        let mut apps_scanned = false;

        for (prefix_id, prefix_path, expected_arch, prefix_label) in scan_targets {
            if started.elapsed() > SCAN_TIME_LIMIT {
                report.warnings.push("Discovery stopped at its time limit.".to_owned());
                break;
            }
            let meta = match fs::symlink_metadata(&prefix_path) {
                Ok(meta) => meta,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => {
                    report.warnings.push(format!("Could not inspect {prefix_label}; it was skipped."));
                    continue;
                }
            };
            if meta.file_type().is_symlink() || !meta.is_dir() || !owned_private(&meta) {
                report.warnings.push(format!(
                    "{prefix_label} is not a current-user-owned private directory; it was skipped."
                ));
                continue;
            }
            let prefix_root = match prefix_path.canonicalize() {
                Ok(path) if path.starts_with(&root) => path,
                _ => {
                    report.warnings.push(format!("{prefix_label} resolves outside the runtime data root."));
                    continue;
                }
            };
            let registry_path = prefix_root.join("system.reg");
            let mut registry_header = match read_registry(&registry_path) {
                Ok(text) => Some(text),
                Err(_) => {
                    report.warnings.push(format!("{prefix_label}/system.reg could not be read."));
                    continue;
                }
            };
            if registry_header.as_deref().and_then(registry_architecture)
                != Some(expected_arch.as_str())
            {
                report.warnings.push(format!(
                    "{prefix_label} does not have the expected {expected_arch} registry architecture."
                ));
                continue;
            }

            scanned_prefix_ids.push(prefix_id.clone());
            report.scanned_prefixes += 1;
            let mut prefix_complete = true;
            let mut scanned_registry = false;
            for registry_name in ["system.reg", "user.reg", "userdef.reg"] {
                let text = if registry_name == "system.reg" {
                    registry_header.take().ok_or_else(|| {
                        ManagerError::InvalidInput(
                            "Validated prefix registry content was unexpectedly unavailable."
                                .to_owned(),
                        )
                    })?
                } else {
                    let path = prefix_root.join(registry_name);
                    match read_registry(&path) {
                        Ok(text) => text,
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                        Err(_) => {
                            prefix_complete = false;
                            report.warnings.push(format!(
                                "{prefix_label}/{registry_name} is unsafe or could not be read."
                            ));
                            continue;
                        }
                    }
                };
                scanned_registry = true;
                let parsed = parse_uninstall_registry(
                    &root,
                    &prefix_root,
                    &prefix_id,
                    &expected_arch,
                    &text,
                    started,
                );
                candidates.extend(parsed.candidates);
                if !parsed.complete {
                    prefix_complete = false;
                    report.warnings.push(format!(
                        "{prefix_label}/{registry_name} reached a discovery bound."
                    ));
                }
            }
            let warning_count = report.warnings.len();
            candidates.extend(scan_start_menu(
                &root,
                &prefix_root,
                &prefix_id,
                &expected_arch,
                started,
                &mut report.warnings,
            ));
            if report.warnings.len() != warning_count {
                prefix_complete = false;
            }
            if prefix_complete && scanned_registry && started.elapsed() <= SCAN_TIME_LIMIT {
                complete_prefix_ids.push(prefix_id);
            }
        }

        let apps_root = root.join("apps");
        match fs::symlink_metadata(&apps_root) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() && owned_private(&meta) => {
                match apps_root.canonicalize() {
                    Ok(canonical) if canonical.starts_with(&root) => {
                        let mut count = 0usize;
                        scan_managed_apps(
                            &root,
                            &canonical,
                            &canonical,
                            0,
                            started,
                            &mut count,
                            &mut candidates,
                            &mut report.warnings,
                        );
                        apps_scanned = started.elapsed() <= SCAN_TIME_LIMIT;
                    }
                    _ => report.warnings.push("The managed apps directory resolves outside the runtime data root.".to_owned()),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => report.warnings.push("The managed apps directory is unsafe and was skipped.".to_owned()),
        }

        let transaction = self.connection.transaction()?;
        let timestamp: String = transaction.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
            [],
            |row| row.get(0),
        )?;
        for (prefix_id, arch) in [("prefix32", "win32"), ("prefix64", "win64")] {
            if scanned_prefix_ids.iter().any(|scanned| scanned == prefix_id) {
                transaction.execute(
                    "INSERT INTO prefixes
                        (id, relative_path, architecture, wine_version, owner_uid, state)
                     VALUES (?1, ?2, ?3, 'unknown', ?4, 'ready')
                     ON CONFLICT(id) DO UPDATE SET
                        relative_path = excluded.relative_path,
                        architecture = excluded.architecture,
                        owner_uid = excluded.owner_uid,
                        state = 'ready',
                        updated_at = excluded.updated_at",
                    params![prefix_id, prefix_id, arch, effective_uid()],
                )?;
            }
        }
        for candidate in &candidates {
            if candidate.source == "managed-apps" {
                transaction.execute(
                    "UPDATE applications
                     SET identity_key = ?1
                     WHERE discovery_source = 'user'
                       AND identity_key LIKE 'legacy:%'
                       AND executable_relpath = ?2
                       AND deleted_at IS NULL
                       AND NOT EXISTS (
                           SELECT 1 FROM applications
                           WHERE identity_key = ?1 AND id != applications.id
                       )",
                    params![candidate.identity_key, candidate.executable_relpath],
                )?;
            }
            let installation_status = if candidate.state == "needs-review" {
                "registered"
            } else {
                "installed"
            };
            transaction.execute(
                "INSERT INTO applications (
                    id, name, description, publisher, version, architecture,
                    installation_type, provenance, discovery_source, discovery_state, prefix_id,
                    identity_key, executable_relpath, installation_status,
                    compatibility_status, first_seen_at, last_seen_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'user', ?8, ?9, ?10, ?11, ?12,
                           ?13, 'unknown', ?14, ?14)
                 ON CONFLICT(identity_key) DO UPDATE SET
                    discovery_state = CASE
                        WHEN applications.discovery_source = 'user'
                             OR json_extract(applications.user_overrides_json, '$.approved') = 1
                        THEN applications.discovery_state
                        ELSE excluded.discovery_state
                    END,
                    name = CASE
                        WHEN applications.discovery_source = 'user'
                             OR json_extract(applications.user_overrides_json, '$.name') IS NOT NULL
                        THEN applications.name ELSE excluded.name END,
                    description = CASE
                        WHEN applications.discovery_source = 'user'
                             OR json_extract(applications.user_overrides_json, '$.description') IS NOT NULL
                        THEN applications.description ELSE excluded.description END,
                    publisher = CASE
                        WHEN applications.discovery_source = 'user'
                             OR json_extract(applications.user_overrides_json, '$.publisher') IS NOT NULL
                        THEN applications.publisher ELSE excluded.publisher END,
                    version = CASE
                        WHEN applications.discovery_source = 'user'
                             OR json_extract(applications.user_overrides_json, '$.version') IS NOT NULL
                        THEN applications.version ELSE excluded.version END,
                    architecture = CASE
                        WHEN applications.architecture = 'unknown' THEN excluded.architecture
                        ELSE applications.architecture END,
                    executable_relpath = CASE
                        WHEN applications.executable_relpath = '' THEN excluded.executable_relpath
                        ELSE applications.executable_relpath END,
                    last_seen_at = excluded.last_seen_at,
                    updated_at = excluded.updated_at",
                params![
                    Uuid::new_v4().to_string(),
                    candidate.name,
                    candidate.description,
                    candidate.publisher,
                    candidate.version,
                    candidate.architecture.as_str(),
                    candidate.installation_type,
                    candidate.source,
                    candidate.state,
                    candidate.prefix_id,
                    candidate.identity_key,
                    candidate.executable_relpath,
                    installation_status,
                    timestamp
                ],
            )?;
        }

        let mut missing = 0usize;
        for prefix_id in &complete_prefix_ids {
            let identities = candidates
                .iter()
                .filter(|candidate| candidate.prefix_id.as_deref() == Some(prefix_id))
                .map(|candidate| candidate.identity_key.as_str())
                .collect::<Vec<_>>();
            let identities = serde_json::to_string(&identities)?;
            missing += transaction.execute(
                "UPDATE applications SET discovery_state = 'missing',
                    updated_at = ?2
                 WHERE prefix_id = ?1 AND discovery_source IN ('prefix-registry', 'start-menu')
                   AND discovery_state != 'missing' AND deleted_at IS NULL
                   AND identity_key NOT IN (SELECT value FROM json_each(?3))",
                params![prefix_id, timestamp, identities],
            )?;
        }
        if apps_scanned && report.warnings.is_empty() {
            let identities = candidates
                .iter()
                .filter(|candidate| candidate.source == "managed-apps")
                .map(|candidate| candidate.identity_key.as_str())
                .collect::<Vec<_>>();
            let identities = serde_json::to_string(&identities)?;
            missing += transaction.execute(
                "UPDATE applications SET discovery_state = 'missing', updated_at = ?1
                 WHERE prefix_id IS NULL AND discovery_source = 'managed-apps'
                   AND discovery_state != 'missing' AND deleted_at IS NULL
                   AND identity_key NOT IN (SELECT value FROM json_each(?2))",
                params![timestamp, identities],
            )?;
        }
        let identities = candidates
            .iter()
            .map(|candidate| candidate.identity_key.as_str())
            .collect::<Vec<_>>();
        let identities = serde_json::to_string(&identities)?;
        let (discovered, needs_review): (i64, i64) = transaction.query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN discovery_state = 'registered' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN discovery_state = 'needs-review' THEN 1 ELSE 0 END), 0)
             FROM applications
             WHERE deleted_at IS NULL
               AND identity_key IN (SELECT value FROM json_each(?1))",
            [&identities],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        transaction.commit()?;

        report.discovered = discovered as usize;
        report.needs_review = needs_review as usize;
        report.marked_missing = missing;
        report.completed_at = timestamp;
        Ok(report)
    }
}

fn parse_uninstall_registry(
    root: &Path,
    prefix_root: &Path,
    prefix_id: &str,
    expected_arch: &str,
    content: &str,
    started: Instant,
) -> RegistryParse {
    let mut records = Vec::new();
    let mut current = RegistryRecord::default();
    let mut complete = true;
    for (line_index, line) in content.lines().enumerate() {
        if line_index >= 500_000
            || (line_index % 256 == 0 && started.elapsed() > SCAN_TIME_LIMIT)
        {
            complete = false;
            break;
        }
        if line.len() > 16 * 1024 {
            complete = false;
            current = RegistryRecord::default();
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            push_registry_record(
                root,
                prefix_root,
                prefix_id,
                expected_arch,
                &mut current,
                &mut records,
            );
            current = RegistryRecord::default();
            if let Some(end) = trimmed.find(']') {
                let key = normalize_registry_key(&trimmed[1..end]);
                if let Some(suffix) = is_uninstall_key(&key) {
                    current.key = suffix.to_owned();
                }
            }
            if records.len() >= MAX_DISCOVERY_ENTRIES {
                complete = false;
                break;
            }
        } else if !current.key.is_empty() {
            if let Some((key, value)) = parse_registry_string_value(trimmed) {
                let normalized = key.to_ascii_lowercase();
                if matches!(
                    normalized.as_str(),
                    "displayname" | "displayversion" | "publisher" | "displayicon"
                ) {
                    current.values.insert(normalized, value);
                }
            }
        }
    }
    if records.len() < MAX_DISCOVERY_ENTRIES {
        push_registry_record(
            root,
            prefix_root,
            prefix_id,
            expected_arch,
            &mut current,
            &mut records,
        );
    }
    RegistryParse {
        candidates: records,
        complete,
    }
}

fn push_registry_record(
    root: &Path,
    prefix_root: &Path,
    prefix_id: &str,
    expected_arch: &str,
    record: &mut RegistryRecord,
    records: &mut Vec<Candidate>,
) {
    if record.key.is_empty() {
        return;
    }
    let display_name = record.values.get("displayname").cloned();
    let executable = record
        .values
        .get("displayicon")
        .and_then(|icon| display_icon_path(icon))
        .and_then(|windows_path| resolve_prefix_executable(prefix_root, &windows_path));
    let executable_relpath = executable
        .as_ref()
        .and_then(|path| path.strip_prefix(root).ok())
        .and_then(|path| path.strip_prefix(prefix_root.strip_prefix(root).ok()? ).ok())
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default();
    let name = display_name
        .as_deref()
        .filter(|name| !name.trim().is_empty() && name.len() <= 128)
        .map(|name| name.trim().to_owned());
    if name.is_none() && executable.is_none() {
        return;
    }
    let state = if name.is_some() && executable.is_some() {
        "registered"
    } else {
        "needs-review"
    };
    let stable_key = record.key.to_ascii_lowercase();
    records.push(Candidate {
        identity_key: format!("{prefix_id}:registry:{stable_key}"),
        name: name.unwrap_or_else(|| "Unidentified application".to_owned()),
        description: None,
        publisher: bounded_value(record.values.get("publisher"), 256),
        version: bounded_value(record.values.get("displayversion"), 128),
        architecture: architecture_from_pe(executable.as_ref()).unwrap_or_else(|| match expected_arch {
            "win32" => ApplicationArchitecture::Win32,
            "win64" => ApplicationArchitecture::Win64,
            _ => ApplicationArchitecture::Unknown,
        }),
        source: "prefix-registry",
        prefix_id: Some(prefix_id.to_owned()),
        executable_relpath,
        installation_type: "existing",
        state,
    });
}

fn bounded_value(value: Option<&String>, max_bytes: usize) -> Option<String> {
    value
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= max_bytes)
        .map(str::to_owned)
}

fn normalize_registry_key(value: &str) -> String {
    value.replace("\\\\", "\\")
}

fn is_uninstall_key(key: &str) -> Option<&str> {
    let normalized = key.to_ascii_lowercase();
    let prefix = "software\\microsoft\\windows\\currentversion\\uninstall\\";
    if normalized.starts_with(prefix) && normalized.len() > prefix.len() {
        Some(&key[prefix.len()..])
    } else {
        None
    }
}

fn parse_registry_string_value(line: &str) -> Option<(String, String)> {
    let equals = line.find('=')?;
    let key = line[..equals].trim().trim_matches('"');
    let value = line[equals + 1..].trim();
    if key.is_empty() || !value.starts_with('"') {
        return None;
    }
    Some((key.to_owned(), decode_registry_string(value)?))
}

fn decode_registry_string(value: &str) -> Option<String> {
    let mut chars = value.strip_prefix('"')?.chars();
    let mut decoded = String::new();
    let mut escaped = false;
    for ch in chars.by_ref() {
        if escaped {
            match ch {
                '\\' => decoded.push('\\'),
                '"' => decoded.push('"'),
                'n' => decoded.push('\n'),
                'r' => decoded.push('\r'),
                other => {
                    decoded.push('\\');
                    decoded.push(other);
                }
            }
            escaped = false;
        } else {
            match ch {
                '\\' => escaped = true,
                '"' => return Some(decoded),
                value if value.is_control() => return None,
                value => decoded.push(value),
            }
        }
        if decoded.len() > 4096 {
            return None;
        }
    }
    None
}

fn display_icon_path(value: &str) -> Option<String> {
    let unquoted = value.trim().trim_matches('"');
    let path = if let Some((path, suffix)) = unquoted.rsplit_once(',') {
        if suffix.trim().parse::<i32>().is_ok() {
            path
        } else {
            unquoted
        }
    } else {
        unquoted
    };
    if path.to_ascii_lowercase().ends_with(".exe") {
        Some(path.to_owned())
    } else {
        None
    }
}

fn resolve_prefix_executable(prefix_root: &Path, windows_path: &str) -> Option<PathBuf> {
    let normalized = windows_path.replace('/', "\\");
    let tail = normalized.strip_prefix("C:\\").or_else(|| normalized.strip_prefix("c:\\"))?;
    let mut path = prefix_root.join("drive_c");
    for component in tail.split('\\') {
        if component.is_empty() || component == "." || component == ".." || component.contains(':') {
            return None;
        }
        path.push(component);
    }
    let mut current = prefix_root.join("drive_c");
    for component in tail.split('\\') {
        if component.is_empty() || component == "." || component == ".." || component.contains(':') {
            return None;
        }
        current.push(component);
        if fs::symlink_metadata(&current).ok()?.file_type().is_symlink() {
            return None;
        }
    }
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_EXECUTABLE_BYTES {
        return None;
    }
    let canonical = path.canonicalize().ok()?;
    let drive_c = prefix_root.join("drive_c").canonicalize().ok()?;
    canonical.starts_with(drive_c).then_some(canonical)
}

fn scan_start_menu(
    root: &Path,
    prefix_root: &Path,
    prefix_id: &str,
    architecture: &str,
    started: Instant,
    warnings: &mut Vec<String>,
) -> Vec<Candidate> {
    let users = prefix_root.join("drive_c/users");
    let mut candidates = Vec::new();
    let mut dirs = Vec::new();
    match fs::symlink_metadata(&users) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() && owned_file(&meta) => {
            match fs::read_dir(&users) {
                Ok(entries) => {
                    for item in entries.take(64) {
                        let Ok(entry) = item else {
                            warnings.push("A prefix user directory could not be inspected.".to_owned());
                            continue;
                        };
                        let path = entry.path();
                        if entry.file_type().is_ok_and(|kind| kind.is_dir() && !kind.is_symlink()) {
                            dirs.push(path.join("Start Menu/Programs"));
                            dirs.push(path.join("Desktop"));
                        }
                    }
                }
                Err(_) => warnings.push("The prefix user directory could not be read.".to_owned()),
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        _ => warnings.push("The prefix user directory is unsafe and was skipped.".to_owned()),
    }
    dirs.push(prefix_root.join("drive_c/ProgramData/Microsoft/Windows/Start Menu/Programs"));
    let mut visited = 0usize;
    for directory in dirs {
        scan_shortcuts(
            root,
            prefix_root,
            prefix_id,
            architecture,
            &directory,
            0,
            started,
            &mut visited,
            &mut candidates,
            warnings,
        );
    }
    candidates
}

fn scan_shortcuts(
    root: &Path,
    prefix_root: &Path,
    prefix_id: &str,
    architecture: &str,
    directory: &Path,
    depth: usize,
    started: Instant,
    visited: &mut usize,
    candidates: &mut Vec<Candidate>,
    warnings: &mut Vec<String>,
) {
    if depth > MAX_DISCOVERY_DEPTH {
        warnings.push("The Start Menu scan reached the configured depth limit.".to_owned());
        return;
    }
    if *visited >= MAX_DISCOVERY_ENTRIES {
        warnings.push("The Start Menu scan reached the configured entry limit.".to_owned());
        return;
    }
    if started.elapsed() > SCAN_TIME_LIMIT {
        warnings.push("The Start Menu scan reached the configured time limit.".to_owned());
        return;
    }
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        _ => {
            warnings.push("A Start Menu directory is unsafe and was skipped.".to_owned());
            return;
        }
    };
    if !owned_file(&metadata) {
        warnings.push("A Start Menu directory is not owned by the current user.".to_owned());
        return;
    }
    let canonical = match directory.canonicalize() {
        Ok(path) if path.starts_with(prefix_root) && path.starts_with(root) => path,
        _ => {
            warnings.push("A Start Menu directory resolves outside the prefix.".to_owned());
            return;
        }
    };
    let entries = match fs::read_dir(&canonical) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(_) => {
            warnings.push("A Start Menu directory could not be read.".to_owned());
            return;
        }
    };
    for item in entries {
        let entry = match item {
            Ok(entry) => entry,
            Err(_) => {
                warnings.push("A Start Menu entry could not be inspected.".to_owned());
                continue;
            }
        };
        *visited += 1;
        if *visited >= MAX_DISCOVERY_ENTRIES || started.elapsed() > SCAN_TIME_LIMIT {
            warnings.push("A Start Menu scan reached the configured bounds.".to_owned());
            return;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            scan_shortcuts(
                root,
                prefix_root,
                prefix_id,
                architecture,
                &path,
                depth + 1,
                started,
                visited,
                candidates,
                warnings,
            );
            continue;
        }
        if !kind.is_file()
            || path.extension().is_none_or(|extension| !extension.eq_ignore_ascii_case("lnk"))
        {
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if !canonical.starts_with(prefix_root) || !canonical.starts_with(root) {
            continue;
        }
        let Some(relative) = canonical.strip_prefix(prefix_root).ok() else {
            continue;
        };
        match fs::symlink_metadata(&path) {
            Ok(meta) if owned_file(&meta) && meta.len() <= 16 * 1024 * 1024 => {}
            _ => continue,
        }
        let display_name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.trim().is_empty() && stem.len() <= 128)
            .unwrap_or("Unidentified shortcut")
            .to_owned();
        let normalized = relative.to_string_lossy().replace('\\', "/");
        candidates.push(Candidate {
            identity_key: format!("{prefix_id}:shortcut:{}", normalized.to_ascii_lowercase()),
            name: display_name,
            description: Some("Shortcut target could not be safely resolved; review required.".to_owned()),
            publisher: None,
            version: None,
            architecture: match architecture {
                "win32" => ApplicationArchitecture::Win32,
                "win64" => ApplicationArchitecture::Win64,
                _ => ApplicationArchitecture::Unknown,
            },
            source: "start-menu",
            prefix_id: Some(prefix_id.to_owned()),
            executable_relpath: String::new(),
            installation_type: "existing",
            state: "needs-review",
        });
    }
}

fn scan_managed_apps(
    root: &Path,
    apps_root: &Path,
    directory: &Path,
    depth: usize,
    started: Instant,
    visited: &mut usize,
    candidates: &mut Vec<Candidate>,
    warnings: &mut Vec<String>,
) {
    if depth > MAX_DISCOVERY_DEPTH {
        warnings.push("The managed-app scan reached the configured depth limit.".to_owned());
        return;
    }
    if *visited >= MAX_DISCOVERY_ENTRIES {
        warnings.push("The managed-app scan reached the configured entry limit.".to_owned());
        return;
    }
    if started.elapsed() > SCAN_TIME_LIMIT {
        warnings.push("The managed-app scan reached the configured time limit.".to_owned());
        return;
    }
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
        Ok(_) => {
            warnings.push("A managed-app path is not a regular directory; missing state was not changed.".to_owned());
            return;
        }
        Err(_) => {
            warnings.push("A managed-app directory is unsafe or unavailable; missing state was not changed.".to_owned());
            return;
        }
    };
    if !owned_file(&metadata) {
        warnings.push("A managed-app directory is not owned by the current user; missing state was not changed.".to_owned());
        return;
    }
    let canonical = match directory.canonicalize() {
        Ok(path) if path.starts_with(apps_root) && path.starts_with(root) => path,
        _ => {
            warnings.push("A managed-app directory resolves outside managed storage; missing state was not changed.".to_owned());
            return;
        }
    };
    let entries = match fs::read_dir(&canonical) {
        Ok(entries) => entries,
        Err(_) => {
            warnings.push("A managed-app directory could not be read; missing state was not changed.".to_owned());
            return;
        }
    };
    for item in entries {
        let entry = match item {
            Ok(entry) => entry,
            Err(_) => {
                warnings.push("A managed-app entry could not be inspected; missing state was not changed.".to_owned());
                continue;
            }
        };
        *visited += 1;
        if *visited >= MAX_DISCOVERY_ENTRIES || started.elapsed() > SCAN_TIME_LIMIT {
            warnings.push("The managed-app scan reached the configured bounds.".to_owned());
            return;
        }
        let path = entry.path();
        if depth == 0 && entry.file_name().to_str() == Some(".installers") {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            scan_managed_apps(
                root,
                apps_root,
                &path,
                depth + 1,
                started,
                visited,
                candidates,
                warnings,
            );
            continue;
        }
        if !kind.is_file()
            || path.extension().is_none_or(|extension| !extension.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !owned_file(&meta) || meta.len() == 0 || meta.len() > MAX_EXECUTABLE_BYTES {
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if !canonical.starts_with(apps_root) || !canonical.starts_with(root) {
            continue;
        }
        let Some(relative) = canonical.strip_prefix(apps_root).ok() else {
            continue;
        };
        let normalized = relative.to_string_lossy().replace('\\', "/");
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.trim().is_empty() && stem.len() <= 128)
            .unwrap_or("Unidentified executable")
            .to_owned();
        let architecture = architecture_from_pe(Some(&canonical)).unwrap_or(ApplicationArchitecture::Unknown);
        candidates.push(Candidate {
            identity_key: format!("apps:{}", normalized.to_ascii_lowercase()),
            name,
            description: Some("Executable discovered in managed storage; installation type needs review.".to_owned()),
            publisher: None,
            version: None,
            architecture,
            source: "managed-apps",
            prefix_id: None,
            executable_relpath: format!("apps/{normalized}"),
            installation_type: "portable",
            state: "needs-review",
        });
    }
}

fn architecture_from_pe(path: Option<&PathBuf>) -> Option<ApplicationArchitecture> {
    let path = path?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = options.open(path).ok()?;
    if !owned_file(&file.metadata().ok()?) {
        return None;
    }
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos).ok()?;
    if &dos[..2] != b"MZ" {
        return None;
    }
    let offset = u32::from_le_bytes(dos[0x3c..0x40].try_into().ok()?) as u64;
    if offset > 1024 * 1024 {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut header = [0u8; 6];
    file.read_exact(&mut header).ok()?;
    if &header[..4] != b"PE\0\0" {
        return None;
    }
    match u16::from_le_bytes([header[4], header[5]]) {
        0x014c => Some(ApplicationArchitecture::Win32),
        0x8664 => Some(ApplicationArchitecture::Win64),
        _ => None,
    }
}

fn registry_architecture(registry: &str) -> Option<&'static str> {
    registry
        .lines()
        .take(8)
        .find_map(|line| match line.trim() {
            "#arch=win32" => Some("win32"),
            "#arch=win64" => Some("win64"),
            _ => None,
        })
}

fn owned_private(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        metadata.uid() == effective_uid() && metadata.permissions().mode() & 0o777 == 0o700
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

fn owned_file(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.uid() == effective_uid()
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

fn effective_uid() -> u32 {
    #[cfg(unix)]
    {
        unsafe { libc::geteuid() }
    }
    #[cfg(not(unix))]
    {
        0
    }
}

fn now_timestamp() -> String {
    let since_epoch = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let days = (since_epoch.as_secs() / 86_400) as i64;
    let seconds = since_epoch.as_secs() % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era
        - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        seconds / 3_600,
        (seconds % 3_600) / 60,
        seconds % 60,
        since_epoch.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::applications::{InstallationType, NewApplication};
    use rusqlite::Connection;
    use std::os::unix::fs::PermissionsExt;
    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "nextq-discovery-test-{}-{}",
                std::process::id(),
                Uuid::new_v4()
            ));
            private_dir(&path);
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn database() -> ManagerDb {
        ManagerDb::from_connection(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn private_dir(path: &Path) {
        fs::create_dir_all(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn write_prefix(root: &Path, prefix_name: &str, architecture: &str) -> PathBuf {
        let prefix = root.join(prefix_name);
        private_dir(&prefix);
        let header = format!("WINE REGISTRY Version 2\n#arch={architecture}\n");
        fs::write(prefix.join("system.reg"), &header).unwrap();
        fs::write(prefix.join("user.reg"), header).unwrap();
        prefix
    }

    fn reg_section(name: &str, path: &str) -> String {
        format!(
            "[Software\\\\Microsoft\\\\Windows\\\\CurrentVersion\\\\Uninstall\\\\{name}] 1\n\
             \"DisplayName\"=\"{name}\"\n\
             \"DisplayVersion\"=\"1.0\"\n\
             \"Publisher\"=\"Example\"\n\
             \"DisplayIcon\"=\"{path}\"\n"
        )
    }

    #[test]
    fn scans_flatpak_wine_prefixes_read_only_and_discovers_registered_apps() {
        let temp = TestDirectory::new();
        let data_directory = temp.path().join("flatpak-data");
        fs::create_dir(&data_directory).unwrap();
        let prefix = write_prefix(&data_directory, "wine-test", "win64");
        let registration = reg_section(
            "Example Trader",
            "C:\\\\Program Files\\\\Example\\\\terminal.ico",
        );
        fs::write(
            prefix.join("system.reg"),
            format!("WINE REGISTRY Version 2\n#arch=win64\n{registration}"),
        )
        .unwrap();
        let before = fs::read(prefix.join("system.reg")).unwrap();

        let report = scan_flatpak_wine_applications(&data_directory).unwrap();

        assert_eq!(report.scanned_prefixes, 1);
        assert!(report.warnings.is_empty());
        assert_eq!(report.applications.len(), 1);
        assert_eq!(report.applications[0].name, "Example Trader");
        assert_eq!(report.applications[0].prefix_name, "wine-test");
        assert_eq!(report.applications[0].architecture, ApplicationArchitecture::Win64);
        assert_eq!(fs::read(prefix.join("system.reg")).unwrap(), before);
    }

    #[test]
    fn flatpak_wine_discovery_skips_symlinked_prefixes() {
        let temp = TestDirectory::new();
        let data_directory = temp.path().join("flatpak-data");
        fs::create_dir(&data_directory).unwrap();
        let outside = write_prefix(temp.path(), "wine-outside", "win64");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, data_directory.join("wine-linked")).unwrap();

        let report = scan_flatpak_wine_applications(&data_directory).unwrap();

        assert_eq!(report.scanned_prefixes, 0);
        assert!(report.applications.is_empty());
    }

    #[test]
    fn parses_installed_program_registry_entries_without_executing_them() {
        let temp = TestDirectory::new();
        let root = temp.path();
        let prefix = write_prefix(root, "prefix64", "win64");
        let exe = prefix.join("drive_c/Program Files/Example/example.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"MZ").unwrap();
        let content = format!(
            "WINE REGISTRY Version 2\n#arch=win64\n{}",
            reg_section(
                "Example App",
                "C:\\\\Program Files\\\\Example\\\\example.exe,0"
            )
        );
        let parsed = parse_uninstall_registry(
            root,
            &prefix,
            "prefix64",
            "win64",
            &content,
            Instant::now(),
        );
        assert_eq!(parsed.candidates.len(), 1);
        assert_eq!(parsed.candidates[0].name, "Example App");
        assert_eq!(
            parsed.candidates[0].executable_relpath,
            "drive_c/Program Files/Example/example.exe"
        );
        assert_eq!(parsed.candidates[0].state, "registered");
        assert!(parsed.complete);
    }

    #[test]
    fn malformed_and_out_of_prefix_registry_paths_need_review_without_launch_targets() {
        let temp = TestDirectory::new();
        let root = temp.path();
        let prefix = write_prefix(root, "prefix32", "win32");
        let content = format!(
            "WINE REGISTRY Version 2\n#arch=win32\n{}",
            reg_section("Needs Review", "C:\\\\..\\\\outside.exe")
        );
        let parsed = parse_uninstall_registry(
            root,
            &prefix,
            "prefix32",
            "win32",
            &content,
            Instant::now(),
        );
        assert_eq!(parsed.candidates.len(), 1);
        assert_eq!(parsed.candidates[0].state, "needs-review");
        assert!(parsed.candidates[0].executable_relpath.is_empty());
    }

    #[test]
    fn refuses_symlinked_registry_executables_and_caps_registry_records() {
        let temp = TestDirectory::new();
        let root = temp.path();
        let prefix = write_prefix(root, "prefix64", "win64");
        let drive_c = prefix.join("drive_c/Program Files/Example");
        fs::create_dir_all(&drive_c).unwrap();
        let outside = root.join("outside.exe");
        fs::write(&outside, pe_executable(0x8664)).unwrap();
        std::os::unix::fs::symlink(&outside, drive_c.join("link.exe")).unwrap();
        let content = format!(
            "WINE REGISTRY Version 2\n#arch=win64\n{}",
            reg_section("Linked App", "C:\\\\Program Files\\\\Example\\\\link.exe")
        );
        let parsed = parse_uninstall_registry(
            root,
            &prefix,
            "prefix64",
            "win64",
            &content,
            Instant::now(),
        );
        assert_eq!(parsed.candidates[0].state, "needs-review");
        assert!(parsed.candidates[0].executable_relpath.is_empty());

        let mut oversized = String::from("WINE REGISTRY Version 2\n#arch=win64\n");
        for index in 0..=MAX_DISCOVERY_ENTRIES {
            oversized.push_str(&reg_section(
                &format!("App {index}"),
                "C:\\\\missing.exe",
            ));
        }
        let parsed = parse_uninstall_registry(
            root,
            &prefix,
            "prefix64",
            "win64",
            &oversized,
            Instant::now(),
        );
        assert_eq!(parsed.candidates.len(), MAX_DISCOVERY_ENTRIES);
        assert!(!parsed.complete);
    }

    #[test]
    fn discovery_is_idempotent_and_marks_missing_without_deleting() {
        let temp = TestDirectory::new();
        let root = temp.path().join("parrot-wine32");
        private_dir(&root);
        let prefix = write_prefix(&root, "prefix64", "win64");
        let exe = prefix.join("drive_c/Program Files/Example/example.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"MZ").unwrap();
        fs::write(
            prefix.join("user.reg"),
            format!(
                "WINE REGISTRY Version 2\n#arch=win64\n{}",
                reg_section(
                    "Example App",
                    "C:\\\\Program Files\\\\Example\\\\example.exe"
                )
            ),
        )
        .unwrap();

        let mut db = database();
        let first = db.discover_runtime_applications(&root).unwrap();
        assert_eq!(first.discovered, 1);
        let second = db.discover_runtime_applications(&root).unwrap();
        assert_eq!(second.discovered, 1);
        assert_eq!(db.list_applications(None).unwrap().len(), 1);

        fs::remove_file(exe).unwrap();
        fs::write(
            prefix.join("user.reg"),
            "WINE REGISTRY Version 2\n#arch=win64\n",
        )
        .unwrap();
        let third = db.discover_runtime_applications(&root).unwrap();
        assert_eq!(third.marked_missing, 1);
        let app = db.list_applications(None).unwrap().remove(0);
        assert_eq!(app.discovery_state, "missing");
    }

    #[test]
    fn discovery_scans_only_ready_managed_prefixes_and_preserves_prefix_relative_paths() {
        let temp = TestDirectory::new();
        let root = temp.path().join("parrot-wine32");
        private_dir(&root);
        let mut db = database();
        let managed = db
            .reserve_managed_prefix(ApplicationArchitecture::Win64, effective_uid(), "10.0")
            .unwrap();
        let prefix = root.join(&managed.relative_path);
        private_dir(&prefix);
        fs::write(
            prefix.join("system.reg"),
            "WINE REGISTRY Version 2\n#arch=win64\n",
        )
        .unwrap();
        let executable = prefix.join("drive_c/Program Files/Example/example.exe");
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        fs::write(&executable, b"MZ").unwrap();
        fs::write(
            prefix.join("user.reg"),
            format!(
                "WINE REGISTRY Version 2\n#arch=win64\n{}",
                reg_section(
                    "Managed App",
                    "C:\\\\Program Files\\\\Example\\\\example.exe"
                )
            ),
        )
        .unwrap();
        db.set_managed_prefix_state(&managed.id, "creating", "ready")
            .unwrap();

        let report = db.discover_runtime_applications(&root).unwrap();
        assert_eq!(report.discovered, 1);
        let app = db.list_applications(None).unwrap().remove(0);
        assert_eq!(app.prefix_id.as_deref(), Some(managed.id.as_str()));
        assert_eq!(
            app.executable_relpath,
            "drive_c/Program Files/Example/example.exe"
        );
    }

    #[test]
    fn managed_executable_approval_survives_rescan() {
        let temp = TestDirectory::new();
        let root = temp.path().join("parrot-wine32");
        private_dir(&root);
        let apps = root.join("apps");
        private_dir(&apps);
        let executable = apps.join("example.exe");
        fs::write(&executable, pe_executable(0x8664)).unwrap();
        let staged_installer = apps.join(".installers/operation/setup.exe");
        fs::create_dir_all(staged_installer.parent().unwrap()).unwrap();
        fs::write(&staged_installer, pe_executable(0x8664)).unwrap();

        let mut db = database();
        db.discover_runtime_applications(&root).unwrap();
        let mut applications = db.list_applications(None).unwrap();
        assert_eq!(applications.len(), 1);
        let app = applications.remove(0);
        assert_eq!(app.discovery_state, "needs-review");
        assert_eq!(app.architecture, ApplicationArchitecture::Win64);

        let approved = db.approve_managed_application(&app.id, true).unwrap();
        assert_eq!(approved.discovery_state, "registered");
        db.discover_runtime_applications(&root).unwrap();
        assert_eq!(
            db.get_application(&app.id).unwrap().discovery_state,
            "registered"
        );
    }

    #[test]
    fn discovery_reconciles_legacy_user_records_without_overwriting_metadata() {
        let temp = TestDirectory::new();
        let root = temp.path().join("parrot-wine32");
        private_dir(&root);
        let apps = root.join("apps");
        private_dir(&apps);
        fs::write(apps.join("example.exe"), pe_executable(0x8664)).unwrap();

        let mut db = database();
        let application = db
            .register_application(NewApplication {
                name: "My custom name".to_owned(),
                description: Some("User description".to_owned()),
                publisher: Some("User publisher".to_owned()),
                version: Some("4.2".to_owned()),
                icon_relpath: None,
                architecture: ApplicationArchitecture::Win64,
                installation_type: InstallationType::Portable,
                executable_relpath: "apps/example.exe".to_owned(),
                working_directory_relpath: None,
                launch_arguments: vec![],
            })
            .unwrap();
        db.connection
            .execute(
                "UPDATE applications SET identity_key = 'legacy:old-app' WHERE id = ?1",
                [&application.id],
            )
            .unwrap();

        let report = db.discover_runtime_applications(&root).unwrap();
        let applications = db.list_applications(None).unwrap();
        assert_eq!(applications.len(), 1);
        assert_eq!(applications[0].id, application.id);
        assert_eq!(applications[0].name, "My custom name");
        assert_eq!(applications[0].description.as_deref(), Some("User description"));
        assert_eq!(applications[0].discovery_source, "user");
        assert_eq!(report.discovered, 1);
    }

    fn pe_executable(machine: u16) -> Vec<u8> {
        let mut bytes = vec![0; 70];
        bytes[0..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&64u32.to_le_bytes());
        bytes[64..68].copy_from_slice(b"PE\0\0");
        bytes[68..70].copy_from_slice(&machine.to_le_bytes());
        bytes
    }

    #[test]
    fn discovery_refuses_symlinked_or_non_private_data_roots() {
        let temp = TestDirectory::new();
        let target = temp.path().join("target");
        private_dir(&target);
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(database().discover_runtime_applications(&link).is_err());

        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(database().discover_runtime_applications(&target).is_err());
    }
}
