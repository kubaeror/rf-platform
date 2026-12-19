#!/usr/bin/env bash
set -euo pipefail

require() {
  local file="$1"
  local needle="$2"
  if ! grep -Fq -- "$needle" "$file"; then
    echo "missing in $file: $needle" >&2
    exit 1
  fi
}

# Verify that relative Markdown links in the live docs point at a real file and
# that `#anchor` fragments match a heading in the target page. Fenced code
# blocks are ignored so shell examples cannot create false links.
check_links() {
  python3 - "$@" <<'PY'
import pathlib
import re
import sys


def slug(heading):
    """Approximate GitHub's heading anchor: lowercase, strip punctuation."""
    text = re.sub(r"`([^`]*)`", r"\1", heading)
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = text.lower()
    text = re.sub(r"[^a-z0-9 _-]", "", text)
    return re.sub(r"\s+", "-", text.strip()).strip("-")


def anchors(path):
    found = set()
    for line in path.read_text(encoding="utf-8").splitlines():
        match = re.match(r"^#{1,6}\s+(.*?)\s*$", line)
        if match:
            found.add(slug(match.group(1)))
    return found


cache = {}
missing = []
for name in sys.argv[1:]:
    path = pathlib.Path(name)
    text = re.sub(r"```.*?```", "", path.read_text(encoding="utf-8"), flags=re.S)
    for match in re.finditer(r"\[[^\]]*\]\(([^)]*)\)", text):
        target = match.group(1).strip().split()[0] if match.group(1).strip() else ""
        if not target or target == "#":
            missing.append(f"{name}: empty link target")
            continue
        if target.startswith(("/", "http://", "https://", "mailto:")):
            continue
        relative, _, fragment = target.partition("#")
        target_path = (path.parent / relative).resolve() if relative else path.resolve()
        if not target_path.exists():
            missing.append(f"{name}: broken relative link: {target}")
            continue
        if fragment:
            if target_path not in cache:
                cache[target_path] = anchors(target_path)
            if slug(fragment) not in cache[target_path]:
                missing.append(f"{name}: missing anchor: {target}")
if missing:
    print("\n".join(missing), file=sys.stderr)
    sys.exit(1)
PY
}

