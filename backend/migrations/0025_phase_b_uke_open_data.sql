-- Phase B: UKE open-data sources (B2-B6).
--
-- Adds the operator provenance columns and the equipment, numbering, and
-- broadband tables used by the Phase B workers. External data never writes the
-- regulatory `stations` / `network_sites` tables.
--
-- `numbering_plans` also carries `updated_at` so the mandated
-- `set_updated_at()` trigger has a column to maintain; every other external
-- table follows the same shape.

-- 1. Worker data-category allowlist.
ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_data_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_data_category_chk CHECK (
    data_category IN (
        'STATIONS','NETWORK_SITES','REGISTRY','EXTERNAL_SITES','CALLSIGNS',
        'LIVE_NODES','LIVE_AIRCRAFT','LIVE_VESSELS','HF_SPOTS','WEATHER',
        'GEOSPATIAL','BROADCAST','SATELLITES','ANALYTICS',
        'OPERATORS','EQUIPMENT','BROADBAND','NUMBERING'
    )
);

-- 2. Operator provenance and typed columns.
ALTER TABLE external_operators
    ADD COLUMN legal_form text,
    ADD COLUMN region text,
    ADD COLUMN networks jsonb,
    ADD COLUMN website text,
    ADD COLUMN entry_date date,
    ADD COLUMN removal_date date,
    ADD COLUMN entry_mode text,
    ADD COLUMN license text,
    ADD COLUMN attribution text,
    ADD COLUMN confidence text,
    ADD COLUMN fetched_at timestamptz NOT NULL DEFAULT now();
CREATE INDEX external_operators_name_lower_idx ON external_operators (lower(name));
CREATE INDEX external_operators_source_status_idx ON external_operators (source, status);

-- 3. B4 unlicensed radio equipment: one row per `Wpisy` entry.
CREATE TABLE external_equipment (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    entity_name text NOT NULL,
    entity_address text,
    legal_form text,
    status text,
    decision_text text,
    application_no text,
    entry_date date,
    planned_use_start_date date,
    station_count integer NOT NULL DEFAULT 0,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_equipment_station_count_chk CHECK (station_count >= 0),
    CONSTRAINT external_equipment_source_external_id_uq UNIQUE (source, external_id)
);
CREATE INDEX external_equipment_source_idx ON external_equipment (source);
CREATE INDEX external_equipment_name_lower_idx ON external_equipment (lower(entity_name));

-- 4. B4 `Warunki wykorzystania` station conditions.
CREATE TABLE external_equipment_stations (
    id bigserial PRIMARY KEY,
    equipment_id uuid NOT NULL REFERENCES external_equipment(id) ON DELETE CASCADE,
    source text NOT NULL,
    external_id text NOT NULL,
    operator_no text,
    station_id text,
    station_name text,
    city text,
    street text,
    house_no text,
    gus_code text,
    system_type text,
    cell_type text,
    antenna_height_m numeric,
    polarization text,
    erp numeric,
    azimuth_deg numeric,
    elevation_deg numeric,
    area_radius_km numeric,
    latitude double precision,
    longitude double precision,
    location geography(Point, 4326),
    equipment jsonb NOT NULL DEFAULT '[]'::jsonb,
    frequency_specs jsonb NOT NULL DEFAULT '[]'::jsonb,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_equipment_stations_source_external_id_uq UNIQUE (source, external_id)
);
CREATE INDEX external_equipment_stations_equipment_idx
    ON external_equipment_stations (equipment_id);
CREATE INDEX external_equipment_stations_location_gist
    ON external_equipment_stations USING gist (location);
CREATE INDEX external_equipment_stations_system_idx
    ON external_equipment_stations (system_type);

-- 5. B6 numbering plan tables.
CREATE TABLE numbering_plans (
    id bigserial PRIMARY KEY,
    source text NOT NULL,
    external_id text NOT NULL,
    category text NOT NULL,
    number_raw text NOT NULL,
    number_prefix text,
    number_pattern text,
    number_kind text,
    provider_id text,
    provider_name text,
    zone_ab text,
    zone_name text,
    zone_symbol text,
    numbering_area text,
    number_type text,
    service_code text,
    service_description text,
    service_entity text,
    network text,
    location text,
    date_added date,
    date_deleted date,
    modified_at date,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    raw jsonb NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT numbering_plans_source_external_id_uq UNIQUE (source, external_id),
    CONSTRAINT numbering_plans_category_chk CHECK (category IN (
        'PSTN','PLMN','MNC','NDSI','AUS','HESC','NDIN','NDS',
        'ISPC','NSPC','VOIP','NRNP','M2M','ORVC'
    ))
);
CREATE INDEX numbering_plans_category_idx ON numbering_plans (category);
CREATE INDEX numbering_plans_number_prefix_idx ON numbering_plans (number_prefix);
CREATE INDEX numbering_plans_provider_idx ON numbering_plans (provider_id);
CREATE INDEX numbering_plans_number_raw_idx ON numbering_plans (number_raw);

-- 6. B5 SIIS 2020 broadband archive nodes.
CREATE TABLE broadband_sites (
    id bigserial PRIMARY KEY,
    source text NOT NULL,
    external_id text NOT NULL,
    operator_id text,
    operator_name text,
    name text,
    node_type text,
    voivodeship text,
    county text,
    municipality text,
    city text,
    street text,
    house_no text,
    postal_code text,
    latitude double precision,
    longitude double precision,
    location geography(Point, 4326),
    snapshot_date date NOT NULL,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT broadband_sites_source_external_id_uq UNIQUE (source, external_id)
);
CREATE INDEX broadband_sites_location_gist ON broadband_sites USING gist (location);
CREATE INDEX broadband_sites_source_idx ON broadband_sites (source);
CREATE INDEX broadband_sites_operator_idx ON broadband_sites (operator_name);

