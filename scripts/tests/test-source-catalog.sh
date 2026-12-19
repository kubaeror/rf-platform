#!/usr/bin/env bash
# Regression tests for scripts/check-source-catalog.sh gate rules.
#
# Runs the real gate script against a disposable schema in the configured
# database (OWNER_DATABASE_URL preferred, then DATABASE_URL), so
# public.source_catalog is never touched. Requires host psql and python3.
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
script="$repo_root/scripts/check-source-catalog.sh"
self="$repo_root/scripts/tests/test-source-catalog.sh"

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

command -v psql >/dev/null 2>&1 || fail "psql is required for source catalog regression tests"

# shellcheck source=../lib-db.sh
source "$repo_root/scripts/lib-db.sh"
require_python3 || exit 1

db_url="${OWNER_DATABASE_URL:-${DATABASE_URL:-}}"
if [[ -z "$db_url" ]]; then
  fail "OWNER_DATABASE_URL or DATABASE_URL must point at a PostGIS database"
fi
parse_database_url "$db_url" catalog_test || exit 1
export_pg_options catalog_test
if [[ -z "${catalog_test_USER:-}" || -z "${catalog_test_PASSWORD:-}" ]]; then
  fail "database URL must include a user and password"
fi

mkdir -p "${TMPDIR:-/tmp/opencode}"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp/opencode}/rf-source-catalog-test.XXXXXX")"
schema="rf_source_catalog_test_$$_${RANDOM}"

psql_test() {
  PGHOST="$catalog_test_HOST" PGPORT="$catalog_test_PORT" \
  PGDATABASE="$catalog_test_DB" PGUSER="$catalog_test_USER" \
  PGPASSWORD="$catalog_test_PASSWORD" \
    psql -X -q -v ON_ERROR_STOP=1 "$@"
}

cleanup() {
  if [[ -n "${schema:-}" ]]; then
    psql_test -c "DROP SCHEMA IF EXISTS \"$schema\" CASCADE" >/dev/null 2>&1 || true
  fi
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

psql_test -c "CREATE SCHEMA \"$schema\"" >/dev/null
psql_test -c "
CREATE TABLE \"$schema\".source_catalog (
    key text PRIMARY KEY,
    name text,
    category text,
    license text,
    attribution text,
    enabled boolean NOT NULL,
    auth_mode text,
    api_key_env text,
    license_status text
)" >/dev/null

baseline_sql="$tmp_dir/baseline.sql"
cat >"$baseline_sql" <<SQL
TRUNCATE TABLE "$schema".source_catalog;
INSERT INTO "$schema".source_catalog
    (key, name, category, license, attribution, enabled, auth_mode,
     api_key_env, license_status)
VALUES
    ('RRL', 'RRL registry', 'UKE_PL', NULL, NULL, true,
     'FREE_NO_KEY', NULL, 'approved'),
    ('UKE_OD', 'UKE open data', 'UKE_OPEN_DATA', NULL, NULL, true,
     'FREE_NO_KEY', NULL, 'approved'),
    ('EXAMPLE_EXT', 'Example external', 'EXTERNAL', 'CC BY 4.0',
     'Example attribution', true, 'FREE_NO_KEY', NULL, 'approved'),
    ('EXAMPLE_KEY', 'Example key source', 'EXTERNAL', 'CC BY 4.0',
     'Example key attribution', true, 'FREE_KEY', 'EXAMPLE_API_KEY',
     'approved'),
    ('MESHTASTIC', 'Meshtastic public MQTT (MeshMap.net snapshot)',
     'MESH_LORA',
     'Public MQTT; no explicit data licence; MeshMap.net code AGPL-3.0',
     'Meshtastic MQTT via MeshMap.net (https://meshmap.net/)', true,
     'FREE_NO_KEY', NULL, 'pending'),
    ('BRANDMEISTER', 'BrandMeister', 'LIVE_RF', NULL, NULL, true,
     'FREE_NO_KEY', NULL, 'approved'),
    ('FM_POLAND', 'FM Poland', 'LIVE_RF', NULL, NULL, true,
     'FREE_NO_KEY', NULL, 'approved'),
    ('SONDEHUB', 'SondeHub', 'LIVE_RF', NULL, NULL, true,
     'FREE_NO_KEY', NULL, 'approved'),
    ('BRANDMEISTER_TALKGROUPS', 'BrandMeister talkgroups', 'AMATEUR', NULL,
     'Dane: BrandMeister', true, 'FREE_NO_KEY', NULL, 'approved'),
    ('PENDING_OFF', 'Pending disabled', 'EXTERNAL', 'CC BY 4.0',
     'Pending attribution', false, 'FREE_NO_KEY', NULL, 'pending');
