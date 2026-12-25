# Threat model

## Assets

- Host files and credentials outside the project data directory.
- Wine prefixes and Windows application state.
- Files intentionally exchanged with Windows applications.
- Host display and clipboard sessions.
- Host container/image state and package configuration.

## Trust boundaries

- Windows applications and installers are untrusted.
- The Wine process runs as the invoking host UID in a rootless Podman
  user namespace.
- The application runner has no network, drops Linux capabilities, uses
  `no-new-privileges`, and has a read-only root filesystem.
- Only the selected app directory (read-only), prefix (read/write), and the
  two dedicated exchange directories are mounted.
- Host-to-Wine exchange is read-only; Wine-to-host exchange is read/write.
- The native Wayland path receives only its selected socket. The X11/XWayland
  path receives the selected X socket and a temporary authority file for only
  that display, but shares host IPC for MIT-SHM.

## Risks and mitigations

- **X11 session access:** X clients can interact with other clients on the
  same X server. `--x11`/`--clipboard` are explicit, authenticated routes;
  prefer native Wayland for applications that do not need clipboard sharing.
- **Exported files:** Windows applications can write hostile content or
  symlinks into `wine-to-host`. The launcher validates the exchange tree
  before and after the application, rejecting symlinks, special files,
  hardlinks, foreign-owned entries, and redirected paths. Treat exports as
  untrusted and inspect them before opening.
- **Resource exhaustion:** memory, CPU, PID, and open-file limits are applied
  and startup fails when required rootless cgroup controllers are missing.
- **Image substitution:** labels and package versions check project identity
  and compatibility, not cryptographic authenticity. The build pins the
  Debian base digest and signed package snapshot.
- **Clipboard and drag-and-drop:** Wine 10 Wayland lacks data-device/clipboard
  and native DnD support. X11 clipboard/Xdnd implementation exists, but
  end-to-end clipboard and file-manager DnD are not verified in this release.

## Out of scope

This project does not protect against a compromised host kernel, malicious
rootless Podman implementation, host user, or applications that exploit a
Wine/graphics/host-kernel vulnerability.
