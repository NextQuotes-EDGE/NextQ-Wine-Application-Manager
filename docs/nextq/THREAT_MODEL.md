# NextQ Wine Threat Model

**Status:** initial design proposal.

## Assets

- Host files, credentials, display session and user account.
- Existing `parrot-wine32` image, prefixes, exchange files and containers.
- NextQ application registry, permissions, catalogue trust keys and operation
  history.
- Installer/download contents and application-specific prefixes.
- User-visible integrity, compatibility and recovery status.

## Trust zones

1. **Host OS and user session:** trusted only to the extent of the logged-in
   user; NextQ must not escalate privilege.
2. **Tauri webview:** presentation layer, treated as untrusted input.
3. **Rust control service:** policy enforcement and sole owner of privileged
   IPC operations.
4. **SQLite and NextQ data root:** user-owned local metadata/files, protected
   from path redirection and concurrent mutation.
5. **Runtime adapter and Podman:** calls the existing rootless launcher;
   images and runtime output are validated but not assumed authentic solely
   from labels.
6. **Windows installers/apps:** untrusted code, even inside rootless Wine.
7. **Online catalogue and download sources:** untrusted until signature,
   schema and source checks succeed.
8. **Desktop protocols:** Wayland socket, X11/XWayland, clipboard, exchange
   folders and future audio interfaces are separate permissions.

## Threats and mitigations

| Threat | Mitigation | Residual risk |
| --- | --- | --- |
| Webview command injection | Narrow Tauri commands; typed Rust validation; argument arrays; no shell command API. | Rust/native dependency vulnerabilities remain possible. |
| Path traversal or symlink escape | Canonical root checks, no-follow handling, ownership/mode checks, safe archive extraction and revalidation. | TOCTOU risks require descriptor-relative filesystem operations. |
| Malicious installer/archive | Quarantine/staging, size and type limits, hashes, safe extraction, explicit review and isolated execution. | Wine/host vulnerabilities and same-user container escape remain possible. |
| Catalogue compromise | Signed manifests, trusted key store, key rotation, official source display, no manifest commands, user confirmation. | Trusted-key compromise or upstream publisher compromise. |
| Prefix corruption/concurrent mutation | Per-prefix exclusive locks, staged operations, transaction journal and recovery backups. | Power-loss durability depends on filesystem sync guarantees. |
| Accidental existing-data replacement | Read-only discovery, no implicit migration, exact confirmation, pre-replacement backup. | User can approve a destructive operation after warning. |
| Network abuse | Network disabled by default; explicit per-app permission and clear runtime behavior. | A permitted app can exfiltrate its accessible data. |
| Display/clipboard access | Per-app grants; Wayland socket scoped; X11 explicit and disclosed; no broad D-Bus/runtime mount. | X11 and `--ipc=host` provide substantial host-session access. |
| Resource exhaustion | CPU/memory/PID/file limits and bounded metadata, archive and log sizes. | Kernel, Podman or cgroup behavior may differ across distributions. |
| False compatibility claims | Evidence-backed statuses: Verified, Partially verified, Untested, Known issues. | Compatibility evidence can become stale. |
| Log/data disclosure | Owner-only paths, no secrets or clipboard contents in diagnostics, explicit export controls. | Same-user processes can generally inspect user-owned data. |

## Out of scope

NextQ does not protect against a compromised host kernel, malicious logged-in
user, compromised Podman implementation, or a Wine/application exploit that
escapes the rootless container. Rootless isolation reduces exposure but is not
a substitute for host security.

## Required review

Before implementation, review X11/IPC risk, per-app permission persistence,
catalogue key bootstrap/rotation, operation cancellation, and restore crash
durability. No privileged mode or broad host mount is an acceptable workaround.
