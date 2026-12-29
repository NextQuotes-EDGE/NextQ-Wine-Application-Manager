ALTER TABLE applications
    ADD COLUMN network_allowed INTEGER NOT NULL DEFAULT 0
    CHECK (network_allowed IN (0, 1));
ALTER TABLE applications
    ADD COLUMN clipboard_allowed INTEGER NOT NULL DEFAULT 0
    CHECK (clipboard_allowed IN (0, 1));
ALTER TABLE applications
    ADD COLUMN display_allowed INTEGER NOT NULL DEFAULT 1
    CHECK (display_allowed IN (0, 1));

CREATE TABLE runtime_operations (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('launch', 'uninstall')),
    application_id TEXT REFERENCES applications(id) ON DELETE RESTRICT,
    prefix_id TEXT,
    architecture TEXT NOT NULL CHECK (architecture IN ('win32', 'win64')),
    state TEXT NOT NULL CHECK (
        state IN ('starting', 'running', 'stopping', 'stopped', 'exited',
                  'failed', 'needs-review', 'recovery-required')
    ),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    started_at TEXT,
    finished_at TEXT,
    exit_status INTEGER,
    output_summary TEXT NOT NULL DEFAULT '',
    error_summary TEXT
);

CREATE UNIQUE INDEX runtime_operations_active_prefix_idx
    ON runtime_operations(prefix_id)
    WHERE prefix_id IS NOT NULL AND state IN ('starting', 'running', 'stopping');
CREATE INDEX runtime_operations_created_idx
    ON runtime_operations(created_at DESC);
