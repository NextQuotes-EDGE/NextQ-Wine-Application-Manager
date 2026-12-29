use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;
use thiserror::Error;

const CURRENT_SCHEMA_VERSION: i64 = 4;
const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../migrations/001_initial.sql")),
    (2, include_str!("../migrations/002_discovery.sql")),
    (3, include_str!("../migrations/003_installations.sql")),
    (4, include_str!("../migrations/004_lifecycle.sql")),
];

#[derive(Debug, Error)]
pub enum ManagerError {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("database migration {0} has a checksum mismatch")]
    MigrationChecksumMismatch(i64),
    #[error("database migration history is inconsistent: {0}")]
    MigrationHistory(String),
    #[error("database schema version {0} is newer than this application supports")]
    NewerSchema(i64),
    #[error("application was not found")]
    ApplicationNotFound,
}

pub struct ManagerDb {
    pub(crate) connection: Connection,
}

impl ManagerDb {
    pub fn open(path: &Path) -> Result<Self, ManagerError> {
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_FULL_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let connection = Connection::open_with_flags(path, flags)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "FULL")?;
        migrate(&connection)?;
        Ok(Self { connection })
    }

    #[cfg(test)]
    pub(crate) fn from_connection(connection: Connection) -> Result<Self, ManagerError> {
        connection.pragma_update(None, "foreign_keys", "ON")?;
        migrate(&connection)?;
        Ok(Self { connection })
    }
}

fn migration_checksum(sql: &str) -> String {
    format!("{:x}", Sha256::digest(sql.as_bytes()))
}

fn migrate(connection: &Connection) -> Result<(), ManagerError> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            checksum TEXT NOT NULL,
            applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
        );",
    )?;

    let mut current_version: i64 =
        connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current_version > CURRENT_SCHEMA_VERSION {
        return Err(ManagerError::NewerSchema(current_version));
    }

    let recorded_count: i64 =
        connection.query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| row.get(0))?;
    if recorded_count != current_version {
        return Err(ManagerError::MigrationHistory(format!(
            "user_version is {current_version}, but {recorded_count} migrations are recorded"
        )));
    }

    for (version, sql) in MIGRATIONS {
        let checksum = migration_checksum(sql);
        if *version <= current_version {
            let recorded = connection
                .query_row(
                    "SELECT checksum FROM schema_migrations WHERE version = ?1",
                    [version],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .ok_or_else(|| {
                    ManagerError::MigrationHistory(format!(
                        "migration {version} is missing from migration history"
                    ))
                })?;
            if recorded != checksum {
                return Err(ManagerError::MigrationChecksumMismatch(*version));
            }
            continue;
        }

        if *version != current_version + 1 {
            return Err(ManagerError::MigrationHistory(format!(
                "expected migration {}, found {version}",
                current_version + 1
            )));
        }

        let transaction = Transaction::new_unchecked(connection, TransactionBehavior::Immediate)?;
        transaction.execute_batch(sql)?;
        transaction.execute(
            "INSERT INTO schema_migrations (version, checksum) VALUES (?1, ?2)",
            (version, checksum),
        )?;
        transaction.pragma_update(None, "user_version", version)?;
        transaction.commit()?;
        current_version = *version;
    }

    if current_version != CURRENT_SCHEMA_VERSION {
        return Err(ManagerError::MigrationHistory(format!(
            "database stopped at schema {current_version}, expected {CURRENT_SCHEMA_VERSION}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::{fs, path::PathBuf};

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "nextq-manager-migration-test-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4()
            ));
            fs::create_dir(&path).unwrap();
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

    #[test]
    fn fresh_database_migrates_and_reopens_without_changing_version() {
        let connection = Connection::open_in_memory().unwrap();
        let db = ManagerDb::from_connection(connection).unwrap();
        let version: i64 = db
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);

        let connection = db.connection;
        migrate(&connection).unwrap();
        let recorded: i64 = connection
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(recorded, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn migration_checksum_changes_are_rejected() {
        let connection = Connection::open_in_memory().unwrap();
        let db = ManagerDb::from_connection(connection).unwrap();
        db.connection
            .execute(
                "UPDATE schema_migrations SET checksum = 'tampered' WHERE version = 1",
                [],
            )
            .unwrap();

        assert!(matches!(
            migrate(&db.connection),
            Err(ManagerError::MigrationChecksumMismatch(1))
        ));
    }

    #[test]
    fn upgrades_existing_file_database_without_losing_applications() {
        let temp = TestDirectory::new();
        let path = temp.path().join("manager.sqlite3");
        let connection = Connection::open(&path).unwrap();
        connection.execute_batch(MIGRATIONS[0].1).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    checksum TEXT NOT NULL,
                    applied_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
                 );",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO schema_migrations (version, checksum) VALUES (1, ?1)",
                [migration_checksum(MIGRATIONS[0].1)],
            )
            .unwrap();
        connection
            .pragma_update(None, "user_version", 1)
            .unwrap();
        connection
            .execute(
                "INSERT INTO applications (
                    id, name, architecture, installation_type, provenance,
                    executable_relpath, installation_status, compatibility_status
                 ) VALUES ('existing-app', 'Existing App', 'win64', 'portable', 'user',
                           'apps/existing.exe', 'registered', 'unknown')",
                [],
            )
            .unwrap();
        drop(connection);

        let db = ManagerDb::open(&path).unwrap();
        let application = db.get_application("existing-app").unwrap();
        assert_eq!(application.name, "Existing App");
        assert_eq!(application.discovery_source, "user");
        assert_eq!(application.discovery_state, "registered");
        assert_eq!(application.executable_relpath, "apps/existing.exe");
        let version: i64 = db
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn future_database_versions_are_rejected() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION + 1)
            .unwrap();

        assert!(matches!(
            ManagerDb::from_connection(connection),
            Err(ManagerError::NewerSchema(version))
                if version == CURRENT_SCHEMA_VERSION + 1
        ));
    }
}
