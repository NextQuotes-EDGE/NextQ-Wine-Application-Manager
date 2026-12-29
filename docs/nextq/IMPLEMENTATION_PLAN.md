# NextQ Wine Implementation Plan

**Status:** Phases 1-3 foundations are implemented in the worktree, including
managed-prefix lifecycle and per-app permission controls. No real installer
or end-to-end desktop runtime operation has been exercised; later product
phases remain open.

## Phase 0 — Runtime assessment

**Scope:** inspect the current `parrot-wine32` source and document supported
interfaces, state ownership, security boundaries and gaps.

**Deliverables:** `RUNTIME_INTEGRATION.md`.

**Verification:** source-based claims trace to the launcher/scripts and current
tests.

**Exit:** no unsupported runtime behavior is assumed.

## Phase 1 — Desktop foundation and read-only runtime discovery

**Scope:** Tauri 2 shell, React 19/TypeScript UI, Rust service, compact density
setting and read-only runtime status. Initial discovery uses fixed-argument,
read-only Podman inspection and reports only the evidence it actually
verifies. SQLite migrations and persistent permission profiles are now
implemented.

**Delivered areas:** `desktop/nextq-wine/src/`, `src-tauri/`, UI
density/settings, the typed read-only runtime-status command and adapter
discovery tests. The desktop app is currently a subproject in this repository; its native
commands use the existing Wine runtime through the controlled launcher.

- Security review: Tauri capability allowlist, webview CSP, no shell API,
canonical storage root and no mutation during discovery.
- Tests: frontend unit tests, Rust adapter/core unit tests, database migration
tests and an opt-in read-only live probe of the local runtime.
- Exit: UI opens compact by default; all three densities persist and
re-render; discovery is read-only; runtime gaps are shown honestly.

**Current result:** the local foundation is in `desktop/nextq-wine`;
frontend typecheck, tests and production build pass. Rust core/adapter tests
and a native workspace build pass in the current environment.

## Phase 2 — Application registry and launch management

**Scope:** local metadata, application registration, launch plan and
runtime-adapter invocation through the existing launcher only. The delivered
workflow also persists launch/uninstall operations and per-app permission
profiles, supports graceful exact-container stopping, and uses Wine's
uninstaller only for the app's own ready managed prefix.

- Dependency: resolve shared-prefix behavior and a versioned runtime
  capability/operation contract.
- Security review: path containment, argv forwarding, permission checks,
  logging and no shell interpolation.
- Tests: valid/invalid application paths, architecture mismatch, concurrency,
  permissions, mocked launch and current-runtime regression.
- Exit: supported launch workflows are enabled and reported. Network and
  clipboard default to denied; display defaults to allowed for GUI apps.

## Phase 3 — Local EXE/MSI installer foundation

**Scope:** local EXE/MSI inspection, privately staged operations, explicit
confirmation, execution in a dedicated managed prefix, and recovery state.
The implemented successful-exit path rescans the selected prefix and only
reports success when new registered executable evidence is discovered.
Archive extraction, publisher verification and compatibility assessment
remain future work.

- Security review: archives, path traversal, executable provenance, explicit
  network grants and interrupted operations.
- Tests: symlinks, oversized/changed inputs, launcher argument and prefix
  isolation, failure/recovery state, and no automatic retry.
- Exit: installer exit is verified against prefix discovery evidence; absent
  or incomplete evidence requires review. Actual installer compatibility
  still requires controlled runtime testing.

## Phase 4 — Hybrid catalogue

**Scope:** local catalogue and signed online metadata, search, cache,
publisher/source display and compatibility evidence.

- Security review: signing trust, key rotation, redirects, downloads and
  schema validation.
- Tests: invalid signatures, malformed manifests, replay/stale cache and
  offline behavior.
- Exit: no catalogue content can directly execute a command or installer.

## Phase 5 — Prefix and backup management

**Scope:** per-app prefixes, lock lifecycle, compatible runtime metadata,
backup/restore UI and recovery records.

- Dependency: additive runtime API and explicit migration policy. Never
convert existing shared prefixes automatically.
- Tests: architecture mismatch, lock contention, corruption, recovery and
non-destructive migration fixtures.
- Exit: explicit restore confirmation and tested recovery without killing
Wine processes.

## Phase 6 — Clipboard and desktop integration

**Scope:** permissioned clipboard, exchange files and future DnD where the
actual display stack supports it.

- Security review: X11/XWayland IPC risk, Wayland protocol support, scoped
  mounts, per-app grants and user consent.
- Tests: X11 and Wayland separately, both prefix architectures, Unicode,
  file transfer and supported DnD.
- Exit: no claim based only on source inspection; report unsupported paths.

## Phase 7 — Security hardening and complete testing

**Scope:** adversarial tests, operation recovery, resource limits, permission
review and audit behavior.

- Tests: injection, traversal, symlinks, catalogue trust, unauthorized
  network/IPC, resource exhaustion and runtime regression.
- Exit: all critical tests pass; no destructive host tests.

## Phase 8 — Packaging and release readiness

**Scope:** Parrot packaging, upgrades, uninstall/rollback docs, SBOM,
provenance and release evidence.

- Tests: clean install/upgrade/rollback in disposable environments and
  desktop verification.
- Exit: owner approval before any tag, release or publication.

## Change control

Each approved phase gets a bounded branch, reviewable commits, local project
logs, a security review, tests/results and known-issue update. Do not push,
merge, create remote branches or publish releases without explicit
authorization. Critical failures block progression.
