-- Phase C9a: NOAA SWPC space-weather and HF-propagation data.
--
-- One source (`NOAA_SWPC`) feeds five tables: append-only scalar observations,
-- R/S/G scale snapshots, issued alert messages, numeric grid snapshots (D-RAP),
-- and per-product feed state. These are overlays: no C9 table writes to, or has
-- a foreign key into, the regulatory `stations` or `network_sites` tables.
--
-- Time semantics:
--   `valid_at` is the upstream product time (`time_tag` / `Product Valid At`).
--   `issued_at` is the upstream issue time when the product provides one.
--   `fetched_at` is when this worker stored the row.
-- Timestamps are UTC; SWPC often omits the `Z`, so parsers must treat them as
-- UTC explicitly.
--
-- Quality labels keep observed, estimated, predicted, preliminary, and
-- definitive rows separate. A forecast must never overwrite an observation for
-- the same valid time.
--
-- This migration adds one source and one worker. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 32 in the same change.

CREATE TABLE space_weather_observations (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog (key),
    product text NOT NULL,
    -- Energy band, station, channel, or bbox label; '' for scalar products.
    component text NOT NULL DEFAULT '',
    valid_at timestamptz NOT NULL,
    value double precision,
    unit text NOT NULL,
    quality text NOT NULL DEFAULT 'observed',
    issued_at timestamptz,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT space_weather_observations_identity_uq
        UNIQUE (source_key, product, component, valid_at),
    CONSTRAINT space_weather_observations_product_chk
        CHECK (product <> ''),
    CONSTRAINT space_weather_observations_unit_chk
        CHECK (unit <> ''),
    CONSTRAINT space_weather_observations_quality_chk CHECK (
        quality IN (
            'observed', 'estimated', 'predicted', 'preliminary', 'definitive'
        )
    )
);

CREATE INDEX space_weather_observations_product_valid_idx
    ON space_weather_observations (product, valid_at DESC);
CREATE INDEX space_weather_observations_source_valid_idx
    ON space_weather_observations (source_key, valid_at DESC);

CREATE TABLE space_weather_scales (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog (key),
    valid_on date NOT NULL,
    issued_at timestamptz,
    -- -1 is the previous day, 0 is current, 1..3 are forecast days.
    lead_day smallint NOT NULL,
    r_scale smallint,
    r_text text,
    r_minor_prob numeric,
    r_major_prob numeric,
    s_scale smallint,
    s_text text,
    s_prob numeric,
    g_scale smallint,
    g_text text,
    fetched_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT space_weather_scales_identity_uq
        UNIQUE (source_key, valid_on, lead_day),
    CONSTRAINT space_weather_scales_lead_day_chk
        CHECK (lead_day BETWEEN -1 AND 3),
    CONSTRAINT space_weather_scales_r_scale_chk
        CHECK (r_scale IS NULL OR r_scale BETWEEN 0 AND 5),
    CONSTRAINT space_weather_scales_s_scale_chk
        CHECK (s_scale IS NULL OR s_scale BETWEEN 0 AND 5),
    CONSTRAINT space_weather_scales_g_scale_chk
        CHECK (g_scale IS NULL OR g_scale BETWEEN 0 AND 5),
    CONSTRAINT space_weather_scales_r_minor_prob_chk
        CHECK (r_minor_prob IS NULL OR r_minor_prob BETWEEN 0 AND 100),
    CONSTRAINT space_weather_scales_r_major_prob_chk
        CHECK (r_major_prob IS NULL OR r_major_prob BETWEEN 0 AND 100),
    CONSTRAINT space_weather_scales_s_prob_chk
        CHECK (s_prob IS NULL OR s_prob BETWEEN 0 AND 100)
);

CREATE INDEX space_weather_scales_valid_on_idx
    ON space_weather_scales (valid_on DESC);

CREATE TABLE space_weather_alerts (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog (key),
    product_id text NOT NULL,
    issue_datetime timestamptz NOT NULL,
    message_code text,
    serial_number text,
    message text NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT space_weather_alerts_identity_uq
        UNIQUE (source_key, product_id, issue_datetime),
    CONSTRAINT space_weather_alerts_product_id_chk
        CHECK (product_id <> ''),
    CONSTRAINT space_weather_alerts_message_chk
        CHECK (message <> '')
);

CREATE INDEX space_weather_alerts_issue_idx
    ON space_weather_alerts (issue_datetime DESC);

