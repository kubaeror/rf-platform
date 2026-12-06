-- Phase C12a: maritime open-data catalog (SIPAM, EMODnet bathymetry, seabed
-- habitats, and human activities).
--
-- This migration adds the `MARITIME` and `SPECTRUM` catalog categories, three
-- external GIS tables, and the source/worker/freshness seeds for C12a. The
-- tables are deliberately separate from the UKE `stations`/`network_sites`,
-- the C11 `broadcast_*`, and the C8a `amateur_*` tables. No worker in C12a
-- inserts, updates, deletes, or merges a maritime row into those catalogs.
--
-- Privacy and licence:
--   * SIPAM vector data is CC BY 3.0 PL. Do not store or republish the
--     CC BY-NC-SA `description`, `comments`, `notes`, or
--     `additional_description` free text. Only factual identifiers, names,
--     codes, dates, legal status, dimensions, and geometry belong in the
--     generic maritime table.
--   * EMODnet Bathymetry is CC BY 4.0 and is not for navigation.
--   * EFIS and GFW are seeded disabled/pending and have no worker code or
--     deployment in C12a.
--
-- This migration adds no grants and no `rf_live` access, and it never writes
-- the UKE, C11, or C8a tables. Update `api_server::EXPECTED_SCHEMA_VERSION` to
-- 37 in the same change.

ALTER TABLE source_catalog DROP CONSTRAINT source_catalog_category_chk;
ALTER TABLE source_catalog ADD CONSTRAINT source_catalog_category_chk CHECK (
    category IN (
        'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
        'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED',
        'AMATEUR', 'MARITIME', 'SPECTRUM'
    )
);

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_category_chk CHECK (
    category IN (
        'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
        'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED',
        'BROADCAST', 'AMATEUR', 'MARITIME', 'SPECTRUM'
    )
);

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_data_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_data_category_chk CHECK (
    data_category IN (
        'STATIONS', 'NETWORK_SITES', 'REGISTRY', 'EXTERNAL_SITES',
        'CALLSIGNS', 'LIVE_NODES', 'LIVE_AIRCRAFT', 'LIVE_VESSELS',
        'HF_SPOTS', 'WEATHER', 'GEOSPATIAL', 'BROADCAST', 'SATELLITES',
        'ANALYTICS', 'OPERATORS', 'EQUIPMENT', 'BROADBAND', 'NUMBERING',
        'AMATEUR', 'MARITIME', 'SPECTRUM'
    )
);

-- One generic table for SIPAM zones/ports/features and EMODnet Human
-- Activities layers. Geometry is generic because those sources mix points,
-- lines, and polygons; queries and MVT layers filter by `source` and
-- `feature_type`. `attributes` is factual typed data only, never SIPAM NC-SA
-- free text.
CREATE TABLE external_maritime_features (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    dataset text NOT NULL,
    external_id text NOT NULL,
    feature_type text NOT NULL,
    name text,
    name_short text,
    status text,
    country text,
    valid_from timestamptz,
    valid_to timestamptz,
    geom geometry(Geometry, 4326),
    attributes jsonb NOT NULL DEFAULT '{}'::jsonb,
    license text NOT NULL,
    attribution text NOT NULL,
    source_url text NOT NULL,
    confidence text NOT NULL DEFAULT 'MEDIUM',
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    retired_at timestamptz,
    CONSTRAINT external_maritime_features_uq
        UNIQUE (source, dataset, external_id),
    CONSTRAINT external_maritime_features_confidence_chk
        CHECK (confidence IN ('HIGH', 'MEDIUM', 'LOW', 'UNKNOWN'))
);

CREATE INDEX external_maritime_features_geom_idx
    ON external_maritime_features USING gist (geom);
CREATE INDEX external_maritime_features_type_idx
    ON external_maritime_features (source, feature_type);

