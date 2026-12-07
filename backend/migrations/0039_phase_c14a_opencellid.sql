-- Phase C14a: OpenCelliD community-observed cell sites (Poland, MCC 260).
--
-- `cell_sites` is source-isolated. Rows come only from the OpenCelliD country
-- export and never merge into the UKE `stations`/`network_sites`, the C11
-- `broadcast_*`, the C8a `amateur_*`, the C12a `external_*`, or the C13a
-- `infra_atlas_probe` catalogs.
--
-- Privacy and licence:
--   * OpenCelliD cell positions are estimates, not exact tower coordinates.
--     Keep `range_m`/`samples`, expose the estimated-position caveat, and keep
--     a row with no usable coordinate with `location=NULL` rather than
--     fabricating or deriving a point.
--   * CC BY-SA 4.0 requires the exact attribution stored in `source_catalog`
--     and on every row, and ShareAlike applies to the derived cell layer.
--     Do not strip attribution from stored rows, API responses, map tiles, or
--     the UI.
--   * The API token lives only in the Coolify runtime environment as
--     `OPENCELLID_API_KEY`; never store the token or the token URL in the
--     database, `fetch_cache`, `raw`, logs, or the repository.
--
-- This migration adds the `CELLULAR` and `CELL_SITES` catalog categories, the
-- `cell_sites` table, and the OPENCELLID source/worker/freshness seeds. It adds
-- no grants and no `rf_live` access, and it never writes the UKE, C11, C8a,
-- C12a, or C13a tables. Update `api_server::EXPECTED_SCHEMA_VERSION` to 39 in
-- the same change.

ALTER TABLE source_catalog DROP CONSTRAINT source_catalog_category_chk;
ALTER TABLE source_catalog ADD CONSTRAINT source_catalog_category_chk CHECK (
    category IN (
        'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
        'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED',
        'AMATEUR', 'MARITIME', 'SPECTRUM', 'CELLULAR'
    )
);

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_category_chk CHECK (
    category IN (
        'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
        'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED',
        'BROADCAST', 'AMATEUR', 'MARITIME', 'SPECTRUM', 'CELLULAR'
    )
);

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_data_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_data_category_chk CHECK (
    data_category IN (
        'STATIONS', 'NETWORK_SITES', 'REGISTRY', 'EXTERNAL_SITES',
        'CALLSIGNS', 'LIVE_NODES', 'LIVE_AIRCRAFT', 'LIVE_VESSELS',
        'HF_SPOTS', 'WEATHER', 'GEOSPATIAL', 'BROADCAST', 'SATELLITES',
        'ANALYTICS', 'OPERATORS', 'EQUIPMENT', 'BROADBAND', 'NUMBERING',
        'AMATEUR', 'MARITIME', 'SPECTRUM', 'CELL_SITES'
    )
);

CREATE TABLE cell_sites (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog (key),
    external_id text NOT NULL,
    radio text NOT NULL,
    mcc smallint NOT NULL,
    mnc smallint,
    lac bigint,
    cid bigint,
    pci_psc integer,
    location geography(Point, 4326),
    range_m integer,
    samples integer,
    first_seen_at timestamptz,
    updated_at timestamptz,
    fetched_at timestamptz NOT NULL,
    active boolean NOT NULL DEFAULT true,
    license text NOT NULL,
    attribution text NOT NULL,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT cell_sites_source_external_uq UNIQUE (source_key, external_id)
);

CREATE INDEX cell_sites_location_gist
    ON cell_sites USING gist (location);
CREATE INDEX cell_sites_radio_mcc_mnc_idx
    ON cell_sites (radio, mcc, mnc);
CREATE INDEX cell_sites_active_idx
    ON cell_sites (active);

-- OpenCelliD is enabled/approved for the free-account, token-gated Poland
-- export. `refresh_interval_secs` is the shared fetch-budget minimum interval
-- (fetch-runtime::reserve_budget) and the real cadence is the worker schedule
-- (`86400s`); the source interval is 3600 so a failed daily sync may retry after
-- one hour, while `daily_budget=2` caps the attempts.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'OPENCELLID',
        'OpenCelliD cell sites',
        'CELLULAR',
        'CC BY-SA 4.0',
        'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.',
        true, 'FREE_ACCOUNT', false, 'OPENCELLID_API_KEY',
        'https://opencellid.org/downloads.php',
        'approved',
        'No personal data; community-observed cell identifiers and estimated positions only. Coordinates are estimates, never exact tower positions; expose range_m and the estimated-position caveat. The derived cell layer stays CC BY-SA 4.0 and ShareAlike applies.',
        'DAILY', 3600, 2, 172800, 'MEDIUM'
    )
ON CONFLICT (key) DO NOTHING;

-- `opencellid` downloads the token-gated Poland export once per day. The
-- endpoint never carries the token in the catalog; the worker injects
-- `OPENCELLID_API_KEY` at runtime and redacts the full URL from logs/errors.
INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'opencellid', 'OPENCELLID', 'CELLULAR', 'CELL_SITES', 'BATCH_INGEST',
        'HTTP_ZIP', 'service', 'interval',
        'https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz',
        '86400s', 50, true, true, true, 'OPENCELLID_', 730
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('OPENCELLID', 'DAILY')
ON CONFLICT (source_key) DO NOTHING;