CREATE TABLE space_weather_grids (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog (key),
    product text NOT NULL,
    valid_at timestamptz NOT NULL,
    issued_at timestamptz,
    lat_min double precision NOT NULL,
    lat_max double precision NOT NULL,
    lon_min double precision NOT NULL,
    lon_max double precision NOT NULL,
    lat_step double precision NOT NULL,
    lon_step double precision NOT NULL,
    rows integer NOT NULL,
    cols integer NOT NULL,
    -- Row-major order; D-RAP row 0 is 89N and row 89 is 89S.
    grid_order text NOT NULL,
    values real[] NOT NULL,
    unit text NOT NULL,
    quality text NOT NULL DEFAULT 'observed',
    -- Poland bbox summaries computed at ingest; do not recompute per request.
    bbox_max double precision,
    bbox_mean double precision,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    raw_sha256 char(64),

    CONSTRAINT space_weather_grids_identity_uq
        UNIQUE (source_key, product, valid_at),
    CONSTRAINT space_weather_grids_product_chk
        CHECK (product <> ''),
    CONSTRAINT space_weather_grids_lat_chk CHECK (
        lat_min BETWEEN -90 AND 90
        AND lat_max BETWEEN -90 AND 90
        AND lat_min < lat_max
    ),
    CONSTRAINT space_weather_grids_lon_chk CHECK (
        lon_min BETWEEN -180 AND 180
        AND lon_max BETWEEN -180 AND 180
        AND lon_min < lon_max
    ),
    CONSTRAINT space_weather_grids_step_chk
        CHECK (lat_step > 0 AND lon_step > 0),
    CONSTRAINT space_weather_grids_shape_chk
        CHECK (rows > 0 AND cols > 0),
    CONSTRAINT space_weather_grids_order_chk
        CHECK (grid_order <> ''),
    CONSTRAINT space_weather_grids_unit_chk
        CHECK (unit <> ''),
    CONSTRAINT space_weather_grids_quality_chk CHECK (
        quality IN (
            'observed', 'estimated', 'predicted', 'preliminary', 'definitive'
        )
    ),
    CONSTRAINT space_weather_grids_length_chk
        CHECK (COALESCE(array_length(values, 1), 0) = rows * cols),
    CONSTRAINT space_weather_grids_bbox_chk CHECK (
        (bbox_max IS NULL OR bbox_max >= 0)
        AND (bbox_mean IS NULL OR bbox_mean >= 0)
    ),
    CONSTRAINT space_weather_grids_sha256_chk
        CHECK (raw_sha256 IS NULL OR raw_sha256 ~ '^[0-9a-f]{64}$')
);

CREATE INDEX space_weather_grids_product_valid_idx
    ON space_weather_grids (product, valid_at DESC);
CREATE INDEX space_weather_grids_source_valid_idx
    ON space_weather_grids (source_key, valid_at DESC);

CREATE TABLE space_weather_feed_state (
    source_key text NOT NULL REFERENCES source_catalog (key),
    product text NOT NULL,
    last_success_at timestamptz,
    last_attempt_at timestamptz,
    last_valid_at timestamptz,
    last_error text,
    expected_interval_secs integer NOT NULL,
    stale_after_secs integer NOT NULL,

    PRIMARY KEY (source_key, product),
    CONSTRAINT space_weather_feed_state_product_chk
        CHECK (product <> ''),
    CONSTRAINT space_weather_feed_state_interval_chk
        CHECK (expected_interval_secs > 0),
    CONSTRAINT space_weather_feed_state_stale_chk
        CHECK (stale_after_secs > 0)
);

-- Source and worker catalog seeds. NOAA SWPC is public domain, key-free, and
-- approved: no API or dashboard row is gated on a pending licence.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'NOAA_SWPC',
        'NOAA Space Weather Prediction Center (SWPC)',
        'ENVIRONMENT',
        'Public domain (US NWS); no endorsement or implied affiliation',
        'Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.',
        true, 'FREE_NO_KEY', true,
        'https://www.weather.gov/disclaimer',
        'approved',
        'No personal data; global space-weather products only.',
        'LIVE', 300, 350, 1800, 'HIGH'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    (
        'noaa-swpc-worker', 'NOAA_SWPC', 'ENVIRONMENT', 'WEATHER', 'LIVE_POLL',
        'HTTP_JSON', 'service', 'interval', 'https://services.swpc.noaa.gov/',
        '300s', 70, true, true, false, 365
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('NOAA_SWPC', 'LIVE')
ON CONFLICT (source_key) DO NOTHING;
