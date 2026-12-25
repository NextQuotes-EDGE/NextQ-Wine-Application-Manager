# NextQ Wine Hybrid Catalogue

**Status:** design proposal; no catalogue client or trusted keys are
implemented.

## Catalogue modes

### Local catalogue

Users may register local installers, portable application directories and
custom compatibility profiles. Local metadata is stored in SQLite; files are
copied or staged only after the user selects a destination and confirms the
operation. Local entries are unverified unless evidence supports a stronger
status.

### Online catalogue

The client may browse and search signed manifests containing application name,
publisher, version, architecture, official source URLs, dependencies,
runtime recommendations, compatibility evidence and release metadata.
Browsing is metadata-only and never runs a manifest command or installer.

## Manifest trust

- Define a strict, versioned schema and reject unknown executable/action
  fields, malformed URLs, oversized documents, duplicate IDs and invalid
  versions.
- Verify a detached signature against a locally trusted key before using the
  manifest.
- Design key bootstrap, rotation, revocation and rollback protection before
  enabling online catalogue execution.
- A manifest checksum verifies content consistency, not publisher identity.
- Download only after explicit selection; show source host, publisher,
  requested permissions, version, architecture and hash before installation.
- Stage downloads and verify the expected digest and any supported publisher
  signature before invoking the installation engine.
- Never accept catalogue-supplied shell commands, scripts or arbitrary
  runtime flags.

## Compatibility semantics

Each record uses exactly one user-facing state:

- **Verified:** tested with named application version, runtime version,
  architecture, date and a recorded test result.
- **Partially verified:** a bounded subset of workflows was tested and the
  limitation is shown.
- **Untested:** no evidence-backed execution result; never displayed as
  verified.
- **Known issues:** reproducible limitations or failures, with evidence and
  affected versions.

Compatibility evidence expires or becomes stale when the application,
runtime, dependencies or graphics stack changes.

## Resilience and privacy

- Support offline browsing from cached signed metadata, clearly showing its
  refresh time and trust state.
- Do not send local application names, installed programs or runtime details
  to a remote service unless the user explicitly requests that operation.
- Bound response size, redirects and timeouts; use TLS and validate the final
  source host.
- Log signature/schema failures without storing secrets or installer content.

## Open decisions

- Manifest format and signature algorithm.
- Trust-key bootstrap, rotation, revocation and offline recovery.
- Catalogue hosting and governance.
- Vendor publisher-signature verification by file type/OS tooling.
- Cache expiry and rollback/freeze-attack policy.
- Whether catalogue contributions are accepted and how their evidence is
  reviewed.
