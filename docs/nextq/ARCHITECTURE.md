# NextQ Wine Architecture

**Status:** architecture reference; the user authorized implementation of the
initial desktop foundation.

**Product boundary:** a desktop management layer above the existing
`parrot-wine32` runtime, not a replacement Wine engine.

## Goals

- Provide a native Linux desktop manager for installing, registering,
  launching, backing up and diagnosing Windows applications.
- Preserve rootless Podman and the existing Wine package/security behavior.
- Keep application UI logic separate from host operations and policy.
- Make unsupported runtime capabilities explicit.
- Default to a compact, information-dense desktop interface without reducing
  readability or accessibility.

## Technology and process boundaries

| Layer | Proposed technology | Responsibility |
| --- | --- | --- |
| Desktop shell | Tauri 2 (foundation implemented) | Window lifecycle, explicit IPC capabilities, packaging and OS integration. |
| Frontend | React 19, TypeScript, Tailwind CSS (foundation implemented) | Views, forms, tables, density tokens and accessible interaction. |
| Native service | Rust (read-only discovery implemented) | Validation, authorization, operation orchestration, database transactions, logging and the runtime adapter. |
| Metadata | SQLite (planned) | Applications, operations, permissions, compatibility metadata and references to filesystem data. |
| Runtime | Existing `parrot-wine32` | Isolated execution, Wine architecture and prefix operations that the runtime explicitly supports. |

The webview must not run arbitrary shell commands. Frontend requests go only
through allowlisted Tauri commands with typed inputs. Rust performs
authorization and filesystem validation again; frontend validation is for
usability, not a security boundary. No remote web content is loaded into the
privileged webview.

## Logical components

1. **Desktop UI:** Overview, Applications, Catalogue, Install, Runtimes &
   Prefixes, Security & Permissions, Backups & Recovery, Diagnostics & Logs,
   and Settings.
2. **Application control service:** validates requests, applies permission
   policy, creates operation records, coordinates recovery and emits
   structured status events.
3. **Runtime adapter:** read-only discovery and supported operations through
   a versioned contract. Initially it may expose only the capabilities
   available through the current CLI.
4. **Prefix manager:** architecture checks, locks, backup metadata and
   recovery. It must not silently transform the two existing shared prefixes
   into per-application prefixes.
5. **Compatibility engine:** records executable architecture, runtime
   availability, dependencies, graphics needs and evidence-backed
   compatibility status.
6. **Catalogue client:** parses and verifies structured metadata; browsing
   never executes an installer.
7. **Persistence layer:** SQLite metadata and numbered migrations; prefix,
   installer and backup contents remain ordinary files in private directories.

## Request/data flow

1. React submits a typed request to a specific Tauri command.
2. Rust validates identifiers, arguments, file type, canonical paths,
   ownership, permission grants and operation state.
3. A SQLite transaction records a `PENDING` operation and its audit event.
4. The control service obtains the required lock and calls the runtime adapter.
5. The adapter invokes only a documented runtime operation using an argument
   vector; it never evaluates shell text.
6. Rust records structured progress/results and releases locks on completion
   or recovery.
7. React renders the returned status. Success is shown only after the
   operation's verification stage has completed.

The current runtime cannot supply stable operation IDs, progress events,
managed stopping, or per-app prefixes. The UI must not simulate these
capabilities. A versioned runtime extension or a reduced supported workflow
must be approved before those views become operational.

Initial read-only discovery may inspect rootless Podman and the configured
local image using fixed-argument `Command` calls, without starting a container
or touching prefixes. It can report local label compatibility only; it cannot
establish package authenticity or runnable health. Do not parse human `--help`
output as a protocol.

## Application and filesystem model

Proposed NextQ root:

```text
${XDG_DATA_HOME:-$HOME/.local/share}/nextq-wine/
├── applications/
├── prefixes/
├── runtimes/
├── installers/
├── backups/
├── cache/
├── exchange/
│   ├── host-to-wine/
│   └── wine-to-host/
├── logs/
└── state/
```

