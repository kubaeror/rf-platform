#!/usr/bin/env bash
# Start the API against the least-privilege rf_api role and prove that the
# authenticated read and write paths work: login, /auth/me, a station MVT tile,
# the scanner, the live summary, and the watchdog create/test-alert flow
# (including CSRF cookie + header) through the SECURITY DEFINER test-alert
# helper that rf_api needs because it has no INSERT on alert_events.
#
# Connection strings are supplied through child-process environments; psql uses
# scoped PG* variables and the login JSON is written to a mode-0600 file, so no
# password is placed in psql, docker, or curl argv.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

: "${RF_API_DATABASE_URL:?RF_API_DATABASE_URL must be set to the rf_api connection string}"
: "${REDIS_URL:?REDIS_URL must be set}"

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

if ! parse_database_url "$RF_API_DATABASE_URL" api; then
  exit 1
fi
export_pg_options api
if [[ -z "$api_USER" || -z "$api_PASSWORD" ]]; then
  echo "RF_API_DATABASE_URL must include a user and password" >&2
  exit 1
fi
if [[ "$api_USER" != "rf_api" ]]; then
  echo "RF_API_DATABASE_URL must connect as rf_api, got $api_USER" >&2
  exit 1
fi

admin_username="role-smoke-admin"

# Resolve the API binary. CI builds it in the migrations job; locally it is
# usually the shared cargo target (CARGO_TARGET_DIR) or backend/target.
if [[ -z "${API_SERVER_BIN:-}" ]]; then
  candidates=()
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    candidates+=("$CARGO_TARGET_DIR/debug/api-server" "$CARGO_TARGET_DIR/release/api-server")
  fi
  candidates+=(
    "$repo_root/backend/target/debug/api-server"
    "$repo_root/backend/target/release/api-server"
  )
  for candidate in "${candidates[@]}"; do
    if [[ -x "$candidate" ]]; then
      API_SERVER_BIN="$candidate"
      break
    fi
  done
fi

if [[ -z "${API_SERVER_BIN:-}" || ! -x "$API_SERVER_BIN" ]]; then
  echo "api-server binary not found; build it first: (cd backend && cargo build -p api-server)" >&2
  echo "or set API_SERVER_BIN to an executable" >&2
  exit 1
fi
API_SERVER_BIN="$(cd -- "$(dirname -- "$API_SERVER_BIN")" && pwd)/$(basename -- "$API_SERVER_BIN")"

tmp_root="${TMPDIR:-/tmp/opencode}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-role-smoke.XXXXXX")"
api_log="$tmp_dir/api.log"
cookie_jar="$tmp_dir/cookies.txt"
body_file="$tmp_dir/body"
tile_file="$tmp_dir/tile.mvt"
login_body="$tmp_dir/login.json"
api_pid=""
admin_created=0

# Select a free loopback port unless the caller pinned one. An explicitly
# pinned address is used as-is and must be free.
bind="${ROLE_SMOKE_BIND:-}"
if [[ -z "$bind" ]]; then
  port="$(python3 - <<'PY'
import socket

sock = socket.socket()
sock.bind(("127.0.0.1", 0))
print(sock.getsockname()[1])
sock.close()
PY
)"
  bind="127.0.0.1:$port"
fi
bind_host="${bind%:*}"
bind_port="${bind##*:}"
if [[ -z "$bind_host" || -z "$bind_port" ]]; then
  echo "ROLE_SMOKE_BIND must be host:port, got $bind" >&2
  exit 1
fi
if (exec 3<>"/dev/tcp/$bind_host/$bind_port") 2>/dev/null; then
  exec 3>&-
  echo "ROLE_SMOKE_BIND $bind is already in use" >&2
  exit 1
fi

# psql is used only for the throwaway admin and the role-identity check. A
# local client is preferred; the PostGIS image is the fallback when the host
# has no psql.
psql_api() {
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
      postgis/postgis:18-3.7 psql -X "$@"
  fi
}

run_api_psql() {
  PGHOST="$api_HOST" PGPORT="$api_PORT" PGDATABASE="$api_DB" \
  PGUSER="$api_USER" PGPASSWORD="$api_PASSWORD" \
    psql_api "$@"
}

delete_admin() {
  run_api_psql -v ON_ERROR_STOP=1 -q \
    -c "DELETE FROM users WHERE username = '$admin_username'" >/dev/null 2>&1
}

