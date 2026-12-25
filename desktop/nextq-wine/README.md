# NextQ Wine Desktop

An early Tauri 2 + React 19 desktop foundation for the NextQ Wine application
manager. The current milestone provides a compact-first dashboard, persisted
Compact/Comfortable/Spacious density, and read-only local Podman/image-label
discovery.

Application installation, catalogue browsing, application-specific prefixes,
process monitoring, managed stopping and permission workflows are not
implemented. The UI marks those areas as planned rather than implying they
work.

## Development

Requirements: Node.js 24+, npm, Rust, Cargo, and the Tauri Linux development
libraries (`webkit2gtk-4.1` and `librsvg2-dev`). On Debian/Parrot, install
Tauri's GTK/WebKit prerequisites separately; this project does not install
host packages.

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

The Tauri window has only core capabilities and a narrow Content Security
Policy. It exposes one native command, `get_runtime_status`. The probe uses
fixed Podman subcommands, `--remote=false`, bounded execution time, and image
reference validation. Matching labels identify expected compatibility only;
they do not prove image authenticity or package health.

See [`../../docs/nextq/ARCHITECTURE.md`](../../docs/nextq/ARCHITECTURE.md) and
[`../../docs/nextq/RUNTIME_INTEGRATION.md`](../../docs/nextq/RUNTIME_INTEGRATION.md)
for the design constraints and current runtime limitations.
