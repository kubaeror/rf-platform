-- Phase C3: airport, runway, navaid, and airspace reference data.
--
-- OurAirports (public domain) is the enabled passenger/runway/voice-frequency
-- source. OpenAIP (CC BY-NC 4.0) is seeded disabled and pending legal review;
-- its tables and worker exist so the source can be approved later without a
-- schema change.
--
-- These dedicated `external_*` tables never write or reuse the regulatory
-- `stations`, `reference_sectors`, or `external_sites` tables. A station row is
-- a licensed transmitter, not an airport entity.
--
-- Units are normalized at ingest: metres for elevation/length/width, integer
-- hertz for every frequency, and WGS84 decimal degrees for coordinates. The
-- original source row is retained in `raw`.

-- ---------------------------------------------------------------------------
-- 1. Airports.
-- ---------------------------------------------------------------------------
CREATE TABLE external_airports (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    ident text,
    icao varchar(4),
    iata varchar(3),
    name text NOT NULL,
    airport_type text,
    municipality text,
    iso_region text,
    country char(2),
    scheduled_service boolean,
    elevation_m double precision,
    latitude double precision,
    longitude double precision,
    location geography(Point, 4326),
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'MEDIUM',
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    missing_since timestamptz,
    CONSTRAINT external_airports_source_external_id_uq UNIQUE (source, external_id),
    CONSTRAINT external_airports_icao_chk CHECK (icao IS NULL OR icao ~ '^[A-Z]{4}$'),
    CONSTRAINT external_airports_iata_chk CHECK (iata IS NULL OR iata ~ '^[A-Z]{3}$'),
    CONSTRAINT external_airports_coord_pair_chk CHECK ((latitude IS NULL) = (longitude IS NULL)),
    CONSTRAINT external_airports_lat_chk CHECK (latitude IS NULL OR latitude BETWEEN -90 AND 90),
    CONSTRAINT external_airports_lon_chk
        CHECK (longitude IS NULL OR longitude BETWEEN -180 AND 180),
    CONSTRAINT external_airports_confidence_chk
        CHECK (confidence IN ('HIGH', 'MEDIUM', 'LOW', 'UNKNOWN'))
);
CREATE INDEX external_airports_location_gist ON external_airports USING gist (location);
CREATE INDEX external_airports_source_idx ON external_airports (source);
CREATE INDEX external_airports_icao_idx ON external_airports (icao);
CREATE INDEX external_airports_iata_idx ON external_airports (iata);
CREATE INDEX external_airports_name_lower_idx ON external_airports (lower(name));

CREATE TRIGGER external_airports_set_updated_at
    BEFORE UPDATE ON external_airports
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- 2. Runways (one physical strip; OurAirports LE/HE ends, OpenAIP pairs).
-- ---------------------------------------------------------------------------
CREATE TABLE external_runways (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    airport_external_id text NOT NULL,
    airport_ident text,
    length_m double precision,
    width_m double precision,
    surface text,
    lighted boolean,
    closed boolean,
    le_ident text,
    le_lat double precision,
    le_lon double precision,
    le_elevation_m double precision,
    le_heading double precision,
    he_ident text,
    he_lat double precision,
    he_lon double precision,
    he_elevation_m double precision,
    he_heading double precision,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    missing_since timestamptz,
    CONSTRAINT external_runways_source_external_id_uq UNIQUE (source, external_id),
    CONSTRAINT external_runways_airport_fkey
        FOREIGN KEY (source, airport_external_id)
        REFERENCES external_airports (source, external_id) ON DELETE CASCADE,
    CONSTRAINT external_runways_length_chk CHECK (length_m IS NULL OR length_m >= 0),
    CONSTRAINT external_runways_width_chk CHECK (width_m IS NULL OR width_m >= 0),
    CONSTRAINT external_runways_le_lat_chk
        CHECK (le_lat IS NULL OR le_lat BETWEEN -90 AND 90),
    CONSTRAINT external_runways_le_lon_chk
        CHECK (le_lon IS NULL OR le_lon BETWEEN -180 AND 180),
    CONSTRAINT external_runways_he_lat_chk
        CHECK (he_lat IS NULL OR he_lat BETWEEN -90 AND 90),
    CONSTRAINT external_runways_he_lon_chk
        CHECK (he_lon IS NULL OR he_lon BETWEEN -180 AND 180)
);
CREATE INDEX external_runways_source_idx ON external_runways (source);
CREATE INDEX external_runways_airport_idx ON external_runways (airport_external_id);

