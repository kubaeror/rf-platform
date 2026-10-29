-- Live feed tables (Step 6a).
--
-- Live data is additive: it never touches the regulatory stations /
-- station_channels tables and never participates in as_of time travel.
-- Each source owns its typed rows:
--   live_repeaters          BrandMeister / FM Poland current state
--   live_repeater_history   append-only change log, retained 90 days
--   live_sondes             SondeHub current state per radiosonde
--   sonde_positions         SondeHub track points, retained 7 days
--   web_sdr_receivers       admin-curated receiver list
--   web_sdr_checks          receiver health checks, retained 7 days
--   worker_heartbeats       latest heartbeat per worker
--
-- `raw` columns are internal only and must never be selected by API queries.
-- Retention is enforced by the live-workers maintenance task; no partitioning
-- is needed at these volumes.

CREATE TABLE live_repeaters (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source_type varchar(20) NOT NULL,
    source_id varchar(100) NOT NULL,
    callsign varchar(30),
    name varchar(255),
    repeater_kind varchar(20) NOT NULL DEFAULT 'UNKNOWN',
    location geography(Point, 4326),
    location_name varchar(255),
    freq_tx_hz bigint,
    freq_rx_hz bigint,
    color_code smallint,
    ctcss_tenths_hz int,
    mode varchar(30),
    status varchar(20) NOT NULL DEFAULT 'UNKNOWN',
    description text,
    website text,
    last_seen_at timestamptz,
    first_seen_at timestamptz NOT NULL DEFAULT now(),
    last_changed_at timestamptz,
    raw jsonb,
    row_hash char(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT live_repeaters_source_uq UNIQUE (source_type, source_id),
    CONSTRAINT live_repeaters_source_type_chk
        CHECK (source_type IN ('BRANDMEISTER', 'FM_POLAND')),
    CONSTRAINT live_repeaters_kind_chk
        CHECK (repeater_kind IN ('REPEATER', 'HOTSPOT', 'NODE', 'VOIP', 'UNKNOWN')),
    CONSTRAINT live_repeaters_status_chk
        CHECK (status IN ('ONLINE', 'OFFLINE', 'UNKNOWN')),
    CONSTRAINT live_repeaters_freq_chk CHECK (
        (freq_tx_hz IS NULL OR freq_tx_hz > 0)
        AND (freq_rx_hz IS NULL OR freq_rx_hz > 0)
    )
);

-- Append-only change log. No foreign key to live_repeaters: history survives
-- deletion. The worker writes change_kind so the 6b matcher never has to infer
-- "first row" after the alert scan-state seed.
CREATE TABLE live_repeater_history (
    id bigserial PRIMARY KEY,
    repeater_id uuid NOT NULL,
    source_type varchar(20) NOT NULL,
    source_id varchar(100) NOT NULL,
    observed_at timestamptz NOT NULL,
    status varchar(20) NOT NULL,
    change_kind varchar(20) NOT NULL,
    freq_tx_hz bigint,
    freq_rx_hz bigint,
    color_code smallint,
    mode varchar(30),
    row_hash char(64),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE live_sondes (
    serial varchar(50) PRIMARY KEY,
    sonde_type varchar(50),
    manufacturer varchar(100),
    frequency_hz bigint,
    status varchar(20) NOT NULL DEFAULT 'UNKNOWN',
    first_seen_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz,
    latest_position geography(Point, 4326),
    latest_alt_m double precision,
    latest_vel_v_mps double precision,
    latest_vel_h_mps double precision,
    latest_heading_deg double precision,
    raw jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT live_sondes_status_chk
        CHECK (status IN ('ACTIVE', 'LANDED', 'UNKNOWN'))
);

CREATE TABLE sonde_positions (
    id bigserial PRIMARY KEY,
    serial varchar(50) NOT NULL,
    observed_at timestamptz NOT NULL,
    location geography(Point, 4326),
    alt_m double precision,
    vel_v_mps double precision,
    vel_h_mps double precision,
    heading_deg double precision,
    temperature_c double precision,
    humidity_pct double precision,
    pressure_hpa double precision,
    snr_db double precision,
    raw jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT sonde_positions_serial_time_uq UNIQUE (serial, observed_at)
);

CREATE TABLE web_sdr_receivers (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name varchar(255) NOT NULL,
    url text NOT NULL,
    location geography(Point, 4326),
    location_name varchar(255),
    bands text,
    status varchar(20) NOT NULL DEFAULT 'UNKNOWN',
    users int,
    last_checked_at timestamptz,
    last_online_at timestamptz,
    source varchar(20) NOT NULL DEFAULT 'MANUAL',
    notes text,
    is_active boolean NOT NULL DEFAULT true,
    created_by uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT web_sdr_receivers_url_uq UNIQUE (url),
    CONSTRAINT web_sdr_receivers_status_chk
        CHECK (status IN ('ONLINE', 'OFFLINE', 'UNKNOWN')),
    CONSTRAINT web_sdr_receivers_source_chk
        CHECK (source IN ('MANUAL', 'KIWISDR')),
    CONSTRAINT web_sdr_receivers_url_chk CHECK (url ~ '^https?://')
);

CREATE TABLE web_sdr_checks (
    id bigserial PRIMARY KEY,
    receiver_id uuid NOT NULL
        REFERENCES web_sdr_receivers (id) ON DELETE CASCADE,
    checked_at timestamptz NOT NULL DEFAULT now(),
    status varchar(20) NOT NULL,
    http_status int,
    latency_ms int,
    users int,
    error text
);

CREATE TABLE worker_heartbeats (
    worker varchar(50) PRIMARY KEY,
    status varchar(20) NOT NULL DEFAULT 'UNKNOWN',
    expected_interval_secs int,
    last_started_at timestamptz,
    last_finished_at timestamptz,
    last_success_at timestamptz,
    last_error text,
    items_seen bigint NOT NULL DEFAULT 0,
    items_changed bigint NOT NULL DEFAULT 0,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT worker_heartbeats_status_chk
        CHECK (status IN ('RUNNING', 'OK', 'DEGRADED', 'FAILED', 'UNKNOWN'))
);

-- Live lookup and map indexes.
CREATE INDEX live_repeaters_location_gist
    ON live_repeaters USING gist (location);
CREATE INDEX live_repeaters_source_type_idx ON live_repeaters (source_type);
CREATE INDEX live_repeaters_status_idx ON live_repeaters (status);
CREATE INDEX live_repeaters_freq_tx_idx ON live_repeaters (freq_tx_hz);
CREATE INDEX live_repeaters_last_seen_idx ON live_repeaters (last_seen_at);

CREATE INDEX live_repeater_history_repeater_date_idx
    ON live_repeater_history (repeater_id, observed_at DESC);
CREATE INDEX live_repeater_history_observed_idx
    ON live_repeater_history (observed_at);

CREATE INDEX live_sondes_latest_position_gist
    ON live_sondes USING gist (latest_position);
CREATE INDEX live_sondes_last_seen_idx ON live_sondes (last_seen_at);
CREATE INDEX live_sondes_frequency_idx ON live_sondes (frequency_hz);
CREATE INDEX live_sondes_status_idx ON live_sondes (status);

CREATE INDEX sonde_positions_serial_date_idx
    ON sonde_positions (serial, observed_at DESC);
CREATE INDEX sonde_positions_location_gist
    ON sonde_positions USING gist (location);
CREATE INDEX sonde_positions_observed_idx ON sonde_positions (observed_at);

CREATE INDEX web_sdr_receivers_location_gist
    ON web_sdr_receivers USING gist (location);
CREATE INDEX web_sdr_receivers_status_idx ON web_sdr_receivers (status);
CREATE INDEX web_sdr_receivers_active_idx ON web_sdr_receivers (is_active);

CREATE INDEX web_sdr_checks_receiver_date_idx
    ON web_sdr_checks (receiver_id, checked_at DESC);
CREATE INDEX web_sdr_checks_checked_idx ON web_sdr_checks (checked_at);

-- Keep updated_at current on the four live tables that have it.
CREATE TRIGGER live_repeaters_set_updated_at
    BEFORE UPDATE ON live_repeaters
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER live_sondes_set_updated_at
    BEFORE UPDATE ON live_sondes
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER web_sdr_receivers_set_updated_at
    BEFORE UPDATE ON web_sdr_receivers
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER worker_heartbeats_set_updated_at
    BEFORE UPDATE ON worker_heartbeats
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