delete_watchdogs() {
  run_api_psql -v ON_ERROR_STOP=1 -q \
    -c "DELETE FROM watchdogs WHERE name = 'role-smoke-watchdog' AND user_id = (SELECT id FROM users WHERE username = '$admin_username')" >/dev/null 2>&1
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM

  if [[ -n "$api_pid" ]] && kill -0 "$api_pid" 2>/dev/null; then
    kill "$api_pid" 2>/dev/null || true
    wait "$api_pid" 2>/dev/null || true
  fi

  if [[ "$admin_created" == "1" ]]; then
    delete_watchdogs || true
    delete_admin || true
  fi

  if [[ "$status" -ne 0 && -f "$api_log" ]]; then
    echo "--- api-server log (tail) ---" >&2
    tail -n 40 "$api_log" >&2 || true
  fi

  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

curl_http() {
  curl -sS --max-time 10 "$@"
}

# Remove a stale admin/watchdog from a previous interrupted run.
delete_watchdogs || true
delete_admin || true

password="$(openssl rand -hex 24)"
printf '%s\n' "$password" | \
  DATABASE_URL="$RF_API_DATABASE_URL" \
  "$API_SERVER_BIN" admin create \
    --username "$admin_username" --password-stdin >/dev/null
admin_created=1

# Give the API connections a recognizable application_name so the identity
# check below proves the running process is using the rf_api role.
api_db_url="$(add_application_name "$RF_API_DATABASE_URL" "rf_role_smoke")"

(
  cd "$tmp_dir" || exit 1
  export DATABASE_URL="$api_db_url"
  export REDIS_URL
  export RF_ENV=development
  export COOKIE_SECURE=false
  export API_BIND="$bind"
  export RUST_LOG="${RUST_LOG:-api_server=info}"
  exec "$API_SERVER_BIN" serve
) >"$api_log" 2>&1 &
api_pid=$!

ready=0
for _ in $(seq 1 150); do
  code="$(curl_http -o /dev/null -w '%{http_code}' "http://$bind/ready" 2>/dev/null || true)"
  if [[ "$code" == "200" ]]; then
    ready=1
    break
  fi
  if ! kill -0 "$api_pid" 2>/dev/null; then
    break
  fi
  sleep 0.2
done
if [[ "$ready" != "1" ]]; then
  echo "api-server did not become ready on http://$bind" >&2
  exit 1
fi

identity="$(run_api_psql -qAt -v ON_ERROR_STOP=1 -c \
  "SELECT current_user || '|' || (SELECT count(*) FROM pg_stat_activity WHERE usename = 'rf_api' AND application_name = 'rf_role_smoke')")"
if [[ "$identity" != "rf_api|"* ]]; then
  echo "identity check failed: expected rf_api, got $identity" >&2
  exit 1
fi
api_connections="${identity#rf_api|}"
if [[ -z "$api_connections" || "$api_connections" -lt 1 ]]; then
  echo "no api-server connection found for rf_api/application_name=rf_role_smoke" >&2
  exit 1
fi

ROLE_SMOKE_USER="$admin_username" ROLE_SMOKE_PASSWORD="$password" \
  python3 - >"$login_body" <<'PY'
import json
import os

print(json.dumps({
    "username": os.environ["ROLE_SMOKE_USER"],
    "password": os.environ["ROLE_SMOKE_PASSWORD"],
}))
PY

login_code="$(curl_http -o "$body_file" -w '%{http_code}' \
  -c "$cookie_jar" \
  -H 'content-type: application/json' \
  --data-binary "@$login_body" \
  "http://$bind/api/v1/auth/login")"
if [[ "$login_code" != "200" ]]; then
  echo "login failed: HTTP $login_code" >&2
  cat "$body_file" >&2 || true
  exit 1
fi

assert_status() {
  local label="$1" expected="$2" url="$3" output="${4:-$body_file}"
  local code
  code="$(curl_http -o "$output" -w '%{http_code}' -b "$cookie_jar" "$url")" || {
    echo "$label request failed" >&2
    exit 1
  }
  if [[ "$code" != "$expected" ]]; then
    echo "$label failed: HTTP $code (expected $expected)" >&2
    cat "$output" >&2 || true
    exit 1
  fi
  printf ' %s %s -> %s\n' "$label" "$url" "$code"
}

assert_status "config" 200 "http://$bind/api/v1/config"
assert_status "auth/me" 200 "http://$bind/api/v1/auth/me"
grep -Fq "$admin_username" "$body_file" || {
  echo "auth/me did not return $admin_username" >&2
  cat "$body_file" >&2 || true
  exit 1
}

assert_status "station tile" 200 \
  "http://$bind/api/v1/map/tiles/stations/0/0/0.mvt" "$tile_file"
assert_status "scan" 200 \
  "http://$bind/api/v1/scan?lat=52.2297&lon=21.0122&radius_km=10"
assert_status "live summary" 200 "http://$bind/api/v1/live/summary"

# State-changing routes require the rf_csrf cookie echoed in the
# x-csrf-token header (crate::auth::csrf).
csrf_token="$(awk -F '\t' '$6 == "rf_csrf" { print $7 }' "$cookie_jar" \
  | tail -n 1 | tr -d '\r\n')"
if [[ -z "$csrf_token" ]]; then
  echo "login did not set the rf_csrf cookie" >&2
  exit 1
fi

watchdog_body="$tmp_dir/watchdog.json"
cat >"$watchdog_body" <<'JSON'
{
  "name": "role-smoke-watchdog",
  "channel_type": "DISCORD_WEBHOOK",
  "target_endpoint": "https://discord.com/api/webhooks/123456789012345678/role_smoke_token",
  "center": {"lat": 52.2297, "lon": 21.0122},
  "radius_meters": 50000,
  "event_types": ["STATION_NEW"],
  "is_active": true
}
JSON

create_code="$(curl_http -o "$body_file" -w '%{http_code}' \
  -b "$cookie_jar" \
  -H 'content-type: application/json' \
  -H "x-csrf-token: $csrf_token" \
  --data-binary "@$watchdog_body" \
  "http://$bind/api/v1/watchdogs")" || {
  echo "watchdog create request failed" >&2
  exit 1
}
if [[ "$create_code" != "201" ]]; then
  echo "watchdog create failed: HTTP $create_code (expected 201)" >&2
  cat "$body_file" >&2 || true
  exit 1
