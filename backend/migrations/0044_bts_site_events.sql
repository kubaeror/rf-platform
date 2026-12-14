-- BTS v1.1: append-only BTS site-event log.
--
-- `bts_site_events` is the matcher's change stream. It records the lifecycle of
-- a derived BTS site (`BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`,
-- `BTS_EXPIRED`) for the history stream consumed by the watchdog. It is not a
-- snapshot of the derived layer and is never rebuilt.
--
-- There is intentionally NO foreign key to `bts_sites` or `bts_site_members`:
-- the matcher deletes and rebuilds that derived layer on every run, and a
-- cascade (or any FK) would erase or block the historical event log together
-- with the rows it describes. `site_key` here is a logical reference that
-- survives rebuilds; the API resolves it only while the current site exists.
--
-- Retention is 30 days by `created_at`. The pruning job deletes only rows whose
-- `id <= alert_scan_state.last_id` for the `bts_site_events` stream, so a
-- retention pass can never discard an event that the watchdog has not consumed
-- yet. The cursor row is seeded at zero by this migration.
--
-- `summary` is sanitized JSONB derived from the matched site (state, method,
-- confidence and similar fields). Raw source payloads are never copied here:
-- the raw UKE/OpenCelliD inputs stay in their source tables and `summary` must
-- remain a small, API-safe object. It is constrained to a JSON object.
--
-- Grants: `rf_bts_matcher` appends and prunes events (`SELECT`, `INSERT`,
-- `DELETE`, plus USAGE on the id sequence) and reads the shared scan cursor,
-- but cannot UPDATE the table. `rf_watchdog` and `rf_api` may only SELECT it.
-- This matrix is mirrored by `scripts/bootstrap-db-roles.sh`; update both
-- copies and `scripts/check-db-roles.sh` together. `rf_api` and `rf_watchdog`
-- are created by the bootstrap script, which may not have run yet in a
-- migration-only database, so their copies are guarded by pg_roles. The
-- matcher role exists from migration 0040.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 44 in the same change.

CREATE TABLE bts_site_events (
    id bigserial PRIMARY KEY,
    event_type text NOT NULL,
    site_key text NOT NULL,
    operator_key text NOT NULL,
    match_state text NOT NULL,
    confidence smallint NOT NULL,
    location geography(Point, 4326),
    match_method text,
    summary jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT bts_site_events_event_type_chk CHECK (
        event_type IN ('BTS_NEW', 'BTS_CHANGED', 'BTS_MATCH_CHANGED', 'BTS_EXPIRED')
    ),
    CONSTRAINT bts_site_events_match_state_chk CHECK (
        match_state IN ('MATCHED', 'UKE_ONLY', 'OPENCELLID_ONLY', 'AMBIGUOUS')
    ),
    CONSTRAINT bts_site_events_confidence_chk CHECK (confidence BETWEEN 0 AND 100),
    CONSTRAINT bts_site_events_site_key_chk CHECK (
        site_key ~ '^(uke:[0-9a-f]{16}|cell:[0-9]+)$'
    ),
    CONSTRAINT bts_site_events_summary_object_chk CHECK (jsonb_typeof(summary) = 'object')
);

CREATE INDEX bts_site_events_created_at_idx ON bts_site_events (created_at);
CREATE INDEX bts_site_events_site_key_idx ON bts_site_events (site_key, id DESC);

ALTER TABLE alert_events DROP CONSTRAINT alert_events_entity_chk;
ALTER TABLE alert_events ADD CONSTRAINT alert_events_entity_chk
    CHECK (entity_type IN ('STATION', 'CHANNEL', 'REPEATER', 'TEST', 'BTS_SITE'));

INSERT INTO alert_scan_state (stream, last_id)
VALUES ('bts_site_events', 0)
ON CONFLICT (stream) DO NOTHING;

GRANT SELECT, INSERT, DELETE ON TABLE bts_site_events TO rf_bts_matcher;
GRANT USAGE ON SEQUENCE bts_site_events_id_seq TO rf_bts_matcher;
GRANT SELECT ON TABLE alert_scan_state TO rf_bts_matcher;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_watchdog') THEN
        GRANT SELECT ON TABLE bts_site_events TO rf_watchdog;
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT SELECT ON TABLE bts_site_events TO rf_api;
    END IF;
END
$$;
