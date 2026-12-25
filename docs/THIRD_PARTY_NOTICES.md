# Third-party notices

The repository contains project scripts, documentation, and configuration
licensed under the MIT License in [`../LICENSE`](../LICENSE).

The container build installs third-party software from Debian's signed Debian
13 (Trixie) Snapshot repositories:

- Wine and `libwine`, licensed under the licenses stated by the Debian source
  packages (Wine is primarily LGPL-2.1-or-later).
- Debian base-system packages, each under the license declared by its Debian
  package metadata.
- Debian's archive keyring and package metadata, under their Debian project
  licenses.

Podman is a host-side runtime prerequisite and is not copied into the
container image by this project. No third-party Windows application, Wine
prefix, or other application payload is distributed.

For the full license text of installed components, use Debian package
metadata and the corresponding copyright files in the built image, for
example `/usr/share/doc/wine/copyright` and
`/usr/share/doc/libwine/copyright`.
