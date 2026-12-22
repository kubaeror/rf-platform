#!/usr/bin/env bash
# Assert the per-service role grant matrix. Run as the owner role after
# scripts/bootstrap-db-roles.sh. Exits non-zero when any privilege is missing
# or over-granted.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail

: "${OWNER_DATABASE_URL:?OWNER_DATABASE_URL must be set to the owner connection string}"

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

if ! parse_database_url "$OWNER_DATABASE_URL" owner; then
  exit 1
fi
export_pg_options owner
if [[ -z "$owner_USER" || -z "$owner_PASSWORD" ]]; then
  echo "OWNER_DATABASE_URL must include a user and password" >&2
  exit 1
fi

psql_owner() {
  if command -v psql >/dev/null 2>&1; then
    psql -X "$@"
  else
    docker run --rm -i --network host \
      -e PGHOST \
      -e PGPORT \
      -e PGDATABASE \
      -e PGUSER \
      -e PGPASSWORD \
      ${PGSSLMODE:+-e PGSSLMODE} \
      ${PGCONNECT_TIMEOUT:+-e PGCONNECT_TIMEOUT} \
      ${PGSSLROOTCERT:+-e PGSSLROOTCERT} \
      ${PGSSLCERT:+-e PGSSLCERT} \
      ${PGSSLKEY:+-e PGSSLKEY} \
      postgis/postgis:18-3.7 psql -X "$@"
  fi
}

PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
PGUSER="$owner_USER" PGPASSWORD="$owner_PASSWORD" \
  psql_owner -v ON_ERROR_STOP=1 <<'SQL'
DO $$
DECLARE
    service_roles text[] := ARRAY[
        'rf_api', 'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_backup',
        'rf_maint', 'rf_bts_matcher', 'rf_worker', 'rf_network_worker'
    ];
    missing_roles text[] := ARRAY[]::text[];
    failures text[] := ARRAY[]::text[];
    relation_names text[];
    sequence_names text[];
    role_name text;
    relation_name text;
    column_name text;
    privilege_name text;
    function_name text;
    expected text[];
    all_table_privileges text[] := ARRAY[
        'SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE',
        'REFERENCES', 'TRIGGER'
    ];
    all_sequence_privileges text[] := ARRAY['USAGE', 'SELECT', 'UPDATE'];
    app_tables text[] := ARRAY[
        'stations', 'station_channels', 'station_sources', 'station_history',
        'network_sites', 'operators', 'admin_boundaries', 'ingest_runs',
        'registry_entries', 'reference_channels', 'reference_sectors',
        'pkp_lines', 'pkp_gsm_r_segments'
    ];
    history_tables text[] := ARRAY[
        'station_state_history', 'station_channel_state_history',
        'network_site_state_history', 'station_source_state_history'
    ];
    live_tables text[] := ARRAY[
        'live_repeaters', 'live_repeater_history', 'live_sondes',
        'sonde_positions', 'live_aprs', 'live_mesh_nodes',
        'mesh_node_positions', 'mesh_node_optouts', 'mesh_source_state',
        'web_sdr_receivers', 'web_sdr_checks', 'worker_heartbeats'
    ];
    live_read_tables text[] := ARRAY['worker_catalog', 'source_catalog'];
    live_insert_delete_tables text[] := ARRAY['worker_runs'];
    -- Live-worker fetch cache/budget/freshness bookkeeping. `rf_live` may
    -- read source definitions (needed by INSERT..SELECT initialization) and
    -- reserve/update budgets, cache outcomes, and freshness without DELETE.
    live_fetch_tables text[] := ARRAY[
        'fetch_budget', 'fetch_cache', 'source_freshness'
    ];
    -- Worker-runtime-owned external source tables. These are never granted to
    -- rf_live; the explicit denial check below keeps that contract visible.
    worker_runtime_tables text[] := ARRAY[
        'lorawan_gateways',
        'space_weather_observations', 'space_weather_scales',
        'space_weather_alerts', 'space_weather_grids',
        'space_weather_feed_state',
        'env_stations', 'env_current',
        'broadcast_networks', 'broadcast_multiplexes', 'broadcast_sites',
        'broadcast_transmitters', 'broadcast_transmitter_history',
        'amateur_networks', 'amateur_talkgroups', 'amateur_nodes',
        'amateur_reflectors', 'amateur_optouts',
        'external_maritime_features', 'external_bathymetry_contours',
        'external_seabed_habitats',
        'infra_atlas_probe',
        'cell_sites',
        'bts_sites', 'bts_site_members', 'bts_site_aliases',
        'geo_countries', 'network_cities', 'network_city_external_refs',
        'network_city_boundaries',
        'network_operators', 'network_facilities', 'network_ixps',
        'network_facility_operators', 'network_ixp_members',
        'network_ixp_facilities', 'network_import_runs',
        'network_landing_points', 'network_routes', 'network_route_segments',
        'network_route_landings', 'network_country_bandwidth',
        'network_performance_samples', 'network_asns', 'network_prefixes',
        'network_peering_edges', 'network_routing_observations',
        'network_outage_events', 'network_network_metrics',
        'network_ixp_traffic_samples', 'network_coverage_units',
        'network_coverage_stats', 'network_facility_energy',
        'network_facility_context', 'network_entity_snapshots',
        'network_change_events', 'network_trend_points',
        'network_watchlist', 'network_curation_rules'
    ];
    watchdog_dml_tables text[] := ARRAY[
        'watchdogs', 'alert_events', 'alert_scan_state'
    ];
    -- 0050 WebPush subscriptions: the watchdog reads and updates delivery
    -- stats or deletes stale rows, but never inserts registrations.
    watchdog_update_delete_tables text[] := ARRAY['push_subscriptions'];
    watchdog_read_tables text[] := ARRAY[
        'worker_heartbeats', 'station_history', 'station_channel_state_history',
        'live_repeater_history', 'live_repeaters', 'ingest_runs', 'stations',
        'bts_site_events', 'satellites'
    ];
    maint_dml_tables text[] := ARRAY[
        'station_history', 'station_state_history',
        'station_channel_state_history', 'network_site_state_history',
        'alert_scan_state'
    ];
    maint_truncate_tables text[] := ARRAY[
        'station_state_history', 'station_channel_state_history',
        'network_site_state_history'
    ];
    maint_read_tables text[] := ARRAY[
        'operators', 'station_history', 'network_sites'
    ];
    -- The BTS matcher reads the raw/source inputs, the admin MNC alias map,
    -- the admin match overrides, and its shared alert cursor, and writes the
    -- derived tables, the append-only site-event log, plus its own runtime
    -- bookkeeping.
    bts_matcher_read_tables text[] := ARRAY[
        'network_sites', 'cell_sites', 'operators', 'source_catalog',
        'source_freshness', 'worker_catalog', 'worker_heartbeats',
        'bts_operator_mnc_aliases', 'bts_match_overrides', 'alert_scan_state'
    ];
    bts_matcher_write_tables text[] := ARRAY[
        'worker_heartbeats', 'worker_runs', 'source_freshness'
    ];
    bts_matcher_dml_tables text[] := ARRAY[
        'bts_sites', 'bts_site_members', 'bts_site_aliases'
    ];
    -- Append-only history: INSERT and DELETE (retention) but never UPDATE.
    bts_matcher_append_tables text[] := ARRAY['bts_site_events'];
    -- rf_worker: legacy shared worker-runtime role (migration 0065).
    worker_read_tables text[] := ARRAY['source_catalog', 'worker_catalog'];
    worker_runtime_upsert_tables text[] := ARRAY[
        'fetch_budget', 'source_freshness', 'worker_heartbeats'
    ];
    worker_select_only_tables text[] := ARRAY['amateur_optouts'];
    worker_insert_tables text[] := ARRAY[
        'broadcast_transmitter_history', 'worker_runs'
    ];
    worker_insert_delete_tables text[] := ARRAY['external_site_channels'];
    worker_dml_tables text[] := ARRAY[
        'amateur_nodes', 'amateur_reflectors', 'amateur_talkgroups',
        'broadband_sites', 'callsign_directory',
        'external_airport_frequencies', 'external_airports',
        'external_bathymetry_contours', 'external_equipment_stations',
        'external_maritime_features', 'external_navaids', 'external_runways',
        'external_seabed_habitats', 'external_sites', 'numbering_plans'
    ];
    worker_dml_no_delete_tables text[] := ARRAY[
        'amateur_networks', 'broadcast_multiplexes', 'broadcast_networks',
        'broadcast_sites', 'broadcast_transmitters', 'cell_sites',
        'env_current', 'env_stations', 'external_airspaces',
        'external_equipment', 'external_operators', 'infra_atlas_probe',
        'lorawan_gateways', 'satellite_transponders', 'satellites',
        'space_weather_alerts', 'space_weather_feed_state',
        'space_weather_grids', 'space_weather_observations',
        'space_weather_scales'
    ];
    worker_sequences text[] := ARRAY[
        'amateur_nodes_id_seq', 'amateur_reflectors_id_seq',
        'amateur_talkgroups_id_seq', 'broadband_sites_id_seq',
        'broadcast_multiplexes_id_seq', 'broadcast_networks_id_seq',
        'broadcast_sites_id_seq', 'broadcast_transmitter_history_id_seq',
        'broadcast_transmitters_id_seq', 'callsign_directory_id_seq',
        'cell_sites_id_seq', 'external_bathymetry_contours_id_seq',
        'external_equipment_stations_id_seq',
        'external_seabed_habitats_id_seq', 'external_site_channels_id_seq',
        'lorawan_gateways_id_seq', 'numbering_plans_id_seq',
        'space_weather_alerts_id_seq', 'space_weather_grids_id_seq',
        'space_weather_observations_id_seq', 'space_weather_scales_id_seq',
        'worker_runs_id_seq'
    ];
    -- rf_network_worker: Wave 6/7 network worker role (migration 0065).
    network_worker_read_tables text[] := ARRAY[
        'source_catalog', 'worker_catalog', 'geo_countries', 'network_asns',
        'network_coverage_stats', 'network_coverage_units',
        'network_performance_samples', 'network_watchlist',
        'spatial_ref_sys', 'watchdogs'
    ];
    network_worker_runtime_upsert_tables text[] := ARRAY[
        'fetch_budget', 'fetch_cache', 'source_freshness', 'worker_heartbeats'
    ];
    network_worker_dml_no_delete_tables text[] := ARRAY[
        'network_cities', 'network_city_external_refs',
        'network_country_bandwidth', 'network_facilities',
        'network_facility_operators', 'network_ixp_facilities',
        'network_ixp_members', 'network_ixps', 'network_landing_points',
        'network_network_metrics', 'network_operators',
        'network_outage_events', 'network_route_segments', 'network_routes'
    ];
    network_worker_full_dml_tables text[] := ARRAY[
        'network_entity_snapshots', 'network_route_landings',
        'network_trend_points'
    ];
    network_worker_sequences text[] := ARRAY[
        'network_change_events_id_seq', 'network_cities_id_seq',
        'network_country_bandwidth_id_seq',
        'network_entity_snapshots_id_seq', 'network_facilities_id_seq',
        'network_import_runs_id_seq', 'network_ixps_id_seq',
        'network_landing_points_id_seq', 'network_network_metrics_id_seq',
        'network_operators_id_seq', 'network_outage_events_id_seq',
        'network_route_segments_id_seq', 'network_routes_id_seq',
        'network_trend_points_id_seq', 'worker_runs_id_seq'
    ];
    api_read_only_tables text[] := ARRAY[
        'bts_site_aliases', 'bts_site_events', 'backup_runs',
        'geo_countries', 'network_cities', 'network_city_external_refs',
        'network_city_boundaries',
        'network_operators', 'network_facilities', 'network_ixps',
        'network_facility_operators', 'network_ixp_members',
        'network_ixp_facilities', 'network_import_runs',
        'network_landing_points', 'network_routes', 'network_route_segments',
        'network_route_landings', 'network_country_bandwidth',
        'network_performance_samples', 'network_asns', 'network_prefixes',
        'network_peering_edges', 'network_routing_observations',
        'network_outage_events', 'network_network_metrics',
        'network_ixp_traffic_samples', 'network_coverage_units',
        'network_coverage_stats', 'network_facility_energy',
        'network_facility_context', 'network_entity_snapshots',
        'network_change_events', 'network_trend_points'
    ];
    -- 0067 worker-owned source/live tables: API reads them but has no DML.
    -- Writes remain with worker roles, owner/CLI, or API/admin-owned tables.
    api_worker_read_only_tables text[] := ARRAY[
        'amateur_networks', 'amateur_nodes', 'amateur_optouts',
        'amateur_reflectors', 'amateur_talkgroups', 'broadband_sites',
        'broadcast_multiplexes', 'broadcast_networks', 'broadcast_sites',
        'broadcast_transmitter_history', 'broadcast_transmitters',
        'callsign_directory', 'cell_sites', 'env_current', 'env_stations',
        'external_airport_frequencies', 'external_airports',
        'external_airspaces', 'external_bathymetry_contours',
        'external_equipment', 'external_equipment_stations',
        'external_maritime_features', 'external_navaids', 'external_operators',
        'external_runways', 'external_seabed_habitats',
        'external_site_channels', 'external_sites', 'infra_atlas_probe',
        'lorawan_gateways', 'numbering_plans', 'satellite_transponders',
        'satellites', 'source_freshness', 'fetch_budget', 'fetch_cache',
        'worker_heartbeats', 'worker_runs', 'space_weather_alerts',
        'space_weather_feed_state', 'space_weather_grids',
        'space_weather_observations', 'space_weather_scales',
        'bts_sites', 'bts_site_members', 'live_aprs',
        'live_repeater_history', 'live_repeaters', 'live_sondes',
        'mesh_source_state', 'sonde_positions', 'web_sdr_checks'
    ];
    -- 0068 partial API writes: catalogs only UPDATE(enabled), mesh history
    -- rows are DELETE-only, opt-outs are INSERT/UPDATE without DELETE.
    api_select_update_enabled_tables text[] := ARRAY[
        'source_catalog', 'worker_catalog'
    ];
    api_select_delete_tables text[] := ARRAY[
        'live_mesh_nodes', 'mesh_node_positions'
    ];
    api_select_insert_update_tables text[] := ARRAY['mesh_node_optouts'];
    -- 0052 append-only audit log: rf_api may SELECT and INSERT only, never
    -- UPDATE/DELETE/TRUNCATE.
    api_append_only_tables text[] := ARRAY['admin_audit_log'];
    -- 0053 request log: rf_api SELECT/INSERT/DELETE (retention pruning), never
    -- UPDATE/TRUNCATE.
    api_request_log_tables text[] := ARRAY['api_request_log'];
    -- Reference data the ingestor may read; `spatial_ref_sys` is the PostGIS
    -- SRID catalog behind the permit-coordinate transform in RADIOLINK.
    ingestor_read_tables text[] := ARRAY[
        'city_centroids', 'city_centroid_unique', 'spatial_ref_sys'
    ];
    bookkeeping_tables text[] := ARRAY[
        '_sqlx_migrations', 'spatial_ref_sys'
    ];
