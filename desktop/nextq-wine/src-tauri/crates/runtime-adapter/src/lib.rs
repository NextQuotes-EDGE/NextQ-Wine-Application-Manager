use serde::Serialize;
use std::{
    env,
    fs::{self, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    time::{sleep, timeout},
};

const DEFAULT_IMAGE: &str = "localhost/parrot-wine32:1.1.0";
const PROJECT_VERSION: &str = "1.1.0";
const WINE_VERSION: &str = "10.0~repack-6";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_DIAGNOSTIC_LENGTH: usize = 360;
const MAX_OPERATION_OUTPUT: usize = 32 * 1024;
const INSTALLATION_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeStatusCode {
    Compatible,
    ImageMissing,
    PodmanUnavailable,
    NotRootless,
    Incompatible,
    ProbeFailed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    pub status: RuntimeStatusCode,
    pub title: String,
    pub detail: String,
    pub image: String,
    pub podman_version: Option<String>,
    pub wine_version: Option<String>,
    pub rootless: Option<bool>,
}

struct CommandOutput {
    stdout: String,
    stderr: String,
    success: bool,
}

fn configured_image() -> String {
    env::var("NEXTQ_WINE_IMAGE").unwrap_or_else(|_| DEFAULT_IMAGE.to_owned())
}

fn valid_image_reference(image: &str) -> bool {
    !image.is_empty()
        && image.len() <= 256
        && image
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:/@-".contains(&byte))
}

fn diagnostic(output: &CommandOutput) -> String {
    let text = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    let mut safe = text.chars().take(MAX_DIAGNOSTIC_LENGTH).collect::<String>();
    if text.chars().count() > MAX_DIAGNOSTIC_LENGTH {
        safe.push_str("…");
    }
    if safe.is_empty() {
        "The local runtime probe returned no diagnostic.".to_owned()
    } else {
        safe
    }
}

async fn run_podman(args: &[&str]) -> Result<CommandOutput, String> {
    let mut command = Command::new("podman");
    command
        .arg("--remote=false")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = timeout(COMMAND_TIMEOUT, command.output())
        .await
        .map_err(|_| "Podman probe exceeded the 10-second timeout.".to_owned())?
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                "Podman executable was not found on PATH.".to_owned()
            } else {
                format!("Could not run local Podman: {error}")
            }
        })?;

    Ok(CommandOutput {
        stdout: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        success: output.status.success(),
    })
}

fn status(
    code: RuntimeStatusCode,
    title: &str,
    detail: String,
    image: &str,
    podman_version: Option<String>,
    wine_version: Option<String>,
    rootless: Option<bool>,
) -> RuntimeStatus {
    RuntimeStatus {
        status: code,
        title: title.to_owned(),
        detail,
        image: image.to_owned(),
        podman_version,
        wine_version,
        rootless,
    }
}

fn identity_matches(identity: &str, uid: &str, gid: &str, cgroups_version: &str) -> bool {
    let fields = identity.split('|').collect::<Vec<_>>();
    fields.len() == 8
        && fields[0] == "amd64"
        && fields[1] == format!("{uid}:{gid}")
        && fields[2] == "true"
        && fields[3] == PROJECT_VERSION
        && fields[4] == WINE_VERSION
        && fields[5] == "amd64"
        && fields[6] == uid
        && fields[7] == gid
        && cgroups_version.trim() == "v2"
}