require README.md "docker compose up -d --wait"
require README.md "sqlx migrate run"
require README.md "GET /health"
require README.md "CC BY 4.0"
require README.md "RODO"
require README.md "BrandMeister"
require README.md "FM Poland"
require README.md "SondeHub"
require README.md "Packet Broker Mapper"
require README.md "lorawan-gateways"
require README.md "ops@packetbroker.net"
require README.md "CC BY-SA 2.0"
require README.md "make live-once"
require README.md "LIVE_BRANDMEISTER_INTERVAL_SECS"
require README.md "SONDEHUB_TOPIC"
require README.md "seed-websdr"
require README.md "/admin/workers"
require README.md "/admin/web-sdrs"
require README.md "/admin/alerts"
require README.md "/admin/data-status"
require README.md "--batch-size"
require README.md "ingest-operations.md"
require README.md "Dockerfile.watchdog"
require README.md "make watchdog-once"
require README.md "WATCHDOG_POLL_SECS"
require README.md "WATCHDOG_INGEST_STALE_SECS"
require README.md "WATCHDOG_INGEST_RUNNING_MAX_SECS"
require README.md "WATCHDOG_INGEST_SOURCES"
require README.md "WATCHDOG_INGEST_SOURCES=none"
require README.md "WATCHDOG_HEALTHCHECK_URL"
require README.md "WEBPUSH_VAPID_PUBLIC_KEY"
require README.md "WEBPUSH_VAPID_PRIVATE_KEY"
require README.md "WEBPUSH_SUBJECT"
require README.md "/api/v1/push/config"
require README.md "npx web-push generate-vapid-keys"
require README.md "*.notify.windows.com"
require README.md "dead-man switch"
require README.md "An explicitly empty"
require README.md "must be bumped in the same change"
require README.md "planned shutdown"
require README.md "1 min, 5 min, 15 min, 1 h, 6 h"
require README.md "Brotli is not enabled"
require README.md "DNS rebinding"
require README.md "deferred-register.md"
require README.md "RF_ENV=production"
require README.md "Strict-Transport-Security"
require README.md "bootstrap-db-roles.sh"
require README.md "check-db-roles.sh"
require README.md "role-smoke.sh"
require README.md "role-behavior-smoke.sh"
require README.md "backfill-role-smoke.sh"
require README.md "check-db-url.sh"
require README.md "python3"
require README.md "OWNER_DATABASE_URL"
require README.md "RF_API_DATABASE_URL"
require README.md "RF_MAINT_DATABASE_URL"
require README.md "BACKUP_DATABASE_URL"
require README.md "RF_API_PASSWORD"
require README.md "rf_api"
require README.md "rf_maint"
require README.md "ROLE_SMOKE_BIND"
require README.md "deploy/backup"
require README.md "backup-postgis.sh"
require README.md "restore-postgis.sh"
require README.md "backup-seaweedfs.sh"
require README.md "backup-seaweedfs-smoke.sh"
require README.md "12–128 characters"
require README.md "deploy/scheduler"
require README.md "backup-restore-smoke.sh"
require README.md "pg_restore --clean --if-exists --no-owner"
require README.md "BACKUP_LOCAL_DIR"
require README.md "BACKUP_S3_PREFIX"
require README.md "BACKUP_LOCK_WAIT_TIMEOUT"
require README.md "BACKUP_HEALTHCHECK_URL"
require README.md "ContentLength"
require README.md "--checksum-algorithm CRC32"
require README.md "--checksum-mode ENABLED"
require README.md "AWS_REQUEST_CHECKSUM_CALCULATION=when_required"
require README.md "multipart"
require README.md "backup-s3-verify-smoke.sh"
require README.md "--no-tablespaces"
require README.md "--exit-on-error"
require README.md "atomic rename"
require README.md "coreutils"
require README.md "AWS_ACCESS_KEY_ID"
require README.md "AWS_SECRET_ACCESS_KEY"
require README.md "AWS_DEFAULT_REGION"
require README.md "RESTORE_DATABASE_URL"
require README.md "RESTORE_SOURCE"
require README.md "RESTORE_CONFIRM"
require README.md "RESTORE_CHECK_DIR"
require README.md "RESTORE_ALLOW_NONEMPTY"
require README.md "SEAWEEDFS_DATA_DIR"
require README.md "INGEST_MAX_DOWNLOAD_BYTES"
require README.md "INGEST_MAX_UNCOMPRESSED_BYTES"
require README.md "INGEST_MAX_PDF_BYTES"
require README.md "INGEST_MAX_PDF_OUTPUT_BYTES"
require README.md "INGEST_PDF_TIMEOUT_SECS"
require README.md "14 daily"
require README.md "monthly"
require README.md "RPO"
require README.md "RTO"
require README.md "consistent snapshot"

