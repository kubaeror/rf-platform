#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

if [[ ! -f .env ]]; then
  echo "missing .env; run: cp .env.example .env" >&2
  exit 1
fi

# Snapshot the guard override from the operator's environment before `.env` is
# sourced, so a checked-out `.env` cannot enable destructive remote tests. The
# readonly snapshot is passed to the guard explicitly.
rf_allow_remote_tests="${ALLOW_REMOTE_TESTS:-}"
readonly rf_allow_remote_tests

# shellcheck source=lib/test-db-guard.sh
# shellcheck disable=SC1091
source scripts/lib/test-db-guard.sh

set -a
# shellcheck disable=SC1091
source .env
set +a

# The smoke run seeds and deletes rows in both Compose and external modes.
# Refuse anything but the local development database, applied after `.env` so a
# production URL in that file cannot slip in.
require_local_test_database "${DATABASE_URL:-}" "$rf_allow_remote_tests" || exit 1

API_LOG=/tmp/rf-api-smoke.log
API_PID_FILE=/tmp/rf-api-smoke.pid
FRONTEND_LOG=/tmp/rf-frontend-smoke.log
FRONTEND_INDEX=/tmp/rf-frontend-index.html
COOKIE_JAR=/tmp/rf-cookies.txt
LOGIN_BODY=/tmp/rf-login.json
TILE_BODY=/tmp/rf-tile.mvt
TILE_HEADERS=/tmp/rf-tile.headers
SCAN_BODY=/tmp/rf-scan.json
SECRETS_FILE=.secrets/admin-initial.txt
SECRETS_BACKUP=""
secrets_touched=0
SMOKE_ADMIN=smoke-admin

# External-services mode. The default path starts and health-checks the Compose
# stack; `SMOKE_SKIP_COMPOSE=1` expects PostGIS and Redis to be provided by the
# caller and only uses the URLs from `.env`.
skip_compose="${SMOKE_SKIP_COMPOSE:-0}"
case "${skip_compose,,}" in
  1 | true | yes | on) skip_compose=1 ;;
  *) skip_compose=0 ;;
esac

API_PID=""
FRONTEND_PID=""
db_ready=0

# Run psql against the configured database, reading SQL from stdin.
#
# The Compose path execs psql inside the PostGIS container. In external mode the
# database is not part of this worktree's Compose project, so use a local
# `psql` when it is installed, or the pinned PostGIS image as a throwaway client
# (joining the host network so a localhost DATABASE_URL keeps working).
psql_run() {
  if [[ "$skip_compose" == "1" ]]; then
    if command -v psql >/dev/null 2>&1; then
      psql -v ON_ERROR_STOP=1 "$DATABASE_URL"
    else
      docker run --rm -i --network host postgis/postgis:18-3.6 \
        psql -v ON_ERROR_STOP=1 "$DATABASE_URL"
    fi
  else
    docker compose exec -T postgis psql -v ON_ERROR_STOP=1 -U rf -d rf_platform
  fi
}

cleanup() {
  local status=$?
  trap - EXIT

  if [[ -n "$API_PID" ]]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi

  if [[ -n "$FRONTEND_PID" ]]; then
    kill "$FRONTEND_PID" 2>/dev/null || true
    wait "$FRONTEND_PID" 2>/dev/null || true
  fi

  # Remove the scratch station (its channels cascade) and any derived state
  # history, then the smoke admin (its sessions cascade). Best effort: the
  # smoke result has already been decided.
  if [[ "$db_ready" == "1" ]]; then
    psql_run >/dev/null 2>&1 <<SQL || true
DELETE FROM station_channel_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('a', 64));
DELETE FROM station_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('a', 64));
DELETE FROM stations WHERE business_key = repeat('a', 64);
DELETE FROM users WHERE username = '$SMOKE_ADMIN';
SQL
  fi

  # Restore a pre-existing bootstrap credential file that seed-admin.sh
  # overwrote, or remove the file this run created. When the script fails before
  # seeding (port in use, Compose, migrations), `secrets_touched` stays 0 and
  # any real `.secrets/admin-initial.txt` is left untouched.
  if [[ "$secrets_touched" == "1" ]]; then
    rm -f "$SECRETS_FILE"
    if [[ -n "$SECRETS_BACKUP" && -f "$SECRETS_BACKUP" ]]; then
      mkdir -p "$(dirname "$SECRETS_FILE")"
      cp -p "$SECRETS_BACKUP" "$SECRETS_FILE" || true
    fi
  fi

  rm -f "$API_PID_FILE" "$COOKIE_JAR" "$LOGIN_BODY" "$TILE_BODY" \
    "$TILE_HEADERS" "$SCAN_BODY" "$FRONTEND_INDEX"
  if [[ -n "$SECRETS_BACKUP" ]]; then
    rm -f "$SECRETS_BACKUP"
  fi

  exit "$status"
}
trap cleanup EXIT

