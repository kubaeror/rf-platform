#!/usr/bin/env bash
# Create or converge the per-service PostGIS roles and their least-privilege
# grants. Run this as the owner/migration role after every migration job.
#
# Secrets are read from the environment: role passwords are passed to psql with
# \getenv, and the owner connection uses scoped PG* variables. No connection
# string or password is placed in psql or docker arguments. The whole script
# runs in one transaction: a failed grant rolls every change back.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

: "${OWNER_DATABASE_URL:?OWNER_DATABASE_URL must be set to the owner/migration connection string}"
: "${RF_API_PASSWORD:?RF_API_PASSWORD must be set}"
: "${RF_INGESTOR_PASSWORD:?RF_INGESTOR_PASSWORD must be set}"
: "${RF_LIVE_PASSWORD:?RF_LIVE_PASSWORD must be set}"
: "${RF_WATCHDOG_PASSWORD:?RF_WATCHDOG_PASSWORD must be set}"
: "${RF_BACKUP_PASSWORD:?RF_BACKUP_PASSWORD must be set}"
: "${RF_MAINT_PASSWORD:?RF_MAINT_PASSWORD must be set}"
: "${RF_BTS_MATCHER_PASSWORD:?RF_BTS_MATCHER_PASSWORD must be set}"
: "${RF_WORKER_PASSWORD:?RF_WORKER_PASSWORD must be set}"
: "${RF_NETWORK_WORKER_PASSWORD:?RF_NETWORK_WORKER_PASSWORD must be set}"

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

# Make the psql child inherit the role passwords even when the caller set them
# as unexported shell variables. Exporting is not visible in argv.
export RF_API_PASSWORD RF_INGESTOR_PASSWORD RF_LIVE_PASSWORD
export RF_WATCHDOG_PASSWORD RF_BACKUP_PASSWORD RF_MAINT_PASSWORD
export RF_BTS_MATCHER_PASSWORD RF_WORKER_PASSWORD RF_NETWORK_WORKER_PASSWORD

# The owner connection is supplied through PG* environment variables, not as a
# URL argument. The throwaway PostGIS client receives the same variable names,
# never their values on the command line.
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
      -e RF_API_PASSWORD \
      -e RF_INGESTOR_PASSWORD \
      -e RF_LIVE_PASSWORD \
      -e RF_WATCHDOG_PASSWORD \
      -e RF_BACKUP_PASSWORD \
      -e RF_MAINT_PASSWORD \
      -e RF_BTS_MATCHER_PASSWORD \
      -e RF_WORKER_PASSWORD \
      -e RF_NETWORK_WORKER_PASSWORD \
      postgis/postgis:18-3.7 psql -X "$@"
  fi
}

# `-1` wraps everything in a single transaction; ON_ERROR_STOP makes the first
# error roll it back and exit non-zero.
PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
PGUSER="$owner_USER" PGPASSWORD="$owner_PASSWORD" \
  psql_owner -1 -v ON_ERROR_STOP=1 <<'SQL'
\getenv api_password RF_API_PASSWORD
\getenv ingestor_password RF_INGESTOR_PASSWORD
\getenv live_password RF_LIVE_PASSWORD
\getenv watchdog_password RF_WATCHDOG_PASSWORD
\getenv backup_password RF_BACKUP_PASSWORD
\getenv maint_password RF_MAINT_PASSWORD
\getenv bts_matcher_password RF_BTS_MATCHER_PASSWORD
\getenv worker_password RF_WORKER_PASSWORD
\getenv network_worker_password RF_NETWORK_WORKER_PASSWORD

-- Roles are cluster-wide, so create each one once and always converge its
-- attributes and password. \gexec turns the generated CREATE ROLE rows into
-- statements.
SELECT format('CREATE ROLE %I LOGIN', 'rf_api')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') \gexec
ALTER ROLE rf_api LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'api_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_ingestor')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_ingestor') \gexec
ALTER ROLE rf_ingestor LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'ingestor_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_live')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_live') \gexec
ALTER ROLE rf_live LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'live_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_watchdog')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_watchdog') \gexec
ALTER ROLE rf_watchdog LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'watchdog_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_backup')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') \gexec
ALTER ROLE rf_backup LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'backup_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_maint')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_maint') \gexec
ALTER ROLE rf_maint LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'maint_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_bts_matcher')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_bts_matcher') \gexec
ALTER ROLE rf_bts_matcher LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'bts_matcher_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_worker')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_worker') \gexec
ALTER ROLE rf_worker LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'worker_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_network_worker')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_network_worker') \gexec
ALTER ROLE rf_network_worker LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'network_worker_password';

-- A service role must not inherit privileges from any other role. Revoke every
-- membership in both directions, including an owner membership that would
-- otherwise bypass the whole matrix.
SELECT format('REVOKE %I FROM %I', granted.rolname, member.rolname)
FROM pg_auth_members am
JOIN pg_roles granted ON granted.oid = am.roleid
JOIN pg_roles member ON member.oid = am.member
WHERE granted.rolname IN (
        'rf_api', 'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_backup',
        'rf_maint', 'rf_bts_matcher', 'rf_worker', 'rf_network_worker'
      )
   OR member.rolname IN (
        'rf_api', 'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_backup',
        'rf_maint', 'rf_bts_matcher', 'rf_worker', 'rf_network_worker'
      )
