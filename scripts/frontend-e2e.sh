#!/usr/bin/env bash
set -euo pipefail
umask 077

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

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
source "$repo_root/scripts/lib/test-db-guard.sh"

set -a
# shellcheck disable=SC1091
source .env
set +a

# The E2E run seeds and deletes rows. Refuse anything but the local development
# database, applied after `.env` so a production URL in that file cannot slip in.
require_local_test_database "${DATABASE_URL:-}" "$rf_allow_remote_tests" || exit 1

export PGCONNECT_TIMEOUT=5

API_LOG=/tmp/rf-frontend-e2e-api.log
API_PID=""
STARTED_API=0
DB_READY=0
SECRETS_FILE=.secrets/admin-initial.txt
SECRETS_BACKUP=""
SECRETS_TOUCHED=0
E2E_ADMIN=frontend-e2e-admin
LOGIN_BODY=/tmp/rf-frontend-e2e-login.json
COOKIE_JAR=/tmp/rf-frontend-e2e-cookies.txt

# Run psql against the configured database. A local client is preferred; the
# pinned PostGIS image is a throwaway client when psql is not installed, and
# host networking keeps a localhost DATABASE_URL working.
psql_run() {
  if command -v psql >/dev/null 2>&1; then
    psql -v ON_ERROR_STOP=1 "$DATABASE_URL"
  else
    docker run --rm -i --network host -e PGCONNECT_TIMEOUT=5 \
      postgis/postgis:18-3.7 psql -v ON_ERROR_STOP=1 "$DATABASE_URL"
  fi
}

cleanup() {
  local status=$?
  trap - EXIT

  if [[ "$STARTED_API" == "1" && -n "$API_PID" ]]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi

  # Remove the scratch station (channels cascade) and its derived history, the
  # live E2E rows, the watchdog and queued alert, then the smoke admin
  # (sessions cascade). Best effort: the test result is already decided.
  if [[ "$DB_READY" == "1" ]]; then
    psql_run >/dev/null 2>&1 <<SQL || true
DELETE FROM station_channel_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('e', 64));
DELETE FROM station_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('e', 64));
DELETE FROM stations WHERE business_key = repeat('e', 64);
DELETE FROM sonde_positions WHERE serial = 'E2E-SONDE';
DELETE FROM live_sondes WHERE serial = 'E2E-SONDE';
DELETE FROM live_repeater_history
 WHERE source_type = 'BRANDMEISTER' AND source_id = 'e2e-bm';
DELETE FROM live_repeaters
 WHERE source_type = 'BRANDMEISTER' AND source_id = 'e2e-bm';
DELETE FROM web_sdr_receivers WHERE url = 'https://websdr.e2e.invalid/';
DELETE FROM alert_events
 WHERE watchdog_id IN (
   SELECT w.id FROM watchdogs w
   JOIN users u ON u.id = w.user_id
   WHERE u.username = '$E2E_ADMIN'
 );
DELETE FROM watchdogs
 WHERE user_id IN (SELECT id FROM users WHERE username = '$E2E_ADMIN');
DELETE FROM users WHERE username = '$E2E_ADMIN';
SQL
  fi

  # Restore a pre-existing bootstrap credential file, or remove the file this
  # run created. A failure before seeding leaves a real file untouched.
  if [[ "$SECRETS_TOUCHED" == "1" ]]; then
    rm -f "$SECRETS_FILE"
    if [[ -n "$SECRETS_BACKUP" && -f "$SECRETS_BACKUP" ]]; then
      mkdir -p "$(dirname "$SECRETS_FILE")"
      cp -p "$SECRETS_BACKUP" "$SECRETS_FILE" || true
    fi
  fi

  rm -f "$SECRETS_BACKUP" "$LOGIN_BODY" "$COOKIE_JAR"
  exit "$status"
}
trap cleanup EXIT

if ! command -v ss >/dev/null 2>&1; then
  echo "ss is required to check port 8080 (install iproute2)" >&2
  exit 1
fi
if ! command -v sqlx >/dev/null 2>&1; then
  echo "sqlx-cli 0.9.0 is required to apply migrations" >&2
  exit 1
fi
if ! command -v openssl >/dev/null 2>&1; then
  echo "openssl is required to generate the E2E admin password" >&2
  exit 1
