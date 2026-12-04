-- Phase C5: APRS-IS current state and the WebSDR/KiwiSDR source policy.
--
-- `live_aprs` keeps one row per APRS station (source callsign including SSID).
-- APRS-IS carries roughly 9 packets/s inside the Poland filter rectangle, so a
-- per-packet archive would grow by hundreds of thousands of rows per day. The
-- worker upserts the latest position/weather/telemetry and prunes by
-- `last_seen_at` after 36 hours (24-48 h is the documented retention window).
--
-- APRS-IS has no formal open-data licence: it is a volunteer amateur-radio
-- service. The source starts disabled/pending; a licensed sponsor callsign is
-- required before the worker may connect. The platform is receive-only.
--
-- WebSDR receivers are already admin-curated. This migration adds the
-- provenance and health columns needed for a permission-gated KiwiSDR import
-- (staged `is_active=false`, never scraped) and for health checks that dispatch
-- on `sdr_type`. `websdr.org`'s live JSON explicitly forbids automated reuse
-- without written permission, so no directory scraper is added.
--
-- This migration adds one source and one worker. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 29 in the same change.

CREATE TABLE live_aprs (
    id bigserial PRIMARY KEY,
    source varchar(20) NOT NULL DEFAULT 'APRS_IS',
    -- Full TNC2 source callsign including SSID, e.g. `SQ9IAB-13`.
    callsign varchar(9) NOT NULL,
    base_callsign varchar(9) NOT NULL,
    ssid varchar(2),
    packet_type varchar(20) NOT NULL,
    lat double precision,
    lon double precision,
    location geography(Point, 4326),
    altitude_m double precision,
    speed_kmh double precision,
    course_deg double precision,
    symbol_table char(1),
    symbol_code char(1),
    comment text,
    weather jsonb,
    telemetry jsonb,
    -- Packet timestamp when the format carries one; NULL for positionless
    -- telemetry and for formats without a timestamp.
    observed_at timestamptz,
    -- Ingest time. Retention and freshness use this, not `observed_at`, so a
    -- station with a slightly stale packet timestamp stays visible while its
    -- RF reports arrive.
    last_seen_at timestamptz NOT NULL,
    first_seen_at timestamptz NOT NULL DEFAULT now(),
    packet_count integer NOT NULL DEFAULT 1,
    -- Latest full TNC2 line. Internal only; never selected by the API.
    raw jsonb NOT NULL,
    license varchar(64) NOT NULL DEFAULT 'AMATEUR_RADIO_PUBLIC',
    attribution text NOT NULL DEFAULT 'APRS-IS / T2POLAND',
    confidence varchar(10) NOT NULL DEFAULT 'MEDIUM',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT live_aprs_source_callsign_uq UNIQUE (source, callsign),
    CONSTRAINT live_aprs_source_chk CHECK (source IN ('APRS_IS')),
    CONSTRAINT live_aprs_packet_type_chk CHECK (
        packet_type IN (
            'POSITION', 'WEATHER', 'TELEMETRY', 'STATUS',
            'OBJECT', 'ITEM', 'OTHER'
        )
    ),
    CONSTRAINT live_aprs_ssid_chk CHECK (
        ssid IS NULL OR ssid ~ '^[A-Za-z0-9]{1,2}$'
    ),
    CONSTRAINT live_aprs_lat_chk CHECK (lat IS NULL OR lat BETWEEN -90 AND 90),
    CONSTRAINT live_aprs_lon_chk CHECK (lon IS NULL OR lon BETWEEN -180 AND 180),
    CONSTRAINT live_aprs_location_chk CHECK (
        (lat IS NULL) = (lon IS NULL)
        AND (location IS NULL) = (lat IS NULL)
    ),
    CONSTRAINT live_aprs_alt_chk CHECK (
        altitude_m IS NULL OR altitude_m BETWEEN -1000 AND 50000
    ),
    CONSTRAINT live_aprs_speed_chk CHECK (
        speed_kmh IS NULL OR speed_kmh BETWEEN 0 AND 2000
    ),
    CONSTRAINT live_aprs_course_chk CHECK (
        course_deg IS NULL OR course_deg BETWEEN 0 AND 360
    ),
    CONSTRAINT live_aprs_packet_count_chk CHECK (packet_count > 0),
    CONSTRAINT live_aprs_confidence_chk CHECK (
        confidence IN ('HIGH', 'MEDIUM', 'LOW')
    )
);

CREATE INDEX live_aprs_location_gist ON live_aprs USING gist (location);
CREATE INDEX live_aprs_last_seen_idx ON live_aprs (last_seen_at);
CREATE INDEX live_aprs_callsign_idx ON live_aprs (callsign);
CREATE INDEX live_aprs_packet_type_idx ON live_aprs (packet_type);
CREATE INDEX live_aprs_base_callsign_idx ON live_aprs (base_callsign);

