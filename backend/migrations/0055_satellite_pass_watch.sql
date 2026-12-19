-- Wave 5 T2: satellite pass watchdogs and ICS export support.
--
-- A satellite watchdog stores the NORAD catalog id of the satellite it
-- follows together with the minimum elevation and reminder lead time. The
-- observer coordinates reuse `center_point`; `radius_meters` is ignored by the
-- satellite pass scheduler. A satellite target is exclusive with station,
-- BTS, TERYT, and frequency targets (validated by the API) and requires
-- `center_point`. Clearing the satellite target resets the satellite columns
-- to their defaults in the API.
--
-- `watchdogs_satellite_norad_id_fkey` references `satellites(norad_cat_id)`
-- (which is UNIQUE) with ON DELETE RESTRICT so deleting a catalog row cannot
-- silently turn a satellite watchdog into another target configuration.
--
-- Grants: `rf_watchdog` needs SELECT on `satellites` to read the TLE for the
-- pass reminder scheduler. The bot never returns or logs TLE lines. `rf_api`
-- already has DML on `satellites` and needs no change. Role grants are guarded
-- by `pg_roles` because runtime roles may not exist on a migration-only
-- database; `scripts/bootstrap-db-roles.sh` converges the same matrix.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 55 in the same change.

ALTER TABLE watchdogs
    ADD COLUMN satellite_norad_id bigint,
    ADD COLUMN satellite_min_elevation_deg smallint NOT NULL DEFAULT 10,
    ADD COLUMN satellite_notify_before_min smallint NOT NULL DEFAULT 15;

ALTER TABLE watchdogs
    ADD CONSTRAINT watchdogs_satellite_norad_id_fkey
    FOREIGN KEY (satellite_norad_id) REFERENCES satellites (norad_cat_id)
    ON DELETE RESTRICT;

ALTER TABLE watchdogs DROP CONSTRAINT watchdogs_target_chk;
ALTER TABLE watchdogs ADD CONSTRAINT watchdogs_target_chk CHECK (
    center_point IS NOT NULL OR teryt_code IS NOT NULL OR freq_min_hz IS NOT NULL
    OR station_id IS NOT NULL OR bts_site_key IS NOT NULL
    OR satellite_norad_id IS NOT NULL
);

ALTER TABLE watchdogs ADD CONSTRAINT watchdogs_satellite_chk CHECK (
    satellite_norad_id IS NULL
    OR (center_point IS NOT NULL AND satellite_min_elevation_deg BETWEEN 0 AND 90
        AND satellite_notify_before_min BETWEEN 0 AND 180)
);

CREATE INDEX watchdogs_satellite_idx ON watchdogs (satellite_norad_id)
    WHERE satellite_norad_id IS NOT NULL;

ALTER TABLE alert_events DROP CONSTRAINT alert_events_entity_chk;
ALTER TABLE alert_events ADD CONSTRAINT alert_events_entity_chk
    CHECK (entity_type IN ('STATION', 'CHANNEL', 'REPEATER', 'TEST', 'BTS_SITE', 'SATELLITE'));

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_watchdog') THEN
        GRANT SELECT ON TABLE satellites TO rf_watchdog;
    END IF;
END
$$;
