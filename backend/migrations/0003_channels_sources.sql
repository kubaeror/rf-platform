-- Station channels and per-source provenance (Task 4).
-- One frequency per station_channels row; station_sources records provenance.
-- No general indexes here; indexes and updated_at triggers live in 0006_indexes_triggers.sql.

CREATE TABLE station_channels (
    id bigserial PRIMARY KEY,
    station_id uuid NOT NULL REFERENCES stations (id) ON DELETE CASCADE,
    channel_key char(64) NOT NULL,
    freq_tx_hz bigint NOT NULL,
    freq_rx_hz bigint,
    bandwidth_hz int,
    emission_code varchar(20),
    modulation varchar(30) NOT NULL DEFAULT 'UNKNOWN',
    is_digital boolean,
    modulation_source varchar(20) NOT NULL DEFAULT 'NONE',
    erp_dbw numeric(6, 2),
    erp_watts numeric(10, 2),
    eirp_dbm numeric(6, 2),
    antenna_height_agl numeric(6, 2),
    azimuth_deg numeric(6, 2),
    elevation_deg numeric(6, 2),
    antenna_gain_db numeric(6, 2),
    polarization varchar(5),
    channel_role varchar(20) NOT NULL DEFAULT 'TX',
    status station_status NOT NULL DEFAULT 'ACTIVE',
    valid_from date,
    valid_to date,
    last_seen_snapshot date,
    row_hash char(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT station_channels_station_channel_uq UNIQUE (station_id, channel_key),
    CONSTRAINT station_channels_freq_tx_chk CHECK (freq_tx_hz > 0),
    CONSTRAINT station_channels_freq_rx_chk
        CHECK (freq_rx_hz IS NULL OR freq_rx_hz > 0),
    CONSTRAINT station_channels_bandwidth_chk
        CHECK (bandwidth_hz IS NULL OR bandwidth_hz > 0),
    CONSTRAINT station_channels_valid_window_chk
        CHECK (valid_to IS NULL OR valid_from IS NULL OR valid_to >= valid_from),
    CONSTRAINT station_channels_modulation_source_chk
        CHECK (modulation_source IN ('SOURCE', 'ITU', 'INFERRED', 'NONE')),
    CONSTRAINT station_channels_role_chk
        CHECK (channel_role IN ('TX', 'RX', 'LINK', 'BROADCAST')),
    CONSTRAINT station_channels_polarization_chk
        CHECK (polarization IS NULL OR polarization IN ('H', 'V', 'M', 'R', 'L'))
);

CREATE TABLE station_sources (
    id bigserial PRIMARY KEY,
    station_id uuid NOT NULL REFERENCES stations (id) ON DELETE CASCADE,
    source_type varchar(30) NOT NULL,
    source_record_id varchar(100),
    source_dataset varchar(100),
    source_file varchar(255),
    source_url text,
    source_license varchar(50),
    retrieved_at timestamptz,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    row_hash char(64) NOT NULL,
    occurrence_count int NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT station_sources_occurrence_count_chk CHECK (occurrence_count > 0)
);

-- source_record_id may be null, so this identity rule is a unique index
-- rather than a table constraint.
CREATE UNIQUE INDEX station_sources_identity_uq
    ON station_sources (source_type, coalesce(source_record_id, ''), row_hash);
