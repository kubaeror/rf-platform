#!/usr/bin/env bash
# Exercise the per-service roles with real statements:
#   - rf_ingestor inserts a station/channel/source/network site and the
#     SECURITY INVOKER triggers write the four derived history tables.
#   - rf_backup, rf_live, rf_watchdog, rf_worker, and rf_network_worker cannot
#     write those history tables.
#   - rf_live can read source_catalog and write fetch_budget/fetch_cache/
#     source_freshness (no DELETE), exercising its fetch-runtime grant path.
#   - rf_worker can read catalogs, use the fetch/manual/run bookkeeping path,
#     execute rf_unaccent(), and is denied API/network tables.
#   - rf_network_worker can read catalogs/reference, upsert fetch_cache (no
#     DELETE), touch network tables, execute rf_unaccent(), and is denied API/
#     legacy tables.
#   - rf_api reads worker-owned tables but cannot write them; it can only
#     toggle catalogs.enabled and use partial mesh/admin DML.
#   - rf_backup can append one backup_runs status row but cannot UPDATE/DELETE/
#     TRUNCATE it, and rf_backup can dump the public schema.
#
# All connection strings and passwords stay in child-process environments;
# psql/pg_dump use scoped PG* variables.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

: "${OWNER_DATABASE_URL:?OWNER_DATABASE_URL must be set}"
: "${RF_INGESTOR_PASSWORD:?RF_INGESTOR_PASSWORD must be set}"
: "${RF_LIVE_PASSWORD:?RF_LIVE_PASSWORD must be set}"
: "${RF_WATCHDOG_PASSWORD:?RF_WATCHDOG_PASSWORD must be set}"
: "${RF_BACKUP_PASSWORD:?RF_BACKUP_PASSWORD must be set}"
: "${RF_WORKER_PASSWORD:?RF_WORKER_PASSWORD must be set}"
: "${RF_NETWORK_WORKER_PASSWORD:?RF_NETWORK_WORKER_PASSWORD must be set}"
: "${RF_API_PASSWORD:?RF_API_PASSWORD must be set}"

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

tmp_root="${TMPDIR:-/tmp/opencode}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-role-behavior.XXXXXX")"
station_id=""
site_id=""

