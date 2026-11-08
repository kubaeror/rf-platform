#!/usr/bin/env bash
# Smoke test for deploy/backup/backup-seaweedfs.sh volume validation.
#
# An empty or mis-mounted data directory must fail before any archive or upload;
# a directory with at least one regular file must produce a non-empty archive.
# No S3 endpoint is required: BACKUP_LOCAL_DIR stands in for the object store.
set -euo pipefail
umask 077

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
backup_script="$repo_root/deploy/backup/backup-seaweedfs.sh"

tmp_root="${TMPDIR:-/tmp/opencode}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-seaweedfs-smoke.XXXXXX")"
local_dir="$tmp_dir/dumps"
empty_dir="$tmp_dir/empty"
data_dir="$tmp_dir/data"
mkdir -p "$local_dir" "$empty_dir" "$data_dir"

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

echo "checking that an empty data directory fails"
if SEAWEEDFS_DATA_DIR="$empty_dir" BACKUP_LOCAL_DIR="$local_dir" \
  "$backup_script" >"$tmp_dir/empty.log" 2>&1; then
  echo "backup-seaweedfs.sh accepted an empty data directory" >&2
  cat "$tmp_dir/empty.log" >&2
  exit 1
fi
if ! grep -Fq "empty or mis-mounted" "$tmp_dir/empty.log"; then
  echo "empty-directory failure did not explain the empty volume" >&2
  cat "$tmp_dir/empty.log" >&2
  exit 1
fi
if find "$local_dir" -maxdepth 1 -type f -print -quit | grep -q .; then
  echo "empty data directory produced an archive before failing" >&2
  exit 1
fi

echo "checking that a non-empty data directory succeeds"
printf 'volume-data\n' >"$data_dir/17.dat"
SEAWEEDFS_DATA_DIR="$data_dir" BACKUP_LOCAL_DIR="$local_dir" \
  "$backup_script" >"$tmp_dir/nonempty.log" 2>&1

archive="$(find "$local_dir" -maxdepth 1 -type f -name 'seaweedfs-*.tgz' -print -quit)"
if [[ -z "$archive" || ! -s "$archive" ]]; then
  echo "backup-seaweedfs.sh did not produce a non-empty archive" >&2
  cat "$tmp_dir/nonempty.log" >&2
  exit 1
fi
if find "$local_dir" -maxdepth 1 -type f -name '.seaweedfs-*' -print -quit | grep -q .; then
  echo "backup-seaweedfs.sh left a partial local archive behind" >&2
  exit 1
fi
tar -tzf "$archive" | grep -Fq './17.dat' || {
  echo "archive does not contain the seeded volume file" >&2
  exit 1
}

echo "seaweedfs backup smoke passed"
