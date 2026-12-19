#!/usr/bin/env bash
# End-to-end regression test for scripts/check-source-catalog.sh on the local
# migrated PostGIS database.
#
# (a) On the clean migrated public schema the gate returns `source catalog ok`
#     and exit 0, and the approved/enabled wave-6 seeds carry
#     consent_required=false (PEERINGDB now; EUROSTAT_GISCO once seeded).
# (b) In a disposable schema clone it inserts an enabled/pending TEST_PENDING
#     source, asserts the gate exits 1 with `source catalog gate failed` and
#     the pending_must_be_disabled rule, then drops the schema so the test
#     leaves no catalog changes behind.
#
# Runs only against the local development database (same guard as the
# destructive smoke/E2E scripts).
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

rf_allow_remote_tests="${ALLOW_REMOTE_TESTS:-}"
readonly rf_allow_remote_tests

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
script="$repo_root/scripts/check-source-catalog.sh"
self="$repo_root/scripts/tests/test-source-catalog-gate.sh"

fail() {
  printf 'FAIL: %s\n' "$*" >&2
  exit 1
}

pass() {
  printf 'ok: %s\n' "$*"
}

[[ -f "$script" ]] || fail "missing $script"
bash -n "$script"
bash -n "$self"
pass "bash -n"

if command -v shellcheck >/dev/null 2>&1; then
  shellcheck "$script" "$self"
  pass "shellcheck"
else
  printf 'skip: shellcheck not installed\n'
fi

# shellcheck source=../lib/test-db-guard.sh
source "$repo_root/scripts/lib/test-db-guard.sh"

cd "$repo_root"
if [[ -f .env ]]; then
  set -a
  # shellcheck disable=SC1091
  source .env
  set +a
fi

db_url="${OWNER_DATABASE_URL:-${DATABASE_URL:-}}"
require_local_test_database "$db_url" "$rf_allow_remote_tests" || exit 1

# shellcheck source=../lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1
parse_database_url "$db_url" gate_test || exit 1
export_pg_options gate_test
if [[ -z "$gate_test_USER" || -z "$gate_test_PASSWORD" ]]; then
  fail "database URL must include a user and password"
fi

psql_gate() {
  PGHOST="$gate_test_HOST" PGPORT="$gate_test_PORT" \
  PGDATABASE="$gate_test_DB" PGUSER="$gate_test_USER" \
  PGPASSWORD="$gate_test_PASSWORD" \
    psql -X -q -v ON_ERROR_STOP=1 "$@"
}

schema="rf_source_gate_test_$$_${RANDOM}"
cleanup() {
  if [[ -n "${schema:-}" ]]; then
    psql_gate -c "DROP SCHEMA IF EXISTS \"$schema\" CASCADE" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

# (a) Clean migrated database passes the gate.
clean_output=""
if ! clean_output="$("$script" 2>&1)"; then
  fail "clean migrated database failed the source catalog gate: $clean_output"
fi
[[ "$clean_output" == *"source catalog ok"* ]] \
  || fail "clean gate did not report success: $clean_output"
pass "clean migrated database reports source catalog ok"

assert_seed_gate() {
  local key="$1" row
  row="$(psql_gate -At -F '|' -c \
    "SELECT enabled, license_status, consent_required
     FROM source_catalog WHERE key = '$key'")"
  [[ "$row" == "t|approved|f" ]] \
    || fail "$key must be approved/enabled with consent_required=false (found '$row')"
}

assert_seed_gate "PEERINGDB"
pass "PEERINGDB is approved/enabled with consent_required=false"

if [[ "$(psql_gate -At -c \
  "SELECT count(*) FROM source_catalog WHERE key = 'EUROSTAT_GISCO'")" != "0" ]]; then
  assert_seed_gate "EUROSTAT_GISCO"
  pass "EUROSTAT_GISCO is approved/enabled with consent_required=false"
else
  printf 'note: EUROSTAT_GISCO is not seeded yet (added by a later task)\n'
fi

# (b) Negative case on a disposable schema clone, leaving public.source_catalog
# untouched. Cross-connection visibility requires committing the temporary
# row, so no real transaction can wrap the external script call; cleanup drops
# the whole clone and the assertions below verify the catalog is unchanged.
public_before="$(psql_gate -At -c \
  "SELECT count(*) || '|' || coalesce(max(updated_at)::text, '')
   FROM public.source_catalog")"

psql_gate -c "CREATE SCHEMA \"$schema\"" >/dev/null
psql_gate -c \
  "CREATE TABLE \"$schema\".source_catalog (
       LIKE public.source_catalog INCLUDING ALL
   )" >/dev/null
psql_gate -c \
  "INSERT INTO \"$schema\".source_catalog
   SELECT * FROM public.source_catalog" >/dev/null

psql_gate <<SQL >/dev/null
BEGIN;
INSERT INTO "$schema".source_catalog
    (key, name, category, license, attribution, enabled, auth_mode,
     key_free, license_status, data_freshness, consent_required)
VALUES
    ('TEST_PENDING', 'Temporary pending source', 'EXTERNAL_STATIC',
     'Test licence', 'Test attribution', false, 'FREE_NO_KEY', true,
     'pending', 'DAILY', false);
UPDATE "$schema".source_catalog
SET enabled = true
WHERE key = 'TEST_PENDING';
COMMIT;
SQL

set +e
negative_output="$(
  PGOPTIONS="-c search_path=$schema" \
  OWNER_DATABASE_URL="$db_url" \
    "$script" 2>&1
)"
negative_status=$?
set -e

if [[ "$negative_status" -eq 0 ]]; then
  fail "enabled pending TEST_PENDING source passed the gate unexpectedly"
fi
[[ "$negative_output" == *"source catalog gate failed"* ]] \
  || fail "negative case did not fail closed with its error: $negative_output"
[[ "$negative_output" == *"source TEST_PENDING: rule pending_must_be_disabled"* ]] \
  || fail "negative case did not report pending_must_be_disabled: $negative_output"
pass "enabled pending TEST_PENDING is rejected by pending_must_be_disabled"

cleanup
schema=""

public_after="$(psql_gate -At -c \
  "SELECT count(*) || '|' || coalesce(max(updated_at)::text, '')
   FROM public.source_catalog")"
[[ "$public_before" == "$public_after" ]] \
  || fail "test changed public.source_catalog ($public_before -> $public_after)"
if [[ "$(psql_gate -At -c \
  "SELECT count(*) FROM public.source_catalog WHERE key = 'TEST_PENDING'")" != "0" ]]; then
  fail "TEST_PENDING leaked into public.source_catalog"
fi
pass "database left unchanged (TEST_PENDING absent)"

echo "source catalog gate regression checks passed"
