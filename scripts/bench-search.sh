#!/usr/bin/env bash
# Approximate per-expression microbenchmark for the migration 0056
# unified-search trigram index expressions against a local migrated database.
# Manual diagnostic only: not part of CI and requires no production data.
# Read-only: runs EXPLAIN (ANALYZE, BUFFERS) plus psql \timing for simplified
# LIKE/ranking queries over those expressions.
#
# This is not the full `/api/v1/search` endpoint SQL. The endpoint adds source
# and visibility gates, the Poland BTS bbox, station/operator UNION branches,
# joins, counts, and per-group limits/ordering; treat these timings as
# approximate diagnostics for the indexed expressions, not endpoint latency.
#
# Connection precedence: DATABASE_URL, then OWNER_DATABASE_URL. The URL is
# parsed by scripts/lib-db.sh and handed to psql through PG* environment
# variables only; it is never printed or placed in process arguments.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

db_url="${DATABASE_URL:-${OWNER_DATABASE_URL:-}}"
if [[ -z "$db_url" ]]; then
  echo "DATABASE_URL (or OWNER_DATABASE_URL) must be set" >&2
  exit 1
fi

if ! parse_database_url "$db_url" bench; then
  exit 1
fi
export_pg_options bench
if [[ -z "$bench_USER" || -z "$bench_PASSWORD" ]]; then
  echo "database URL must include a user and password" >&2
  exit 1
fi

psql_bench() {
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

PGHOST="$bench_HOST" PGPORT="$bench_PORT" PGDATABASE="$bench_DB" \
PGUSER="$bench_USER" PGPASSWORD="$bench_PASSWORD" \
  psql_bench -v ON_ERROR_STOP=1 -q <<'SQL'
\pset pager off
\timing on
SET statement_timeout = '30s';

\echo '=== stations: approx index expression q=lodz (+ relevance ranking, limit 5) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT s.id, s.station_name, s.location_name
FROM stations s
WHERE rf_unaccent(lower(coalesce(s.station_name,'') || ' ' || coalesce(s.callsign,'') || ' ' ||
                       coalesce(s.location_name,'') || ' ' || coalesce(s.permit_number,'')))
      LIKE '%' || rf_unaccent(lower('lodz')) || '%' ESCAPE '\'
ORDER BY (rf_unaccent(lower(coalesce(s.station_name,'') || ' ' || coalesce(s.callsign,'') || ' ' ||
                                coalesce(s.location_name,'') || ' ' || coalesce(s.permit_number,'')))
          LIKE rf_unaccent(lower('lodz')) || '%' ESCAPE '\') DESC,
         similarity(rf_unaccent(lower(coalesce(s.station_name,'') || ' ' || coalesce(s.callsign,'') || ' ' ||
                                           coalesce(s.location_name,'') || ' ' || coalesce(s.permit_number,''))),
                    rf_unaccent(lower('lodz'))) DESC,
         s.station_name COLLATE "pl-PL-x-icu" ASC NULLS LAST, s.id ASC
LIMIT 5;

\echo '=== external_operators (approx index expression): q=orange ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT id, name
FROM external_operators
WHERE rf_unaccent(lower(coalesce(name,'') || ' ' || coalesce(nip,'')))
      LIKE '%' || rf_unaccent(lower('orange')) || '%' ESCAPE '\'
ORDER BY (rf_unaccent(lower(coalesce(name,'') || ' ' || coalesce(nip,'')))
          LIKE rf_unaccent(lower('orange')) || '%' ESCAPE '\') DESC,
         similarity(rf_unaccent(lower(coalesce(name,'') || ' ' || coalesce(nip,''))),
                    rf_unaccent(lower('orange'))) DESC,
         name ASC NULLS LAST, id ASC
LIMIT 5;

\echo '=== external_equipment (approx index expression): q=radio ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT id, entity_name
FROM external_equipment
WHERE rf_unaccent(lower(coalesce(entity_name,'') || ' ' || coalesce(external_id,'')))
      LIKE '%' || rf_unaccent(lower('radio')) || '%' ESCAPE '\'
ORDER BY (rf_unaccent(lower(coalesce(entity_name,'') || ' ' || coalesce(external_id,'')))
          LIKE rf_unaccent(lower('radio')) || '%' ESCAPE '\') DESC,
         similarity(rf_unaccent(lower(coalesce(entity_name,'') || ' ' || coalesce(external_id,''))),
                    rf_unaccent(lower('radio'))) DESC,
         entity_name ASC NULLS LAST, id ASC
LIMIT 5;

\echo '=== broadcast_sites (approx index expression): q=lodz ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT id, name, city
FROM broadcast_sites s
WHERE rf_unaccent(lower(coalesce(s.name,'') || ' ' || coalesce(s.city,'')))
      LIKE '%' || rf_unaccent(lower('lodz')) || '%' ESCAPE '\'
ORDER BY (rf_unaccent(lower(coalesce(s.name,'') || ' ' || coalesce(s.city,'')))
          LIKE rf_unaccent(lower('lodz')) || '%' ESCAPE '\') DESC,
         similarity(rf_unaccent(lower(coalesce(s.name,'') || ' ' || coalesce(s.city,''))),
                    rf_unaccent(lower('lodz'))) DESC,
         lower(s.name) ASC NULLS LAST, s.id ASC
LIMIT 5;

\echo '=== amateur_nodes (approx index expression): q=krakow ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT id, callsign, name
FROM amateur_nodes n
WHERE rf_unaccent(lower(coalesce(n.callsign,'') || ' ' || coalesce(n.name,'')))
      LIKE '%' || rf_unaccent(lower('krakow')) || '%' ESCAPE '\'
ORDER BY (rf_unaccent(lower(coalesce(n.callsign,'') || ' ' || coalesce(n.name,'')))
          LIKE rf_unaccent(lower('krakow')) || '%' ESCAPE '\') DESC,
         similarity(rf_unaccent(lower(coalesce(n.callsign,'') || ' ' || coalesce(n.name,''))),
                    rf_unaccent(lower('krakow'))) DESC,
         n.callsign ASC NULLS LAST, n.id ASC
LIMIT 5;

\echo '=== bts_sites (approx index expression): q=orange (site_key/operator_key expression) ==='
EXPLAIN (ANALYZE, BUFFERS)
SELECT site_key, operator_key
FROM bts_sites
WHERE rf_unaccent(lower(coalesce(site_key,'') || ' ' || coalesce(operator_key,'')))
      LIKE '%' || rf_unaccent(lower('orange')) || '%' ESCAPE '\'
ORDER BY (rf_unaccent(lower(coalesce(site_key,'') || ' ' || coalesce(operator_key,'')))
          LIKE rf_unaccent(lower('orange')) || '%' ESCAPE '\') DESC,
         similarity(rf_unaccent(lower(coalesce(site_key,'') || ' ' || coalesce(operator_key,''))),
                    rf_unaccent(lower('orange'))) DESC,
         site_key ASC NULLS LAST
LIMIT 5;
SQL
