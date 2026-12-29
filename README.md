# NextQ Wine Application Manager

Rootless Podman Wine for running 32-bit and 64-bit Windows applications on an
amd64 Parrot/Debian host. Wine is installed only in a Debian 13 (Trixie)
container; this project does not add host APT repositories or install Wine on
the host.

This repository provides the runtime foundation for NextQ Wine and a desktop
application manager in active implementation. The desktop app has a
compact-first interface, persisted Compact/Comfortable/Spacious density
settings, read-only runtime identity discovery, a versioned SQLite registry,
read-only discovery of applications in the fixed prefixes, managed apps
directory, and Flatpak Wine prefixes, explicit-approval launch through
`parrot-wine32`, and an additive
EXE/MSI installation workflow that creates and targets a dedicated managed
prefix. Installers are hashed, privately staged, run with networking and
exchange mounts disabled, and require an explicit review/confirmation. The
workflow keeps recovery-required states when an install is interrupted or
fails, and verifies successful installs by rescanning the target managed
prefix for newly discovered executable evidence; it does not claim publisher
authenticity. App launches and Wine uninstallation use persisted operation
records with exact-container graceful stopping. Per-app network and clipboard
access default to denied, while display access is allowed for GUI apps;
clipboard uses the broader X11/XWayland path and requires display access. The
product direction is a compact Control Center, not an application store.

The image pins the Debian amd64 base digest, Debian's signed package snapshot
from `20261218T000000Z`, and Wine `10.0~repack-6`. The package set includes
`wine`, `wine64`, `wine32:i386`, `libwine:amd64`, and `libwine:i386`.
The minimal base image lacks CA certificates, so the build bootstraps them
from Debian's HTTP snapshot using APT's signed repository metadata, then uses
HTTPS for the Wine package indexes and downloads.

## Install

Requirements: rootless Podman, Bash, `realpath`, and an active local X11 or
Wayland desktop. X11/XWayland use additionally requires `xauth`. Building the
image requires Internet access to the official Debian snapshot service.

```bash
./scripts/install.sh
```

The installer builds the image for the current host UID/GID, creates separate
`win32` and `win64` prefixes, and installs the launcher as
`~/.local/bin/parrot-wine32`. It does not create, replace, or remove a
persistent container.

## Run a Windows application

Copy applications into the controlled apps directory, then select the matching
prefix:

```bash
data_root="${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32"
cp /path/to/application.exe "$data_root/apps/"
~/.local/bin/parrot-wine32 --32 application.exe
~/.local/bin/parrot-wine32 --64 application.exe
```

The default is 64-bit. Arguments following the application path are passed to
the Windows program. `--help` lists the launcher options.

## GUI support

- Wayland is preferred when the session and socket are available. Only the
  selected Wayland socket is mounted, read-only.
- Local X11 is supported as a fallback and can be forced with `--x11`. It
  mounts one X socket and a private read-only authority file containing only
  the selected display's authentication entry. A transient X11 runner uses
  `--ipc=host` because Wine's MIT-SHM requests failed with a private IPC
  namespace on the verified host.
- Wine 10's Wayland driver does not implement clipboard transfer. On a
  Wayland desktop, use `--clipboard` to select XWayland; on X11, Wine's X11
  driver uses the normal X selections. This shares the X11 session, so only
  enable it for applications you trust.
- The private exchange area is created below
  `${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32/exchange/`. Put files in
  `host-to-wine/` for read-only access from Windows apps at
  `/wine/exchange/host-to-wine/`; save exported files to
  `wine-to-host/` at `/wine/exchange/wine-to-host/`. The directories are
  owner-only; symlinks, special files, and hard links are rejected. Use
  `--no-exchange` to omit both mounts.
- Wine's X11 driver implements Xdnd, but desktop file-manager drag-and-drop
  through XWayland has not been verified. Wine 10's native Wayland driver
  lacks native drag-and-drop. Exchange folders are file transfer, not
  drag-and-drop.
- No D-Bus, audio, or entire host runtime directory is mounted.
- GUI smoke tests use Wine's built-in Notepad; no Windows application binary
  is distributed:

  ```bash
  ./scripts/verify-gui.sh --32
  ./scripts/verify-gui.sh --64
  ./scripts/verify-gui.sh --64 --x11
  ```

Close the Notepad window to end a smoke test.

## Isolation defaults

Each app run is transient and rootless, uses `--network=none`, drops all
capabilities, and enables `no-new-privileges`. The apps directory and
host-to-Wine exchange directory are mounted read-only. Only the selected Wine
prefix and the dedicated Wine-to-host exchange directory are writable. No
privileged container or broad host-filesystem mount is used.

The network-disabled default means Windows installers or apps that need
Internet access will not connect. This release intentionally does not enable
network access automatically.

## Verification

```bash
./scripts/verify-wine.sh
```

This checks installed package versions, dependency health, and fresh temporary
32-bit and 64-bit prefixes by running `cmd.exe`. Temporary prefixes are removed
when the script exits.

See [Installation](docs/INSTALL.md), [Troubleshooting](docs/TROUBLESHOOTING.md),
and [Test results](docs/TEST_RESULTS.md).

## Desktop application foundation

The Tauri 2 + React 19 app lives in [`desktop/nextq-wine`](desktop/nextq-wine).
It defaults to Compact density and offers Comfortable and Spacious modes.
Density changes actual component typography, spacing, controls, navigation,
and cards—without browser zoom or whole-interface CSS transforms. See the
[desktop development guide](desktop/nextq-wine/README.md). The app includes
the local application registry, managed-prefix installer workflow,
runtime-operation recovery, offline metadata catalogue, prefix backup/restore
integration, permission controls, runtime inspection, and read-only diagnostics.
Native Linux builds require GTK/WebKitGTK prerequisites documented in
[installation](docs/INSTALL.md); setup does not install host packages.

## Prefix backup and restore

`./scripts/backup-prefixes.sh` backs up both architectures to the private
`backups/` directory with a SHA-256 sidecar. Restore with
`./scripts/restore-prefixes.sh /absolute/path/to/backup.tar.gz`; replacing
existing prefixes requires explicit confirmation and creates a recovery backup.
See [Backup and recovery](docs/BACKUP_RECOVERY.md).

## Optional persistent shell

After building the image, `compose.yaml` can start an optional rootless,
network-disabled shell container:

```bash
podman compose up -d
podman compose exec wine32-shell /bin/sh
podman compose down
```

The GUI launcher does not depend on this optional container. Rollback validates
the project label/version, restores the previous v1.1.0 image and launcher
when available, and never targets the existing `wine32-debian13` container.

## Project contents

- `Containerfile` and `compose.yaml`: pinned Debian/Wine image and optional
  rootless shell configuration.
- `scripts/`: build, installation, prefix setup, backup/restore, verification,
  cleanup, and rollback.
- `bin/parrot-wine32`: host-side Windows GUI launcher.
- `docs/`: installation, test results, and troubleshooting.

Wine prefixes, application binaries, container state, and personal data are
not part of this source release.
