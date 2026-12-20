#!/usr/bin/env bash
# Daily logical backup of the rf_platform PostGIS database.
#
# The connection URL is parsed with scripts/lib-db.sh and handed to pg_dump as
# scoped PG* variables, so the password never appears in argv or a log line.
# The dump is written in custom format with public-schema objects only. Keeping
# the schema filter makes the dump independent of local test schemas such as
# _sqlx_test and keeps the rf_backup-scoped read reproducible.
#
# With BACKUP_LOCAL_DIR set the dump is written to a temporary file and renamed
# atomically (local/CI smoke); otherwise it is uploaded to the S3-compatible
# bucket at s3://$BACKUP_S3_BUCKET/$BACKUP_S3_PREFIX/rf-postgis-YYYY-MM-DD.dump
# and verified with `head-object --checksum-mode ENABLED`: ContentLength always,
# and a stored SHA-256 or CRC32 checksum when the endpoint returns one. An
# endpoint that rejects checksum mode gets one plain-HEAD fallback and a
# size-only verification warning. After the local write or S3 upload+verify
# succeeds, the script appends one SUCCESS row with the archive size to
# `backup_runs` through lib-status.sh (using BACKUP_DATABASE_URL as rf_backup).
# Any failure appends FAILED with a bounded, URL/password-redacted error and
# still exits non-zero; status recording failures are warning-only (fail-open).
# BACKUP_HEALTHCHECK_URL is pinged last with a separate URL from the SeaweedFS
# job; a failed ping only warns because the backup itself already succeeded.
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

lib_status=""
for candidate in "$script_dir/lib-status.sh" /usr/local/lib/rf/lib-status.sh; do
  if [[ -f "$candidate" ]]; then
    lib_status="$candidate"
    break
  fi
done
if [[ -z "$lib_status" ]]; then
  echo "backup-postgis: could not find lib-status.sh" >&2
  exit 1
fi
# shellcheck source=lib-status.sh
source "$lib_status"

backup_started_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
backup_finished_at=""
backup_recorded=0
backup_error=""
tmp_dir=""
local_partial=""

fail() {
  backup_error="$*"
  echo "postgis backup failed: $*" >&2
  exit 1
}

