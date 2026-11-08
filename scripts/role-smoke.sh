#!/usr/bin/env bash
# Start the API against the least-privilege rf_api role and prove that the
# authenticated read paths work: login, /auth/me, a station MVT tile, the
# scanner, and the live summary.
set -euo pipefail
umask 077

: "${RF_API_DATABASE_URL:?RF_API_DATABASE_URL must be set to the rf_api connection string}"
: "${REDIS_URL:?REDIS_URL must be set}"

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
admin_username="role-smoke-admin"
bind="${ROLE_SMOKE_BIND:-127.0.0.1:18080}"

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
api_pid=""
admin_created=0

# psql is used only for the throwaway admin. A local client is preferred; the
# PostGIS image is the fallback when the host has no psql.
psql_api() {
  if command -v psql >/dev/null 2>&1; then
    psql -X "$RF_API_DATABASE_URL" "$@"
  else
    docker run --rm -i --network host postgis/postgis:18-3.6 \
      psql -X "$RF_API_DATABASE_URL" "$@"
  fi
}

delete_admin() {
  psql_api -v ON_ERROR_STOP=1 -q \
    -c "DELETE FROM users WHERE username = '$admin_username'" >/dev/null 2>&1
}

cleanup() {
  local status=$?
  trap - EXIT INT TERM

  if [[ -n "$api_pid" ]] && kill -0 "$api_pid" 2>/dev/null; then
    kill "$api_pid" 2>/dev/null || true
    wait "$api_pid" 2>/dev/null || true
  fi

  if [[ "$admin_created" == "1" ]]; then
    delete_admin || true
  fi

  if [[ "$status" -ne 0 && -f "$api_log" ]]; then
    echo "--- api-server log (tail) ---" >&2
    tail -n 40 "$api_log" >&2 || true
  fi

  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT INT TERM

# Remove a stale admin from a previous interrupted run.
delete_admin || true

password="$(openssl rand -hex 24)"
printf '%s\n' "$password" | \
  DATABASE_URL="$RF_API_DATABASE_URL" \
  "$API_SERVER_BIN" admin create \
    --username "$admin_username" --password-stdin >/dev/null
admin_created=1

(
  cd "$tmp_dir"
  DATABASE_URL="$RF_API_DATABASE_URL" \
  REDIS_URL="$REDIS_URL" \
  RF_ENV=development \
  COOKIE_SECURE=false \
  API_BIND="$bind" \
  RUST_LOG="${RUST_LOG:-api_server=info}" \
  "$API_SERVER_BIN" serve
) >"$api_log" 2>&1 &
api_pid=$!

ready=0
for _ in $(seq 1 150); do
  code="$(curl -sS -o /dev/null -w '%{http_code}' "http://$bind/ready" 2>/dev/null || true)"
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

login_code="$(curl -sS -o "$body_file" -w '%{http_code}' \
  -c "$cookie_jar" \
  -H 'content-type: application/json' \
  -d "{\"username\":\"$admin_username\",\"password\":\"$password\"}" \
  "http://$bind/api/v1/auth/login")"
if [[ "$login_code" != "200" ]]; then
  echo "login failed: HTTP $login_code" >&2
  cat "$body_file" >&2 || true
  exit 1
fi

assert_status() {
  local label="$1" expected="$2" url="$3" output="${4:-$body_file}"
  local code
  code="$(curl -sS -o "$output" -w '%{http_code}' -b "$cookie_jar" "$url")" || {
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

echo "role smoke passed"