BEGIN
    SELECT COALESCE(array_agg(c.relname ORDER BY c.relname), ARRAY[]::text[])
    INTO relation_names
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = 'public'
      AND c.relkind IN ('r', 'p', 'v', 'f', 'm');

    SELECT COALESCE(array_agg(c.relname ORDER BY c.relname), ARRAY[]::text[])
    INTO sequence_names
    FROM pg_class c
    JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname = 'public'
      AND c.relkind = 'S';

    -- Role existence and attributes. A missing role is recorded once and the
    -- role-specific privilege loops are skipped so diagnostics stay readable.
    FOREACH role_name IN ARRAY service_roles LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            failures := failures || format('role %s is missing', role_name);
            missing_roles := missing_roles || role_name;
            CONTINUE;
        END IF;

        IF NOT (SELECT rolcanlogin FROM pg_roles WHERE rolname = role_name) THEN
            failures := failures || format('%s must have LOGIN', role_name);
        END IF;
        IF (SELECT rolsuper FROM pg_roles WHERE rolname = role_name) THEN
            failures := failures || format('%s must not be SUPERUSER', role_name);
        END IF;
        IF (SELECT rolcreatedb FROM pg_roles WHERE rolname = role_name) THEN
            failures := failures || format('%s must not have CREATEDB', role_name);
        END IF;
        IF (SELECT rolcreaterole FROM pg_roles WHERE rolname = role_name) THEN
            failures := failures || format('%s must not have CREATEROLE', role_name);
        END IF;
        IF (SELECT rolreplication FROM pg_roles WHERE rolname = role_name) THEN
            failures := failures || format('%s must not have REPLICATION', role_name);
        END IF;
        IF (SELECT rolbypassrls FROM pg_roles WHERE rolname = role_name) THEN
            failures := failures || format('%s must not have BYPASSRLS', role_name);
        END IF;

        IF NOT has_database_privilege(role_name, current_database(), 'CONNECT') THEN
            failures := failures || format(
                '%s must have CONNECT on %s', role_name, current_database()
            );
        END IF;

        IF role_name = 'rf_ingestor' THEN
            IF NOT has_database_privilege(role_name, current_database(), 'TEMP') THEN
                failures := failures || format('%s must have TEMP', role_name);
            END IF;
        ELSE
            IF has_database_privilege(role_name, current_database(), 'TEMP') THEN
                failures := failures || format('%s must not have TEMP', role_name);
            END IF;
        END IF;

        IF has_schema_privilege(role_name, 'public', 'CREATE') THEN
            failures := failures || format(
                '%s must not have CREATE on schema public', role_name
            );
        END IF;
    END LOOP;

    -- No service role may inherit privileges through a role membership.
    IF EXISTS (
        SELECT 1
        FROM pg_auth_members am
        JOIN pg_roles granted ON granted.oid = am.roleid
        JOIN pg_roles member ON member.oid = am.member
        WHERE granted.rolname = ANY (service_roles)
           OR member.rolname = ANY (service_roles)
    ) THEN
        failures := failures || 'service roles must not have role memberships'::text;
    END IF;

    -- PUBLIC must not have the default TEMP privilege on this database.
    IF EXISTS (
        SELECT 1
        FROM pg_database d,
             aclexplode(COALESCE(d.datacl, acldefault('d', d.datdba))) acl
        WHERE d.datname = current_database()
          AND acl.grantee = 0
          AND acl.privilege_type IN ('TEMPORARY', 'TEMP')
    ) THEN
        failures := failures || 'PUBLIC must not have TEMP on the database'::text;
    END IF;

    -- PUBLIC must not create objects in the public schema.
    IF EXISTS (
        SELECT 1
        FROM pg_namespace n,
             aclexplode(COALESCE(n.nspacl, acldefault('n', n.nspowner))) acl
        WHERE n.nspname = 'public'
          AND acl.grantee = 0
          AND acl.privilege_type = 'CREATE'
    ) THEN
        failures := failures || 'PUBLIC must not have CREATE on schema public'::text;
    END IF;

    -- PUBLIC must not read the bookkeeping tables directly.
    FOREACH relation_name IN ARRAY bookkeeping_tables LOOP
        IF EXISTS (
            SELECT 1
            FROM pg_class c,
                 aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
            WHERE c.oid = to_regclass(format('public.%I', relation_name))
              AND acl.grantee = 0
        ) THEN
            failures := failures || format(
                'PUBLIC must not have privileges on %s', relation_name
            );
        END IF;
    END LOOP;

    -- Trigger functions and the search wrapper must stay SECURITY INVOKER.
    -- The only permitted SECURITY DEFINER function is the narrow 0059
    -- watchdog test-alert queue helper, which pins its search_path and is
    -- asserted by check-schema.sql; PUBLIC must not execute trigger functions
    -- from a temporary-table trigger.
    IF EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public'
          AND p.prosecdef
          AND p.oid <> COALESCE(
              to_regprocedure(
                  'public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)'
              ),
              0::oid
          )
    ) THEN
        failures := failures || 'only queue_watchdog_test_alert(...) may be SECURITY DEFINER'::text;
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE p.oid = to_regprocedure(
                  'public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)'
              )
          AND n.nspname = 'public'
          AND p.prosecdef
    ) THEN
        failures := failures
            || 'missing SECURITY DEFINER function public.queue_watchdog_test_alert(...)'::text;
    END IF;

    FOREACH function_name IN ARRAY ARRAY[
        'record_station_state',
        'record_station_channel_state',
        'record_network_site_state',
        'record_station_source_state',
        'notify_alert_event'
    ] LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_proc p
            JOIN pg_namespace n ON n.oid = p.pronamespace
            WHERE n.nspname = 'public'
              AND p.proname = function_name
              AND NOT p.prosecdef
        ) THEN
            failures := failures || format(
                'trigger function %s must be SECURITY INVOKER', function_name
            );
        END IF;

        IF EXISTS (
            SELECT 1
            FROM pg_proc p
            JOIN pg_namespace n ON n.oid = p.pronamespace,
                 aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) acl
            WHERE n.nspname = 'public'
              AND p.proname = function_name
              AND acl.grantee = 0
              AND acl.privilege_type = 'EXECUTE'
        ) THEN
            failures := failures || format(
                'PUBLIC must not EXECUTE trigger function %s', function_name
            );
        END IF;
    END LOOP;

    -- 0051 alert notify trigger: the trusted alert writers (API, watchdog,
    -- and network-history worker for NETWORK_CHANGE alerts) may execute it;
    -- every other service role stays denied.
    FOREACH role_name IN ARRAY ARRAY[
        'rf_api', 'rf_watchdog', 'rf_network_worker'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        IF NOT has_function_privilege(
            role_name, 'public.notify_alert_event()', 'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must have EXECUTE on notify_alert_event()', role_name
            );
        END IF;
    END LOOP;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_backup', 'rf_maint', 'rf_bts_matcher',
        'rf_worker'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        IF has_function_privilege(
            role_name, 'public.notify_alert_event()', 'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must not have EXECUTE on notify_alert_event()', role_name
            );
        END IF;
    END LOOP;

    -- 0059 watchdog test-alert queue helper: SECURITY DEFINER and PUBLIC
    -- revoked; only rf_api may execute it, while rf_watchdog keeps its table
    -- DML and every other service role plus PUBLIC stay denied.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        IF NOT has_function_privilege(
            'rf_api',
            'public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)',
            'EXECUTE'
        ) THEN
            failures := failures
                || 'rf_api must have EXECUTE on queue_watchdog_test_alert(...)'::text;
        END IF;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_backup', 'rf_maint',
        'rf_bts_matcher', 'rf_worker', 'rf_network_worker'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        IF has_function_privilege(
            role_name,
            'public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)',
            'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must not have EXECUTE on queue_watchdog_test_alert(...)',
                role_name
            );
        END IF;
    END LOOP;

    IF EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace,
             aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) acl
        WHERE p.oid = to_regprocedure(
                  'public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)'
              )
          AND n.nspname = 'public'
          AND acl.grantee = 0
          AND acl.privilege_type = 'EXECUTE'
    ) THEN
        failures := failures
            || 'PUBLIC must not EXECUTE queue_watchdog_test_alert(...)'::text;
    END IF;

    -- rf_api: DML on every application relation, including the API-owned
    -- `bts_operator_mnc_aliases` admin map and the API-owned
    -- `bts_match_overrides` review decisions; SELECT-only bookkeeping and the
    -- matcher-owned stable cluster aliases and site-event log; SELECT/INSERT
    -- only on the append-only `admin_audit_log`.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (bookkeeping_tables)
               OR relation_name = ANY (api_read_only_tables)
               OR relation_name = ANY (api_worker_read_only_tables) THEN
                expected := ARRAY['SELECT'];
            ELSIF relation_name = ANY (api_append_only_tables) THEN
                expected := ARRAY['SELECT', 'INSERT'];
            ELSIF relation_name = ANY (api_request_log_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'DELETE'];
            ELSIF relation_name = ANY (api_select_update_enabled_tables) THEN
                -- 0068: table-level SELECT only; column-level UPDATE on
                -- enabled is asserted explicitly below.
                expected := ARRAY['SELECT'];
            ELSIF relation_name = ANY (api_select_delete_tables) THEN
                expected := ARRAY['SELECT', 'DELETE'];
            ELSIF relation_name = ANY (api_select_insert_update_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE'];
            ELSIF relation_name = 'alert_events' THEN
                -- 0054: table-level SELECT only; column-level UPDATE on
                -- read_at/dismissed_at is asserted explicitly below.
                expected := ARRAY['SELECT'];
            ELSE
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_api', format('public.%I', relation_name), privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_api must have %s on %s', privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_api', format('public.%I', relation_name), privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_api must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;

        -- 0068: the catalogs only expose the enabled toggle to the API.
        FOREACH relation_name IN ARRAY api_select_update_enabled_tables LOOP
            IF NOT has_column_privilege(
                'rf_api', format('public.%I', relation_name),
                'enabled', 'UPDATE'
            ) THEN
                failures := failures || format(
                    'rf_api must have UPDATE on %s.enabled', relation_name
                );
            END IF;
            IF EXISTS (
                SELECT 1
                FROM pg_attribute
                WHERE attrelid = to_regclass(format('public.%I', relation_name))
                  AND attnum > 0
                  AND NOT attisdropped
                  AND attname <> 'enabled'
                  AND has_column_privilege(
                      'rf_api', format('public.%I', relation_name),
                      attname, 'UPDATE'
                  )
            ) THEN
                failures := failures || format(
                    'rf_api must not have column-level UPDATE on other %s columns',
                    relation_name
                );
            END IF;
        END LOOP;
    END IF;

    -- rf_ingestor: explicit DML allow-list, INSERT-only derived history, and
    -- SELECT-only reference data. Everything else must be denied.
    IF NOT ('rf_ingestor' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (app_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = ANY (history_tables) THEN
                expected := ARRAY['INSERT'];
            ELSIF relation_name = ANY (ingestor_read_tables) THEN
                expected := ARRAY['SELECT'];
            ELSE
                expected := ARRAY[]::text[];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_ingestor', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_ingestor must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_ingestor', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_ingestor must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_live: live tables, heartbeats, worker catalog/run history, and the
    -- fetch cache/budget/freshness runtime state.
    IF NOT ('rf_live' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (live_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = ANY (live_insert_delete_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'DELETE'];
            ELSIF relation_name = ANY (live_fetch_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE'];
            ELSIF relation_name = ANY (live_read_tables) THEN
                expected := ARRAY['SELECT'];
            ELSE
                expected := ARRAY[]::text[];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_live', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_live must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_live', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_live must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_live must never write worker-runtime-owned external source tables.
    IF NOT ('rf_live' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY worker_runtime_tables LOOP
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF has_table_privilege(
                    'rf_live', format('public.%I', relation_name),
                    privilege_name
                ) THEN
                    failures := failures || format(
                        'rf_live must not have %s on %s',
                        privilege_name, relation_name
                    );
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_watchdog: owns alert state and reads its inputs.
    IF NOT ('rf_watchdog' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (watchdog_dml_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = ANY (watchdog_update_delete_tables) THEN
                expected := ARRAY['SELECT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = ANY (watchdog_read_tables) THEN
                expected := ARRAY['SELECT'];
            ELSE
                expected := ARRAY[]::text[];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_watchdog', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_watchdog must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_watchdog', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_watchdog must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_backup: SELECT-only on every public relation, plus append-only
    -- INSERT on backup_runs (migration 0057); never UPDATE/DELETE/TRUNCATE.
    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            expected := ARRAY['SELECT'];
            IF relation_name = 'backup_runs' THEN
                expected := ARRAY['SELECT', 'INSERT'];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_backup', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_backup must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_backup', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_backup must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_maint: state-history rebuild and truncation only.
    IF NOT ('rf_maint' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (maint_dml_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
                IF relation_name = ANY (maint_truncate_tables) THEN
                    expected := array_append(expected, 'TRUNCATE');
                END IF;
            ELSIF relation_name = ANY (maint_read_tables) THEN
                expected := ARRAY['SELECT'];
            ELSE
                expected := ARRAY[]::text[];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_maint', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_maint must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_maint', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_maint must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_bts_matcher: derived DML only, raw inputs SELECT-only, and no write
    -- access to network_sites/cell_sites. `spatial_ref_sys` is SELECT-only
    -- because ST_Transform/ST_ClusterDBSCAN resolve SRIDs through it; the
    -- loop asserts every other public relation is denied for this role.
    IF NOT ('rf_bts_matcher' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (bts_matcher_append_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'DELETE'];
                IF has_table_privilege(
                    'rf_bts_matcher', format('public.%I', relation_name),
                    'UPDATE'
                ) OR has_table_privilege(
                    'rf_bts_matcher', format('public.%I', relation_name),
                    'TRUNCATE'
                ) THEN
                    failures := failures || format(
                        'rf_bts_matcher must not have UPDATE or TRUNCATE on %',
                        relation_name
                    );
                END IF;
            ELSIF relation_name = ANY (bts_matcher_dml_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = ANY (bts_matcher_read_tables) THEN
                expected := ARRAY['SELECT'];
                IF relation_name = ANY (bts_matcher_write_tables) THEN
                    expected := expected || ARRAY['INSERT', 'UPDATE'];
                END IF;
            ELSIF relation_name = ANY (bts_matcher_write_tables) THEN
                expected := ARRAY['INSERT', 'UPDATE'];
            ELSIF relation_name = 'spatial_ref_sys' THEN
                -- The PostGIS SRID catalog: read-only, never DML.
                expected := ARRAY['SELECT'];
            ELSE
                expected := ARRAY[]::text[];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_bts_matcher', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_bts_matcher must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_bts_matcher', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_bts_matcher must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_worker: legacy shared worker-runtime role. It may write only its
    -- runtime bookkeeping, manual import inbox, and legacy source tables; all
    -- other relations (API, personal, regulatory, BTS, network) are denied.
    IF NOT ('rf_worker' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (worker_read_tables)
               OR relation_name = ANY (worker_select_only_tables) THEN
                expected := ARRAY['SELECT'];
            ELSIF relation_name = ANY (worker_runtime_upsert_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE'];
            ELSIF relation_name = 'fetch_cache' THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = 'manual_imports' THEN
                expected := ARRAY['SELECT', 'UPDATE'];
            ELSIF relation_name = ANY (worker_insert_tables) THEN
                expected := ARRAY['INSERT'];
            ELSIF relation_name = ANY (worker_insert_delete_tables) THEN
                expected := ARRAY['INSERT', 'DELETE'];
            ELSIF relation_name = ANY (worker_dml_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = ANY (worker_dml_no_delete_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE'];
            ELSE
                expected := ARRAY[]::text[];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_worker', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_worker must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_worker', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_worker must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- rf_network_worker: Wave 6/7 network worker role. It writes only the
    -- network tables owned by those workers, their history tables, and the
    -- append-only alert_events insert; legacy/API/personal tables are denied.
    IF NOT ('rf_network_worker' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY relation_names LOOP
            IF relation_name = ANY (network_worker_read_tables) THEN
                expected := ARRAY['SELECT'];
            ELSIF relation_name = ANY (network_worker_runtime_upsert_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE'];
            ELSIF relation_name IN ('worker_runs', 'alert_events') THEN
                expected := ARRAY['SELECT', 'INSERT'];
            ELSIF relation_name = 'network_import_runs' THEN
                expected := ARRAY['INSERT'];
            ELSIF relation_name = 'network_change_events' THEN
                expected := ARRAY['SELECT', 'INSERT', 'DELETE'];
            ELSIF relation_name = ANY (network_worker_full_dml_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
            ELSIF relation_name = ANY (network_worker_dml_no_delete_tables) THEN
                expected := ARRAY['SELECT', 'INSERT', 'UPDATE'];
            ELSE
                expected := ARRAY[]::text[];
            END IF;
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF privilege_name = ANY (expected) THEN
                    IF NOT has_table_privilege(
                        'rf_network_worker', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_network_worker must have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_table_privilege(
                        'rf_network_worker', format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            'rf_network_worker must not have %s on %s',
                            privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    -- Every service role gets USAGE and SELECT on every sequence, and no
    -- sequence UPDATE privilege. The BTS matcher, rf_worker, and
    -- rf_network_worker are the exceptions: each may use only its explicitly
    -- listed sequences (USAGE only), and has no other sequence privilege.
    FOREACH role_name IN ARRAY service_roles LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH relation_name IN ARRAY sequence_names LOOP
            IF role_name IN ('rf_worker', 'rf_network_worker') THEN
                IF (role_name = 'rf_worker'
                        AND relation_name = ANY (worker_sequences))
                   OR (role_name = 'rf_network_worker'
                        AND relation_name = ANY (network_worker_sequences)) THEN
                    FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                        IF privilege_name = 'USAGE' THEN
                            IF NOT has_sequence_privilege(
                                role_name, format('public.%I', relation_name),
                                privilege_name
                            ) THEN
                                failures := failures || format(
                                    '%s must have USAGE on sequence %s',
                                    role_name, relation_name
                                );
                            END IF;
                        ELSE
                            IF has_sequence_privilege(
                                role_name, format('public.%I', relation_name),
                                privilege_name
                            ) THEN
                                failures := failures || format(
                                    '%s must not have %s on sequence %s',
                                    role_name, privilege_name, relation_name
                                );
                            END IF;
                        END IF;
                    END LOOP;
                ELSE
                    FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                        IF has_sequence_privilege(
                            role_name, format('public.%I', relation_name),
                            privilege_name
                        ) THEN
                            failures := failures || format(
                                '%s must not have %s on sequence %s',
                                role_name, privilege_name, relation_name
                            );
                        END IF;
                    END LOOP;
                END IF;
                CONTINUE;
            END IF;
            -- 0057 backup_runs_id_seq and the 0062/0063 network bigserial
            -- sequences are rf_backup-only: USAGE/SELECT for pg_dump sequence
            -- state (and backup_runs INSERT), never UPDATE or any grant to
            -- the API or other service roles.
            IF relation_name IN (
                   'backup_runs_id_seq',
                   'network_cities_id_seq',
                   'network_city_boundaries_id_seq',
                   'network_operators_id_seq',
                   'network_facilities_id_seq',
                   'network_ixps_id_seq',
                   'network_import_runs_id_seq',
                   'network_landing_points_id_seq',
                   'network_routes_id_seq',
                   'network_route_segments_id_seq',
                   'network_country_bandwidth_id_seq',
                   'network_performance_samples_id_seq',
                   'network_asns_id_seq',
                   'network_prefixes_id_seq',
                   'network_peering_edges_id_seq',
                   'network_routing_observations_id_seq',
                   'network_outage_events_id_seq',
                   'network_network_metrics_id_seq',
                   'network_ixp_traffic_samples_id_seq',
                   'network_coverage_units_id_seq',
                   'network_coverage_stats_id_seq',
                   'network_facility_energy_id_seq',
                   'network_facility_context_id_seq',
                   'network_entity_snapshots_id_seq',
                   'network_change_events_id_seq',
                   'network_trend_points_id_seq'
               ) THEN
                IF role_name = 'rf_backup' THEN
                    FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                        IF privilege_name = ANY (ARRAY['USAGE', 'SELECT']) THEN
                            IF NOT has_sequence_privilege(
                                role_name, format('public.%I', relation_name),
                                privilege_name
                            ) THEN
                                failures := failures || format(
                                    '%s must have %s on sequence %s',
                                    role_name, privilege_name, relation_name
                                );
                            END IF;
                        ELSE
                            IF has_sequence_privilege(
                                role_name, format('public.%I', relation_name),
                                privilege_name
                            ) THEN
                                failures := failures || format(
                                    '%s must not have %s on sequence %s',
                                    role_name, privilege_name, relation_name
                                );
                            END IF;
                        END IF;
                    END LOOP;
                ELSE
                    FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                        IF has_sequence_privilege(
                            role_name, format('public.%I', relation_name),
                            privilege_name
                        ) THEN
                            failures := failures || format(
                                '%s must not have %s on sequence %s',
                                role_name, privilege_name, relation_name
                            );
                        END IF;
                    END LOOP;
                END IF;
                CONTINUE;
            END IF;
            -- 0063 API-owned user/admin sequences: rf_api has USAGE only
            -- (never SELECT or UPDATE), rf_backup keeps USAGE/SELECT for
            -- dumps, and every other runtime role is denied.
            IF relation_name IN (
                   'network_watchlist_id_seq', 'network_curation_rules_id_seq'
               ) THEN
                IF role_name = 'rf_api' THEN
                    IF NOT has_sequence_privilege(
                        role_name, format('public.%I', relation_name), 'USAGE'
                    ) THEN
                        failures := failures || format(
                            '%s must have USAGE on sequence %s',
                            role_name, relation_name
                        );
                    END IF;
                    IF has_sequence_privilege(
                        role_name, format('public.%I', relation_name), 'SELECT'
                    ) OR has_sequence_privilege(
                        role_name, format('public.%I', relation_name), 'UPDATE'
                    ) THEN
                        failures := failures || format(
                            '%s must not have SELECT or UPDATE on sequence %s',
                            role_name, relation_name
                        );
                    END IF;
                ELSIF role_name = 'rf_backup' THEN
                    FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                        IF privilege_name = ANY (ARRAY['USAGE', 'SELECT']) THEN
                            IF NOT has_sequence_privilege(
                                role_name, format('public.%I', relation_name),
                                privilege_name
                            ) THEN
                                failures := failures || format(
                                    '%s must have %s on sequence %s',
                                    role_name, privilege_name, relation_name
                                );
                            END IF;
                        ELSE
                            IF has_sequence_privilege(
                                role_name, format('public.%I', relation_name),
                                privilege_name
                            ) THEN
                                failures := failures || format(
                                    '%s must not have %s on sequence %s',
                                    role_name, privilege_name, relation_name
                                );
                            END IF;
                        END IF;
                    END LOOP;
                ELSE
                    FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                        IF has_sequence_privilege(
                            role_name, format('public.%I', relation_name),
                            privilege_name
                        ) THEN
                            failures := failures || format(
                                '%s must not have %s on sequence %s',
                                role_name, privilege_name, relation_name
                            );
                        END IF;
                    END LOOP;
                END IF;
                CONTINUE;
            END IF;
            IF relation_name IN (
                   'admin_audit_log_id_seq', 'api_request_log_id_seq'
               )
               AND role_name IN (
                   'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint'
               ) THEN
                -- 0052 admin audit log and 0053 request log sequences are
                -- API-only (apart from the generic rf_backup dump grant).
                FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                    IF has_sequence_privilege(
                        role_name, format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            '%s must not have %s on sequence %s',
                            role_name, privilege_name, relation_name
                        );
                    END IF;
                END LOOP;
                CONTINUE;
            END IF;
            IF role_name = 'rf_bts_matcher' THEN
                IF relation_name IN (
                    'bts_site_members_id_seq', 'bts_site_events_id_seq',
                    'worker_runs_id_seq'
                ) THEN
                    IF NOT has_sequence_privilege(
                        role_name, format('public.%I', relation_name), 'USAGE'
                    ) THEN
                        failures := failures || format(
                            '%s must have USAGE on sequence %s',
                            role_name, relation_name
                        );
                    END IF;
                    IF has_sequence_privilege(
                        role_name, format('public.%I', relation_name), 'SELECT'
                    ) OR has_sequence_privilege(
                        role_name, format('public.%I', relation_name), 'UPDATE'
                    ) THEN
                        failures := failures || format(
                            '%s must not have SELECT or UPDATE on sequence %s',
                            role_name, relation_name
                        );
                    END IF;
                ELSE
                    FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                        IF has_sequence_privilege(
                            role_name, format('public.%I', relation_name),
                            privilege_name
                        ) THEN
                            failures := failures || format(
                                '%s must not have %s on sequence %s',
                                role_name, privilege_name, relation_name
                            );
                        END IF;
                    END LOOP;
                END IF;
                CONTINUE;
            END IF;
            FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
                IF privilege_name = ANY (ARRAY['USAGE', 'SELECT']) THEN
                    IF NOT has_sequence_privilege(
                        role_name, format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            '%s must have %s on sequence %s',
                            role_name, privilege_name, relation_name
                        );
                    END IF;
                ELSE
                    IF has_sequence_privilege(
                        role_name, format('public.%I', relation_name),
                        privilege_name
                    ) THEN
                        failures := failures || format(
                            '%s must not have %s on sequence %s',
                            role_name, privilege_name, relation_name
                        );
                    END IF;
                END IF;
            END LOOP;
        END LOOP;
    END LOOP;

    -- 0047 adds only columns/indexes to the existing watchdogs table; the
    -- generic watchdog_dml_tables/rf_api/rf_backup loops above already pin
    -- DML to rf_api/rf_watchdog and SELECT to rf_backup, with all other roles
    -- denied. 0048 adds only columns/defaults/constraints on the same table.
    -- 0049 adds the API-owned watchdog_feed_tokens relation and 0050 adds the
    -- push_subscriptions relation with watchdog UPDATE/DELETE but no INSERT;
    -- both are pinned explicitly below.
    -- 0046: personal saved map views and user favorites are API-owned. The
    -- generic relation loops above already assert the matrix; pin the two
    -- tables explicitly so a future list edit cannot silently drop them.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY ARRAY[
            'saved_map_views', 'user_favorites'
        ] LOOP
            FOREACH privilege_name IN ARRAY ARRAY[
                'SELECT', 'INSERT', 'UPDATE', 'DELETE'
            ] LOOP
                IF NOT has_table_privilege(
                    'rf_api', format('public.%I', relation_name), privilege_name
                ) THEN
                    failures := failures || format(
                        'rf_api must have %s on %s', privilege_name, relation_name
                    );
                END IF;
            END LOOP;
            IF has_table_privilege(
                'rf_api', format('public.%I', relation_name), 'TRUNCATE'
            ) THEN
                failures := failures || format(
                    'rf_api must not have TRUNCATE on %s', relation_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY ARRAY[
            'saved_map_views', 'user_favorites'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_backup', format('public.%I', relation_name), 'SELECT'
            ) THEN
                failures := failures || format(
                    'rf_backup must have SELECT on %s', relation_name
                );
            END IF;
        END LOOP;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH relation_name IN ARRAY ARRAY[
            'saved_map_views', 'user_favorites'
        ] LOOP
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF has_table_privilege(
                    role_name, format('public.%I', relation_name), privilege_name
                ) THEN
                    failures := failures || format(
                        '%s must not have %s on %s',
                        role_name, privilege_name, relation_name
                    );
                END IF;
            END LOOP;
        END LOOP;
    END LOOP;

    -- 0050: WebPush subscriptions are API-owned with watchdog-written
    -- delivery stats. Pin the matrix explicitly: rf_api DML, rf_watchdog
    -- SELECT/UPDATE/DELETE without INSERT, rf_backup SELECT, and every other
    -- service role denied.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY[
            'SELECT', 'INSERT', 'UPDATE', 'DELETE'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_api', 'public.push_subscriptions', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must have %s on push_subscriptions', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.push_subscriptions', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on push_subscriptions',
                    privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_watchdog' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY[
            'SELECT', 'UPDATE', 'DELETE'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_watchdog', 'public.push_subscriptions', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must have %s on push_subscriptions',
                    privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_watchdog', 'public.push_subscriptions', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must not have %s on push_subscriptions',
                    privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege(
            'rf_backup', 'public.push_subscriptions', 'SELECT'
        ) THEN
            failures := failures || 'rf_backup must have SELECT on push_subscriptions';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_backup', 'public.push_subscriptions', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must not have %s on push_subscriptions',
                    privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH privilege_name IN ARRAY all_table_privileges LOOP
            IF has_table_privilege(
                role_name, 'public.push_subscriptions', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on push_subscriptions',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
    END LOOP;

    -- 0049: Atom feed tokens are API-owned. Pin the matrix explicitly so a
    -- future relation-list edit cannot silently widen access to raw-token
    -- hashes: rf_api DML, rf_backup SELECT, all other roles and PUBLIC denied.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY[
            'SELECT', 'INSERT', 'UPDATE', 'DELETE'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_api', 'public.watchdog_feed_tokens', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must have %s on watchdog_feed_tokens', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.watchdog_feed_tokens', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on watchdog_feed_tokens',
                    privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege(
            'rf_backup', 'public.watchdog_feed_tokens', 'SELECT'
        ) THEN
            failures := failures || 'rf_backup must have SELECT on watchdog_feed_tokens';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_backup', 'public.watchdog_feed_tokens', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must not have %s on watchdog_feed_tokens',
                    privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH privilege_name IN ARRAY all_table_privileges LOOP
            IF has_table_privilege(
                role_name, 'public.watchdog_feed_tokens', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on watchdog_feed_tokens',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
    END LOOP;

    -- 0052: admin_audit_log is append-only. Pin the matrix explicitly so a
    -- future relation-list edit cannot silently widen access to audit history
    -- or its sequence: rf_api SELECT/INSERT only (never UPDATE/DELETE/TRUNCATE)
    -- plus USAGE/SELECT on admin_audit_log_id_seq (never UPDATE), rf_backup
    -- SELECT on the table (and keeps the generic USAGE/SELECT dump grant on
    -- the sequence), every other service role and PUBLIC denied on table and
    -- sequence.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY['SELECT', 'INSERT'] LOOP
            IF NOT has_table_privilege(
                'rf_api', 'public.admin_audit_log', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must have %s on admin_audit_log', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.admin_audit_log', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on admin_audit_log', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
            IF privilege_name = ANY (ARRAY['USAGE', 'SELECT']) THEN
                IF NOT has_sequence_privilege(
                    'rf_api', 'public.admin_audit_log_id_seq', privilege_name
                ) THEN
                    failures := failures || format(
                        'rf_api must have %s on sequence admin_audit_log_id_seq',
                        privilege_name
                    );
                END IF;
            ELSE
                IF has_sequence_privilege(
                    'rf_api', 'public.admin_audit_log_id_seq', privilege_name
                ) THEN
                    failures := failures || format(
                        'rf_api must not have %s on sequence admin_audit_log_id_seq',
                        privilege_name
                    );
                END IF;
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege(
            'rf_backup', 'public.admin_audit_log', 'SELECT'
        ) THEN
            failures := failures || 'rf_backup must have SELECT on admin_audit_log';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_backup', 'public.admin_audit_log', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must not have %s on admin_audit_log', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY['USAGE', 'SELECT'] LOOP
            IF NOT has_sequence_privilege(
                'rf_backup', 'public.admin_audit_log_id_seq', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must have %s on sequence admin_audit_log_id_seq',
                    privilege_name
                );
            END IF;
        END LOOP;
        IF has_sequence_privilege(
            'rf_backup', 'public.admin_audit_log_id_seq', 'UPDATE'
        ) THEN
            failures := failures || 'rf_backup must not have UPDATE on sequence admin_audit_log_id_seq';
        END IF;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH privilege_name IN ARRAY all_table_privileges LOOP
            IF has_table_privilege(
                role_name, 'public.admin_audit_log', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on admin_audit_log',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
            IF has_sequence_privilege(
                role_name, 'public.admin_audit_log_id_seq', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on sequence admin_audit_log_id_seq',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
    END LOOP;

    IF EXISTS (
        SELECT 1
        FROM pg_class c,
             aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
        WHERE c.oid = to_regclass('public.admin_audit_log')
          AND acl.grantee = 0
    ) THEN
        failures := failures || 'PUBLIC must not have privileges on admin_audit_log'::text;
    END IF;
    IF EXISTS (
        SELECT 1
        FROM pg_class c,
             aclexplode(COALESCE(c.relacl, acldefault('S', c.relowner))) acl
        WHERE c.oid = to_regclass('public.admin_audit_log_id_seq')
          AND acl.grantee = 0
    ) THEN
        failures := failures
            || 'PUBLIC must not have privileges on admin_audit_log_id_seq'::text;
    END IF;

    -- 0053: api_request_log is retention-prunable operational history. Pin the
    -- matrix explicitly: rf_api SELECT/INSERT/DELETE (never UPDATE/TRUNCATE),
    -- rf_backup SELECT, every other service role denied on table and sequence,
    -- and PUBLIC denied.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY['SELECT', 'INSERT', 'DELETE'] LOOP
            IF NOT has_table_privilege(
                'rf_api', 'public.api_request_log', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must have %s on api_request_log', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'UPDATE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.api_request_log', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on api_request_log', privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege(
            'rf_backup', 'public.api_request_log', 'SELECT'
        ) THEN
            failures := failures || 'rf_backup must have SELECT on api_request_log';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_backup', 'public.api_request_log', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must not have %s on api_request_log', privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH privilege_name IN ARRAY all_table_privileges LOOP
            IF has_table_privilege(
                role_name, 'public.api_request_log', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on api_request_log',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
            IF has_sequence_privilege(
                role_name, 'public.api_request_log_id_seq', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on sequence api_request_log_id_seq',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
    END LOOP;

    IF EXISTS (
        SELECT 1
        FROM pg_class c,
             aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
        WHERE c.oid = to_regclass('public.api_request_log')
          AND acl.grantee = 0
    ) THEN
        failures := failures || 'PUBLIC must not have privileges on api_request_log'::text;
    END IF;
    IF EXISTS (
        SELECT 1
        FROM pg_class c,
             aclexplode(COALESCE(c.relacl, acldefault('S', c.relowner))) acl
        WHERE c.oid = to_regclass('public.api_request_log_id_seq')
          AND acl.grantee = 0
    ) THEN
        failures := failures
            || 'PUBLIC must not have privileges on api_request_log_id_seq'::text;
    END IF;

    -- 0054: notification center grants. alert_events is watchdog-owned:
    -- rf_api SELECT + column-level UPDATE(read_at, dismissed_at) only (no
    -- table-level UPDATE/INSERT/DELETE or UPDATE on any other column),
    -- rf_watchdog keeps its DML including INSERT, rf_backup SELECT, and every
    -- other service role/PUBLIC is denied. user_preferences is API-owned DML,
    -- rf_backup SELECT, all other service roles/PUBLIC denied.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege(
            'rf_api', 'public.alert_events', 'SELECT'
        ) THEN
            failures := failures || 'rf_api must have SELECT on alert_events';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.alert_events', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on alert_events', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH column_name IN ARRAY ARRAY['read_at', 'dismissed_at'] LOOP
            IF NOT has_column_privilege(
                'rf_api', 'public.alert_events', column_name, 'UPDATE'
            ) THEN
                failures := failures || format(
                    'rf_api must have UPDATE on alert_events.%s', column_name
                );
            END IF;
        END LOOP;
        IF EXISTS (
            SELECT 1
            FROM pg_attribute
            WHERE attrelid = to_regclass('public.alert_events')
              AND attnum > 0
              AND NOT attisdropped
              AND attname NOT IN ('read_at', 'dismissed_at')
              AND has_column_privilege(
                  'rf_api', 'public.alert_events', attname, 'UPDATE'
              )
        ) THEN
            failures := failures || 'rf_api must not have column-level UPDATE on other alert_events columns'::text;
        END IF;

        FOREACH privilege_name IN ARRAY ARRAY[
            'SELECT', 'INSERT', 'UPDATE', 'DELETE'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_api', 'public.user_preferences', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must have %s on user_preferences', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.user_preferences', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on user_preferences', privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_watchdog' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY[
            'SELECT', 'INSERT', 'UPDATE', 'DELETE'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_watchdog', 'public.alert_events', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must have %s on alert_events', privilege_name
                );
            END IF;
            IF has_table_privilege(
                'rf_watchdog', 'public.user_preferences', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must not have %s on user_preferences',
                    privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_watchdog', 'public.alert_events', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must not have %s on alert_events', privilege_name
                );
            END IF;
            IF has_table_privilege(
                'rf_watchdog', 'public.user_preferences', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must not have %s on user_preferences',
                    privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    -- 0055: satellite pass reminders. rf_watchdog reads satellites SELECT-only
    -- for TLE pass predictions and never writes or returns the TLE rows. The
    -- relation loop above also enforces this via watchdog_read_tables.
    IF NOT ('rf_watchdog' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege(
            'rf_watchdog', 'public.satellites', 'SELECT'
        ) THEN
            failures := failures || 'rf_watchdog must have SELECT on satellites';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_watchdog', 'public.satellites', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must not have %s on satellites', privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    -- 0056 global search: rf_unaccent(text) must stay SECURITY INVOKER,
    -- IMMUTABLE PARALLEL SAFE STRICT (expression-index usable), and only the
    -- API plus the two expression-index writer roles may execute it.
    -- similarity() ranks unified search results and unaccent(regdictionary,
    -- text) backs the wrapper; bootstrap converges their PUBLIC-executable
    -- extension defaults so only the roles that run those expressions keep
    -- EXECUTE and unrelated runtime roles stay denied.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_proc p
        WHERE p.oid = to_regprocedure('public.rf_unaccent(text)')
          AND p.provolatile = 'i'
          AND p.proparallel = 's'
          AND p.proisstrict
          AND NOT p.prosecdef
          AND pg_get_functiondef(p.oid) ILIKE '%public.unaccent%'
          AND pg_get_functiondef(p.oid) ILIKE '%public.unaccent''::regdictionary%'
    ) THEN
        failures := failures || 'rf_unaccent(text) must be an IMMUTABLE PARALLEL SAFE STRICT SECURITY INVOKER SQL wrapper around public.unaccent'::text;
    END IF;

    IF EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace,
             aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) acl
        WHERE n.nspname = 'public'
          AND p.proname = 'rf_unaccent'
          AND pg_get_function_identity_arguments(p.oid) = 'text'
          AND acl.grantee = 0
          AND acl.privilege_type = 'EXECUTE'
    ) THEN
        failures := failures || 'PUBLIC must not EXECUTE rf_unaccent(text)'::text;
    END IF;

    IF EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace,
             aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) acl
        WHERE n.nspname = 'public'
          AND p.oid = to_regprocedure('public.unaccent(regdictionary, text)')
          AND acl.grantee = 0
          AND acl.privilege_type = 'EXECUTE'
    ) THEN
        failures := failures || 'PUBLIC must not EXECUTE unaccent(regdictionary, text)'::text;
    END IF;

    IF EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace,
             aclexplode(COALESCE(p.proacl, acldefault('f', p.proowner))) acl
        WHERE n.nspname = 'public'
          AND p.oid = to_regprocedure('public.similarity(text, text)')
          AND acl.grantee = 0
          AND acl.privilege_type = 'EXECUTE'
    ) THEN
        failures := failures || 'PUBLIC must not EXECUTE similarity(text, text)'::text;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_api', 'rf_ingestor', 'rf_bts_matcher', 'rf_worker',
        'rf_network_worker'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        IF NOT has_function_privilege(
            role_name, 'public.rf_unaccent(text)', 'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must have EXECUTE on rf_unaccent(text)', role_name
            );
        END IF;
        IF NOT has_function_privilege(
            role_name, 'public.unaccent(regdictionary, text)', 'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must have EXECUTE on unaccent(regdictionary, text)', role_name
            );
        END IF;
    END LOOP;

    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        IF NOT has_function_privilege(
            'rf_api', 'public.similarity(text, text)', 'EXECUTE'
        ) THEN
            failures := failures || 'rf_api must have EXECUTE on similarity(text, text)'::text;
        END IF;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_backup', 'rf_maint',
        'rf_bts_matcher', 'rf_worker', 'rf_network_worker'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        IF has_function_privilege(
            role_name, 'public.similarity(text, text)', 'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must not have EXECUTE on similarity(text, text)', role_name
            );
        END IF;
    END LOOP;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_live', 'rf_watchdog', 'rf_backup', 'rf_maint'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        IF has_function_privilege(
            role_name, 'public.unaccent(regdictionary, text)', 'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must not have EXECUTE on unaccent(regdictionary, text)', role_name
            );
        END IF;
    END LOOP;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_live', 'rf_watchdog', 'rf_backup', 'rf_maint'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        IF has_function_privilege(
            role_name, 'public.rf_unaccent(text)', 'EXECUTE'
        ) THEN
            failures := failures || format(
                '%s must not have EXECUTE on rf_unaccent(text)', role_name
            );
        END IF;
    END LOOP;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        FOREACH relation_name IN ARRAY ARRAY[
            'alert_events', 'user_preferences'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_backup', format('public.%I', relation_name), 'SELECT'
            ) THEN
                failures := failures || format(
                    'rf_backup must have SELECT on %s', relation_name
                );
            END IF;
            FOREACH privilege_name IN ARRAY ARRAY[
                'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
            ] LOOP
                IF has_table_privilege(
                    'rf_backup', format('public.%I', relation_name),
                    privilege_name
                ) THEN
                    failures := failures || format(
                        'rf_backup must not have %s on %s',
                        privilege_name, relation_name
                    );
                END IF;
            END LOOP;
        END LOOP;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH relation_name IN ARRAY ARRAY[
            'alert_events', 'user_preferences'
        ] LOOP
            FOREACH privilege_name IN ARRAY all_table_privileges LOOP
                IF has_table_privilege(
                    role_name, format('public.%I', relation_name), privilege_name
                ) THEN
                    failures := failures || format(
                        '%s must not have %s on %s',
                        role_name, privilege_name, relation_name
                    );
                END IF;
            END LOOP;
        END LOOP;
    END LOOP;

    FOREACH relation_name IN ARRAY ARRAY[
        'alert_events', 'user_preferences'
    ] LOOP
        IF EXISTS (
            SELECT 1
            FROM pg_class c,
                 aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
            WHERE c.oid = to_regclass(format('public.%I', relation_name))
              AND acl.grantee = 0
        ) THEN
            failures := failures || format(
                'PUBLIC must not have privileges on %s', relation_name
            );
        END IF;
    END LOOP;

    -- 0057: backup_runs is append-only backup status history. Pin the matrix
    -- explicitly so a future list edit cannot silently widen access: rf_api
    -- SELECT only (and no sequence privilege); rf_backup SELECT/INSERT only
    -- (never UPDATE/DELETE/TRUNCATE, no REFERENCES/TRIGGER) plus USAGE/SELECT
    -- on backup_runs_id_seq (never UPDATE); every other service role and
    -- PUBLIC denied on table and sequence.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege('rf_api', 'public.backup_runs', 'SELECT') THEN
            failures := failures || 'rf_api must have SELECT on backup_runs';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.backup_runs', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on backup_runs', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
            IF has_sequence_privilege(
                'rf_api', 'public.backup_runs_id_seq', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on sequence backup_runs_id_seq',
                    privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY['SELECT', 'INSERT'] LOOP
            IF NOT has_table_privilege(
                'rf_backup', 'public.backup_runs', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must have %s on backup_runs', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_backup', 'public.backup_runs', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must not have %s on backup_runs', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY['USAGE', 'SELECT'] LOOP
            IF NOT has_sequence_privilege(
                'rf_backup', 'public.backup_runs_id_seq', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must have %s on sequence backup_runs_id_seq',
                    privilege_name
                );
            END IF;
        END LOOP;
        IF has_sequence_privilege(
            'rf_backup', 'public.backup_runs_id_seq', 'UPDATE'
        ) THEN
            failures := failures
                || 'rf_backup must not have UPDATE on sequence backup_runs_id_seq';
        END IF;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH privilege_name IN ARRAY all_table_privileges LOOP
            IF has_table_privilege(
                role_name, 'public.backup_runs', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on backup_runs',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY all_sequence_privileges LOOP
            IF has_sequence_privilege(
                role_name, 'public.backup_runs_id_seq', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on sequence backup_runs_id_seq',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
    END LOOP;

    IF EXISTS (
        SELECT 1
        FROM pg_class c,
             aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
        WHERE c.oid = to_regclass('public.backup_runs')
          AND acl.grantee = 0
    ) THEN
        failures := failures || 'PUBLIC must not have privileges on backup_runs'::text;
    END IF;
    IF EXISTS (
        SELECT 1
        FROM pg_class c,
             aclexplode(COALESCE(c.relacl, acldefault('S', c.relowner))) acl
        WHERE c.oid = to_regclass('public.backup_runs_id_seq')
          AND acl.grantee = 0
    ) THEN
        failures := failures
            || 'PUBLIC must not have privileges on backup_runs_id_seq'::text;
    END IF;

    -- 0058: feature_flags is API-owned operational state. rf_api has
    -- SELECT/INSERT/UPDATE/DELETE (never TRUNCATE/REFERENCES/TRIGGER),
    -- rf_backup SELECT only, and every other service role and PUBLIC is
    -- explicitly denied on the table.
    IF NOT ('rf_api' = ANY (missing_roles)) THEN
        FOREACH privilege_name IN ARRAY ARRAY[
            'SELECT', 'INSERT', 'UPDATE', 'DELETE'
        ] LOOP
            IF NOT has_table_privilege(
                'rf_api', 'public.feature_flags', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must have %s on feature_flags', privilege_name
                );
            END IF;
        END LOOP;
        FOREACH privilege_name IN ARRAY ARRAY[
            'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_api', 'public.feature_flags', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_api must not have %s on feature_flags', privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    IF NOT ('rf_backup' = ANY (missing_roles)) THEN
        IF NOT has_table_privilege(
            'rf_backup', 'public.feature_flags', 'SELECT'
        ) THEN
            failures := failures || 'rf_backup must have SELECT on feature_flags';
        END IF;
        FOREACH privilege_name IN ARRAY ARRAY[
            'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'
        ] LOOP
            IF has_table_privilege(
                'rf_backup', 'public.feature_flags', privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must not have %s on feature_flags', privilege_name
                );
            END IF;
        END LOOP;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        CONTINUE WHEN role_name = ANY (missing_roles);
        FOREACH privilege_name IN ARRAY all_table_privileges LOOP
            IF has_table_privilege(
                role_name, 'public.feature_flags', privilege_name
            ) THEN
                failures := failures || format(
                    '%s must not have %s on feature_flags',
                    role_name, privilege_name
                );
            END IF;
        END LOOP;
    END LOOP;

    IF EXISTS (
        SELECT 1
        FROM pg_class c,
             aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
        WHERE c.oid = to_regclass('public.feature_flags')
          AND acl.grantee = 0
    ) THEN
        failures := failures || 'PUBLIC must not have privileges on feature_flags'::text;
    END IF;

    -- 0063 Wave 7 network tables: PUBLIC must have no privileges on any of
    -- the 22 new tables (all are owner/CLI-written; rf_api/rf_backup keep
    -- SELECT only, except API-owned network_watchlist/network_curation_rules).
    FOREACH relation_name IN ARRAY ARRAY[
        'network_landing_points', 'network_routes', 'network_route_segments',
        'network_route_landings', 'network_country_bandwidth',
        'network_performance_samples', 'network_asns', 'network_prefixes',
        'network_peering_edges', 'network_routing_observations',
        'network_outage_events', 'network_network_metrics',
        'network_ixp_traffic_samples', 'network_coverage_units',
        'network_coverage_stats', 'network_facility_energy',
        'network_facility_context', 'network_entity_snapshots',
        'network_change_events', 'network_trend_points',
        'network_watchlist', 'network_curation_rules'
    ] LOOP
        IF to_regclass(format('public.%I', relation_name)) IS NULL THEN
            failures := failures || format(
                'missing Wave 7 network table %s', relation_name
            );
            CONTINUE;
        END IF;
        IF EXISTS (
            SELECT 1
            FROM pg_class c,
                 aclexplode(COALESCE(c.relacl, acldefault('r', c.relowner))) acl
            WHERE c.oid = to_regclass(format('public.%I', relation_name))
              AND acl.grantee = 0
        ) THEN
            failures := failures || format(
                'PUBLIC must not have privileges on %s', relation_name
            );
        END IF;
    END LOOP;

    -- 0061/0062/0063 network reference/audit bigserial sequences. Pin
    -- existence, PUBLIC denial, and the exact matrix: rf_backup has only
    -- USAGE/SELECT (generic sequence loop above asserts never UPDATE); rf_api
    -- has USAGE only on the two API-owned 0063 sequences and no sequence
    -- privilege on the remaining sequences; every other runtime role has no
    -- sequence privilege.
    FOREACH relation_name IN ARRAY ARRAY[
        'network_cities_id_seq',
        'network_city_boundaries_id_seq',
        'network_operators_id_seq',
        'network_facilities_id_seq',
        'network_ixps_id_seq',
        'network_import_runs_id_seq',
        'network_landing_points_id_seq',
        'network_routes_id_seq',
        'network_route_segments_id_seq',
        'network_country_bandwidth_id_seq',
        'network_performance_samples_id_seq',
        'network_asns_id_seq',
        'network_prefixes_id_seq',
        'network_peering_edges_id_seq',
        'network_routing_observations_id_seq',
        'network_outage_events_id_seq',
        'network_network_metrics_id_seq',
        'network_ixp_traffic_samples_id_seq',
        'network_coverage_units_id_seq',
        'network_coverage_stats_id_seq',
        'network_facility_energy_id_seq',
        'network_facility_context_id_seq',
        'network_entity_snapshots_id_seq',
        'network_change_events_id_seq',
        'network_trend_points_id_seq',
        'network_watchlist_id_seq',
        'network_curation_rules_id_seq'
    ] LOOP
        IF to_regclass(format('public.%I', relation_name)) IS NULL THEN
            failures := failures || format(
                'missing network bigserial sequence %s', relation_name
            );
            CONTINUE;
        END IF;
        IF EXISTS (
            SELECT 1
            FROM pg_class c,
                 aclexplode(COALESCE(c.relacl, acldefault('S', c.relowner))) acl
            WHERE c.oid = to_regclass(format('public.%I', relation_name))
              AND acl.grantee = 0
        ) THEN
            failures := failures || format(
                'PUBLIC must not have privileges on sequence %s', relation_name
            );
        END IF;
    END LOOP;

    IF array_length(failures, 1) IS NOT NULL THEN
        RAISE EXCEPTION 'database role checks failed: %',
            array_to_string(failures, '; ');
    END IF;
END
$$;
SQL

echo "database role checks passed"
