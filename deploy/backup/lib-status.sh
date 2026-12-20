#!/usr/bin/env bash
# Append-only backup status recorder. Sourced by backup-postgis.sh and
# backup-seaweedfs.sh, not executed directly.
# shellcheck shell=bash
# shellcheck disable=SC2154
#
# `record_backup_run` inserts one finalized row into `backup_runs` (migration
# 0057) as the `rf_backup` role. It is intentionally fail-open: missing
# dependencies, connection failures, or a denied INSERT log a warning and
# return 0 so status recording can never turn a verified backup into a failure
# or hide the original backup exit status. Connection URLs and passwords are
# never placed in psql/docker argv or in warnings; only the sanitized error
# text and timestamps are sent via environment variables to psql \getenv.

# Used when the host has no psql client or its psql is older than PostgreSQL 15
# (which lacks \getenv); same digest as the production PostGIS image and the
# backup image's Docker fallback.
RF_BACKUP_STATUS_PG_IMAGE="${RF_BACKUP_STATUS_PG_IMAGE:-postgis/postgis:18-3.7@sha256:7ef5be7f9886f2e5d47862ab9beb1f69e773e72d0148efaf77354784ed532142}"

# `\getenv` was added in PostgreSQL 15. An older host psql would silently
# ignore it and insert empty variables, so use the host client only when its
# major version is >= 15; otherwise prefer the pinned Docker client image.
host_psql_supports_getenv() {
  command -v psql >/dev/null 2>&1 || return 1
  local version major
  version="$(psql --version 2>/dev/null || true)"
  major="$(
    printf '%s\n' "$version" | awk '{
      for (i = 1; i <= NF; i++) {
        if ($i ~ /^[0-9]+\./) {
          split($i, parts, ".")
          print parts[1]
          exit
        }
      }
    }'
  )"
  [[ "$major" =~ ^[0-9]+$ ]] || return 1
  (( major >= 15 ))
}

# Redact URLs and credential assignments, collapse control whitespace, and
# truncate to the 1000-character `backup_runs_error_len_chk` bound.
sanitize_backup_error() {
  local raw="${1:-}"
  local cleaned
  if ! cleaned="$(
    printf '%s' "$raw" |
      tr '\r\n\t' '   ' |
      sed -E \
        -e 's#[A-Za-z][A-Za-z0-9+.-]*://[^[:space:]]+#[redacted-url]#g' \
        -e 's#(password|passwd|pass|secret|token)=[^[:space:]]+#\1=[redacted]#Ig'
  )"; then
    cleaned="backup error (details suppressed)"
  fi
  printf '%s' "${cleaned:0:1000}"
}

# Usage: record_backup_run KIND STATUS STARTED_AT FINISHED_AT SIZE_BYTES ERROR
# KIND is POSTGIS|SEAWEEDFS, STATUS is RUNNING|SUCCESS|FAILED (the shipped
# scripts insert terminal SUCCESS/FAILED rows after the run completes).
# Always returns 0; failures are reported on stderr.
record_backup_run() {
  local kind="${1:-}"
  local status="${2:-}"
  local started_at="${3:-}"
  local finished_at="${4:-}"
  local size_bytes="${5:-}"
  local error_message="${6:-}"
  local warning="warning: backup status not recorded"

  case "$kind" in
    POSTGIS | SEAWEEDFS) ;;
    *)
      echo "$warning (invalid backup kind)" >&2
      return 0
      ;;
  esac

  case "$status" in
    RUNNING | SUCCESS | FAILED) ;;
    *)
      echo "$warning for $kind (invalid status)" >&2
      return 0
      ;;
  esac

  if [[ -z "${BACKUP_DATABASE_URL:-}" ]]; then
    echo "$warning for $kind ($status): BACKUP_DATABASE_URL is not set" >&2
    return 0
  fi
  if ! command -v python3 >/dev/null 2>&1; then
    echo "$warning for $kind ($status): python3 is required to parse BACKUP_DATABASE_URL" >&2
    return 0
  fi
  if ! parse_database_url "$BACKUP_DATABASE_URL" rf_status_db; then
    echo "$warning for $kind ($status): could not parse BACKUP_DATABASE_URL" >&2
    return 0
  fi
  if [[ -z "$rf_status_db_HOST" || -z "$rf_status_db_DB" || -z "$rf_status_db_USER" || -z "$rf_status_db_PASSWORD" ]]; then
    echo "$warning for $kind ($status): BACKUP_DATABASE_URL is incomplete" >&2
    return 0
  fi
  export_pg_options rf_status_db
  if [[ -z "${PGCONNECT_TIMEOUT:-}" ]]; then
    PGCONNECT_TIMEOUT=10
    export PGCONNECT_TIMEOUT
  fi
  export PGAPPNAME=rf_backup_status

  if [[ -n "$size_bytes" && ! "$size_bytes" =~ ^[0-9]+$ ]]; then
    size_bytes=""
  fi
  local safe_error
  safe_error="$(sanitize_backup_error "$error_message")"

  export RF_BACKUP_KIND="$kind"
  export RF_BACKUP_STATUS="$status"
  export RF_BACKUP_STARTED_AT="$started_at"
  export RF_BACKUP_FINISHED_AT="$finished_at"
  export RF_BACKUP_SIZE_BYTES="$size_bytes"
  export RF_BACKUP_ERROR="$safe_error"

  local rc=0
  local use_host_psql=0
  if command -v psql >/dev/null 2>&1 && host_psql_supports_getenv; then
    use_host_psql=1
  fi
  if ((use_host_psql == 1)); then
    if PGHOST="$rf_status_db_HOST" PGPORT="$rf_status_db_PORT" \
      PGDATABASE="$rf_status_db_DB" PGUSER="$rf_status_db_USER" \
      PGPASSWORD="$rf_status_db_PASSWORD" \
      psql -X -q -v ON_ERROR_STOP=1 >/dev/null 2>&1 <<'SQL'