CREATE TRIGGER live_aprs_set_updated_at
    BEFORE UPDATE ON live_aprs
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- WebSDR / KiwiSDR receiver metadata and provenance.
--
-- The existing health columns stay. New rows are `UNKNOWN` until the first
-- check. `external_id` is the stable Kiwi `id`; a manual or WebSDR row may
-- leave it NULL. `bands_hz` is `[[low_hz, high_hz], ...]`; `bands` remains the
-- human label. `ext_api`: -1 unknown/unpublished, 0 browser-only, >0 channels.
-- ---------------------------------------------------------------------------
ALTER TABLE web_sdr_receivers
    ADD COLUMN external_id varchar(100),
    ADD COLUMN sdr_type varchar(20) NOT NULL DEFAULT 'WEBSDR',
    ADD COLUMN users_max integer,
    ADD COLUMN bands_hz jsonb,
    ADD COLUMN grid_locator varchar(10),
    ADD COLUMN source_url text,
    ADD COLUMN license text,
    ADD COLUMN attribution text,
    ADD COLUMN confidence varchar(10) NOT NULL DEFAULT 'MEDIUM',
    ADD COLUMN ext_api smallint,
    ADD COLUMN is_flagged boolean NOT NULL DEFAULT false,
    ADD COLUMN last_imported_at timestamptz,
    ADD COLUMN health_fail_count integer NOT NULL DEFAULT 0,
    ADD COLUMN last_error text;

ALTER TABLE web_sdr_receivers
    ADD CONSTRAINT web_sdr_receivers_sdr_type_chk CHECK (
        sdr_type IN ('WEBSDR', 'KIWISDR', 'OPENWEBRX', 'PHANTOM', 'OTHER')
    ),
    ADD CONSTRAINT web_sdr_receivers_users_max_chk CHECK (
        users_max IS NULL OR users_max >= 0
    ),
    ADD CONSTRAINT web_sdr_receivers_ext_api_chk CHECK (
        ext_api IS NULL OR ext_api BETWEEN -1 AND 255
    ),
    ADD CONSTRAINT web_sdr_receivers_confidence_chk CHECK (
        confidence IN ('HIGH', 'MEDIUM', 'LOW')
    ),
    ADD CONSTRAINT web_sdr_receivers_health_fail_chk CHECK (
        health_fail_count >= 0
    );

-- A Kiwi receiver id is stable even when its URL changes. Manual/WebSDR rows
-- keep the existing `url` uniqueness and may leave `external_id` NULL.
CREATE UNIQUE INDEX web_sdr_receivers_source_external_uq
    ON web_sdr_receivers (source, external_id)
    WHERE external_id IS NOT NULL;

CREATE INDEX web_sdr_receivers_sdr_type_idx ON web_sdr_receivers (sdr_type);

ALTER TABLE web_sdr_checks
    ADD COLUMN users_max integer,
    ADD COLUMN sdr_type varchar(20);

-- ---------------------------------------------------------------------------
-- Source and worker catalog seeds.
--
-- APRS_IS starts disabled and pending: enabling it requires a licensed sponsor
-- callsign plus a legal review of APRS-IS/amateur data use. The worker also
-- refuses to start without `APRS_CALLSIGN`. The worker's `retention_days = 2`
-- rounds the 36 h current-state cap up to whole catalog days.
-- ---------------------------------------------------------------------------
INSERT INTO source_catalog
    (key, name, category, enabled, auth_mode, key_free, license_status,
     data_freshness, license, attribution, terms_url, confidence,
     refresh_interval_secs, stale_after_secs)
VALUES
    (
        'APRS_IS', 'APRS-IS', 'LIVE_RF', false, 'FREE_NO_KEY', true, 'pending',
        'LIVE',
        'Amateur radio / APRS-IS',
        'APRS-IS contributors',
        'http://www.aprs-is.net/',
        'MEDIUM',
        60,
        180
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'aprs', 'APRS_IS', 'LIVE_RF', 'LIVE_NODES', 'LIVE_STREAM', 'TCP',
        'service', 'stream', 'poland.aprs2.net:14580', '60s', 100, false,
        true, false, NULL, 2
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('APRS_IS', 'LIVE')
ON CONFLICT (source_key) DO NOTHING;

-- The existing WebSDR source is approved for admin-curated health checks and
-- links, not for scraping a directory. Keep its enabled/approved state; make
-- the directory-reuse restriction explicit in the catalogue.
UPDATE source_catalog
SET license = 'Receiver metadata; directory reuse requires permission',
    attribution = 'WebSDR.org / PA3FWM / KiwiSDR / receiver operator',
    terms_url = 'http://www.websdr.org/',
    confidence = 'MEDIUM',
    stale_after_secs = 900
WHERE key = 'WEBSDR';
