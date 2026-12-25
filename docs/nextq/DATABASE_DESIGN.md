# NextQ Wine SQLite Design

**Status:** proposed schema; migrations and database are not implemented.

## Storage rules

- Use SQLite with foreign keys enabled on every connection.
- Use parameterized statements and transactional metadata updates.
- Keep prefixes, installers, downloads, backups and logs in private
  filesystem paths; store only metadata and relative paths in the database.
- Use opaque text UUIDs for externally visible IDs; store timestamps in UTC
  ISO-8601 form.
- Apply numbered, checksummed migrations transactionally; never silently
  recreate a database or delete user data after a migration error.
- Use a single-writer policy or a bounded busy timeout; define WAL/backup
  behavior before shipping concurrent operations.

## Tables

| Table | Purpose and important columns |
| --- | --- |
| `applications` | `id`, `name`, `publisher`, `version`, `executable_relpath`, `icon_relpath`, `architecture`, `source`, `created_at`, `updated_at`, `deleted_at`; names are not unique, IDs are. |
| `runtimes` | Logical runtime installations: `id`, `kind`, `display_name`, `managed`, `created_at`. |
| `runtime_versions` | `id`, `runtime_id`, `version`, `image_ref`, `image_id`, `architecture`, `wine_version`, `identity_status`, `created_at`; unique runtime/version/image tuple. |
| `prefixes` | `id`, `runtime_version_id`, `relative_path`, `architecture`, `wine_version`, `owner_uid`, `state`, `created_at`, `updated_at`; unique canonical relative path. |
| `application_installations` | `id`, `application_id`, `installer_id`, `prefix_id`, `operation_id`, `status`, `installed_version`, timestamps and result summary. |
| `installers` | `id`, `application_id`, `relative_path`, `media_type`, `size_bytes`, `sha256`, `detected_architecture`, `source_url`, `publisher_evidence`, `created_at`; never stores the binary blob. |
| `catalogue_sources` | `id`, `name`, `manifest_url`, `key_id`, `enabled`, `last_refresh_at`, `trust_status`. |
| `catalogue_entries` | `id`, `source_id`, `upstream_id`, `manifest_version`, `name`, `publisher`, `version`, `architecture`, `compatibility_status`, `metadata_json`, `verified_at`; unique source/upstream/version. |
| `compatibility_profiles` | `id`, optional `catalogue_entry_id`, `runtime_version_id`, `architecture`, `status`, `evidence`, `tested_at`, `known_issues`. |
| `sessions` | Running/finished launch sessions: `id`, `application_id`, `prefix_id`, `operation_id`, `process_state`, `started_at`, `ended_at`, `exit_code`, `diagnostic_path`. |
| `operations` | Workflow state: `id`, `kind`, `state`, `application_id`, `prefix_id`, `created_at`, `started_at`, `finished_at`, `error_code`, `error_summary`, `recovery_required`. |
| `integration_permissions` | `id`, `application_id`, `capability`, `decision`, `scope_json`, `granted_at`, `updated_at`, `revoked_at`; unique app/capability/scope. |
| `backups` | `id`, `prefix_id`, `relative_path`, `sha256`, `wine_version`, `architecture`, `size_bytes`, `created_at`, `verified_at`, `state`. |
| `audit_logs` | `id`, optional `operation_id`/`application_id`, `event_type`, `actor`, `created_at`, `result`, `details_json`; redact secrets and sensitive file contents. |
| `settings` | `key`, `value_json`, `updated_at`; includes UI density and non-secret preferences. |

## Relationships and indexes

- `runtime_versions.runtime_id → runtimes.id`.
- `prefixes.runtime_version_id → runtime_versions.id`.
- `application_installations` references applications, installers, prefixes
  and operations.
- `sessions` references applications, prefixes and operations.
- `catalogue_entries.source_id → catalogue_sources.id`;
  compatibility profiles may reference a catalogue entry and runtime version.
- Backups reference prefixes; audit events reference operations and
  applications when applicable.
- Add indexes on all foreign keys, `operations(state, created_at)`,
  `sessions(process_state, started_at)`, `applications(name)`,
  `catalogue_entries(source_id, name)`, and compatibility status.
- Use `ON DELETE RESTRICT` for runtime versions/prefixes with history.
  Prefer soft-delete for applications; purge requires an explicit workflow.

## Constraints and state

Use `CHECK` constraints for architecture (`win32`, `win64`, `unknown`),
compatibility status, permission decision and operation state. Operation state
transitions are validated by the Rust service; database constraints provide
defense in depth. Operation states:

`PENDING`, `VALIDATING`, `PREPARING`, `RUNNING`, `VERIFYING`, `COMPLETED`,
`FAILED`, `CANCELLED`, `RECOVERY_REQUIRED`.

Persist transition events to `audit_logs` in the same transaction as the
operation update. A crash must leave enough data to resume safe recovery, not
to rerun an installer automatically.

## Open schema decisions

- Exact SQLite minimum version, WAL mode and backup strategy.
- Whether application soft deletion is required in v1.
- Whether installation history can contain multiple applications per prefix
  during a compatibility transition.
- Retention and redaction policy for audit and diagnostic records.
- Key storage approach for catalogue trust material (never store private keys
  in the database).