CREATE TRIGGER external_runways_set_updated_at
    BEFORE UPDATE ON external_runways
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- 3. Navaids.
-- ---------------------------------------------------------------------------
CREATE TABLE external_navaids (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    ident text,
    name text,
    navaid_type text,
    frequency_hz bigint NOT NULL,
    latitude double precision,
    longitude double precision,
    location geography(Point, 4326),
    elevation_m double precision,
    iso_country char(2),
    associated_airport text,
    usage_type text,
    power text,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'MEDIUM',
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    missing_since timestamptz,
    CONSTRAINT external_navaids_source_external_id_uq UNIQUE (source, external_id),
    CONSTRAINT external_navaids_frequency_chk CHECK (frequency_hz > 0),
    CONSTRAINT external_navaids_coord_pair_chk CHECK ((latitude IS NULL) = (longitude IS NULL)),
    CONSTRAINT external_navaids_lat_chk CHECK (latitude IS NULL OR latitude BETWEEN -90 AND 90),
    CONSTRAINT external_navaids_lon_chk
        CHECK (longitude IS NULL OR longitude BETWEEN -180 AND 180),
    CONSTRAINT external_navaids_confidence_chk
        CHECK (confidence IN ('HIGH', 'MEDIUM', 'LOW', 'UNKNOWN'))
);
CREATE INDEX external_navaids_location_gist ON external_navaids USING gist (location);
CREATE INDEX external_navaids_source_idx ON external_navaids (source);
CREATE INDEX external_navaids_ident_idx ON external_navaids (ident);
CREATE INDEX external_navaids_frequency_idx ON external_navaids (frequency_hz);

CREATE TRIGGER external_navaids_set_updated_at
    BEFORE UPDATE ON external_navaids
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- 4. Airport voice frequencies.
-- ---------------------------------------------------------------------------
CREATE TABLE external_airport_frequencies (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    airport_external_id text NOT NULL,
    airport_ident text,
    frequency_type text,
    description text,
    frequency_hz bigint NOT NULL,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    missing_since timestamptz,
    CONSTRAINT external_airport_frequencies_source_external_id_uq
        UNIQUE (source, external_id),
    CONSTRAINT external_airport_frequencies_airport_fkey
        FOREIGN KEY (source, airport_external_id)
        REFERENCES external_airports (source, external_id) ON DELETE CASCADE,
    CONSTRAINT external_airport_frequencies_hz_chk CHECK (frequency_hz > 0)
);
CREATE INDEX external_airport_frequencies_source_idx
    ON external_airport_frequencies (source);
CREATE INDEX external_airport_frequencies_airport_idx
    ON external_airport_frequencies (airport_external_id);
CREATE INDEX external_airport_frequencies_hz_idx
    ON external_airport_frequencies (frequency_hz);

