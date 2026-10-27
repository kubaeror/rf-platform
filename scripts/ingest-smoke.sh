#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

if [[ ! -f .env ]]; then
  echo "missing .env; run: cp .env.example .env" >&2
  exit 1
fi

set -a
# shellcheck source=/dev/null
source .env
set +a

if [[ -z "${DATABASE_URL:-}" ]]; then
  echo "DATABASE_URL must be set in .env" >&2
  exit 1
fi

# The smoke test writes only to a throwaway database on the local Compose
# PostGIS. Refuse remote or non-Compose URLs instead of creating a local
# database and then migrating a different server.
TEST_DB=rf_platform_ingest_test
TEST_DATABASE_URL=$(
  python3 - "$DATABASE_URL" "$TEST_DB" <<'PY'
import sys
from urllib.parse import urlsplit, urlunsplit

url, test_db = sys.argv[1], sys.argv[2]
if "?" in url:
    sys.exit(
        "refusing to run: DATABASE_URL must not contain a query string; "
        "use a local, query-free smoke URL"
    )
parts = urlsplit(url)
host = parts.hostname or ""
port = parts.port or 5432
user = parts.username or ""

if parts.scheme not in {"postgres", "postgresql"}:
    sys.exit(
        "refusing to run: DATABASE_URL must be a postgres URL, "
        f"got scheme {parts.scheme!r}"
    )
if host not in {"localhost", "127.0.0.1"} or port != 5432 or user != "rf":
    sys.exit(
        "refusing to run: DATABASE_URL must be the local Compose PostGIS URL "
        "(host localhost/127.0.0.1, port 5432, user rf); "
        f"got host={host!r} port={port} user={user!r}"
    )

print(urlunsplit(parts._replace(path=f"/{test_db}")))
PY
)

if [[ -z "$TEST_DATABASE_URL" || "$TEST_DATABASE_URL" == "$DATABASE_URL" ]]; then
  echo "refusing to run: test database URL equals DATABASE_URL" >&2
  exit 1
fi

psql_postgis() {
  local database="$1"
  shift
  docker compose exec -T postgis psql -v ON_ERROR_STOP=1 -U rf -d "$database" "$@"
}

drop_test_db() {
  docker compose exec -T postgis psql -U rf -d postgres \
    -c "DROP DATABASE IF EXISTS ${TEST_DB} WITH (FORCE)" >/dev/null 2>&1 || true
}

scalar() {
  psql_postgis "$TEST_DB" -tAc "$1"
}

docker compose up -d --wait postgis

# Start from an empty scratch database so assertions count only this run.
drop_test_db
psql_postgis postgres -c "CREATE DATABASE ${TEST_DB}"
trap drop_test_db EXIT

(cd backend && DATABASE_URL="$TEST_DATABASE_URL" sqlx migrate run)

# Fixture mode reads local snapshots instead of the network and skips the S3
# archive, so the smoke test needs no publisher access or object store.
(cd backend/crates/uke-ingestor \
  && DATABASE_URL="$TEST_DATABASE_URL" \
  cargo run -p uke-ingestor -- run --all --fixture-dir tests/fixtures)

stations=$(scalar "SELECT count(*) FROM stations")
if [[ "$stations" -le 0 ]]; then
  echo "expected stations > 0, got $stations" >&2
  exit 1
fi

succeeded_runs=$(scalar "SELECT count(*) FROM ingest_runs WHERE status = 'SUCCEEDED'")
if [[ "$succeeded_runs" -le 0 ]]; then
  echo "expected at least one SUCCEEDED ingest_runs row, got $succeeded_runs" >&2
  exit 1
fi

# Derive the expected seed count from the CSV instead of hard-coding it.
reference_csv=backend/data/reference/pkp_channels.csv
expected_reference=$(
  python3 - "$reference_csv" <<'PY'
import csv
import sys

with open(sys.argv[1], newline="", encoding="utf-8") as handle:
    print(sum(1 for _ in csv.DictReader(handle)))
PY
)
reference_channels=$(scalar "SELECT count(*) FROM reference_channels")
if [[ "$reference_channels" -ne "$expected_reference" ]]; then
  echo "expected ${expected_reference} reference_channels rows, got ${reference_channels}" >&2
  exit 1
fi

# The amateur parser uses a technical-field allowlist. This scan is a proxy for
# that allowlist: it checks stored JSON keys for known personal fields. It does
# not replace reviewing the allowlist itself.
personal_fields=$(scalar "
  SELECT count(*) FROM station_sources
  WHERE source_type = 'AMATEUR'
    AND EXISTS (
      SELECT 1 FROM jsonb_object_keys(raw) AS field_name
      WHERE field_name ILIKE '%applicant%'
         OR field_name ILIKE '%enduser%'
         OR field_name ILIKE '%end_user%'
         OR field_name ILIKE '%street%'
         OR field_name ILIKE '%house%'
         OR field_name ILIKE '%address%'
         OR field_name = 'station_number'
    )")
if [[ "$personal_fields" -ne 0 ]]; then
  echo "amateur rows contain personal fields in station_sources.raw: $personal_fields" >&2
  exit 1
fi

echo "ingest smoke ok: ${stations} station(s), ${succeeded_runs} succeeded run(s), ${reference_channels} reference channel(s)"
