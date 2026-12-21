-- Least-privilege database roles for the shared `worker-runtime` fleet.
--
-- `rf_worker` is the login role for the legacy open-data worker apps
-- (RepeaterBook, RadioID, UKE, amateur, aviation, satellite, maritime, space
-- weather, environment, OpenCelliD, etc.). It may read the catalogs, write its
-- own heartbeats/runs/freshness and fetch bookkeeping, update the RepeaterBook
-- manual inbox, and DML only the legacy worker-owned tables. It has no access
-- to API, personal, regulatory, BTS or network-backbone relations.
--
-- `rf_network_worker` is the login role for the Wave 6/7 network workers
-- (GeoNames, PeeringDB, OSM routes, EMODnet HA cables, World Bank, Cloudflare
-- Radar and network-history-snapshot). It reads catalogs/reference tables,
-- writes its fetch/heartbeat/runtime bookkeeping, writes only the network
-- tables those workers own, and may append `NETWORK_CHANGE` rows to
-- `alert_events`. It has no access to legacy source tables or API data.
--
-- Both roles are created NOLOGIN here so fresh databases and `#[sqlx::test]`
-- databases have the same role identities and grant matrix as a bootstrapped
-- database. `scripts/bootstrap-db-roles.sh` converges LOGIN and passwords
-- (never committed here) and re-applies the same matrix. `check-db-roles.sh`
-- pins both copies so drift fails CI.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 65 in the same change.

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_worker') THEN
        CREATE ROLE rf_worker
            NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
            NOREPLICATION NOBYPASSRLS;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_network_worker') THEN
        CREATE ROLE rf_network_worker
            NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
            NOREPLICATION NOBYPASSRLS;
    END IF;
EXCEPTION
    WHEN duplicate_object OR unique_violation THEN
        NULL;
END
$$;

-- Converge from a clean slate on every database that applies this migration.
DO $$
DECLARE
    role_name text;
    relation_name text;
    sequence_name text;
BEGIN
    FOREACH role_name IN ARRAY ARRAY['rf_worker', 'rf_network_worker'] LOOP
        EXECUTE format('REVOKE ALL ON DATABASE %I FROM %I', current_database(), role_name);
        EXECUTE format('GRANT CONNECT ON DATABASE %I TO %I', current_database(), role_name);
        EXECUTE format('REVOKE ALL ON SCHEMA public FROM %I', role_name);
        EXECUTE format('GRANT USAGE ON SCHEMA public TO %I', role_name);
        FOR relation_name IN
            SELECT c.relname
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'public'
              AND c.relkind IN ('r', 'p', 'v', 'f', 'm')
        LOOP
            EXECUTE format('REVOKE ALL ON TABLE public.%I FROM %I', relation_name, role_name);
        END LOOP;
        FOR sequence_name IN
            SELECT c.relname
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'public'
              AND c.relkind = 'S'
        LOOP
            EXECUTE format('REVOKE ALL ON SEQUENCE public.%I FROM %I', sequence_name, role_name);
        END LOOP;
        EXECUTE format(
            'REVOKE ALL ON FUNCTION public.rf_unaccent(text) FROM %I', role_name
        );
        EXECUTE format(
            'REVOKE ALL ON FUNCTION public.unaccent(regdictionary, text) FROM %I',
            role_name
        );
        EXECUTE format(
            'REVOKE ALL ON FUNCTION public.similarity(text, text) FROM %I', role_name
        );
        EXECUTE format(
            'REVOKE ALL ON FUNCTION public.notify_alert_event() FROM %I', role_name
        );
        EXECUTE format(
            'REVOKE ALL ON FUNCTION public.queue_watchdog_test_alert('
            'uuid, uuid, text, text, text, text) FROM %I',
            role_name
        );
    END LOOP;
END
$$;

-- PostGIS installs its informational catalog views with PUBLIC SELECT. The
-- bootstrap revokes that; mirror it here so fresh migration-only databases
-- have the same no-access state for the worker roles.
REVOKE ALL ON TABLE geography_columns, geometry_columns FROM PUBLIC;

-- rf_worker: shared runtime bookkeeping, manual RepeaterBook inbox, and only
-- legacy worker-owned source tables.
GRANT SELECT ON TABLE source_catalog, worker_catalog TO rf_worker;
GRANT SELECT, INSERT, UPDATE ON TABLE
    fetch_budget,
    source_freshness,
    worker_heartbeats
TO rf_worker;
-- `http_cache::invalidate_request` and the UKE broadcast listing cleanup
-- delete stale `fetch_cache` keys.
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE fetch_cache TO rf_worker;
GRANT SELECT, UPDATE ON TABLE manual_imports TO rf_worker;
GRANT INSERT ON TABLE worker_runs TO rf_worker;

GRANT SELECT ON TABLE amateur_optouts TO rf_worker;
GRANT INSERT, DELETE ON TABLE external_site_channels TO rf_worker;
GRANT INSERT ON TABLE broadcast_transmitter_history TO rf_worker;