pub async fn discover_runtime_status() -> RuntimeStatus {
    let image = configured_image();
    if !valid_image_reference(&image) {
        return status(
            RuntimeStatusCode::Incompatible,
            "Invalid runtime image reference",
            "NEXTQ_WINE_IMAGE contains unsupported characters or exceeds 256 bytes.".to_owned(),
            &image,
            None,
            None,
            None,
        );
    }

    let version = match run_podman(&["--version"]).await {
        Ok(output) if output.success => output.stdout,
        Ok(output) => {
            return status(
                RuntimeStatusCode::ProbeFailed,
                "Podman version check failed",
                diagnostic(&output),
                &image,
                None,
                None,
                None,
            );
        }
        Err(error) if error.contains("not found") => {
            return status(
                RuntimeStatusCode::PodmanUnavailable,
                "Podman not found",
                error,
                &image,
                None,
                None,
                None,
            );
        }
        Err(error) => {
            return status(
                RuntimeStatusCode::ProbeFailed,
                "Podman version check failed",
                error,
                &image,
                None,
                None,
                None,
            );
        }
    };

    let host = match run_podman(&[
        "info",
        "--format",
        "{{.Host.Security.Rootless}}|{{.Host.CgroupsVersion}}",
    ])
    .await
    {
        Ok(output) if output.success => output.stdout,
        Ok(output) => {
            return status(
                RuntimeStatusCode::ProbeFailed,
                "Podman engine unavailable",
                diagnostic(&output),
                &image,
                Some(version),
                None,
                None,
            );
        }
        Err(error) => {
            return status(
                RuntimeStatusCode::ProbeFailed,
                "Podman engine unavailable",
                error,
                &image,
                Some(version),
                None,
                None,
            );
        }
    };

    let Some((rootless_text, cgroups_version)) = host.split_once('|') else {
        return status(
            RuntimeStatusCode::ProbeFailed,
            "Podman returned unexpected engine data",
            "The fixed-format rootless probe did not return the expected fields.".to_owned(),
            &image,
            Some(version),
            None,
            None,
        );
    };
    let rootless = rootless_text.trim() == "true";
    if !rootless {
        return status(
            RuntimeStatusCode::NotRootless,
            "Rootless Podman required",
            "The detected Podman engine is not rootless. No runtime changes were made.".to_owned(),
            &image,
            Some(version),
            None,
            Some(false),
        );
    }

    let identity = match run_podman(&[
        "image",
        "inspect",
        "--format",
        "{{.Architecture}}|{{.Config.User}}|{{index .Config.Labels \"io.parrot-wine32.managed\"}}|{{index .Config.Labels \"io.parrot-wine32.version\"}}|{{index .Config.Labels \"io.parrot-wine32.wine-version\"}}|{{index .Config.Labels \"io.parrot-wine32.arch\"}}|{{index .Config.Labels \"io.parrot-wine32.uid\"}}|{{index .Config.Labels \"io.parrot-wine32.gid\"}}",
        &image,
    ])
    .await
    {
        Ok(output) if output.success => output.stdout,
        Ok(output) => {
            let detail = diagnostic(&output);
            let normalized = detail.to_ascii_lowercase();
            let code = if normalized.contains("no such image")
                || normalized.contains("no such object")
                || normalized.contains("not known")
                || normalized.contains("does not exist")
            {
                RuntimeStatusCode::ImageMissing
            } else {
                RuntimeStatusCode::ProbeFailed
            };
            let title = if code == RuntimeStatusCode::ImageMissing {
                "Wine runtime image not found"
            } else {
                "Could not inspect runtime image"
            };
            return status(code, title, detail, &image, Some(version), None, Some(true));
        }
        Err(error) => {
            return status(
                RuntimeStatusCode::ProbeFailed,
                "Could not inspect runtime image",
                error,
                &image,
                Some(version),
                None,
                Some(true),
            );
        }
    };

    let fields = identity.split('|').collect::<Vec<_>>();
    // The FFI getters only read the effective IDs of this same unprivileged process.
    let uid = unsafe { libc::geteuid() }.to_string();
    let gid = unsafe { libc::getegid() }.to_string();
    let compatible = identity_matches(&identity, &uid, &gid, cgroups_version);

    if compatible {
        status(
            RuntimeStatusCode::Compatible,
            "Runtime identity matches",
            "Local rootless Podman and image labels match the expected amd64 Wine runtime. Package contents, cgroup controllers, and runnable health are not verified.".to_owned(),
            &image,
            Some(version),
            Some(WINE_VERSION.to_owned()),
            Some(true),
        )
    } else {
        status(
            RuntimeStatusCode::Incompatible,
            "Runtime identity needs attention",
            "The local image labels, architecture, configured user, or cgroups v2 check do not match the expected runtime. No container was started and no prefix was opened.".to_owned(),
            &image,
            Some(version),
            fields.get(4).map(|value| (*value).to_owned()),
            Some(true),
        )
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub launched: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimePermissions {
    pub network: bool,
    pub clipboard: bool,
    pub display: bool,
}

impl Default for RuntimePermissions {
    fn default() -> Self {
        Self {
            network: false,
            clipboard: false,
            display: true,
        }
    }
}

pub fn runtime_data_root() -> Result<PathBuf, String> {
    if let Ok(data) = env::var("XDG_DATA_HOME") {
        if !data.is_empty() && Path::new(&data).is_absolute() {
            return Ok(PathBuf::from(data).join("parrot-wine32"));
        }
    }
    let home = env::var("HOME").map_err(|_| "HOME is not set; runtime paths cannot be resolved.".to_owned())?;
    if !Path::new(&home).is_absolute() {
        return Err("HOME must be an absolute path to resolve runtime paths.".to_owned());
    }
    Ok(PathBuf::from(home).join(".local/share/parrot-wine32"))
}

fn launcher_path() -> Result<PathBuf, String> {
    if let Ok(path) = env::var("PARROT_WINE32_LAUNCHER") {
        if !Path::new(&path).is_absolute() {
            return Err("PARROT_WINE32_LAUNCHER must be an absolute path.".to_owned());
        }
        return Ok(PathBuf::from(path));
    }
    let home = env::var("HOME").map_err(|_| "HOME is not set; launcher path cannot be resolved.".to_owned())?;
    if !Path::new(&home).is_absolute() {
        return Err("HOME must be an absolute path to resolve the launcher path.".to_owned());
    }
    Ok(PathBuf::from(home).join(".local/bin/parrot-wine32"))
}

pub fn validate_launch_request(
    executable_relpath: &str,
    architecture: &str,
    arguments: &[String],
) -> Result<(PathBuf, &'static str), String> {
    if executable_relpath.is_empty()
        || !executable_relpath.starts_with("apps/")
        || executable_relpath.contains('\\')
        || executable_relpath.contains('\0')
        || executable_relpath.chars().any(char::is_control)
        || executable_relpath.starts_with('/')
    {
        return Err("Application executable path must be a safe relative path.".to_owned());
    }
    let path = Path::new(executable_relpath);
    if path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::CurDir
        )
    }) {
        return Err("Application executable path contains an unsafe component.".to_owned());
    }
    validate_arguments(arguments)?;
    let arch = architecture_flag(architecture)?;
    Ok((path.to_path_buf(), arch))
}

