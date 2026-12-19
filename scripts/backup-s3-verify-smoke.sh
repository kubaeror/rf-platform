#!/usr/bin/env bash
# Offline smoke for the S3 upload/verification path in the backup scripts.
#
# A fake `aws` CLI and fake `pg_dump`/`pg_restore` let this run without an S3
# endpoint or a database. It covers both backup scripts and the full-object
# CRC32 checksum that `--checksum-algorithm CRC32` stores:
#   1. matching ContentLength + CRC32 succeeds, with `head-object` requesting
#      `--checksum-mode ENABLED`;
#   2. a ContentLength mismatch fails;
#   3. a CRC32 mismatch fails;
#   4. a composite multipart (`...-N`) checksum is non-comparable and passes;
#   5. a SeaweedFS-style endpoint rejecting the checksum header and checksum
#      mode falls back to a plain upload (with default checksums disabled) and
#      a plain head-object with size-only verification.
set -euo pipefail
umask 077

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
backup_postgis="$repo_root/deploy/backup/backup-postgis.sh"
backup_seaweedfs="$repo_root/deploy/backup/backup-seaweedfs.sh"

tmp_root="${TMPDIR:-/tmp/opencode}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-backup-s3-smoke.XXXXXX")"
fake_bin="$tmp_dir/bin"
state="$tmp_dir/state"
data_dir="$tmp_dir/data"
mkdir -p "$fake_bin" "$state" "$data_dir"
printf 'volume-data\n' >"$data_dir/17.dat"

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

command -v python3 >/dev/null 2>&1 || {
  echo "python3 is required for the backup S3 verification smoke" >&2
  exit 1
}

fail() {
  echo "backup S3 verification smoke failed: $*" >&2
  exit 1
}

reset_state() {
  rm -rf "$state"
  mkdir -p "$state"
  : >"$state/calls.log"
}

