-- Wave 3 T6: Atom alert feed tokens.
--
-- Each user owns at most one rotating Atom feed token. `watchdog_feed_tokens`
-- stores only the SHA-256 hex digest of the raw token (`rfwf_` followed by 32
-- random bytes encoded as unpadded base64url) in `token_hash`; the raw token is
-- returned once by `POST /api/v1/watchdogs/feed-token` and is never persisted
-- or returned by any read endpoint. Rotating overwrites the user's row (the old
-- token stops working immediately) and deleting removes it; both operations
-- keep one row per user. The public feed route
-- `/api/v1/feeds/watchdogs/{token}.atom` hashes the presented token, updates
-- `last_used_at`, and reads at most 50 recent `alert_events` for that owner
-- without selecting `payload`, `dedupe_key`, or any watchdog endpoint.
--
-- Grants: `rf_api` needs `SELECT, INSERT, UPDATE, DELETE` for the protected
-- management routes and the public feed's lookup/update. `rf_backup` gets
-- `SELECT`; `rf_ingestor`, `rf_live`, `rf_watchdog`, `rf_maint`, and
-- `rf_bts_matcher` are explicitly denied. `rf_api` and `rf_backup` may not
-- exist yet when a migration-only database is created, so their grants are
-- guarded by `pg_roles`. `scripts/bootstrap-db-roles.sh` converges the same
-- matrix and `scripts/check-db-roles.sh` asserts it. No new roles, sequences,
-- or triggers are introduced.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 49 in the same change.

CREATE TABLE watchdog_feed_tokens (
    user_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    token_hash char(64) NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz
);

REVOKE ALL ON TABLE watchdog_feed_tokens FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE
            ON TABLE watchdog_feed_tokens TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        GRANT SELECT ON TABLE watchdog_feed_tokens TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE watchdog_feed_tokens FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