pub fn managed_executable_exists(
    prefix_id: &str,
    executable_relpath: &str,
    architecture: &str,
) -> Result<bool, String> {
    if !valid_operation_id(prefix_id) {
        return Err("Managed prefix ID must be a UUID.".to_owned());
    }
    architecture_flag(architecture)?;
    let relative = validate_managed_executable_path(executable_relpath)?;
    let root = runtime_data_root()?;
    verify_private_directory(&root, "runtime data")?;
    verify_managed_prefix(&root, prefix_id, architecture)?;
    let prefix = root.join("managed-prefixes").join(prefix_id);
    let mut current = prefix;
    let components = relative.components().collect::<Vec<_>>();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(component) = component else {
            return Err("Managed executable path contains an unsafe component.".to_owned());
        };
        current.push(component);
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(format!("Could not inspect managed executable: {error}")),
        };
        if metadata.file_type().is_symlink() {
            return Err("Managed executable path must not contain symlinks.".to_owned());
        }
        let last = index + 1 == components.len();
        if (last && (!metadata.is_file() || !owned_file(&metadata)))
            || (!last && !metadata.is_dir())
        {
            return Err("Managed executable path contains an invalid filesystem entry.".to_owned());
        }
    }
    Ok(true)
}

    pub fn valid_operation_id(value: &str) -> bool {
        let bytes = value.as_bytes();
        bytes.len() == 36
            && [8, 13, 18, 23].iter().all(|index| bytes[*index] == b'-')
            && bytes.iter().enumerate().all(|(index, byte)| {
                [8, 13, 18, 23].contains(&index) || byte.is_ascii_hexdigit()
            })
    }

    pub fn validate_managed_executable_path(value: &str) -> Result<PathBuf, String> {
        if value.is_empty()
            || value.len() > 4096
            || value.starts_with('/')
            || value.contains('\\')
            || value.contains(':')
            || value.chars().any(char::is_control)
        {
            return Err("Managed-prefix executable path must be a safe relative path.".to_owned());
        }
        let path = Path::new(value);
        if path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
            || !value.starts_with("drive_c/")
        {
            return Err("Managed-prefix executable must be inside drive_c with no traversal.".to_owned());
        }
        Ok(path.to_path_buf())
    }

    pub async fn create_managed_prefix(prefix_id: &str, architecture: &str) -> Result<(), String> {
        if !valid_operation_id(prefix_id) {
            return Err("Managed prefix ID must be a UUID.".to_owned());
        }
        let arch = architecture_flag(architecture)?;
        let root = runtime_data_root()?;
        verify_private_directory(&root, "runtime data")?;
        let launcher = launcher_path()?;
        verify_launcher(&launcher)?;
        let result = run_launcher(
            &launcher,
            &[
                "--create-managed-prefix",
                prefix_id,
                "--operation-id",
                prefix_id,
                arch,
            ],
            Some(Duration::from_secs(10 * 60)),
            Some(prefix_id),
            false,
        )
        .await?;
        if result.exit_code != Some(0) {
            return Err(format!(
                "Managed prefix creation failed: {}",
                diagnostic_result(&result)
            ));
        }
        verify_managed_prefix(&root, prefix_id, architecture)?;
        Ok(())
    }

    pub async fn launch_managed_application(
        prefix_id: &str,
        executable_relpath: &str,
        architecture: &str,
        arguments: &[String],
    ) -> Result<LaunchResult, String> {
        launch_managed_application_with_permissions(
            prefix_id,
            executable_relpath,
            architecture,
            arguments,
            None,
            RuntimePermissions::default(),
        )
        .await
    }

    pub async fn launch_managed_application_with_permissions(
        prefix_id: &str,
        executable_relpath: &str,
        architecture: &str,
        arguments: &[String],
        operation_id: Option<&str>,
        permissions: RuntimePermissions,
    ) -> Result<LaunchResult, String> {
        if !valid_operation_id(prefix_id) {
            return Err("Managed prefix ID must be a UUID.".to_owned());
        }
        if operation_id.is_some_and(|id| !valid_operation_id(id)) {
            return Err("Runtime operation ID must be a UUID.".to_owned());
        }
        if permissions.clipboard && !permissions.display {
            return Err("Clipboard permission requires display permission.".to_owned());
        }
        validate_arguments(arguments)?;
        let arch = architecture_flag(architecture)?;
        let relative = validate_managed_executable_path(executable_relpath)?;
        let root = runtime_data_root()?;
        verify_private_directory(&root, "runtime data")?;
        verify_managed_prefix(&root, prefix_id, architecture)?;
        let prefix = root.join("managed-prefixes").join(prefix_id);
        verify_regular_beneath(&prefix, &relative)?;
        let launcher = launcher_path()?;
        verify_launcher(&launcher)?;
        let mut args = vec![
            "--managed-prefix".to_owned(),
            prefix_id.to_owned(),
            "--no-exchange".to_owned(),
            arch.to_owned(),
        ];
        if let Some(operation_id) = operation_id {
            args.splice(
                0..0,
                ["--operation-id".to_owned(), operation_id.to_owned()],
            );
        }
        if permissions.network {
            args.splice(0..0, ["--allow-network".to_owned()]);
        }
        if permissions.clipboard {
            args.splice(0..0, ["--clipboard".to_owned()]);
        }
        if !permissions.display {
            args.splice(0..0, ["--no-display".to_owned()]);
        }
        args.push(executable_relpath.to_owned());
        args.extend(arguments.iter().cloned());
        let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
        run_launcher(&launcher, &refs, None, operation_id, true).await
    }

    pub async fn install_application(
        operation_id: &str,
        prefix_id: &str,
        staged_installer: &Path,
        installer_type: &str,
        architecture: &str,
    ) -> Result<LaunchResult, String> {
        if !valid_operation_id(operation_id) || !valid_operation_id(prefix_id) {
            return Err("Installation and managed prefix IDs must be UUIDs.".to_owned());
        }
        let arch = architecture_flag(architecture)?;
        let install_flag = match installer_type {
            "exe" => "--install-exe",
            "msi" => "--install-msi",
            _ => return Err("Installer type must be exe or msi.".to_owned()),
        };
        let root = runtime_data_root()?;
        verify_private_directory(&root, "runtime data")?;
        verify_managed_prefix(&root, prefix_id, architecture)?;
        let apps = root.join("apps");
        verify_private_directory(&apps, "managed apps")?;
        let staged = staged_installer
            .canonicalize()
            .map_err(|_| "Staged installer is unavailable.".to_owned())?;
        if !staged.starts_with(&apps) || !staged.is_file() || !owned_file(&staged.metadata().map_err(|error| error.to_string())?) {
            return Err("Staged installer must be a current-user-owned regular file in managed app storage.".to_owned());
        }
        let launcher = launcher_path()?;
        verify_launcher(&launcher)?;
        let args = [
            "--managed-prefix",
            prefix_id,
            "--operation-id",
            operation_id,
            "--no-exchange",
            install_flag,
            arch,
        ];
        let mut owned_args = args.map(str::to_owned).to_vec();
        owned_args.push(staged.to_string_lossy().into_owned());
        let refs = owned_args.iter().map(String::as_str).collect::<Vec<_>>();
        run_launcher(
            &launcher,
            &refs,
            Some(INSTALLATION_TIMEOUT),
            Some(operation_id),
            false,
        )
        .await
    }

    pub async fn stop_installation(operation_id: &str) -> Result<(), String> {
        stop_operation_container(operation_id, false).await
    }

    pub async fn stop_runtime_operation(operation_id: &str) -> Result<(), String> {
        stop_operation_container(operation_id, true).await
    }

    pub async fn launch_wine_uninstaller(
        operation_id: &str,
        prefix_id: &str,
        architecture: &str,
    ) -> Result<LaunchResult, String> {
        if !valid_operation_id(operation_id) || !valid_operation_id(prefix_id) {
            return Err("Runtime operation and prefix IDs must be UUIDs.".to_owned());
        }
        let arch = architecture_flag(architecture)?;
        let root = runtime_data_root()?;
        verify_private_directory(&root, "runtime data")?;
        verify_managed_prefix(&root, prefix_id, architecture)?;
        let launcher = launcher_path()?;
        verify_launcher(&launcher)?;
        let arguments = [
            "--managed-prefix",
            prefix_id,
            "--operation-id",
            operation_id,
            "--wine-uninstaller",
            "--no-exchange",
            arch,
        ];
        run_launcher(
            &launcher,
            &arguments,
            None,
            Some(operation_id),
            true,
        )
        .await
    }

    async fn stop_operation_container(
        operation_id: &str,
        graceful_only: bool,
    ) -> Result<(), String> {
        if !valid_operation_id(operation_id) {
            return Err("Runtime operation ID must be a UUID.".to_owned());
        }
        let root = runtime_data_root()?;
        verify_private_directory(&root, "runtime data")?;
        let operations_root = root.join(".operations");
        let mut operations_ready = false;
        for _ in 0..100 {
            match fs::symlink_metadata(&operations_root) {
                Ok(metadata)
                    if metadata.is_dir()
                        && !metadata.file_type().is_symlink()
                        && private_owned(&metadata) =>
                {
                    operations_ready = true;
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    sleep(Duration::from_millis(100)).await;
                }
                _ => return Err("Operation state directory is unsafe; refusing to stop anything.".to_owned()),
            }
        }
        if !operations_ready {
            return Err("The runtime has not created its operation state directory; safe stopping is unavailable.".to_owned());
        }
        let cidfile = root.join(".operations").join(format!("{operation_id}.cid"));
        let mut container_id = None;
        for _ in 0..100 {
            match fs::symlink_metadata(&cidfile) {
                Ok(metadata)
                    if metadata.is_file()
                        && !metadata.file_type().is_symlink()
                        && owned_file(&metadata)
                        && metadata.len() <= 128 =>
                {
                    let content = fs::read_to_string(&cidfile)
                        .map_err(|error| format!("Cannot read operation container identity: {error}"))?;
                    let id = content.trim();
                    if id.len() >= 12 && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                        container_id = Some(id.to_owned());
                        break;
                    }
                    return Err("Operation container identity is malformed; refusing to stop anything.".to_owned());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => sleep(Duration::from_millis(100)).await,
                _ => return Err("Operation container identity is unsafe; refusing to stop anything.".to_owned()),
            }
        }
        let container_id = container_id.ok_or_else(|| {
            "The runtime container has not published an identity; safe cancellation is unavailable.".to_owned()
        })?;
        let mut command = Command::new("podman");
        command.args(["--remote=false"]);
        if graceful_only {
            command.args(["kill", "--signal", "TERM", &container_id]);
        } else {
            command.args(["stop", "--time", "5", &container_id]);
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let output = timeout(Duration::from_secs(10), command.output())
            .await
            .map_err(|_| "Timed out signaling the exact runtime container.".to_owned())?
            .map_err(|error| format!("Could not signal the exact runtime container: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "Could not signal the exact runtime container: {}",
                String::from_utf8_lossy(&output.stderr).chars().take(360).collect::<String>()
            ));
        }
        if graceful_only {
            let mut wait_command = Command::new("podman");
            wait_command
                .args(["--remote=false", "wait", &container_id])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            match timeout(Duration::from_secs(5), wait_command.output()).await {
                Ok(Ok(wait_output)) if wait_output.status.success() => {}
                Err(_) => {
                    return Err(
                        "The application did not exit after a graceful stop signal; it was not force-terminated."
                            .to_owned(),
                    );
                }
                Ok(Ok(wait_output)) => {
                    return Err(format!(
                        "Could not confirm graceful application stop: {}",
                        String::from_utf8_lossy(&wait_output.stderr)
                            .chars()
                            .take(360)
                            .collect::<String>()
                    ));
                }
                Ok(Err(error)) => {
                    return Err(format!(
                        "Could not wait for graceful application stop: {error}"
                    ));
                }
            }
        }
        Ok(())
    }