psql_conn() {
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

run_psql_as() {
  local user="$1" password="$2"
  shift 2
  PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
  PGUSER="$user" PGPASSWORD="$password" \
    psql_conn "$@"
}

run_owner_psql() {
  run_psql_as "$owner_USER" "$owner_PASSWORD" "$@"
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM

  if [[ -n "$station_id" ]]; then
    run_owner_psql -v ON_ERROR_STOP=1 -q <<SQL >/dev/null 2>&1 || true
DELETE FROM station_state_history WHERE station_id = '$station_id';
DELETE FROM station_channel_state_history WHERE station_id = '$station_id';
DELETE FROM station_source_state_history WHERE station_id = '$station_id';
DELETE FROM stations WHERE id = '$station_id';
SQL
  fi
  if [[ -n "$site_id" ]]; then
    run_owner_psql -v ON_ERROR_STOP=1 -q <<SQL >/dev/null 2>&1 || true
DELETE FROM network_site_state_history WHERE site_id = '$site_id';
DELETE FROM network_sites WHERE id = '$site_id';
SQL
  fi

  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# --- trigger path as rf_ingestor -------------------------------------------
station_id="$(run_psql_as rf_ingestor "$RF_INGESTOR_PASSWORD" -qAt \
  -v ON_ERROR_STOP=1 -c \
  "INSERT INTO stations (business_key, source_type, station_kind, row_hash)
   VALUES (md5(random()::text) || md5(random()::text), 'role-smoke', 'FB',
           md5(random()::text) || md5(random()::text))
   RETURNING id")"
site_id="$(run_psql_as rf_ingestor "$RF_INGESTOR_PASSWORD" -qAt \
  -v ON_ERROR_STOP=1 -c \
  "INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
   VALUES (md5(random()::text) || md5(random()::text), 'role-smoke', 'GSM',
           md5(random()::text) || md5(random()::text))
   RETURNING id")"

run_psql_as rf_ingestor "$RF_INGESTOR_PASSWORD" -q -v ON_ERROR_STOP=1 <<SQL
INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, row_hash)
VALUES ('$station_id', repeat('a', 64), 145500000, repeat('b', 64));
INSERT INTO station_sources (station_id, source_type, row_hash)
VALUES ('$station_id', 'role-smoke', repeat('c', 64));
SQL

counts="$(run_owner_psql -qAt -v ON_ERROR_STOP=1 -c \
  "SELECT
      (SELECT count(*) FROM station_state_history WHERE station_id = '$station_id'),
      (SELECT count(*) FROM station_channel_state_history WHERE station_id = '$station_id'),
      (SELECT count(*) FROM station_source_state_history WHERE station_id = '$station_id'),
      (SELECT count(*) FROM network_site_state_history WHERE site_id = '$site_id')")"
if [[ "$counts" != "1|1|1|1" ]]; then
  echo "trigger path failed: expected 1|1|1|1 history rows, got $counts" >&2
  exit 1
fi
echo "trigger path as rf_ingestor: 1 station, channel, source, network-site history row"

# Remove the probe rows before the negative tests.
run_owner_psql -q -v ON_ERROR_STOP=1 <<SQL
DELETE FROM station_state_history WHERE station_id = '$station_id';
DELETE FROM station_channel_state_history WHERE station_id = '$station_id';
DELETE FROM station_source_state_history WHERE station_id = '$station_id';
DELETE FROM stations WHERE id = '$station_id';
DELETE FROM network_site_state_history WHERE site_id = '$site_id';
DELETE FROM network_sites WHERE id = '$site_id';
SQL
station_id=""
site_id=""

# --- negative write tests for the read-only roles --------------------------
negative_sql() {
  cat <<'SQL'
BEGIN;
DO $$
DECLARE
    tbl text;
BEGIN
    FOREACH tbl IN ARRAY ARRAY[
        'station_state_history',
        'station_channel_state_history',
        'network_site_state_history',
        'station_source_state_history'
    ] LOOP
        BEGIN
            EXECUTE format('INSERT INTO %I DEFAULT VALUES', tbl);
            RAISE EXCEPTION 'unexpected INSERT allowed on %', tbl;
        EXCEPTION
            WHEN insufficient_privilege THEN NULL;
            WHEN OTHERS THEN
                RAISE EXCEPTION 'INSERT on % failed with a non-permission error: %',
                    tbl, SQLERRM;
        END;

        BEGIN
            EXECUTE format('UPDATE %I SET id = id WHERE false', tbl);
            RAISE EXCEPTION 'unexpected UPDATE allowed on %', tbl;
        EXCEPTION
            WHEN insufficient_privilege THEN NULL;
            WHEN OTHERS THEN
                RAISE EXCEPTION 'UPDATE on % failed with a non-permission error: %',
                    tbl, SQLERRM;
        END;

        BEGIN
            EXECUTE format('DELETE FROM %I WHERE false', tbl);
            RAISE EXCEPTION 'unexpected DELETE allowed on %', tbl;
        EXCEPTION
            WHEN insufficient_privilege THEN NULL;
            WHEN OTHERS THEN
                RAISE EXCEPTION 'DELETE on % failed with a non-permission error: %',
                    tbl, SQLERRM;
        END;

        IF has_table_privilege(current_user, format('public.%I', tbl), 'TRUNCATE') THEN
            RAISE EXCEPTION 'unexpected TRUNCATE privilege on %', tbl;
        END IF;
    END LOOP;
END
$$;
ROLLBACK;
SQL
}

for role in rf_backup rf_live rf_watchdog rf_worker rf_network_worker; do
  case "$role" in
    rf_backup) password="$RF_BACKUP_PASSWORD" ;;
    rf_live) password="$RF_LIVE_PASSWORD" ;;
    rf_watchdog) password="$RF_WATCHDOG_PASSWORD" ;;
    rf_worker) password="$RF_WORKER_PASSWORD" ;;
    rf_network_worker) password="$RF_NETWORK_WORKER_PASSWORD" ;;
    *) echo "unexpected role $role" >&2; exit 1 ;;
  esac
  if run_psql_as "$role" "$password" -q -v ON_ERROR_STOP=1 \
      <<<"$(negative_sql)" >/dev/null; then
    echo "negative history writes denied for $role"
  else
    echo "negative write test failed for $role" >&2
    exit 1
  fi