\gexec

-- Resolve the database name instead of hard-coding it. :"db_name" becomes a
-- quoted identifier, so names with spaces or mixed case work.
SELECT current_database() AS db_name \gset

-- Converge from a clean slate on every run. This also removes privileges an
-- earlier manual grant may have left behind.
REVOKE ALL ON DATABASE :"db_name" FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint,
    rf_bts_matcher, rf_worker, rf_network_worker;
REVOKE ALL ON SCHEMA public FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint,
    rf_bts_matcher, rf_worker, rf_network_worker;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint,
    rf_bts_matcher, rf_worker, rf_network_worker;

-- Table and materialized-view privileges need a relation-by-relation revoke:
-- ON ALL TABLES does not cover materialized views on every supported version.
SELECT format(
    'REVOKE ALL ON TABLE public.%I FROM rf_api, rf_ingestor, rf_live, '
    'rf_watchdog, rf_backup, rf_maint, rf_bts_matcher, rf_worker, '
    'rf_network_worker',
    c.relname
)
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = 'public'
  AND c.relkind IN ('r', 'p', 'v', 'f', 'm')
\gexec

GRANT CONNECT ON DATABASE :"db_name" TO
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint,
    rf_bts_matcher, rf_worker, rf_network_worker;
GRANT USAGE ON SCHEMA public TO
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint,
    rf_bts_matcher, rf_worker, rf_network_worker;

-- No service role may create schema objects, and PUBLIC must not either.
REVOKE CREATE ON SCHEMA public FROM PUBLIC;

-- Only the ingestor creates the temporary dedupe tables it uses during a run.
-- Revoke the default PUBLIC TEMP privilege so no other role can use a
-- temporary-table trigger as an escalation path.
REVOKE TEMP ON DATABASE :"db_name" FROM PUBLIC;
GRANT TEMP ON DATABASE :"db_name" TO rf_ingestor;

-- rf_api: full DML on every application relation, read-only on the migration
-- bookkeeping and the PostGIS spatial reference table. The relation loop
-- includes materialized views and worker-runtime-owned external tables such as
-- `lorawan_gateways`, the `space_weather_*` tables, `env_stations`/
-- `env_current`, and the `broadcast_*` tables; those tables are deliberately
-- absent from the rf_live grant list below.
SELECT format(
    'GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.%I TO rf_api',
    c.relname
)
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = 'public'
  AND c.relkind IN ('r', 'p', 'v', 'f', 'm')
  AND c.relname NOT IN ('_sqlx_migrations', 'spatial_ref_sys')
\gexec
SELECT format('GRANT SELECT ON TABLE public.%I TO rf_api', c.relname)
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = 'public'
  AND c.relkind IN ('r', 'p', 'v', 'f', 'm')
  AND c.relname IN ('_sqlx_migrations', 'spatial_ref_sys')
\gexec
REVOKE ALL ON TABLE _sqlx_migrations, spatial_ref_sys FROM PUBLIC;
REVOKE INSERT, UPDATE, DELETE, TRUNCATE
    ON TABLE _sqlx_migrations, spatial_ref_sys FROM rf_api;
GRANT SELECT ON TABLE _sqlx_migrations, spatial_ref_sys TO rf_api;
-- D05 stable cluster aliases are matcher-owned. The API resolves them on
-- detail reads only and never writes them; keep the table SELECT-only for
-- rf_api even though the generic loop above grants DML on application tables.
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE bts_site_aliases FROM rf_api;
GRANT SELECT ON TABLE bts_site_aliases TO rf_api;
-- 0044 BTS site events are matcher-owned history. The API reads the change
-- stream but never inserts or prunes it; keep it SELECT-only for rf_api even
-- though the generic loop above grants DML on application tables.
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE bts_site_events FROM rf_api;
GRANT SELECT ON TABLE bts_site_events TO rf_api;
-- 0061 Europe-wide geography reference tables (countries, cities, source
-- mappings, boundaries) are owner/CLI-written. The generic rf_api DML loop
-- above is narrowed to SELECT only; rf_backup gets SELECT; every other
-- service role and PUBLIC are explicitly denied.
REVOKE ALL ON TABLE
    geo_countries,
    network_cities,
    network_city_external_refs,
    network_city_boundaries
FROM PUBLIC;
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE
    geo_countries,
    network_cities,
    network_city_external_refs,
    network_city_boundaries
FROM rf_api;
GRANT SELECT ON TABLE
    geo_countries,
    network_cities,
    network_city_external_refs,
    network_city_boundaries
TO rf_api;
GRANT SELECT ON TABLE
    geo_countries,
    network_cities,
    network_city_external_refs,
    network_city_boundaries
TO rf_backup;
REVOKE ALL ON TABLE
    geo_countries,
    network_cities,
    network_city_external_refs,
    network_city_boundaries
