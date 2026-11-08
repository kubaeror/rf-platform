#!/usr/bin/env bash
# Regression test for scripts/lib/test-db-guard.sh. Exercises the helper
# directly; it never connects to a database and does not run the E2E suite.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
# shellcheck source=../lib/test-db-guard.sh
# shellcheck disable=SC1091
source "$repo_root/scripts/lib/test-db-guard.sh"

fail() {
  echo "FAIL: $*" >&2
  exit 1
}

expect_accept() {
  local url="$1"
  if ! require_local_test_database "$url" >/dev/null; then
    fail "local database was rejected: $url"
  fi
}

expect_reject() {
  local what="$1" url="$2"
  if require_local_test_database "$url" >/dev/null 2>&1; then
    fail "$what was accepted: ${url:-<empty>}"
  fi
}

expect_reject "a remote host" 'postgres://rf:x@db.example.com:5432/rf_platform'
expect_reject "a non-local loopback address" 'postgres://rf:x@10.0.0.5:5432/rf_platform'
expect_reject "an unexpected port" 'postgres://rf:x@127.0.0.1:5434/rf_platform'
expect_reject "a non-rf user" 'postgres://postgres:x@127.0.0.1:5433/rf_platform'
expect_reject "a non-postgres scheme" 'mysql://rf:x@127.0.0.1:5432/rf_platform'
expect_reject "a query string" 'postgres://rf:x@127.0.0.1:5433/rf_platform?sslmode=disable'
expect_reject "an empty URL" ''

expect_accept 'postgres://rf:x@127.0.0.1:5433/rf_platform'
expect_accept 'postgres://rf:x@localhost:5432/rf_platform'
expect_accept 'postgresql://rf:x@localhost/rf_platform'

override_output=$(ALLOW_REMOTE_TESTS=1 require_local_test_database \
  'postgres://rf:x@db.example.com:5432/rf_platform' 2>&1) \
  || fail 'ALLOW_REMOTE_TESTS=1 did not override the guard'
if [[ "$override_output" != *warning* ]] \
  || [[ "$override_output" != *ALLOW_REMOTE_TESTS=1* ]]; then
  fail "override did not print a warning: $override_output"
fi

echo "test-db-guard ok"
