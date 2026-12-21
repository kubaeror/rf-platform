-- Worker runtime fixes: allow an explicit SKIPPED heartbeat/run status for
-- intentional budget/gate skips, and grant `rf_live` the fetch-runtime
-- bookkeeping tables it needs for live workers (source_catalog read plus
-- SELECT/INSERT/UPDATE on fetch_budget, fetch_cache, and source_freshness).
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 64 in the same change.

ALTER TABLE worker_heartbeats DROP CONSTRAINT worker_heartbeats_status_chk;
ALTER TABLE worker_heartbeats ADD CONSTRAINT worker_heartbeats_status_chk
    CHECK (status IN ('RUNNING', 'OK', 'SKIPPED', 'DEGRADED', 'FAILED', 'UNKNOWN'));

ALTER TABLE worker_runs DROP CONSTRAINT worker_runs_status_chk;
ALTER TABLE worker_runs ADD CONSTRAINT worker_runs_status_chk
    CHECK (status IN ('RUNNING', 'OK', 'SKIPPED', 'DEGRADED', 'FAILED'));

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_live') THEN
        REVOKE ALL ON TABLE
            source_catalog,
            fetch_budget,
            fetch_cache,
            source_freshness
        FROM rf_live;
        GRANT SELECT ON TABLE source_catalog TO rf_live;
        GRANT SELECT, INSERT, UPDATE ON TABLE
            fetch_budget,
            fetch_cache,
            source_freshness
        TO rf_live;
    END IF;
END
$$;