require deploy/coolify.md "Manual deployments only"
require deploy/coolify.md "sqlx migrate run --source /app/migrations"
require deploy/coolify.md "postgis/postgis:18-3.7"
require deploy/coolify.md "SeaweedFS"
require deploy/coolify.md "Redis"
require deploy/coolify.md "Backups"
require deploy/coolify.md "Dockerfile.live-workers"
require deploy/coolify.md "live-workers"
require deploy/coolify.md "lorawan-gateways"
require deploy/coolify.md "no public port"
require deploy/coolify.md "LIVE_USER_AGENT"
require deploy/coolify.md "SONDEHUB_ENABLED"
require deploy/coolify.md "SONDEHUB_TOPIC"
require deploy/coolify.md "WEBSDR_ALLOW_PRIVATE"
require deploy/coolify.md "seed-websdr"
require deploy/coolify.md "psql"
require deploy/coolify.md "Dockerfile.watchdog"
require deploy/coolify.md "WebPush VAPID keys"
require deploy/coolify.md "watchdog-bot"
require deploy/coolify.md "WATCHDOG_ADMIN_DISCORD_WEBHOOK"
require deploy/coolify.md "TELEGRAM_BOT_TOKEN"
require deploy/coolify.md "WATCHDOG_INGEST_STALE_SECS"
require deploy/coolify.md "WATCHDOG_INGEST_RUNNING_MAX_SECS"
require deploy/coolify.md "WATCHDOG_INGEST_SOURCES"
require deploy/coolify.md "WATCHDOG_INGEST_SOURCES=none"
require deploy/coolify.md "WATCHDOG_HEALTHCHECK_URL"
require deploy/coolify.md "WEBPUSH_VAPID_PUBLIC_KEY"
require deploy/coolify.md "WEBPUSH_VAPID_PRIVATE_KEY"
require deploy/coolify.md "WEBPUSH_SUBJECT"
require deploy/coolify.md "npx web-push generate-vapid-keys"
require deploy/coolify.md "0050_webpush_subscriptions.sql"
require deploy/coolify.md "0051_realtime_notify.sql"
require deploy/coolify.md "0052_admin_audit_log.sql"
require deploy/coolify.md "0053_api_request_log.sql"
require deploy/coolify.md "0054_notification_center.sql"
require deploy/coolify.md "schema 59"
require deploy/coolify.md "0055_satellite_pass_watch.sql"
require deploy/coolify.md "0056_search_indexes.sql"
require deploy/coolify.md "0057_backup_runs.sql"
require deploy/coolify.md "0058_feature_flags.sql"
require deploy/coolify.md "0059_alert_notify_bounds.sql"
require deploy/coolify.md "queue_watchdog_test_alert"
require deploy/coolify.md "SECURITY DEFINER"
require deploy/coolify.md "granted only to \`rf_api\`"
require deploy/coolify.md "bts_clusters"
require deploy/coolify.md "OpenCelliD members/cells are dropped"
require deploy/coolify.md "PASS_REMINDER_INTERVAL_SECS"
require deploy/coolify.md "effective reminder lead"
require deploy/coolify.md "/api/v1/config"
require deploy/coolify.md "/api/v1/admin/flags"
require deploy/coolify.md "maintenance_mode"
require deploy/coolify.md "read_only_mode"
require deploy/coolify.md "experimental_map_layers"
require deploy/coolify.md "feature_flags"
require deploy/coolify.md "5 s"
require deploy/coolify.md "UPDATE feature_flags SET enabled = false WHERE key = 'maintenance_mode';"
require deploy/coolify.md "PASS_REMINDER_INTERVAL_SECS"
require deploy/coolify.md "api-request-log.md"
require deploy/coolify.md "API_REQUEST_LOG_ENABLED"
require deploy/coolify.md "API_REQUEST_LOG_RETENTION_DAYS"
require deploy/coolify.md "API_REQUEST_LOG_QUEUE_CAPACITY"
require deploy/coolify.md "proxy_buffering off"
require deploy/coolify.md "Healthchecks.io"
require deploy/coolify.md "dead-man switch"
require deploy/coolify.md "planned shutdown"
require deploy/coolify.md "maintenance window"
require deploy/coolify.md "An explicitly empty"
require deploy/coolify.md "must be bumped in the same change"
require deploy/coolify.md "RF_ENV=production"
require deploy/coolify.md "Strict-Transport-Security"
require deploy/coolify.md "bootstrap-db-roles.sh"
require deploy/coolify.md "rf_api"
require deploy/coolify.md "rf_ingestor"
require deploy/coolify.md "rf_live"
require deploy/coolify.md "rf_watchdog"
require deploy/coolify.md "rf_backup"
require deploy/coolify.md "rf_maint"
require deploy/coolify.md "OWNER_DATABASE_URL"
require deploy/coolify.md "RF_MAINT_DATABASE_URL"
require deploy/coolify.md "BACKUP_DATABASE_URL"
require deploy/coolify.md "PGPASSFILE"
require deploy/coolify.md "python3"
require deploy/coolify.md "RF_API_PASSWORD"
require deploy/coolify.md "RF_INGESTOR_PASSWORD"
require deploy/coolify.md "RF_LIVE_PASSWORD"
require deploy/coolify.md "RF_WATCHDOG_PASSWORD"
require deploy/coolify.md "RF_BACKUP_PASSWORD"
require deploy/coolify.md "RF_MAINT_PASSWORD"
require deploy/coolify.md "ROLE_SMOKE_BIND"
require deploy/coolify.md "backup-postgis.sh"
require deploy/coolify.md "backup-seaweedfs.sh"
require deploy/coolify.md "BACKUP_LOCAL_DIR"
require deploy/coolify.md "BACKUP_S3_PREFIX"
require deploy/coolify.md "BACKUP_LOCK_WAIT_TIMEOUT"
require deploy/coolify.md "BACKUP_HEALTHCHECK_URL"
require deploy/coolify.md "ContentLength"
require deploy/coolify.md "--checksum-algorithm CRC32"
require deploy/coolify.md "--checksum-mode ENABLED"
require deploy/coolify.md "AWS_REQUEST_CHECKSUM_CALCULATION=when_required"
require deploy/coolify.md "multipart"
require deploy/coolify.md "--no-tablespaces"
require deploy/coolify.md "--exit-on-error"
require deploy/coolify.md "coreutils"
require deploy/coolify.md "RESTORE_DATABASE_URL"
require deploy/coolify.md "RESTORE_SOURCE"
require deploy/coolify.md "RESTORE_CONFIRM"
require deploy/coolify.md "RESTORE_CHECK_DIR"
require deploy/coolify.md "RESTORE_ALLOW_NONEMPTY"
require deploy/coolify.md "SEAWEEDFS_DATA_DIR"
require deploy/coolify.md "INGEST_MAX_DOWNLOAD_BYTES"
require deploy/coolify.md "INGEST_MAX_UNCOMPRESSED_BYTES"
require deploy/coolify.md "INGEST_MAX_PDF_BYTES"
require deploy/coolify.md "INGEST_MAX_PDF_OUTPUT_BYTES"
require deploy/coolify.md "INGEST_PDF_TIMEOUT_SECS"
require deploy/coolify.md "AWS_ACCESS_KEY_ID"
require deploy/coolify.md "14 daily"
require deploy/coolify.md "monthly"
require deploy/coolify.md "off-host"
require deploy/coolify.md "quarterly"
require deploy/coolify.md "quiesce"
require deploy/coolify.md "RPO"
require deploy/coolify.md "RTO"
require deploy/coolify.md "## Staging"
require deploy/coolify.md "rf-platform-staging"
require deploy/coolify.md "12–128 characters"
require deploy/coolify.md "rf-ingest-monthly"
require deploy/coolify.md "deploy/scheduler"
require deploy/coolify.md "OnFailure"

