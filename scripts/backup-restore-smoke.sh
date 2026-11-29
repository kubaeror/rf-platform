#!/usr/bin/env bash
# End-to-end backup/restore smoke: create a migrated source database, seed one
# station, dump it as rf_backup, restore into a second scratch database, run
# the schema and constraint checks, assert the seeded row survived, then drop
# all scratch databases. A third empty database proves that a dump without the
# required tables fails before upload, and a second restore into the non-empty
# target proves the RESTORE_ALLOW_NONEMPTY guard. No S3 endpoint is required;
# the local target stands in for the object store.
#
# Required environment:
#   OWNER_DATABASE_URL  owner/migration connection string (CREATE DATABASE, DDL)
#   RF_BACKUP_PASSWORD  password for the read-only rf_backup role
#
# sqlx-cli must be on PATH. If psql/pg_dump are not installed, the scripts use
# the pinned PostgreSQL 18 client image on the host network.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

: "${OWNER_DATABASE_URL:?OWNER_DATABASE_URL must be set}"
: "${RF_BACKUP_PASSWORD:?RF_BACKUP_PASSWORD must be set}"

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

if ! command -v sqlx >/dev/null 2>&1; then
  echo "sqlx not found; install sqlx-cli before running this smoke" >&2
  exit 1
fi

# The committed copy keeps the backup image self-contained. Fail loudly if a
# change to the shared helper was not copied into deploy/backup.
if ! cmp -s "$repo_root/scripts/lib-db.sh" "$repo_root/deploy/backup/lib-db.sh"; then
  echo "deploy/backup/lib-db.sh is out of sync with scripts/lib-db.sh" >&2
  exit 1
fi

if ! parse_database_url "$OWNER_DATABASE_URL" owner; then
  exit 1
fi
export_pg_options owner
if [[ -z "$owner_HOST" || -z "$owner_DB" || -z "$owner_USER" || -z "$owner_PASSWORD" ]]; then
  echo "OWNER_DATABASE_URL must include a host, database, user, and password" >&2
  exit 1
fi

tmp_root="${TMPDIR:-/tmp/opencode}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-backup-restore-smoke.XXXXXX")"
local_dir="$tmp_dir/dumps"
mkdir -p "$local_dir"

suffix="$$_$(openssl rand -hex 4)"
source_db="rf_backup_src_$suffix"
restore_db="rf_backup_dst_$suffix"
empty_db="rf_backup_empty_$suffix"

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
      postgis/postgis:18-3.7@sha256:57e61cca60b05756e56da5979c23f8360c13d3eb18d1cfbd9e44c467c5926c87 \
      psql -X "$@"
  fi
}