FROM rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0062 network operators, facilities, IXPs, presence relations, and import
-- audit runs are owner/CLI-written read-only reference tables. The generic
-- rf_api DML loop above is narrowed to SELECT only; rf_backup gets SELECT;
-- every other service role and PUBLIC are explicitly denied.
REVOKE ALL ON TABLE
    network_operators,
    network_facilities,
    network_ixps,
    network_facility_operators,
    network_ixp_members,
    network_ixp_facilities,
    network_import_runs
FROM PUBLIC;
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE
    network_operators,
    network_facilities,
    network_ixps,
    network_facility_operators,
    network_ixp_members,
    network_ixp_facilities,
    network_import_runs
FROM rf_api;
GRANT SELECT ON TABLE
    network_operators,
    network_facilities,
    network_ixps,
    network_facility_operators,
    network_ixp_members,
    network_ixp_facilities,
    network_import_runs
TO rf_api;
GRANT SELECT ON TABLE
    network_operators,
    network_facilities,
    network_ixps,
    network_facility_operators,
    network_ixp_members,
    network_ixp_facilities,
    network_import_runs
TO rf_backup;
REVOKE ALL ON TABLE
    network_operators,
    network_facilities,
    network_ixps,
    network_facility_operators,
    network_ixp_members,
    network_ixp_facilities,
    network_import_runs
FROM rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0063 consolidated network backbone tables: all 22 tables are owner/CLI
-- written read-only reference/audit tables with rf_api + rf_backup SELECT,
-- except the API-owned network_watchlist and network_curation_rules which
-- keep rf_api DML for the user watchlist and admin curation routes. PUBLIC and
-- every other service role are explicitly denied.
REVOKE ALL ON TABLE
    network_landing_points,
    network_routes,
    network_route_segments,
    network_route_landings,
    network_country_bandwidth,
    network_performance_samples,
    network_asns,
    network_prefixes,
    network_peering_edges,
    network_routing_observations,
    network_outage_events,
    network_network_metrics,
    network_ixp_traffic_samples,
    network_coverage_units,
    network_coverage_stats,
    network_facility_energy,
    network_facility_context,
    network_entity_snapshots,
    network_change_events,
    network_trend_points,
    network_watchlist,
    network_curation_rules
FROM PUBLIC;
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE
    network_landing_points,
    network_routes,
    network_route_segments,
    network_route_landings,
    network_country_bandwidth,
    network_performance_samples,
    network_asns,
    network_prefixes,
    network_peering_edges,
    network_routing_observations,
    network_outage_events,
    network_network_metrics,
    network_ixp_traffic_samples,
    network_coverage_units,
    network_coverage_stats,
    network_facility_energy,
    network_facility_context,
    network_entity_snapshots,
    network_change_events,
    network_trend_points,
    network_watchlist,
    network_curation_rules
FROM rf_api;
GRANT SELECT ON TABLE
    network_landing_points,
    network_routes,
    network_route_segments,
    network_route_landings,
    network_country_bandwidth,
    network_performance_samples,
    network_asns,
    network_prefixes,
    network_peering_edges,
    network_routing_observations,
    network_outage_events,
    network_network_metrics,
    network_ixp_traffic_samples,
    network_coverage_units,
    network_coverage_stats,
    network_facility_energy,
    network_facility_context,
    network_entity_snapshots,
    network_change_events,
    network_trend_points,
    network_watchlist,
    network_curation_rules
TO rf_api;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    network_watchlist,
    network_curation_rules
TO rf_api;
GRANT SELECT ON TABLE
    network_landing_points,
    network_routes,
    network_route_segments,
    network_route_landings,
    network_country_bandwidth,
    network_performance_samples,
    network_asns,
    network_prefixes,
    network_peering_edges,
    network_routing_observations,
    network_outage_events,
    network_network_metrics,
    network_ixp_traffic_samples,
    network_coverage_units,
    network_coverage_stats,
    network_facility_energy,
    network_facility_context,
    network_entity_snapshots,
    network_change_events,
    network_trend_points,
    network_watchlist,
    network_curation_rules
TO rf_backup;
REVOKE ALL ON TABLE
    network_landing_points,
    network_routes,
    network_route_segments,
    network_route_landings,
    network_country_bandwidth,
    network_performance_samples,
    network_asns,
    network_prefixes,
    network_peering_edges,
    network_routing_observations,
    network_outage_events,
    network_network_metrics,
    network_ixp_traffic_samples,
    network_coverage_units,
    network_coverage_stats,
    network_facility_energy,
    network_facility_context,
    network_entity_snapshots,
    network_change_events,
    network_trend_points,
    network_watchlist,
    network_curation_rules
