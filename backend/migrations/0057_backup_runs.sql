-- Wave 5 T9: append-only backup run history for SLO status and metrics.
--
-- `backup_runs` records each PostGIS/SeaweedFS backup attempt. The backup
-- scripts insert one finalized row after the run completes: `started_at` is
-- captured at script start, `finished_at` at completion, `status` is SUCCESS
-- only after the full upload/write and verification succeeded, and FAILED
-- records a bounded, URL/password-redacted error message. The table still
-- allows `RUNNING` with a null `finished_at` for a future long-running status
-- writer, but the shipped scripts never insert in-progress rows, which keeps
-- `rf_backup` strictly append-only (no UPDATE/DELETE grant).
--
-- Grants: `rf_backup` may SELECT and INSERT on `backup_runs`, and has USAGE
-- plus SELECT on `backup_runs_id_seq` (the generic dump sequence read is
-- required by `pg_dump` to dump sequence state, while INSERT uses USAGE). The
-- role has no UPDATE/DELETE/TRUNCATE grant and still writes no other table.
-- `rf_api` may SELECT only for `/api/v1/admin/slo` and `/metrics`; it has no
-- INSERT or sequence access. `rf_ingestor`, `rf_live`, `rf_watchdog`,
-- `rf_maint`, `rf_bts_matcher`, and PUBLIC are explicitly denied on the table
-- and sequence. Role grants are guarded by `pg_roles` because runtime roles
-- may not exist on a migration-only database;
-- `scripts/bootstrap-db-roles.sh` converges the same matrix and
-- `scripts/check-db-roles.sh` asserts it.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 57 in the same change.

CREATE TABLE backup_runs (
    id bigserial PRIMARY KEY,
    backup_kind varchar(20) NOT NULL,
    status varchar(20) NOT NULL,
    started_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz,
    size_bytes bigint,
    error text,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT backup_runs_kind_chk CHECK (backup_kind IN ('POSTGIS', 'SEAWEEDFS')),
    CONSTRAINT backup_runs_status_chk CHECK (status IN ('RUNNING', 'SUCCESS', 'FAILED')),
    CONSTRAINT backup_runs_finished_chk CHECK (status = 'RUNNING' OR finished_at IS NOT NULL),
    CONSTRAINT backup_runs_size_chk CHECK (size_bytes IS NULL OR size_bytes >= 0),
    CONSTRAINT backup_runs_error_len_chk CHECK (error IS NULL OR char_length(error) <= 1000)
);

CREATE INDEX backup_runs_kind_finished_idx ON backup_runs (backup_kind, finished_at DESC);

REVOKE ALL ON TABLE backup_runs FROM PUBLIC;
REVOKE ALL ON SEQUENCE backup_runs_id_seq FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON TABLE backup_runs FROM rf_api;
        GRANT SELECT ON TABLE backup_runs TO rf_api;
        REVOKE ALL ON SEQUENCE backup_runs_id_seq FROM rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE backup_runs FROM rf_backup;
        GRANT SELECT, INSERT ON TABLE backup_runs TO rf_backup;
        REVOKE ALL ON SEQUENCE backup_runs_id_seq FROM rf_backup;
        -- USAGE is needed by INSERT's nextval default; SELECT lets pg_dump
        -- read the sequence state for the scratch-database smoke and dumps.
        GRANT USAGE, SELECT ON SEQUENCE backup_runs_id_seq TO rf_backup;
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
                'REVOKE ALL ON TABLE backup_runs FROM %I',
                role_name
            );
            EXECUTE format(
                'REVOKE ALL ON SEQUENCE backup_runs_id_seq FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