fi
if ! command -v psql >/dev/null 2>&1 && ! command -v docker >/dev/null 2>&1; then
  echo "install psql or Docker; one is required to seed the smoke station" >&2
  exit 1
fi

api_healthy() {
  curl -fsS --connect-timeout 2 --max-time 5 \
    http://127.0.0.1:8080/health >/dev/null 2>&1
}

api_ready() {
  curl -fsS --connect-timeout 2 --max-time 5 \
    http://127.0.0.1:8080/ready 2>/dev/null | grep -q '"status":"ready"'
}

echo "applying migrations"
(cd backend && sqlx migrate run)
DB_READY=1

echo "building api-server"
(cd backend && cargo build -p api-server)

if ss -ltnH 'sport = :8080' | grep -q .; then
  if ! api_healthy || ! api_ready; then
    echo "port 8080 is already in use, but it is not a healthy api-server" >&2
    ss -ltnp 'sport = :8080' >&2 || true
    exit 1
  fi
  echo "reusing the running api-server on 127.0.0.1:8080"
else
  echo "starting api-server on 127.0.0.1:8080"
  ./backend/target/debug/api-server >"$API_LOG" 2>&1 &
  API_PID=$!
  STARTED_API=1

  for _ in $(seq 1 30); do
    if api_healthy && api_ready; then
      break
    fi
    if ! kill -0 "$API_PID" 2>/dev/null; then
      echo "api-server exited before becoming healthy; log follows:" >&2
      cat "$API_LOG" >&2
      exit 1
    fi
    sleep 1
  done

  if ! api_healthy || ! api_ready; then
    echo "api-server did not become ready on 127.0.0.1:8080; log follows:" >&2
    cat "$API_LOG" >&2
    exit 1
  fi
fi

echo "seeding the smoke station, live rows, and admin"
psql_run >/dev/null <<SQL
\set e2e_point 'ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography'
DELETE FROM station_channel_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('e', 64));
DELETE FROM station_state_history
 WHERE station_id IN (SELECT id FROM stations WHERE business_key = repeat('e', 64));
DELETE FROM stations WHERE business_key = repeat('e', 64);
DELETE FROM sonde_positions WHERE serial = 'E2E-SONDE';
DELETE FROM live_sondes WHERE serial = 'E2E-SONDE';
DELETE FROM live_repeater_history
 WHERE source_type = 'BRANDMEISTER' AND source_id = 'e2e-bm';
DELETE FROM live_repeaters
 WHERE source_type = 'BRANDMEISTER' AND source_id = 'e2e-bm';
DELETE FROM web_sdr_receivers WHERE url = 'https://websdr.e2e.invalid/';
DELETE FROM users WHERE username = '$E2E_ADMIN';

INSERT INTO stations (business_key, source_type, station_kind, station_name,
                      location, location_name, location_precision, status, row_hash)
VALUES (repeat('e', 64), 'RRL', 'FB', 'Smoke Station',
        :e2e_point,
        'Warszawa', 'EXACT', 'ACTIVE', repeat('a', 64));

INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, modulation,
                              channel_role, status, erp_dbw, row_hash)
SELECT id, repeat('f', 64), 145500000, 'FM', 'TX', 'ACTIVE', 20, repeat('b', 64)
FROM stations WHERE business_key = repeat('e', 64);

INSERT INTO live_repeaters (source_type, source_id, callsign, name, location,
                            location_name, freq_tx_hz, freq_rx_hz, color_code,
                            mode, status, last_seen_at, row_hash)
VALUES ('BRANDMEISTER', 'e2e-bm', 'SP5E2E', 'E2E Repeater',
        :e2e_point, 'Warszawa',
        439375000, 431775000, 1, 'DMR', 'ONLINE', now(), repeat('c', 64));

INSERT INTO live_sondes (serial, sonde_type, manufacturer, frequency_hz, status,
                         first_seen_at, last_seen_at, latest_position,
                         latest_alt_m, latest_vel_v_mps, latest_vel_h_mps,
                         latest_heading_deg)
VALUES ('E2E-SONDE', 'RS41', 'Vaisala', 403000000, 'ACTIVE',
        now() - interval '10 minutes', now(),
        :e2e_point,
        1234.5, 4.2, 8.1, 270);

INSERT INTO sonde_positions (serial, observed_at, location, alt_m, vel_v_mps,
                             vel_h_mps, heading_deg, temperature_c,
                             humidity_pct, pressure_hpa, snr_db)