FROM rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- D12 admin MNC aliases are the opposite: the API owns the admin CRUD. The
-- generic loop above already grants rf_api SELECT/INSERT/UPDATE/DELETE; the
-- matcher only reads the table (see its grant list below). The D01 admin
-- match overrides follow the same shape: API-owned CRUD (including the soft
-- revoke UPDATE) with the generic-loop DML grant, matcher SELECT only.
-- 0046 personal saved map views and user favorites are API-owned. The
-- generic rf_api DML loop above grants SELECT/INSERT/UPDATE/DELETE on both
-- tables and the rf_backup loop grants SELECT; every other service role is
-- denied by its explicit list below. No new roles or sequences are needed.
-- 0047 adds only columns and partial indexes to the existing watchdogs table;
-- the existing watchdogs grants (rf_api/rf_watchdog DML, rf_backup SELECT)
-- already cover them, so no additional grants are introduced. 0048 likewise
-- only adds columns, defaults, and check constraints on watchdogs.
-- 0049 watchdog_feed_tokens is API-owned: rf_api SELECT/INSERT/UPDATE/DELETE,
-- rf_backup SELECT, PUBLIC and every other service role denied. The generic
-- loops cover the same matrix; the explicit statements keep the new table's
-- contract visible here as well. 0050 push_subscriptions is pinned below with
-- its asymmetric watchdog grant.
REVOKE ALL ON TABLE watchdog_feed_tokens FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE watchdog_feed_tokens TO rf_api;
GRANT SELECT ON TABLE watchdog_feed_tokens TO rf_backup;
REVOKE ALL ON TABLE watchdog_feed_tokens FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0050 push_subscriptions is API-owned registration data with watchdog-written
-- delivery statistics. rf_api keeps DML; rf_watchdog may read subscriptions and
-- record success/failure or remove a stale endpoint, but never INSERT; rf_backup
-- gets SELECT; every other service role is denied.
REVOKE ALL ON TABLE push_subscriptions FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE push_subscriptions TO rf_api;
GRANT SELECT ON TABLE push_subscriptions TO rf_backup;
GRANT SELECT, UPDATE, DELETE ON TABLE push_subscriptions TO rf_watchdog;
REVOKE ALL ON TABLE push_subscriptions FROM
    rf_ingestor, rf_live, rf_maint, rf_bts_matcher;
-- 0052 admin_audit_log is an append-only audit trail. The generic rf_api DML
-- loop above is narrowed to SELECT/INSERT only (never UPDATE, DELETE, or
-- TRUNCATE); rf_backup gets SELECT; every other service role and PUBLIC are
-- denied so no runtime writer can rewrite or erase audit history. Retention is
-- an owner-only manual cleanup (365 days), never an API operation.
REVOKE ALL ON TABLE admin_audit_log FROM PUBLIC;
REVOKE ALL ON TABLE admin_audit_log FROM rf_api;
GRANT SELECT, INSERT ON TABLE admin_audit_log TO rf_api;
GRANT SELECT ON TABLE admin_audit_log TO rf_backup;
REVOKE ALL ON TABLE admin_audit_log FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0053 api_request_log is retention-prunable operational request history. The
-- generic rf_api DML loop above is narrowed to SELECT/INSERT/DELETE (never
-- UPDATE or TRUNCATE); rf_backup gets SELECT; every other service role and
-- PUBLIC are denied on the table and sequence.
REVOKE ALL ON TABLE api_request_log FROM PUBLIC;
REVOKE ALL ON TABLE api_request_log FROM rf_api;
GRANT SELECT, INSERT, DELETE ON TABLE api_request_log TO rf_api;
GRANT SELECT ON TABLE api_request_log TO rf_backup;
REVOKE ALL ON TABLE api_request_log FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0054 notification center: alert_events is the watchdog-owned alert outbox.
-- rf_api may read it and update ONLY the per-user read_at/dismissed_at columns
-- (never table-level UPDATE, INSERT, DELETE, or other columns); rf_watchdog
-- keeps its existing DML including INSERT; rf_backup gets SELECT; all other
-- service roles and PUBLIC are denied. user_preferences is API-owned DML with
-- rf_backup SELECT and explicit denials for every other service role/PUBLIC.
REVOKE ALL ON TABLE alert_events FROM PUBLIC;
REVOKE ALL ON TABLE alert_events FROM rf_api;
GRANT SELECT ON TABLE alert_events TO rf_api;
GRANT UPDATE (read_at, dismissed_at) ON TABLE alert_events TO rf_api;
REVOKE ALL ON TABLE alert_events FROM
    rf_ingestor, rf_live, rf_maint, rf_bts_matcher;
