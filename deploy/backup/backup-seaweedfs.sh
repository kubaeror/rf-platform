#!/usr/bin/env bash
# Archive the SeaweedFS data volume and upload it next to the PostGIS dumps.
#
# IMPORTANT: a tar of a live volume is not a consistent snapshot. Stop the
# SeaweedFS service (or take a filesystem/volume snapshot and archive that)
# before running this. The script cannot quiesce the writer by itself.
#
# The archive is written as seaweedfs-YYYY-MM-DD.tgz to BACKUP_LOCAL_DIR when
# set, otherwise to
# s3://$BACKUP_S3_BUCKET/$BACKUP_S3_PREFIX/seaweedfs-YYYY-MM-DD.tgz and verified
# with head-object. Set BACKUP_HEALTHCHECK_URL to a separate healthcheck URL for
# this job (one per backup job) so an external monitor alerts when either backup
# stops running. A failed ping only warns because the backup itself already
# succeeded.
# shellcheck disable=SC2086
set -euo pipefail
umask 077

fail() {
  echo "seaweedfs backup failed: $*" >&2
  exit 1
}

: "${SEAWEEDFS_DATA_DIR:=/data}"

tmp_root="${TMPDIR:-/tmp}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-seaweedfs-backup.XXXXXX")"

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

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

if [[ -n "${BACKUP_LOCAL_DIR:-}" ]]; then
  mkdir -p "$BACKUP_LOCAL_DIR"
  target="$BACKUP_LOCAL_DIR/$object_name"
  cp "$archive" "$target"
  [[ -s "$target" ]] || fail "local archive $target is empty"
  echo "wrote local backup $target"
else
  [[ -n "${BACKUP_S3_ENDPOINT:-}" ]] || fail "BACKUP_S3_ENDPOINT is required when BACKUP_LOCAL_DIR is unset"
  [[ -n "${BACKUP_S3_BUCKET:-}" ]] || fail "BACKUP_S3_BUCKET is required when BACKUP_LOCAL_DIR is unset"
  command -v aws >/dev/null 2>&1 || fail "aws CLI is required for S3 uploads"
  region="${BACKUP_S3_REGION:-${AWS_DEFAULT_REGION:-}}"
  [[ -n "$region" ]] || fail "BACKUP_S3_REGION or AWS_DEFAULT_REGION is required"
  prefix="${BACKUP_S3_PREFIX:-seaweedfs}"
  key="$prefix/$object_name"

  aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
    s3 cp "$archive" "s3://$BACKUP_S3_BUCKET/$key"
  aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$region" \
    s3api head-object --bucket "$BACKUP_S3_BUCKET" --key "$key" >/dev/null
  echo "uploaded backup to s3://$BACKUP_S3_BUCKET/$key"
fi

if [[ -n "${BACKUP_HEALTHCHECK_URL:-}" ]]; then
  curl -fsS --max-time 10 "$BACKUP_HEALTHCHECK_URL" >/dev/null ||
    echo "backup healthcheck ping failed (seaweedfs backup succeeded)" >&2
fi

echo "seaweedfs backup completed"
