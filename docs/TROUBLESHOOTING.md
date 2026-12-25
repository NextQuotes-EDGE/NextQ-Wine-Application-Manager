# Troubleshooting

## Podman is not rootless

Run:

```bash
podman info --format '{{.Host.Security.Rootless}}'
```

It must print `true`. Do not work around the check with `sudo` or a privileged
container.

## Wine image or prefix is missing

Run `./scripts/install.sh`. If a prefix directory exists but has no `system.reg`
and contains other files, setup refuses to overwrite it. Back it up and inspect
it before deciding whether to repair or remove it.

If the image's configured UID/GID differs from the current host user, run
`./scripts/build-image.sh`; the build uses the current UID/GID. Do not manually
change prefix ownership with recursive `chown`.

## `wine32` or `libwine:i386` is unavailable

The container build enables `i386` and installs Debian Trixie's signed
`wine32:i386` and `libwine:i386` packages at `10.0~repack-6`. Check the image
with:

```bash
./scripts/verify-wine.sh
```

If the pinned Debian Snapshot becomes unavailable, update the snapshot and
package versions together in `Containerfile`; do not add Debian repositories
to the Parrot host.

## No display socket found

For Wayland, check `XDG_SESSION_TYPE`, `XDG_RUNTIME_DIR`, and `WAYLAND_DISPLAY`;
the socket must exist. For X11, check `DISPLAY`, the corresponding
`/tmp/.X11-unix/XN` socket, and a readable `XAUTHORITY` file (or
`~/.Xauthority`). Only local Unix-domain X11 displays are supported.

## X11 window fails with MIT-SHM errors

Use the launcher's `--x11` fallback. The transient X11 runner uses
`--ipc=host` because MIT-SHM failed with private IPC on the verified host. The
default Wayland path does not share host IPC.

## Clipboard does not work on Wayland

Wine 10's native Wayland driver does not implement clipboard transfer. If the
desktop provides XWayland, start the application with `--clipboard`. This
forces the authenticated X11/XWayland path and grants the application access
to the host X server; do not use it for untrusted applications. The path
requires `xauth`; the launcher makes a mode-0600 temporary authority file
containing only the selected display's credential and removes it when the app
exits. Check that
`DISPLAY`, the corresponding `/tmp/.X11-unix/XN` socket, and `XAUTHORITY` are
available. On native X11 sessions, Wine's X11 driver provides clipboard
selections directly.

## Exchange folder refuses to mount

Run `scripts/setup-prefixes.sh` or `scripts/install.sh` to initialize the
owner-only exchange directories. The launcher refuses symlinked directories,
non-regular entries, hard links, or entries not owned by the current user.
Keep host-to-Wine inputs in `exchange/host-to-wine/`; files saved by Windows
apps appear in `exchange/wine-to-host/`. The two directions are separate, and
the host-to-Wine mount is read-only.

## Drag-and-drop is unavailable

The exchange folder does not implement native drag-and-drop. Wine 10's
Wayland driver lacks native DnD; its X11 driver implements Xdnd, but
file-manager integration through XWayland has not been verified. Use the
exchange folders for explicit file transfers.

## Wrong executable architecture

Choose `--32` for a 32-bit Windows executable and `--64` for a 64-bit one. A
Wine prefix's architecture is fixed when created; use the matching
`prefix32` or `prefix64`. The launcher does not convert an existing prefix.

## Application exits with a nonzero status after showing a window

Some GUI programs or Wine components return a nonzero status when the window
closes, even if the UI was visible and usable. Check the visible behavior and
Wine diagnostics; the launcher intentionally propagates the actual process
status rather than masking it.

## App needs network access

The launcher always uses `--network=none`. Online installers, login flows, and
network-dependent applications will not connect. This is intentional; the
release does not silently grant network access. Do not enable it for an
untrusted executable.

## Cleanup behavior

`scripts/cleanup.sh` only knows the optional `parrot-wine32-shell` container
and verifies its project label before removing it. Transient GUI containers
use `--rm`. `scripts/rollback.sh` preserves the apps and prefixes unless
`--purge-data` is supplied and confirmed.
