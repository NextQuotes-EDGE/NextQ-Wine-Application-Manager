use serde::Serialize;
use std::{env, process::Stdio, time::Duration};
use tokio::{process::Command, time::timeout};

const DEFAULT_IMAGE: &str = "localhost/parrot-wine32:1.1.0";
const PROJECT_VERSION: &str = "1.1.0";
const WINE_VERSION: &str = "10.0~repack-6";
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_DIAGNOSTIC_LENGTH: usize = 360;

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

    #[tokio::test]
    #[ignore = "requires the local rootless Podman image; runs only read-only info and inspect commands"]
    async fn discovers_the_local_runtime_without_starting_a_container() {
        let result = discover_runtime_status().await;
        assert_eq!(result.status, RuntimeStatusCode::Compatible, "{result:?}");
        assert_eq!(result.wine_version.as_deref(), Some(WINE_VERSION));
        assert_eq!(result.rootless, Some(true));
    }
}