cat >"$fake_bin/aws" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
args=("$@")
while [[ ${#args[@]} -ge 2 ]]; do
  case "${args[0]}" in
    --endpoint-url|--region|--output|--query)
      args=("${args[@]:2}")
      ;;
    *)
      break
      ;;
  esac
done
service="${args[0]:-}"
sub="${args[1]:-}"
case "$service" in
  s3)
    [[ "$sub" == "cp" ]] || exit 2
    rest=("${args[@]:2}")
    algorithm=""
    positional=()
    while [[ ${#rest[@]} -gt 0 ]]; do
      case "${rest[0]}" in
        --checksum-algorithm)
          [[ ${#rest[@]} -ge 2 ]] || exit 2
          algorithm="${rest[1]}"
          rest=("${rest[@]:2}")
          ;;
        *)
          positional+=("${rest[0]}")
          rest=("${rest[@]:1}")
          ;;
      esac
    done
    src="${positional[0]:?missing source}"
    dest="${positional[1]:?missing destination}"
    if [[ -n "$algorithm" && "$algorithm" != "CRC32" ]]; then
      echo "fake aws: expected --checksum-algorithm CRC32, got $algorithm" >&2
      exit 1
    fi
    if [[ -n "$algorithm" ]] && [[ ${FAKE_AWS_REJECT_CHECKSUM:-0} == 1 ]]; then
      echo "fake aws: checksum headers rejected" >&2
      exit 1
    fi
    if [[ -z "$algorithm" ]] && [[ ${FAKE_AWS_REQUIRE_CHECKSUM:-0} == 1 ]]; then
      echo "fake aws: upload did not request CRC32" >&2
      exit 1
    fi
    if [[ -z "$algorithm" ]] && [[ ${FAKE_AWS_REQUIRE_RETRY_CHECKSUM_FREE:-0} == 1 ]]; then
      # AWS CLI v2 adds default checksum headers unless both settings are
      # `when_required`; a plain retry must not carry them.
      if [[ ${AWS_REQUEST_CHECKSUM_CALCULATION:-} != when_required ]] \
        || [[ ${AWS_RESPONSE_CHECKSUM_VALIDATION:-} != when_required ]]; then
        echo "fake aws: plain retry still allows default checksum headers" >&2
        exit 1
      fi
    fi
    printf 'cp checksum=%s algorithm=%s dest=%s\n' \
      "$([[ -n "$algorithm" ]] && echo 1 || echo 0)" \
      "${algorithm:-none}" "$dest" >>"$FAKE_AWS_STATE/calls.log"
    cp "$src" "$FAKE_AWS_STATE/object"
    if [[ ${FAKE_AWS_LOCK_SOURCE:-0} == 1 ]]; then
      # ContentLength must still be verifiable without opening the file. This
      # proves the no-checksum path does not read the whole local file.
      chmod 000 "$src"
    fi
    ;;
  s3api)
    [[ "$sub" == "head-object" ]] || exit 2
    rest=("${args[@]:2}")
    checksum_mode=0
    while [[ ${#rest[@]} -gt 0 ]]; do
      case "${rest[0]}" in
        --checksum-mode)
          [[ ${#rest[@]} -ge 2 ]] || exit 2
          [[ "${rest[1]}" == "ENABLED" ]] || {
            echo "fake aws: expected --checksum-mode ENABLED" >&2
            exit 2
          }
          checksum_mode=1
          rest=("${rest[@]:2}")
          ;;
        --bucket|--key|--output)
          [[ ${#rest[@]} -ge 2 ]] || exit 2
          rest=("${rest[@]:2}")
          ;;
        *)
          rest=("${rest[@]:1}")
          ;;
      esac
    done
    if (( checksum_mode == 1 )) && [[ ${FAKE_AWS_REJECT_CHECKSUM_MODE:-0} == 1 ]]; then
      echo "fake aws: --checksum-mode is not implemented" >&2
      exit 1
    fi
    if (( checksum_mode == 0 )) && [[ ${FAKE_AWS_REJECT_CHECKSUM_MODE:-0} != 1 ]]; then
      echo "fake aws: head-object did not request --checksum-mode ENABLED" >&2
      exit 1
    fi
    printf 'head checksum_mode=%s\n' "$checksum_mode" >>"$FAKE_AWS_STATE/calls.log"
    verify_mode="${FAKE_AWS_CRC32_MODE:-match}"
    if (( checksum_mode == 0 )); then
      # A plain HEAD has no checksum metadata: verification must be size-only.
      verify_mode=none
    fi
    python3 - "$FAKE_AWS_STATE/object" "${FAKE_AWS_SIZE_DELTA:-0}" \
      "$verify_mode" <<'PY'
import base64
import json
import os
import sys
import zlib

path, delta, mode = sys.argv[1], int(sys.argv[2]), sys.argv[3]
crc = 0
with open(path, "rb") as handle:
    while chunk := handle.read(1024 * 1024):
        crc = zlib.crc32(chunk, crc)
digest = base64.b64encode((crc & 0xFFFFFFFF).to_bytes(4, "big")).decode("ascii")
head = {"ContentLength": os.path.getsize(path) + delta}
if mode == "match":
    head["ChecksumCRC32"] = digest
elif mode == "bad":
    head["ChecksumCRC32"] = base64.b64encode(b"\x00\x00\x00\x00").decode("ascii")
elif mode == "multipart":
    head["ChecksumCRC32"] = f"{digest}-3"
elif mode == "none":
    pass
else:
    sys.exit(f"unknown fake checksum mode: {mode}")
print(json.dumps(head))
PY
    ;;
  *)
    exit 2
    ;;
esac
SH
chmod 0755 "$fake_bin/aws"

cat >"$fake_bin/pg_dump" <<'SH'
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
  echo "pg_dump (PostgreSQL) 18.0"
  exit 0
fi
printf 'fake custom-format dump\n'
SH
cat >"$fake_bin/pg_restore" <<'SH'
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
  echo "pg_restore (PostgreSQL) 18.0"
  exit 0
fi
if [[ "${1:-}" == "--list" ]]; then
  printf '1; 0 0 TABLE public _sqlx_migrations owner\n'
  printf '2; 0 0 TABLE public stations owner\n'
  exit 0
fi
exit 0
SH
chmod 0755 "$fake_bin/pg_dump" "$fake_bin/pg_restore"
# Offline smoke does not exercise backup_runs status insertion; fail fast so
# lib-status logs its fail-open warning without touching a real database or
# pulling a Docker client image.
cat >"$fake_bin/psql" <<'SH'
#!/usr/bin/env bash
if [[ "${1:-}" == "--version" ]]; then
  echo "psql (PostgreSQL) 18.0"
  exit 0
fi
exit 1
SH
chmod 0755 "$fake_bin/psql"

run_postgis() {
  local mode="$1" delta="$2" reject="$3" require="$4" lock="${5:-0}" reject_mode="${6:-0}"
  reset_state
  env PATH="$fake_bin:$PATH" \
    FAKE_AWS_STATE="$state" \
    FAKE_AWS_CRC32_MODE="$mode" \
    FAKE_AWS_SIZE_DELTA="$delta" \
    FAKE_AWS_REJECT_CHECKSUM="$reject" \
    FAKE_AWS_REQUIRE_CHECKSUM="$require" \
    FAKE_AWS_REJECT_CHECKSUM_MODE="$reject_mode" \
    FAKE_AWS_REQUIRE_RETRY_CHECKSUM_FREE=1 \
    FAKE_AWS_LOCK_SOURCE="$lock" \
    BACKUP_DATABASE_URL='postgres://rf_backup:secret@localhost:5432/rf_platform' \
    BACKUP_S3_ENDPOINT='http://fake-s3' \
    BACKUP_S3_REGION='us-east-1' \
    BACKUP_S3_BUCKET='rf-backups' \
    BACKUP_S3_PREFIX='postgis' \
    "$backup_postgis"
}

run_seaweedfs() {
  local mode="$1" delta="$2" reject="$3" require="$4" lock="${5:-0}" reject_mode="${6:-0}"
  reset_state
  env PATH="$fake_bin:$PATH" \
    FAKE_AWS_STATE="$state" \
    FAKE_AWS_CRC32_MODE="$mode" \
    FAKE_AWS_SIZE_DELTA="$delta" \
    FAKE_AWS_REJECT_CHECKSUM="$reject" \
    FAKE_AWS_REQUIRE_CHECKSUM="$require" \
    FAKE_AWS_REJECT_CHECKSUM_MODE="$reject_mode" \
    FAKE_AWS_REQUIRE_RETRY_CHECKSUM_FREE=1 \
    FAKE_AWS_LOCK_SOURCE="$lock" \
    BACKUP_S3_ENDPOINT='http://fake-s3' \
    BACKUP_S3_REGION='us-east-1' \
    BACKUP_S3_BUCKET='rf-backups' \
    BACKUP_S3_PREFIX='seaweedfs' \
    SEAWEEDFS_DATA_DIR="$data_dir" \
    "$backup_seaweedfs"
}

assert_uploaded_with_crc32() {
  local label="$1" log="$2"
  grep -Fq "uploaded and verified backup at s3://rf-backups/" "$log" ||
    fail "$label did not report a verified upload"
  grep -Fq "cp checksum=1 algorithm=CRC32" "$state/calls.log" ||
    fail "$label did not request --checksum-algorithm CRC32"
  grep -Fq "head checksum_mode=1" "$state/calls.log" ||
    fail "$label did not request head-object --checksum-mode ENABLED"
}

check_script() {
  local name="$1" runner="$2" log
  log="$tmp_dir/$name-match.log"
  "$runner" match 0 0 1 >"$log" 2>&1 ||
    fail "$name matching size/CRC32 should succeed"
  assert_uploaded_with_crc32 "$name match" "$log"

  log="$tmp_dir/$name-size.log"
  if "$runner" match 1 0 1 >"$log" 2>&1; then
    fail "$name accepted a ContentLength mismatch"
  fi
  grep -Fq "S3 object is" "$log" || fail "$name size mismatch message missing"

  log="$tmp_dir/$name-crc.log"
  if "$runner" bad 0 0 1 >"$log" 2>&1; then
    fail "$name accepted a CRC32 mismatch"
  fi
  grep -Fq "ChecksumCRC32 does not match" "$log" ||
    fail "$name CRC32 mismatch message missing"

  log="$tmp_dir/$name-multipart.log"
  "$runner" multipart 0 0 1 >"$log" 2>&1 ||
    fail "$name treated a composite multipart checksum as a mismatch"
  grep -Fq "ignoring composite multipart checksum" "$log" ||
    fail "$name did not report the non-comparable multipart checksum"

  log="$tmp_dir/$name-fallback.log"
  "$runner" none 0 1 0 1 1 >"$log" 2>&1 ||
    fail "$name did not fall back when the endpoint rejected CRC32/checksum mode"
  grep -Fq "rejected --checksum-algorithm CRC32" "$log" ||
    fail "$name upload fallback warning missing"
  grep -Fq "cp checksum=0 algorithm=none" "$state/calls.log" ||
    fail "$name fallback did not retry without a checksum"
  grep -Fq "rejected --checksum-mode ENABLED" "$log" ||
    fail "$name checksum-mode fallback warning missing"
  grep -Fq "head checksum_mode=0" "$state/calls.log" ||
    fail "$name did not retry head-object without checksum mode"
}

check_script postgis run_postgis
check_script seaweedfs run_seaweedfs

echo "backup S3 verification smoke passed"