# The health checks below target the local API. Refuse to run if another
# process already owns port 8080, so a foreign server cannot produce a
# false-positive smoke result.
if ss -ltnH 'sport = :8080' | grep -q .; then
  echo "port 8080 is already in use; refusing to run the smoke test" >&2
  ss -ltnp 'sport = :8080' >&2 || true
  exit 1
fi

if [[ "$skip_compose" == "1" ]]; then
  echo "SMOKE_SKIP_COMPOSE=1: using external PostGIS and Redis; skipping Compose and S3 checks"
else
  docker compose up -d --wait
  docker compose ps

  # `up --wait` already gates on health, but assert it explicitly so the smoke
  # test fails loudly if any expected service is missing or not healthy.
  healthy=$(docker compose ps --all --format '{{.Service}} {{.Health}}' \
    | grep -Ec '^(postgis|redis|seaweedfs) healthy$' || true)
  if [[ "$healthy" -ne 3 ]]; then
    echo "compose services are not all healthy (expected 3, got $healthy)" >&2
    docker compose ps >&2
    exit 1
  fi

  # Verify authenticated S3 access and that the expected bucket exists. The
  # container healthcheck only proves the port is open; this proves the
  # credentials and bucket the ingestors depend on actually work. SeaweedFS
  # creates the bucket shortly after startup, so retry briefly.
  s3_ready=0
  for _ in $(seq 1 15); do
    if s3_buckets=$(curl -fsS --connect-timeout 2 --max-time 5 \
      --aws-sigv4 "aws:amz:${S3_REGION}:s3" \
      --user "${S3_ACCESS_KEY}:${S3_SECRET_KEY}" \
      "${S3_ENDPOINT}/" 2>/dev/null) \
      && grep -q "<Name>${S3_BUCKET}</Name>" <<<"$s3_buckets"; then
      s3_ready=1
      break
    fi
    sleep 1
  done
  if [[ "$s3_ready" -ne 1 ]]; then
    echo "S3 check failed: cannot list bucket ${S3_BUCKET} at ${S3_ENDPOINT}" >&2
    exit 1
  fi
fi

(cd backend && sqlx migrate run)
(cd backend && sqlx migrate run) # idempotency check
db_ready=1

psql_run < scripts/check-schema.sql
psql_run < scripts/check-constraints.sql
./scripts/check-docs.sh

(cd backend && cargo test --workspace)

(cd backend && cargo build -p api-server)

# Recreate the smoke admin deterministically: `admin create` rejects duplicate
# usernames, so remove any row left by an interrupted earlier run first. Back up
# a pre-existing bootstrap credential file before seed-admin.sh overwrites it;
# cleanup restores it, so a failed smoke never destroys a real password.
psql_run >/dev/null <<SQL
DELETE FROM users WHERE username = '$SMOKE_ADMIN';
SQL
if [[ -f "$SECRETS_FILE" ]]; then
  SECRETS_BACKUP=$(mktemp)
  cp -p "$SECRETS_FILE" "$SECRETS_BACKUP"
fi
secrets_touched=1
ADMIN_USERNAME="$SMOKE_ADMIN" API_SERVER_BIN=backend/target/debug/api-server \
  ./scripts/seed-admin.sh >/dev/null

smoke_username=$(sed -n 's/^ADMIN_USERNAME=//p' "$SECRETS_FILE")
smoke_password=$(sed -n 's/^ADMIN_PASSWORD=//p' "$SECRETS_FILE")
if [[ -z "$smoke_username" || -z "$smoke_password" ]]; then
  echo "could not read the seeded admin credentials from $SECRETS_FILE" >&2
  exit 1
fi

# Scratch station and channel used by the tile check. The station is inside the
# scan radius too; delete first so reruns are idempotent.
psql_run >/dev/null <<SQL
DELETE FROM station_channel_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('a', 64));
DELETE FROM station_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('a', 64));
DELETE FROM stations WHERE business_key = repeat('a', 64);

INSERT INTO stations (business_key, source_type, station_kind, station_name,
                      location, location_precision, status, row_hash)
VALUES (repeat('a', 64), 'RRL', 'FB', 'Smoke Station',
        ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
        'EXACT', 'ACTIVE', repeat('b', 64));

INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, modulation,
                              channel_role, status, row_hash)