\getenv rf_kind RF_BACKUP_KIND
\getenv rf_status RF_BACKUP_STATUS
\getenv rf_started_at RF_BACKUP_STARTED_AT
\getenv rf_finished_at RF_BACKUP_FINISHED_AT
\getenv rf_size_bytes RF_BACKUP_SIZE_BYTES
\getenv rf_error RF_BACKUP_ERROR
INSERT INTO backup_runs
    (backup_kind, status, started_at, finished_at, size_bytes, error)
VALUES (
    :'rf_kind',
    :'rf_status',
    COALESCE(NULLIF(:'rf_started_at', '')::timestamptz, now()),
    NULLIF(:'rf_finished_at', '')::timestamptz,
    NULLIF(:'rf_size_bytes', '')::bigint,
    NULLIF(:'rf_error', '')
);
SQL
    then
      rc=0
    else
      rc=$?
    fi
  elif command -v docker >/dev/null 2>&1; then
    local -a docker_env=(
      -e PGHOST -e PGPORT -e PGDATABASE -e PGUSER -e PGPASSWORD
      -e PGAPPNAME -e PGCONNECT_TIMEOUT -e RF_BACKUP_KIND -e RF_BACKUP_STATUS
      -e RF_BACKUP_STARTED_AT -e RF_BACKUP_FINISHED_AT
      -e RF_BACKUP_SIZE_BYTES -e RF_BACKUP_ERROR
    )
    local option
    for option in PGSSLMODE PGSSLROOTCERT PGSSLCERT PGSSLKEY; do
      if [[ -n "${!option:-}" ]]; then
        docker_env+=(-e "$option")
      fi
    done
    if PGHOST="$rf_status_db_HOST" PGPORT="$rf_status_db_PORT" \
      PGDATABASE="$rf_status_db_DB" PGUSER="$rf_status_db_USER" \
      PGPASSWORD="$rf_status_db_PASSWORD" \
      docker run --rm -i --network host "${docker_env[@]}" \
        "$RF_BACKUP_STATUS_PG_IMAGE" psql -X -q -v ON_ERROR_STOP=1 \
        >/dev/null 2>&1 <<'SQL'
\getenv rf_kind RF_BACKUP_KIND
\getenv rf_status RF_BACKUP_STATUS
\getenv rf_started_at RF_BACKUP_STARTED_AT
\getenv rf_finished_at RF_BACKUP_FINISHED_AT
\getenv rf_size_bytes RF_BACKUP_SIZE_BYTES
\getenv rf_error RF_BACKUP_ERROR
INSERT INTO backup_runs
    (backup_kind, status, started_at, finished_at, size_bytes, error)
VALUES (
    :'rf_kind',
    :'rf_status',
    COALESCE(NULLIF(:'rf_started_at', '')::timestamptz, now()),
    NULLIF(:'rf_finished_at', '')::timestamptz,
    NULLIF(:'rf_size_bytes', '')::bigint,
    NULLIF(:'rf_error', '')
);
SQL
    then
      rc=0
    else
      rc=$?
    fi
  else
    if command -v psql >/dev/null 2>&1; then
      echo "$warning for $kind ($status): host psql lacks \\getenv (PostgreSQL 15+ required) and docker is unavailable" >&2
    else
      echo "$warning for $kind ($status): psql and docker are unavailable" >&2
    fi
    unset RF_BACKUP_KIND RF_BACKUP_STATUS RF_BACKUP_STARTED_AT \
      RF_BACKUP_FINISHED_AT RF_BACKUP_SIZE_BYTES RF_BACKUP_ERROR
    return 0
  fi

  if ((rc != 0)); then
    echo "$warning for $kind ($status): database insert failed" >&2
  fi

  unset RF_BACKUP_KIND RF_BACKUP_STATUS RF_BACKUP_STARTED_AT \
    RF_BACKUP_FINISHED_AT RF_BACKUP_SIZE_BYTES RF_BACKUP_ERROR
  return 0
}
