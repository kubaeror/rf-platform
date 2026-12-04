-- Phase C1: OpenStreetMap communication infrastructure via the Overpass API.
--
-- OSM rows live in `external_sites` with `source = 'OSM'` and categories
-- TOWER / ANTENNA / BTS / REPEATER / OTHER. They are deliberately kept as a
-- separate source from the UKE hotspot/repeater rows so a category value can
-- never mix the two datasets (the MVT layer also filters by source). No new
-- table or column is needed: the existing `UNIQUE (source, external_id)` key
-- and the location GiST index already support this source.
--
-- OSM is ODbL 1.0: every row carries the licence and the required attribution.

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, data_freshness, acquisition_mode,
     bulk_source_url, refresh_interval_secs, daily_budget, stale_after_secs,
     confidence)
VALUES
    ('OSM', 'OpenStreetMap communication infrastructure', 'GEOSPATIAL',
     'ODbL-1.0',
     '© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)',
     true, 'FREE_NO_KEY', true,
     'https://www.openstreetmap.org/copyright', 'approved', 'WEEKLY',
     'AUTO_BULK', 'https://overpass-api.de/api/interpreter', 604800, 50,
     1209600, 'MEDIUM')
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    ('osm-overpass-worker', 'OSM', 'GEOSPATIAL', 'EXTERNAL_SITES', 'FETCH_SYNC',
     'HTTP_POST', 'service', 'interval',
     'https://overpass-api.de/api/interpreter', '604800s', 40, true, true,
     false, 365)
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('OSM', 'WEEKLY')
ON CONFLICT (source_key) DO NOTHING;