fi
printf ' watchdog create %s -> %s\n' "http://$bind/api/v1/watchdogs" "$create_code"

watchdog_id="$(python3 - "$body_file" <<'PY'
import json
import re
import sys

with open(sys.argv[1], encoding="utf-8") as handle:
    body = json.load(handle)
watchdog_id = body.get("id", "")
if not isinstance(watchdog_id, str) or not re.fullmatch(r"[0-9a-f-]{36}", watchdog_id):
    raise SystemExit("watchdog create response has no valid id")
print(watchdog_id)
PY
)" || {
  echo "could not read the created watchdog id" >&2
  cat "$body_file" >&2 || true
  exit 1
}

test_code="$(curl_http -o "$body_file" -w '%{http_code}' \
  -X POST \
  -b "$cookie_jar" \
  -H "x-csrf-token: $csrf_token" \
  "http://$bind/api/v1/watchdogs/$watchdog_id/test")" || {
  echo "watchdog test-alert request failed" >&2
  exit 1
}
if [[ "$test_code" != "202" ]]; then
  echo "watchdog test alert failed: HTTP $test_code (expected 202)" >&2
  cat "$body_file" >&2 || true
  exit 1
fi
grep -Fq '"queued":true' "$body_file" || {
  echo "watchdog test alert response did not confirm queuing" >&2
  cat "$body_file" >&2 || true
  exit 1
}
alert_shape="$(run_api_psql -qAt -v ON_ERROR_STOP=1 -c \
  "SELECT event_type || '|' || entity_type || '|' || status FROM alert_events WHERE watchdog_id = '$watchdog_id' ORDER BY created_at DESC, id DESC LIMIT 1")" || {
  echo "could not read the queued watchdog test alert as rf_api" >&2
  exit 1
}
if [[ "$alert_shape" != "TEST|TEST|PENDING" ]]; then
  echo "queued watchdog test alert has unexpected shape: $alert_shape" >&2
  exit 1
fi
printf ' watchdog test %s -> %s (%s)\n' \
  "http://$bind/api/v1/watchdogs/$watchdog_id/test" "$test_code" "$alert_shape"

delete_code="$(curl_http -o "$body_file" -w '%{http_code}' \
  -X DELETE \
  -b "$cookie_jar" \
  -H "x-csrf-token: $csrf_token" \
  "http://$bind/api/v1/watchdogs/$watchdog_id")" || {
  echo "watchdog delete request failed" >&2
  exit 1
}
if [[ "$delete_code" != "204" ]]; then
  echo "watchdog delete failed: HTTP $delete_code (expected 204)" >&2
  cat "$body_file" >&2 || true
  exit 1
fi
printf ' watchdog delete %s -> %s\n' \
  "http://$bind/api/v1/watchdogs/$watchdog_id" "$delete_code"

echo "role smoke passed"
