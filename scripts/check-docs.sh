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

require deploy/coolify.md "Manual deployments only"
require deploy/coolify.md "sqlx migrate run --source /app/migrations"
require deploy/coolify.md "postgis/postgis:18-3.6"
require deploy/coolify.md "SeaweedFS"
require deploy/coolify.md "Redis"
require deploy/coolify.md "Backups"

require .env.example "DATABASE_URL="
require .env.example "REDIS_URL="
require .env.example "S3_ENDPOINT="
require .env.example "SESSION_SECRET="

if grep -Fq "S3_SECRET_KEY=secret" deploy/coolify.md; then
  echo "production docs must not contain local dev S3 credentials" >&2
  exit 1
fi

echo "docs ok"