pub async fn launch_application(
    approved: bool,
    executable_relpath: &str,
    architecture: &str,
    arguments: &[String],
) -> Result<LaunchResult, String> {
    launch_application_with_permissions(
        approved,
        executable_relpath,
        architecture,
        arguments,
        None,
        RuntimePermissions::default(),
    )
    .await
}

pub async fn launch_application_with_permissions(
    approved: bool,
    executable_relpath: &str,
    architecture: &str,
    arguments: &[String],
    operation_id: Option<&str>,
    permissions: RuntimePermissions,
) -> Result<LaunchResult, String> {
    if !approved {
        return Err("Application launch requires explicit user approval.".to_owned());
    }
    if operation_id.is_some_and(|id| !valid_operation_id(id)) {
        return Err("Runtime operation ID must be a UUID.".to_owned());
    }
    if permissions.clipboard && !permissions.display {
        return Err("Clipboard permission requires display permission.".to_owned());
    }

    let (relative, arch) = validate_launch_request(executable_relpath, architecture, arguments)?;
    let data_root = runtime_data_root()?;
    let root_metadata = std::fs::symlink_metadata(&data_root)
        .map_err(|_| "The controlled runtime data directory is unavailable.".to_owned())?;
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() || !private_owned(&root_metadata) {
        return Err("The runtime data directory must be a current-user-owned private directory.".to_owned());
    }
    let canonical_root = data_root
        .canonicalize()
        .map_err(|_| "The controlled runtime data directory is unavailable.".to_owned())?;
    let apps_path = canonical_root.join("apps");
    let apps_metadata = std::fs::symlink_metadata(&apps_path)
        .map_err(|_| "The controlled runtime apps directory is unavailable.".to_owned())?;
    if apps_metadata.file_type().is_symlink()
        || !apps_metadata.is_dir()
        || !private_owned(&apps_metadata)
    {
        return Err("The controlled runtime apps directory must be a current-user-owned private directory.".to_owned());
    }
    let apps = apps_path
        .canonicalize()
        .map_err(|_| "The controlled runtime apps directory is unavailable.".to_owned())?;
    if !apps.starts_with(&canonical_root) {
        return Err("The controlled runtime apps directory resolves outside the data root.".to_owned());
    }
    let app_relative = relative
        .strip_prefix("apps")
        .map_err(|_| "Application executable must be inside managed apps storage.".to_owned())?;
    let mut executable_path = apps.clone();
    for component in app_relative.components() {
        let std::path::Component::Normal(component) = component else {
            return Err("The registered executable path contains an unsafe component.".to_owned());
        };
        executable_path.push(component);
        let metadata = std::fs::symlink_metadata(&executable_path)
            .map_err(|_| "The registered executable is missing or is not a regular file.".to_owned())?;
        if metadata.file_type().is_symlink() {
            return Err("The registered executable path must not contain symlinks.".to_owned());
        }
    }
    let executable = executable_path;
    let executable = executable
        .canonicalize()
        .map_err(|_| "The registered executable is missing or is not a regular file.".to_owned())?;
    if !executable.is_file() || !owned_file(&executable.metadata().map_err(|error| error.to_string())?) {
        return Err("The registered executable is not a regular file.".to_owned());
    }
    if !executable.starts_with(&apps) {
        return Err("The registered executable resolves outside the controlled apps directory.".to_owned());
    }

    let launcher = launcher_path()?;
    verify_launcher(&launcher)?;
    let mut args = Vec::new();
    if let Some(operation_id) = operation_id {
        args.extend(["--operation-id".to_owned(), operation_id.to_owned()]);
    }
    if permissions.network {
        args.push("--allow-network".to_owned());
    }
    if permissions.clipboard {
        args.push("--clipboard".to_owned());
    }
    if !permissions.display {
        args.push("--no-display".to_owned());
    }
    args.push(arch.to_owned());
    args.push(executable.to_string_lossy().into_owned());
    args.extend(arguments.iter().cloned());
    let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
    run_launcher(
        &launcher,
        &refs,
        None,
        operation_id,
        true,
    )
    .await
}