require deploy/scheduler/README.md "rf-backup-postgis.timer"
require deploy/scheduler/README.md "rf-backup-seaweedfs.timer"
require deploy/scheduler/README.md "rf-ingest-monthly.timer"
require deploy/scheduler/README.md "OnCalendar"
require deploy/scheduler/README.md "UTC"
require deploy/scheduler/README.md "release check"
require deploy/scheduler/README.md "mode 0600"
require deploy/scheduler/README.md "healthchecks separate so the monitor"
require deploy/scheduler/env/backup-postgis.env.example "postgis-uuid"
require deploy/scheduler/env/backup-postgis.env.example "BACKUP_LOCK_WAIT_TIMEOUT"
require deploy/scheduler/env/backup-seaweedfs.env.example "seaweedfs-uuid"
require deploy/scheduler/env/backup-seaweedfs.env.example "BACKUP_DATABASE_URL="

require docs/runbooks/restore-drill.md "RPO"
require docs/runbooks/restore-drill.md "RTO"
require docs/runbooks/restore-drill.md "DRILL_DB"
require docs/runbooks/restore-drill.md "%Y%m%dT%H%M"
require docs/runbooks/restore-drill.md "\$DRILL_DIR"
require docs/runbooks/restore-drill.md "chmod 600 \"\$DRILL_DIR/s3.json\""
require docs/runbooks/restore-drill.md "rf-owner-password"
require docs/runbooks/restore-drill.md "pg_get_expr"
require docs/runbooks/restore-drill.md "--user \"\$(id -u):\$(id -g)\""
require docs/runbooks/restore-drill.md "backup_runs"

require docs/runbooks/data-export-policy.md "BTS-D08"
require docs/runbooks/data-export-policy.md "CC BY-SA 4.0"
require docs/runbooks/data-export-policy.md "ShareAlike"
require docs/runbooks/data-export-policy.md "RODO"
require README.md "data-export-policy.md"

require docs/runbooks/post-launch-backlog.md "## Shipped since the launch baseline"
require docs/runbooks/post-launch-backlog.md "### Admin audit log"
require docs/runbooks/post-launch-backlog.md "### Frontend error boundary"
require docs/runbooks/post-launch-backlog.md "## MFA, SSO, and OIDC"
require docs/runbooks/post-launch-backlog.md "## Structured logs, metrics, and OpenTelemetry"
require docs/runbooks/post-launch-backlog.md "## Login CSRF and Origin check"
require docs/runbooks/post-launch-backlog.md "## Shorter idle sessions and breached-password checks"
require docs/runbooks/post-launch-backlog.md "## PostgreSQL PITR and HA"
require docs/runbooks/post-launch-backlog.md "## SBOM, image scanning, and signing"
require docs/runbooks/post-launch-backlog.md "## Staging auto-deploy"
require docs/runbooks/post-launch-backlog.md "## Self-hosted map tiles and OpenFreeMap risk"
require docs/runbooks/post-launch-backlog.md "## Per-user limits for \`/scan\` and MVT"
require docs/runbooks/post-launch-backlog.md "## Remaining dev-only npm audit findings"
require docs/runbooks/post-launch-backlog.md "Why post-launch"
require docs/runbooks/post-launch-backlog.md "Priority"