CREATE TRIGGER external_maritime_features_set_updated_at
    BEFORE UPDATE ON external_maritime_features
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- EMODnet DTM 2024 depth contours in the Polish Baltic bbox. The dataset is
-- not for navigation; the API, popups, legends, and docs must say so.
CREATE TABLE external_bathymetry_contours (
    id bigserial PRIMARY KEY,
    source text NOT NULL DEFAULT 'EMODNET_BATHY',
    dataset_version text NOT NULL,
    external_id text NOT NULL,
    elevation_m integer NOT NULL,
    geom geometry(LineString, 4326) NOT NULL,
    license text NOT NULL,
    attribution text NOT NULL,
    source_url text NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    retired_at timestamptz,
    CONSTRAINT external_bathymetry_contours_uq
        UNIQUE (source, dataset_version, external_id)
);

CREATE INDEX external_bathymetry_contours_geom_idx
    ON external_bathymetry_contours USING gist (geom);

-- EUSeaMap 2025 EUNIS 2019 (800 m) seabed-habitat polygons. The HELCOM layer
-- is not used: its sampled features returned null geometry.
CREATE TABLE external_seabed_habitats (
    id bigserial PRIMARY KEY,
    source text NOT NULL DEFAULT 'EMODNET_HABITATS',
    dataset_version text NOT NULL,
    external_id text NOT NULL,
    eunis2019_code text,
    eunis2019_description text,
    eunis_level2 text,
    substrate text,
    biozone text,
    energy_class text,
    salinity text,
    oxygen text,
    msfd_bbht text,
    geom geometry(MultiPolygon, 4326) NOT NULL,
    license text NOT NULL,
    attribution text NOT NULL,
    source_url text NOT NULL,
    confidence text NOT NULL DEFAULT 'MEDIUM',
    fetched_at timestamptz NOT NULL DEFAULT now(),
    retired_at timestamptz,
    CONSTRAINT external_seabed_habitats_uq
        UNIQUE (source, dataset_version, external_id),
    CONSTRAINT external_seabed_habitats_confidence_chk
        CHECK (confidence IN ('HIGH', 'MEDIUM', 'LOW', 'UNKNOWN'))
);

CREATE INDEX external_seabed_habitats_geom_idx
    ON external_seabed_habitats USING gist (geom);
CREATE INDEX external_seabed_habitats_eunis_idx
    ON external_seabed_habitats (eunis2019_code);

