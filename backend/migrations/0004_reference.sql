-- Reference and PKP tables (Task 5).
-- network_sites and registry_entries hold non-station reference data;
-- reference_channels/reference_sectors hold curated reference geometry;
-- pkp_lines/pkp_gsm_r_segments hold PKP line and GSM-R segment metadata.
-- No seed rows here; reference data loading is a later plan.
-- No general indexes here; indexes and updated_at triggers live in
-- 0006_indexes_triggers.sql.

CREATE TABLE network_sites (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_key char(64) NOT NULL,
    source_type varchar(30) NOT NULL,
    source_record_id varchar(100),
    permit_number varchar(100),
    operator_id int REFERENCES operators (id),
    network_type varchar(30) NOT NULL,
    band_min_hz bigint,
    band_max_hz bigint,
    center_hz bigint,
    site_ref varchar(100),
    location geography(Point, 4326),
    location_name varchar(255),
    teryt_code varchar(10),
    status station_status NOT NULL DEFAULT 'ACTIVE',
    valid_from date,
    valid_to date,
    last_seen_snapshot date,
    source_dataset varchar(100),
    source_file varchar(255),
    source_url text,
    source_license varchar(50),
    retrieved_at timestamptz,
    row_hash char(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_sites_business_key_uq UNIQUE (business_key),
    CONSTRAINT network_sites_band_chk
        CHECK (band_min_hz IS NULL OR band_max_hz IS NULL OR band_min_hz <= band_max_hz)
);

CREATE TABLE registry_entries (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_key char(64) NOT NULL,
    registry_type varchar(30) NOT NULL,
    permit_number varchar(100),
    name varchar(255),
    callsign varchar(30),
    mmsi varchar(20),
    atis varchar(20),
    aircraft_type varchar(150),
    frequency_min_hz bigint,
    frequency_max_hz bigint,
    location_name varchar(255),
    status station_status NOT NULL DEFAULT 'ACTIVE',
    valid_to date,
    source_type varchar(30) NOT NULL,
    source_dataset varchar(100),
    source_file varchar(255),
    source_url text,
    source_license varchar(50),
    retrieved_at timestamptz,
    row_hash char(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT registry_entries_business_key_uq UNIQUE (business_key),
    CONSTRAINT registry_entries_type_chk CHECK (
        registry_type IN (
            'MARITIME_SHIP', 'MARITIME_COAST', 'AVIATION_AIRCRAFT',
            'RADIOLOCATION', 'RADIONAVIGATION'
        )
    ),
    CONSTRAINT registry_entries_freq_chk CHECK (
        frequency_min_hz IS NULL
        OR frequency_max_hz IS NULL
        OR frequency_min_hz <= frequency_max_hz
    )
);

CREATE TABLE reference_channels (
    id serial PRIMARY KEY,
    channel_group varchar(30) NOT NULL,
    channel_name varchar(50) NOT NULL,
    freq_hz bigint NOT NULL,
    bandwidth_hz int,
    mode varchar(30),
    description text,
    geometry geometry(MultiLineString, 4326),
    line_ids text[],
    source varchar(255),
    source_url text,
    license varchar(50),
    confidence varchar(20) NOT NULL DEFAULT 'MEDIUM',
    reviewed_at timestamptz,
    valid_from date,
    valid_to date,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT reference_channels_group_chk
        CHECK (channel_group IN ('PKP', 'AIRBAND', 'MARITIME', 'MESHTASTIC', 'OTHER')),
    CONSTRAINT reference_channels_confidence_chk
        CHECK (confidence IN ('HIGH', 'MEDIUM', 'LOW')),
    CONSTRAINT reference_channels_identity_uq
        UNIQUE (channel_group, channel_name, freq_hz),
    CONSTRAINT reference_channels_freq_chk CHECK (freq_hz > 0)
);

CREATE TABLE reference_sectors (
    id serial PRIMARY KEY,
    sector_type varchar(30) NOT NULL,
    name varchar(120) NOT NULL,
    airport_icao varchar(4),
    freq_hz bigint,
    geometry geometry(MultiPolygon, 4326),
    source varchar(255),
    source_url text,
    license varchar(50),
    airac varchar(20),
    confidence varchar(20) NOT NULL DEFAULT 'MEDIUM',
    reviewed_at timestamptz,
    valid_from date,
    valid_to date,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT reference_sectors_type_chk CHECK (
        sector_type IN ('FIS', 'APP', 'TWR', 'CTR', 'TMA', 'CTA', 'ATZ', 'OTHER')
    ),
    CONSTRAINT reference_sectors_confidence_chk
        CHECK (confidence IN ('HIGH', 'MEDIUM', 'LOW')),
    CONSTRAINT reference_sectors_freq_chk
        CHECK (freq_hz IS NULL OR freq_hz > 0)
);

CREATE TABLE pkp_lines (
    id serial PRIMARY KEY,
    line_number varchar(10) NOT NULL,
    name varchar(255) NOT NULL,
    start_point varchar(255),
    start_km numeric(8, 3),
    end_point varchar(255),
    end_km numeric(8, 3),
    notes text,
    source varchar(255),
    source_url text,
    valid_from date,
    valid_to date,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT pkp_lines_line_number_uq UNIQUE (line_number)
);

CREATE TABLE pkp_gsm_r_segments (
    id serial PRIMARY KEY,
    line_number varchar(10) NOT NULL
        REFERENCES pkp_lines (line_number) ON DELETE CASCADE,
    region varchar(100),
    gsm_r_baseline varchar(50),
    start_km numeric(8, 3),
    end_km numeric(8, 3),
    notes text,
    source varchar(255),
    source_url text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT pkp_gsm_r_segments_identity_uq
        UNIQUE (line_number, region, start_km, end_km),
    CONSTRAINT pkp_gsm_r_segments_km_chk
        CHECK (start_km IS NULL OR end_km IS NULL OR start_km <= end_km)
);
