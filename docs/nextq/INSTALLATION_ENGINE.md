# NextQ Wine Installation Engine

**Status:** design; execution is unavailable until the runtime adapter supports
the required operations.

## Inputs

Planned inputs are EXE, MSI, ZIP, 7Z, portable application directories and
signed online catalogue entries. Browsing or selecting an input does not
execute it.

## State machine

Every workflow has a durable operation ID and follows:

`PENDING → VALIDATING → PREPARING → RUNNING → VERIFYING → COMPLETED`

Failure states are `FAILED`, `CANCELLED` and `RECOVERY_REQUIRED`. A crash
after `RUNNING` never causes an automatic installer retry.

## Workflow

1. Select a local file or catalogue entry.
2. Open it read-only and validate canonical path, ownership, regular-file
   type, extension/content mismatch and configured size limits.
3. Compute SHA-256; record it as an integrity identifier, not proof of
   publisher authenticity.
4. Detect PE architecture when possible; report `unknown` rather than guess.
5. Classify the input as installer, archive, portable application or unknown.
   Classification is advisory and requires user confirmation.
6. Assess known compatibility, dependencies, runtime and architecture.
7. Prepare a plan with destination, prefix/runtime, permissions, network
   access, source, size, hash and recovery strategy.
8. Require explicit user confirmation before extraction, prefix creation or
   execution.
9. Stage files in a private operation directory. Archive extraction rejects
   traversal, links, special files, duplicate names and resource-limit
   violations.
10. Execute only through a reviewed runtime adapter. EXE/MSI dispatch must not
    become arbitrary shell execution. MSI needs explicit `msiexec` support
    from a runtime contract; the current launcher does not expose it.
11. Capture structured output, progress and cancellation state if supported.
    If the runtime cannot safely cancel, disable the cancel control rather
    than kill Wine processes.
12. Ask the user to choose/confirm the resulting executable; do not scan and
    register an arbitrary executable automatically.
13. Verify file existence, architecture and chosen launch path; register the
    application transactionally and create an OS launcher only after review.
14. Record results, compatibility evidence and audit events.

## Permissions and safety

- Per-app network, clipboard, display, exchange and audio access are separate
  permissions.
- No access to the complete host home or runtime directory.
- Host-to-Wine inputs are read-only; Wine-to-host output remains untrusted.
- No update, repair or prefix replacement without a reviewed plan. App uninstall
  opens Wine's uninstaller only in that application's ready managed prefix and
  requires a post-uninstall executable check.
  and explicit confirmation.
- A retry after a crash requires inspection and a new user decision.
- Preserve installer hashes and provenance metadata; do not silently replace
  a staged input after approval.

## Current runtime gaps

The existing `parrot-wine32` CLI launches an executable in one of two fixed
shared prefixes. It has no installer state API, app-specific prefix selector,
MSI dispatch API, operation ID, progress events or safe cancellation
interface. Accordingly, this engine is not implementable as a complete
workflow until those contracts are approved. Do not emulate them by calling
Wine or Podman outside the existing launcher policy.
