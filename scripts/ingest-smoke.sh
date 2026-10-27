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

# The smoke test writes only to a throwaway database. It is derived from the
# configured URL so it uses the same server, but it never touches rf_platform.
TEST_DB=rf_platform_ingest_test
TEST_DATABASE_URL="${DATABASE_URL%/*}/${TEST_DB}"

if [[ "$TEST_DATABASE_URL" == "$DATABASE_URL" ]]; then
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

reference_channels=$(scalar "SELECT count(*) FROM reference_channels")
if [[ "$reference_channels" -ne 2 ]]; then
  echo "expected exactly 2 reference_channels rows, got $reference_channels" >&2
  exit 1
fi

personal_fields=$(scalar "
  SELECT count(*) FROM station_sources
  WHERE source_type = 'AMATEUR'
    AND (
      raw::text ILIKE '%applicant%'
      OR raw::text ILIKE '%enduser%'
      OR raw::text ILIKE '%street%'
      OR raw::text ILIKE '%house%'
    )")
if [[ "$personal_fields" -ne 0 ]]; then
  echo "amateur rows contain personal fields in station_sources.raw: $personal_fields" >&2
  exit 1
fi

echo "ingest smoke ok: ${stations} station(s), ${succeeded_runs} succeeded run(s), ${reference_channels} reference channel(s)"
