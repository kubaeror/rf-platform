-- Per-source HTTP cache, free-tier budget, and freshness state.
--
-- Workers reserve budget before every request, send conditional headers from
-- fetch_cache, and record the outcome in fetch_cache/source_freshness. These
-- tables are runtime state; source_catalog remains the curated description.

CREATE TABLE fetch_cache (
    source_key text NOT NULL REFERENCES source_catalog(key) ON DELETE CASCADE,
    request_key text NOT NULL,
    etag text,
    last_modified text,
    content_sha256 char(64),
    fetched_at timestamptz NOT NULL,
    expires_at timestamptz,
    next_allowed_at timestamptz,
    status text NOT NULL,
    PRIMARY KEY (source_key, request_key),
    CONSTRAINT fetch_cache_status_chk CHECK (
        status IN ('OK', 'NOT_MODIFIED', 'RATE_LIMITED', 'ERROR')
    ),
    CONSTRAINT fetch_cache_sha256_chk CHECK (
        content_sha256 IS NULL OR content_sha256 ~ '^[0-9a-f]{64}$'
    )
);

CREATE TABLE fetch_budget (
    source_key text PRIMARY KEY REFERENCES source_catalog(key) ON DELETE CASCADE,
    daily_limit bigint,
    used_today bigint NOT NULL DEFAULT 0,
    window_started_at timestamptz NOT NULL,
    min_interval_secs int NOT NULL DEFAULT 60,
    last_request_at timestamptz,
    next_allowed_at timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT fetch_budget_daily_limit_chk CHECK (daily_limit IS NULL OR daily_limit >= 0),
    CONSTRAINT fetch_budget_used_today_chk CHECK (used_today >= 0),
    CONSTRAINT fetch_budget_min_interval_chk CHECK (min_interval_secs >= 0)
);

CREATE TABLE source_freshness (
    source_key text PRIMARY KEY REFERENCES source_catalog(key) ON DELETE CASCADE,
    last_success_at timestamptz,
    last_attempt_at timestamptz,
    last_error text,
    data_freshness text NOT NULL DEFAULT 'UNKNOWN',
    stale_after_secs bigint,
    stale boolean NOT NULL DEFAULT false,
    last_snapshot_key text,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT source_freshness_data_freshness_chk CHECK (
        data_freshness IN (
            'LIVE', 'HOURLY', 'DAILY', 'WEEKLY', 'MONTHLY', 'QUARTERLY',
            'YEARLY', 'ARCHIVAL', 'MANUAL', 'UNKNOWN'
        )
    ),
    CONSTRAINT source_freshness_stale_after_chk CHECK (
        stale_after_secs IS NULL OR stale_after_secs > 0
    )
);

CREATE INDEX fetch_cache_next_allowed_idx ON fetch_cache (next_allowed_at);
CREATE INDEX source_freshness_stale_idx ON source_freshness (stale) WHERE stale;

CREATE TRIGGER fetch_budget_set_updated_at
    BEFORE UPDATE ON fetch_budget
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER source_freshness_set_updated_at
    BEFORE UPDATE ON source_freshness
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

INSERT INTO source_freshness (source_key, data_freshness)
SELECT key, data_freshness
FROM source_catalog
ON CONFLICT (source_key) DO NOTHING;