-- Source seeds. SIPAM and the three EMODnet sources are enabled/approved;
-- EFIS and GFW stay disabled/pending until a reuse licence is confirmed.
--
-- `refresh_interval_secs` is also the shared fetch-budget minimum interval
-- (fetch-runtime::reserve_budget). Keep the four enabled maritime sources at
-- 3600 so a failed monthly/quarterly/weekly sync may retry after one hour.
-- The real cadence remains in worker_catalog.schedule (2592000/7776000/
-- 7776000/604800 seconds).
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'SIPAM',
        'SIPAM maritime spatial data',
        'MARITIME',
        'CC BY 3.0 PL',
        'Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://sipam.gov.pl/informacje-prawne/zasady-udostepniania-danych/',
        'approved',
        'No personal data; public maritime zones, ports, and wrecks. Store factual identifiers, names, codes, dates, legal status, dimensions, and geometry only; never store CC BY-NC-SA free-text descriptions, comments, notes, or additional_description.',
        'MONTHLY', 3600, 30, 3888000, 'HIGH'
    ),
    (
        'EMODNET_BATHY',
        'EMODnet Bathymetry (DTM 2024 contours)',
        'MARITIME',
        'CC BY 4.0',
        'EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.',
        true, 'FREE_NO_KEY', true, NULL,
        'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
        'approved',
        'No personal data; aggregated bathymetry contours only. Not for navigation.',
        'QUARTERLY', 3600, 4, 15552000, 'HIGH'
    ),
    (
        'EMODNET_HABITATS',
        'EMODnet Seabed Habitats (EUSeaMap 2025)',
        'MARITIME',
        'CC BY 4.0',
        'Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the European Commission.',
        true, 'FREE_NO_KEY', true, NULL,
        'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
        'approved',
        'No personal data; modelled broad-scale habitat map, not a survey.',
        'QUARTERLY', 3600, 4, 31536000, 'MEDIUM'
    ),
    (
        'EMODNET_HA',
        'EMODnet Human Activities (selected layers)',
        'MARITIME',
        'CC BY 4.0',
        'This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer. CC BY 4.0.',
        true, 'FREE_NO_KEY', true, NULL,
        'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
        'approved',
        'No personal data; wind farm, pipeline, and port metadata only; per-layer licence check.',
        'WEEKLY', 3600, 20, 5184000, 'MEDIUM'
    ),
    (
        'EFIS',
        'ECO Frequency Information System (Poland)',
        'SPECTRUM',
        'Public EFIS API; reuse terms not stated',
        'Source: ECO Frequency Information System (EFIS), https://efis.cept.org',
        false, 'FREE_NO_KEY', true, NULL,
        'https://efis.cept.org/sitecontent.jsp?sitecontent=background',
        'pending',
        'No personal data; band/application inventory only; no station coordinates.',
        'MONTHLY', 2592000, 4, 7776000, 'HIGH'
    ),
    (
        'GFW',
        'Global Fishing Watch apparent fishing effort',
        'MARITIME',
        'CC BY-NC 4.0',
        'Powered by Global Fishing Watch; CC BY-NC 4.0',
        false, 'FREE_ACCOUNT', false, NULL,
        'https://globalfishingwatch.org/our-apis/documentation/docs/license-rate-limits',
        'pending',
        'Aggregated fishing effort only; no vessel tracks; non-commercial use only.',
        'DAILY', 86400, 10, 172800, 'MEDIUM'
    )
ON CONFLICT (key) DO NOTHING;

-- Worker seeds. Only the four enabled workers are implemented and deployed in
-- C12a; EFIS and GFW are catalog placeholders and stay disabled.
INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'sipam-maritime', 'SIPAM', 'MARITIME', 'MARITIME', 'FETCH_SYNC',
        'HTTP_JSON', 'service', 'interval',
        'https://ogc.sipam.gov.pl/geoserver/SIPAM/ows', '2592000s', 240, true,
        true, false, NULL, NULL
    ),
    (
        'emodnet-bathymetry', 'EMODNET_BATHY', 'MARITIME', 'MARITIME',
        'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://ows.emodnet-bathymetry.eu/wfs', '7776000s', 241, true,
        true, false, NULL, NULL
    ),
    (
        'emodnet-seabed-habitats', 'EMODNET_HABITATS', 'MARITIME', 'MARITIME',
        'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs',
        '7776000s', 242, true, true, false, NULL, NULL
    ),
    (
        'emodnet-human-activities', 'EMODNET_HA', 'MARITIME', 'MARITIME',
        'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://ows.emodnet-humanactivities.eu/wfs', '604800s', 243, true,
        true, false, NULL, NULL
    ),
    (
        'efis-spectrum', 'EFIS', 'SPECTRUM', 'SPECTRUM', 'FETCH_SYNC',
        'HTTP_JSON', 'service', 'interval', 'https://efisapi.cept.org',
        '2592000s', 244, false, true, false, NULL, NULL
    ),
    (
        'gfw-fishing', 'GFW', 'MARITIME', 'MARITIME', 'FETCH_SYNC',
        'HTTP_POST', 'service', 'interval',
        'https://gateway.api.globalfishingwatch.org/v3/4wings/report',
        '86400s', 245, false, true, true, 'GFW_', NULL
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES
    ('SIPAM', 'MONTHLY'),
    ('EMODNET_BATHY', 'QUARTERLY'),
    ('EMODNET_HABITATS', 'QUARTERLY'),
    ('EMODNET_HA', 'WEEKLY'),
    ('EFIS', 'MONTHLY'),
    ('GFW', 'DAILY')
ON CONFLICT (source_key) DO NOTHING;
