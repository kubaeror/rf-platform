#!/usr/bin/env bash
# End-to-end backup/restore smoke: create a migrated source database, seed one
# station, dump it as rf_backup, restore into a second scratch database, run
# the schema and constraint checks, assert the seeded row survived, then drop
# all scratch databases. A third empty database proves that a dump without the
# required tables fails before upload, and a second restore into the non-empty
# target proves the RESTORE_ALLOW_NONEMPTY guard. Backup status recording is
# also asserted for PostGIS and SeaweedFS (SUCCESS with size, FAILED on error,
# error truncation/redaction, and fail-open when the status insert is denied).
# No S3 endpoint is required; the local target stands in for the object store.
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
# shellcheck source=../deploy/backup/lib-status.sh
source "$repo_root/deploy/backup/lib-status.sh"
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
GRANT INSERT ON TABLE backup_runs TO rf_backup;
GRANT USAGE, SELECT ON SEQUENCE backup_runs_id_seq TO rf_backup;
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

# Backup status recording: a fully verified local dump appends one SUCCESS row
# with the measured archive size.
dump_size="$(wc -c <"$dump_file" | tr -d '[:space:]')"
postgis_status="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 -c \
  "SELECT backup_kind || '|' || status || '|' || COALESCE(size_bytes::text, '') \
   FROM backup_runs WHERE backup_kind = 'POSTGIS' ORDER BY id DESC LIMIT 1")"
if [[ "$postgis_status" != "POSTGIS|SUCCESS|$dump_size" ]]; then
  echo "PostGIS backup status row mismatch: expected POSTGIS|SUCCESS|$dump_size, got ${postgis_status:-none}" >&2
  exit 1
fi
echo "PostGIS backup recorded SUCCESS with $dump_size bytes"

# A failed backup (local target cannot be created) must append FAILED with a
# safe error message while still exiting non-zero.
not_a_dir="$tmp_dir/local-not-a-dir"
: >"$not_a_dir"
if BACKUP_DATABASE_URL="$backup_role_url" \
  BACKUP_LOCAL_DIR="$not_a_dir/subdir" \
  "$repo_root/deploy/backup/backup-postgis.sh" \
  >"$tmp_dir/postgis-fail.log" 2>&1; then
  echo "backup-postgis.sh succeeded with an unwritable local target" >&2
  exit 1
fi
postgis_failed="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 -c \
  "SELECT status || '|' || COALESCE(error, '') \
   FROM backup_runs WHERE backup_kind = 'POSTGIS' ORDER BY id DESC LIMIT 1")"
if [[ "$postgis_failed" != FAILED\|* || "${postgis_failed#FAILED|}" == "" ]]; then
  echo "PostGIS failed backup did not record FAILED with an error: ${postgis_failed:-none}" >&2
  exit 1
fi
if grep -Fq "$RF_BACKUP_PASSWORD" "$tmp_dir/postgis-fail.log" ||
  grep -Eq 'postgres(ql)?://' "$tmp_dir/postgis-fail.log" ||
  [[ "${postgis_failed#FAILED|}" == *"$RF_BACKUP_PASSWORD"* ]] ||
  [[ "${postgis_failed#FAILED|}" == *"postgres://"* ]]; then
  echo "failed PostGIS backup leaked a URL or password" >&2
  exit 1
fi

# SeaweedFS SUCCESS/FAILED recording uses the same append-only status helper.
seaweed_data="$tmp_dir/seaweed-data"
seaweed_local="$tmp_dir/seaweed-local"
mkdir -p "$seaweed_data" "$seaweed_local"
printf 'volume-data\n' >"$seaweed_data/17.dat"
BACKUP_DATABASE_URL="$backup_role_url" \
  SEAWEEDFS_DATA_DIR="$seaweed_data" \
  BACKUP_LOCAL_DIR="$seaweed_local" \
  "$repo_root/deploy/backup/backup-seaweedfs.sh" >/dev/null
seaweed_archive="$(find "$seaweed_local" -maxdepth 1 -type f -name 'seaweedfs-*.tgz' -print -quit)"
if [[ -z "$seaweed_archive" || ! -s "$seaweed_archive" ]]; then
  echo "backup-seaweedfs.sh did not produce an archive during status smoke" >&2
  exit 1
fi
seaweed_size="$(wc -c <"$seaweed_archive" | tr -d '[:space:]')"
seaweed_status="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 -c \
  "SELECT backup_kind || '|' || status || '|' || COALESCE(size_bytes::text, '') \
   FROM backup_runs WHERE backup_kind = 'SEAWEEDFS' ORDER BY id DESC LIMIT 1")"
if [[ "$seaweed_status" != "SEAWEEDFS|SUCCESS|$seaweed_size" ]]; then
  echo "SeaweedFS backup status row mismatch: expected SEAWEEDFS|SUCCESS|$seaweed_size, got ${seaweed_status:-none}" >&2
  exit 1
fi

