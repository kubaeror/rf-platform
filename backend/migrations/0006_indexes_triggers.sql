-- Indexes and updated_at triggers (Task 7).
-- Index names are part of the Schema Contract; do not rename them.

CREATE OR REPLACE FUNCTION set_updated_at()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
  NEW.updated_at = now();
  RETURN NEW;
END;
$$;

-- Trigram and geospatial search indexes.
CREATE INDEX operators_normalized_name_trgm
    ON operators USING gin (normalized_name gin_trgm_ops);
CREATE INDEX admin_boundaries_geom_gist
    ON admin_boundaries USING gist (geom);
CREATE INDEX stations_location_gist
    ON stations USING gist (location);
CREATE INDEX stations_point_b_gist
    ON stations USING gist (point_b_location);
CREATE INDEX stations_name_trgm
    ON stations USING gin (station_name gin_trgm_ops);
CREATE INDEX stations_location_name_trgm
    ON stations USING gin (location_name gin_trgm_ops);

-- Station lookup indexes.
CREATE INDEX stations_status_idx ON stations (status);
CREATE INDEX stations_source_type_idx ON stations (source_type);
CREATE INDEX stations_station_kind_idx ON stations (station_kind);
CREATE INDEX stations_callsign_idx ON stations (callsign);
CREATE INDEX stations_permit_number_idx ON stations (permit_number);
CREATE INDEX stations_last_seen_idx ON stations (last_seen_snapshot);
CREATE INDEX stations_link_group_key_idx ON stations (link_group_key);

CREATE INDEX station_channels_station_idx ON station_channels (station_id);
CREATE INDEX station_channels_freq_tx_idx ON station_channels (freq_tx_hz);
CREATE INDEX station_channels_freq_rx_idx ON station_channels (freq_rx_hz);
CREATE INDEX station_channels_modulation_idx ON station_channels (modulation);
CREATE INDEX station_channels_status_idx ON station_channels (status);

CREATE INDEX station_sources_station_idx ON station_sources (station_id);
CREATE INDEX station_sources_source_type_idx ON station_sources (source_type);

CREATE INDEX station_history_station_date_idx
    ON station_history (station_id, snapshot_date DESC);
CREATE INDEX station_history_snapshot_date_idx
    ON station_history (snapshot_date DESC);

-- Reference and PKP indexes.
CREATE INDEX network_sites_location_gist
    ON network_sites USING gist (location);
CREATE INDEX network_sites_teryt_idx ON network_sites (teryt_code);
CREATE INDEX network_sites_network_type_idx ON network_sites (network_type);
CREATE INDEX network_sites_site_ref_idx ON network_sites (site_ref);

CREATE INDEX registry_entries_type_idx ON registry_entries (registry_type);
CREATE INDEX registry_entries_callsign_idx ON registry_entries (callsign);
CREATE INDEX registry_entries_mmsi_idx ON registry_entries (mmsi);
CREATE INDEX registry_entries_permit_idx ON registry_entries (permit_number);

CREATE INDEX reference_channels_geom_gist
    ON reference_channels USING gist (geometry);
CREATE INDEX reference_channels_freq_idx ON reference_channels (freq_hz);
CREATE INDEX reference_channels_group_idx ON reference_channels (channel_group);

CREATE INDEX reference_sectors_geom_gist
    ON reference_sectors USING gist (geometry);
CREATE INDEX reference_sectors_type_idx ON reference_sectors (sector_type);

CREATE INDEX pkp_gsm_r_segments_line_idx ON pkp_gsm_r_segments (line_number);

-- Auth, community, and watchdog indexes.
CREATE INDEX community_reports_location_gist
    ON community_reports USING gist (location);
CREATE INDEX community_reports_station_idx ON community_reports (station_id);
CREATE INDEX community_reports_user_idx ON community_reports (user_id);
CREATE INDEX community_reports_moderation_idx
    ON community_reports (moderation_status);

CREATE INDEX sessions_user_idx ON sessions (user_id);
CREATE INDEX sessions_expires_idx ON sessions (expires_at);

CREATE INDEX watchdogs_center_gist ON watchdogs USING gist (center_point);
CREATE INDEX watchdogs_active_idx ON watchdogs (is_active);

-- Keep updated_at current on every table that has it.
CREATE TRIGGER operators_set_updated_at
    BEFORE UPDATE ON operators
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER stations_set_updated_at
    BEFORE UPDATE ON stations
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER station_channels_set_updated_at
    BEFORE UPDATE ON station_channels
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER station_sources_set_updated_at
    BEFORE UPDATE ON station_sources
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_sites_set_updated_at
    BEFORE UPDATE ON network_sites
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER registry_entries_set_updated_at
    BEFORE UPDATE ON registry_entries
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER reference_channels_set_updated_at
    BEFORE UPDATE ON reference_channels
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER reference_sectors_set_updated_at
    BEFORE UPDATE ON reference_sectors
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER pkp_lines_set_updated_at
    BEFORE UPDATE ON pkp_lines
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER pkp_gsm_r_segments_set_updated_at
    BEFORE UPDATE ON pkp_gsm_r_segments
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER users_set_updated_at
    BEFORE UPDATE ON users
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER community_reports_set_updated_at
    BEFORE UPDATE ON community_reports
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER watchdogs_set_updated_at
    BEFORE UPDATE ON watchdogs
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
