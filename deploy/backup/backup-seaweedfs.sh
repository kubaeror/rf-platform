#!/usr/bin/env bash
# Archive the SeaweedFS data volume and upload it next to the PostGIS dumps.
#
# IMPORTANT: a tar of a live volume is not a consistent snapshot. Stop the
# SeaweedFS service (or take a filesystem/volume snapshot and archive that)
# before running this. The script cannot quiesce the writer by itself.
#
# The archive is written as seaweedfs-YYYY-MM-DD.tgz to BACKUP_LOCAL_DIR when
# set (via a temporary file and atomic rename), otherwise to
# s3://$BACKUP_S3_BUCKET/$BACKUP_S3_PREFIX/seaweedfs-YYYY-MM-DD.tgz and verified
# with `head-object --checksum-mode ENABLED`: ContentLength always, and a
# stored SHA-256 or CRC32 checksum when the endpoint returns one. An endpoint
# that rejects checksum mode gets one plain-HEAD fallback and a size-only
# verification warning. Set BACKUP_HEALTHCHECK_URL to a separate
# healthcheck URL for this job (one per backup job; never reuse the PostGIS
# URL) so an external monitor alerts when either backup stops running. A failed
# ping only warns because the backup itself already succeeded. After the local
# write or S3 upload+verify succeeds, the script appends one SUCCESS row with
# the archive size to `backup_runs` through lib-status.sh (using
# BACKUP_DATABASE_URL as rf_backup); failures append FAILED with a bounded,
# URL/password-redacted error and still exit non-zero. Status recording is
# warning-only/fail-open.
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
  echo "backup-seaweedfs: could not find lib-db.sh" >&2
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
  echo "backup-seaweedfs: could not find lib-status.sh" >&2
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
  echo "seaweedfs backup failed: $*" >&2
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
      error_message="seaweedfs backup failed with exit status $status"
    fi
    record_backup_run SEAWEEDFS FAILED "$backup_started_at" \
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

: "${SEAWEEDFS_DATA_DIR:=/data}"

tmp_root="${TMPDIR:-/tmp}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-seaweedfs-backup.XXXXXX")"

[[ -d "$SEAWEEDFS_DATA_DIR" ]] || fail "SEAWEEDFS_DATA_DIR is not a directory: $SEAWEEDFS_DATA_DIR"

# Refuse an empty or mis-mounted volume before creating the archive. Uploading a
# tar of an empty directory would look like a successful backup and could hide a
# missing volume mount until the next restore drill. SeaweedFS stores objects
# inside volume files (*.dat/*.idx) or the filer LevelDB, so any regular file is
# sufficient evidence that the volume was mounted.
if ! find "$SEAWEEDFS_DATA_DIR" -type f -print -quit | grep -q .; then
  fail "SEAWEEDFS_DATA_DIR contains no regular files; refusing to back up an empty or mis-mounted volume"
fi

object_name="seaweedfs-$(date -u +%F).tgz"
archive="$tmp_dir/$object_name"

# -C makes the archive paths relative to the data root, so a restore can be
# unpacked with `tar -C /data -xzf ...` without a leading directory component.
tar -C "$SEAWEEDFS_DATA_DIR" -czf "$archive" .
[[ -s "$archive" ]] || fail "tar produced an empty archive"
# Measure the archive now while it is readable; a mocked/offline S3 verifier may
# deliberately make the source unreadable after upload to prove verification
# uses ContentLength rather than re-reading the whole file.
archive_size_bytes="$(wc -c <"$archive" | tr -d '[:space:]')"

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

# Compare the uploaded object's size (and any full-object checksum) with the
# local archive. A successful `s3 cp` only proves the request completed.
# Multipart (`...-N`) checksums are composite and cannot be compared with a
# whole-file digest; they are ignored rather than treated as a mismatch.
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
  cp "$archive" "$local_partial"
  [[ -s "$local_partial" ]] || fail "local archive $target is empty"
  mv -f "$local_partial" "$target"
  local_partial=""
  [[ -s "$target" ]] || fail "local archive $target is empty"
  echo "wrote local backup $target"
else
  [[ -n "${BACKUP_S3_ENDPOINT:-}" ]] || fail "BACKUP_S3_ENDPOINT is required when BACKUP_LOCAL_DIR is unset"
  [[ -n "${BACKUP_S3_BUCKET:-}" ]] || fail "BACKUP_S3_BUCKET is required when BACKUP_LOCAL_DIR is unset"
  command -v aws >/dev/null 2>&1 || fail "aws CLI is required for S3 uploads"
  command -v python3 >/dev/null 2>&1 ||
    fail "python3 is required to verify the uploaded S3 object"
  region="${BACKUP_S3_REGION:-${AWS_DEFAULT_REGION:-}}"
  [[ -n "$region" ]] || fail "BACKUP_S3_REGION or AWS_DEFAULT_REGION is required"
  prefix="${BACKUP_S3_PREFIX:-seaweedfs}"
  key="$prefix/$object_name"

  upload_object "$archive" "s3://$BACKUP_S3_BUCKET/$key"
  verify_s3_object "$key" "$archive"
  echo "uploaded and verified backup at s3://$BACKUP_S3_BUCKET/$key"
fi

if [[ -n "${BACKUP_HEALTHCHECK_URL:-}" ]]; then
  curl -fsS --max-time 10 "$BACKUP_HEALTHCHECK_URL" >/dev/null ||
    echo "backup healthcheck ping failed (seaweedfs backup succeeded)" >&2
fi

backup_finished_at="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
record_backup_run SEAWEEDFS SUCCESS "$backup_started_at" "$backup_finished_at" \
  "$archive_size_bytes" ""
backup_recorded=1

echo "seaweedfs backup completed"
