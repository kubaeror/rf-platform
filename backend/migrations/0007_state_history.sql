-- Derived state-history read models for exact time travel (Task 4).
--
-- The live tables keep only their current state; these append-only mirrors
-- record one row per insert or update so the API can reconstruct a station,
-- channel, or network site as it looked on a given snapshot date.
--
-- There are deliberately no foreign keys to the live tables: state history
-- must survive station deletion policies. `snapshot_date` comes from the
-- transaction-local `app.snapshot_date` GUC (set by the ingestor), falling
-- back to the row's `last_seen_snapshot` and then the current date.

CREATE TABLE station_state_history (
    id bigserial PRIMARY KEY,
    station_id uuid NOT NULL,
    snapshot_date date NOT NULL,
    business_key char(64) NOT NULL,
    source_type varchar(30) NOT NULL,
    source_record_id varchar(100),
    permit_number varchar(100),
    permit_status varchar(30),
    operator_id int,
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
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE station_channel_state_history (
    id bigserial PRIMARY KEY,
    station_id uuid NOT NULL,
    snapshot_date date NOT NULL,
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
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE network_site_state_history (
    id bigserial PRIMARY KEY,
    site_id uuid NOT NULL,
    snapshot_date date NOT NULL,
    business_key char(64) NOT NULL,
    source_type varchar(30) NOT NULL,
    source_record_id varchar(100),
    permit_number varchar(100),
    operator_id int,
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
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX station_state_history_station_date_idx
    ON station_state_history (station_id, snapshot_date DESC, id DESC);
CREATE INDEX station_state_history_date_idx ON station_state_history (snapshot_date);
CREATE INDEX station_state_history_location_gist
    ON station_state_history USING gist (location);
CREATE INDEX station_state_history_point_b_gist
    ON station_state_history USING gist (point_b_location);

CREATE INDEX station_channel_state_history_station_date_idx
    ON station_channel_state_history (station_id, snapshot_date DESC, id DESC);
CREATE INDEX station_channel_state_history_date_idx
    ON station_channel_state_history (snapshot_date);
CREATE INDEX station_channel_state_history_freq_idx
    ON station_channel_state_history (freq_tx_hz);

CREATE INDEX network_site_state_history_site_date_idx
    ON network_site_state_history (site_id, snapshot_date DESC, id DESC);
CREATE INDEX network_site_state_history_date_idx
    ON network_site_state_history (snapshot_date);
CREATE INDEX network_site_state_history_location_gist
    ON network_site_state_history USING gist (location);

-- Resolve the snapshot date for a state row: the transaction-local GUC set by
-- the ingestor wins, then the row's own last-seen date, then today.
CREATE OR REPLACE FUNCTION state_snapshot_date(fallback date)
RETURNS date LANGUAGE sql AS $$
  SELECT COALESCE(
    NULLIF(current_setting('app.snapshot_date', true), '')::date,
    fallback,
    CURRENT_DATE
  );
$$;

CREATE OR REPLACE FUNCTION record_station_state()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO station_state_history (
        station_id, snapshot_date, business_key, source_type, source_record_id,
        permit_number, permit_status, operator_id, station_name, station_kind,
        network_type, location, location_name, location_precision, teryt_code,
        coverage_radius_km, point_b_location, link_group_key, link_length_km,
        link_bearing_deg, callsign, status, valid_from, valid_to,
        first_seen_snapshot, last_seen_snapshot, last_confirmed_at, data_quality,
        occurrence_count, source_dataset, source_file, source_url, source_license,
        retrieved_at
    ) VALUES (
        NEW.id, state_snapshot_date(NEW.last_seen_snapshot), NEW.business_key,
        NEW.source_type, NEW.source_record_id, NEW.permit_number,
        NEW.permit_status, NEW.operator_id, NEW.station_name, NEW.station_kind,
        NEW.network_type, NEW.location, NEW.location_name, NEW.location_precision,
        NEW.teryt_code, NEW.coverage_radius_km, NEW.point_b_location,
        NEW.link_group_key, NEW.link_length_km, NEW.link_bearing_deg, NEW.callsign,
        NEW.status, NEW.valid_from, NEW.valid_to, NEW.first_seen_snapshot,
        NEW.last_seen_snapshot, NEW.last_confirmed_at, NEW.data_quality,
        NEW.occurrence_count, NEW.source_dataset, NEW.source_file, NEW.source_url,
        NEW.source_license, NEW.retrieved_at
    );
    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION record_station_channel_state()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO station_channel_state_history (
        station_id, snapshot_date, channel_key, freq_tx_hz, freq_rx_hz,
        bandwidth_hz, emission_code, modulation, is_digital, modulation_source,
        erp_dbw, erp_watts, eirp_dbm, antenna_height_agl, azimuth_deg,
        elevation_deg, antenna_gain_db, polarization, channel_role, status,
        valid_from, valid_to, last_seen_snapshot
    ) VALUES (
        NEW.station_id, state_snapshot_date(NEW.last_seen_snapshot), NEW.channel_key,
        NEW.freq_tx_hz, NEW.freq_rx_hz, NEW.bandwidth_hz, NEW.emission_code,
        NEW.modulation, NEW.is_digital, NEW.modulation_source, NEW.erp_dbw,
        NEW.erp_watts, NEW.eirp_dbm, NEW.antenna_height_agl, NEW.azimuth_deg,
        NEW.elevation_deg, NEW.antenna_gain_db, NEW.polarization, NEW.channel_role,
        NEW.status, NEW.valid_from, NEW.valid_to, NEW.last_seen_snapshot
    );
    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION record_network_site_state()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO network_site_state_history (
        site_id, snapshot_date, business_key, source_type, source_record_id,
        permit_number, operator_id, network_type, band_min_hz, band_max_hz,
        center_hz, site_ref, location, location_name, teryt_code, status,
        valid_from, valid_to, last_seen_snapshot, source_dataset, source_file,
        source_url, source_license, retrieved_at
    ) VALUES (
        NEW.id, state_snapshot_date(NEW.last_seen_snapshot), NEW.business_key,
        NEW.source_type, NEW.source_record_id, NEW.permit_number, NEW.operator_id,
        NEW.network_type, NEW.band_min_hz, NEW.band_max_hz, NEW.center_hz,
        NEW.site_ref, NEW.location, NEW.location_name, NEW.teryt_code, NEW.status,
        NEW.valid_from, NEW.valid_to, NEW.last_seen_snapshot, NEW.source_dataset,
        NEW.source_file, NEW.source_url, NEW.source_license, NEW.retrieved_at
    );
    RETURN NULL;
END;
$$;

CREATE TRIGGER stations_record_state
    AFTER INSERT OR UPDATE ON stations
    FOR EACH ROW EXECUTE FUNCTION record_station_state();
CREATE TRIGGER station_channels_record_state
    AFTER INSERT OR UPDATE ON station_channels
    FOR EACH ROW EXECUTE FUNCTION record_station_channel_state();
CREATE TRIGGER network_sites_record_state
    AFTER INSERT OR UPDATE ON network_sites
    FOR EACH ROW EXECUTE FUNCTION record_network_site_state();