seaweed_empty="$tmp_dir/seaweed-empty"
mkdir -p "$seaweed_empty"
if BACKUP_DATABASE_URL="$backup_role_url" \
  SEAWEEDFS_DATA_DIR="$seaweed_empty" \
  BACKUP_LOCAL_DIR="$tmp_dir/seaweed-empty-out" \
  "$repo_root/deploy/backup/backup-seaweedfs.sh" \
  >"$tmp_dir/seaweed-fail.log" 2>&1; then
  echo "backup-seaweedfs.sh accepted an empty data directory" >&2
  exit 1
fi
seaweed_failed="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 -c \
  "SELECT status || '|' || COALESCE(error, '') \
   FROM backup_runs WHERE backup_kind = 'SEAWEEDFS' ORDER BY id DESC LIMIT 1")"
if [[ "$seaweed_failed" != FAILED\|* || "${seaweed_failed#FAILED|}" != *"empty or mis-mounted"* ]]; then
  echo "SeaweedFS failed backup did not record a safe FAILED error: ${seaweed_failed:-none}" >&2
  exit 1
fi

# lib-status redacts URLs/credentials and truncates error text to 1000 chars.
long_error="password=hidden-secret postgres://rf_backup:${RF_BACKUP_PASSWORD}@db.example/rf_platform"
long_error="$long_error $(printf 'x%.0s' $(seq 1 1300))"
(
  BACKUP_DATABASE_URL="$backup_role_url"
  export BACKUP_DATABASE_URL
  record_backup_run POSTGIS FAILED "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "" "$long_error" 2>"$tmp_dir/status-record.log"
)
sanitized_error="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 -c \
  "SELECT COALESCE(error, '') FROM backup_runs \
   WHERE backup_kind = 'POSTGIS' AND status = 'FAILED' ORDER BY id DESC LIMIT 1")"
if [[ "${#sanitized_error}" -gt 1000 || -z "$sanitized_error" ]] ||
  [[ "$sanitized_error" == *"$RF_BACKUP_PASSWORD"* ]] ||
  [[ "$sanitized_error" == *"hidden-secret"* ]] ||
  [[ "$sanitized_error" == *"postgres://"* ]] ||
  [[ "$sanitized_error" != *"[redacted-url]"* ]]; then
  echo "lib-status did not truncate/redact the error safely (length ${#sanitized_error})" >&2
  exit 1
fi

# Fail-open: when the status insert is denied, the backup still succeeds, logs
# a warning, and preserves exit status 0.
run_db_psql "$source_db" -q -v ON_ERROR_STOP=1 \
  -c "REVOKE INSERT ON TABLE backup_runs FROM rf_backup" >/dev/null
rows_before="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 \
  -c "SELECT count(*) FROM backup_runs")"
if ! BACKUP_DATABASE_URL="$backup_role_url" \
  BACKUP_LOCAL_DIR="$tmp_dir/failopen-out" \
  "$repo_root/deploy/backup/backup-postgis.sh" \
  >"$tmp_dir/failopen.log" 2>&1; then
  echo "backup-postgis.sh failed when status recording was denied (not fail-open)" >&2
  cat "$tmp_dir/failopen.log" >&2
  exit 1
fi
if ! grep -Fq "warning: backup status not recorded" "$tmp_dir/failopen.log"; then
  echo "fail-open backup did not log a status recording warning" >&2
  cat "$tmp_dir/failopen.log" >&2
  exit 1
fi
rows_after="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 \
  -c "SELECT count(*) FROM backup_runs")"
if [[ "$rows_before" != "$rows_after" ]]; then
  echo "status row was inserted despite denied INSERT privilege" >&2
  exit 1
fi
if [[ -z "$(find "$tmp_dir/failopen-out" -maxdepth 1 -type f -name 'rf-postgis-*.dump' -print -quit)" ]]; then
  echo "fail-open backup did not produce a dump" >&2
  exit 1
fi

# Fail-open must also preserve a failing backup's non-zero exit status while
# logging the warning, even when the status INSERT is denied.
if BACKUP_DATABASE_URL="$backup_role_url" \
  BACKUP_LOCAL_DIR="$not_a_dir/subdir" \
  "$repo_root/deploy/backup/backup-postgis.sh" \
  >"$tmp_dir/failopen-fail.log" 2>&1; then
  echo "backup-postgis.sh returned success on a failing backup with status INSERT revoked" >&2
  cat "$tmp_dir/failopen-fail.log" >&2
  exit 1
fi
if ! grep -Fq "warning: backup status not recorded" "$tmp_dir/failopen-fail.log"; then
  echo "failing fail-open backup did not log a status recording warning" >&2
  cat "$tmp_dir/failopen-fail.log" >&2
  exit 1
fi
rows_after_failure="$(run_db_psql "$source_db" -Atq -v ON_ERROR_STOP=1 \
  -c "SELECT count(*) FROM backup_runs")"
if [[ "$rows_after" != "$rows_after_failure" ]]; then
  echo "failing backup inserted a status row despite denied INSERT privilege" >&2
  exit 1
fi
echo "backup status recording and fail-open behavior passed"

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
