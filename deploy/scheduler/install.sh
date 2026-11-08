#!/usr/bin/env bash
# Install the host-side scheduled jobs for the RF Platform on the Coolify
# server. The units run one-shot Docker containers; no Coolify scheduled task is
# involved, and no job execs into a stopped container.
#
# Usage: sudo ./deploy/scheduler/install.sh [--enable]
#
# The script never copies an environment example into place: create the real
# /etc/rf/*.env files from the examples, fill in production values, and set
# mode 0600 before enabling the timers.
set -euo pipefail

enable=0
if [[ "${1:-}" == "--enable" ]]; then
  enable=1
elif [[ -n "${1:-}" ]]; then
  echo "usage: $0 [--enable]" >&2
  exit 2
fi

if [[ "${EUID}" -ne 0 ]]; then
  echo "run this installer as root (sudo)" >&2
  exit 1
fi

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

install -d -m 0700 /etc/rf
install -m 0755 "$script_dir/rf-job-failure.sh" /usr/local/bin/rf-job-failure.sh
install -m 0644 "$script_dir"/rf-backup-postgis.service \
  "$script_dir"/rf-backup-postgis.timer \
  "$script_dir"/rf-backup-seaweedfs.service \
  "$script_dir"/rf-backup-seaweedfs.timer \
  "$script_dir"/rf-ingest-monthly.service \
  "$script_dir"/rf-ingest-monthly.timer \
  "$script_dir"/rf-job-failure@.service \
  /etc/systemd/system/

systemctl daemon-reload

for env_file in backup-postgis backup-seaweedfs ingest alert; do
  if [[ ! -f "/etc/rf/$env_file.env" ]]; then
    echo "missing /etc/rf/$env_file.env" >&2
    echo "create it from deploy/scheduler/env/$env_file.env.example, mode 0600" >&2
    exit 1
  fi
  if [[ "$(stat -c '%a' "/etc/rf/$env_file.env")" != "600" ]]; then
    echo "/etc/rf/$env_file.env must be mode 0600" >&2
    exit 1
  fi
done

if [[ "$enable" == 1 ]]; then
  systemctl enable --now \
    rf-backup-postgis.timer \
    rf-backup-seaweedfs.timer \
    rf-ingest-monthly.timer
else
  echo "units installed; create the env files, then run:"
  echo "  systemctl enable --now rf-backup-postgis.timer rf-backup-seaweedfs.timer rf-ingest-monthly.timer"
fi