require deploy/db/README.md "bootstrap-db-roles.sh"
require deploy/db/README.md "check-db-roles.sh"
require deploy/db/README.md "role-behavior-smoke.sh"
require deploy/db/README.md "backfill-role-smoke.sh"
require deploy/db/README.md "role-smoke.sh"
require deploy/db/README.md "check-db-url.sh"
require deploy/db/README.md "python3"
require deploy/db/README.md "rf_api"
require deploy/db/README.md "rf_maint"
require deploy/db/README.md "push_subscriptions"
require deploy/db/README.md "admin_audit_log"
require deploy/db/README.md "admin-audit.md"
require deploy/db/README.md "api_request_log"
require deploy/db/README.md "api-request-log.md"
require deploy/db/README.md "SECURITY INVOKER"
require deploy/db/README.md "notify_alert_event"

require .env.example "DATABASE_URL="
require .env.example "REDIS_URL="
require .env.example "S3_ENDPOINT="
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
require .env.example "PASS_REMINDER_INTERVAL_SECS=300"
require .env.example "WATCHDOG_INGEST_STALE_SECS="
require .env.example "WATCHDOG_INGEST_RUNNING_MAX_SECS="
require .env.example "WATCHDOG_INGEST_SOURCES="
require .env.example "WATCHDOG_INGEST_SOURCES=none"
require .env.example "WATCHDOG_HEALTHCHECK_URL"
require .env.example "WEBPUSH_VAPID_PUBLIC_KEY="
require .env.example "WEBPUSH_VAPID_PRIVATE_KEY="
require .env.example "WEBPUSH_SUBJECT="
require .env.example "OWNER_DATABASE_URL="
require .env.example "RF_API_DATABASE_URL="
require .env.example "RF_MAINT_DATABASE_URL="
require .env.example "RF_API_PASSWORD="
require .env.example "RF_INGESTOR_PASSWORD="
require .env.example "RF_LIVE_PASSWORD="
require .env.example "RF_WATCHDOG_PASSWORD="
require .env.example "RF_BACKUP_PASSWORD="
require .env.example "RF_MAINT_PASSWORD="
require .env.example "BACKUP_DATABASE_URL="
require .env.example "BACKUP_S3_ENDPOINT="
require .env.example "BACKUP_S3_REGION="
require .env.example "BACKUP_S3_BUCKET="
require .env.example "BACKUP_S3_PREFIX="
require .env.example "BACKUP_LOCK_WAIT_TIMEOUT"
require .env.example "BACKUP_LOCAL_DIR"
require .env.example "BACKUP_HEALTHCHECK_URL"
require .env.example "coreutils"
require .env.example "AWS_ACCESS_KEY_ID"
require .env.example "AWS_SECRET_ACCESS_KEY"
require .env.example "AWS_DEFAULT_REGION"
require .env.example "RESTORE_DATABASE_URL="
require .env.example "RESTORE_SOURCE"
require .env.example "RESTORE_CONFIRM"
require .env.example "RESTORE_CHECK_DIR"
require .env.example "RESTORE_ALLOW_NONEMPTY"
require .env.example "SEAWEEDFS_DATA_DIR="
require .env.example "ROLE_SMOKE_BIND="
require .env.example "INGEST_MAX_DOWNLOAD_BYTES="
require .env.example "INGEST_MAX_UNCOMPRESSED_BYTES="
require .env.example "INGEST_MAX_PDF_BYTES="
require .env.example "INGEST_MAX_PDF_OUTPUT_BYTES="
require .env.example "INGEST_PDF_TIMEOUT_SECS="
require .env.example "API_REQUEST_LOG_ENABLED=true"
require .env.example "API_REQUEST_LOG_RETENTION_DAYS=30"
require .env.example "API_REQUEST_LOG_QUEUE_CAPACITY=1024"

