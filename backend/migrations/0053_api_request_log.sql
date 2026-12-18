-- Wave 4 T10: API request log.
--
-- `api_request_log` records one row per HTTP request handled by the API
-- router: authenticated actor (`user_id`/`username`), method, normalized
-- route, redacted query string and sorted query key names, response status,
-- duration, optional `Content-Length`, trusted client IP, and truncated
-- User-Agent. It is operational diagnostics, not an audit trail: request
-- bodies, cookies, Authorization/CSRF headers, raw feed tokens, and raw values
-- of sensitive query keys are never persisted. The middleware normalizes UUID,
-- numeric, `uke:...`, and `cell:...` path segments to `:id`, masks the public
-- Atom feed token in `/api/v1/feeds/watchdogs/<token>.atom`, redacts sensitive
-- query values to `[redacted]`, and truncates route/query/User-Agent to their
-- column limits.
--
-- Retention is 30 days by default (configurable 1-365 days via
-- `API_REQUEST_LOG_RETENTION_DAYS`). The API writer batches inserts
-- asynchronously; the pruner deletes rows older than the configured window in
-- batches of 10,000. Unlike `admin_audit_log`, this operational table is
-- retention-prunable, so `rf_api` receives `SELECT`, `INSERT`, and `DELETE` but
-- never `UPDATE` or `TRUNCATE`. `rf_backup` gets `SELECT` for dumps;
-- `rf_watchdog`, `rf_ingestor`, `rf_live`, `rf_maint`, and `rf_bts_matcher` are
-- explicitly denied on the table and its sequence, and PUBLIC has no access.
-- The role grants are guarded by `pg_roles` because runtime roles may not
-- exist yet on a migration-only database; `scripts/bootstrap-db-roles.sh`
-- converges the same matrix and `scripts/check-db-roles.sh` asserts it.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 53 in the same change.

CREATE TABLE api_request_log (
    id bigserial PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    user_id uuid REFERENCES users(id) ON DELETE SET NULL,
    username text,
    method varchar(8) NOT NULL,
    route text NOT NULL,
    query text,
    query_keys text[] NOT NULL DEFAULT '{}',
    status smallint NOT NULL,
    duration_ms integer NOT NULL,
    response_bytes bigint,
    source_ip inet,
    user_agent text,
    CONSTRAINT api_request_log_method_chk
        CHECK (method IN ('GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS')),
    CONSTRAINT api_request_log_route_chk CHECK (char_length(route) BETWEEN 1 AND 300),
    CONSTRAINT api_request_log_status_chk CHECK (status BETWEEN 100 AND 599),
    CONSTRAINT api_request_log_duration_chk CHECK (duration_ms >= 0),
    CONSTRAINT api_request_log_bytes_chk
        CHECK (response_bytes IS NULL OR response_bytes >= 0),
    CONSTRAINT api_request_log_query_len_chk
        CHECK (query IS NULL OR char_length(query) <= 1000),
    CONSTRAINT api_request_log_ua_len_chk
        CHECK (user_agent IS NULL OR char_length(user_agent) <= 300)
);

CREATE INDEX api_request_log_created_idx ON api_request_log (created_at DESC, id DESC);
CREATE INDEX api_request_log_user_created_idx ON api_request_log (user_id, created_at DESC);
CREATE INDEX api_request_log_route_created_idx ON api_request_log (route, created_at DESC);
CREATE INDEX api_request_log_status_created_idx ON api_request_log (status, created_at DESC);

REVOKE ALL ON TABLE api_request_log FROM PUBLIC;
REVOKE ALL ON SEQUENCE api_request_log_id_seq FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        -- Operational history: append, read, and prune, but never rewrite.
        REVOKE ALL ON TABLE api_request_log FROM rf_api;
        GRANT SELECT, INSERT, DELETE ON TABLE api_request_log TO rf_api;
        GRANT USAGE, SELECT ON SEQUENCE api_request_log_id_seq TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE api_request_log FROM rf_backup;
        GRANT SELECT ON TABLE api_request_log TO rf_backup;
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
                'REVOKE ALL ON TABLE api_request_log FROM %I',
                role_name
            );
            EXECUTE format(
                'REVOKE ALL ON SEQUENCE api_request_log_id_seq FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
