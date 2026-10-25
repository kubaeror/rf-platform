#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

if [[ ! -f .env ]]; then
  echo "missing .env; run: cp .env.example .env" >&2
  exit 1
fi

set -a
source .env
set +a

API_LOG=/tmp/rf-api-smoke.log
API_PID_FILE=/tmp/rf-api-smoke.pid

# The health checks below target the local API. Refuse to run if another
# process already owns port 8080, so a foreign server cannot produce a
# false-positive smoke result.
if ss -ltnH 'sport = :8080' | grep -q .; then
  echo "port 8080 is already in use; refusing to run the smoke test" >&2
  ss -ltnp 'sport = :8080' >&2 || true
  exit 1
fi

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

(cd backend && sqlx migrate run)
(cd backend && sqlx migrate run) # idempotency check

docker compose exec -T postgis psql -U rf -d rf_platform < scripts/check-schema.sql
docker compose exec -T postgis psql -U rf -d rf_platform < scripts/check-constraints.sql
./scripts/check-docs.sh

(cd backend && cargo test --workspace)

(cd backend && cargo build -p api-server)
./backend/target/debug/api-server >"$API_LOG" 2>&1 &
API_PID=$!
echo "$API_PID" >"$API_PID_FILE"
trap 'kill "$API_PID" 2>/dev/null || true; wait "$API_PID" 2>/dev/null || true; rm -f "$API_PID_FILE"' EXIT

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

echo "smoke ok"
