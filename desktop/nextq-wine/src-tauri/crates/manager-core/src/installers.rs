use crate::ManagerError;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::Read,
    path::Path,
};

const DEFAULT_MAX_INSTALLER_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const HARD_MAX_INSTALLER_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerInspection {
    pub canonical_path: String,
    pub file_name: String,
    pub installer_type: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub file_device: u64,
    pub file_inode: u64,
    pub file_modified_ns: i64,
}

pub fn inspect_installer(selected_path: &Path) -> Result<InstallerInspection, ManagerError> {
    let max_size = configured_max_size()?;
    let selected_metadata = fs::symlink_metadata(selected_path).map_err(|error| {
        ManagerError::InvalidInput(format!("Cannot inspect selected installer: {error}"))
    })?;
    if selected_metadata.file_type().is_symlink() || !selected_metadata.is_file() {
        return Err(ManagerError::InvalidInput(
            "Installer must be a regular file and must not be a symlink.".to_owned(),
        ));
    }
    let canonical_path = selected_path.canonicalize().map_err(|error| {
        ManagerError::InvalidInput(format!("Cannot resolve selected installer: {error}"))
    })?;
    if !canonical_path.is_absolute() {
        return Err(ManagerError::InvalidInput(
            "Installer path must resolve to an absolute path.".to_owned(),
        ));
    }
    let file_name = canonical_path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && name.len() <= 255)
        .ok_or_else(|| ManagerError::InvalidInput("Installer filename is invalid.".to_owned()))?
        .to_owned();
    let extension = canonical_path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), "exe" | "msi") {
        return Err(ManagerError::InvalidInput(
            "Only local .exe and .msi installer files are supported.".to_owned(),
        ));
    }

    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let mut file = options.open(&canonical_path).map_err(|error| {
        ManagerError::InvalidInput(format!("Cannot open selected installer: {error}"))
    })?;
    let before = file.metadata().map_err(|error| {
        ManagerError::InvalidInput(format!("Cannot inspect opened installer: {error}"))
    })?;
    validate_file_metadata(&before, max_size)?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 1024 * 1024];
    let mut total = 0u64;
    loop {
        let count = file.read(&mut buffer).map_err(|error| {
            ManagerError::InvalidInput(format!("Cannot hash selected installer: {error}"))
        })?;
        if count == 0 {
            break;
        }
        total = total.saturating_add(count as u64);
        if total > max_size {
            return Err(ManagerError::InvalidInput(format!(
                "Installer exceeds the configured {max_size}-byte limit."
            )));
        }
        digest.update(&buffer[..count]);
    }
    let after = file.metadata().map_err(|error| {
        ManagerError::InvalidInput(format!("Cannot recheck opened installer: {error}"))
    })?;
    let path_after = fs::symlink_metadata(&canonical_path).map_err(|error| {
        ManagerError::InvalidInput(format!("Cannot recheck installer path: {error}"))
    })?;
    if path_after.file_type().is_symlink()
        || !same_file(&before, &after)
        || !same_file(&after, &path_after)
        || total != after.len()
    {
        return Err(ManagerError::InvalidInput(
            "Installer changed while it was being inspected.".to_owned(),
        ));
    }
    if total == 0 {
        return Err(ManagerError::InvalidInput(
            "Installer file is empty.".to_owned(),
        ));
    }
    let (file_device, file_inode) = file_identity(&after);
    Ok(InstallerInspection {
        canonical_path: canonical_path.to_string_lossy().into_owned(),
        file_name,
        installer_type: extension,
        size_bytes: total,
        sha256: format!("{:x}", digest.finalize()),
        file_device,
        file_inode,
        file_modified_ns: modified_ns(&after),
    })
}

pub fn verify_inspection(inspection: &InstallerInspection) -> Result<(), ManagerError> {
    let current = inspect_installer(Path::new(&inspection.canonical_path))?;
    if current.file_name != inspection.file_name
        || current.installer_type != inspection.installer_type
        || current.size_bytes != inspection.size_bytes
        || current.sha256 != inspection.sha256
        || current.file_device != inspection.file_device
        || current.file_inode != inspection.file_inode
        || current.file_modified_ns != inspection.file_modified_ns
    {
        return Err(ManagerError::InvalidInput(
            "Installer changed after inspection; inspect it again before continuing.".to_owned(),
        ));
    }
    Ok(())
}