GRANT SELECT, INSERT, UPDATE ON TABLE
    amateur_networks,
    broadcast_multiplexes,
    broadcast_networks,
    broadcast_sites,
    broadcast_transmitters,
    cell_sites,
    env_current,
    env_stations,
    external_airspaces,
    external_equipment,
    external_operators,
    infra_atlas_probe,
    lorawan_gateways,
    satellite_transponders,
    satellites,
    space_weather_alerts,
    space_weather_feed_state,
    space_weather_grids,
    space_weather_observations,
    space_weather_scales
TO rf_worker;

GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    amateur_nodes,
    amateur_reflectors,
    amateur_talkgroups,
    broadband_sites,
    callsign_directory,
    external_airport_frequencies,
    external_airports,
    external_bathymetry_contours,
    external_equipment_stations,
    external_maritime_features,
    external_navaids,
    external_runways,
    external_seabed_habitats,
    external_sites,
    numbering_plans
TO rf_worker;

GRANT USAGE ON SEQUENCE
    amateur_nodes_id_seq,
    amateur_reflectors_id_seq,
    amateur_talkgroups_id_seq,
    broadband_sites_id_seq,
    broadcast_multiplexes_id_seq,
    broadcast_networks_id_seq,
    broadcast_sites_id_seq,
    broadcast_transmitter_history_id_seq,
    broadcast_transmitters_id_seq,
    callsign_directory_id_seq,
    cell_sites_id_seq,
    external_bathymetry_contours_id_seq,
    external_equipment_stations_id_seq,
    external_seabed_habitats_id_seq,
    external_site_channels_id_seq,
    lorawan_gateways_id_seq,
    numbering_plans_id_seq,
    space_weather_alerts_id_seq,
    space_weather_grids_id_seq,
    space_weather_observations_id_seq,
    space_weather_scales_id_seq,
    worker_runs_id_seq
TO rf_worker;

-- Expression-indexed legacy tables call rf_unaccent() on insert/update.
GRANT EXECUTE ON FUNCTION public.rf_unaccent(text) TO rf_worker;
GRANT EXECUTE ON FUNCTION public.unaccent(regdictionary, text) TO rf_worker;

-- rf_network_worker: shared runtime bookkeeping plus only the network tables
-- written by the Wave 6/7 workers and the history snapshot.
GRANT SELECT ON TABLE source_catalog, worker_catalog TO rf_network_worker;
GRANT SELECT, INSERT, UPDATE ON TABLE
    fetch_budget,
    fetch_cache,
    source_freshness,
    worker_heartbeats
TO rf_network_worker;
GRANT SELECT, INSERT ON TABLE worker_runs TO rf_network_worker;
GRANT SELECT ON TABLE
    geo_countries,
    network_asns,
    network_coverage_stats,
    network_coverage_units,
    network_performance_samples,
    network_watchlist,
    watchdogs
TO rf_network_worker;
GRANT SELECT, INSERT ON TABLE alert_events TO rf_network_worker;
GRANT INSERT ON TABLE network_import_runs TO rf_network_worker;

GRANT SELECT, INSERT, UPDATE ON TABLE
    network_cities,
    network_city_external_refs,
    network_country_bandwidth,
    network_facilities,
    network_facility_operators,
    network_ixp_facilities,
    network_ixp_members,
    network_ixps,
    network_landing_points,
    network_network_metrics,
    network_operators,
    network_outage_events,
    network_route_segments,
    network_routes
TO rf_network_worker;

GRANT SELECT, INSERT, DELETE ON TABLE network_change_events TO rf_network_worker;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    network_entity_snapshots,
    network_route_landings,
    network_trend_points
TO rf_network_worker;

GRANT USAGE ON SEQUENCE
    network_change_events_id_seq,
    network_cities_id_seq,
    network_country_bandwidth_id_seq,
    network_entity_snapshots_id_seq,
    network_facilities_id_seq,
    network_import_runs_id_seq,
    network_ixps_id_seq,
    network_landing_points_id_seq,
    network_network_metrics_id_seq,
    network_operators_id_seq,
    network_outage_events_id_seq,
    network_route_segments_id_seq,
    network_routes_id_seq,
    network_trend_points_id_seq,
    worker_runs_id_seq
TO rf_network_worker;

-- GeoNames/PeeringDB/OSM/EMODnet normalize names with rf_unaccent(); the
-- history worker appends alert_events and therefore executes the notify
-- trigger. No SIMILARITY ranking or test-alert helper is needed by workers.
GRANT EXECUTE ON FUNCTION public.rf_unaccent(text) TO rf_network_worker;
GRANT EXECUTE ON FUNCTION public.unaccent(regdictionary, text) TO rf_network_worker;
GRANT EXECUTE ON FUNCTION public.notify_alert_event() TO rf_network_worker;
