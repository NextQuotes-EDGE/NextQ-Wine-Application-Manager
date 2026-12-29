# NextQ Wine Desktop

A Tauri 2 + React 19 desktop manager in active implementation. It provides a
compact-first interface, persisted Compact/Comfortable/Spacious density,
read-only local Podman/image-label discovery, a versioned SQLite registry,
read-only discovery of installed applications in the fixed prefixes, managed
app directory, and Flatpak Wine prefixes (external entries are read-only and
cannot be launched through NextQ), registration/search, review
of ambiguous entries, and explicit-approval launch through the
`parrot-wine32` CLI. The Install page supports local EXE/MSI inspection,
dedicated prefix creation, SHA-256-bound confirmation, private staging,
persistent recent-operation history, exact-container cancellation, and
recovery state. Managed-prefix installation now triggers a read-only rescan
and is marked successful only when newly discovered executable evidence is
found. Application launches, Wine uninstallation, exact-container graceful
stopping, and persisted per-app network/clipboard/display grants are also
available. Existing
shared prefixes are never used as an installer fallback. The product is a
compact runtime Control Center, not a catalogue or software store.

Installer hashes identify file contents but do not prove publisher
authenticity. A successful installer exit without new executable evidence is
marked for review. Uninstallation opens Wine's uninstaller in the application's
own ready managed prefix and reports the result of a post-uninstall rescan.
Network and clipboard access default to denied; clipboard uses X11/XWayland
and requires display permission. GUI display access defaults to allowed.
The Local Catalogue is an offline view of registered/discovered application
metadata; it does not import executable catalogues or download software.
Backups and recovery use the existing checksummed `backup-prefixes.sh` and
`restore-prefixes.sh` workflows with explicit confirmation. The Diagnostics
page presents a read-only local state snapshot. The launcher uses one
data-root lock, so concurrent runtime operations are serialized.

## Development

Requirements: Node.js 24+, npm, Rust, Cargo, `pkg-config`, and the Tauri Linux
development libraries. On Debian/Parrot, install the native build prerequisites
separately; this project does not install host packages:

```sh
sudo apt install build-essential libssl-dev libxdo-dev \
  libglib2.0-dev libgtk-3-dev libwebkit2gtk-4.1-dev librsvg2-dev
```

`gobject-2.0.pc` is provided by `libglib2.0-dev`. With the distribution
packages, `pkg-config` finds it in its standard search path; setting
`PKG_CONFIG_PATH` manually is normally unnecessary. If using a custom sysroot,
set `PKG_CONFIG_PATH` to the directory containing the sysroot's `.pc` files.

```sh
npm install
npm run test
npm run build
npm run tauri dev
```

The runtime probe only reads local Podman version/rootless/cgroups metadata
and inspects the configured local image. It does not pull an image, start a
container, inspect or modify prefixes, or invoke a shell. Set
`NEXTQ_WINE_IMAGE` to inspect a different local image reference.

## Security boundary

The Tauri window has a narrow Content Security Policy and only core plus
native-dialog capabilities. Native commands provide the local runtime probe,
SQLite-backed application registration/search, read-only discovery,
managed-prefix creation, the confirmed installer workflow, and persisted
launch/uninstall operations. The runtime
probe uses fixed Podman subcommands,
`--remote=false`, bounded execution time, and image reference validation.
Matching labels identify expected compatibility only; they do not prove image
authenticity or package health. Application scans are bounded, read-only, and
limited to the private runtime data directory. Installer execution uses only
a ready managed prefix, disables networking and the shared exchange mount,
and retains the original installer. Runtime controls bind stop requests to the
operation's container identity, send TERM only, and never force-terminate it.

See [`../../docs/nextq/ARCHITECTURE.md`](../../docs/nextq/ARCHITECTURE.md) and
[`../../docs/nextq/RUNTIME_INTEGRATION.md`](../../docs/nextq/RUNTIME_INTEGRATION.md)
for the design constraints and current runtime limitations.
