-- Core reference and station tables (Task 3).
-- No indexes here; indexes and updated_at triggers live in 0006_indexes_triggers.sql.

CREATE TYPE station_status AS ENUM ('ACTIVE', 'EXPIRED', 'CONFIRMED_DEAD');
CREATE TYPE change_action AS ENUM ('CREATED', 'MODIFIED', 'EXPIRED', 'REACTIVATED');
CREATE TYPE location_precision AS ENUM ('EXACT', 'PACKED_DMS', 'CITY', 'UNKNOWN');
CREATE TYPE data_quality AS ENUM ('HIGH', 'MEDIUM', 'LOW', 'UNKNOWN');

CREATE TABLE operators (
    id serial PRIMARY KEY,
    name varchar(255) NOT NULL UNIQUE,
    normalized_name varchar(255) NOT NULL,
    nip varchar(20),
    category varchar(50) NOT NULL DEFAULT 'other',
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE admin_boundaries (
    teryt_code varchar(10) PRIMARY KEY,
    name varchar(120) NOT NULL,
    level smallint NOT NULL CHECK (level IN (1, 2, 3)),
    geom geometry(MultiPolygon, 4326) NOT NULL
);

CREATE TABLE ingest_runs (
    id bigserial PRIMARY KEY,
    source_type varchar(30) NOT NULL,
    dataset_id varchar(50),
    snapshot_date date,
    resource_url text,
    file_sha256 char(64),
    status varchar(20) NOT NULL DEFAULT 'RUNNING'
        CHECK (status IN ('RUNNING', 'SUCCEEDED', 'FAILED')),
    rows_read bigint NOT NULL DEFAULT 0,
    rows_inserted bigint NOT NULL DEFAULT 0,
    rows_updated bigint NOT NULL DEFAULT 0,
    rows_expired bigint NOT NULL DEFAULT 0,
    error text,
    started_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz
);

CREATE TABLE stations (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_key char(64) NOT NULL,
    source_type varchar(30) NOT NULL,
    source_record_id varchar(100),
    permit_number varchar(100),
    permit_status varchar(30),
    operator_id int REFERENCES operators (id),
    station_name varchar(255),
    station_kind varchar(10) NOT NULL,
    network_type varchar(30),
    location geography(Point, 4326),
    location_name varchar(255),
    location_precision location_precision NOT NULL DEFAULT 'UNKNOWN',
    teryt_code varchar(10),
    coverage_radius_km numeric(6, 2),
    point_b_location geography(Point, 4326),
    link_group_key char(64),
    link_length_km numeric(8, 3),
    link_bearing_deg numeric(6, 2),
    callsign varchar(30),
    status station_status NOT NULL DEFAULT 'ACTIVE',
    valid_from date,
    valid_to date,
    first_seen_snapshot date,
    last_seen_snapshot date,
    last_confirmed_at timestamptz,
    data_quality data_quality NOT NULL DEFAULT 'UNKNOWN',
    occurrence_count int NOT NULL DEFAULT 1,
    source_dataset varchar(100),
    source_file varchar(255),
    source_url text,
    source_license varchar(50),
    retrieved_at timestamptz,
    row_hash char(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT stations_business_key_uq UNIQUE (business_key),
    CONSTRAINT stations_location_precision_chk
        CHECK (location IS NOT NULL OR location_precision = 'UNKNOWN'),
    CONSTRAINT stations_valid_window_chk
        CHECK (valid_to IS NULL OR valid_from IS NULL OR valid_to >= valid_from),
    CONSTRAINT stations_kind_chk CHECK (
        station_kind IN (
            'FB', 'FS', 'ML', 'MO', 'FC', 'MS', 'FW',
            'LINK', 'SITE', 'AIRPORT', 'REPEATER', 'BROADCAST'
        )
    ),
    CONSTRAINT stations_link_pair_chk
        CHECK (point_b_location IS NULL OR link_group_key IS NOT NULL),
    CONSTRAINT stations_occurrence_count_chk CHECK (occurrence_count > 0)
);

CREATE TABLE station_history (
    id bigserial PRIMARY KEY,
    station_id uuid NOT NULL REFERENCES stations (id) ON DELETE CASCADE,
    snapshot_date date NOT NULL,
    action change_action NOT NULL,
    before jsonb,
    after jsonb NOT NULL,
    diff jsonb NOT NULL DEFAULT '{}'::jsonb,
    ingest_run_id bigint REFERENCES ingest_runs (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
