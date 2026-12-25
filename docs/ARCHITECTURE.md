# Architecture

## Build image

`Containerfile` builds an amd64 Debian 13 Trixie image with Wine
`10.0~repack-6`, including both amd64 and i386 packages. The Debian base image
is digest-pinned and package indexes come from a signed Debian Snapshot.
`scripts/build-image.sh` builds a unique candidate, verifies package identity
and both Wine architectures, then promotes it to the v1.1.0 tag while keeping
the prior tag for rollback.

## Install and data

`scripts/install.sh` installs the host launcher and exchange validation helper
with staged files, a private installer lock, ownership manifest, and retained
previous copies. `scripts/setup-prefixes.sh` creates two separate
owner-only prefixes and the private exchange tree. A project ownership marker
and exclusive data-root lock guard setup and app launches.

## Application run

`bin/parrot-wine32` validates image labels, rootless cgroups v2 resource
controllers, project ownership marker, private paths, prefix architecture,
application containment, and exchange contents. It launches a transient
rootless container with no network, all capabilities dropped, `no-new-
privileges`, and a read-only root filesystem.

Writable paths are limited to the selected prefix and
`exchange/wine-to-host/`; `exchange/host-to-wine/` and the application
directory are read-only. The default display path is native Wayland. X11 is a
fallback and can be explicitly selected for clipboard integration; it mounts
only one X socket and a temporary display-scoped Xauthority file, and uses
host IPC for MIT-SHM compatibility.

## Recovery boundaries

Image and launcher rollback are implemented. Prefix backup/restore with
checksums, strict archive validation, replacement confirmation, and
interrupted-restore recovery is not implemented yet. See
[`BACKUP_RECOVERY.md`](BACKUP_RECOVERY.md).