SQL

reset_baseline() {
  psql_test <"$baseline_sql" >/dev/null
}

update_row() {
  local sql="$1"
  psql_test -c "$sql" >/dev/null
}

expect_success() {
  local label="$1" output
  if ! output="$(
    PGOPTIONS="-c search_path=$schema" \
    OWNER_DATABASE_URL="$db_url" \
      "$script" 2>&1
  )"; then
    fail "$label: gate failed unexpectedly: $output"
  fi
  [[ "$output" == *"source catalog ok"* ]] \
    || fail "$label: gate did not report success: $output"
  pass "$label"
}

expect_failure() {
  local label="$1" expected="$2" output status
  set +e
  output="$(
    PGOPTIONS="-c search_path=$schema" \
    OWNER_DATABASE_URL="$db_url" \
      "$script" 2>&1
  )"
  status=$?
  set -e
  if [[ "$status" -eq 0 ]]; then
    fail "$label: gate passed unexpectedly"
  fi
  if [[ "$output" != *"source catalog gate failed"* ]]; then
    fail "$label: gate did not fail closed with its error: $output"
  fi
  if [[ "$output" != *"$expected"* ]]; then
    fail "$label: expected '$expected' in gate output: $output"
  fi
  pass "$label"
}

reset_baseline
expect_success "baseline including exact legacy rows passes"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET enabled = true, license_status = 'pending' WHERE key = 'EXAMPLE_EXT'"
expect_failure "enabled pending external source is rejected" \
  "source EXAMPLE_EXT: rule enabled_requires_approved"
expect_failure "enabled pending external source also hits pending rule" \
  "source EXAMPLE_EXT: rule pending_must_be_disabled"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET license_status = 'rejected' WHERE key = 'EXAMPLE_EXT'"
expect_failure "enabled rejected source is rejected" \
  "source EXAMPLE_EXT: rule enabled_requires_approved"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET license = 'Changed licence' WHERE key = 'MESHTASTIC'"
expect_failure "MESHTASTIC exemption requires exact legacy licence" \
  "source MESHTASTIC: rule enabled_requires_approved"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET attribution = 'Changed attribution' WHERE key = 'MESHTASTIC'"
expect_failure "MESHTASTIC exemption requires exact legacy attribution" \
  "source MESHTASTIC: rule enabled_requires_approved"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET license = E'\\t\\n' WHERE key = 'EXAMPLE_EXT'"
expect_failure "tab/newline-only external licence is rejected" \
  "source EXAMPLE_EXT: rule external_requires_license"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET attribution = E' \\t\\n' WHERE key = 'EXAMPLE_EXT'"
expect_failure "whitespace-only external attribution is rejected" \
  "source EXAMPLE_EXT: rule external_requires_attribution"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET name = E'\\t\\n' WHERE key = 'EXAMPLE_EXT'"
expect_failure "tab/newline-only enabled name is rejected" \
  "source EXAMPLE_EXT: rule enabled_requires_name"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET api_key_env = E'\\t\\n' WHERE key = 'EXAMPLE_KEY'"
expect_failure "tab/newline-only api_key_env is rejected" \
  "source EXAMPLE_KEY: rule approved_key_source_requires_api_key_env"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET attribution = 'Changed attribution' WHERE key = 'BRANDMEISTER'"
expect_failure "legacy BRANDMEISTER exemption requires exact NULL pair" \
  "source BRANDMEISTER: rule external_requires_license"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET license = 'CC BY 4.0' WHERE key = 'FM_POLAND'"
expect_failure "legacy FM_POLAND exemption requires exact NULL pair" \
  "source FM_POLAND: rule external_requires_attribution"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET attribution = E'\\t' WHERE key = 'BRANDMEISTER_TALKGROUPS'"
expect_failure "legacy talkgroups exemption requires exact attribution" \
  "source BRANDMEISTER_TALKGROUPS: rule external_requires_attribution"

reset_baseline
update_row "UPDATE \"$schema\".source_catalog SET license = E' ' WHERE key = 'PENDING_OFF'"
expect_failure "disabled external source still requires non-blank licence" \
  "source PENDING_OFF: rule external_requires_license"

echo "source catalog gate regression checks passed"
