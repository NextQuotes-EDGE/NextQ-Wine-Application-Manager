CREATE TABLE runtime_versions (
    id TEXT PRIMARY KEY NOT NULL,
    version TEXT NOT NULL,
    image_ref TEXT NOT NULL,
    image_id TEXT,
    architecture TEXT NOT NULL CHECK (architecture IN ('amd64', 'unknown')),
    wine_version TEXT NOT NULL,
    identity_status TEXT NOT NULL CHECK (
        identity_status IN ('compatible', 'incompatible', 'unverified')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE prefixes (
    id TEXT PRIMARY KEY NOT NULL,
    runtime_version_id TEXT REFERENCES runtime_versions(id) ON DELETE RESTRICT,
    relative_path TEXT NOT NULL UNIQUE,
    architecture TEXT NOT NULL CHECK (architecture IN ('win32', 'win64')),
    wine_version TEXT NOT NULL,
    owner_uid INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (
        state IN ('creating', 'ready', 'incompatible', 'recovery-required')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE applications (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 128),
    description TEXT,
    publisher TEXT,
    version TEXT,
    icon_relpath TEXT,
    architecture TEXT NOT NULL CHECK (architecture IN ('win32', 'win64', 'unknown')),
    installation_type TEXT NOT NULL CHECK (
        installation_type IN ('portable', 'existing', 'installer')
    ),
    provenance TEXT NOT NULL CHECK (
        provenance IN ('user', 'official-catalogue', 'community-catalogue')
    ),
    source_url TEXT,
    prefix_id TEXT REFERENCES prefixes(id) ON DELETE RESTRICT,
    runtime_version_id TEXT REFERENCES runtime_versions(id) ON DELETE RESTRICT,
    executable_relpath TEXT NOT NULL,
    working_directory_relpath TEXT,
    launch_arguments_json TEXT NOT NULL DEFAULT '[]',
    installation_status TEXT NOT NULL CHECK (
        installation_status IN ('registered', 'installing', 'installed', 'failed', 'uninstalling')
    ),
    compatibility_status TEXT NOT NULL CHECK (
        compatibility_status IN ('unknown', 'user-reported', 'verified', 'incompatible')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    deleted_at TEXT
);
CREATE INDEX applications_name_idx ON applications(name COLLATE NOCASE);
CREATE INDEX applications_status_idx ON applications(installation_status, deleted_at);
CREATE INDEX applications_prefix_idx ON applications(prefix_id);

CREATE TABLE installers (
    id TEXT PRIMARY KEY NOT NULL,
    application_id TEXT REFERENCES applications(id) ON DELETE RESTRICT,
    relative_path TEXT NOT NULL,
    media_type TEXT NOT NULL CHECK (
        media_type IN ('exe', 'msi', 'zip', '7z', 'portable', 'unknown')
    ),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    detected_architecture TEXT NOT NULL CHECK (
        detected_architecture IN ('win32', 'win64', 'unknown')
    ),
    source_url TEXT,
    publisher_evidence TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE operations (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (
        kind IN ('register', 'install', 'launch', 'stop', 'uninstall', 'prefix', 'backup', 'restore', 'catalogue-import')
    ),
    state TEXT NOT NULL CHECK (
        state IN ('PENDING', 'VALIDATING', 'PREPARING', 'RUNNING', 'VERIFYING',
                  'COMPLETED', 'FAILED', 'CANCELLED', 'RECOVERY_REQUIRED')
    ),
    application_id TEXT REFERENCES applications(id) ON DELETE RESTRICT,
    prefix_id TEXT REFERENCES prefixes(id) ON DELETE RESTRICT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    started_at TEXT,
    finished_at TEXT,
    error_code TEXT,
    error_summary TEXT,
    recovery_required INTEGER NOT NULL DEFAULT 0 CHECK (recovery_required IN (0, 1))
);
CREATE INDEX operations_state_created_idx ON operations(state, created_at);
CREATE INDEX operations_application_idx ON operations(application_id);

CREATE TABLE application_installations (
    id TEXT PRIMARY KEY NOT NULL,
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    installer_id TEXT REFERENCES installers(id) ON DELETE RESTRICT,
    prefix_id TEXT NOT NULL REFERENCES prefixes(id) ON DELETE RESTRICT,
    operation_id TEXT REFERENCES operations(id) ON DELETE RESTRICT,
    status TEXT NOT NULL CHECK (
        status IN ('planned', 'running', 'verified', 'failed', 'recovery-required')
    ),
    installed_version TEXT,
    result_summary TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX installations_application_idx ON application_installations(application_id);
CREATE INDEX installations_prefix_idx ON application_installations(prefix_id);

CREATE TABLE catalogue_sources (
    id TEXT PRIMARY KEY NOT NULL,
    origin TEXT NOT NULL CHECK (origin IN ('official', 'community')),
    display_name TEXT NOT NULL,
    manifest_version TEXT NOT NULL,
    manifest_sha256 TEXT NOT NULL CHECK (length(manifest_sha256) = 64),
    imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE(origin, manifest_sha256)
);

CREATE TABLE catalogue_imports (
    id TEXT PRIMARY KEY NOT NULL,
    source_id TEXT NOT NULL REFERENCES catalogue_sources(id) ON DELETE RESTRICT,
    manifest_sha256 TEXT NOT NULL CHECK (length(manifest_sha256) = 64),
    imported_entries INTEGER NOT NULL CHECK (imported_entries >= 0),
    status TEXT NOT NULL CHECK (status IN ('completed', 'failed')),
    imported_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE catalogue_entries (
    id TEXT PRIMARY KEY NOT NULL,
    source_id TEXT NOT NULL REFERENCES catalogue_sources(id) ON DELETE RESTRICT,
    listing_id TEXT NOT NULL,
    manifest_version TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    publisher TEXT,
    version TEXT,
    architecture TEXT NOT NULL CHECK (architecture IN ('win32', 'win64', 'unknown')),
    categories_json TEXT NOT NULL,
    vendor_url TEXT,
    vendor_sha256 TEXT,
    compatibility_claim TEXT NOT NULL CHECK (
        compatibility_claim IN ('unknown', 'user-reported')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE(source_id, listing_id, manifest_version)
);
CREATE INDEX catalogue_entries_name_idx ON catalogue_entries(name COLLATE NOCASE);
CREATE INDEX catalogue_entries_arch_idx ON catalogue_entries(architecture);

CREATE TABLE compatibility_profiles (
    id TEXT PRIMARY KEY NOT NULL,
    catalogue_entry_id TEXT REFERENCES catalogue_entries(id) ON DELETE RESTRICT,
    application_id TEXT REFERENCES applications(id) ON DELETE RESTRICT,
    runtime_version_id TEXT REFERENCES runtime_versions(id) ON DELETE RESTRICT,
    architecture TEXT NOT NULL CHECK (architecture IN ('win32', 'win64', 'unknown')),
    status TEXT NOT NULL CHECK (
        status IN ('unverified', 'passed', 'failed', 'incompatible')
    ),
    evidence TEXT NOT NULL,
    tested_at TEXT
);

CREATE TABLE sessions (
    id TEXT PRIMARY KEY NOT NULL,
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    prefix_id TEXT REFERENCES prefixes(id) ON DELETE RESTRICT,
    operation_id TEXT REFERENCES operations(id) ON DELETE RESTRICT,
    process_id INTEGER,
    process_start_token TEXT,
    process_state TEXT NOT NULL CHECK (
        process_state IN ('starting', 'running', 'stopped', 'failed', 'unknown')
    ),
    started_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    ended_at TEXT,
    exit_code INTEGER,
    diagnostic_relpath TEXT
);
CREATE INDEX sessions_state_started_idx ON sessions(process_state, started_at);

CREATE TABLE integration_permissions (
    id TEXT PRIMARY KEY NOT NULL,
    application_id TEXT NOT NULL REFERENCES applications(id) ON DELETE RESTRICT,
    capability TEXT NOT NULL CHECK (
        capability IN ('network', 'file-exchange', 'clipboard', 'display', 'audio')
    ),
    decision TEXT NOT NULL CHECK (decision IN ('allow', 'deny')),
    enforcement TEXT NOT NULL CHECK (
        enforcement IN ('enforced', 'best-effort', 'unsupported')
    ),
    scope_json TEXT NOT NULL DEFAULT '{}',
    granted_at TEXT,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    revoked_at TEXT,
    UNIQUE(application_id, capability)
);

CREATE TABLE backups (
    id TEXT PRIMARY KEY NOT NULL,
    prefix_id TEXT NOT NULL REFERENCES prefixes(id) ON DELETE RESTRICT,
    relative_path TEXT NOT NULL,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
    wine_version TEXT NOT NULL,
    architecture TEXT NOT NULL CHECK (architecture IN ('win32', 'win64')),
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    state TEXT NOT NULL CHECK (
        state IN ('creating', 'verified', 'failed', 'recovery-required')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    verified_at TEXT
);

CREATE TABLE audit_logs (
    id TEXT PRIMARY KEY NOT NULL,
    operation_id TEXT REFERENCES operations(id) ON DELETE RESTRICT,
    application_id TEXT REFERENCES applications(id) ON DELETE RESTRICT,
    event_type TEXT NOT NULL,
    actor TEXT NOT NULL,
    result TEXT NOT NULL,
    details_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX audit_logs_operation_idx ON audit_logs(operation_id, created_at);
CREATE INDEX audit_logs_application_idx ON audit_logs(application_id, created_at);

CREATE TABLE settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
