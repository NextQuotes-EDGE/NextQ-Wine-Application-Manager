# NextQ Wine Runtime Integration Assessment

- **Assessment baseline:** source inspected on 2026-12-28 at
  `agent/complete-manager` / `030471b`
- **Inspected runtime:** the `parrot-wine32` source in this repository
- **Status:** updated after implementation of managed-prefix lifecycle,
  post-install verification, exact-container app stopping, uninstallation and
  per-app permission profiles. Real installer execution remains unverified;
  successful exit without newly discovered executable evidence is not reported
  as a verified installation, and no workflow proves publisher authenticity.

## Summary

`parrot-wine32` is a rootless Podman execution wrapper for Debian 13 Trixie
with Wine `10.0~repack-6` and both i386 and amd64 Wine packages. It can launch
a Windows executable from a controlled host directory with one of two fixed
prefixes. An additive interface now supports separate opaque-ID managed
prefixes for installer and managed application workflows. The legacy
`--32`/`--64` paths continue to use shared prefixes and are not installer
targets.

NextQ remains a management layer over this runtime. It does not recreate the
container security policy or bypass the launcher. Capabilities not exposed by
the runtime remain unsupported.

## Existing capabilities

| Area | Verified implementation |
| --- | --- |
| Runtime image | Debian 13 Trixie, amd64 image, Wine `10.0~repack-6`; the image build installs and verifies wine32/i386 and wine64/amd64 packages. |
| Launch | `bin/parrot-wine32 [--32|--64] [--allow-network] [--no-display] [--x11|--clipboard] [--no-exchange] [--operation-id UUID] APP.exe [args...]`; arguments are forwarded as an argument vector. Desktop operations are persisted and run in the background. |
| Prefixes | `scripts/setup-prefixes.sh` creates or validates fixed `prefix32` and `prefix64` directories. They are architecture-checked, owner-only and shared by all applications using that architecture. |
| Managed prefixes | The additive `--create-managed-prefix UUID` and `--managed-prefix UUID` modes create/select private UUID-named prefixes without altering shared prefixes. Only ready managed prefixes are offered to the installer workflow. |
| Container lifecycle | Each operation uses a transient `podman run --rm`; an operation UUID maps to a private CID file and container label. Stop signals target only that exact container, send TERM, and do not force-kill it. |
| Isolation | Rootless Podman, `keep-id`, networking disabled unless explicitly granted per app, read-only root, selected writable prefix, all capabilities dropped, `no-new-privileges`, and validated cgroup v2 resource limits. |
| Image identity | Launcher checks local image architecture, labels, UID/GID and exact project/Wine versions. These labels are identity/compatibility checks, not cryptographic authenticity. |
| Data root | `${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32`; owner marker and lock protect setup, launch, backup, restore and purge operations. |
| Application files | Applications are selected from the private `apps/` directory and mounted read-only. Canonical-path and file-type checks reject paths escaping the managed directory. |
| Exchange | Ordinary launches may mount only `exchange/host-to-wine` (read-only) and `exchange/wine-to-host` (read/write). Installer operations disable both mounts. Symlinks, special files, hard links and unsafe ownership are rejected. |
| Installer operation | Local EXE/MSI files receive bounded inspection, SHA-256/file-identity capture, private per-operation staging and staged-file re-hashing before invocation in the selected managed prefix. Installation disables networking and exchange mounts, and uses a CID file/operation label for exact-container cancellation. |
| Install verification | Successful installer exit is followed by a managed-prefix rescan. The operation is marked successful only when new registered executable evidence is discovered; incomplete/no-evidence scans require review. |
| Uninstall | Opens Wine's uninstaller only in the application's own ready managed prefix, then rescans and reports whether the app disappeared. Registry-supplied uninstall commands are not executed. |
| Display | A selected Wayland socket is preferred. Local X11/XWayland is an explicit fallback; only one socket and a display-specific temporary Xauthority file are mounted. X11 shares host IPC for the observed MIT-SHM requirement. |
| Permissions | Network and clipboard are denied by default; display is allowed by default. Clipboard requires display and explicitly selects X11/XWayland. Grants are persisted per application and confirmed before saving. |
| Clipboard and DnD | Clipboard uses the X11/XWayland route when explicitly granted. Wine 10's native Wayland driver lacks clipboard/data-device and DnD support. End-to-end clipboard and native DnD remain unverified. |
| Backup/restore | Scripts archive both fixed prefixes with exact Wine-version and UID/GID metadata, checksum verification, a lock, active-container refusal, explicit replacement confirmation and interrupted-restore recovery. |
| Build and rollback | Candidate image is verified before activation; rollback is project-label/version scoped and purge requires explicit confirmation. |

