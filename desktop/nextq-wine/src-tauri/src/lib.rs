use nextq_manager_core::{
    Application, ApplicationArchitecture, DiscoveryReport, ExternalWineDiscoveryReport,
    InstallationOperation, InstallerInspection, ManagerDb, ManagedPrefix, NewApplication,
    RuntimeOperation,
};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
    sync::Mutex,
};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

#[derive(Default)]
pub struct ManagerState {
    db: Mutex<Option<ManagerDb>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PrefixBackup {
    name: String,
    path: String,
    size_bytes: u64,
    sha256: Option<String>,
    created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticReport {
    generated_at: String,
    runtime_status: nextq_runtime_adapter::RuntimeStatus,
    application_count: usize,
    managed_prefix_count: usize,
    runtime_operation_count: usize,
    installation_count: usize,
}

#[tauri::command]
async fn get_runtime_status() -> nextq_runtime_adapter::RuntimeStatus {
    nextq_runtime_adapter::discover_runtime_status().await
}

fn find_project_script(app: &AppHandle, script_name: &str) -> Result<PathBuf, String> {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let direct_candidates = [
            resource_dir.join("scripts").join(script_name),
            resource_dir.join("_up_/_up_/_up_/scripts").join(script_name),
        ];
        for candidate in direct_candidates {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        fn search_resource_dir(directory: &Path, script_name: &str, depth: usize) -> Option<PathBuf> {
            if depth == 0 {
                return None;
            }
            let entries = fs::read_dir(directory).ok()?;
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && path.file_name().and_then(|name| name.to_str()) == Some(script_name) {
                    return Some(path);
                }
                if path.is_dir() {
                    if let Some(found) = search_resource_dir(&path, script_name, depth - 1) {
                        return Some(found);
                    }
                }
            }
            None
        }
        if let Some(candidate) = search_resource_dir(&resource_dir, script_name, 6) {
            return Ok(candidate);
        }
    }

    if let Ok(root) = std::env::var("NEXTQ_WINE_PROJECT_ROOT") {
        let candidate = Path::new(&root).join("scripts").join(script_name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("scripts").join(script_name));
        candidates.push(cwd.join("../scripts").join(script_name));
    }
    if let Ok(executable) = std::env::current_exe() {
        let mut ancestor = executable.as_path();
        for _ in 0..8 {
            if let Some(parent) = ancestor.parent() {
                candidates.push(parent.join("scripts").join(script_name));
                candidates.push(parent.join("bin").join(script_name));
                ancestor = parent;
            } else {
                break;
            }
        }
    }

    candidates
        .into_iter()
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| format!("The installed {script_name} runtime script is unavailable."))
}

fn timestamp_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    seconds.to_string()
}

#[tauri::command]
fn list_prefix_backups() -> Result<Vec<PrefixBackup>, String> {
    let root = nextq_runtime_adapter::runtime_data_root()?;
    let backup_dir = root.join("backups");
    if !backup_dir.is_dir() {
        return Ok(Vec::new());
    }
    let metadata = fs::symlink_metadata(&backup_dir)
        .map_err(|error| format!("Could not inspect backup directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("The prefix backup directory is not a regular private directory.".to_owned());
    }

    let mut backups = Vec::new();
    let entries = fs::read_dir(&backup_dir)
        .map_err(|error| format!("Could not list prefix backups: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Could not inspect a backup entry: {error}"))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.ends_with(".tar.gz") || name.contains('/') {
            continue;
        }
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("Could not inspect backup file: {error}"))?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            continue;
        }
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs().to_string())
            .unwrap_or_else(timestamp_now);
        let sha_path = PathBuf::from(format!("{}.sha256", path.to_string_lossy()));
        let sha256 = fs::read_to_string(&sha_path)
            .ok()
            .map(|value| value.trim().split_whitespace().next().unwrap_or("").to_owned())
            .filter(|value| !value.is_empty());
        backups.push(PrefixBackup {
            name,
            path: path.to_string_lossy().to_string(),
            size_bytes: metadata.len(),
            sha256,
            created_at: modified,
        });
    }
    backups.sort_by(|left, right| right.name.cmp(&left.name));
    Ok(backups)
}

#[tauri::command]
async fn create_prefix_backup(app: AppHandle) -> Result<PrefixBackup, String> {
    let script = find_project_script(&app, "backup-prefixes.sh")?;
    let output = tauri::async_runtime::spawn_blocking(move || {
        Command::new("bash")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
    })
    .await
    .map_err(|error| format!("Backup task failed: {error}"))?
    .map_err(|error| format!("Could not start prefix backup: {error}"))?;
    if !output.status.success() {
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        return Err(if diagnostic.trim().is_empty() {
            "Prefix backup failed.".to_owned()
        } else {
            format!("Prefix backup failed: {}", bounded_summary(diagnostic.trim(), 2048))
        });
    }
    let backups = list_prefix_backups()?;
    backups
        .into_iter()
        .next()
        .ok_or_else(|| "Prefix backup completed, but no archive was found.".to_owned())
}