This is a proposed NextQ-owned root, not a migration of
`~/.local/share/parrot-wine32`. Initial discovery must be read-only. Existing
runtime data is never moved, adopted, recursively chmod'ed, or deleted
automatically. Application records contain IDs and paths relative to the
NextQ root; the database never stores a prefix or installer binary.

One application per prefix is the target policy. The current runtime only
supports fixed shared 32-bit and 64-bit prefixes, so the target policy is
blocked on a separately reviewed adapter/runtime contract.

## Operation and failure model

Every mutation has an opaque operation ID and one state:

`PENDING → VALIDATING → PREPARING → RUNNING → VERIFYING → COMPLETED`

Terminal alternatives are `FAILED`, `CANCELLED`, or `RECOVERY_REQUIRED`.
Transitions are persisted transactionally. The UI must display incomplete
operations and offer safe recovery; it must not automatically rerun an
installer or destroy user data after a crash.

## Compact desktop UI and density

Compact is the default. Density changes actual component typography,
spacing, control heights, card padding, navigation dimensions and layout
columns. Do not apply browser zoom, root transforms, or a whole-window CSS
scale.

Token values below are starting targets at the user's effective 100% scale.
Use `rem`/CSS variables and normal layout so OS scaling and user zoom remain
effective.

| Token | Compact (default) | Comfortable | Spacious |
| --- | --- | --- | --- |
| Body text | about 13px | about 14px | about 15px |
| Secondary text | 11–12px | 12–13px | 13–14px |
| Section heading | 15–18px | 16–19px | 18–20px |
| Page heading | 20–22px | 22–24px | 24–26px |
| Standard icon | 16px | 18px | 20px |
| Navigation icon | 16–18px | 18px | 20px |
| Button height | 30–34px | 36–40px | 42–46px |
| Input height | 32–36px | 38–42px | 44–48px |
| Base spacing | 8px | 12px | 16px |
| Card padding | 10–12px | 14–16px | 18–20px |
| Sidebar width | about 216px | about 232px | about 256px |

Specific visual heights are not permission to shrink focus outlines, hit
regions, destructive confirmations, security warnings or keyboard usability.
Use larger warning/dialog tokens where needed. The density preference updates live and persists in the current desktop
webview's local storage. A future native settings/database layer may move it
to a `settings` table.

Desktop layout guidance:

- Prefer compact tables/lists for applications and operations; use cards only
  where their action hierarchy is clearer.
- Keep dashboard statistics small and useful; avoid oversized illustrations
  and decorative empty space.
- At narrower desktop widths, collapse or icon-rail the sidebar and reflow
  grids; avoid unnecessary horizontal scrolling.
- Maintain visible focus, logical tab order, keyboard-operable dialogs,
  readable contrast, reduced-motion support and high-contrast/system color
  behavior.
- Test at normal and increased OS display scaling; do not force a fixed
  viewport or font-size override.

## Decisions requiring review

- Whether to extract the desktop app into a separate repository or keep it as
  a separately packaged subproject. It currently lives under `desktop/` in
  this repository; the Wine runtime remains unchanged.
- How NextQ-managed application files are safely staged or exposed to the
  current launcher, which accepts files only beneath its own `apps/` root.
- The additive runtime protocol needed for per-app prefixes, operation IDs,
  progress and safe stop semantics.
- Whether the first usable release can offer shared fixed prefixes, or must
  wait for app-specific prefix support.
- How image authenticity is established beyond current labels/package checks.
- Which catalogue signing format, key distribution and rotation process are
  trusted.
- Whether network permission is per application, per launch, or a persistent
  grant.
- Audio integration and its host-session access boundary.
- Minimum interactive target policy when Compact density is selected.

## Implementation boundary

The initial desktop shell, density setting and read-only runtime identity
probe are implemented under `desktop/nextq-wine`. The remaining decisions
above still constrain future phases: unsupported operations stay visibly
inactive until their runtime/security contracts are implemented and verified.
