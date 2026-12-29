use crate::applications::ApplicationArchitecture;
use crate::{ManagerDb, ManagerError};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use uuid::Uuid;

const OUTPUT_MAX_BYTES: usize = 32 * 1024;
const ERROR_MAX_BYTES: usize = 2048;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeOperation {
    pub id: String,
    pub kind: String,
    pub application_id: Option<String>,
    pub prefix_id: Option<String>,
    pub architecture: ApplicationArchitecture,
    pub state: String,
    pub created_at: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub exit_status: Option<i32>,
    pub output_summary: String,
    pub error_summary: Option<String>,
}

impl ManagerDb {
    pub fn create_runtime_operation(
        &mut self,
        kind: &str,
        application_id: Option<&str>,
        prefix_id: Option<&str>,
        architecture: ApplicationArchitecture,
    ) -> Result<RuntimeOperation, ManagerError> {
        if !matches!(kind, "launch" | "uninstall")
            || architecture == ApplicationArchitecture::Unknown
        {
            return Err(ManagerError::InvalidInput(
                "Runtime operation kind or architecture is invalid.".to_owned(),
            ));
        }
        let app_id = application_id.ok_or_else(|| {
            ManagerError::InvalidInput("Runtime operation requires an application ID.".to_owned())
        })?;
        let application = self.get_application(app_id)?;
        if application.architecture != architecture {
            return Err(ManagerError::InvalidInput(
                "Runtime operation architecture does not match the application.".to_owned(),
            ));
        }
        if kind == "uninstall" {
            let target_prefix = prefix_id.ok_or_else(|| {
                ManagerError::InvalidInput(
                    "Wine uninstaller requires a managed prefix.".to_owned(),
                )
            })?;
            if application.prefix_id.as_deref() != Some(target_prefix)
                || !matches!(
                    application.discovery_source.as_str(),
                    "prefix-registry" | "start-menu"
                )
            {
                return Err(ManagerError::InvalidInput(
                    "Wine uninstaller can only open the application's own managed prefix."
                        .to_owned(),
                ));
            }
            let kind_and_state: Option<(String, String)> = self
                .connection
                .query_row(
                    "SELECT kind, state FROM prefixes WHERE id = ?1",
                    [target_prefix],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if kind_and_state.as_ref().map(|(kind, state)| (kind.as_str(), state.as_str()))
                != Some(("managed", "ready"))
            {
                return Err(ManagerError::InvalidInput(
                    "Wine uninstaller requires a ready managed prefix.".to_owned(),
                ));
            }
        }
        if application.discovery_state != "registered" {
            return Err(ManagerError::InvalidInput(
                "Runtime operation requires a registered application.".to_owned(),
            ));
        }
        let runtime_active: bool = self.connection.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM runtime_operations
                WHERE state IN ('starting', 'running', 'stopping')
             )",
            [],
            |row| row.get(0),
        )?;
        let installation_active: bool = self.connection.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM installation_operations
                WHERE state IN ('queued', 'preparing-prefix', 'running', 'cancelling')
             )",
            [],
            |row| row.get(0),
        )?;
        let prefix_creating: bool = self.connection.query_row(
            "SELECT EXISTS(
                SELECT 1 FROM prefixes
                WHERE kind = 'managed' AND state = 'creating'
             )",
            [],
            |row| row.get(0),
        )?;
        if runtime_active || installation_active || prefix_creating {
            return Err(ManagerError::InvalidInput(
                "Another runtime operation is active; wait for it to finish before starting a new one."
                    .to_owned(),
            ));
        }
        let id = Uuid::new_v4().to_string();
        self.connection.execute(
            "INSERT INTO runtime_operations
                (id, kind, application_id, prefix_id, architecture, state)
             VALUES (?1, ?2, ?3, ?4, ?5, 'starting')",
            params![id, kind, app_id, prefix_id, architecture.as_str()],
        )?;
        self.get_runtime_operation(&id)
    }

    pub fn get_runtime_operation(&self, id: &str) -> Result<RuntimeOperation, ManagerError> {
        self.connection
            .query_row(
                "SELECT id, kind, application_id, prefix_id, architecture, state,
                        created_at, started_at, finished_at, exit_status,
                        output_summary, error_summary
                 FROM runtime_operations WHERE id = ?1",
                [id],
                runtime_operation_from_row,
            )
            .optional()?
            .ok_or_else(|| {
                ManagerError::InvalidInput("Runtime operation was not found.".to_owned())
            })
    }

    pub fn list_runtime_operations(&self) -> Result<Vec<RuntimeOperation>, ManagerError> {
        let mut statement = self.connection.prepare(
            "SELECT id, kind, application_id, prefix_id, architecture, state,
                    created_at, started_at, finished_at, exit_status,
                    output_summary, error_summary
             FROM runtime_operations
             ORDER BY created_at DESC, id DESC
             LIMIT 50",
        )?;
        let rows = statement.query_map([], runtime_operation_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(ManagerError::from)
    }

    pub fn transition_runtime_operation(
        &mut self,
        id: &str,
        from_state: &str,
        to_state: &str,
        exit_status: Option<i32>,
        output_summary: &str,
        error_summary: Option<&str>,
    ) -> Result<RuntimeOperation, ManagerError> {
        if output_summary.len() > OUTPUT_MAX_BYTES
            || error_summary.is_some_and(|value| value.len() > ERROR_MAX_BYTES)
        {
            return Err(ManagerError::InvalidInput(
                "Runtime operation diagnostic exceeded its storage limit.".to_owned(),
            ));
        }
        let valid = matches!(
            (from_state, to_state),
            ("starting", "running")
                | ("starting", "stopping")
                | ("starting", "exited")
                | ("starting", "failed")
                    | ("starting", "needs-review")
                | ("starting", "recovery-required")
                | ("running", "stopping")
                | ("running", "exited")
                | ("running", "failed")
                | ("running", "needs-review")
                | ("running", "recovery-required")
                | ("stopping", "stopped")
                | ("stopping", "running")
                | ("stopping", "exited")
                | ("stopping", "failed")
                | ("stopping", "needs-review")
                | ("stopping", "recovery-required")
        );
        if !valid {
            return Err(ManagerError::InvalidInput(
                "Invalid runtime-operation state transition.".to_owned(),
            ));
        }
        let terminal = matches!(
            to_state,
            "stopped" | "exited" | "failed" | "needs-review" | "recovery-required"
        );
        let changed = self.connection.execute(
            "UPDATE runtime_operations
             SET state = ?3,
                 started_at = CASE WHEN ?3 IN ('running', 'stopping')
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
                "Runtime operation changed state concurrently.".to_owned(),
            ));
        }
        self.get_runtime_operation(id)
    }
}

