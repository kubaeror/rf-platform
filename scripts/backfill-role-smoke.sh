#!/usr/bin/env bash
# Prove that `api-server admin backfill-state` works as rf_maint without
# touching the main database: create a scratch database, migrate it, bootstrap
# the roles there, run the backfill as rf_maint, and drop the scratch database.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

: "${OWNER_DATABASE_URL:?OWNER_DATABASE_URL must be set}"
: "${RF_API_PASSWORD:?RF_API_PASSWORD must be set}"
: "${RF_INGESTOR_PASSWORD:?RF_INGESTOR_PASSWORD must be set}"
: "${RF_LIVE_PASSWORD:?RF_LIVE_PASSWORD must be set}"
: "${RF_WATCHDOG_PASSWORD:?RF_WATCHDOG_PASSWORD must be set}"
: "${RF_BACKUP_PASSWORD:?RF_BACKUP_PASSWORD must be set}"
: "${RF_MAINT_PASSWORD:?RF_MAINT_PASSWORD must be set}"
: "${RF_BTS_MATCHER_PASSWORD:?RF_BTS_MATCHER_PASSWORD must be set}"
: "${RF_WORKER_PASSWORD:?RF_WORKER_PASSWORD must be set}"
: "${RF_NETWORK_WORKER_PASSWORD:?RF_NETWORK_WORKER_PASSWORD must be set}"
: "${API_SERVER_BIN:?API_SERVER_BIN must be set to the api-server executable}"

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

if ! command -v sqlx >/dev/null 2>&1; then
  echo "sqlx not found; install sqlx-cli before running this smoke" >&2
  exit 1
fi
if [[ ! -x "$API_SERVER_BIN" ]]; then
  echo "API_SERVER_BIN must point to an executable api-server" >&2
  exit 1
fi
API_SERVER_BIN="$(cd -- "$(dirname -- "$API_SERVER_BIN")" && pwd)/$(basename -- "$API_SERVER_BIN")"

if ! parse_database_url "$OWNER_DATABASE_URL" owner; then
  exit 1
fi
export_pg_options owner
if [[ -z "$owner_USER" || -z "$owner_PASSWORD" ]]; then
  echo "OWNER_DATABASE_URL must include a user and password" >&2
  exit 1
fi

export RF_API_PASSWORD RF_INGESTOR_PASSWORD RF_LIVE_PASSWORD
export RF_WATCHDOG_PASSWORD RF_BACKUP_PASSWORD RF_MAINT_PASSWORD
export RF_BTS_MATCHER_PASSWORD RF_WORKER_PASSWORD RF_NETWORK_WORKER_PASSWORD

tmp_root="${TMPDIR:-/tmp/opencode}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-backfill-role.XXXXXX")"
scratch_db="rf_task5_backfill_$$_$(openssl rand -hex 4)"
scratch_owner_url="$(build_database_url \
  "$owner_HOST" "$owner_PORT" "$scratch_db" "$owner_USER" "$owner_PASSWORD" \
  "$owner_QUERY")"
scratch_maint_url="$(build_database_url \
  "$owner_HOST" "$owner_PORT" "$scratch_db" "rf_maint" "$RF_MAINT_PASSWORD" \
  "$owner_QUERY")"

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

run_owner_psql() {
  PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
  PGUSER="$owner_USER" PGPASSWORD="$owner_PASSWORD" \
    psql_conn "$@"
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM

  if [[ -n "$scratch_db" ]]; then
    run_owner_psql -q -v ON_ERROR_STOP=1 \
      -c "DROP DATABASE IF EXISTS \"$scratch_db\" WITH (FORCE)" \
      >/dev/null 2>&1 || true
  fi

  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

run_owner_psql -v ON_ERROR_STOP=1 -q \
  -c "CREATE DATABASE \"$scratch_db\"" >/dev/null
echo "created scratch database for the rf_maint backfill smoke"

(
  cd "$repo_root/backend"
  DATABASE_URL="$scratch_owner_url" sqlx migrate run \
    --source "$repo_root/backend/migrations" >/dev/null
)

OWNER_DATABASE_URL="$scratch_owner_url" \
  "$repo_root/scripts/bootstrap-db-roles.sh" >/dev/null

backfill_output="$(DATABASE_URL="$scratch_maint_url" \
  "$API_SERVER_BIN" admin backfill-state)"
if ! grep -Fq "backfilled state history" <<<"$backfill_output"; then
  echo "backfill as rf_maint did not report success: $backfill_output" >&2
  exit 1
fi

run_owner_psql -q -v ON_ERROR_STOP=1 \
  -c "DROP DATABASE IF EXISTS \"$scratch_db\" WITH (FORCE)" >/dev/null
scratch_db=""

echo "backfill as rf_maint in a scratch database: $backfill_output"
echo "backfill role smoke passed"