fn architecture_flag(architecture: &str) -> Result<&'static str, String> {
    match architecture {
        "win32" => Ok("--32"),
        "win64" => Ok("--64"),
        _ => Err("Operation requires a win32 or win64 architecture.".to_owned()),
    }
}

fn validate_arguments(arguments: &[String]) -> Result<(), String> {
    if arguments.len() > 128
        || arguments.iter().any(|argument| {
            argument.len() > 4096
                || argument.contains('\0')
                || argument.chars().any(char::is_control)
        })
    {
        return Err("Launch arguments exceed the bounded argument policy.".to_owned());
    }
    Ok(())
}

fn verify_launcher(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| format!("The parrot-wine32 launcher was not found at {}", path.display()))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || !owned_file(&metadata) {
        return Err("The parrot-wine32 launcher must be a current-user-owned regular file.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return Err("The parrot-wine32 launcher is not executable.".to_owned());
        }
    }
    Ok(())
}

fn verify_private_directory(path: &Path, label: &str) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|_| format!("The {label} directory is unavailable."))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() || !private_owned(&metadata) {
        return Err(format!(
            "The {label} directory must be a current-user-owned private directory."
        ));
    }
    Ok(())
}

fn verify_managed_prefix(root: &Path, prefix_id: &str, architecture: &str) -> Result<(), String> {
    if !valid_operation_id(prefix_id) {
        return Err("Managed prefix ID must be a UUID.".to_owned());
    }
    let managed_root = root.join("managed-prefixes");
    verify_private_directory(&managed_root, "managed prefixes")?;
    let prefix = managed_root.join(prefix_id);
    verify_private_directory(&prefix, "managed prefix")?;
    let registry = prefix.join("system.reg");
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let file = options
        .open(&registry)
        .map_err(|_| "Managed prefix registry is unavailable.".to_owned())?;
    let metadata = file
        .metadata()
        .map_err(|_| "Managed prefix registry is unreadable.".to_owned())?;
    if !metadata.is_file() || !owned_file(&metadata) || metadata.len() > 1024 * 1024 {
        return Err("Managed prefix registry has an unsafe type, owner, or size.".to_owned());
    }
    let mut header = String::new();
    file.take(1024 * 1024)
        .read_to_string(&mut header)
        .map_err(|_| "Managed prefix registry is not valid text.".to_owned())?;
    let expected = format!("#arch={architecture}");
    if !header.lines().take(8).any(|line| line.trim() == expected) {
        return Err("Managed prefix architecture does not match the requested operation.".to_owned());
    }
    Ok(())
}