REVOKE ALL ON TABLE user_preferences FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE user_preferences TO rf_api;
GRANT SELECT ON TABLE user_preferences TO rf_backup;
REVOKE ALL ON TABLE user_preferences FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0057 backup_runs is append-only backup status history. The generic rf_api
-- DML loop above is narrowed to SELECT only (used by /admin/slo and /metrics);
-- rf_backup gets SELECT + INSERT with no UPDATE/DELETE/TRUNCATE and still
-- writes no other table; every other service role and PUBLIC are denied on
-- the table and its sequence.
REVOKE ALL ON TABLE backup_runs FROM PUBLIC;
REVOKE ALL ON TABLE backup_runs FROM rf_api;
GRANT SELECT ON TABLE backup_runs TO rf_api;
GRANT SELECT, INSERT ON TABLE backup_runs TO rf_backup;
REVOKE ALL ON TABLE backup_runs FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0058 feature_flags is API-owned operational state: rf_api DML for the
-- admin flags API and flag middleware/config endpoint, rf_backup SELECT,
-- PUBLIC and every other service role denied. The generic loops cover the
-- same matrix; the explicit statements keep the contract visible here too.
REVOKE ALL ON TABLE feature_flags FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE feature_flags TO rf_api;
GRANT SELECT ON TABLE feature_flags TO rf_backup;
REVOKE ALL ON TABLE feature_flags FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0067 worker-owned source/live tables: the API reads them but contains no DML
-- against them. Narrow the generic rf_api loop to SELECT only; writes stay
-- with worker roles, owner/CLI imports, or the API-owned/admin tables listed
-- elsewhere (manual_imports, catalogs, admin maps, watchlist/curation, WebSDR
-- receivers and mesh opt-outs).
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE
    amateur_networks,
    amateur_nodes,
    amateur_optouts,
    amateur_reflectors,
    amateur_talkgroups,
    broadband_sites,
    broadcast_multiplexes,
    broadcast_networks,
    broadcast_sites,
    broadcast_transmitter_history,
    broadcast_transmitters,
    callsign_directory,
    cell_sites,
    env_current,
    env_stations,
    external_airport_frequencies,
    external_airports,
    external_airspaces,
    external_bathymetry_contours,
    external_equipment,
    external_equipment_stations,
    external_maritime_features,
    external_navaids,
    external_operators,
    external_runways,
    external_seabed_habitats,
    external_site_channels,
    external_sites,
    infra_atlas_probe,
    lorawan_gateways,
    numbering_plans,
    satellite_transponders,
    satellites,
    source_freshness,
    fetch_budget,
    fetch_cache,
    worker_heartbeats,
    worker_runs,
    space_weather_alerts,
    space_weather_feed_state,
    space_weather_grids,
    space_weather_observations,
    space_weather_scales,
    bts_sites,
    bts_site_members,
    live_aprs,
    live_repeater_history,
    live_repeaters,
    live_sondes,
    mesh_source_state,
    sonde_positions,
    web_sdr_checks
FROM rf_api;
GRANT SELECT ON TABLE
    amateur_networks,
    amateur_nodes,
    amateur_optouts,
    amateur_reflectors,
    amateur_talkgroups,
    broadband_sites,
    broadcast_multiplexes,
    broadcast_networks,
    broadcast_sites,
    broadcast_transmitter_history,
    broadcast_transmitters,
    callsign_directory,
    cell_sites,
    env_current,
    env_stations,
    external_airport_frequencies,
    external_airports,
    external_airspaces,
    external_bathymetry_contours,
    external_equipment,
    external_equipment_stations,
    external_maritime_features,
    external_navaids,
    external_operators,
    external_runways,
    external_seabed_habitats,
    external_site_channels,
    external_sites,
    infra_atlas_probe,
    lorawan_gateways,
    numbering_plans,
    satellite_transponders,
    satellites,
    source_freshness,
    fetch_budget,
    fetch_cache,
    worker_heartbeats,
    worker_runs,
    space_weather_alerts,
    space_weather_feed_state,
    space_weather_grids,
    space_weather_observations,
    space_weather_scales,
    bts_sites,
    bts_site_members,
    live_aprs,
    live_repeater_history,
    live_repeaters,
    live_sondes,
    mesh_source_state,
    sonde_positions,
    web_sdr_checks
TO rf_api;
-- 0068 partial API writes, audited against api-server:
--   * catalogs: admin enable/disable only SET enabled;
--   * live mesh rows: admin opt-out purge only DELETE;
--   * mesh opt-outs: insert/reactivate/revoke only, never DELETE;
--   * web_sdr_receivers keeps full admin CRUD from the generic DML grant above.
REVOKE ALL ON TABLE source_catalog, worker_catalog FROM rf_api;
GRANT SELECT ON TABLE source_catalog, worker_catalog TO rf_api;
GRANT UPDATE (enabled) ON TABLE source_catalog, worker_catalog TO rf_api;
REVOKE ALL ON TABLE live_mesh_nodes, mesh_node_positions FROM rf_api;
GRANT SELECT, DELETE ON TABLE live_mesh_nodes, mesh_node_positions TO rf_api;
REVOKE ALL ON TABLE mesh_node_optouts FROM rf_api;
GRANT SELECT, INSERT, UPDATE ON TABLE mesh_node_optouts TO rf_api;
-- PostGIS gives PUBLIC SELECT on its informational catalog views. They are
-- not part of any service role's matrix; rf_api/rf_backup get their grants
-- from the relation loops above.
REVOKE ALL ON TABLE geography_columns, geometry_columns FROM PUBLIC;

-- rf_ingestor: DML on the regulatory ingest tables. The four derived history
-- tables accept INSERT only, because the SECURITY INVOKER triggers write them
-- on behalf of this role. It also does not see users, sessions, or watchdogs.
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    stations,
    station_channels,
    station_sources,
    station_history,
    network_sites,
    operators,
    admin_boundaries,
    ingest_runs,
    registry_entries,
    reference_channels,
    reference_sectors,
    pkp_lines,
    pkp_gsm_r_segments
TO rf_ingestor;
GRANT INSERT ON TABLE
    station_state_history,
    station_channel_state_history,
    network_site_state_history,
    station_source_state_history