# Run a psql invocation against a specific scratch database as the owner.
run_db_psql() {
  local db="$1"
  shift
  PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$db" \
  PGUSER="$owner_USER" PGPASSWORD="$owner_PASSWORD" \
    psql_conn "$@"
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM

  for db in "$restore_db" "$source_db" "$empty_db"; do
    [[ -n "$db" ]] || continue
    PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
    PGUSER="$owner_USER" PGPASSWORD="$owner_PASSWORD" \
      psql_conn -q -v ON_ERROR_STOP=1 \
        -c "DROP DATABASE IF EXISTS \"$db\" WITH (FORCE)" >/dev/null 2>&1 || true
  done
  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Fail before creating scratch databases when the read-only role has not been
# bootstrapped in this cluster. The smoke can create its own scratch databases
# but must not invent a cluster role: that would hide a broken bootstrap step in
# CI or deployment.
if [[ "$(run_db_psql "$owner_DB" -Atq -v ON_ERROR_STOP=1 \
  -c "SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup'")" != "1" ]]; then
  echo "rf_backup role is missing; run scripts/bootstrap-db-roles.sh against this cluster first" >&2
  exit 1
fi

create_database() {
  local db="$1"
  PGHOST="$owner_HOST" PGPORT="$owner_PORT" PGDATABASE="$owner_DB" \
  PGUSER="$owner_USER" PGPASSWORD="$owner_PASSWORD" \
    psql_conn -q -v ON_ERROR_STOP=1 \
      -c "CREATE DATABASE \"$db\"" >/dev/null
}

source_owner_url="$(build_database_url \
  "$owner_HOST" "$owner_PORT" "$source_db" "$owner_USER" "$owner_PASSWORD" \
  "$owner_QUERY")"
restore_owner_url="$(build_database_url \
  "$owner_HOST" "$owner_PORT" "$restore_db" "$owner_USER" "$owner_PASSWORD" \
  "$owner_QUERY")"
backup_role_url="$(build_database_url \
  "$owner_HOST" "$owner_PORT" "$source_db" "rf_backup" "$RF_BACKUP_PASSWORD" \
  "$owner_QUERY")"
empty_role_url="$(build_database_url \
  "$owner_HOST" "$owner_PORT" "$empty_db" "rf_backup" "$RF_BACKUP_PASSWORD" \
  "$owner_QUERY")"

echo "creating source, destination, and empty scratch databases"
create_database "$source_db"
create_database "$restore_db"
create_database "$empty_db"

(
  cd "$repo_root/backend"
  DATABASE_URL="$source_owner_url" sqlx migrate run \
    --source "$repo_root/backend/migrations" >/dev/null
)
echo "applied migrations to $source_db"

run_db_psql "$source_db" -q -v ON_ERROR_STOP=1 \
  <"$repo_root/scripts/check-constraints.sql" >/dev/null

# Seed one station so the dump has data whose survival can be asserted after
# the restore. The AFTER INSERT trigger also records its state-history row.
run_db_psql "$source_db" -q -v ON_ERROR_STOP=1 >/dev/null <<'SQL'
INSERT INTO stations (
    business_key, source_type, station_kind, station_name, location,
    location_precision, status, row_hash
)
VALUES (
    repeat('4', 64), 'BACKUP_SMOKE', 'FB', 'Backup Smoke Station',
    ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
    'EXACT', 'ACTIVE', repeat('5', 64)
);
SQL

# The backup job connects with the read-only role. Grant it just enough on the
# scratch database to dump every public table and sequence.
run_db_psql "$source_db" -q -v ON_ERROR_STOP=1 >/dev/null <<SQL
GRANT CONNECT ON DATABASE "$source_db" TO rf_backup;
GRANT USAGE ON SCHEMA public TO rf_backup;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO rf_backup;
GRANT SELECT ON ALL SEQUENCES IN SCHEMA public TO rf_backup;
SQL

echo "running backup-postgis.sh with a local target"
BACKUP_DATABASE_URL="$backup_role_url" \
  BACKUP_LOCAL_DIR="$local_dir" \
  "$repo_root/deploy/backup/backup-postgis.sh" >/dev/null

dump_file="$(find "$local_dir" -maxdepth 1 -type f -name 'rf-postgis-*.dump' -print -quit)"
if [[ -z "$dump_file" || ! -s "$dump_file" ]]; then
  echo "backup-postgis.sh did not produce a non-empty dump in $local_dir" >&2
  exit 1
fi
if find "$local_dir" -maxdepth 1 -type f -name '.rf-postgis-*' -print -quit | grep -q .; then
  echo "backup-postgis.sh left a partial local dump behind" >&2
  exit 1
fi

# A dump of a wrong or empty database must fail the required-table TOC check
# before any local copy or upload is attempted.
run_db_psql "$empty_db" -q -v ON_ERROR_STOP=1 >/dev/null <<SQL
GRANT CONNECT ON DATABASE "$empty_db" TO rf_backup;
GRANT USAGE ON SCHEMA public TO rf_backup;
SQL
if BACKUP_DATABASE_URL="$empty_role_url" BACKUP_LOCAL_DIR="$tmp_dir/empty-out" \
  "$repo_root/deploy/backup/backup-postgis.sh" \
  >"$tmp_dir/empty-backup.log" 2>&1; then
  echo "backup-postgis.sh accepted a dump without required tables" >&2
  exit 1
fi
if ! grep -Fq "missing required table" "$tmp_dir/empty-backup.log"; then
  echo "empty-database backup did not fail on the table-of-contents check" >&2
  cat "$tmp_dir/empty-backup.log" >&2
  exit 1
fi
if find "$tmp_dir/empty-out" -maxdepth 1 -type f -print -quit 2>/dev/null | grep -q .; then
  echo "empty-database backup wrote a local dump before failing" >&2
  exit 1
fi

echo "running restore-postgis.sh into $restore_db"
RESTORE_DATABASE_URL="$restore_owner_url" \
  RESTORE_SOURCE="$dump_file" \
  RESTORE_CONFIRM=restore \
  RESTORE_CHECK_DIR="$repo_root/scripts" \
  "$repo_root/deploy/backup/restore-postgis.sh" >/dev/null

# The restore script already ran both checks; rerun them here so the smoke
# proves the restored database independently of that script's exit path.
run_db_psql "$restore_db" -q -v ON_ERROR_STOP=1 \
  <"$repo_root/scripts/check-schema.sql" >/dev/null
run_db_psql "$restore_db" -q -v ON_ERROR_STOP=1 \
  <"$repo_root/scripts/check-constraints.sql" >/dev/null

# A second restore into the now non-empty database must be refused unless the
# operator explicitly sets RESTORE_ALLOW_NONEMPTY=1.
if RESTORE_DATABASE_URL="$restore_owner_url" \
  RESTORE_SOURCE="$dump_file" \
  RESTORE_CONFIRM=restore \
  RESTORE_CHECK_DIR="$repo_root/scripts" \
  "$repo_root/deploy/backup/restore-postgis.sh" \
  >"$tmp_dir/nonempty-restore.log" 2>&1; then
  echo "restore-postgis.sh accepted a non-empty target without RESTORE_ALLOW_NONEMPTY" >&2
  exit 1
fi
if ! grep -Fq "already contains" "$tmp_dir/nonempty-restore.log"; then
  echo "non-empty restore refusal did not explain the target state" >&2
  cat "$tmp_dir/nonempty-restore.log" >&2
  exit 1
fi

restored_rows="$(run_db_psql "$restore_db" -At -v ON_ERROR_STOP=1 \
  -c "SELECT count(*) FROM stations WHERE business_key = repeat('4', 64)")"
if [[ "$restored_rows" != "1" ]]; then
  echo "seeded station did not survive the restore (found ${restored_rows:-0})" >&2
  exit 1
fi

history_rows="$(run_db_psql "$restore_db" -At -v ON_ERROR_STOP=1 \
  -c "SELECT count(*) FROM station_state_history WHERE station_id = (SELECT id FROM stations WHERE business_key = repeat('4', 64))")"
if [[ "$history_rows" -lt 1 ]]; then
  echo "seeded station has no state-history row after the restore" >&2
  exit 1
fi

echo "seeded station and its history survived the restore"
echo "backup/restore smoke passed"