done

# --- fetch cache/budget/freshness bookkeeping as rf_live -------------------
live_fetch_sql() {
  cat <<'SQL'
BEGIN;
DO $$
DECLARE
  rows_seen bigint;
BEGIN
  SELECT count(*) INTO rows_seen FROM source_catalog WHERE key = 'BRANDMEISTER';
  IF rows_seen <> 1 THEN
    RAISE EXCEPTION 'rf_live could not read source_catalog';
  END IF;

  INSERT INTO fetch_budget (source_key, daily_limit, window_started_at, min_interval_secs)
  SELECT key, daily_budget, now(), COALESCE(refresh_interval_secs, 60)
  FROM source_catalog
  WHERE key = 'BRANDMEISTER'
  ON CONFLICT (source_key) DO NOTHING;
  UPDATE fetch_budget
  SET next_allowed_at = now() + interval '1 second'
  WHERE source_key = 'BRANDMEISTER';

  INSERT INTO fetch_cache (source_key, request_key, fetched_at, status)
  VALUES ('BRANDMEISTER', 'role-smoke', now(), 'OK')
  ON CONFLICT (source_key, request_key) DO UPDATE SET status = 'OK';

  INSERT INTO source_freshness (source_key, last_attempt_at, last_error)
  SELECT 'BRANDMEISTER', now(), 'role-smoke'
  FROM source_catalog
  WHERE key = 'BRANDMEISTER'
  ON CONFLICT (source_key) DO UPDATE SET last_error = 'role-smoke';

  BEGIN
    DELETE FROM fetch_cache
    WHERE source_key = 'BRANDMEISTER' AND request_key = 'role-smoke';
    RAISE EXCEPTION 'unexpected DELETE allowed on fetch_cache';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
END
$$;
ROLLBACK;
SQL
}
if run_psql_as rf_live "$RF_LIVE_PASSWORD" -q -v ON_ERROR_STOP=1 \
  <<<"$(live_fetch_sql)" >/dev/null; then
  echo "fetch cache/budget/freshness checks passed for rf_live"
else
  echo "fetch cache/budget/freshness checks failed for rf_live" >&2
  exit 1
fi

# --- legacy worker role behavior -------------------------------------------
worker_role_sql() {
  cat <<'SQL'
BEGIN;
DO $$
DECLARE
  rows_seen bigint;
BEGIN
  SELECT count(*) INTO rows_seen FROM source_catalog;
  IF rows_seen = 0 THEN
    RAISE EXCEPTION 'rf_worker could not read source_catalog';
  END IF;
  IF rf_unaccent('Żółć') IS NULL THEN
    RAISE EXCEPTION 'rf_worker could not execute rf_unaccent';
  END IF;
  SELECT count(*) INTO rows_seen FROM worker_catalog WHERE worker = 'repeaterbook';
  IF rows_seen <> 1 THEN
    RAISE EXCEPTION 'rf_worker could not read worker_catalog';
  END IF;

  INSERT INTO fetch_cache (source_key, request_key, fetched_at, status)
  VALUES ('REPEATERBOOK', 'role-smoke-rf-worker', now(), 'OK')
  ON CONFLICT (source_key, request_key) DO UPDATE SET status = 'OK';
  DELETE FROM fetch_cache
  WHERE source_key = 'REPEATERBOOK' AND request_key = 'role-smoke-rf-worker';
  UPDATE manual_imports SET status = status WHERE false;
  INSERT INTO worker_runs (worker, started_at, finished_at, status,
                           items_seen, items_changed)
  SELECT 'repeaterbook', now(), now(), 'OK', 0, 0
  WHERE EXISTS (SELECT 1 FROM worker_catalog WHERE worker = 'repeaterbook');

  BEGIN
    PERFORM 1 FROM users LIMIT 1;
    RAISE EXCEPTION 'unexpected SELECT allowed on users for rf_worker';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    UPDATE network_cities SET active = active WHERE false;
    RAISE EXCEPTION 'unexpected UPDATE allowed on network_cities for rf_worker';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
END
$$;
ROLLBACK;
SQL
}
if run_psql_as rf_worker "$RF_WORKER_PASSWORD" -q -v ON_ERROR_STOP=1 \
  <<<"$(worker_role_sql)" >/dev/null; then
  echo "legacy worker role checks passed for rf_worker"
