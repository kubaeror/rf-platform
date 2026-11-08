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

# An explicit port 0 is invalid, not an omitted port that defaults to 5432.
zero_error="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl-zero.XXXXXX")"
set +e
parse_database_url 'postgres://rf:pass@localhost:0/rf_platform' zero 2>"$zero_error"
zero_status=$?
set -e
[[ "$zero_status" -ne 0 ]] || {
  rm -f "$zero_error"
  fail "explicit port zero was accepted"
}
grep -Fq 'explicit port 0' "$zero_error" || {
  rm -f "$zero_error"
  fail "explicit port zero error was not actionable"
}
rm -f "$zero_error"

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

# Reusing a prefix for a query-less URL must clear every option set by the
# previous parse, otherwise the old TLS/timeout settings silently leak.
options_url='postgres://rf_role:test-password@db.example:5544/rf_platform?sslmode=require&connect_timeout=5&application_name=rf_check&sslrootcert=/ca.pem&sslcert=/cert.pem&sslkey=/key.pem'
parse_database_url "$options_url" reused || exit 1
[[ "$reused_APPLICATION_NAME" == "rf_check" ]] || fail "reused prefix lost application_name"
[[ "$reused_SSLROOTCERT" == "/ca.pem" ]] || fail "reused prefix lost sslrootcert"
[[ "$reused_SSLCERT" == "/cert.pem" ]] || fail "reused prefix lost sslcert"
[[ "$reused_SSLKEY" == "/key.pem" ]] || fail "reused prefix lost sslkey"

parse_database_url "$plain_url" reused || exit 1
[[ -z "${reused_QUERY:-}" ]] || fail "reused prefix kept a stale query"
[[ -z "${reused_SSLMODE:-}" ]] || fail "reused prefix kept a stale sslmode"
[[ -z "${reused_CONNECT_TIMEOUT:-}" ]] || fail "reused prefix kept a stale connect_timeout"
[[ -z "${reused_APPLICATION_NAME:-}" ]] || fail "reused prefix kept a stale application_name"
[[ -z "${reused_SSLROOTCERT:-}" ]] || fail "reused prefix kept a stale sslrootcert"
[[ -z "${reused_SSLCERT:-}" ]] || fail "reused prefix kept a stale sslcert"
[[ -z "${reused_SSLKEY:-}" ]] || fail "reused prefix kept a stale sslkey"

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
