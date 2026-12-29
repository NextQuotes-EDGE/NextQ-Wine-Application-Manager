ALTER TABLE applications
    ADD COLUMN discovery_source TEXT NOT NULL DEFAULT 'user'
    CHECK (discovery_source IN ('user', 'prefix-registry', 'start-menu', 'managed-apps'));
ALTER TABLE applications
    ADD COLUMN discovery_state TEXT NOT NULL DEFAULT 'registered'
    CHECK (discovery_state IN ('discovered', 'registered', 'missing', 'needs-review', 'unsupported'));
ALTER TABLE applications
    ADD COLUMN identity_key TEXT NOT NULL DEFAULT '';
ALTER TABLE applications
    ADD COLUMN user_overrides_json TEXT NOT NULL DEFAULT '{}'
    CHECK (json_valid(user_overrides_json));
ALTER TABLE applications
    ADD COLUMN first_seen_at TEXT NOT NULL DEFAULT '';
ALTER TABLE applications
    ADD COLUMN last_seen_at TEXT NOT NULL DEFAULT '';

UPDATE applications
SET identity_key = 'legacy:' || id,
    first_seen_at = created_at,
    last_seen_at = updated_at;

CREATE UNIQUE INDEX applications_identity_key_idx ON applications(identity_key);
CREATE INDEX applications_discovery_state_idx
    ON applications(discovery_state, last_seen_at);