else
  echo "legacy worker role checks failed for rf_worker" >&2
  exit 1
fi

# --- network worker role behavior ------------------------------------------
network_worker_role_sql() {
  cat <<'SQL'
BEGIN;
DO $$
DECLARE
  rows_seen bigint;
BEGIN
  SELECT count(*) INTO rows_seen FROM source_catalog;
  IF rows_seen = 0 THEN
    RAISE EXCEPTION 'rf_network_worker could not read source_catalog';
  END IF;
  SELECT count(*) INTO rows_seen FROM geo_countries;
  IF rows_seen = 0 THEN
    RAISE EXCEPTION 'rf_network_worker could not read geo_countries';
  END IF;
  IF rf_unaccent('Żółć') IS NULL THEN
    RAISE EXCEPTION 'rf_network_worker could not execute rf_unaccent';
  END IF;
  SELECT count(*) INTO rows_seen FROM spatial_ref_sys;
  IF rows_seen = 0 THEN
    RAISE EXCEPTION 'rf_network_worker could not read spatial_ref_sys';
  END IF;
  -- Geography ST_DWithin/ST_Distance resolve spheroids through spatial_ref_sys.
  PERFORM ST_DWithin(
    ST_SetSRID(ST_MakePoint(20.0, 52.0), 4326)::geography,
    ST_SetSRID(ST_MakePoint(20.0, 52.0), 4326)::geography,
    1000
  );

  INSERT INTO fetch_cache (source_key, request_key, fetched_at, status)
  VALUES ('GEONAMES', 'role-smoke-rf-network-worker', now(), 'OK')
  ON CONFLICT (source_key, request_key) DO UPDATE SET status = 'OK';
  BEGIN
    DELETE FROM fetch_cache
    WHERE source_key = 'GEONAMES'
      AND request_key = 'role-smoke-rf-network-worker';
    RAISE EXCEPTION 'unexpected DELETE allowed on fetch_cache for rf_network_worker';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  INSERT INTO worker_runs (worker, started_at, finished_at, status,
                           items_seen, items_changed)
  SELECT 'geonames-cities-europe', now(), now(), 'OK', 0, 0
  WHERE EXISTS (
    SELECT 1 FROM worker_catalog WHERE worker = 'geonames-cities-europe'
  );
  UPDATE network_cities SET active = active WHERE false;
  DELETE FROM network_change_events WHERE false;

  BEGIN
    PERFORM 1 FROM users LIMIT 1;
    RAISE EXCEPTION 'unexpected SELECT allowed on users for rf_network_worker';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    UPDATE stations SET row_hash = row_hash WHERE false;
    RAISE EXCEPTION 'unexpected UPDATE allowed on stations for rf_network_worker';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
END
$$;
ROLLBACK;
SQL
}
if run_psql_as rf_network_worker "$RF_NETWORK_WORKER_PASSWORD" -q -v ON_ERROR_STOP=1 \
  <<<"$(network_worker_role_sql)" >/dev/null; then
  echo "network worker role checks passed for rf_network_worker"
else
  echo "network worker role checks failed for rf_network_worker" >&2
  exit 1