fn configured_max_size() -> Result<u64, ManagerError> {
    let Ok(value) = std::env::var("NEXTQ_INSTALLER_MAX_BYTES") else {
        return Ok(DEFAULT_MAX_INSTALLER_BYTES);
    };
    let size = value.parse::<u64>().map_err(|_| {
        ManagerError::InvalidInput(
            "NEXTQ_INSTALLER_MAX_BYTES must be a positive integer byte count.".to_owned(),
        )
    })?;
    if size == 0 || size > HARD_MAX_INSTALLER_BYTES {
        return Err(ManagerError::InvalidInput(format!(
            "NEXTQ_INSTALLER_MAX_BYTES must be between 1 and {HARD_MAX_INSTALLER_BYTES}."
        )));
    }
    Ok(size)
}

fn validate_file_metadata(metadata: &fs::Metadata, max_size: u64) -> Result<(), ManagerError> {
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(ManagerError::InvalidInput(
            "Installer must be a non-empty regular file.".to_owned(),
        ));
    }
    if metadata.len() > max_size {
        return Err(ManagerError::InvalidInput(format!(
            "Installer exceeds the configured {max_size}-byte limit."
        )));
    }
    Ok(())
}

fn same_file(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    file_identity(left) == file_identity(right)
        && left.len() == right.len()
        && modified_ns(left) == modified_ns(right)
}

#[cfg(unix)]
fn file_identity(metadata: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (metadata.dev(), metadata.ino())
}

#[cfg(not(unix))]
fn file_identity(_: &fs::Metadata) -> (u64, u64) {
    (0, 0)
}

#[cfg(unix)]
fn modified_ns(metadata: &fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    metadata.mtime() * 1_000_000_000 + metadata.mtime_nsec()
}

#[cfg(not(unix))]
fn modified_ns(metadata: &fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|time| time.as_nanos().min(i64::MAX as u128) as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "nextq-installer-test-{}-{}",
                std::process::id(),
                uuid::Uuid::new_v4()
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

    #[test]
    fn inspects_supported_installer_and_verifies_its_identity() {
        let temp = TestDirectory::new();
        let path = temp.0.join("Example.MSI");
        fs::write(&path, b"installer fixture").unwrap();
        let inspection = inspect_installer(&path).unwrap();
        assert_eq!(inspection.installer_type, "msi");
        assert_eq!(inspection.size_bytes, 17);
        assert_eq!(
            inspection.sha256,
            "b97d800ba8d0420dc6a0342045a15a97d785bd61d4cf9902d0c334ba32ec188b"
        );
        verify_inspection(&inspection).unwrap();
    }

    #[test]
    fn rejects_unsupported_extensions_symlinks_and_changed_files() {
        let temp = TestDirectory::new();
        let unsupported = temp.0.join("archive.zip");
        fs::write(&unsupported, b"not an installer").unwrap();
        assert!(inspect_installer(&unsupported).is_err());

        let path = temp.0.join("setup.exe");
        fs::write(&path, b"original").unwrap();
        let link = temp.0.join("link.exe");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(inspect_installer(&link).is_err());

        let inspection = inspect_installer(&path).unwrap();
        let mut file = OpenOptions::new().write(true).open(&path).unwrap();
        file.write_all(b"changed!").unwrap();
        file.sync_all().unwrap();
        assert!(verify_inspection(&inspection).is_err());
    }

    #[test]
    fn rejects_oversized_and_empty_files() {
        let temp = TestDirectory::new();
        let empty = temp.0.join("empty.exe");
        fs::File::create(&empty).unwrap();
        assert!(inspect_installer(&empty).is_err());

        let large = temp.0.join("large.exe");
        let file = fs::File::create(&large).unwrap();
        file.set_len(DEFAULT_MAX_INSTALLER_BYTES + 1).unwrap();
        assert!(inspect_installer(&large).is_err());
    }
}
