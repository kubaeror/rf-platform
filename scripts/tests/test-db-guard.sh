#!/usr/bin/env bash
# Regression test for scripts/lib/test-db-guard.sh. Exercises the helper
# directly; it never connects to a database and does not run the E2E suite.
set -euo pipefail

# The suite controls the override explicitly. An ambient value (for example
# `ALLOW_REMOTE_TESTS=1 make test-db-guard`) must not turn the rejection cases
# below into acceptance.
unset ALLOW_REMOTE_TESTS \
  RF_ALLOW_REMOTE_TESTS_BEFORE_ENV \
  RF_ALLOW_REMOTE_TESTS_ORIGIN \
  RF_TEST_DB_GUARD_ALLOW_REMOTE \
  RF_TEST_DB_GUARD_CAPTURED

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
  if ! require_local_test_database "$url" '' >/dev/null; then
    fail "local database was rejected: $url"
  fi
}

expect_reject() {
  local what="$1" url="$2"
  if require_local_test_database "$url" '' >/dev/null 2>&1; then
    fail "$what was accepted: ${url:-<empty>}"
  fi
}

expect_reject "a remote host" 'postgres://rf:x@db.example.com:5432/rf_platform'
expect_reject "a non-local loopback address" 'postgres://rf:x@10.0.0.5:5432/rf_platform'
expect_reject "an unexpected port" 'postgres://rf:x@127.0.0.1:5434/rf_platform'
expect_reject "an explicit port zero" 'postgres://rf:x@127.0.0.1:0/rf_platform'
expect_reject "a non-rf user" 'postgres://postgres:x@127.0.0.1:5433/rf_platform'
expect_reject "a non-postgres scheme" 'mysql://rf:x@127.0.0.1:5432/rf_platform'
expect_reject "a query string" 'postgres://rf:x@127.0.0.1:5433/rf_platform?sslmode=disable'
expect_reject "an empty URL" ''

expect_accept 'postgres://rf:x@127.0.0.1:5433/rf_platform'
expect_accept 'postgres://rf:x@localhost:5432/rf_platform'
expect_accept 'postgresql://rf:x@localhost/rf_platform'

# The explicit pre-`.env` snapshot is mandatory. A one-argument call is a
# caller bug and must fail closed, even for an otherwise-local URL and even if
# ALLOW_REMOTE_TESTS is set in the environment.
if require_local_test_database \
  'postgres://rf:x@127.0.0.1:5433/rf_platform' >/dev/null 2>&1; then
  fail 'the guard accepted a call without the explicit snapshot argument'
fi
if ALLOW_REMOTE_TESTS=1 require_local_test_database \
  'postgres://rf:x@db.example.com:5432/rf_platform' >/dev/null 2>&1; then
  fail 'the guard trusted ALLOW_REMOTE_TESTS without an explicit snapshot'
fi

# A refusal must never echo the password back to the terminal or CI log.
leak_output=$(require_local_test_database \
  'postgres://rf:hunter2-do-not-print@db.example.com:5432/rf_platform' '' 2>&1) \
  || true
if [[ "$leak_output" != *refusing* ]]; then
  fail "a remote database was not refused: $leak_output"
fi
if [[ "$leak_output" == *hunter2-do-not-print* ]]; then
  fail "the refusal message leaked the database password"
fi

# An explicit snapshot of 1 overrides the guard and warns.
override_output=$(ALLOW_REMOTE_TESTS='' require_local_test_database \
  'postgres://rf:x@db.example.com:5432/rf_platform' 1 2>&1) \
  || fail 'a captured ALLOW_REMOTE_TESTS=1 snapshot did not override the guard'
if [[ "$override_output" != *warning* ]] \
  || [[ "$override_output" != *ALLOW_REMOTE_TESTS=1* ]]; then
  fail "captured override did not print a warning: $override_output"
fi

# An empty snapshot is authoritative even if `.env` later sets the variable.
if ALLOW_REMOTE_TESTS=1 require_local_test_database \
  'postgres://rf:x@db.example.com:5432/rf_platform' '' >/dev/null 2>&1; then
  fail '.env-style ALLOW_REMOTE_TESTS=1 beat an empty captured snapshot'
fi

# The legacy internal names are not an interface; a .env value must not work.
if RF_TEST_DB_GUARD_ALLOW_REMOTE=1 RF_TEST_DB_GUARD_CAPTURED=1 \
  require_local_test_database \
  'postgres://rf:x@db.example.com:5432/rf_platform' '' >/dev/null 2>&1; then
  fail 'internal guard variables enabled remote tests'
fi

tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT
cat >"$tmp_dir/.env" <<'EOF'
ALLOW_REMOTE_TESTS=1
RF_ALLOW_REMOTE_TESTS_BEFORE_ENV=1
RF_ALLOW_REMOTE_TESTS_ORIGIN=environment
RF_TEST_DB_GUARD_ALLOW_REMOTE=1
RF_TEST_DB_GUARD_CAPTURED=1
EOF

