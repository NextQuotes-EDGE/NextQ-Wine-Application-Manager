# Installation

## Requirements

- An amd64 Parrot OS or Debian host.
- Rootless Podman; do not run the scripts with `sudo`.
- Bash, `realpath`, `sha256sum`, and GNU core utilities.
- A local X11 or Wayland desktop for GUI applications.
- Internet access while building, to fetch the pinned Debian base and signed
  package indexes/packages from Debian Snapshot.

The installer leaves host APT sources and host Wine packages unchanged.

## Build and initialize

From the unpacked project directory:

```bash
podman info --format '{{.Host.Security.Rootless}}'
./scripts/install.sh
```

The first command must print `true`. The installation script:

1. Builds `localhost/parrot-wine32:10.0-repack-6` from `Containerfile`.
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

## Display selection

The launcher prefers native Wayland when `XDG_SESSION_TYPE=wayland` and the
selected socket exists. It exposes only that socket, read-only. Otherwise it
uses the local X11 display if `DISPLAY`, the X socket, and an Xauthority file
are available.

Use `--x11` to force the X11 path. X11 runners share the host IPC namespace for
MIT-SHM compatibility; they remain transient, rootless, network-disabled, and
receive only the selected X socket and read-only Xauthority file. Avoid
`--x11` when native Wayland works.

## Verify

```bash
./scripts/verify-wine.sh
./scripts/verify-gui.sh --32
./scripts/verify-gui.sh --64
```

The CLI verification uses temporary prefixes and removes them on exit. GUI
verification opens the built-in Wine Notepad so no separate Windows test
application is needed.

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

Cleanup only stops/removes the optional, explicitly labeled
`parrot-wine32-shell` container. Rollback also removes the project image. Both
preserve apps and prefixes. To remove those user data directories as well:

```bash
./scripts/rollback.sh --purge-data
```

That option requires typing `PURGE DATA` and removes only `apps`, `prefix32`,
and `prefix64` under the project data directory. It does not touch
`wine32-debian13`, other containers, host APT, or host Wine.
