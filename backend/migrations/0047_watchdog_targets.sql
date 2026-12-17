-- Wave 3 T3: watchdog targets for a single station or a derived BTS site.
--
-- Watchdogs can now narrow their ANDed target filters to one licensed station
-- (`station_id`) and/or one derived BTS site (`bts_site_key`, canonical
-- `uke:<16 hex>` or `cell:<id>`). Both columns are optional; the existing
-- target check is widened so a watchdog may specify any non-empty combination
-- of center/radius, TERYT code, frequency range, station, or BTS site.
--
-- `station_id` references `stations(id)` with `ON DELETE SET NULL` so deleting
-- a station does not cascade-delete a user's watchdog configuration. A BTS
-- site key deliberately has no foreign key: `bts_sites` is a rebuildable
-- derived layer owned by the matcher, and the API validates a target against
-- the current layer at write time while existing watchdogs survive rebuilds.
-- The API trims and validates the key shape and requires the station/site to
-- exist in the current tables (`400 station_not_found` /
-- `400 bts_site_not_found`, malformed key `422 invalid_bts_site_key`).
--
-- Partial indexes keep the nullable target columns cheap for the matcher and
-- admin reads. Existing table grants on `watchdogs` are unchanged (`rf_api`
-- and `rf_watchdog` DML, `rf_backup` SELECT); no new tables, sequences, or
-- roles are introduced, so the bootstrap script and role checker matrix remain
-- the same.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 47 in the same change.

ALTER TABLE watchdogs
    ADD COLUMN station_id uuid REFERENCES stations(id) ON DELETE SET NULL,
    ADD COLUMN bts_site_key text;

ALTER TABLE watchdogs DROP CONSTRAINT watchdogs_target_chk;
ALTER TABLE watchdogs ADD CONSTRAINT watchdogs_target_chk CHECK (
    center_point IS NOT NULL OR teryt_code IS NOT NULL
    OR freq_min_hz IS NOT NULL OR station_id IS NOT NULL
    OR bts_site_key IS NOT NULL
);

CREATE INDEX watchdogs_station_idx ON watchdogs (station_id) WHERE station_id IS NOT NULL;
CREATE INDEX watchdogs_bts_site_idx ON watchdogs (bts_site_key) WHERE bts_site_key IS NOT NULL;
