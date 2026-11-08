#!/usr/bin/env bash
# Daily logical backup of the rf_platform PostGIS database.
#
# The connection URL is parsed with scripts/lib-db.sh and handed to pg_dump as
# scoped PG* variables, so the password never appears in argv or a log line.
# The dump is written in custom format with public-schema objects only. Keeping
# the schema filter makes the dump independent of local test schemas such as
# _sqlx_test and keeps the rf_backup-scoped read reproducible.
#
# With BACKUP_LOCAL_DIR set the dump is copied there (local/CI smoke); otherwise
# it is uploaded to the S3-compatible bucket at
# s3://$BACKUP_S3_BUCKET/$BACKUP_S3_PREFIX/rf-postgis-YYYY-MM-DD.dump and
# verified with head-object. BACKUP_HEALTHCHECK_URL is pinged last with a
# separate URL from the SeaweedFS job; a failed ping only warns because the
# backup itself already succeeded.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
lib_db=""
for candidate in \
  "$script_dir/lib-db.sh" \
  /usr/local/lib/rf/lib-db.sh \
  "$script_dir/../../scripts/lib-db.sh"; do
  if [[ -f "$candidate" ]]; then
    lib_db="$candidate"
    break
  fi
done
if [[ -z "$lib_db" ]]; then
  echo "backup-postgis: could not find lib-db.sh" >&2
  exit 1
fi
# shellcheck source=lib-db.sh
source "$lib_db"

fail() {
  echo "postgis backup failed: $*" >&2
  exit 1
}

require_python3 || exit 1
: "${BACKUP_DATABASE_URL:?BACKUP_DATABASE_URL must be set to the rf_backup connection string}"

if ! parse_database_url "$BACKUP_DATABASE_URL" backup; then
  exit 1
fi
export_pg_options backup
[[ -n "$backup_HOST" && -n "$backup_DB" ]] || fail "BACKUP_DATABASE_URL must include a host and database"
[[ -n "$backup_USER" && -n "$backup_PASSWORD" ]] || fail "BACKUP_DATABASE_URL must include a user and password"
if [[ "$backup_USER" != "rf_backup" ]]; then
  fail "BACKUP_DATABASE_URL must use the read-only rf_backup role, not $backup_USER"
fi

tmp_root="${TMPDIR:-/tmp}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-postgis-backup.XXXXXX")"

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

object_name="rf-postgis-$(date -u +%F).dump"
dump_file="$tmp_dir/$object_name"

# The host may not have a PostgreSQL 18 client. Fall back to the pinned client
# image on the host network, which is how the local smoke runs without psql.
pg_client_image="postgis/postgis:18-3.6"

host_client_is_v18() {
  local binary="$1" version
  command -v "$binary" >/dev/null 2>&1 || return 1
  version="$("$binary" --version 2>/dev/null || true)"
  version="${version##* }"
  version="${version%%.*}"
  [[ "$version" =~ ^[0-9]+$ ]] || return 1
  (( version >= 18 ))
}

run_pg_dump() {
  if host_client_is_v18 pg_dump; then
    pg_dump "$@"
  elif command -v docker >/dev/null 2>&1; then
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
      "$pg_client_image" pg_dump "$@"
  else
    fail "PostgreSQL 18 pg_dump is not installed and docker is unavailable"
  fi
}

PGHOST="$backup_HOST" PGPORT="$backup_PORT" PGDATABASE="$backup_DB" \
PGUSER="$backup_USER" PGPASSWORD="$backup_PASSWORD" \
  run_pg_dump --format=custom --no-owner --schema=public >"$dump_file"
[[ -s "$dump_file" ]] || fail "pg_dump produced an empty archive"
echo "dumped $backup_DB to a custom-format archive"

# Read the archive's table of contents and require the tables every valid
# platform dump must contain. A wrong database (for example an empty template
# or a mis-pointed BACKUP_DATABASE_URL) can still produce a non-empty archive;
# this check fails before upload so a useless dump never reaches the bucket.
list_dump_toc() {
  if host_client_is_v18 pg_restore; then
    pg_restore --list "$dump_file"
  elif command -v docker >/dev/null 2>&1; then
    docker run --rm -v "$tmp_dir:/work:ro" \
      "$pg_client_image" pg_restore --list "/work/$object_name"
  else
    fail "PostgreSQL 18 pg_restore is not installed and docker is unavailable"
  fi
}

toc_list="$tmp_dir/dump.list"
list_dump_toc >"$toc_list" || fail "could not read the dump table of contents"

require_toc_table() {
  local table="$1"
  if ! awk -v table="$table" \
    '$4 == "TABLE" && $5 == "public" && $6 == table { found = 1 } END { exit found ? 0 : 1 }' \
    "$toc_list"; then
    fail "dump table of contents is missing required table public.$table"
  fi
}

require_toc_table _sqlx_migrations
require_toc_table stations
echo "verified dump table of contents"

if [[ -n "${BACKUP_LOCAL_DIR:-}" ]]; then
  mkdir -p "$BACKUP_LOCAL_DIR"
  target="$BACKUP_LOCAL_DIR/$object_name"
  cp "$dump_file" "$target"
  [[ -s "$target" ]] || fail "local dump $target is empty"
  echo "wrote local backup $target"
else
  [[ -n "${BACKUP_S3_ENDPOINT:-}" ]] || fail "BACKUP_S3_ENDPOINT is required when BACKUP_LOCAL_DIR is unset"
  [[ -n "${BACKUP_S3_BUCKET:-}" ]] || fail "BACKUP_S3_BUCKET is required when BACKUP_LOCAL_DIR is unset"
  command -v aws >/dev/null 2>&1 || fail "aws CLI is required for S3 uploads"
  region="${BACKUP_S3_REGION:-${AWS_DEFAULT_REGION:-}}"
  [[ -n "$region" ]] || fail "BACKUP_S3_REGION or AWS_DEFAULT_REGION is required"
  prefix="${BACKUP_S3_PREFIX:-postgis}"
  key="$prefix/$object_name"

  aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
    s3 cp "$dump_file" "s3://$BACKUP_S3_BUCKET/$key"
  aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
    s3api head-object --bucket "$BACKUP_S3_BUCKET" --key "$key" >/dev/null
  echo "uploaded backup to s3://$BACKUP_S3_BUCKET/$key"
fi

if [[ -n "${BACKUP_HEALTHCHECK_URL:-}" ]]; then
  curl -fsS --max-time 10 "$BACKUP_HEALTHCHECK_URL" >/dev/null ||
    echo "backup healthcheck ping failed (postgis backup succeeded)" >&2
fi

echo "postgis backup completed"