cleanup() {
  local status=$?
  set +e
  trap - EXIT INT TERM
  if (( status != 0 && backup_recorded == 0 )); then
    backup_finished_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    local error_message="$backup_error"
    if [[ -z "$error_message" ]]; then
      error_message="postgis backup failed with exit status $status"
    fi
    record_backup_run POSTGIS FAILED "$backup_started_at" \
      "$backup_finished_at" "" "$error_message" || true
  fi
  if [[ -n "$tmp_dir" ]]; then
    rm -rf "$tmp_dir"
  fi
  if [[ -n "$local_partial" ]]; then
    rm -f "$local_partial"
  fi
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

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

object_name="rf-postgis-$(date -u +%F).dump"
dump_file="$tmp_dir/$object_name"
lock_wait_timeout="${BACKUP_LOCK_WAIT_TIMEOUT:-60s}"

# The host may not have a PostgreSQL 18 client. Fall back to the production
# PostGIS image, pinned by the same digest as docker-compose.yml, on the host
# network; this is how the local smoke runs without psql.
pg_client_image="postgis/postgis:18-3.7@sha256:7ef5be7f9886f2e5d47862ab9beb1f69e773e72d0148efaf77354784ed532142"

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
  run_pg_dump --format=custom --no-owner --schema=public --no-tablespaces \
    --lock-wait-timeout="$lock_wait_timeout" >"$dump_file"
[[ -s "$dump_file" ]] || fail "pg_dump produced an empty archive"
# Measure the archive now while it is readable; a mocked/offline S3 verifier may
# deliberately make the source unreadable after upload to prove verification
# uses ContentLength rather than re-reading the whole file.
dump_size_bytes="$(wc -c <"$dump_file" | tr -d '[:space:]')"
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

# Upload with a full-object CRC32 so the endpoint stores a checksum the
# verifier can compare. SeaweedFS and older gateways may reject checksum
# headers; retry without one and let verification fall back to ContentLength.
# AWS CLI v2 would otherwise add its own default CRC64NVME request checksum, so
# the retry forces both checksum settings to `when_required`.
upload_object() {
  local source="$1" destination="$2"
  if aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
    s3 cp "$source" "$destination" --checksum-algorithm CRC32; then
    return 0
  fi
  echo "warning: S3 endpoint rejected --checksum-algorithm CRC32; retrying without an explicit checksum" >&2
  AWS_REQUEST_CHECKSUM_CALCULATION=when_required \
    AWS_RESPONSE_CHECKSUM_VALIDATION=when_required \
    aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
    s3 cp "$source" "$destination"
}

# Read the uploaded object back and compare its size, plus any full-object
# checksum the endpoint stored, with the local file. A successful `s3 cp` only
# proves the request completed, not that the object in the bucket is the dump
# we made. Multipart (`...-N`) checksums are composite and cannot be compared
# with a whole-file digest; they are ignored rather than treated as a mismatch.
verify_s3_object() {
  local key="$1" file="$2" head_file head_err
  head_file="$(mktemp "$tmp_dir/head.XXXXXX")"
  head_err="$(mktemp "$tmp_dir/head-err.XXXXXX")"
  if ! aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
    s3api head-object --bucket "$BACKUP_S3_BUCKET" --key "$key" \
    --checksum-mode ENABLED --output json >"$head_file" 2>"$head_err"; then
    if ! grep -Eqi 'checksum|not implemented|unsupported|unknown parameter' "$head_err"; then
      rm -f "$head_file" "$head_err"
      fail "could not read back s3://$BACKUP_S3_BUCKET/$key"
    fi
    echo "warning: S3 endpoint rejected --checksum-mode ENABLED; retrying plain head-object and verifying ContentLength only" >&2
    if ! aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
      s3api head-object --bucket "$BACKUP_S3_BUCKET" --key "$key" \
      --output json >"$head_file" 2>>"$head_err"; then
      rm -f "$head_file" "$head_err"
      fail "could not read back s3://$BACKUP_S3_BUCKET/$key"
    fi
  fi
  rm -f "$head_err"
  if ! python3 - "$head_file" "$file" <<'PY'
import base64
import hashlib
import json
import os
import sys
import zlib

with open(sys.argv[1], encoding="utf-8") as handle:
    head = json.load(handle)
path = sys.argv[2]
size = os.path.getsize(path)
expected = head.get("ContentLength")
if expected is None:
    sys.exit("S3 head-object response has no ContentLength")
if int(expected) != size:
    sys.exit(f"S3 object is {expected} bytes, local file is {size} bytes")


def multipart(value):
    # AWS appends "-<part count>" to composite multipart checksums.
    parts = value.rsplit("-", 1)
    return len(parts) == 2 and parts[1].isdigit()


sha_value = head.get("ChecksumSHA256")
crc_value = head.get("ChecksumCRC32")
sha_expected = sha_value if sha_value and not multipart(sha_value) else None
crc_expected = crc_value if crc_value and not multipart(crc_value) else None
ignored = [
    name
    for name, value in (("ChecksumSHA256", sha_value), ("ChecksumCRC32", crc_value))
    if value and multipart(value)
]
if sha_expected is None and crc_expected is None:
    if ignored:
        print(
            f"note: ignoring composite multipart checksum(s): {', '.join(ignored)}",
            file=sys.stderr,
        )
    # ContentLength already matched and there is no full-object checksum to
    # compare, so avoid reading the whole file for a digest.
    sys.exit(0)

sha = hashlib.sha256() if sha_expected else None
crc = 0 if crc_expected else None
with open(path, "rb") as handle:
    while chunk := handle.read(1024 * 1024):
        if sha is not None:
            sha.update(chunk)
        if crc is not None:
            crc = zlib.crc32(chunk, crc)
if sha_expected:
    digest = base64.b64encode(sha.digest()).decode("ascii")
    if digest != sha_expected:
        sys.exit("S3 ChecksumSHA256 does not match the local file")
if crc_expected:
    digest = base64.b64encode((crc & 0xFFFFFFFF).to_bytes(4, "big")).decode("ascii")
    if digest != crc_expected:
        sys.exit("S3 ChecksumCRC32 does not match the local file")
PY
  then
    rm -f "$head_file"
    fail "S3 object verification failed for s3://$BACKUP_S3_BUCKET/$key"
  fi
  rm -f "$head_file"
}

if [[ -n "${BACKUP_LOCAL_DIR:-}" ]]; then
  mkdir -p "$BACKUP_LOCAL_DIR"
  target="$BACKUP_LOCAL_DIR/$object_name"
  local_partial="$(mktemp "$BACKUP_LOCAL_DIR/.$object_name.XXXXXX")"
  cp "$dump_file" "$local_partial"
  [[ -s "$local_partial" ]] || fail "local dump $target is empty"
  mv -f "$local_partial" "$target"
  local_partial=""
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

  upload_object "$dump_file" "s3://$BACKUP_S3_BUCKET/$key"
  verify_s3_object "$key" "$dump_file"
  echo "uploaded and verified backup at s3://$BACKUP_S3_BUCKET/$key"
fi

if [[ -n "${BACKUP_HEALTHCHECK_URL:-}" ]]; then
  curl -fsS --max-time 10 "$BACKUP_HEALTHCHECK_URL" >/dev/null ||
    echo "backup healthcheck ping failed (postgis backup succeeded)" >&2
fi

backup_finished_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
record_backup_run POSTGIS SUCCESS "$backup_started_at" "$backup_finished_at" \
  "$dump_size_bytes" ""
backup_recorded=1

echo "postgis backup completed"