fi

# --- API role: read workers, partial admin writes only --------------------
api_role_sql() {
  cat <<'SQL'
BEGIN;
DO $$
BEGIN
  PERFORM 1 FROM external_sites LIMIT 0;
  PERFORM 1 FROM worker_runs LIMIT 0;
  PERFORM 1 FROM live_repeaters LIMIT 0;
  PERFORM 1 FROM bts_sites LIMIT 0;

  -- Allowed partial/write paths (0067/0068).
  UPDATE source_catalog SET enabled = enabled WHERE false;
  UPDATE worker_catalog SET enabled = enabled WHERE false;
  UPDATE mesh_node_optouts SET status = status WHERE false;
  DELETE FROM live_mesh_nodes WHERE false;
  DELETE FROM mesh_node_positions WHERE false;
  UPDATE web_sdr_receivers SET name = name WHERE false;

  -- Worker-owned tables are SELECT-only for the API (0067).
  BEGIN
    UPDATE external_sites SET name = name WHERE false;
    RAISE EXCEPTION 'unexpected UPDATE allowed on external_sites for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    INSERT INTO worker_runs DEFAULT VALUES;
    RAISE EXCEPTION 'unexpected INSERT allowed on worker_runs for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    DELETE FROM bts_sites WHERE false;
    RAISE EXCEPTION 'unexpected DELETE allowed on bts_sites for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;

  -- Catalog writes are limited to UPDATE(enabled) (0068).
  BEGIN
    UPDATE source_catalog SET name = name WHERE false;
    RAISE EXCEPTION 'unexpected UPDATE allowed on source_catalog.name for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    DELETE FROM source_catalog WHERE false;
    RAISE EXCEPTION 'unexpected DELETE allowed on source_catalog for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    UPDATE worker_catalog SET schedule = schedule WHERE false;
    RAISE EXCEPTION 'unexpected UPDATE allowed on worker_catalog.schedule for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    INSERT INTO worker_catalog DEFAULT VALUES;
    RAISE EXCEPTION 'unexpected INSERT allowed on worker_catalog for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;

  -- Mesh partial operations (0068): opt-outs have no DELETE; live rows are DELETE-only.
  BEGIN
    DELETE FROM mesh_node_optouts WHERE false;
    RAISE EXCEPTION 'unexpected DELETE allowed on mesh_node_optouts for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    UPDATE live_mesh_nodes SET source = source WHERE false;
    RAISE EXCEPTION 'unexpected UPDATE allowed on live_mesh_nodes for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    INSERT INTO live_mesh_nodes DEFAULT VALUES;
    RAISE EXCEPTION 'unexpected INSERT allowed on live_mesh_nodes for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
  BEGIN
    INSERT INTO mesh_node_positions DEFAULT VALUES;
    RAISE EXCEPTION 'unexpected INSERT allowed on mesh_node_positions for rf_api';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
END
$$;
ROLLBACK;
SQL
}
if run_psql_as rf_api "$RF_API_PASSWORD" -q -v ON_ERROR_STOP=1 \
  <<<"$(api_role_sql)" >/dev/null; then
  echo "API read/partial-write checks passed for rf_api"
else
  echo "API role checks failed for rf_api" >&2
  exit 1
fi

# --- append-only backup status row as rf_backup ----------------------------
backup_status_sql() {
  cat <<'SQL'
BEGIN;
INSERT INTO backup_runs (backup_kind, status, started_at, finished_at, size_bytes)
VALUES ('POSTGIS', 'SUCCESS', now(), now(), 0);
DO $$
BEGIN
  BEGIN
    UPDATE backup_runs SET status = 'FAILED' WHERE backup_kind = 'POSTGIS';
    RAISE EXCEPTION 'unexpected UPDATE allowed on backup_runs';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;

  BEGIN
    DELETE FROM backup_runs WHERE backup_kind = 'POSTGIS';
    RAISE EXCEPTION 'unexpected DELETE allowed on backup_runs';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;

  BEGIN
    TRUNCATE backup_runs;
    RAISE EXCEPTION 'unexpected TRUNCATE allowed on backup_runs';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
END
$$;
ROLLBACK;
SQL
}
if run_psql_as rf_backup "$RF_BACKUP_PASSWORD" -q -v ON_ERROR_STOP=1 \
  <<<"$(backup_status_sql)" >/dev/null; then
  echo "backup_runs append-only checks passed for rf_backup"