-- 7. Keep updated_at current on every new external table.
CREATE TRIGGER external_equipment_set_updated_at
    BEFORE UPDATE ON external_equipment
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER external_equipment_stations_set_updated_at
    BEFORE UPDATE ON external_equipment_stations
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER numbering_plans_set_updated_at
    BEFORE UPDATE ON numbering_plans
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER broadband_sites_set_updated_at
    BEFORE UPDATE ON broadband_sites
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- 8. Source catalog seeds.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     license_status, data_freshness, acquisition_mode, bulk_source_url,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    ('UKE_HOTSPOTS', 'UKE hotspoty JST', 'UKE_OPEN_DATA', 'CC0 1.0',
     'Urząd Komunikacji Elektronicznej', true, 'FREE_NO_KEY', true, 'approved',
     'ARCHIVAL', 'AUTO_BULK',
     'https://api.dane.gov.pl/media/resources/20260226/Lista_hotspot%C3%B3w_JST_2026.xlsx',
     2592000, 1, 31536000, 'HIGH'),
    ('UKE_TELECOM_OPERATORS', 'Rejestr przedsiębiorców telekomunikacyjnych',
     'UKE_OPEN_DATA', 'CC0 1.0', 'Urząd Komunikacji Elektronicznej', true,
     'FREE_NO_KEY', true, 'approved', 'WEEKLY', 'AUTO_BULK',
     'https://api.dane.gov.pl/media/resources/20250107/rejestr_RPT_b5674f1e.csv',
     604800, 4, 1209600, 'HIGH'),
    ('UKE_UNLICENSED_EQUIPMENT',
     'Rejestr urządzeń radiowych używanych bez pozwolenia', 'UKE_OPEN_DATA',
     'CC BY 4.0', 'Urząd Komunikacji Elektronicznej', true, 'FREE_NO_KEY', true,
     'approved', 'MONTHLY', 'AUTO_BULK',
     'https://api.dane.gov.pl/media/resources/20261030/rejestr_urzadzen_bez_pozwolen.zip',
     2592000, 1, 5184000, 'HIGH'),
    ('UKE_SIIB_BROADBAND', 'SIIS 2020 broadband archive', 'UKE_OPEN_DATA',
     'CC0 1.0', 'Urząd Komunikacji Elektronicznej', true, 'FREE_NO_KEY', true,
     'approved', 'ARCHIVAL', 'AUTO_BULK',
     'https://api.dane.gov.pl/media/resources/20210422/2020.zip',
     31536000, 1, 34560000, 'MEDIUM'),
    ('UKE_NUMBERING', 'Tablice Zagospodarowania Numeracji', 'UKE_OPEN_DATA',
     'CC0 1.0', 'Urząd Komunikacji Elektronicznej', true, 'FREE_NO_KEY', true,
     'approved', 'WEEKLY', 'AUTO_BULK',
     'https://numeracja.uke.gov.pl/pl', 604800, 20, 1209600, 'HIGH')
ON CONFLICT (key) DO NOTHING;

-- 9. Worker catalog seeds.
INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, schedule, priority, enabled, needs_network,
     needs_secrets, retention_days)
VALUES
    ('uke-hotspots-worker', 'UKE_HOTSPOTS', 'UKE_OPEN_DATA', 'EXTERNAL_SITES',
     'FETCH_SYNC', 'HTTP_XLSX', 'service', 'interval', '2592000s', 100, true,
     true, false, NULL),
    ('uke-telecom-operators-worker', 'UKE_TELECOM_OPERATORS', 'UKE_OPEN_DATA',
     'OPERATORS', 'FETCH_SYNC', 'HTTP_CSV', 'service', 'interval', '604800s',
     110, true, true, false, NULL),
    ('uke-unlicensed-equipment-worker', 'UKE_UNLICENSED_EQUIPMENT',
     'UKE_OPEN_DATA', 'EQUIPMENT', 'FETCH_SYNC', 'HTTP_ZIP', 'service',
     'interval', '2592000s', 120, true, true, false, NULL),
    ('uke-siib-broadband-worker', 'UKE_SIIB_BROADBAND', 'UKE_OPEN_DATA',
     'BROADBAND', 'FETCH_SYNC', 'HTTP_ZIP', 'service', 'interval', '31536000s',
     130, true, true, false, NULL),
    ('uke-numbering-worker', 'UKE_NUMBERING', 'UKE_OPEN_DATA', 'NUMBERING',
     'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval', '604800s', 140, true,
     true, false, NULL)
ON CONFLICT (worker) DO NOTHING;

-- 10. Freshness rows for the five new sources.
INSERT INTO source_freshness (source_key, data_freshness)
VALUES
    ('UKE_HOTSPOTS', 'ARCHIVAL'),
    ('UKE_TELECOM_OPERATORS', 'WEEKLY'),
    ('UKE_UNLICENSED_EQUIPMENT', 'MONTHLY'),
    ('UKE_SIIB_BROADBAND', 'ARCHIVAL'),
    ('UKE_NUMBERING', 'WEEKLY')
ON CONFLICT (source_key) DO NOTHING;
