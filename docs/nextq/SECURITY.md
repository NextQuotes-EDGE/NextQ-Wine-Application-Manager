# NextQ Wine Security Requirements

**Status:** design requirements; not an implementation claim.

## Security objectives

- Preserve the existing rootless, network-disabled-by-default Wine runtime.
- Prevent the privileged Tauri bridge from becoming an arbitrary command
  runner.
- Isolate application data, prefixes, installers and exchanged files.
- Require explicit permission and confirmation for risky operations.
- Make failures and security decisions visible and auditable.

## Tauri and frontend boundary

- Expose only narrow, typed Tauri commands and least-privilege capabilities.
- Keep shell, filesystem and process APIs unavailable to the webview unless
  an explicitly reviewed command requires them.
- Load only bundled local frontend assets; apply a restrictive Content
  Security Policy and avoid remote script execution.
- Treat all frontend values as untrusted. Validate again in Rust using
  typed structures and allowlists.
- Never build shell command strings, call `eval`, or pass user-controlled
  input through a shell. Use `std::process::Command` with separate arguments.
- Do not expose raw Podman, filesystem, database, or arbitrary path commands
  to the UI.

## Runtime and host boundaries

- Run Wine only through the existing rootless `parrot-wine32` launcher unless
  a new runtime contract is separately reviewed.
- Do not modify host Wine or APT, use privileged containers, access unrelated
  containers, or mount the host home directory.
- Keep application networking disabled by default. Network permission must be
  explicit, scoped, visible and revocable.
- Preserve read-only application mounts, selected writable prefixes, dropped
  capabilities, `no-new-privileges`, resource limits and image identity checks.
- Do not claim image labels provide cryptographic authenticity.
- Do not automatically adopt, migrate, replace or purge existing
  `parrot-wine32` data.

## Paths, archives and application data

- Resolve paths canonically beneath a private NextQ-owned root.
- Reject symlink redirection, traversal, special files, unexpected hard links,
  foreign ownership and unsafe archive entries.
- Use restrictive directory/file modes and same-user ownership.
- Stage downloads, extraction, install output and restores; activate only
  after validation and explicit confirmation.
- Never re-run an interrupted installer automatically.
- Treat Wine-to-host exports and installer contents as untrusted.
- Keep binaries, prefixes and backups in the filesystem, not SQLite blobs.

## Permission model

Permissions are explicit records scoped to an application and capability:

- Display integration.
- Clipboard (X11/XWayland only until a supported native Wayland path exists).
- Host-to-Wine and Wine-to-host exchange.
- Network access.
- Audio, if a least-privilege host integration is designed.

The UI must disclose that X11/XWayland grants access to the selected X server
and currently uses host IPC for MIT-SHM. Native Wayland clipboard and DnD are
not available from the inspected Wine 10 Wayland driver. Exchange directories
must not be described as native drag-and-drop.

## Installer and catalogue policy

- Inspect type, size, architecture, hash and available authenticity evidence
  before execution.
- A checksum alone is not publisher authenticity.
- Never execute manifest-provided commands or silently download and run an
  installer.
- Verify signed catalogue metadata against locally trusted keys; reject
  malformed, unsigned or invalidly signed online manifests.
- Show publisher, source, hash, requested permissions and runtime plan before
  confirmation.

## State, audit and recovery

- Record operation IDs, state transitions, approvals, runtime identity and
  structured results in SQLite audit records.
- Store no secrets, tokens, private keys or installer contents in logs.
- Use transactional metadata changes, exclusive prefix locks and recovery
  journals.
- Do not claim success until verification completes.
- Never kill Wine processes automatically or discard recovery data silently.
