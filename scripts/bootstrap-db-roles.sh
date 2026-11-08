#!/usr/bin/env bash
# Create or converge the per-service PostGIS roles and their least-privilege
# grants. Run this as the owner/migration role after every migration job.
#
# Secrets are read from the environment and passed to psql with \getenv, so
# they never appear in process arguments or command history. The whole script
# runs in one transaction: a failed grant rolls every change back.
set -euo pipefail
umask 077

: "${OWNER_DATABASE_URL:?OWNER_DATABASE_URL must be set to the owner/migration connection string}"
: "${RF_API_PASSWORD:?RF_API_PASSWORD must be set}"
: "${RF_INGESTOR_PASSWORD:?RF_INGESTOR_PASSWORD must be set}"
: "${RF_LIVE_PASSWORD:?RF_LIVE_PASSWORD must be set}"
: "${RF_WATCHDOG_PASSWORD:?RF_WATCHDOG_PASSWORD must be set}"
: "${RF_BACKUP_PASSWORD:?RF_BACKUP_PASSWORD must be set}"
: "${RF_MAINT_PASSWORD:?RF_MAINT_PASSWORD must be set}"

# Make the psql child inherit the passwords even when the caller set them as
# unexported shell variables. Exporting is not visible in argv.
export RF_API_PASSWORD RF_INGESTOR_PASSWORD RF_LIVE_PASSWORD
export RF_WATCHDOG_PASSWORD RF_BACKUP_PASSWORD RF_MAINT_PASSWORD

# A local psql client is preferred. The CI image and most operator machines
# have one; the throwaway PostGIS client is the local fallback when the host
# has no psql (for example the development workstation). The container joins
# the host network so a 127.0.0.1 connection string keeps working.
psql_owner() {
  if command -v psql >/dev/null 2>&1; then
    psql -X "$@"
  else
    docker run --rm -i --network host \
      -e RF_API_PASSWORD \
      -e RF_INGESTOR_PASSWORD \
      -e RF_LIVE_PASSWORD \
      -e RF_WATCHDOG_PASSWORD \
      -e RF_BACKUP_PASSWORD \
      -e RF_MAINT_PASSWORD \
      postgis/postgis:18-3.6 psql -X "$@"
  fi
}

# `-1` wraps everything in a single transaction; ON_ERROR_STOP makes the first
# error roll it back and exit non-zero.
psql_owner -1 -v ON_ERROR_STOP=1 "$OWNER_DATABASE_URL" <<'SQL'
\getenv api_password RF_API_PASSWORD
\getenv ingestor_password RF_INGESTOR_PASSWORD
\getenv live_password RF_LIVE_PASSWORD
\getenv watchdog_password RF_WATCHDOG_PASSWORD
\getenv backup_password RF_BACKUP_PASSWORD
\getenv maint_password RF_MAINT_PASSWORD

-- Roles are cluster-wide, so create each one once and always set the current
-- password. \gexec turns the generated CREATE ROLE rows into statements.
SELECT format('CREATE ROLE %I LOGIN', 'rf_api')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') \gexec
ALTER ROLE rf_api LOGIN PASSWORD :'api_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_ingestor')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_ingestor') \gexec
ALTER ROLE rf_ingestor LOGIN PASSWORD :'ingestor_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_live')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_live') \gexec
ALTER ROLE rf_live LOGIN PASSWORD :'live_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_watchdog')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_watchdog') \gexec
ALTER ROLE rf_watchdog LOGIN PASSWORD :'watchdog_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_backup')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') \gexec
ALTER ROLE rf_backup LOGIN PASSWORD :'backup_password';

SELECT format('CREATE ROLE %I LOGIN', 'rf_maint')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_maint') \gexec
ALTER ROLE rf_maint LOGIN PASSWORD :'maint_password';

-- Resolve the database name instead of hard-coding it. :"db_name" becomes a
-- quoted identifier, so names with spaces or mixed case work.
SELECT current_database() AS db_name \gset

-- Converge from a clean slate on every run. This also removes privileges an
-- earlier manual grant may have left behind.
REVOKE ALL ON DATABASE :"db_name" FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;
REVOKE ALL ON SCHEMA public FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;
REVOKE ALL ON ALL TABLES IN SCHEMA public FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;

GRANT CONNECT ON DATABASE :"db_name" TO
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;
GRANT USAGE ON SCHEMA public TO
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;

-- No service role may create schema objects, and PUBLIC must not either.
REVOKE CREATE ON SCHEMA public FROM PUBLIC;

-- rf_api: full DML on every application table, read-only on the migration
-- bookkeeping and the PostGIS spatial reference table.
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO rf_api;
REVOKE ALL ON TABLE _sqlx_migrations, spatial_ref_sys FROM PUBLIC;
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE _sqlx_migrations, spatial_ref_sys FROM rf_api;
GRANT SELECT ON TABLE _sqlx_migrations, spatial_ref_sys TO rf_api;

-- rf_ingestor: DML on the regulatory ingest tables only. State-history
-- tables are written by triggers (see the SECURITY DEFINER block below), so
-- the ingestor gets no direct DML there. It also does not see users,
-- sessions, or watchdogs.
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
GRANT SELECT ON TABLE city_centroids TO rf_ingestor;
-- The geocoder reads the de-duplicated view, not only the base table.
GRANT SELECT ON TABLE city_centroid_unique TO rf_ingestor;

-- rf_live: live tables and heartbeats only.
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    live_repeaters,
    live_repeater_history,
    live_sondes,
    sonde_positions,
    web_sdr_receivers,
    web_sdr_checks,
    worker_heartbeats
TO rf_live;

-- rf_watchdog: owns alert state, reads the history streams it matches, and
-- reads current station rows for channel-alert titles and coordinates.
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
    stations
TO rf_watchdog;

-- rf_backup: read-only access for pg_dump.
GRANT SELECT ON ALL TABLES IN SCHEMA public TO rf_backup;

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

-- Every service role may use every application sequence. Identity/uuid
-- defaults do not need a sequence; these support the bigserial history and
-- ingest tables.
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO
    rf_api, rf_ingestor, rf_live, rf_watchdog, rf_backup, rf_maint;

-- The state-history triggers run with the invoker's privileges. A service
-- role therefore cannot write through stations/station_channels/network_sites/
-- station_sources unless the trigger function itself runs as the table owner.
-- Make those trigger-only functions SECURITY DEFINER with a fixed search path.
-- They are trigger functions, so they cannot be called directly as SQL.
ALTER FUNCTION public.record_station_state()
    SECURITY DEFINER SET search_path = pg_catalog, public;
ALTER FUNCTION public.record_station_channel_state()
    SECURITY DEFINER SET search_path = pg_catalog, public;
ALTER FUNCTION public.record_network_site_state()
    SECURITY DEFINER SET search_path = pg_catalog, public;
ALTER FUNCTION public.record_station_source_state()
    SECURITY DEFINER SET search_path = pg_catalog, public;

-- Remove the starter grants that PostgreSQL gives PUBLIC on the bookkeeping
-- tables and confirm the schema has no leftover default write path.
REVOKE ALL ON TABLE _sqlx_migrations, spatial_ref_sys FROM PUBLIC;
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
SQL

echo "database roles bootstrapped"