CREATE TRIGGER external_airport_frequencies_set_updated_at
    BEFORE UPDATE ON external_airport_frequencies
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- 5. Airspaces (OpenAIP only; hidden until legal approval).
-- ---------------------------------------------------------------------------
CREATE TABLE external_airspaces (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    name text NOT NULL,
    airspace_class text,
    airspace_type text,
    icao text,
    country char(2),
    lower_limit_m double precision,
    upper_limit_m double precision,
    lower_raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    upper_raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    geometry geometry(MultiPolygon, 4326) NOT NULL,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'MEDIUM',
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    missing_since timestamptz,
    CONSTRAINT external_airspaces_source_external_id_uq UNIQUE (source, external_id),
    CONSTRAINT external_airspaces_lower_limit_chk
        CHECK (lower_limit_m IS NULL OR lower_limit_m >= 0),
    CONSTRAINT external_airspaces_upper_limit_chk
        CHECK (upper_limit_m IS NULL OR upper_limit_m >= 0),
    CONSTRAINT external_airspaces_confidence_chk
        CHECK (confidence IN ('HIGH', 'MEDIUM', 'LOW', 'UNKNOWN'))
);
CREATE INDEX external_airspaces_geometry_gist
    ON external_airspaces USING gist (geometry);
CREATE INDEX external_airspaces_source_idx ON external_airspaces (source);
CREATE INDEX external_airspaces_type_idx ON external_airspaces (airspace_type);
CREATE INDEX external_airspaces_class_idx ON external_airspaces (airspace_class);
CREATE INDEX external_airspaces_name_lower_idx ON external_airspaces (lower(name));

CREATE TRIGGER external_airspaces_set_updated_at
    BEFORE UPDATE ON external_airspaces
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- 6. Source and worker catalog seeds.
-- ---------------------------------------------------------------------------
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     license_status, data_freshness, acquisition_mode, bulk_source_url,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence, terms_url)
VALUES
    ('OURAIRPORTS', 'OurAirports open data', 'EXTERNAL_STATIC',
     'Public Domain', 'OurAirports', true, 'FREE_NO_KEY', true, 'approved',
     'DAILY', 'AUTO_BULK',
     'https://davidmegginson.github.io/ourairports-data/airports.csv',
     86400, 10, 172800, 'HIGH', 'https://ourairports.com/data/'),
    ('OPENAIP', 'OpenAIP Poland exports', 'EXTERNAL_STATIC',
     'CC BY-NC 4.0', 'OpenAIP', false, 'FREE_NO_KEY', true, 'pending',
     'DAILY', 'AUTO_BULK',
     'https://storage.openaip.net/openaip-system-exports/pl_apt.geojson',
     86400, 10, 172800, 'MEDIUM', 'https://www.openaip.net/legal')
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, schedule, priority, enabled, needs_network,
     needs_secrets, retention_days)
VALUES
    ('ourairports-worker', 'OURAIRPORTS', 'EXTERNAL_STATIC', 'GEOSPATIAL',
     'FETCH_SYNC', 'HTTP_CSV', 'service', 'interval', '86400s', 200, true,
     true, false, NULL),
    ('openaip-worker', 'OPENAIP', 'EXTERNAL_STATIC', 'GEOSPATIAL',
     'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval', '86400s', 210, false,
     true, false, NULL)
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('OURAIRPORTS', 'DAILY'), ('OPENAIP', 'DAILY')
ON CONFLICT (source_key) DO NOTHING;

-- C1 production hardening: a failed OSM run retries after one hour instead of
-- waiting for the weekly success cadence. A 3600 s minimum interval and a
-- 50-run daily budget permit hourly retries while the worker still performs one
-- 16-request snapshot per run.
UPDATE source_catalog
SET refresh_interval_secs = 3600, daily_budget = 50
WHERE key = 'OSM';

-- `fetch_budget.min_interval_secs` and `daily_limit` are copied from
-- `source_catalog` only on the first reservation. A production database that
-- has already run the weekly OSM worker still carries the old 604800 s value,
-- so update the existing budget row as well as the catalog default.
UPDATE fetch_budget
SET min_interval_secs = 3600, daily_limit = 50
WHERE source_key = 'OSM';

-- The failed production run also left `next_allowed_at` roughly seven days
-- ahead. Cap it so the next hourly attempt is not blocked by the old value.
UPDATE fetch_budget
SET next_allowed_at = LEAST(COALESCE(next_allowed_at, now()), now() + interval '1 hour')
WHERE source_key = 'OSM';