SELECT id, repeat('c', 64), 145500000, 'FM', 'TX', 'ACTIVE', repeat('d', 64)
FROM stations WHERE business_key = repeat('a', 64);
SQL

./backend/target/debug/api-server >"$API_LOG" 2>&1 &
API_PID=$!
echo "$API_PID" >"$API_PID_FILE"

for _ in $(seq 1 30); do
  if curl -fsS --connect-timeout 2 --max-time 5 http://localhost:8080/health >/dev/null 2>&1; then
    break
  fi
  if ! kill -0 "$API_PID" 2>/dev/null; then
    echo "api-server exited before becoming healthy; log follows:" >&2
    cat "$API_LOG" >&2
    exit 1
  fi
  sleep 1
done

curl -fsS --connect-timeout 2 --max-time 5 http://localhost:8080/health | grep -q '"status":"ok"'
curl -fsS --connect-timeout 2 --max-time 5 http://localhost:8080/ready | grep -q '"status":"ready"'

login_status=$(curl -sS --connect-timeout 2 --max-time 10 \
  -o "$LOGIN_BODY" -w '%{http_code}' \
  -c "$COOKIE_JAR" \
  -H 'content-type: application/json' \
  -d "{\"username\":\"$smoke_username\",\"password\":\"$smoke_password\"}" \
  http://localhost:8080/api/v1/auth/login)
if [[ "$login_status" != "200" ]]; then
  echo "login failed (HTTP $login_status): $(cat "$LOGIN_BODY")" >&2
  exit 1
fi

me_body=$(curl -fsS --connect-timeout 2 --max-time 5 \
  -b "$COOKIE_JAR" http://localhost:8080/api/v1/auth/me)
if ! grep -Fq "\"username\":\"$smoke_username\"" <<<"$me_body" \
  || ! grep -Fq '"role":"admin"' <<<"$me_body"; then
  echo "auth/me did not return the smoke admin: $me_body" >&2
  exit 1
fi

tile_status=$(curl -sS --connect-timeout 2 --max-time 10 \
  -o "$TILE_BODY" -D "$TILE_HEADERS" -w '%{http_code}' \
  -b "$COOKIE_JAR" \
  http://localhost:8080/api/v1/map/tiles/stations/0/0/0.mvt)
if [[ "$tile_status" != "200" ]]; then
  echo "station tile failed (HTTP $tile_status)" >&2
  exit 1
fi
if [[ ! -s "$TILE_BODY" ]]; then
  echo "station tile body is empty" >&2
  exit 1
fi
if ! grep -Fqi 'content-type: application/vnd.mapbox-vector-tile' "$TILE_HEADERS"; then
  echo "station tile has an unexpected content type" >&2
  cat "$TILE_HEADERS" >&2
  exit 1
fi

scan_status=$(curl -sS --connect-timeout 2 --max-time 10 \
  -o "$SCAN_BODY" -w '%{http_code}' \
  -b "$COOKIE_JAR" \
  'http://localhost:8080/api/v1/scan?lat=52.2297&lon=21.0122&radius_km=10')
if [[ "$scan_status" != "200" ]]; then
  echo "scan failed (HTTP $scan_status): $(cat "$SCAN_BODY")" >&2
  exit 1
fi

# Frontend: build the production bundle and serve it with Vite's preview
# server, then assert the SPA shell is served. This catches a broken build or a
# missing index entry point without needing a browser.
echo "building frontend"
(cd frontend && npm ci)
(cd frontend && npm run build)

(cd frontend && exec node_modules/.bin/vite preview --port 4173 --strictPort) \
  >"$FRONTEND_LOG" 2>&1 &
FRONTEND_PID=$!

frontend_ready=0
for _ in $(seq 1 30); do
  if curl -fsS --connect-timeout 2 --max-time 5 \
    http://127.0.0.1:4173/ >"$FRONTEND_INDEX" 2>/dev/null; then
    frontend_ready=1
    break
  fi
  if ! kill -0 "$FRONTEND_PID" 2>/dev/null; then
    echo "vite preview exited before becoming ready; log follows:" >&2
    cat "$FRONTEND_LOG" >&2
    exit 1
  fi
  sleep 1
done
if [[ "$frontend_ready" -ne 1 ]]; then
  echo "vite preview did not become ready on port 4173; log follows:" >&2
  cat "$FRONTEND_LOG" >&2
  exit 1
fi
if ! grep -Fq '<div id="root">' "$FRONTEND_INDEX"; then
  echo "frontend index does not contain the SPA root element" >&2
  exit 1
fi

kill "$FRONTEND_PID" 2>/dev/null || true
wait "$FRONTEND_PID" 2>/dev/null || true
FRONTEND_PID=""

echo "smoke ok"
