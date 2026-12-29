ALTER TABLE prefixes
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'fixed'
    CHECK (kind IN ('fixed', 'managed'));
ALTER TABLE prefixes
    ADD COLUMN last_verified_at TEXT;

CREATE TABLE installation_operations (
    id TEXT PRIMARY KEY NOT NULL,
    prefix_id TEXT NOT NULL REFERENCES prefixes(id) ON DELETE RESTRICT,
    installer_path TEXT NOT NULL,
    installer_name TEXT NOT NULL,
    installer_type TEXT NOT NULL CHECK (installer_type IN ('exe', 'msi')),
    installer_size INTEGER NOT NULL CHECK (installer_size > 0),
    installer_sha256 TEXT NOT NULL CHECK (length(installer_sha256) = 64),
    file_device INTEGER NOT NULL,
    file_inode INTEGER NOT NULL,
    file_modified_ns INTEGER NOT NULL,
    architecture TEXT NOT NULL CHECK (architecture IN ('win32', 'win64')),
    runtime_identity TEXT NOT NULL,
    state TEXT NOT NULL CHECK (
        state IN ('awaiting-confirmation', 'queued', 'preparing-prefix', 'running',
                  'cancelling', 'cancelled', 'succeeded', 'failed', 'timed-out',
                  'needs-review', 'recovery-required')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    started_at TEXT,
    finished_at TEXT,
    exit_status INTEGER,
    container_id TEXT,
    output_summary TEXT NOT NULL DEFAULT '',
    error_summary TEXT
);

CREATE UNIQUE INDEX installation_operations_active_prefix_idx
    ON installation_operations(prefix_id)
    WHERE state IN ('awaiting-confirmation', 'queued', 'preparing-prefix', 'running', 'cancelling');
CREATE INDEX installation_operations_created_idx
    ON installation_operations(created_at DESC);