require frontend/.env.example "VITE_MAP_STYLE_LIGHT_URL="
require frontend/.env.example "VITE_MAP_STYLE_DARK_URL="
require README.md "VITE_MAP_STYLE_LIGHT_URL"
require README.md "VITE_MAP_STYLE_DARK_URL"
require frontend/README.md "VITE_MAP_STYLE_LIGHT_URL"
require frontend/README.md "VITE_MAP_STYLE_DARK_URL"
require frontend/README.md "admin-only \`/admin/flags\`"
require README.md "make test-db-guard"
require README.md "snapshot this variable from the shell"
require README.md "three runs, median assertions"
require README.md "220 KB"
require README.md "700 KB"
require README.md "1600 KB"
require README.md "post-launch-backlog.md"
require README.md "pg_get_expr"
require README.md "0051_realtime_notify.sql"
require README.md "0052_admin_audit_log.sql"
require README.md "0053_api_request_log.sql"
require README.md "0054_notification_center.sql"
require README.md "0055_satellite_pass_watch.sql"
require README.md "0056_search_indexes.sql"
require README.md "0057_backup_runs.sql"
require README.md "0058_feature_flags.sql"
require README.md "0059_alert_notify_bounds.sql"
require README.md "queue_watchdog_test_alert"
require README.md "SECURITY DEFINER"
require README.md "granted only to \`rf_api\`"
require README.md "analytics coverage and derived BTS analytics"
require README.md "allows only \`SATELLITE_PASS\`"
require README.md "adds \`SATELLITE_PASS\` when the list is omitted/empty"
require README.md "OpenCelliD members/cells dropped"
require README.md "\`/admin/flags\` is"
require README.md "listed for admins only now that its admin route exists"
require README.md "feature_flags"
require README.md "/api/v1/config"
require README.md "/api/v1/admin/flags"
require README.md "maintenance_mode"
require README.md "read_only_mode"
require README.md "experimental_map_layers"
require README.md "Trwają prace konserwacyjne"
require README.md "Tryb tylko do odczytu — zmiany są chwilowo wyłączone"
require README.md "backup_runs"
require README.md "bench-search.sh"
require README.md "rf_unaccent"
require README.md "/api/v1/satellites/{norad_id}/passes.ics"
require README.md "PASS_REMINDER_INTERVAL_SECS"
require README.md "Satellite pass reminders and ICS export (migration 0055)"
require README.md "Notification center and preferences (migration 0054)"
require README.md "/api/v1/notifications/unread-count"
require README.md "/api/v1/me/preferences"
require README.md "Powiadomienia: N (N nieprzeczytanych)"
require frontend/README.md "Powiadomienia: N (N nieprzeczytanych)"
require README.md "always-present OpenFreeMap /"
require README.md "effective reminder lead is"
require README.md "each key name truncated to 100 characters"
require README.md "admin-audit.md"
require README.md "api-request-log.md"
require README.md "/api/v1/admin/audit"
require README.md "/api/v1/admin/request-log"
require README.md "API_REQUEST_LOG_ENABLED"
require README.md "API_REQUEST_LOG_RETENTION_DAYS"
require README.md "API_REQUEST_LOG_QUEUE_CAPACITY"
require README.md "METRICS_ENABLED"
require README.md "METRICS_BEARER_TOKEN"
require README.md "GET /metrics"
require README.md "rf_http_requests_total"
require README.md "rf_http_request_duration_seconds_bucket"
require README.md "rf_workers_total"
require README.md "deploy/prometheus/alerts.yml"
require README.md "metrics.md"
require docs/runbooks/admin-audit.md "365 days"
require docs/runbooks/admin-audit.md "DELETE FROM admin_audit_log WHERE created_at < now() - interval '365 days'"
require docs/runbooks/api-request-log.md "30 dni"
require docs/runbooks/api-request-log.md "każda przycięta do 100 znaków"
require docs/runbooks/api-request-log.md "[redacted]"
require docs/runbooks/api-request-log.md "API_REQUEST_LOG_ENABLED=false"
require docs/runbooks/api-request-log.md "RODO"

