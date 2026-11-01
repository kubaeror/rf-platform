#!/usr/bin/env bash
set -euo pipefail

require() {
  local file="$1"
  local needle="$2"
  if ! grep -Fq "$needle" "$file"; then
    echo "missing in $file: $needle" >&2
    exit 1
  fi
}

require README.md "docker compose up -d --wait"
require README.md "sqlx migrate run"
require README.md "GET /health"
require README.md "CC BY 4.0"
require README.md "RODO"
require README.md "BrandMeister"
require README.md "FM Poland"
require README.md "SondeHub"
require README.md "CC BY-SA 2.0"
require README.md "make live-once"
require README.md "LIVE_BRANDMEISTER_INTERVAL_SECS"
require README.md "/admin/workers"
require README.md "/admin/web-sdrs"

require deploy/coolify.md "Manual deployments only"
require deploy/coolify.md "sqlx migrate run --source /app/migrations"
require deploy/coolify.md "postgis/postgis:18-3.6"
require deploy/coolify.md "SeaweedFS"
require deploy/coolify.md "Redis"
require deploy/coolify.md "Backups"
require deploy/coolify.md "Dockerfile.live-workers"
require deploy/coolify.md "live-workers"
require deploy/coolify.md "no public port"
require deploy/coolify.md "LIVE_USER_AGENT"
require deploy/coolify.md "SONDEHUB_ENABLED"
require deploy/coolify.md "WEBSDR_ALLOW_PRIVATE"

require .env.example "DATABASE_URL="
require .env.example "REDIS_URL="
require .env.example "S3_ENDPOINT="
require .env.example "SESSION_SECRET="
require .env.example "LIVE_BRANDMEISTER_INTERVAL_SECS="
require .env.example "SONDEHUB_ENABLED="
require .env.example "WEBSDR_ALLOW_PRIVATE=false"

if grep -Fq "S3_SECRET_KEY=secret" deploy/coolify.md; then
  echo "production docs must not contain local dev S3 credentials" >&2
  exit 1
fi

echo "docs ok"
