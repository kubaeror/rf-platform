-- Wave 4 T1: append-only admin audit log.
--
-- `admin_audit_log` records every state-changing admin API request
-- (`POST`/`PUT`/`PATCH`/`DELETE`) with the authenticated actor, normalized
-- action and target, outcome (`SUCCESS`/`DENIED`/`ERROR`), a small JSONB
-- detail object, source IP, and timestamp. The API middleware writes the row
-- after the handler returns, including `403` denials from the admin guard.
-- Only non-sensitive metadata is stored: `detail` is always a JSON object and
-- must never contain request bodies, query strings, headers, passwords, tokens,
-- or other secrets. `actor_username` is kept as a historical label even after
-- the referenced user is deleted (`actor_user_id` becomes NULL).
--
-- The table is append-only. `rf_api` may only `SELECT` and `INSERT` it; it has
-- no `UPDATE`, `DELETE`, or `TRUNCATE` privilege. `rf_backup` gets `SELECT`
-- for dumps; `rf_watchdog`, `rf_ingestor`, `rf_live`, `rf_maint`, and
-- `rf_bts_matcher` are explicitly denied, and PUBLIC has no access. The role
-- grants are guarded by `pg_roles` because runtime roles may not exist yet on
-- a migration-only database; `scripts/bootstrap-db-roles.sh` converges the
-- same matrix and `scripts/check-db-roles.sh` asserts it.
--
-- Retention is 365 days. There is no automatic pruner or DELETE grant: the
-- owner/migration role runs the manual cleanup documented in
-- `docs/runbooks/admin-audit.md`:
--   DELETE FROM admin_audit_log WHERE created_at < now() - interval '365 days';
-- A trigger or rule is intentionally not used; retention is an owner-only
-- maintenance operation and the API role can never rewrite or delete history.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 52 in the same change.

CREATE TABLE admin_audit_log (
    id bigserial PRIMARY KEY,
    actor_user_id uuid REFERENCES users(id) ON DELETE SET NULL,
    actor_username text NOT NULL,
    action text NOT NULL,
    target_type text NOT NULL,
    target_id text,
    outcome text NOT NULL,
    detail jsonb NOT NULL DEFAULT '{}'::jsonb,
    source_ip inet,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT admin_audit_log_outcome_chk
        CHECK (outcome IN ('SUCCESS', 'DENIED', 'ERROR')),
    CONSTRAINT admin_audit_log_detail_object_chk
        CHECK (jsonb_typeof(detail) = 'object'),
    CONSTRAINT admin_audit_log_action_chk
        CHECK (char_length(action) BETWEEN 1 AND 120),
    CONSTRAINT admin_audit_log_actor_chk
        CHECK (char_length(actor_username) BETWEEN 1 AND 128)
);

CREATE INDEX admin_audit_log_created_idx
    ON admin_audit_log (created_at DESC, id DESC);
CREATE INDEX admin_audit_log_actor_idx
    ON admin_audit_log (actor_user_id, created_at DESC);
CREATE INDEX admin_audit_log_action_idx
    ON admin_audit_log (action, created_at DESC);

REVOKE ALL ON TABLE admin_audit_log FROM PUBLIC;
REVOKE ALL ON SEQUENCE admin_audit_log_id_seq FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        -- Append-only: the API may append and read, never update or delete.
        REVOKE ALL ON TABLE admin_audit_log FROM rf_api;
        GRANT SELECT, INSERT ON TABLE admin_audit_log TO rf_api;
        GRANT USAGE, SELECT ON SEQUENCE admin_audit_log_id_seq TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE admin_audit_log FROM rf_backup;
        GRANT SELECT ON TABLE admin_audit_log TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_watchdog',
        'rf_ingestor',
        'rf_live',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE admin_audit_log FROM %I',
                role_name
            );
            EXECUTE format(
                'REVOKE ALL ON SEQUENCE admin_audit_log_id_seq FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