require .env.example "METRICS_ENABLED=true"
require .env.example "METRICS_BEARER_TOKEN="
require deploy/coolify.md "METRICS_ENABLED"
require deploy/coolify.md "METRICS_BEARER_TOKEN"
require deploy/coolify.md "GET /metrics"
require deploy/coolify.md "metrics.md"
require deploy/coolify.md "deploy/prometheus/alerts.yml"
require docs/runbooks/metrics.md "METRICS_ENABLED=false"
require docs/runbooks/metrics.md "METRICS_BEARER_TOKEN"
require docs/runbooks/metrics.md "Authorization: Bearer"
require docs/runbooks/metrics.md "Cache-Control: no-store"
require docs/runbooks/metrics.md "rf_http_requests_total"
require docs/runbooks/metrics.md "rf_http_request_duration_seconds_bucket"
require docs/runbooks/metrics.md "rf_request_log_dropped_total"
require docs/runbooks/metrics.md "rf_sources_enabled_total"
require docs/runbooks/metrics.md "rf_sources_stale_total"
require docs/runbooks/metrics.md "rf_workers_total"
require docs/runbooks/metrics.md "rf_ingest_runs_24h"
require docs/runbooks/metrics.md "rf_alert_events_pending_total"
require docs/runbooks/metrics.md "rf_backup_last_success_timestamp_seconds"
require docs/runbooks/metrics.md "backup_runs"
require docs/runbooks/metrics.md "other"
require deploy/prometheus/alerts.yml "RfApiHigh5xxRatio"
require deploy/prometheus/alerts.yml "RfApiHighP95Latency"
require deploy/prometheus/alerts.yml "RfApiMetricsTargetDown"
require deploy/prometheus/alerts.yml "RfSourcesStale"
require deploy/prometheus/alerts.yml "RfWorkersUnhealthy"
require deploy/prometheus/alerts.yml "RfRequestLogDrops"
require deploy/prometheus/alerts.yml "RfBackupLastSuccessStale"

require docs/runbooks/offline-map-pack.md "2026-12-18"
require docs/runbooks/offline-map-pack.md "https://openfreemap.org/tos/"
require docs/runbooks/offline-map-pack.md "December 17, 2026"
require docs/runbooks/offline-map-pack.md "3,000 tiles and at most 50 MB"
require docs/runbooks/offline-map-pack.md "4 parallel requests"
require docs/runbooks/offline-map-pack.md "unique User-Agent"
require docs/runbooks/offline-map-pack.md "ODbL 1.0"
require docs/runbooks/offline-map-pack.md "offline tile caching not implemented"
require docs/runbooks/offline-map-pack.md "basemap attribution"
require README.md "offline-map-pack.md"
require README.md "Siatka Maidenhead"
require README.md "Zapisz mapę jako"
require README.md "/api/v1/map/tiles/*"
require deploy/db/README.md "Notification center and preferences (migration 0054)"
require deploy/db/README.md "Satellite pass reminders and ICS export (migration 0055)"
require deploy/db/README.md "Search indexes and unaccent (migration 0056)"
require deploy/db/README.md "Backup runs (migration 0057)"
require deploy/db/README.md "Feature flags (migration 0058)"
require deploy/db/README.md "0058_feature_flags.sql"
require deploy/db/README.md "Alert notify bounds and extension grant convergence (migration 0059)"
require deploy/db/README.md "0059_alert_notify_bounds.sql"
require deploy/db/README.md "feature_flags_key_chk"
require deploy/db/README.md "maintenance_mode"
require deploy/db/README.md "read_only_mode"
require deploy/db/README.md "experimental_map_layers"
require deploy/db/README.md "rf_unaccent"
require deploy/db/README.md "ON DELETE RESTRICT"
require deploy/db/README.md "UPDATE (read_at, dismissed_at)"
require docs/runbooks/api-request-log.md "/admin/request-log"
require docs/runbooks/api-request-log.md "10 000"
require README.md "/api/v1/events/stream"
require README.md "proxy_buffering off"
require README.md "S3 access key ID for the scheduled ingestor"
require README.md "LICENSE"
require LICENSE "MIT License"
require LICENSE "Copyright (c) 2026 RF Platform contributors"

require deploy/coolify.md "STAGING_ADMIN_PASSWORD"
require deploy/coolify.md "/run/secrets/staging-admin-password"
require deploy/coolify.md "rf-owner-password"
require deploy/coolify.md "rf-owner.pgpass"
require deploy/coolify.md "DRILL_DB"
require deploy/coolify.md "does not use this endpoint"
require deploy/coolify.md "post-launch-backlog.md"