TO rf_ingestor;
-- The ingestor resolves permit coordinates through PostGIS SRIDs; the
-- bootstrap revokes the default PUBLIC grant above, so this read must be
-- explicit. SELECT only; the SRID catalog is never written by a service role.
GRANT SELECT ON TABLE city_centroids, city_centroid_unique, spatial_ref_sys TO rf_ingestor;

-- rf_live: live tables, heartbeats, the worker catalog (read-only),
-- append-only run history, and the fetch-runtime bookkeeping tables used by
-- live repeater/mesh/WebSDR polling (budget, cache, freshness). It also reads
-- source_catalog for budget/freshness initialization. External worker-runtime
-- sources (OSM, aviation, satellites, lorawan_gateways, space_weather_*, env_*,
-- broadcast_*) are owned by worker-runtime and intentionally stay outside this
-- list.
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    live_repeaters,
    live_repeater_history,
    live_sondes,
    sonde_positions,
    live_aprs,
    live_mesh_nodes,
    mesh_node_positions,
    mesh_node_optouts,
    mesh_source_state,
    web_sdr_receivers,
    web_sdr_checks,
    worker_heartbeats
TO rf_live;
GRANT SELECT ON TABLE worker_catalog, source_catalog TO rf_live;
GRANT SELECT, INSERT, DELETE ON TABLE worker_runs TO rf_live;
GRANT SELECT, INSERT, UPDATE ON TABLE
    fetch_budget,
    fetch_cache,
    source_freshness
TO rf_live;

-- rf_watchdog: owns alert state and reads the history streams, current
-- station rows it matches, and satellite TLEs for pass reminders. Runtime
-- only reads worker_heartbeats and history. Migration 0055 grants SELECT on
-- satellites (never TLE output; the bot only predicts passes).
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    watchdogs,
    alert_events,
    alert_scan_state
TO rf_watchdog;
GRANT SELECT ON TABLE
    worker_heartbeats,
    station_history,
    station_channel_state_history,
    live_repeater_history,
    live_repeaters,
    ingest_runs,
    stations,
    bts_site_events,
    satellites
TO rf_watchdog;

-- rf_backup: read-only access for pg_dump, including materialized views.
SELECT format('GRANT SELECT ON TABLE public.%I TO rf_backup', c.relname)
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = 'public'
  AND c.relkind IN ('r', 'p', 'v', 'f', 'm')
\gexec

-- rf_maint: the state-history backfill and truncation job. It deliberately has
-- no write access to live ingest data.
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    station_history,
    station_state_history,
    station_channel_state_history,
    network_site_state_history,
    alert_scan_state
TO rf_maint;
GRANT TRUNCATE ON TABLE
    station_state_history,
    station_channel_state_history,
    network_site_state_history
TO rf_maint;
GRANT SELECT ON TABLE operators, station_history, network_sites TO rf_maint;

-- Keep in sync with the `rf_bts_matcher` grant matrix in migrations 0040,
-- 0041, 0042, 0043, and 0044. The migration copy is required because `#[sqlx::test]`
-- runs migrations only on a fresh database; this bootstrap copy is required
-- after a restore because PostGIS dumps contain no roles. CI runs
-- `bts_schema.rs` and `check-db-roles.sh`, which together catch drift.
--
-- rf_bts_matcher: the DB-only derived BTS matcher. It reads the raw UKE and
-- OpenCelliD inputs, the catalogs, the admin MNC alias map, the admin match
-- overrides, and its `alert_scan_state` cursor, writes the three derived
-- `bts_*` tables, appends/prunes the `bts_site_events` history stream, and
-- records its own heartbeat/run/freshness. It has no DML on `network_sites`,
-- `cell_sites`, `bts_operator_mnc_aliases`, `bts_match_overrides`, or
-- `alert_scan_state`; all are SELECT-only. `spatial_ref_sys` is the PostGIS
-- SRID catalog that ST_Transform/ST_ClusterDBSCAN resolve SRIDs through, so it
-- is SELECT-only here too.
GRANT SELECT ON TABLE
    network_sites,
    cell_sites,
    operators,
    spatial_ref_sys,
    source_catalog,
    source_freshness,
    worker_catalog,
    worker_heartbeats,
    bts_operator_mnc_aliases,
    bts_match_overrides,
    alert_scan_state
TO rf_bts_matcher;
GRANT INSERT, UPDATE ON TABLE
    worker_heartbeats,
    worker_runs,
    source_freshness
TO rf_bts_matcher;
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    bts_sites,
    bts_site_members,
    bts_site_aliases
TO rf_bts_matcher;
-- The event log is append-only history: the matcher may read, append, and
-- prune by the retained cursor, but never UPDATE an event.
GRANT SELECT, INSERT, DELETE ON TABLE bts_site_events TO rf_bts_matcher;

-- rf_worker: shared runtime bookkeeping, manual RepeaterBook inbox, and only
-- legacy worker-owned source tables. Keep in sync with migration
-- 0065_worker_roles.sql.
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
-- `spatial_ref_sys` is the PostGIS SRID catalog: ST_DWithin/ST_Distance on
-- geography values (PeeringDB, OSM routes, EMODnet cable landings) resolve the
-- spheroid definition through it as the calling role (migration 0066).
GRANT SELECT ON TABLE
    geo_countries,
    network_asns,
    network_coverage_stats,
    network_coverage_units,
    network_performance_samples,
    network_watchlist,
    spatial_ref_sys,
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

