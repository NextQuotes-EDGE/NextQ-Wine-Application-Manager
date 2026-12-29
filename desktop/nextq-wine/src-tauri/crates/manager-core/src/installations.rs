use crate::applications::ApplicationArchitecture;
use crate::installers::{InstallerInspection, verify_inspection};
use crate::{ManagerDb, ManagerError};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use uuid::Uuid;

const RUNTIME_IDENTITY_MAX_BYTES: usize = 256;
const OUTPUT_MAX_BYTES: usize = 32 * 1024;
const ERROR_MAX_BYTES: usize = 2048;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedPrefix {
    pub id: String,
    pub relative_path: String,
    pub architecture: ApplicationArchitecture,
    pub wine_version: String,
    pub owner_uid: u32,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_verified_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationOperation {
    pub id: String,
    pub prefix_id: String,
    pub installer_path: String,
    pub installer_name: String,
    pub installer_type: String,
    pub installer_size: u64,
    pub installer_sha256: String,
    pub architecture: ApplicationArchitecture,
    pub runtime_identity: String,
    pub state: String,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub exit_status: Option<i32>,
    pub output_summary: String,
    pub error_summary: Option<String>,
}

impl ManagerDb {
    pub fn list_managed_prefixes(&self) -> Result<Vec<ManagedPrefix>, ManagerError> {
        let mut statement = self.connection.prepare(
            "SELECT id, relative_path, architecture, wine_version, owner_uid, state,
                    created_at, updated_at, last_verified_at
             FROM prefixes WHERE kind = 'managed' ORDER BY created_at DESC, id",
        )?;
        let rows = statement.query_map([], managed_prefix_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(ManagerError::from)
    }

    pub fn reserve_managed_prefix(
        &mut self,
        architecture: ApplicationArchitecture,
        owner_uid: u32,
        wine_version: &str,
    ) -> Result<ManagedPrefix, ManagerError> {
        if architecture == ApplicationArchitecture::Unknown {
            return Err(ManagerError::InvalidInput(
                "Managed prefixes require an explicit win32 or win64 architecture.".to_owned(),
            ));
        }
        if wine_version.trim().is_empty() || wine_version.len() > 64 {
            return Err(ManagerError::InvalidInput(
                "Runtime version identity is invalid.".to_owned(),
            ));
        }
        let runtime_busy: bool = self.connection.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM runtime_operations
                WHERE state IN ('starting', 'running', 'stopping')
             ) OR EXISTS(
                SELECT 1 FROM installation_operations
                WHERE state IN ('queued', 'preparing-prefix', 'running', 'cancelling')
             ) OR EXISTS(
                SELECT 1 FROM prefixes WHERE kind = 'managed' AND state = 'creating'
             )",
            [],
            |row| row.get(0),
        )?;
        if runtime_busy {
            return Err(ManagerError::InvalidInput(
                "Another runtime operation is active; wait for it to finish before creating a prefix."
                    .to_owned(),
            ));
        }
        let id = Uuid::new_v4().to_string();
        let relative_path = format!("managed-prefixes/{id}");
        self.connection.execute(
            "INSERT INTO prefixes
                (id, relative_path, architecture, wine_version, owner_uid, state, kind)
             VALUES (?1, ?2, ?3, ?4, ?5, 'creating', 'managed')",
            params![
                id,
                relative_path,
                architecture.as_str(),
                wine_version,
                owner_uid
            ],
        )?;
        self.get_managed_prefix(&id)
    }

    pub fn get_managed_prefix(&self, id: &str) -> Result<ManagedPrefix, ManagerError> {
        self.connection
            .query_row(
                "SELECT id, relative_path, architecture, wine_version, owner_uid, state,
                        created_at, updated_at, last_verified_at
                 FROM prefixes WHERE id = ?1 AND kind = 'managed'",
                [id],
                managed_prefix_from_row,
            )
            .optional()?
            .ok_or_else(|| ManagerError::InvalidInput("Managed prefix was not found.".to_owned()))
    }

    pub fn set_managed_prefix_state(
        &mut self,
        id: &str,
        expected_state: &str,
        next_state: &str,
    ) -> Result<ManagedPrefix, ManagerError> {
        let allowed = matches!(
            (expected_state, next_state),
            ("creating", "ready")
                | ("creating", "recovery-required")
                | ("ready", "recovery-required")
                | ("recovery-required", "ready")
        );
        if !allowed {
            return Err(ManagerError::InvalidInput(
                "Invalid managed-prefix state transition.".to_owned(),
            ));
        }
        let changed = self.connection.execute(
            "UPDATE prefixes SET state = ?3, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                    last_verified_at = CASE WHEN ?3 = 'ready'
                        THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                        ELSE last_verified_at END
             WHERE id = ?1 AND kind = 'managed' AND state = ?2",
            params![id, expected_state, next_state],
        )?;
        if changed != 1 {
            return Err(ManagerError::InvalidInput(
                "Managed prefix changed state or was not found.".to_owned(),
            ));
        }
        self.get_managed_prefix(id)
    }

    pub fn prepare_installation(
        &mut self,
        inspection: &InstallerInspection,
        prefix_id: &str,
        runtime_identity: &str,
    ) -> Result<InstallationOperation, ManagerError> {
        verify_inspection(inspection)?;
        if runtime_identity.trim().is_empty() || runtime_identity.len() > RUNTIME_IDENTITY_MAX_BYTES {
            return Err(ManagerError::InvalidInput(
                "Runtime identity is missing or too long.".to_owned(),
            ));
        }
        let prefix = self.get_managed_prefix(prefix_id)?;
        if prefix.state != "ready" {
            return Err(ManagerError::InvalidInput(
                "Installation target prefix is not ready.".to_owned(),
            ));
        }
        let id = Uuid::new_v4().to_string();
        self.connection.execute(
            "INSERT INTO installation_operations (
                id, prefix_id, installer_path, installer_name, installer_type,
                installer_size, installer_sha256, file_device, file_inode,
                file_modified_ns, architecture, runtime_identity, state
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                       'awaiting-confirmation')",
            params![
                id,
                prefix_id,
                inspection.canonical_path,
                inspection.file_name,
                inspection.installer_type,
                inspection.size_bytes,
                inspection.sha256,
                inspection.file_device,
                inspection.file_inode,
                inspection.file_modified_ns,
                prefix.architecture.as_str(),
                runtime_identity,
            ],
        )?;
        self.get_installation(&id)
    }

    pub fn get_installation(&self, id: &str) -> Result<InstallationOperation, ManagerError> {
        self.connection
            .query_row(
                "SELECT id, prefix_id, installer_path, installer_name, installer_type,
                        installer_size, installer_sha256, architecture, runtime_identity,
                        state, created_at, started_at, finished_at, exit_status,
                        output_summary, error_summary
                 FROM installation_operations WHERE id = ?1",
                [id],
                installation_from_row,
            )
            .optional()?
            .ok_or_else(|| ManagerError::InvalidInput("Installation operation was not found.".to_owned()))
    }

    pub fn list_installations(&self) -> Result<Vec<InstallationOperation>, ManagerError> {
        let mut statement = self.connection.prepare(
            "SELECT id, prefix_id, installer_path, installer_name, installer_type,
                    installer_size, installer_sha256, architecture, runtime_identity,
                    state, created_at, started_at, finished_at, exit_status,
                    output_summary, error_summary
             FROM installation_operations
             ORDER BY created_at DESC, id DESC
             LIMIT 50",
        )?;
        let rows = statement.query_map([], installation_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(ManagerError::from)
    }

    pub fn verify_installation_source(
        &self,
        id: &str,
    ) -> Result<InstallerInspection, ManagerError> {
        let expected: (String, String, String, u64, String, u64, u64, i64) = self.connection.query_row(
            "SELECT installer_path, installer_name, installer_type, installer_size,
                    installer_sha256, file_device, file_inode, file_modified_ns
             FROM installation_operations WHERE id = ?1",
            [id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            },
        )?;
        let inspection = crate::installers::inspect_installer(std::path::Path::new(&expected.0))?;
        if inspection.file_name != expected.1
            || inspection.installer_type != expected.2
            || inspection.size_bytes != expected.3
            || inspection.sha256 != expected.4
            || inspection.file_device != expected.5
            || inspection.file_inode != expected.6
            || inspection.file_modified_ns != expected.7
        {
            return Err(ManagerError::InvalidInput(
                "Installer changed after inspection; inspect it again before continuing.".to_owned(),
            ));
        }
        Ok(inspection)
    }

    pub fn queue_installation(&mut self, id: &str) -> Result<InstallationOperation, ManagerError> {
        let runtime_active: bool = self.connection.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM runtime_operations
                WHERE state IN ('starting', 'running', 'stopping')
             ) OR EXISTS(
                SELECT 1 FROM prefixes
                WHERE kind = 'managed' AND state = 'creating'
             ) OR EXISTS(
                SELECT 1 FROM installation_operations
                WHERE state IN ('queued', 'preparing-prefix', 'running', 'cancelling')
             )",
            [],
            |row| row.get(0),
        )?;
        if runtime_active {
            return Err(ManagerError::InvalidInput(
                "Another runtime operation is active; wait for it to finish before installing."
                    .to_owned(),
            ));
        }
        let changed = self.connection.execute(
            "UPDATE installation_operations SET state = 'queued'
             WHERE id = ?1 AND state = 'awaiting-confirmation'",
            [id],
        )?;
        if changed != 1 {
            return Err(ManagerError::InvalidInput(
                "Installation plan is no longer awaiting confirmation.".to_owned(),
            ));
        }
        self.get_installation(id)
    }

    pub fn transition_installation(
        &mut self,
        id: &str,
        from_state: &str,
        to_state: &str,
        exit_status: Option<i32>,
        output_summary: &str,
        error_summary: Option<&str>,
    ) -> Result<InstallationOperation, ManagerError> {
        if output_summary.len() > OUTPUT_MAX_BYTES
            || error_summary.is_some_and(|summary| summary.len() > ERROR_MAX_BYTES)
        {
            return Err(ManagerError::InvalidInput(
                "Installation diagnostic exceeded its storage limit.".to_owned(),
            ));
        }
        let valid = match (from_state, to_state) {
            ("awaiting-confirmation", "cancelled")
            | ("queued", "preparing-prefix")
            | ("queued", "running")
            | ("queued", "failed")
            | ("queued", "cancelled")
            | ("preparing-prefix", "running")
            | ("preparing-prefix", "failed")
            | ("preparing-prefix", "recovery-required")
            | ("running", "cancelling")
            | ("running", "succeeded")
            | ("running", "failed")
            | ("running", "timed-out")
            | ("running", "cancelled")
            | ("running", "needs-review")
            | ("running", "recovery-required")
            | ("cancelling", "cancelled")
            | ("cancelling", "failed")
            | ("cancelling", "timed-out")
            | ("cancelling", "recovery-required") => true,
            _ => false,
        };
        if !valid {
            return Err(ManagerError::InvalidInput(
                "Invalid installation-operation state transition.".to_owned(),
            ));
        }
        let terminal = matches!(
            to_state,
            "failed" | "cancelled" | "succeeded" | "timed-out" | "needs-review" | "recovery-required"
        );
        let changed = self.connection.execute(
            "UPDATE installation_operations
             SET state = ?3,
                 started_at = CASE WHEN ?3 IN ('preparing-prefix', 'running')
                                   THEN COALESCE(started_at, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
                                   ELSE started_at END,
                 finished_at = CASE WHEN ?4 THEN strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                                    ELSE finished_at END,
                 exit_status = COALESCE(?5, exit_status),
                 output_summary = ?6,
                 error_summary = ?7
             WHERE id = ?1 AND state = ?2",
            params![
                id,
                from_state,
                to_state,
                terminal,
                exit_status,
                output_summary,
                error_summary
            ],
        )?;
        if changed != 1 {
            return Err(ManagerError::InvalidInput(
                "Installation operation changed state concurrently.".to_owned(),
            ));
        }
        self.get_installation(id)
    }

    pub fn mark_running_installations_for_recovery(&mut self) -> Result<usize, ManagerError> {
        self.connection.execute(
            "UPDATE prefixes
             SET state = 'recovery-required',
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE kind = 'managed' AND state = 'ready'
               AND id IN (
                   SELECT prefix_id FROM installation_operations
                   WHERE state IN ('queued', 'preparing-prefix', 'running', 'cancelling')
               )",
            [],
        )?;
        let changed = self.connection.execute(
            "UPDATE installation_operations
             SET state = 'recovery-required',
                 finished_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                 error_summary = 'Application closed during installation; verify the target prefix before retrying.'
             WHERE state IN ('queued', 'preparing-prefix', 'running', 'cancelling')",
            [],
        )?;
        self.connection.execute(
            "UPDATE prefixes
             SET state = 'recovery-required',
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE kind = 'managed' AND state = 'ready'
               AND id IN (
                   SELECT prefix_id FROM runtime_operations
                   WHERE kind = 'uninstall'
                     AND state IN ('starting', 'running', 'stopping')
               )",
            [],
        )?;
        self.connection.execute(
            "UPDATE runtime_operations
             SET state = 'recovery-required',
                 finished_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                 error_summary = CASE
                     WHEN kind = 'uninstall'
                     THEN 'Application closed during uninstallation; verify the target prefix and application.'
                     ELSE 'Application closed while its runtime state was active; inspect the operation before retrying.'
                 END
             WHERE state IN ('starting', 'running', 'stopping')",
            [],
        )?;
        self.connection.execute(
            "UPDATE prefixes
             SET state = 'recovery-required',
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE kind = 'managed' AND state = 'creating'",
            [],
        )?;
        Ok(changed)
    }
}

