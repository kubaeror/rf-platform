#!/usr/bin/env bash
# Focused check for connection-URL option handling: TLS/timeout options must
# survive parse/build, map to PG* variables, and unknown options must fail
# closed with a clear message. No real database connection is made.
# shellcheck disable=SC1091,SC2154
set -euo pipefail
umask 077

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

fail() {
  echo "database URL option check failed: $1" >&2
  exit 1
}

plain_url='postgres://rf:pass@localhost:5432/rf_platform'
parse_database_url "$plain_url" plain || exit 1

[[ "$plain_HOST" == "localhost" ]] || fail "plain host changed"
[[ "$plain_PORT" == "5432" ]] || fail "plain port changed"
[[ "$plain_DB" == "rf_platform" ]] || fail "plain database changed"
[[ "$plain_USER" == "rf" ]] || fail "plain user changed"
[[ "$plain_PASSWORD" == "pass" ]] || fail "plain password changed"
[[ -z "${plain_QUERY:-}" ]] || fail "plain URL gained a query"
[[ -z "${plain_SSLMODE:-}" ]] || fail "plain URL gained sslmode"
[[ -z "${plain_CONNECT_TIMEOUT:-}" ]] || fail "plain URL gained connect_timeout"

# A plain URL must clear any ambient libpq TLS setting instead of inheriting it.
export PGSSLMODE=ambient
export_pg_options plain
[[ -z "${PGSSLMODE:-}" ]] || fail "plain URL kept an ambient PGSSLMODE"

url='postgres://rf_role:test-password@db.example:5544/rf_platform?sslmode=require&connect_timeout=5'
parse_database_url "$url" first || exit 1

[[ "$first_HOST" == "db.example" ]] || fail "host changed"
[[ "$first_PORT" == "5544" ]] || fail "port changed"
[[ "$first_DB" == "rf_platform" ]] || fail "database changed"
[[ "$first_USER" == "rf_role" ]] || fail "user changed"
[[ "$first_QUERY" == "sslmode=require&connect_timeout=5" ]] || fail "query dropped"
[[ "$first_SSLMODE" == "require" ]] || fail "sslmode not parsed"
[[ "$first_CONNECT_TIMEOUT" == "5" ]] || fail "connect_timeout not parsed"

export_pg_options first
[[ "${PGSSLMODE:-}" == "require" ]] || fail "PGSSLMODE not exported"
[[ "${PGCONNECT_TIMEOUT:-}" == "5" ]] || fail "PGCONNECT_TIMEOUT not exported"

built="$(build_database_url \
  "$first_HOST" "$first_PORT" "$first_DB" "$first_USER" "$first_PASSWORD" \
  "$first_QUERY")"
case "$built" in
  *"?sslmode=require&connect_timeout=5") ;;
  *) fail "build_database_url dropped the query options" ;;
esac

parse_database_url "$built" second || exit 1
[[ "$second_HOST" == "$first_HOST" ]] || fail "round-trip host changed"
[[ "$second_USER" == "$first_USER" ]] || fail "round-trip user changed"
[[ "$second_QUERY" == "$first_QUERY" ]] || fail "round-trip query changed"
[[ "$second_SSLMODE" == "require" ]] || fail "round-trip sslmode changed"
[[ "$second_CONNECT_TIMEOUT" == "5" ]] || fail "round-trip timeout changed"

without_query="$(build_database_url \
  "$first_HOST" "$first_PORT" "$first_DB" "$first_USER" "$first_PASSWORD" "")"
case "$without_query" in
  *\?*) fail "empty query must not add a question mark" ;;
esac

error_file="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl-check.XXXXXX")"
set +e
parse_database_url \
  'postgres://rf_role:test-password@db.example:5544/rf_platform?sslmode=require&bogus=1' \
  bad 2>"$error_file"
status=$?
set -e
[[ "$status" -ne 0 ]] || {
  rm -f "$error_file"
  fail "unknown option was accepted"
}
if ! grep -Fq 'unsupported connection URL option: bogus' "$error_file"; then
  rm -f "$error_file"
  fail "unknown option error was not actionable"
fi
rm -f "$error_file"

echo "database URL option checks passed"
