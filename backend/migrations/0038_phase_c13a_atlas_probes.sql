-- Phase C13a: RIPE Atlas probe catalog and the pending PeeringDB seed.
--
-- RIPE Atlas probes are measurement vantage points, not radio sites. They live
-- in their own `infra_atlas_probe` table and are never merged into the UKE
-- `stations`/`network_sites`, the C11 `broadcast_*`, the C8a `amateur_*`, or the
-- C12a `external_*` catalogs.
--
-- Privacy and licence:
--   * Atlas coordinates are approximate/obfuscated. Store the point with
--     `precision='obfuscated'`, keep a row with no geometry, and never
--     fabricate or derive a coordinate for it. The API/MVT must omit null
--     geometry and label the remaining points as approximate.
--   * RIPE Atlas Service Terms v3.5 allow anonymous read and research use;
--     commercial use requires prior permission from the RIPE NCC. Keep the
--     attribution `RIPE Atlas, RIPE NCC` and the terms link visible.
--   * PeeringDB is seeded disabled/pending only. Its AUP requires prior
--     permission for reproduction/transmission and forbids bulk pass-on, so
--     C13a adds no PeeringDB data, worker app, API, MVT, or UI layer.
--
-- This migration adds no grants and no `rf_live` access, and it never writes
-- the UKE, C11, C8a, or C12a tables. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 38 in the same change.

CREATE TABLE infra_atlas_probe (
    probe_id bigint PRIMARY KEY,
    status_id smallint,
    status_name text,
    country_code char(2),
    asn_v4 bigint,
    asn_v6 bigint,
    is_anchor boolean,
    is_public boolean,
    description text,
    tags_json jsonb,
    prefix_v4 text,
    prefix_v6 text,
    first_connected timestamptz,
    last_connected timestamptz,
    total_uptime bigint,
    geom geometry(Point, 4326),
    precision text NOT NULL DEFAULT 'obfuscated',
    fetched_at timestamptz,
    last_seen_at timestamptz,
    active boolean NOT NULL DEFAULT true,
    CONSTRAINT infra_atlas_probe_precision_chk CHECK (precision = 'obfuscated')
);

CREATE INDEX infra_atlas_probe_geom_idx
    ON infra_atlas_probe USING gist (geom);
CREATE INDEX infra_atlas_probe_status_name_idx
    ON infra_atlas_probe (status_name);
CREATE INDEX infra_atlas_probe_active_idx
    ON infra_atlas_probe (active);
CREATE INDEX infra_atlas_probe_asn_v4_idx
    ON infra_atlas_probe (asn_v4);

-- Source seeds. RIPE Atlas is enabled/approved for research/non-commercial use;
-- PeeringDB stays disabled/pending until written permission is on file.
--
-- `refresh_interval_secs` is the shared fetch-budget minimum interval
-- (fetch-runtime::reserve_budget). Keep it at 3600 so a failed daily sync may
-- retry after one hour; the real cadence remains `worker_catalog.schedule`.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'RIPE_ATLAS',
        'RIPE Atlas probes',
        'GEOSPATIAL',
        'RIPE Atlas Service Terms v3.5',
        'RIPE Atlas, RIPE NCC',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/',
        'approved',
        'No personal data; public probe metadata only. Coordinates are approximate/obfuscated; research and non-commercial use only. Commercial use requires prior RIPE NCC permission.',
        'DAILY', 3600, 4, 259200, 'HIGH'
    ),
    (
        'PEERINGDB',
        'PeeringDB infrastructure (pending permission)',
        'GEOSPATIAL',
        'PeeringDB AUP',
        'PeeringDB',
        false, 'FREE_NO_KEY', true, NULL,
        'https://www.peeringdb.com/aup',
        'pending',
        'Prior permission required from PeeringDB for reproduction/transmission; no bulk pass-on. No contact emails or phone numbers.',
        'DAILY', 3600, 20, 604800, 'HIGH'
    )
ON CONFLICT (key) DO NOTHING;

-- Worker seeds. `c13-atlas` is the only C13a app; `c13-peeringdb` is a catalog
-- placeholder and stays disabled. PeeringDB anonymous read is sufficient at its
-- 20/min limit, so no secret prefix is reserved until a key is actually needed.
INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'c13-atlas', 'RIPE_ATLAS', 'GEOSPATIAL', 'GEOSPATIAL', 'FETCH_SYNC',
        'HTTP_JSON', 'service', 'interval',
        'https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500',
        '86400s', 50, true, true, false, NULL, 3650
    ),
    (
        'c13-peeringdb', 'PEERINGDB', 'GEOSPATIAL', 'GEOSPATIAL', 'FETCH_SYNC',
        'HTTP_JSON', 'service', 'interval',
        'https://www.peeringdb.com/api/ix?country=PL', '86400s', 51, false,
        true, false, NULL, NULL
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES
    ('RIPE_ATLAS', 'DAILY'),
    ('PEERINGDB', 'DAILY')
ON CONFLICT (source_key) DO NOTHING;