#[tauri::command]
async fn restore_prefix_backup(app: AppHandle, archive_path: String, confirmed: bool) -> Result<String, String> {
    if !confirmed {
        return Err("Prefix restore requires explicit confirmation.".to_owned());
    }
    let archive = PathBuf::from(archive_path);
    if !archive.is_absolute() {
        return Err("The prefix backup archive must use an absolute path.".to_owned());
    }
    let metadata = fs::symlink_metadata(&archive)
        .map_err(|error| format!("Could not inspect the restore archive: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("The restore archive must be a regular file.".to_owned());
    }
    let script = find_project_script(&app, "restore-prefixes.sh")?;
    let output = tauri::async_runtime::spawn_blocking(move || {
        let mut child = Command::new("bash")
            .arg(script)
            .arg(&archive)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Could not start prefix restore: {error}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(b"RESTORE PREFIXES\n")
                .map_err(|error| format!("Could not confirm prefix restore: {error}"))?;
        }
        child
            .wait_with_output()
            .map_err(|error| format!("Could not wait for prefix restore: {error}"))
    })
    .await
    .map_err(|error| format!("Restore task failed: {error}"))??;
    if !output.status.success() {
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        return Err(if diagnostic.trim().is_empty() {
            "Prefix restore failed.".to_owned()
        } else {
            format!("Prefix restore failed: {}", bounded_summary(diagnostic.trim(), 2048))
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

#[tauri::command]
async fn get_diagnostic_report(
    app: AppHandle,
    state: State<'_, ManagerState>,
) -> Result<DiagnosticReport, String> {
    let runtime_status = nextq_runtime_adapter::discover_runtime_status().await;
    let (application_count, managed_prefix_count, runtime_operation_count, installation_count) =
        with_database(&app, &state, |database| {
            Ok((
                database.list_applications(None).map_err(|error| error.to_string())?.len(),
                database.list_managed_prefixes().map_err(|error| error.to_string())?.len(),
                database.list_runtime_operations().map_err(|error| error.to_string())?.len(),
                database.list_installations().map_err(|error| error.to_string())?.len(),
            ))
        })?;
    Ok(DiagnosticReport {
        generated_at: timestamp_now(),
        runtime_status,
        application_count,
        managed_prefix_count,
        runtime_operation_count,
        installation_count,
    })
}

#[tauri::command]
fn list_managed_prefixes(
    app: AppHandle,
    state: State<'_, ManagerState>,
) -> Result<Vec<ManagedPrefix>, String> {
    with_database(&app, &state, |database| {
        database
            .list_managed_prefixes()
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
async fn create_managed_prefix(
    app: AppHandle,
    state: State<'_, ManagerState>,
    architecture: ApplicationArchitecture,
) -> Result<ManagedPrefix, String> {
    let status = nextq_runtime_adapter::discover_runtime_status().await;
    if status.status != nextq_runtime_adapter::RuntimeStatusCode::Compatible {
        return Err(format!(
            "A compatible local runtime is required before creating a prefix: {}",
            status.detail
        ));
    }
    let architecture_name = match architecture {
        ApplicationArchitecture::Win32 => "win32",
        ApplicationArchitecture::Win64 => "win64",
        ApplicationArchitecture::Unknown => {
            return Err("Managed prefixes require win32 or win64 architecture.".to_owned());
        }
    };
    let owner_uid = unsafe { libc::geteuid() };
    let wine_version = status
        .wine_version
        .clone()
        .ok_or_else(|| "Compatible runtime did not report a Wine version.".to_owned())?;
    let prefix = with_database(&app, &state, |database| {
        database
            .reserve_managed_prefix(architecture, owner_uid, &wine_version)
            .map_err(|error| error.to_string())
    })?;
    match nextq_runtime_adapter::create_managed_prefix(&prefix.id, architecture_name).await {
        Ok(()) => with_database(&app, &state, |database| {
            database
                .set_managed_prefix_state(&prefix.id, "creating", "ready")
                .map_err(|error| error.to_string())
        }),
        Err(error) => {
            let state_error = with_database(&app, &state, |database| {
                database
                    .set_managed_prefix_state(&prefix.id, "creating", "recovery-required")
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            });
            match state_error {
                Ok(()) => Err(format!(
                    "Managed prefix creation failed; the prefix was retained for recovery: {error}"
                )),
                Err(state_error) => Err(format!(
                    "Managed prefix creation failed: {error}; recording recovery state also failed: {state_error}"
                )),
            }
        }
    }
}

#[tauri::command]
async fn inspect_installer(path: String) -> Result<InstallerInspection, String> {
    tauri::async_runtime::spawn_blocking(move || {
        nextq_manager_core::inspect_installer(Path::new(&path)).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("Installer inspection task failed: {error}"))?
}

#[tauri::command]
async fn prepare_installation(
    app: AppHandle,
    state: State<'_, ManagerState>,
    path: String,
    prefix_id: String,
) -> Result<InstallationOperation, String> {
    let status = nextq_runtime_adapter::discover_runtime_status().await;
    if status.status != nextq_runtime_adapter::RuntimeStatusCode::Compatible {
        return Err(format!(
            "A compatible local runtime is required before preparing installation: {}",
            status.detail
        ));
    }
    let installer_path = PathBuf::from(path);
    let inspection = tauri::async_runtime::spawn_blocking(move || {
        nextq_manager_core::inspect_installer(&installer_path).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| format!("Installer inspection task failed: {error}"))??;
    let runtime_identity = format!(
        "{}|{}|{}",
        status.image,
        status.wine_version.as_deref().unwrap_or("unknown"),
        status.podman_version.as_deref().unwrap_or("unknown")
    );
    with_database(&app, &state, |database| {
        database
            .prepare_installation(&inspection, &prefix_id, &runtime_identity)
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
fn get_installation(
    app: AppHandle,
    state: State<'_, ManagerState>,
    operation_id: String,
) -> Result<InstallationOperation, String> {
    with_database(&app, &state, |database| {
        database
            .get_installation(&operation_id)
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
fn list_installations(
    app: AppHandle,
    state: State<'_, ManagerState>,
) -> Result<Vec<InstallationOperation>, String> {
    with_database(&app, &state, |database| {
        database
            .list_installations()
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
fn discard_installation_plan(
    app: AppHandle,
    state: State<'_, ManagerState>,
    operation_id: String,
) -> Result<InstallationOperation, String> {
    with_database(&app, &state, |database| {
        database
            .transition_installation(
                &operation_id,
                "awaiting-confirmation",
                "cancelled",
                None,
                "",
                None,
            )
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
async fn run_installation(
    app: AppHandle,
    state: State<'_, ManagerState>,
    operation_id: String,
) -> Result<InstallationOperation, String> {
    let (operation, inspection) = with_database(&app, &state, |database| {
        let operation = database
            .get_installation(&operation_id)
            .map_err(|error| error.to_string())?;
        if operation.state != "awaiting-confirmation" {
            return Err("Installation plan is no longer awaiting confirmation.".to_owned());
        }
        let inspection = database
            .verify_installation_source(&operation_id)
            .map_err(|error| error.to_string())?;
        database
            .queue_installation(&operation_id)
            .map_err(|error| error.to_string())?;
        let operation = database
            .transition_installation(
                &operation_id,
                "queued",
                "preparing-prefix",
                None,
                "",
                None,
            )
            .map_err(|error| error.to_string())?;
        Ok((operation, inspection))
    })?;
    let operation_id_for_stage = operation_id.clone();
    let staged_path = tauri::async_runtime::spawn_blocking(move || {
        stage_installer(&inspection, &operation_id_for_stage)
    })
    .await
    .map_err(|error| format!("Installer staging task failed: {error}"))?;
    let staged_path = match staged_path {
        Ok(path) => path,
        Err(error) => {
            let state_result = with_database(&app, &state, |database| {
                database
                    .transition_installation(
                        &operation_id,
                        "preparing-prefix",
                        "failed",
                        None,
                        "",
                        Some(&bounded_summary(&error, 2048)),
                    )
                    .map(|_| ())
                    .map_err(|transition_error| transition_error.to_string())
            });
            return match state_result {
                Ok(()) => Err(error),
                Err(state_error) => Err(format!(
                    "{error}; recording the failed installation state also failed: {state_error}"
                )),
            };
        }
    };
    with_database(&app, &state, |database| {
        database
            .transition_installation(
                &operation_id,
                "preparing-prefix",
                "running",
                None,
                "",
                None,
            )
            .map(|_| ())
            .map_err(|error| error.to_string())
    })?;
    let architecture = match operation.architecture {
        ApplicationArchitecture::Win32 => "win32",
        ApplicationArchitecture::Win64 => "win64",
        ApplicationArchitecture::Unknown => {
            return Err("Installation plan has an unknown architecture.".to_owned());
        }
    };
    let existing_application_ids = with_database(&app, &state, |database| {
        database
            .application_ids_for_prefix(&operation.prefix_id)
            .map_err(|error| error.to_string())
    })?;
    let result = nextq_runtime_adapter::install_application(
        &operation_id,
        &operation.prefix_id,
        &staged_path,
        &operation.installer_type,
        architecture,
    )
    .await;
    let current = with_database(&app, &state, |database| {
        database
            .get_installation(&operation_id)
            .map_err(|error| error.to_string())
    })?;
    if current.state == "cancelling" || current.state == "cancelled" {
        return with_database(&app, &state, |database| {
            database
                .get_installation(&operation_id)
                .map_err(|error| error.to_string())
        });
    }
    let (next_state, exit_code, output, error_summary) = match result {
        Ok(result) if result.exit_code == Some(0) => {
            let scan_result = with_database(&app, &state, |database| {
                let report = database
                    .discover_runtime_applications(&nextq_runtime_adapter::runtime_data_root()?)
                    .map_err(|error| error.to_string())?;
                let applications = database
                    .list_applications(None)
                    .map_err(|error| error.to_string())?;
                let found = applications.into_iter().any(|application| {
                    !existing_application_ids.contains(&application.id)
                        && application.prefix_id.as_deref() == Some(&operation.prefix_id)
                        && application.discovery_state == "registered"
                        && matches!(
                            application.discovery_source.as_str(),
                            "prefix-registry" | "start-menu"
                        )
                        && application.executable_relpath.starts_with("drive_c/")
                });
                Ok((report, found))
            });
            match scan_result {
                Ok((report, true)) if report.warnings.is_empty() => (
                    "succeeded",
                    result.exit_code,
                    bounded_summary(
                        &format!(
                            "Installer exited successfully and the prefix scan found new executable evidence.\n{}{}",
                            result.stdout, result.stderr
                        ),
                        32 * 1024,
                    ),
                    None,
                ),
                Ok((report, found)) => (
                    "needs-review",
                    result.exit_code,
                    bounded_summary(
                        &format!(
                            "Installer exited successfully, but {}. Scan warnings: {}\n{}{}",
                            if found {
                                "the prefix scan was incomplete"
                            } else {
                                "no new registered executable was found in the target prefix"
                            },
                            report.warnings.join("; "),
                            result.stdout,
                            result.stderr
                        ),
                        32 * 1024,
                    ),
                    Some("Installer exited successfully, but installation could not be verified by a complete managed-prefix rescan.".to_owned()),
                ),
                Err(error) => (
                    "needs-review",
                    result.exit_code,
                    bounded_summary(&format!("{}{}", result.stdout, result.stderr), 32 * 1024),
                    Some(bounded_summary(
                        &format!("Installer exited successfully, but prefix verification failed: {error}"),
                        2048,
                    )),
                ),
            }
        }
        Ok(result) => (
            "needs-review",
            result.exit_code,
            bounded_summary(
                &format!("{}{}", result.stdout, result.stderr),
                32 * 1024,
            ),
            Some(bounded_summary(&format!(
                "Installer exited with status {:?}; the prefix may have changed partially.",
                result.exit_code
            ), 2048)),
        ),
        Err(error) if error.contains("timed out") && !error.contains("not confirmed") => (
            "timed-out",
            None,
            String::new(),
            Some(bounded_summary(&error, 2048)),
        ),
        Err(error) if error.contains("not confirmed") => (
            "recovery-required",
            None,
            String::new(),
            Some(bounded_summary(&error, 2048)),
        ),
        Err(error) => (
            "failed",
            None,
            String::new(),
            Some(bounded_summary(&error, 2048)),
        ),
    };
    let operation = with_database(&app, &state, |database| {
        let operation = database
            .transition_installation(
                &operation_id,
                "running",
                next_state,
                exit_code,
                &output,
                error_summary.as_deref(),
            )
            .map_err(|error| error.to_string())?;
        if matches!(next_state, "needs-review" | "recovery-required" | "timed-out") {
            let prefix = database
                .get_managed_prefix(&operation.prefix_id)
                .map_err(|error| error.to_string())?;
            if prefix.state == "ready" {
                database
                    .set_managed_prefix_state(&prefix.id, "ready", "recovery-required")
                    .map_err(|error| error.to_string())?;
            }
        }
        Ok(operation)
    })?;
    Ok(operation)
}

#[tauri::command]
async fn cancel_installation(
    app: AppHandle,
    state: State<'_, ManagerState>,
    operation_id: String,
) -> Result<InstallationOperation, String> {
    let operation = with_database(&app, &state, |database| {
        database
            .transition_installation(
                &operation_id,
                "running",
                "cancelling",
                None,
                "",
                None,
            )
            .map_err(|error| error.to_string())
    })?;
    match nextq_runtime_adapter::stop_installation(&operation_id).await {
        Ok(()) => with_database(&app, &state, |database| {
            let operation = database
                .transition_installation(
                    &operation_id,
                    "cancelling",
                    "cancelled",
                    None,
                    &operation.output_summary,
                    None,
                )
                .map_err(|error| error.to_string())?;
            let prefix = database
                .get_managed_prefix(&operation.prefix_id)
                .map_err(|error| error.to_string())?;
            if prefix.state == "ready" {
                database
                    .set_managed_prefix_state(&prefix.id, "ready", "recovery-required")
                    .map_err(|error| error.to_string())?;
            }
            Ok(operation)
        }),
        Err(error) => {
            let error = bounded_summary(&error, 2048);
            let state_result = with_database(&app, &state, |database| {
                let operation = database
                    .transition_installation(
                        &operation_id,
                        "cancelling",
                        "recovery-required",
                        None,
                        &operation.output_summary,
                        Some(&error),
                    )
                    .map_err(|transition_error| transition_error.to_string())?;
                let prefix = database
                    .get_managed_prefix(&operation.prefix_id)
                    .map_err(|prefix_error| prefix_error.to_string())?;
                if prefix.state == "ready" {
                    database
                        .set_managed_prefix_state(&prefix.id, "ready", "recovery-required")
                        .map_err(|prefix_error| prefix_error.to_string())?;
                }
                Ok(())
            });
            match state_result {
                Ok(_) => Err(error),
                Err(state_error) => Err(format!(
                    "{error}; recording recovery state also failed: {state_error}"
                )),
            }
        }
    }
}

#[tauri::command]
fn list_runtime_operations(
    app: AppHandle,
    state: State<'_, ManagerState>,
) -> Result<Vec<RuntimeOperation>, String> {
    with_database(&app, &state, |database| {
        database
            .list_runtime_operations()
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
fn set_application_permissions(
    app: AppHandle,
    state: State<'_, ManagerState>,
    id: String,
    network_allowed: bool,
    clipboard_allowed: bool,
    display_allowed: bool,
    approved: bool,
) -> Result<Application, String> {
    with_database(&app, &state, |database| {
        database
            .set_application_permissions(
                &id,
                network_allowed,
                clipboard_allowed,
                display_allowed,
                approved,
            )
            .map_err(|error| error.to_string())
    })
}

#[tauri::command]
async fn launch_application(
    app: AppHandle,
    state: State<'_, ManagerState>,
    id: String,
    approved: bool,
) -> Result<RuntimeOperation, String> {
    if !approved {
        return Err("Application launch requires explicit user approval.".to_owned());
    }
    let application = with_database(&app, &state, |database| {
        database.get_application(&id).map_err(|error| error.to_string())
    })?;
    let managed_prefix = matches!(
        (
            application.prefix_id.as_deref(),
            application.discovery_source.as_str()
        ),
        (Some(_), "prefix-registry" | "start-menu")
    ) && application.executable_relpath.starts_with("drive_c/");
    if application.discovery_state != "registered"
        || (!matches!(
            application.discovery_source.as_str(),
            "user" | "managed-apps"
        ) && !managed_prefix)
    {
        return Err("Only an approved, currently registered managed application can be launched.".to_owned());
    }
    let architecture = application.architecture;
    if architecture == ApplicationArchitecture::Unknown {
        return Err("Application launch requires a known win32 or win64 architecture.".to_owned());
    }
    let prefix_id = if managed_prefix {
        application.prefix_id.as_deref()
    } else {
        None
    };
    if let Some(prefix_id) = prefix_id {
        let prefix_ready = with_database(&app, &state, |database| {
            database
                .get_managed_prefix(prefix_id)
                .map(|prefix| prefix.state == "ready")
                .map_err(|error| error.to_string())
        })?;
        if !prefix_ready {
            return Err("The application's managed prefix is not ready for launch.".to_owned());
        }
    }
    let operation = with_database(&app, &state, |database| {
        database
            .create_runtime_operation(
                "launch",
                Some(&application.id),
                prefix_id,
                architecture,
            )
            .map_err(|error| error.to_string())
    })?;
    let operation_id = operation.id.clone();
    tauri::async_runtime::spawn(async move {
        run_application_operation(app, operation_id, application, false).await;
    });
    Ok(operation)
}

#[tauri::command]
async fn uninstall_application(
    app: AppHandle,
    state: State<'_, ManagerState>,
    id: String,
    confirmed: bool,
) -> Result<RuntimeOperation, String> {
    if !confirmed {
        return Err("Uninstallation requires explicit user confirmation.".to_owned());
    }
    let application = with_database(&app, &state, |database| {
        database.get_application(&id).map_err(|error| error.to_string())
    })?;
    let prefix_id = application
        .prefix_id
        .as_deref()
        .ok_or_else(|| "Wine uninstaller is available only for applications in managed prefixes.".to_owned())?;
    let operation = with_database(&app, &state, |database| {
        database
            .create_runtime_operation(
                "uninstall",
                Some(&application.id),
                Some(prefix_id),
                application.architecture,
            )
            .map_err(|error| error.to_string())
    })?;
    let operation_id = operation.id.clone();
    tauri::async_runtime::spawn(async move {
        run_application_operation(app, operation_id, application, true).await;
    });
    Ok(operation)
}

#[tauri::command]
async fn stop_runtime_operation(
    app: AppHandle,
    state: State<'_, ManagerState>,
    operation_id: String,
) -> Result<RuntimeOperation, String> {
    let operation = with_database(&app, &state, |database| {
        let operation = database
            .get_runtime_operation(&operation_id)
            .map_err(|error| error.to_string())?;
        if !matches!(operation.state.as_str(), "starting" | "running") {
            return Err("This runtime operation is no longer active.".to_owned());
        }
        database
            .transition_runtime_operation(
                &operation_id,
                &operation.state,
                "stopping",
                None,
                &operation.output_summary,
                None,
            )
            .map_err(|error| error.to_string())
    })?;
    if let Err(error) = nextq_runtime_adapter::stop_runtime_operation(&operation_id).await {
        let state_result = with_database(&app, &state, |database| {
            database
                .transition_runtime_operation(
                    &operation_id,
                    "stopping",
                    "running",
                    None,
                    &operation.output_summary,
                    Some(&bounded_summary(&error, 2048)),
                )
                .map_err(|transition_error| transition_error.to_string())
        });
        return match state_result {
            Ok(_) => Err(error),
            Err(state_error) => Err(format!("{error}; could not restore operation state: {state_error}")),
        };
    }
    with_database(&app, &state, |database| {
        database
            .get_runtime_operation(&operation_id)
            .map_err(|error| error.to_string())
    })
}

async fn run_application_operation(
    app: AppHandle,
    operation_id: String,
    application: Application,
    uninstall: bool,
) {
    let state = app.state::<ManagerState>();
    let _operation = match with_database(&app, &state, |database| {
        let operation = database
            .get_runtime_operation(&operation_id)
            .map_err(|error| error.to_string())?;
        if operation.state == "starting" {
            database
                .transition_runtime_operation(
                    &operation_id,
                    "starting",
                    "running",
                    None,
                    "",
                    None,
                )
                .map_err(|error| error.to_string())
        } else {
            Ok(operation)
        }
    }) {
        Ok(operation) => operation,
        Err(error) => {
            eprintln!("Could not start runtime operation {operation_id}: {error}");
            return;
        }
    };
    let architecture = match application.architecture {
        ApplicationArchitecture::Win32 => "win32",
        ApplicationArchitecture::Win64 => "win64",
        ApplicationArchitecture::Unknown => {
            eprintln!("Runtime operation {operation_id} has unknown application architecture.");
            return;
        }
    };
    let result = if uninstall {
        nextq_runtime_adapter::launch_wine_uninstaller(
            &operation_id,
            application.prefix_id.as_deref().unwrap_or_default(),
            architecture,
        )
        .await
    } else {
        let permissions = nextq_runtime_adapter::RuntimePermissions {
            network: application.network_allowed,
            clipboard: application.clipboard_allowed,
            display: application.display_allowed,
        };
        let launch = if let Some(prefix_id) = application.prefix_id.as_deref().filter(|_| {
            matches!(
                application.discovery_source.as_str(),
                "prefix-registry" | "start-menu"
            ) && application.executable_relpath.starts_with("drive_c/")
        }) {
            nextq_runtime_adapter::launch_managed_application_with_permissions(
                prefix_id,
                &application.executable_relpath,
                architecture,
                &application.launch_arguments,
                Some(&operation_id),
                permissions,
            )
            .await
        } else {
            nextq_runtime_adapter::launch_application_with_permissions(
                true,
                &application.executable_relpath,
                architecture,
                &application.launch_arguments,
                Some(&operation_id),
                permissions,
            )
            .await
        };
        launch
    };
    let state = app.state::<ManagerState>();
    let current = with_database(&app, &state, |database| {
        database
            .get_runtime_operation(&operation_id)
            .map_err(|error| error.to_string())
    });
    let Ok(current) = current else {
        eprintln!("Could not reload runtime operation {operation_id} after launch.");
        return;
    };
    let (next_state, exit_status, output, error) = match result {
        Ok(result) if uninstall && result.exit_code == Some(0) => {
            let scan = with_database(&app, &state, |database| {
                let report = database
                    .discover_runtime_applications(&nextq_runtime_adapter::runtime_data_root()?)
                    .map_err(|error| error.to_string())?;
                let application = database
                    .get_application(&application.id)
                    .map_err(|error| error.to_string())?;
                Ok((report, application.discovery_state))
            });
            match scan {
                Ok((report, discovery_state))
                    if discovery_state == "missing" && report.warnings.is_empty() =>
                {
                    match application.prefix_id.as_deref() {
                        Some(prefix_id) => match nextq_runtime_adapter::managed_executable_exists(
                            prefix_id,
                            &application.executable_relpath,
                            architecture,
                        ) {
                            Ok(false) => (
                                "exited",
                                result.exit_code,
                                "Wine uninstaller exited; the selected executable is absent from the complete prefix rescan.".to_owned(),
                                None,
                            ),
                            Ok(true) => (
                                "needs-review",
                                result.exit_code,
                                "Wine uninstaller exited, but the selected executable still exists in the prefix.".to_owned(),
                                Some("The selected application executable remains after uninstallation.".to_owned()),
                            ),
                            Err(error) => (
                                "needs-review",
                                result.exit_code,
                                "Wine uninstaller exited, but the selected executable could not be verified.".to_owned(),
                                Some(bounded_summary(&error, 2048)),
                            ),
                        },
                        None => (
                            "needs-review",
                            result.exit_code,
                            "Wine uninstaller finished without a managed-prefix identity.".to_owned(),
                            Some("The selected prefix could not be verified.".to_owned()),
                        ),
                    }
                }
                Ok((report, discovery_state)) => (
                    "needs-review",
                    result.exit_code,
                    format!("Wine uninstaller exited; application discovery state is {discovery_state}. Warnings: {}", report.warnings.join("; ")),
                    Some("The application could not be confirmed as removed.".to_owned()),
                ),
                Err(error) => (
                    "needs-review",
                    result.exit_code,
                    "Wine uninstaller exited, but the post-uninstall prefix scan failed.".to_owned(),
                    Some(bounded_summary(&error, 2048)),
                ),
            }
        }
        Ok(result) => (
            if uninstall && result.exit_code != Some(0) {
                "needs-review"
            } else if current.state == "stopping" {
                "stopped"
            } else {
                "exited"
            },
            result.exit_code,
            bounded_summary(&format!("{}{}", result.stdout, result.stderr), 32 * 1024),
            (result.exit_code != Some(0)).then(|| {
                format!("Runtime exited with status {:?}.", result.exit_code)
            }),
        ),
        Err(error) => (
            if error.contains("timed out") { "recovery-required" } else { "failed" },
            None,
            String::new(),
            Some(bounded_summary(&error, 2048)),
        ),
    };
    let from_state = current.state;
    let state = app.state::<ManagerState>();
    if let Err(error) = with_database(&app, &state, |database| {
        database
            .transition_runtime_operation(
                &operation_id,
                &from_state,
                next_state,
                exit_status,
                &output,
                error.as_deref(),
            )
            .map_err(|error| error.to_string())?;
        if uninstall
            && matches!(next_state, "needs-review" | "recovery-required")
        {
            if let Some(prefix_id) = application.prefix_id.as_deref() {
                let prefix = database
                    .get_managed_prefix(prefix_id)
                    .map_err(|error| error.to_string())?;
                if prefix.state == "ready" {
                    database
                        .set_managed_prefix_state(
                            prefix_id,
                            "ready",
                            "recovery-required",
                        )
                        .map_err(|error| error.to_string())?;
                }
            }
        }
        Ok(())
    }) {
        eprintln!("Could not persist runtime operation {operation_id}: {error}");
    }
}
fn data_directory(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|error| format!("Could not resolve NextQ data directory: {error}"))
}

fn open_database(app: &tauri::AppHandle) -> Result<ManagerDb, String> {
    let directory = data_directory(app)?;
    match fs::symlink_metadata(&directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => {
            return Err("NextQ data path must be a regular directory, not a symlink.".to_owned());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
        }
        Err(error) => return Err(format!("Could not inspect NextQ data directory: {error}")),
    }
    let metadata = fs::symlink_metadata(&directory)
        .map_err(|error| format!("Could not inspect NextQ data directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() || !owned_by_current_user(&metadata) {
        return Err("NextQ data directory must be a current-user-owned directory.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    let mut database =
        ManagerDb::open(&directory.join("nextq-wine.sqlite3")).map_err(|error| error.to_string())?;
    database
        .mark_running_installations_for_recovery()
        .map_err(|error| error.to_string())?;
    Ok(database)
}

fn with_database<T>(
    app: &AppHandle,
    state: &ManagerState,
    operation: impl FnOnce(&mut ManagerDb) -> Result<T, String>,
) -> Result<T, String> {
    let mut guard = state
        .db
        .lock()
        .map_err(|_| "Database lock was poisoned".to_owned())?;
    if guard.is_none() {
        *guard = Some(open_database(app)?);
    }
    operation(
        guard
            .as_mut()
            .expect("database was initialized"),
    )
}

fn stage_installer(
    inspection: &InstallerInspection,
    operation_id: &str,
) -> Result<PathBuf, String> {
    if !nextq_runtime_adapter::valid_operation_id(operation_id) {
        return Err("Installation operation ID must be a UUID.".to_owned());
    }
    let apps = nextq_runtime_adapter::runtime_data_root()?.join("apps");
    verify_private_directory(&apps, "managed apps")?;
    let staging_root = apps.join(".installers");
    match fs::symlink_metadata(&staging_root) {
        Ok(metadata)
            if metadata.is_dir()
                && !metadata.file_type().is_symlink()
                && private_directory_metadata(&metadata) => {}
        Ok(_) => return Err("Installer staging directory is unsafe.".to_owned()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(&staging_root)
                .map_err(|error| format!("Could not create private installer staging: {error}"))?;
            set_private_permissions(&staging_root)?;
        }
        Err(error) => return Err(format!("Could not inspect installer staging: {error}")),
    }
    let operation_root = staging_root.join(operation_id);
    fs::create_dir(&operation_root)
        .map_err(|error| format!("Could not reserve installer staging: {error}"))?;
    set_private_permissions(&operation_root)?;
    let source_path = Path::new(&inspection.canonical_path);
    let mut source_options = OpenOptions::new();
    source_options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        source_options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut source = source_options
        .open(source_path)
        .map_err(|error| format!("Could not open the inspected installer: {error}"))?;
    let staged_path = operation_root.join(&inspection.file_name);
    let mut destination_options = OpenOptions::new();
    destination_options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        destination_options.mode(0o600);
    }
    let mut destination = destination_options
        .open(&staged_path)
        .map_err(|error| format!("Could not create private staged installer: {error}"))?;
    io::copy(&mut source, &mut destination)
        .map_err(|error| format!("Could not stage installer: {error}"))?;
    destination
        .sync_all()
        .map_err(|error| format!("Could not sync staged installer: {error}"))?;
    let staged = nextq_manager_core::inspect_installer(&staged_path)
        .map_err(|error| format!("Could not verify staged installer: {error}"))?;
    if staged.sha256 != inspection.sha256 || staged.size_bytes != inspection.size_bytes {
        return Err("Staged installer does not match the inspected file; refusing to execute it.".to_owned());
    }
    Ok(staged_path)
}

fn verify_private_directory(path: &Path, label: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect {label} directory: {error}"))?;
    if metadata.file_type().is_symlink()
        || !metadata.is_dir()
        || !private_directory_metadata(&metadata)
    {
        return Err(format!("{label} directory must be a current-user-owned private directory."));
    }
    Ok(())
}

fn bounded_summary(value: &str, max_bytes: usize) -> String {
    let end = value
        .char_indices()
        .map(|(index, character)| index + character.len_utf8())
        .take_while(|end| *end <= max_bytes)
        .last()
        .unwrap_or(0);
    value[..end].to_owned()
}

fn private_directory_metadata(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        owned_by_current_user(metadata) && metadata.permissions().mode() & 0o777 == 0o700
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

fn set_private_permissions(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Could not secure private directory: {error}"))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        return Err("Managed installation is supported only on Unix hosts.".to_owned());
    }
    Ok(())
}

fn owned_by_current_user(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.uid() == unsafe { libc::geteuid() }
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        true
    }
}

#[tauri::command]
fn list_applications(
    app: AppHandle,
    state: State<'_, ManagerState>,
    search: Option<String>,
) -> Result<Vec<Application>, String> {
    let mut guard = state.db.lock().map_err(|_| "Database lock was poisoned".to_owned())?;
    if guard.is_none() {
        *guard = Some(open_database(&app)?);
    }
    guard
        .as_ref()
        .expect("database was initialized")
        .list_applications(search.as_deref())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn discover_applications(
    app: AppHandle,
    state: State<'_, ManagerState>,
) -> Result<DiscoveryReport, String> {
    let runtime_data_root = nextq_runtime_adapter::runtime_data_root()?;
    let mut guard = state.db.lock().map_err(|_| "Database lock was poisoned".to_owned())?;
    if guard.is_none() {
        *guard = Some(open_database(&app)?);
    }
    guard
        .as_mut()
        .expect("database was initialized")
        .discover_runtime_applications(&runtime_data_root)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn list_external_wine_applications() -> Result<ExternalWineDiscoveryReport, String> {
    let home = std::env::var("HOME")
        .map_err(|_| "HOME is not set; external Wine prefixes cannot be resolved.".to_owned())?;
    if !Path::new(&home).is_absolute() {
        return Err("HOME must be an absolute path to scan external Wine prefixes.".to_owned());
    }
    let flatpak_data = PathBuf::from(home).join(".var/app/org.winehq.Wine/data");
    nextq_manager_core::scan_flatpak_wine_applications(&flatpak_data)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn register_application(
    app: AppHandle,
    state: State<'_, ManagerState>,
    application: NewApplication,
) -> Result<Application, String> {
    let mut guard = state.db.lock().map_err(|_| "Database lock was poisoned".to_owned())?;
    if guard.is_none() {
        *guard = Some(open_database(&app)?);
    }
    guard
        .as_mut()
        .expect("database was initialized")
        .register_application(application)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn update_application(
    app: AppHandle,
    state: State<'_, ManagerState>,
    id: String,
    name: String,
    description: Option<String>,
    publisher: Option<String>,
    version: Option<String>,
    icon_relpath: Option<String>,
) -> Result<Application, String> {
    let mut guard = state.db.lock().map_err(|_| "Database lock was poisoned".to_owned())?;
    if guard.is_none() {
        *guard = Some(open_database(&app)?);
    }
    guard
        .as_mut()
        .expect("database was initialized")
        .update_application_metadata(
            &id,
            &name,
            description.as_deref(),
            publisher.as_deref(),
            version.as_deref(),
            icon_relpath.as_deref(),
        )
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn unregister_application(
    app: AppHandle,
    state: State<'_, ManagerState>,
    id: String,
) -> Result<(), String> {
    let mut guard = state.db.lock().map_err(|_| "Database lock was poisoned".to_owned())?;
    if guard.is_none() {
        *guard = Some(open_database(&app)?);
    }
    guard
        .as_mut()
        .expect("database was initialized")
        .unregister_application(&id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn approve_application(
    app: AppHandle,
    state: State<'_, ManagerState>,
    id: String,
    approved: bool,
) -> Result<Application, String> {
    let mut guard = state.db.lock().map_err(|_| "Database lock was poisoned".to_owned())?;
    if guard.is_none() {
        *guard = Some(open_database(&app)?);
    }
    guard
        .as_mut()
        .expect("database was initialized")
        .approve_managed_application(&id, approved)
        .map_err(|error| error.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(ManagerState::default())
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            list_prefix_backups,
            create_prefix_backup,
            restore_prefix_backup,
            get_diagnostic_report,
            list_managed_prefixes,
            create_managed_prefix,
            inspect_installer,
            prepare_installation,
            get_installation,
            list_installations,
            discard_installation_plan,
            run_installation,
            cancel_installation,
            list_runtime_operations,
            set_application_permissions,
            uninstall_application,
            stop_runtime_operation,
            list_applications,
            discover_applications,
            list_external_wine_applications,
            register_application,
            update_application,
            unregister_application,
            approve_application,
            launch_application
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
