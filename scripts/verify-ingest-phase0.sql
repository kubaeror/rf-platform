\set ON_ERROR_STOP on

-- Read-only Phase 0 ingest verification.
--
-- Run against the database the ingestor writes to:
--
--   psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f scripts/verify-ingest-phase0.sql
--
-- The script fails unless the newest successful migration is 18 or newer.
-- Every other query is diagnostic: after a fresh deployment the expected ten
-- sources legitimately show NULL last_success until their first successful
-- run, and `rows_skipped`/`rows_deduplicated` are NULL for runs recorded
-- before migration 0018.

\echo '== schema version (must be 18 or newer) =='

DO $$
DECLARE
    applied bigint;
BEGIN
    SELECT max(version)
    INTO applied
    FROM _sqlx_migrations
    WHERE success;

    IF applied IS NULL OR applied < 18 THEN
        RAISE EXCEPTION 'expected schema version 18 or newer, found %', applied;
    END IF;
END
$$;

SELECT max(version) AS schema_version
FROM _sqlx_migrations
WHERE success;

\echo '== latest successful run per source and dataset =='

WITH latest AS (
    SELECT DISTINCT ON (source_type, dataset_id)
           source_type,
           dataset_id,
           id,
           snapshot_date,
           finished_at,
           rows_read,
           rows_skipped,
           rows_deduplicated,
           rows_inserted,
           rows_updated,
           rows_expired
    FROM ingest_runs
    WHERE status = 'SUCCEEDED'
    ORDER BY source_type, dataset_id, finished_at DESC NULLS LAST, id DESC
)
SELECT source_type,
       dataset_id,
       snapshot_date,
       finished_at,
       rows_read,
       rows_skipped,
       rows_deduplicated,
       rows_inserted,
       rows_updated,
       rows_expired
FROM latest
ORDER BY source_type, dataset_id;

\echo '== network_sites by network_type and site_category =='

SELECT network_type,
       site_category,
       count(*) AS sites,
       count(*) FILTER (WHERE location IS NULL) AS null_locations
FROM network_sites
GROUP BY network_type, site_category
ORDER BY network_type, site_category;

\echo '== network_sites with a NULL location (counts) =='

SELECT source_type,
       network_type,
       site_category,
       count(*) AS null_locations
FROM network_sites
WHERE location IS NULL
GROUP BY source_type, network_type, site_category
ORDER BY source_type, network_type, site_category;

\echo '== 20 most recent runs with quality counters =='

SELECT id,
       source_type,
       dataset_id,
       snapshot_date,
       status,
       phase,
       rows_read,
       rows_skipped,
       rows_deduplicated,
       rows_total,
       rows_processed,
       started_at,
       finished_at
FROM ingest_runs
ORDER BY started_at DESC, id DESC
LIMIT 20;

\echo '== expected ten sources and their last_success =='

WITH expected(source_type) AS (
    VALUES ('RRL'),
           ('RADIOLINK'),
           ('PWP'),
           ('BROADCAST_RADIO'),
           ('BROADCAST_TV'),
           ('AMATEUR'),
           ('AIRPORT'),
           ('GSM'),
           ('REGISTRY'),
           ('PKP')
),
latest_success AS (
    SELECT source_type, max(finished_at) AS last_success
    FROM ingest_runs
    WHERE status = 'SUCCEEDED'
    GROUP BY source_type
),
latest_attempt AS (
    SELECT DISTINCT ON (source_type)
           source_type,
           status AS latest_attempt_status,
           started_at AS latest_attempt_at
    FROM ingest_runs
    ORDER BY source_type, started_at DESC, id DESC
),
failed_7d AS (
    SELECT source_type, count(*) AS failed_runs_7d
    FROM ingest_runs
    WHERE status = 'FAILED'
      AND started_at >= now() - interval '7 days'
    GROUP BY source_type
)
SELECT expected.source_type,
       latest_success.last_success,
       latest_attempt.latest_attempt_status,
       latest_attempt.latest_attempt_at,
       COALESCE(failed_7d.failed_runs_7d, 0) AS failed_runs_7d
FROM expected
LEFT JOIN latest_success USING (source_type)
LEFT JOIN latest_attempt USING (source_type)
LEFT JOIN failed_7d USING (source_type)
ORDER BY expected.source_type;
