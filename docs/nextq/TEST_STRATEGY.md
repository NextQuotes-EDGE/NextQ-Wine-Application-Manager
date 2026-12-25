# NextQ Wine Test Strategy

**Status:** proposed; the desktop application is not implemented.

## Test layers

### Rust unit tests

- Input schemas, path canonicalization, ownership and symlink rejection.
- Runtime capability parsing and unknown-version behavior.
- Permission policy, operation state transitions and error mapping.
- Installer classification, architecture detection and compatibility
  evaluation.
- SQLite migrations, constraints, transactions, locks and audit records.
- Catalogue schema, signature verification and key-rotation behavior.

### Frontend tests

- Vitest/React Testing Library for form validation, operation states,
  permission confirmation, empty/error states and density persistence.
- Keyboard-only workflows, visible focus, accessible names, contrast tokens
  and warning prominence.
- Verify Compact (default), Comfortable and Spacious all update typography,
  spacing, navigation, card layout and control dimensions without transforms.
- Use representative desktop viewports (including 1024×768 and 1280×720),
  increased display scaling, text zoom and reduced-motion preferences.
- Assert no unnecessary horizontal scroll and that dense content remains
  legible.

### Tauri and runtime integration

- Mock the runtime adapter for deterministic tests; test argument arrays and
  ensure no shell invocation is possible.
- Use a fake `parrot-wine32` executable to test missing binary, wrong version,
  malformed output and launcher failure.
- Run real rootless Podman tests only in disposable data roots and fixture
  prefixes. Assert `--network=none`, no privileged mode, capability drop,
  resource limits and permitted mount boundaries.
- Do not launch against or replace the user's existing prefixes/container in
  regression tests.

### Catalogue and installer security

- Traversal, absolute paths, symlinks, hardlinks, special archive members,
  duplicate names, resource exhaustion and corrupted checksums.
- Invalid/unknown signatures, revoked keys, stale manifests, redirects,
  malformed metadata and command injection attempts.
- Installer files mislabeled by extension, oversized downloads, unsupported
  architectures and ambiguous classification.
- Interrupted operations must enter recovery/failed states and never
  automatically rerun installers.

### Desktop verification

Report these independently:

- Headless webview/UI tests.
- Headless X11/XWayland tests.
- Real X11 desktop checks.
- Real Wayland desktop checks.
- Host↔Wine clipboard text and Unicode in both architectures.
- File exchange each direction.
- Native drag-and-drop only where the actual drivers/compositor support it.

No headless test substitutes for real desktop behavior. Do not read or
overwrite a user's active clipboard without an isolated test selection and
explicit test procedure.

## Regression invariants

Every release candidate must verify:

- No host APT or host Wine changes.
- No privileged Podman invocation.
- No deletion of unrelated containers or prefixes.
- No implicit migration or overwrite of `parrot-wine32` data.
- Network remains disabled unless an explicit, tested permission says
  otherwise.
- Existing rootless, read-only and narrow-mount protections remain intact.
- Exact runtime identity/version is checked and unsupported capabilities are
  not advertised.

## Test result reporting

Record command, environment, expected/actual result, status and diagnostics.
Separate unit, integration, security, headless GUI and real desktop outcomes.
Never label unexecuted or simulated tests as passed.
