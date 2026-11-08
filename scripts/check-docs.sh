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
require README.md "SONDEHUB_TOPIC"
require README.md "seed-websdr"
require README.md "/admin/workers"
require README.md "/admin/web-sdrs"
require README.md "/admin/alerts"
require README.md "Dockerfile.watchdog"
require README.md "make watchdog-once"
require README.md "WATCHDOG_POLL_SECS"
require README.md "1 min, 5 min, 15 min, 1 h, 6 h"
require README.md "Brotli is not enabled"
require README.md "DNS rebinding"
require README.md "deferred-register.md"
require README.md "RF_ENV=production"
require README.md "Strict-Transport-Security"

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
require deploy/coolify.md "SONDEHUB_TOPIC"
require deploy/coolify.md "WEBSDR_ALLOW_PRIVATE"
require deploy/coolify.md "seed-websdr"
require deploy/coolify.md "psql"
require deploy/coolify.md "Dockerfile.watchdog"
require deploy/coolify.md "watchdog-bot"
require deploy/coolify.md "WATCHDOG_ADMIN_DISCORD_WEBHOOK"
require deploy/coolify.md "TELEGRAM_BOT_TOKEN"
require deploy/coolify.md "maintenance window"
require deploy/coolify.md "RF_ENV=production"
require deploy/coolify.md "Strict-Transport-Security"

require .env.example "DATABASE_URL="
require .env.example "REDIS_URL="
require .env.example "S3_ENDPOINT="
require .env.example "SESSION_SECRET="
require .env.example "RF_ENV=development"
require .env.example "LIVE_BRANDMEISTER_INTERVAL_SECS="
require .env.example "SONDEHUB_ENABLED="
require .env.example "SONDEHUB_TOPIC"
require .env.example "WEBSDR_ALLOW_PRIVATE=false"
require .env.example "API_BASE_URL="
require .env.example "PUBLIC_BASE_URL="
require .env.example "TELEGRAM_BOT_TOKEN="
require .env.example "WATCHDOG_ADMIN_DISCORD_WEBHOOK="
require .env.example "WATCHDOG_ADMIN_TELEGRAM_CHAT_ID="
require .env.example "WATCHDOG_POLL_SECS="

if grep -Fq "S3_SECRET_KEY=secret" deploy/coolify.md; then
  echo "production docs must not contain local dev S3 credentials" >&2
  exit 1
fi

echo "docs ok"