## Unsupported operations

The runtime still does **not** expose:

- Runtime-version enumeration, installation or switching.
- Archive extraction or a trustworthy installer publisher/signature check.
- Progress events, structured live logs, or audio permission profiles.
- Online catalogue trust, signature verification, or catalogue download.
- Desktop launcher generation.

`--help` is human-oriented output, not a stable machine-readable protocol.
Parsing it or scraping Podman's human output is not a supported adapter
contract. The fixed prefixes must not be presented as isolated per-app
prefixes.

The launcher accepts ordinary applications from the private `apps/` directory.
Installer inputs are staged there under a private, discovery-excluded
`.installers/<operation-id>/` directory and mounted read-only. Managed-prefix
applications are selected beneath their chosen prefix, never via a shared
prefix fallback.

## Launcher interface and safe adapter boundary

The launcher preserves its legacy shared-prefix contract and adds managed
prefix creation/selection and EXE/MSI installation flags. The Rust adapter
invokes it with discrete arguments; it must not interpolate application
metadata into a shell command or independently launch Wine/Podman as a
shortcut.

Before a launch, the adapter must:

1. Resolve an application record to a canonical regular file in the
   application-specific managed storage.
2. Confirm the selected architecture and requested integration permissions.
3. Show the user the actual supported prefix/runtime and security settings.
4. Obtain explicit confirmation for installation, restore, network access, or
   any replacement of existing data.
5. For installation, privately stage and re-hash the inspected input, then
   pass only validated arguments and an opaque operation ID to the launcher.

The CLI can select an opaque managed-prefix ID for the supported install and
launch paths. It does not provide structured progress events; NextQ persists
operations around background launcher calls. Never silently target a shared
prefix.

## Compatibility and migration risks

- Existing prefixes are shared by all applications of the same architecture;
  changing their ownership or turning them into app-specific prefixes would
  alter user data and must never be an automatic migration.
- Prefixes are tied to Wine `10.0~repack-6` and the creating UID/GID for the
  supported backup format.
- The runtime image is built for the invoking UID/GID, so image labels and
  configured identity must match the current user.
- Network-disabled applications cannot download dependencies or use online
  services unless a distinct, explicit network capability is designed.
- X11/XWayland exposes the X server and host IPC; it is a greater desktop
  trust boundary than the selected Wayland socket route.
- Installation cancellation and ordinary application stopping are scoped to
  the exact container ID read from that operation's private CID file. App stop
  sends TERM and does not force-terminate the container.
- Existing `parrot-wine32` paths and markers must be discovered read-only.
  NextQ's `nextq-wine` data root must not take ownership of or silently migrate
  the existing `parrot-wine32` tree.
- Installer staging in the runtime apps root is private and excluded from
  application discovery; it preserves the read-only mount boundary.

## Required runtime-adapter capabilities

The design target is a typed Rust interface with separate read-only discovery
and mutating operations:

- Discover the executable and rootless Podman engine, then inspect only the
  configured local image with fixed-argument, read-only Podman queries. Do not
  start a container or access/mutate prefixes during discovery.
- Limit the initial result to states such as `engine-unavailable`,
  `image-missing`, `labels-compatible`, or `incompatible`; label compatibility
  is not proof of package contents or cryptographic authenticity.
- Return an explicit capability/version result; unknown capabilities are
  disabled rather than inferred.
- Validate the selected image and prefix architecture before launch.
- Launch only through the installed `parrot-wine32` entry point.
- Capture stdout/stderr as untrusted diagnostics and associate them with a
  NextQ operation ID.
- Reject concurrent runtime operations before they can queue behind the
  runtime's data-root lock.
- Persist per-app network, clipboard, and display grants. Installer success
  requires a complete rescan with new executable evidence; otherwise the
  operation requires review.

The CLI does not provide live progress events; status is persisted by NextQ
while the launcher runs. Read-only image inspection remains a separate
fixed-argument Podman probe, not a `parrot-wine32` API.

## Assessment outcome

The runtime provides read-only discovery, approved app launch, managed-prefix
installation and verification, per-app permission controls, exact-container
graceful stopping, and the confirmed Wine-uninstaller workflow. The current
root lock serializes the entire data root; concurrent prefix operations are
rejected by the manager. No real installer execution or end-to-end
post-install verification has been performed.