fn verify_regular_beneath(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err("Managed executable path contains an unsafe component.".to_owned());
        };
        current.push(component);
        let metadata = fs::symlink_metadata(&current)
            .map_err(|_| "Managed executable is missing.".to_owned())?;
        if metadata.file_type().is_symlink() {
            return Err("Managed executable path must not contain symlinks.".to_owned());
        }
    }
    let metadata = fs::symlink_metadata(&current)
        .map_err(|_| "Managed executable is missing.".to_owned())?;
    if !metadata.is_file() || !owned_file(&metadata) {
        return Err("Managed executable must be a current-user-owned regular file.".to_owned());
    }
    Ok(())
}

async fn read_bounded<R: AsyncRead + Unpin>(mut reader: R) -> Result<String, String> {
    let mut kept = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let count = reader
            .read(&mut buffer)
            .await
            .map_err(|error| format!("Could not capture runtime output: {error}"))?;
        if count == 0 {
            break;
        }
        let remaining = MAX_OPERATION_OUTPUT.saturating_sub(kept.len());
        kept.extend_from_slice(&buffer[..count.min(remaining)]);
    }
    let text = String::from_utf8_lossy(&kept).replace('\0', "");
    Ok(text.chars().take(MAX_OPERATION_OUTPUT).collect())
}