# Direct-shell path: the snapshot is taken before `.env` is sourced, so a file
# value cannot enable the guard.
if (
  unset ALLOW_REMOTE_TESTS
  rf_allow_remote_tests="${ALLOW_REMOTE_TESTS:-}"
  readonly rf_allow_remote_tests
  set -a
  # shellcheck disable=SC1090,SC1091
  source "$tmp_dir/.env"
  set +a
  require_local_test_database \
    'postgres://rf:x@db.example.com:5432/rf_platform' "$rf_allow_remote_tests" \
    >/dev/null 2>&1
); then
  fail '.env ALLOW_REMOTE_TESTS=1 enabled the guard in the direct-shell path'
fi

# Makefile path: include the real Makefile next to a temporary `.env`. The
# Makefile must not parse `.env` or export the file's override (or the legacy
# internal names) to a recipe; an operator environment/command-line value must
# still reach it.
cat >"$tmp_dir/probe.sh" <<'PROBE'
#!/usr/bin/env bash
if [[ -v ALLOW_REMOTE_TESTS ]]; then echo allow_present=yes; else echo allow_present=no; fi
printf 'allow_value=%s\n' "${ALLOW_REMOTE_TESTS-}"
if [[ -v RF_TEST_DB_GUARD_ALLOW_REMOTE ]]; then echo internal=yes; else echo internal=no; fi
rf_allow_remote_tests="${ALLOW_REMOTE_TESTS:-}"
readonly rf_allow_remote_tests
source "$RF_REPO_ROOT/scripts/lib/test-db-guard.sh"
if require_local_test_database \
  'postgres://rf:x@db.example.com:5432/rf_platform' "$rf_allow_remote_tests" \
  >/dev/null 2>&1; then
  echo guard=allowed
else
  echo guard=refused
fi
PROBE
chmod +x "$tmp_dir/probe.sh"
{
  printf 'include %s/Makefile\n\n' "$repo_root"
  printf "guard-probe:\n\t@RF_REPO_ROOT='%s' ./probe.sh\n" "$repo_root"
} >"$tmp_dir/Makefile"

expect_make_refused() {
  local what="$1" output
  output=$(make -s -C "$tmp_dir" guard-probe)
  if [[ "$output" == *"guard=allowed"* ]] \
    || [[ "$output" == *"allow_present=yes"* ]]; then
    fail "make accepted remote tests with $what: $output"
  fi
}

make_output=$(make -s -C "$tmp_dir" guard-probe)
if [[ "$make_output" != *"allow_present=no"* ]] \
  || [[ "$make_output" != *"internal=no"* ]] \
  || [[ "$make_output" != *"guard=refused"* ]]; then
  fail "make exported a .env ALLOW_REMOTE_TESTS override: $make_output"
fi

# Adversarial `.env` files must not be able to enable the override, forge the
# old pre-include snapshot variables, or run Make-syntax directives at all.
cat >"$tmp_dir/.env" <<'EOF'
ALLOW_REMOTE_TESTS=1
EOF
expect_make_refused "ALLOW_REMOTE_TESTS=1"

cat >"$tmp_dir/.env" <<'EOF'
override ALLOW_REMOTE_TESTS := 1
EOF
expect_make_refused "an override directive"

cat >"$tmp_dir/.env" <<'EOF'
RF_ALLOW_REMOTE_TESTS_BEFORE_ENV=1
RF_ALLOW_REMOTE_TESTS_ORIGIN=environment
EOF
expect_make_refused "forged snapshot value and origin"

marker="$tmp_dir/.env-was-parsed"
cat >"$tmp_dir/.env" <<EOF
override ALLOW_REMOTE_TESTS := 1
RF_DIRECTIVE_MARKER := \$(shell touch "$marker")
EOF
expect_make_refused "an override directive with a shell function"
[[ ! -e "$marker" ]] ||
  fail 'make parsed .env as Make syntax and executed a shell function'

cat >"$tmp_dir/.env" <<'EOF'
RF_ALLOW_REMOTE_TESTS_BEFORE_ENV=1
EOF
expect_make_refused "a forged snapshot value only"

cat >"$tmp_dir/.env" <<'EOF'
RF_ALLOW_REMOTE_TESTS_ORIGIN=environment
EOF
expect_make_refused "a forged snapshot origin only"

cat >"$tmp_dir/.env" <<'EOF'
ALLOW_REMOTE_TESTS=1
RF_ALLOW_REMOTE_TESTS_BEFORE_ENV=1
RF_ALLOW_REMOTE_TESTS_ORIGIN=environment
EOF
expect_make_refused "ALLOW_REMOTE_TESTS=1 plus forged snapshots"

# An operator value must still win over the file's value.
cat >"$tmp_dir/.env" <<'EOF'
ALLOW_REMOTE_TESTS=1
RF_ALLOW_REMOTE_TESTS_BEFORE_ENV=1
RF_ALLOW_REMOTE_TESTS_ORIGIN=environment
EOF

make_output=$(make -s -C "$tmp_dir" guard-probe ALLOW_REMOTE_TESTS=1)
if [[ "$make_output" != *"allow_value=1"* ]] \
  || [[ "$make_output" != *"guard=allowed"* ]]; then
  fail "command-line ALLOW_REMOTE_TESTS was not preserved: $make_output"
fi

make_output=$(ALLOW_REMOTE_TESTS=from-env make -s -C "$tmp_dir" guard-probe)
if [[ "$make_output" != *"allow_value=from-env"* ]]; then
  fail "environment ALLOW_REMOTE_TESTS was shadowed by .env: $make_output"
fi

echo "test-db-guard ok"