else
  echo "backup_runs role behavior failed for rf_backup" >&2
  exit 1
fi

# --- feature_flags as rf_backup: SELECT allowed, writes denied -------------
feature_flags_role_sql() {
  cat <<'SQL'
BEGIN;
DO $$
DECLARE
  rows_seen bigint;
BEGIN
  SELECT count(*) INTO rows_seen FROM feature_flags;
  IF rows_seen < 3 THEN
    RAISE EXCEPTION 'rf_backup could not read seeded feature_flags rows';
  END IF;

  BEGIN
    INSERT INTO feature_flags (key, enabled) VALUES ('backup_probe', false);
    RAISE EXCEPTION 'unexpected INSERT allowed on feature_flags';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;

  BEGIN
    UPDATE feature_flags SET enabled = true WHERE key = 'maintenance_mode';
    RAISE EXCEPTION 'unexpected UPDATE allowed on feature_flags';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;

  BEGIN
    DELETE FROM feature_flags WHERE key = 'maintenance_mode';
    RAISE EXCEPTION 'unexpected DELETE allowed on feature_flags';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;

  BEGIN
    TRUNCATE feature_flags;
    RAISE EXCEPTION 'unexpected TRUNCATE allowed on feature_flags';
  EXCEPTION
    WHEN insufficient_privilege THEN NULL;
  END;
END
$$;
ROLLBACK;
SQL
}
if run_psql_as rf_backup "$RF_BACKUP_PASSWORD" -q -v ON_ERROR_STOP=1 \
  <<<"$(feature_flags_role_sql)" >/dev/null; then
  echo "feature_flags read-only checks passed for rf_backup"
else
  echo "feature_flags role behavior failed for rf_backup" >&2
  exit 1
fi

# --- pg_dump as rf_backup --------------------------------------------------
dump_file="$tmp_dir/rf-public.dump"
# The server is PostgreSQL 18, so a 16 client cannot dump it. Prefer the host
# client when it is version 18+; otherwise fall back to the pinned PostGIS
# image. The Docker fallback streams the archive to stdout instead of using a
# bind mount because containerized CI Docker daemons may not share the runner's
# filesystem.
host_dump=0
if command -v pg_dump >/dev/null 2>&1; then
  pg_dump_version="$(pg_dump --version | awk '{print $NF}')"
  pg_dump_major="${pg_dump_version%%.*}"
  if [[ "$pg_dump_major" =~ ^[0-9]+$ ]] && (( pg_dump_major >= 18 )); then
    host_dump=1
  fi
fi

if [[ "$host_dump" == "1" ]]; then
  PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
  PGUSER=rf_backup PGPASSWORD="$RF_BACKUP_PASSWORD" \
    pg_dump --schema=public --format=custom --no-owner --file="$dump_file"
elif command -v docker >/dev/null 2>&1; then
  PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
  PGUSER=rf_backup PGPASSWORD="$RF_BACKUP_PASSWORD" \
    docker run --rm --network host \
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
      postgis/postgis:18-3.7 \
      pg_dump --schema=public --format=custom --no-owner >"$dump_file"
else
  echo "PostgreSQL 18 pg_dump is not installed and Docker is unavailable" >&2
  exit 1
fi

dump_bytes="$(stat -c %s "$dump_file" 2>/dev/null || echo 0)"
if [[ "$dump_bytes" -le 0 ]]; then
  echo "pg_dump as rf_backup produced an empty or missing dump" >&2
  exit 1
fi
echo "pg_dump --schema=public as rf_backup: $dump_bytes bytes"

echo "role behavior smoke passed"
