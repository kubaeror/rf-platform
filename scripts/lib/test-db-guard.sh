#!/usr/bin/env bash
# Shared guard for scripts that seed and delete rows. Sourced, not executed.
# shellcheck shell=bash
#
# Destructive smoke/E2E scripts must only ever point at the local development
# PostGIS. This helper rejects anything else before the first SQL statement, so
# a production DATABASE_URL cannot leak in through `.env`.
#
# ALLOW_REMOTE_TESTS=1 bypasses the guard with a warning. Use it only for a
# deliberate throwaway database that is not the local Compose instance.
#
# Callers that source `.env` capture ALLOW_REMOTE_TESTS before doing so and
# pass it as the mandatory second argument: the override is part of the
# operator's shell environment, and a checked-out `.env` must never be able to
# enable remote destructive tests on its own. The second argument is required
# and authoritative, even if ALLOW_REMOTE_TESTS is set later by `.env`.
#
# The URL is handed to Python through the environment, never as an argument, so
# a password cannot appear in `ps` output. The refusal message likewise reports
# only the parsed scheme/host/port/user, never the URL or password.

# Accept only the local development database:
#   scheme postgres/postgresql, host localhost/127.0.0.1, port 5432 or 5433,
#   user rf, and no query string.
# The second argument is mandatory: the caller's pre-`.env`
# ALLOW_REMOTE_TESTS snapshot. Omitting it is a caller bug and fails closed
# instead of silently trusting a value that `.env` may have set.
# Returns non-zero (rather than exiting) so callers under `set -e` exit and
# tests can assert the rejection directly.
require_local_test_database() {
  if (( $# < 2 )); then
    echo "refusing to run: internal error: require_local_test_database needs the pre-.env ALLOW_REMOTE_TESTS snapshot as its second argument" >&2
    return 1
  fi

  local url="${1:-}" problem allow_remote
  local -r captured_override="${2-}"
  allow_remote="$captured_override"

  if [[ -z "$url" ]]; then
    echo "refusing to run: DATABASE_URL is empty; destructive smoke/e2e tests require the local PostGIS URL" >&2
    return 1
  fi

  if [[ "$allow_remote" == "1" ]]; then
    echo "warning: ALLOW_REMOTE_TESTS=1; skipping the local-database guard. Destructive smoke/e2e SQL may run against a remote database." >&2
    return 0
  fi

  if ! command -v python3 >/dev/null 2>&1; then
    echo "refusing to run: python3 is required to validate DATABASE_URL; install python3" >&2
    return 1
  fi

  problem=$(RF_DB_GUARD_URL="$url" python3 - <<'PY'
import os
import sys
from urllib.parse import urlsplit

url = os.environ.get("RF_DB_GUARD_URL", "")

if "?" in url:
    print("DATABASE_URL must not contain a query string")
    sys.exit(1)

try:
    parts = urlsplit(url)
    # Distinguish an omitted port from an explicit "0"; `parts.port or 5432`
    # would silently rewrite an explicit port 0 to the default.
    port = parts.port if parts.port is not None else 5432
except ValueError as exc:
    print(f"DATABASE_URL is not a valid postgres URL ({exc})")
    sys.exit(1)

scheme = parts.scheme
host = (parts.hostname or "").lower()
user = parts.username or ""

if scheme not in {"postgres", "postgresql"}:
    print(f"DATABASE_URL must use the postgres or postgresql scheme, got {scheme!r}")
    sys.exit(1)
if host not in {"localhost", "127.0.0.1"}:
    print(f"DATABASE_URL must point at localhost or 127.0.0.1, got host {host!r}")
    sys.exit(1)
if port not in {5432, 5433}:
    print(f"DATABASE_URL must use port 5432 or 5433, got {port}")
    sys.exit(1)
if user != "rf":
    print(f"DATABASE_URL must connect as user 'rf', got {user!r}")
    sys.exit(1)
PY
) || {
    echo "refusing to run: destructive smoke/e2e tests require the local PostGIS database (postgres/postgresql, localhost/127.0.0.1, port 5432 or 5433, user rf, no query string); $problem. Set ALLOW_REMOTE_TESTS=1 only if you really mean to target that database." >&2
    return 1
  }
}
