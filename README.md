# NextQ Wine Application Manager

Rootless Podman Wine for running 32-bit and 64-bit Windows applications on an
amd64 Parrot/Debian host. Wine is installed only in a Debian 13 (Trixie)
container; this project does not add host APT repositories or install Wine on
the host.

This repository provides the runtime foundation for the planned NextQ Wine
desktop manager. It currently ships the `parrot-wine32` command-line runtime;
the Tauri/React desktop interface, application catalogue, and per-application
prefix management are not implemented yet.

The image pins the Debian amd64 base digest, Debian's signed package snapshot
from `20261218T000000Z`, and Wine `10.0~repack-6`. The package set includes
`wine`, `wine64`, `wine32:i386`, `libwine:amd64`, and `libwine:i386`.
The minimal base image lacks CA certificates, so the build bootstraps them
from Debian's HTTP snapshot using APT's signed repository metadata, then uses
HTTPS for the Wine package indexes and downloads.

## Install

Requirements: rootless Podman, Bash, `realpath`, and an active local X11 or
Wayland desktop. Building the image requires Internet access to the official
Debian snapshot service.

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
  mounts one X socket and one read-only Xauthority file. A transient X11
  runner uses `--ipc=host` because Wine's MIT-SHM requests failed with a
  private IPC namespace on the verified host.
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
capabilities, and enables `no-new-privileges`. The apps directory is mounted
read-only; only the selected Wine prefix is writable. No privileged container
or broad host-filesystem mount is used.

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

## Planned desktop interface

The planned native desktop interface will default to Compact density and offer
Compact, Comfortable, and Spacious modes. Density will adjust component
typography, spacing, controls, navigation, and cards directly—without browser
zoom or whole-interface CSS transforms. The desktop interface is not included
in the current runtime.

## Optional persistent shell

After building the image, `compose.yaml` can start an optional rootless,
network-disabled shell container:

```bash
podman compose up -d
podman compose exec wine32-shell /bin/sh
podman compose down
```

The GUI launcher does not depend on this optional container. The rollback
script only targets the optional container named `parrot-wine32-shell` and the
`localhost/parrot-wine32:10.0-repack-6` image. It never targets the existing
`wine32-debian13` container.

## Project contents

- `Containerfile` and `compose.yaml`: pinned Debian/Wine image and optional
  rootless shell configuration.
- `scripts/`: build, installation, prefix setup, verification, cleanup, and
  rollback.
- `bin/parrot-wine32`: host-side Windows GUI launcher.
- `docs/`: installation, test results, and troubleshooting.

Wine prefixes, application binaries, container state, and personal data are
not part of this source release.
