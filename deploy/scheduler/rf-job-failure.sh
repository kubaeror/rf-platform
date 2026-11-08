#!/usr/bin/env bash
# Send a failure notice for a failed RF scheduled unit.
#
# The webhook URL is read from /etc/rf/alert.env by the unit's EnvironmentFile,
# never from argv, so it does not appear in `ps` or the journal.
set -euo pipefail

unit="${1:?usage: rf-job-failure.sh <failed-unit>}"
: "${RF_ALERT_WEBHOOK_URL:?RF_ALERT_WEBHOOK_URL must be set in /etc/rf/alert.env}"

host="$(hostname 2>/dev/null || echo unknown-host)"
payload="$(printf '{"text":"RF scheduled job failed: %s on %s"}' "$unit" "$host")"

if ! curl -fsS --max-time 10 -H 'content-type: application/json' \
  --data "$payload" "$RF_ALERT_WEBHOOK_URL" >/dev/null; then
  echo "rf-job-failure: webhook delivery failed for $unit" >&2
  exit 1
fi
