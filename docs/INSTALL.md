# Installation

## Requirements

- An amd64 Parrot OS or Debian host.
- Rootless Podman; do not run the scripts with `sudo`.
- Bash, `realpath`, `sha256sum`, GNU core utilities, and `xauth` for
  X11/XWayland.
- A local X11 or Wayland desktop for GUI applications.
- Internet access while building, to fetch the pinned Debian base and signed
  package indexes/packages from Debian Snapshot.

The installer leaves host APT sources and host Wine packages unchanged.

## Build the desktop application

The optional Tauri desktop application is developed separately under
`desktop/nextq-wine`. In addition to Node.js 24+ and Rust/Cargo, native Linux
builds need GTK, WebKitGTK, GLib/GObject, and librsvg development files. On
Debian/Parrot, install the prerequisites explicitly:

```bash
sudo apt install build-essential libssl-dev libxdo-dev \
  libglib2.0-dev libgtk-3-dev libwebkit2gtk-4.1-dev librsvg2-dev
```

`gobject-2.0.pc` is provided by `libglib2.0-dev`; it is normally discovered
through pkg-config's system search path. Setting `PKG_CONFIG_PATH` is only
needed when using a non-standard prefix or sysroot. See
[`../desktop/nextq-wine/README.md`](../desktop/nextq-wine/README.md) for
desktop build and test commands. Installing these development libraries does
not install host Wine or change APT sources.

## Build and initialize

From the unpacked project directory:

```bash
podman info --format '{{.Host.Security.Rootless}}'
./scripts/install.sh
```

The first command must print `true`. The installation script:

1. Builds a staging image, verifies it, and activates
   `localhost/parrot-wine32:1.1.0` only after successful Wine checks. The old
   `10.0-repack-6` image tag remains untouched.
2. Uses the caller's numeric UID/GID for the container's unprivileged user.
3. Creates private app and prefix directories below
   `${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32`.
4. Initializes distinct `prefix32` and `prefix64` Wine prefixes.
5. Installs the launcher at `~/.local/bin/parrot-wine32`.

Existing complete prefixes are preserved. An incomplete non-empty prefix is
reported and not overwritten. If a previously built image belongs to a
different UID/GID, rebuild it with `./scripts/build-image.sh` before launching.

## Put applications in the controlled directory

```bash
data_root="${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32"
install -d -m 700 "$data_root/apps"
cp /path/to/application.exe "$data_root/apps/"
```

Use the prefix matching the Windows executable:

```bash
~/.local/bin/parrot-wine32 --32 application.exe
~/.local/bin/parrot-wine32 --64 application.exe
```

The launcher rejects paths outside the controlled apps directory. It mounts
that directory read-only and mounts only the selected prefix read-write.

## Clipboard and file exchange

Installation creates a private exchange area:

```text
${XDG_DATA_HOME:-$HOME/.local/share}/parrot-wine32/exchange/
├── host-to-wine/
└── wine-to-host/
```

Copy host files into `host-to-wine/`; Wine applications see them under
`/wine/exchange/host-to-wine/`. Save Windows application output under
`/wine/exchange/wine-to-host/`; the files then appear in the host's
`wine-to-host/` directory. Only these two subdirectories are mounted:
host-to-Wine is read-only and Wine-to-host is read/write. The exchange
directories use mode `0700`. Symlinks, special files, hard links, redirected
paths, and entries owned by another user cause the launcher to refuse the
exchange mounts. Use `--no-exchange` to run without either mount.

Wine 10's Wayland display driver lacks clipboard support. On Wayland, add
`--clipboard` to force the authenticated XWayland/X11 path, which supports
Wine's X11 clipboard selections. This uses the same X socket and host IPC
fallback as `--x11`; it expands access to the desktop's X server and should
only be used with trusted applications. Native Wayland clipboard integration
is not available in this Wine version. On X11 sessions, normal Wine X11
clipboard behavior applies. The launcher creates a mode-0600 temporary
authority file containing only the selected display's credential; it does not
mount the full host Xauthority file.

Wine's X11 driver implements Xdnd, but end-to-end drag-and-drop depends on the
host file manager and XWayland bridge. It has not been verified in this
project; the native Wayland driver does not provide it. The exchange folders
are a controlled file-transfer mechanism and are not represented as native
drag-and-drop.

## Display selection

The launcher prefers native Wayland when `XDG_SESSION_TYPE=wayland` and the
selected socket exists. It exposes only that socket, read-only. Otherwise it
uses the local X11 display if `DISPLAY`, the X socket, and an Xauthority file
are available.

Use `--x11` to force the X11 path. X11 runners share the host IPC namespace for
MIT-SHM compatibility; they remain transient, rootless, and network-disabled.
They receive only the selected X socket and a read-only display-specific
Xauthority file. Avoid `--x11` when native Wayland works.

## Verify

```bash
./scripts/verify-wine.sh
./scripts/verify-gui.sh --32
./scripts/verify-gui.sh --64
```

The CLI verification uses temporary prefixes and removes them on exit. GUI
verification opens the built-in Wine Notepad so no separate Windows test
application is needed.

## Prefix backup and restore

Back up both prefixes with the exact Wine package version and a SHA-256
sidecar:

```bash
./scripts/backup-prefixes.sh
```

Restore only after reviewing the target archive and its adjacent `.sha256`
file:

```bash
./scripts/restore-prefixes.sh /absolute/path/to/backup.tar.gz
```

Restore refuses to replace existing prefixes without the exact interactive
confirmation `RESTORE PREFIXES`. It creates a recovery backup first and never
kills Wine processes. See [Backup and recovery](BACKUP_RECOVERY.md) for archive
validation and interruption handling.

## Optional shell container

The image can also be kept available as a non-GUI shell for diagnostics:

```bash
podman compose up -d
podman compose exec wine32-shell /bin/sh
podman compose down
```

The optional shell has no network and no host mounts. It is not required for
the GUI launcher, which creates a transient runner for each application.

## Reproducible package selection

The build pins the amd64 Debian Trixie base image by digest and installs Wine
`10.0~repack-6` from Debian's signed Snapshot archive at
`20261218T000000Z`. Because the minimal base has no CA certificates, APT first
bootstraps `ca-certificates` over HTTP while still verifying Debian's signed
repository metadata with the archive keyring; Wine indexes and packages are
then fetched over HTTPS. To update the project, deliberately update the base
digest, snapshot timestamp, and Wine package version together, then rerun the
complete verification scripts. Do not mix Debian releases or add an untrusted
third-party repository.

## Rollback

```bash
./scripts/cleanup.sh
./scripts/rollback.sh
```

Cleanup only stops/removes the optional shell container after checking its
v1.1.0 ownership labels. Rollback restores the previous v1.1.0 image and
launcher/helper if their validated backups are present; otherwise it removes
only the v1.1.0-owned image and launcher/helper. The original
`10.0-repack-6` image tag is not targeted. Apps, prefixes, exchange files, and
prefix backups are preserved by default. To purge those user data directories:

```bash
./scripts/rollback.sh --purge-data
```

That option requires typing `PURGE DATA` and validates rootless Podman, the
owner marker, exclusive lock, canonical paths, ownership, and target types
before removing only `apps`, `prefix32`, `prefix64`, and `exchange` under the
project data directory. It does not touch `wine32-debian13`, other containers,
host APT, or host Wine.

An existing launcher without a v1.1.0 ownership manifest is not overwritten
automatically. Move that launcher aside yourself before installing if you
intend to replace it.
