-- Phase C10a: GIOŚ EKOINFONET current air-quality stations and index values.
--
-- One source (`GIOS`) feeds two tables: the station registry and the latest
-- value per station/variable. These tables never write, join, or merge into the
-- UKE `stations` or `network_sites` tables; station identity is the source key
-- plus the upstream station identifier.
--
-- Time semantics:
--   `observed_at` is the upstream calculation/observation time in UTC.
--   `fetched_at` is when this worker stored the row.
-- GIOŚ timestamps are Europe/Warsaw local without an offset; parsers convert
-- them to UTC before writing.
--
-- `env_current` keeps one row per station/variable so map and popup reads do not
-- scan a history table. C10a has no history table; a future migration may add
-- one.
--
-- This migration adds one source and one worker. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 33 in the same change.

CREATE TABLE env_stations (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source_key text NOT NULL REFERENCES source_catalog (key),
    external_id text NOT NULL,
    station_kind text NOT NULL,
    name text NOT NULL,
    city text,
    voivodeship text,
    location geography(Point, 4326),
    location_precision text NOT NULL DEFAULT 'UNKNOWN',
    metadata jsonb NOT NULL DEFAULT '{}'::jsonb,
    first_seen_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    license text,
    attribution text,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT env_stations_source_external_id_uq
        UNIQUE (source_key, external_id),
    CONSTRAINT env_stations_external_id_chk CHECK (external_id <> ''),
    CONSTRAINT env_stations_kind_chk CHECK (station_kind = 'AIR_QUALITY'),
    CONSTRAINT env_stations_location_precision_chk CHECK (
        location_precision IN ('EXACT', 'UNKNOWN')
    ),
    -- A station without a usable point is still stored, but only as UNKNOWN;
    -- never place a missing source coordinate at (0, 0).
    CONSTRAINT env_stations_location_match_chk CHECK (
        (location IS NULL AND location_precision = 'UNKNOWN')
        OR (location IS NOT NULL AND location_precision = 'EXACT')
    ),
    CONSTRAINT env_stations_seen_window_chk
        CHECK (last_seen_at >= first_seen_at)
);

CREATE INDEX env_stations_location_gist
    ON env_stations USING gist (location);
CREATE INDEX env_stations_source_kind_idx
    ON env_stations (source_key, station_kind);

CREATE TABLE env_current (
    station_id uuid NOT NULL REFERENCES env_stations (id) ON DELETE CASCADE,
    variable text NOT NULL,
    value double precision,
    unit text NOT NULL,
    observed_at timestamptz,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    quality text NOT NULL DEFAULT 'OK',
    detail jsonb NOT NULL DEFAULT '{}'::jsonb,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT env_current_station_variable_uq UNIQUE (station_id, variable),
    CONSTRAINT env_current_variable_chk CHECK (variable <> ''),
    CONSTRAINT env_current_unit_chk CHECK (unit <> ''),
    CONSTRAINT env_current_quality_chk CHECK (
        quality IN ('OK', 'SUSPECT', 'MISSING')
    )
);

CREATE INDEX env_current_variable_observed_idx
    ON env_current (variable, observed_at);

-- Source and worker catalog seeds. GIOŚ EKOINFONET data are CC BY 4.0,
-- key-free, and approved: no API or dashboard row is gated on a pending
-- licence. The courtesy limit is one station-index request per station per
-- hour, reserved once per worker cycle.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'GIOS',
        'GIOŚ air quality (EKOINFONET)',
        'ENVIRONMENT',
        'CC BY 4.0',
        'Źródło danych: GIOŚ - EKOINFONET',
        true, 'FREE_NO_KEY', true,
        'https://powietrze.gios.gov.pl/pjp/content/terms_of_service',
        'approved',
        'No personal data; public station metadata and aggregated air-quality index only.',
        'LIVE', 3600, 24, 10800, 'HIGH'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    (
        'gios-air-quality', 'GIOS', 'ENVIRONMENT', 'WEATHER', 'LIVE_POLL',
        'HTTP_JSON', 'service', 'interval',
        'https://api.gios.gov.pl/pjp-api/v1/rest/station/findAll?page=0&size=1000',
        '3600s', 60, true, true, false, 30
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('GIOS', 'LIVE')
ON CONFLICT (source_key) DO NOTHING;