async fn run_launcher(
    launcher: &Path,
    arguments: &[&str],
    command_timeout: Option<Duration>,
    operation_id: Option<&str>,
    graceful_stop: bool,
) -> Result<LaunchResult, String> {
    let mut command = Command::new(launcher);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not launch through parrot-wine32: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Runtime stdout pipe was unavailable.".to_owned())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Runtime stderr pipe was unavailable.".to_owned())?;
    let stdout_task = tokio::spawn(read_bounded(stdout));
    let stderr_task = tokio::spawn(read_bounded(stderr));
    let wait_result = match command_timeout {
        Some(command_timeout) => timeout(command_timeout, child.wait()).await,
        None => Ok(child.wait().await),
    };
    let status = match wait_result {
        Ok(result) => result.map_err(|error| format!("Could not wait for runtime: {error}"))?,
        Err(_) => {
            let stop_result = if let Some(operation_id) = operation_id {
                stop_operation_container(operation_id, graceful_stop).await
            } else {
                Err("No scoped operation container is available.".to_owned())
            };
            if stop_result.is_err() {
                return Err(format!(
                    "Runtime operation timed out; scoped container stop was not confirmed: {}",
                    stop_result.unwrap_err()
                ));
            }
            let _ = child.kill().await;
            let _ = child.wait().await;
            let _ = stdout_task.await;
            let _ = stderr_task.await;
            return Err("Runtime operation timed out and its exact container was stopped.".to_owned());
        }
    };
    let stdout = stdout_task
        .await
        .map_err(|error| format!("Output reader failed: {error}"))??;
    let stderr = stderr_task
        .await
        .map_err(|error| format!("Error reader failed: {error}"))??;
    Ok(LaunchResult {
        exit_code: status.code(),
        stdout,
        stderr,
        launched: true,
    })
}