VALUES ('E2E-SONDE', now(),
        :e2e_point,
        1234.5, 4.2, 8.1, 270, -12.5, 45, 850, 12);

INSERT INTO web_sdr_receivers (name, url, location, location_name, bands,
                               status, users, last_checked_at, last_online_at,
                               source, notes, is_active)
VALUES ('E2E WebSDR', 'https://websdr.e2e.invalid/',
        :e2e_point,
        'Warszawa', '80m, 40m', 'ONLINE', 3, now(), now(), 'MANUAL',
        'E2E receiver', true);
SQL

if [[ -f "$SECRETS_FILE" ]]; then
  SECRETS_BACKUP=$(mktemp)
  cp -p "$SECRETS_FILE" "$SECRETS_BACKUP"
fi
SECRETS_TOUCHED=1
mkdir -p "$(dirname "$SECRETS_FILE")"

password="$(openssl rand -hex 24)"
if ! printf '%s\n' "$password" \
  | ./backend/target/debug/api-server admin create \
      --username "$E2E_ADMIN" --password-stdin >/dev/null; then
  echo "failed to seed the E2E admin; is DATABASE_URL reachable?" >&2
  exit 1
fi
printf 'ADMIN_USERNAME=%s\nADMIN_PASSWORD=%s\n' "$E2E_ADMIN" "$password" \
  >"$SECRETS_FILE"

echo "seeding the E2E watchdog and queued test alert"
psql_run >/dev/null <<SQL
\set e2e_point 'ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography'
DELETE FROM alert_events
 WHERE watchdog_id IN (
   SELECT w.id FROM watchdogs w
   JOIN users u ON u.id = w.user_id
   WHERE u.username = '$E2E_ADMIN'
 );
DELETE FROM watchdogs
 WHERE user_id IN (SELECT id FROM users WHERE username = '$E2E_ADMIN');

INSERT INTO watchdogs (user_id, name, channel_type, target_endpoint,
                       center_point, radius_meters, event_types, is_active)
SELECT id, 'E2E Watchdog', 'DISCORD_WEBHOOK',
       'https://discord.com/api/webhooks/000000000000000000/e2e-test-token',
       :e2e_point,
       50000,
       ARRAY['STATION_NEW', 'REPEATER_NEW', 'REPEATER_STATUS']::text[],
       true
FROM users WHERE username = '$E2E_ADMIN';

-- Keep the queued alert out of the dispatcher's immediate path so a local
-- watchdog-bot cannot send it to Discord during or after the E2E run.
INSERT INTO alert_events (watchdog_id, user_id, event_type, entity_type,
                          entity_id, title, body, dedupe_key, status,
                          next_attempt_at)
SELECT w.id, w.user_id, 'TEST', 'TEST', w.id::text,
       'Testowy alert E2E',
       'To jest testowy alert watchdoga E2E.',
       repeat('d', 64), 'PENDING', now() + interval '1 day'
FROM watchdogs w
JOIN users u ON u.id = w.user_id
WHERE w.name = 'E2E Watchdog' AND u.username = '$E2E_ADMIN';
SQL

# Fail before launching a browser if the seeded admin cannot authenticate
# against the API actually listening on 8080.
login_status=$(curl -sS --connect-timeout 2 --max-time 10 \
  -o "$LOGIN_BODY" -w '%{http_code}' \
  -c "$COOKIE_JAR" \
  -H 'content-type: application/json' \
  -d "{\"username\":\"$E2E_ADMIN\",\"password\":\"$password\"}" \
  http://127.0.0.1:8080/api/v1/auth/login)
if [[ "$login_status" != "200" ]]; then
  echo "seeded admin cannot log in (HTTP $login_status): $(cat "$LOGIN_BODY")" >&2
  echo "check that the API on 8080 uses the DATABASE_URL from .env" >&2
  exit 1
fi

echo "running the Playwright smoke, live, and watchdog tests"
if ! (
  cd frontend
  ADMIN_USERNAME="$E2E_ADMIN" ADMIN_PASSWORD="$password" PW_REAL_BACKEND=1 \
    npx playwright test --project=real-chromium
); then
  if [[ "$STARTED_API" == "1" ]]; then
    echo "frontend e2e failed; api-server log follows:" >&2
    cat "$API_LOG" >&2
  fi
  exit 1
fi

echo "frontend e2e ok"
