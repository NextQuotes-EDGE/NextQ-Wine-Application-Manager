use crate::validation::{
    validate_optional_text, validate_relative_path, validate_text,
};
use crate::{ManagerDb, ManagerError};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_ARGUMENTS: usize = 128;
const MAX_ARGUMENT_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApplicationArchitecture {
    Win32,
    Win64,
    Unknown,
}

impl ApplicationArchitecture {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Win32 => "win32",
            Self::Win64 => "win64",
            Self::Unknown => "unknown",
        }
    }

    fn parse(value: &str) -> Result<Self, ManagerError> {
        match value {
            "win32" => Ok(Self::Win32),
            "win64" => Ok(Self::Win64),
            "unknown" => Ok(Self::Unknown),
            _ => Err(ManagerError::MigrationHistory(format!(
                "unsupported stored application architecture: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallationType {
    Portable,
    Existing,
}

impl InstallationType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Portable => "portable",
            Self::Existing => "existing",
        }
    }

    fn parse(value: &str) -> Result<Self, ManagerError> {
        match value {
            "portable" => Ok(Self::Portable),
            "existing" => Ok(Self::Existing),
            _ => Err(ManagerError::MigrationHistory(format!(
                "unsupported stored installation type: {value}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewApplication {
    pub name: String,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub icon_relpath: Option<String>,
    pub architecture: ApplicationArchitecture,
    pub installation_type: InstallationType,
    pub executable_relpath: String,
    pub working_directory_relpath: Option<String>,
    #[serde(default)]
    pub launch_arguments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Application {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub icon_relpath: Option<String>,
    pub architecture: ApplicationArchitecture,
    pub installation_type: InstallationType,
    pub discovery_source: String,
    pub discovery_state: String,
    pub prefix_id: Option<String>,
    pub runtime_version_id: Option<String>,
    pub executable_relpath: String,
    pub working_directory_relpath: Option<String>,
    pub launch_arguments: Vec<String>,
    pub network_allowed: bool,
    pub clipboard_allowed: bool,
    pub display_allowed: bool,
    pub installation_status: String,
    pub compatibility_status: String,
    pub created_at: String,
    pub updated_at: String,
    pub first_seen_at: String,
    pub last_seen_at: String,
}

impl ManagerDb {
    pub fn application_ids_for_prefix(&self, prefix_id: &str) -> Result<Vec<String>, ManagerError> {
        let mut statement = self.connection.prepare(
            "SELECT id FROM applications
             WHERE prefix_id = ?1 AND deleted_at IS NULL
             ORDER BY id",
        )?;
        let rows = statement.query_map([prefix_id], |row| row.get(0))?;
        rows.collect::<Result<Vec<_>, _>>().map_err(ManagerError::from)
    }

    pub fn register_application(
        &mut self,
        application: NewApplication,
    ) -> Result<Application, ManagerError> {
        validate_new_application(&application)?;
        let id = Uuid::new_v4().to_string();
        let arguments = serde_json::to_string(&application.launch_arguments)?;
        let identity_key = format!(
            "apps:{}",
            application.executable_relpath["apps/".len()..].to_ascii_lowercase()
        );
        self.connection.execute(
            "INSERT INTO applications (
                id, name, description, publisher, version, icon_relpath, architecture,
                installation_type, provenance, discovery_source, discovery_state, identity_key,
                executable_relpath, working_directory_relpath, launch_arguments_json,
                installation_status, compatibility_status
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'user', 'user', 'registered', ?9,
                       ?10, ?11, ?12, 'registered', 'unknown')",
            params![
                id,
                application.name.trim(),
                application.description,
                application.publisher,
                application.version,
                application.icon_relpath,
                application.architecture.as_str(),
                application.installation_type.as_str(),
                identity_key,
                application.executable_relpath,
                application.working_directory_relpath,
                arguments
            ],
        )?;
        self.get_application(&id)
    }

    pub fn get_application(&self, id: &str) -> Result<Application, ManagerError> {
        self.connection
            .query_row(
                &format!(
                    "{} WHERE id = ?1 AND deleted_at IS NULL",
                    APPLICATION_SELECT
                ),
                [id],
                application_from_row,
            )
            .optional()?
            .ok_or(ManagerError::ApplicationNotFound)
    }

    pub fn list_applications(&self, search: Option<&str>) -> Result<Vec<Application>, ManagerError> {
        if let Some(search) = search {
            validate_text("search", search, 256, true)?;
        }
        let mut statement = self.connection.prepare(&format!(
            "{APPLICATION_SELECT} WHERE deleted_at IS NULL
             AND (?1 IS NULL OR instr(lower(name), lower(?1)) > 0
                  OR instr(lower(COALESCE(publisher, '')), lower(?1)) > 0)
             ORDER BY name COLLATE NOCASE, id"
        ))?;
        let rows = statement.query_map([search], application_from_row)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(ManagerError::from)
    }

    pub fn update_application_metadata(
        &mut self,
        id: &str,
        name: &str,
        description: Option<&str>,
        publisher: Option<&str>,
        version: Option<&str>,
        icon_relpath: Option<&str>,
    ) -> Result<Application, ManagerError> {
        validate_text("name", name, 128, false)?;
        validate_optional_text("description", description, 4096)?;
        validate_optional_text("publisher", publisher, 256)?;
        validate_optional_text("version", version, 128)?;
        if let Some(icon) = icon_relpath {
            validate_relative_path("icon path", icon)?;
        }
        let changed = self.connection.execute(
            "UPDATE applications SET name = ?2, description = ?3, publisher = ?4,
                version = ?5, icon_relpath = ?6,
                user_overrides_json = json_set(user_overrides_json,
                    '$.name', 1, '$.description', 1, '$.publisher', 1,
                    '$.version', 1, '$.icon_relpath', 1),
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?1 AND deleted_at IS NULL",
            rusqlite::params![id, name.trim(), description, publisher, version, icon_relpath],
        )?;
        if changed == 0 {
            return Err(ManagerError::ApplicationNotFound);
        }
        self.get_application(id)
    }

    pub fn set_application_permissions(
        &mut self,
        id: &str,
        network_allowed: bool,
        clipboard_allowed: bool,
        display_allowed: bool,
        approved: bool,
    ) -> Result<Application, ManagerError> {
        let application = self.get_application(id)?;
        if application.discovery_state != "registered"
            || application.architecture == ApplicationArchitecture::Unknown
        {
            return Err(ManagerError::InvalidInput(
                "Permissions can only be configured for a registered application with a known architecture."
                    .to_owned(),
            ));
        }
        if clipboard_allowed && !display_allowed {
            return Err(ManagerError::InvalidInput(
                "Clipboard permission requires display permission.".to_owned(),
            ));
        }
        let granting = (network_allowed && !application.network_allowed)
            || (clipboard_allowed && !application.clipboard_allowed)
            || (display_allowed && !application.display_allowed);
        if granting && !approved {
            return Err(ManagerError::InvalidInput(
                "Granting application permissions requires explicit user confirmation.".to_owned(),
            ));
        }
        self.connection.execute(
            "UPDATE applications
             SET network_allowed = ?2, clipboard_allowed = ?3, display_allowed = ?4,
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                id,
                network_allowed,
                clipboard_allowed,
                display_allowed
            ],
        )?;
        self.get_application(id)
    }

    pub fn unregister_application(&mut self, id: &str) -> Result<(), ManagerError> {
        let changed = self.connection.execute(
            "UPDATE applications
             SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?1 AND deleted_at IS NULL",
            [id],
        )?;
        if changed == 0 {
            return Err(ManagerError::ApplicationNotFound);
        }
        Ok(())
    }

    pub fn approve_managed_application(
        &mut self,
        id: &str,
        approved: bool,
    ) -> Result<Application, ManagerError> {
        if !approved {
            return Err(ManagerError::InvalidInput(
                "Application approval requires explicit user confirmation.".to_owned(),
            ));
        }
        let application = self.get_application(id)?;
        let in_managed_prefix = match (
            application.prefix_id.as_deref(),
            application.discovery_source.as_str(),
        ) {
            (Some(prefix_id), "prefix-registry" | "start-menu") => {
                self.connection
                    .query_row(
                        "SELECT kind FROM prefixes WHERE id = ?1 AND state = 'ready'",
                        [prefix_id],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?
                    .is_some_and(|kind| kind == "managed")
                    && application.executable_relpath.starts_with("drive_c/")
            }
            _ => false,
        };
        let in_managed_apps = application.discovery_source == "managed-apps"
            && application.executable_relpath.starts_with("apps/");
        if (!in_managed_apps && !in_managed_prefix)
            || application.discovery_state != "needs-review"
            || application.architecture == ApplicationArchitecture::Unknown
        {
            return Err(ManagerError::InvalidInput(
                "Only a reviewed managed executable with a known architecture can be approved."
                    .to_owned(),
            ));
        }
        self.connection.execute(
            "UPDATE applications
             SET discovery_state = 'registered',
                 user_overrides_json = json_set(user_overrides_json, '$.approved', 1),
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?1 AND deleted_at IS NULL",
            [id],
        )?;
        self.get_application(id)
    }
}

fn validate_new_application(application: &NewApplication) -> Result<(), ManagerError> {
    validate_text("name", &application.name, 128, false)?;
    validate_optional_text("description", application.description.as_deref(), 4096)?;
    validate_optional_text("publisher", application.publisher.as_deref(), 256)?;
    validate_optional_text("version", application.version.as_deref(), 128)?;
    validate_relative_path("executable path", &application.executable_relpath)?;
    if !application.executable_relpath.starts_with("apps/") {
        return Err(ManagerError::InvalidInput(
            "executable path must be inside managed apps storage".to_owned(),
        ));
    }
    if let Some(icon) = application.icon_relpath.as_deref() {
        validate_relative_path("icon path", icon)?;
    }
    if let Some(directory) = application.working_directory_relpath.as_deref() {
        validate_relative_path("working directory", directory)?;
    }
    if application.launch_arguments.len() > MAX_ARGUMENTS
        || application.launch_arguments.iter().any(|argument| {
            argument.len() > MAX_ARGUMENT_BYTES || argument.contains('\0')
        })
    {
        return Err(ManagerError::InvalidInput(
            "launch arguments exceed the allowed count or size".to_owned(),
        ));
    }
    Ok(())
}

const APPLICATION_SELECT: &str = "
    SELECT id, name, description, publisher, version, icon_relpath, architecture,
           installation_type, discovery_source, discovery_state, prefix_id, runtime_version_id,
           executable_relpath, working_directory_relpath, launch_arguments_json,
           network_allowed, clipboard_allowed, display_allowed,
           installation_status, compatibility_status, created_at, updated_at,
           first_seen_at, last_seen_at
    FROM applications";

fn application_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Application> {
    let architecture: String = row.get(6)?;
    let installation_type: String = row.get(7)?;
    let arguments_json: String = row.get(14)?;
    let architecture = ApplicationArchitecture::parse(&architecture)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(
            6,
            rusqlite::types::Type::Text,
            Box::new(error),
        ))?;
    let installation_type = InstallationType::parse(&installation_type)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(
            7,
            rusqlite::types::Type::Text,
            Box::new(error),
        ))?;
    let launch_arguments = serde_json::from_str(&arguments_json)
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(
            14,
            rusqlite::types::Type::Text,
            Box::new(error),
        ))?;
    let network_allowed = row.get::<_, bool>(15)?;
    let clipboard_allowed = row.get::<_, bool>(16)?;
    let display_allowed = row.get::<_, bool>(17)?;
    Ok(Application {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        publisher: row.get(3)?,
        version: row.get(4)?,
        icon_relpath: row.get(5)?,
        architecture,
        installation_type,
        discovery_source: row.get(8)?,
        discovery_state: row.get(9)?,
        prefix_id: row.get(10)?,
        runtime_version_id: row.get(11)?,
        executable_relpath: row.get(12)?,
        working_directory_relpath: row.get(13)?,
        launch_arguments,
        network_allowed,
        clipboard_allowed,
        display_allowed,
        installation_status: row.get(18)?,
        compatibility_status: row.get(19)?,
        created_at: row.get(20)?,
        updated_at: row.get(21)?,
        first_seen_at: row.get(22)?,
        last_seen_at: row.get(23)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn database() -> ManagerDb {
        ManagerDb::from_connection(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn application(name: &str) -> NewApplication {
        NewApplication {
            name: name.to_owned(),
            description: Some("A Windows program".to_owned()),
            publisher: None,
            version: None,
            icon_relpath: None,
            architecture: ApplicationArchitecture::Win64,
            installation_type: InstallationType::Portable,
            executable_relpath: "apps/example.exe".to_owned(),
            working_directory_relpath: None,
            launch_arguments: vec!["--safe".to_owned(), "two words".to_owned()],
        }
    }

    #[test]
    fn registers_searches_updates_and_soft_unregisters() {
        let mut db = database();
        let app = db.register_application(application("Example App")).unwrap();
        assert!(!app.network_allowed);
        assert!(!app.clipboard_allowed);
        assert!(app.display_allowed);
        assert_eq!(app.discovery_source, "user");
        assert_eq!(app.discovery_state, "registered");
        assert_eq!(app.launch_arguments, ["--safe", "two words"]);
        assert_eq!(db.list_applications(Some("example")).unwrap().len(), 1);
        assert_eq!(db.list_applications(Some("absent")).unwrap().len(), 0);

        let updated = db
            .update_application_metadata(
                &app.id,
                "Renamed",
                Some("Updated description"),
                None,
                Some("2.0"),
                None,
            )
            .unwrap();
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.version.as_deref(), Some("2.0"));

        db.unregister_application(&app.id).unwrap();
        assert!(db.list_applications(None).unwrap().is_empty());
        assert!(matches!(
            db.get_application(&app.id),
            Err(ManagerError::ApplicationNotFound)
        ));
    }

    #[test]
    fn permission_grants_require_confirmation_and_revocation_does_not() {
        let mut db = database();
        let app = db.register_application(application("Example App")).unwrap();
        assert!(db
            .set_application_permissions(&app.id, true, false, true, false)
            .is_err());
        assert!(db
            .set_application_permissions(&app.id, true, true, false, true)
            .is_err());
        let granted = db
            .set_application_permissions(&app.id, true, true, true, true)
            .unwrap();
        assert!(granted.network_allowed);
        assert!(granted.clipboard_allowed);
        assert!(granted.display_allowed);
        let revoked = db
            .set_application_permissions(&app.id, false, false, false, false)
            .unwrap();
        assert!(!revoked.network_allowed);
        assert!(!revoked.clipboard_allowed);
        assert!(!revoked.display_allowed);
    }

    #[test]
    fn rejects_path_traversal_and_preserves_structured_arguments() {
        let mut db = database();
        let mut invalid = application("Bad App");
        invalid.executable_relpath = "../outside.exe".to_owned();
        assert!(matches!(
            db.register_application(invalid),
            Err(ManagerError::InvalidInput(_))
        ));

        let app = db.register_application(application("Good App")).unwrap();
        assert_eq!(app.launch_arguments, ["--safe", "two words"]);
        assert!(!app.launch_arguments.join(" ").contains("sh -c"));
    }

    #[test]
    fn rejects_excessive_or_nul_containing_arguments() {
        let mut db = database();
        let mut invalid = application("Bad Arguments");
        invalid.launch_arguments = vec!["a\0b".to_owned()];
        assert!(db.register_application(invalid).is_err());
    }

    #[test]
    fn approval_requires_confirmation_and_only_accepts_known_managed_executables() {
        let mut db = database();
        let app = db.register_application(application("Existing")).unwrap();
        assert!(db.approve_managed_application(&app.id, false).is_err());
        db.connection.execute(
            "UPDATE applications SET discovery_source = 'managed-apps',
                discovery_state = 'needs-review' WHERE id = ?1",
            [&app.id],
        ).unwrap();

        let approved = db.approve_managed_application(&app.id, true).unwrap();
        assert_eq!(approved.discovery_state, "registered");
        let overrides: String = db.connection.query_row(
            "SELECT user_overrides_json FROM applications WHERE id = ?1",
            [&app.id],
            |row| row.get(0),
        ).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&overrides).unwrap()["approved"],
            1
        );
    }
}
