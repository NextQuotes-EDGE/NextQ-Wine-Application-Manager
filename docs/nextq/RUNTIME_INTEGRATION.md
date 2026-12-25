# NextQ Wine Runtime Integration Assessment

- **Assessment baseline:** `feat/v1.1.0-hardening` at
  `ec099048d29338ef271c13517182dd5daa102b49`
- **Inspected runtime:** the `parrot-wine32` source in this repository
- **Status:** runtime source assessment; a separate desktop app now contains
  a read-only adapter probe, while existing runtime scripts remain unchanged

## Summary

`parrot-wine32` is a rootless Podman execution wrapper for Debian 13 Trixie
with Wine `10.0~repack-6` and both i386 and amd64 Wine packages. It can launch
a Windows executable from a controlled host directory with one of two fixed
prefixes. It is not currently an application-management service and does not
provide a machine-readable API for application discovery, per-application
prefixes, operation status, or managed process control.

NextQ must remain a management layer over this runtime. It must not recreate
the container security policy or bypass the existing launcher when launching
applications. Capabilities not exposed by the runtime must be treated as
unsupported until an additive, reviewed runtime interface exists.

## Existing capabilities

| Area | Verified implementation |
| --- | --- |
| Runtime image | Debian 13 Trixie, amd64 image, Wine `10.0~repack-6`; the image build installs and verifies wine32/i386 and wine64/amd64 packages. |
| Launch | `bin/parrot-wine32 [--32|--64] [--x11|--clipboard] [--no-exchange] APP.exe [args...]`; arguments are forwarded as an argument vector. Launch is synchronous from the caller's perspective. |
| Prefixes | `scripts/setup-prefixes.sh` creates or validates fixed `prefix32` and `prefix64` directories. They are architecture-checked, owner-only and shared by all applications using that architecture. |
| Container lifecycle | Each application launch uses a transient `podman run --rm`; Wine is run inside it and the launcher waits for `wineserver`. There is no stable application container ID. |
| Isolation | Rootless Podman, `keep-id`, no network, read-only root, selected writable prefix, all capabilities dropped, `no-new-privileges`, and validated cgroup v2 resource limits. |
| Image identity | Launcher checks local image architecture, labels, UID/GID and exact project/Wine versions. These labels are identity/compatibility checks, not cryptographic authenticity. |
| Data root | `${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32`; owner marker and lock protect setup, launch, backup, restore and purge operations. |
| Application files | Applications are selected from the private `apps/` directory and mounted read-only. Canonical-path and file-type checks reject paths escaping the managed directory. |
| Exchange | Only `exchange/host-to-wine` (read-only) and `exchange/wine-to-host` (read/write) are mounted. Symlinks, special files, hard links and unsafe ownership are rejected. |
| Display | A selected Wayland socket is preferred. Local X11/XWayland is an explicit fallback; only one socket and a display-specific temporary Xauthority file are mounted. X11 shares host IPC for the observed MIT-SHM requirement. |
| Clipboard and DnD | Clipboard uses the X11/XWayland route when explicitly selected. Wine 10's native Wayland driver lacks clipboard/data-device and DnD support. End-to-end clipboard and native DnD remain unverified. |
| Backup/restore | Scripts archive both fixed prefixes with exact Wine-version and UID/GID metadata, checksum verification, a lock, active-container refusal, explicit replacement confirmation and interrupted-restore recovery. |
| Build and rollback | Candidate image is verified before activation; rollback is project-label/version scoped and purge requires explicit confirmation. |

## Unsupported operations

The current runtime does **not** expose:

- A structured runtime-discovery or health API.
- A list/register/update/uninstall API for Windows applications.
- Application-specific prefixes or arbitrary prefix selection.
- Runtime-version enumeration, installation or switching.
- MSI-specific installation invocation, archive extraction, or installer
  classification.
- Operation IDs, progress events, structured logs, or a managed cancel/stop
  API.
- Per-application network, audio, clipboard, or display permission profiles.
- Online catalogue trust, signature verification, or catalogue download.
- Desktop launcher generation or application registration.

`--help` is human-oriented output, not a stable machine-readable protocol.
Parsing it or scraping Podman's human output is not a supported adapter
contract. The fixed prefixes must not be presented as isolated per-app
prefixes.

The runtime launcher only accepts application files beneath
`~/.local/share/parrot-wine32/apps` (or the equivalent XDG data root). A
separate NextQ `applications/` directory is not directly launchable through
the existing CLI. The design must choose between explicit user-approved
staging into the runtime apps directory and an additive runtime interface
that safely accepts NextQ-managed paths; it must not use symlinks or broad
mounts to work around this boundary.

## Launcher interface and safe adapter boundary

The only currently supported launch contract is the executable plus flags
shown above. A future Rust adapter may invoke the installed launcher with
`std::process::Command` and discrete arguments; it must not build a shell
command, use `sh -c`, interpolate application metadata into a command string,
or independently launch Wine/Podman as a shortcut.

Before a launch, the adapter must:

1. Resolve an application record to a canonical regular file in the
   application-specific managed storage.
2. Confirm the selected architecture and requested integration permissions.
3. Show the user the actual supported prefix/runtime and security settings.
4. Obtain explicit confirmation for installation, restore, network access, or
   any replacement of existing data.
5. Pass only validated arguments to the existing launcher.

The present CLI cannot select an application-specific prefix or return
structured operation events. Those features need an additive, versioned
runtime interface and explicit approval before they can be implemented.
Until then, NextQ may provide read-only discovery and clearly identified
launch support for the existing fixed-prefix model only.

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
- Interrupting the host launcher is not a supported application-stop API.
  Do not promise cancellation or kill a Wine process until lifecycle behavior
  is designed and tested.
- Existing `parrot-wine32` paths and markers must be discovered read-only.
  NextQ's `nextq-wine` data root must not take ownership of or silently migrate
  the existing `parrot-wine32` tree.
- NextQ's proposed application storage is separate from the launcher's
  currently accepted apps root; path handoff requires an explicit adapter
  decision and must preserve the read-only mount boundary.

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
- Reject concurrent prefix mutations using the runtime's lock or an
  approved extension to it.
- Refuse unsupported stop, restore, install or per-app-prefix requests.

The operation-ID/event portion cannot be satisfied by the current synchronous
CLI alone. It is a design dependency, not a feature to emulate in the UI.
Read-only image inspection is also not a supported `parrot-wine32` API; if the
runtime owner does not approve a separate fixed-argument Podman probe, runtime
discovery needs an additive machine-readable runtime-info contract.

## Assessment outcome

The runtime is a usable isolated execution foundation for a first,
read-only-discovery phase. A full manager, installer engine, per-app prefix
model and reliable process lifecycle require an approved runtime-adapter
contract. No host Wine, APT, existing container, or prefix changes are
authorized by this assessment.