# Source onboarding runbook, catalog gate documentation, and Makefile target.
require README.md "source-onboarding.md"
require README.md "check-source-catalog.sh"
require README.md "Check source catalog gates"
require README.md "make check-source-catalog"
require deploy/coolify.md "source-onboarding.md"
require deploy/coolify.md "check-source-catalog.sh"
require deploy/coolify.md "Check source catalog gates"
require deploy/coolify.md "make check-source-catalog"
require Makefile "check-source-catalog:"
require docs/runbooks/source-onboarding.md "source_catalog"
require docs/runbooks/source-onboarding.md "Bramka prawna"
require docs/runbooks/source-onboarding.md "RODO"
require docs/runbooks/source-onboarding.md "Architektura"
require docs/runbooks/source-onboarding.md "API/MVT/UI"
require docs/runbooks/source-onboarding.md "Testy"
require docs/runbooks/source-onboarding.md "Deploy"
require docs/runbooks/source-onboarding.md "Definition of done"
require docs/runbooks/source-onboarding.md "- [ ]"
require docs/runbooks/source-onboarding.md "enabled = false"
require docs/runbooks/source-onboarding.md "license_status"
require docs/runbooks/source-onboarding.md "privacy_review"
require docs/runbooks/source-onboarding.md "api_key_env"
require docs/runbooks/source-onboarding.md "fetch-runtime"
require docs/runbooks/source-onboarding.md "worker-runtime"
require docs/runbooks/source-onboarding.md "live-workers"
require docs/runbooks/source-onboarding.md "#[sqlx::test]"
require docs/runbooks/source-onboarding.md "Vitest"
require docs/runbooks/source-onboarding.md "Playwright"
require docs/runbooks/source-onboarding.md "axe"
require docs/runbooks/source-onboarding.md "check-source-catalog.sh"
require docs/runbooks/source-onboarding.md "OWNER_DATABASE_URL"

# Stale claims removed in the Wave 5 docs cleanup: the notification bell uses
# the new label, /admin/flags is listed for admins, and the old absence notes
# must not reappear.
if grep -nF "remains absent until that route exists" README.md; then
  echo "README.md still claims /admin/flags is absent" >&2
  exit 1
fi
if grep -nF "stays absent until that route exists" frontend/README.md; then
  echo "frontend/README.md still claims /admin/flags is absent" >&2
  exit 1
fi
if grep -nF "Powiadomienia (N nieprzeczytanych)" README.md frontend/README.md deploy/coolify.md; then
  echo "old notification bell label must not appear in live docs" >&2
  exit 1
fi

# SESSION_SECRET and MAP_STYLE_URL were never read by the backend and were
# removed. Keep them out of live docs; VITE_MAP_STYLE_LIGHT_URL and
# VITE_MAP_STYLE_DARK_URL are the only allowed map-style variables because
# Vite bakes them into the frontend bundle.
live_env_docs=(README.md deploy/coolify.md .env.example frontend/.env.example frontend/README.md)
if grep -nE '(^|[^_A-Za-z0-9])SESSION_SECRET' "${live_env_docs[@]}"; then
  echo "SESSION_SECRET must not appear in live docs" >&2
  exit 1
fi
if grep -nE '(^|[^A-Za-z0-9])(VITE_)?MAP_STYLE_URL' "${live_env_docs[@]}"; then
  echo "MAP_STYLE_URL / VITE_MAP_STYLE_URL must not appear in live docs; use VITE_MAP_STYLE_LIGHT_URL / VITE_MAP_STYLE_DARK_URL" >&2
  exit 1
fi

# The backup image is built with deploy/backup as its Docker context, so it
# carries a copy of the shared URL parser. Keep the copy byte-identical.
if ! cmp -s scripts/lib-db.sh deploy/backup/lib-db.sh; then
  echo "deploy/backup/lib-db.sh must match scripts/lib-db.sh" >&2
  exit 1
fi

if grep -Fq "S3_SECRET_KEY=secret" deploy/coolify.md; then
  echo "production docs must not contain local dev S3 credentials" >&2
  exit 1
fi

check_links \
  README.md \
  deploy/coolify.md \
  deploy/db/README.md \
  deploy/scheduler/README.md \
  docs/runbooks/restore-drill.md \
  docs/runbooks/ingest-operations.md \
  docs/runbooks/admin-audit.md \
  docs/runbooks/api-request-log.md \
  docs/runbooks/metrics.md \
  docs/runbooks/offline-map-pack.md \
  docs/runbooks/source-onboarding.md \
  docs/runbooks/post-launch-backlog.md \
  frontend/README.md \
  data/geonames-pl-cities.README.md

echo "docs ok"