-- Every service role except the BTS matcher, legacy worker, and network
-- worker may use every application sequence. Identity/uuid defaults do not
-- need a sequence; these support the bigserial history and ingest tables. The
-- matcher needs only the derived member id, site-event id, and shared
-- worker-run id sequences; the worker roles get only the sequences for the
-- bigserial tables they insert into (grants below).
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;
GRANT USAGE ON SEQUENCE
    bts_site_members_id_seq, bts_site_events_id_seq, worker_runs_id_seq
TO rf_bts_matcher;
-- rf_worker/rf_network_worker receive USAGE only on the bigserial sequences
-- for tables they insert into. No SELECT/UPDATE sequence grants and no other
-- sequence privileges.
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
-- 0052 admin audit log sequence is API-only: revoke the generic sequence
-- grant from PUBLIC and every runtime role except rf_api (rf_backup keeps the
-- generic dump sequence grant) so no other role can generate audit log IDs.
REVOKE ALL ON SEQUENCE admin_audit_log_id_seq FROM PUBLIC;
REVOKE ALL ON SEQUENCE admin_audit_log_id_seq FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0053 request log sequence is API-only: revoke the generic sequence grant
-- from every other runtime role so it cannot generate request log IDs.
REVOKE ALL ON SEQUENCE api_request_log_id_seq FROM PUBLIC;
REVOKE ALL ON SEQUENCE api_request_log_id_seq FROM
    rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
-- 0057 backup_runs_id_seq is only used by rf_backup's append-only status
-- INSERT (USAGE) and pg_dump sequence-state read (SELECT). Revoke the generic
-- sequence grant from every other service role and PUBLIC.
REVOKE ALL ON SEQUENCE backup_runs_id_seq FROM PUBLIC;
REVOKE ALL ON SEQUENCE backup_runs_id_seq FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_maint, rf_bts_matcher;
GRANT USAGE, SELECT ON SEQUENCE backup_runs_id_seq TO rf_backup;
-- 0061/0062 network reference/audit bigserial sequences are reserved for
-- owner/CLI writes plus the backup dump grant. Revoke the generic sequence
-- grant and any other privileges from PUBLIC and every runtime role except
-- rf_backup, whose USAGE/SELECT dump grant is deliberate (pg_dump sequence
-- state; never UPDATE and no table write grant).
REVOKE ALL ON SEQUENCE
    network_cities_id_seq,
    network_city_boundaries_id_seq,
    network_operators_id_seq,
    network_facilities_id_seq,
    network_ixps_id_seq,
    network_import_runs_id_seq
FROM PUBLIC;
REVOKE ALL ON SEQUENCE
    network_cities_id_seq,
    network_city_boundaries_id_seq,
    network_operators_id_seq,
    network_facilities_id_seq,
    network_ixps_id_seq,
    network_import_runs_id_seq
FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint,
    rf_bts_matcher;
GRANT USAGE, SELECT ON SEQUENCE
    network_cities_id_seq,
    network_city_boundaries_id_seq,
    network_operators_id_seq,
    network_facilities_id_seq,
    network_ixps_id_seq,
    network_import_runs_id_seq
TO rf_backup;
-- 0063 network bigserial sequences are reserved for owner/CLI writes plus the
-- backup dump grant, except network_watchlist_id_seq and
-- network_curation_rules_id_seq which additionally grant USAGE to rf_api for
-- API inserts. Revoke the generic sequence grant and any other privileges
-- from PUBLIC and every runtime role; rf_backup keeps USAGE/SELECT only.
REVOKE ALL ON SEQUENCE
    network_landing_points_id_seq,
    network_routes_id_seq,
    network_route_segments_id_seq,
    network_country_bandwidth_id_seq,
    network_performance_samples_id_seq,
    network_asns_id_seq,
    network_prefixes_id_seq,
    network_peering_edges_id_seq,
    network_routing_observations_id_seq,
    network_outage_events_id_seq,
    network_network_metrics_id_seq,
    network_ixp_traffic_samples_id_seq,
    network_coverage_units_id_seq,
    network_coverage_stats_id_seq,
    network_facility_energy_id_seq,
    network_facility_context_id_seq,
    network_entity_snapshots_id_seq,
    network_change_events_id_seq,
    network_trend_points_id_seq,
    network_watchlist_id_seq,
    network_curation_rules_id_seq
FROM PUBLIC;
REVOKE ALL ON SEQUENCE
    network_landing_points_id_seq,
    network_routes_id_seq,
    network_route_segments_id_seq,
    network_country_bandwidth_id_seq,
    network_performance_samples_id_seq,
    network_asns_id_seq,
    network_prefixes_id_seq,
    network_peering_edges_id_seq,
    network_routing_observations_id_seq,
    network_outage_events_id_seq,
    network_network_metrics_id_seq,
    network_ixp_traffic_samples_id_seq,
    network_coverage_units_id_seq,
    network_coverage_stats_id_seq,
    network_facility_energy_id_seq,
    network_facility_context_id_seq,
    network_entity_snapshots_id_seq,
    network_change_events_id_seq,
    network_trend_points_id_seq,
    network_watchlist_id_seq,
    network_curation_rules_id_seq
FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint,
    rf_bts_matcher;
GRANT USAGE ON SEQUENCE
    network_watchlist_id_seq,
    network_curation_rules_id_seq
TO rf_api;
GRANT USAGE, SELECT ON SEQUENCE
    network_landing_points_id_seq,
    network_routes_id_seq,
    network_route_segments_id_seq,
    network_country_bandwidth_id_seq,
    network_performance_samples_id_seq,
    network_asns_id_seq,
    network_prefixes_id_seq,
    network_peering_edges_id_seq,
    network_routing_observations_id_seq,
    network_outage_events_id_seq,
    network_network_metrics_id_seq,
    network_ixp_traffic_samples_id_seq,
    network_coverage_units_id_seq,
    network_coverage_stats_id_seq,
    network_facility_energy_id_seq,
    network_facility_context_id_seq,
    network_entity_snapshots_id_seq,
    network_change_events_id_seq,
    network_trend_points_id_seq,
    network_watchlist_id_seq,
    network_curation_rules_id_seq
TO rf_backup;

-- The history trigger functions stay exactly as migrations 0007 and 0011
-- define them: SECURITY INVOKER. rf_ingestor holds INSERT on the derived
-- tables so the invoker triggers can write. Public EXECUTE on these
-- trigger-only functions is revoked; only the trusted writers may call them.
REVOKE EXECUTE ON FUNCTION
    public.record_station_state(),
    public.record_station_channel_state(),
    public.record_network_site_state(),
    public.record_station_source_state()
FROM PUBLIC;
GRANT EXECUTE ON FUNCTION
    public.record_station_state(),
    public.record_station_channel_state(),
    public.record_network_site_state(),
    public.record_station_source_state()
TO rf_api, rf_ingestor;
-- 0051 alert notify trigger: SECURITY INVOKER and only pg_notify. The API and
-- watchdog write alert_events and need EXECUTE; PUBLIC and all other service
-- roles stay denied so a temporary-table trigger cannot invoke it.
REVOKE EXECUTE ON FUNCTION public.notify_alert_event() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.notify_alert_event() TO
    rf_api, rf_watchdog, rf_network_worker;
REVOKE EXECUTE ON FUNCTION public.notify_alert_event() FROM
    rf_ingestor, rf_live, rf_backup, rf_maint, rf_bts_matcher, rf_worker;
-- 0059 watchdog test alert queue: narrow SECURITY DEFINER helper so rf_api
-- can insert the fixed TEST/TEST/PENDING alert while its alert_events table
-- grant stays SELECT plus column-level UPDATE(read_at, dismissed_at). Only
-- rf_api may execute it; rf_watchdog keeps table DML but not this helper.
REVOKE ALL ON FUNCTION public.queue_watchdog_test_alert(
    uuid, uuid, text, text, text, text
) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.queue_watchdog_test_alert(
    uuid, uuid, text, text, text, text
) TO rf_api;
REVOKE ALL ON FUNCTION public.queue_watchdog_test_alert(
    uuid, uuid, text, text, text, text
) FROM
    rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint, rf_bts_matcher,
    rf_worker, rf_network_worker;
-- 0056 global search: rf_unaccent(text) is the IMMUTABLE expression-index
-- wrapper around the pinned public.unaccent dictionary. Only its callers and
-- the writers of the indexed tables may execute it (PostgreSQL evaluates
-- expression-index functions with the writing role's privileges on
-- INSERT/UPDATE into stations and bts_sites); every other runtime role and
-- PUBLIC stays denied. similarity() ranks results and unaccent() backs the
-- wrapper; grant EXECUTE for them to the search roles explicitly.
-- The extension functions are PUBLIC-executable by default and migration
-- 0056 is already applied, so bootstrap converges those PUBLIC grants too:
-- PUBLIC (and unrelated service roles) are denied EXECUTE below.
REVOKE ALL ON FUNCTION public.rf_unaccent(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.rf_unaccent(text) TO
    rf_api, rf_ingestor, rf_bts_matcher, rf_worker, rf_network_worker;
REVOKE ALL ON FUNCTION public.rf_unaccent(text) FROM
    rf_live, rf_watchdog, rf_backup, rf_maint;
REVOKE ALL ON FUNCTION public.unaccent(regdictionary, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.unaccent(regdictionary, text) TO
    rf_api, rf_ingestor, rf_bts_matcher, rf_worker, rf_network_worker;
REVOKE ALL ON FUNCTION public.unaccent(regdictionary, text) FROM
    rf_live, rf_watchdog, rf_backup, rf_maint;
REVOKE ALL ON FUNCTION public.similarity(text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.similarity(text, text) TO rf_api;
REVOKE ALL ON FUNCTION public.similarity(text, text) FROM
    rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint, rf_bts_matcher,
    rf_worker, rf_network_worker;
SQL

echo "database roles bootstrapped"