fn diagnostic_result(result: &LaunchResult) -> String {
    if result.stderr.trim().is_empty() {
        result.stdout.chars().take(MAX_DIAGNOSTIC_LENGTH).collect()
    } else {
        result.stderr.chars().take(MAX_DIAGNOSTIC_LENGTH).collect()
    }
}

fn private_owned(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        metadata.uid() == unsafe { libc::geteuid() }
            && metadata.permissions().mode() & 0o777 == 0o700
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

fn owned_file(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.uid() == unsafe { libc::geteuid() }
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_local_tagged_image_references() {
        assert!(valid_image_reference("localhost/parrot-wine32:1.1.0"));
        assert!(valid_image_reference(
            "registry.example/path/image@sha256:abcdef"
        ));
    }

    #[test]
    fn rejects_shell_metacharacters_and_unbounded_references() {
        assert!(!valid_image_reference("image;touch /tmp/bad"));
        assert!(!valid_image_reference("image$(id)"));
        assert!(!valid_image_reference(&"a".repeat(257)));
        assert!(!valid_image_reference(""));
    }

    #[test]
    fn identity_requires_exact_runtime_labels_user_and_cgroups() {
        let expected = format!(
            "amd64|1000:1000|true|{PROJECT_VERSION}|{WINE_VERSION}|amd64|1000|1000"
        );
        assert!(identity_matches(&expected, "1000", "1000", "v2"));
        assert!(!identity_matches(&expected, "1001", "1000", "v2"));
        assert!(!identity_matches(&expected, "1000", "1000", "v1"));
        assert!(!identity_matches(
            "amd64|1000:1000|true|1.0.0|10.0|amd64|1000|1000",
            "1000",
            "1000",
            "v2"
        ));
    }

    #[test]
    fn bounds_command_diagnostics() {
        let output = CommandOutput {
            stdout: String::new(),
            stderr: "x".repeat(MAX_DIAGNOSTIC_LENGTH + 20),
            success: false,
        };
        let result = diagnostic(&output);
        assert!(result.chars().count() <= MAX_DIAGNOSTIC_LENGTH + 1);
        assert!(result.ends_with('…'));
    }

    #[test]
    fn launch_request_requires_supported_architecture_and_bounded_argv() {
        assert!(validate_launch_request("../bad.exe", "win64", &[]).is_err());
        assert!(validate_launch_request("apps/app.exe", "arm64", &[]).is_err());
        assert!(validate_launch_request(
            "apps/app.exe",
            "win64",
            &[("safe".repeat(4097))]
        )
        .is_err());
        let (path, arch) =
            validate_launch_request("apps/app.exe", "win64", &["--safe".to_owned()]).unwrap();
        assert_eq!(path, PathBuf::from("apps/app.exe"));
        assert_eq!(arch, "--64");
    }

    #[test]
    fn managed_executable_paths_are_confined_to_drive_c() {
        assert_eq!(
            validate_managed_executable_path("drive_c/Program Files/App/app.exe").unwrap(),
            PathBuf::from("drive_c/Program Files/App/app.exe")
        );
        assert!(validate_managed_executable_path("../apps/app.exe").is_err());
        assert!(validate_managed_executable_path("drive_c/../../apps/app.exe").is_err());
        assert!(validate_managed_executable_path("drive_c\\app.exe").is_err());
        assert!(validate_managed_executable_path("/drive_c/app.exe").is_err());
    }

    #[tokio::test]
    async fn launch_refuses_without_explicit_approval() {
        let result = launch_application(false, "apps/app.exe", "win64", &[]).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("explicit user approval"));
    }

    #[tokio::test]
    #[ignore = "requires the local rootless Podman image; runs only read-only info and inspect commands"]
    async fn discovers_the_local_runtime_without_starting_a_container() {
        let result = discover_runtime_status().await;
        assert_eq!(result.status, RuntimeStatusCode::Compatible, "{result:?}");
        assert_eq!(result.wine_version.as_deref(), Some(WINE_VERSION));
        assert_eq!(result.rootless, Some(true));
    }
}