fn runtime_operation_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<RuntimeOperation> {
    let architecture: String = row.get(4)?;
    let architecture = match architecture.as_str() {
        "win32" => ApplicationArchitecture::Win32,
        "win64" => ApplicationArchitecture::Win64,
        _ => {
            return Err(rusqlite::Error::FromSqlConversionFailure(
                4,
                rusqlite::types::Type::Text,
                format!("unsupported architecture: {architecture}").into(),
            ));
        }
    };
    Ok(RuntimeOperation {
        id: row.get(0)?,
        kind: row.get(1)?,
        application_id: row.get(2)?,
        prefix_id: row.get(3)?,
        architecture,
        state: row.get(5)?,
        created_at: row.get(6)?,
        started_at: row.get(7)?,
        finished_at: row.get(8)?,
        exit_status: row.get(9)?,
        output_summary: row.get(10)?,
        error_summary: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::applications::{InstallationType, NewApplication};
    use rusqlite::Connection;

    fn database() -> ManagerDb {
        ManagerDb::from_connection(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn new_application() -> NewApplication {
        NewApplication {
            name: "Example".to_owned(),
            description: None,
            publisher: None,
            version: None,
            icon_relpath: None,
            architecture: ApplicationArchitecture::Win64,
            installation_type: InstallationType::Existing,
            executable_relpath: "apps/example.exe".to_owned(),
            working_directory_relpath: None,
            launch_arguments: vec![],
        }
    }

    #[test]
    fn launch_operations_persist_exact_state_and_bound_history() {
        let mut db = database();
        let application = db.register_application(new_application()).unwrap();
        let operation = db
            .create_runtime_operation(
                "launch",
                Some(&application.id),
                None,
                ApplicationArchitecture::Win64,
            )
            .unwrap();
        assert_eq!(operation.state, "starting");
        assert!(db
            .create_runtime_operation(
                "launch",
                Some(&application.id),
                None,
                ApplicationArchitecture::Win64,
            )
            .is_err());
        assert!(db
            .reserve_managed_prefix(
                ApplicationArchitecture::Win64,
                unsafe { libc::geteuid() },
                "10.0",
            )
            .is_err());
        let running = db
            .transition_runtime_operation(
                &operation.id,
                "starting",
                "running",
                None,
                "",
                None,
            )
            .unwrap();
        assert_eq!(running.state, "running");
        let stopped = db
            .transition_runtime_operation(
                &operation.id,
                "running",
                "stopped",
                None,
                "",
                None,
            );
        assert!(stopped.is_err());
        let exiting = db
            .transition_runtime_operation(
                &operation.id,
                "running",
                "stopping",
                None,
                "",
                None,
            )
            .unwrap();
        assert_eq!(exiting.state, "stopping");
        let done = db
            .transition_runtime_operation(
                &operation.id,
                "stopping",
                "stopped",
                None,
                "",
                None,
            )
            .unwrap();
        assert_eq!(done.state, "stopped");
        assert_eq!(db.list_runtime_operations().unwrap().len(), 1);
    }
}