fn managed_prefix_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ManagedPrefix> {
    let architecture: String = row.get(2)?;
    let architecture = parse_architecture(&architecture, 2)?;
    Ok(ManagedPrefix {
        id: row.get(0)?,
        relative_path: row.get(1)?,
        architecture,
        wine_version: row.get(3)?,
        owner_uid: row.get(4)?,
        state: row.get(5)?,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
        last_verified_at: row.get(8)?,
    })
}

fn installation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<InstallationOperation> {
    let architecture: String = row.get(7)?;
    let architecture = parse_architecture(&architecture, 7)?;
    Ok(InstallationOperation {
        id: row.get(0)?,
        prefix_id: row.get(1)?,
        installer_path: row.get(2)?,
        installer_name: row.get(3)?,
        installer_type: row.get(4)?,
        installer_size: row.get(5)?,
        installer_sha256: row.get(6)?,
        architecture,
        runtime_identity: row.get(8)?,
        state: row.get(9)?,
        created_at: row.get(10)?,
        started_at: row.get(11)?,
        finished_at: row.get(12)?,
        exit_status: row.get(13)?,
        output_summary: row.get(14)?,
        error_summary: row.get(15)?,
    })
}

fn parse_architecture(
    value: &str,
    column: usize,
) -> rusqlite::Result<ApplicationArchitecture> {
    match value {
        "win32" => Ok(ApplicationArchitecture::Win32),
        "win64" => Ok(ApplicationArchitecture::Win64),
        "unknown" => Ok(ApplicationArchitecture::Unknown),
        _ => Err(rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            format!("unsupported architecture: {value}").into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installers::inspect_installer;
    use rusqlite::Connection;
    use std::{fs, path::PathBuf};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "nextq-installation-test-{}-{}",
                std::process::id(),
                Uuid::new_v4()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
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

    #[test]
    fn reserves_only_explicit_arch_prefixes_and_preserves_failed_prefixes() {
        let mut db = database();
        assert!(db
            .reserve_managed_prefix(ApplicationArchitecture::Unknown, 1000, "wine")
            .is_err());
        let prefix = db
            .reserve_managed_prefix(ApplicationArchitecture::Win32, 1000, "10.0")
            .unwrap();
        assert_eq!(prefix.relative_path, format!("managed-prefixes/{}", prefix.id));
        assert_eq!(prefix.state, "creating");
        let failed = db
            .set_managed_prefix_state(&prefix.id, "creating", "recovery-required")
            .unwrap();
        assert_eq!(failed.state, "recovery-required");
        assert!(db
            .set_managed_prefix_state(&prefix.id, "recovery-required", "creating")
            .is_err());
    }

    #[test]
    fn installation_confirmation_is_bound_to_a_ready_prefix_and_unique_lock() {
        let temp = TestDirectory::new();
        let installer_path = temp.0.join("setup.exe");
        fs::write(&installer_path, b"installer").unwrap();
        let inspection = inspect_installer(&installer_path).unwrap();
        let mut db = database();
        let prefix = db
            .reserve_managed_prefix(ApplicationArchitecture::Win64, 1000, "10.0")
            .unwrap();
        assert!(db
            .prepare_installation(&inspection, &prefix.id, "image")
            .is_err());
        db.set_managed_prefix_state(&prefix.id, "creating", "ready")
            .unwrap();
        let first = db
            .prepare_installation(&inspection, &prefix.id, "localhost/runtime:1")
            .unwrap();
        assert_eq!(first.state, "awaiting-confirmation");
        assert_eq!(first.prefix_id, prefix.id);
        assert_eq!(first.installer_sha256, inspection.sha256);
        assert!(db
            .prepare_installation(&inspection, &prefix.id, "localhost/runtime:1")
            .is_err());
        let declined = db
            .transition_installation(
                &first.id,
                "awaiting-confirmation",
                "cancelled",
                None,
                "",
                None,
            )
            .unwrap();
        assert_eq!(declined.state, "cancelled");
        let retry = db
            .prepare_installation(&inspection, &prefix.id, "localhost/runtime:1")
            .unwrap();
        assert_eq!(retry.state, "awaiting-confirmation");
        assert!(db
            .prepare_installation(&inspection, &prefix.id, "localhost/runtime:1")
            .is_err());
        let queued = db.queue_installation(&retry.id).unwrap();
        assert_eq!(queued.state, "queued");
        let running = db
            .transition_installation(
                &retry.id,
                "queued",
                "running",
                None,
                "started",
                None,
            )
            .unwrap();
        assert_eq!(running.state, "running");
        let done = db
            .transition_installation(
                &retry.id,
                "running",
                "succeeded",
                Some(0),
                "completed",
                None,
            )
            .unwrap();
        assert_eq!(done.state, "succeeded");
        assert_eq!(done.exit_status, Some(0));
        let interrupted = db
            .prepare_installation(&inspection, &prefix.id, "localhost/runtime:1")
            .unwrap();
        db.queue_installation(&interrupted.id).unwrap();
        db.transition_installation(
            &interrupted.id,
            "queued",
            "running",
            None,
            "",
            None,
        )
        .unwrap();
        assert_eq!(db.mark_running_installations_for_recovery().unwrap(), 1);
        assert_eq!(db.get_installation(&interrupted.id).unwrap().state, "recovery-required");
        assert_eq!(db.get_managed_prefix(&prefix.id).unwrap().state, "recovery-required");
    }
}
