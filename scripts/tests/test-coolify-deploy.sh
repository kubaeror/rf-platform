#!/usr/bin/env bash
# Offline regression tests for scripts/coolify-deploy.sh.
#
# The suite never contacts Coolify or GHCR and never needs a token. It checks
# syntax and shellcheck, then exercises the deterministic dry run with dummy
# environment values and digest files.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
script="$repo_root/scripts/coolify-deploy.sh"
self="$repo_root/scripts/tests/test-coolify-deploy.sh"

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

tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/rf-coolify-deploy-test.XXXXXX")
trap 'rm -rf "$tmp_dir"' EXIT

digest_dir="$tmp_dir/image-digests"
empty_digest_dir="$tmp_dir/empty-digests"
mkdir -p "$digest_dir" "$empty_digest_dir"
dummy_digest="sha256:$(printf 'a%.0s' {1..64})"
for image in api frontend live-workers watchdog ingestor backup; do
    printf '%s\n' "$dummy_digest" >"$digest_dir/${image}.txt"
done

dummy_commit=$(printf 'b%.0s' {1..40})
dummy_tag="sha-${dummy_commit}"

set_dummy_env() {
    local image_digest_dir="${1:-$digest_dir}"

    export COOLIFY_BASE_URL='https://coolify.example.test/'
    export COOLIFY_API_TOKEN='do-not-print-this-token'
    export IMAGE_TAG="$dummy_tag"
    export GHCR_IMAGE_PREFIX='ghcr.io/example/rf-platform/'
    export COOLIFY_APP_MIGRATE_UUID='migrateuuid'
    export COOLIFY_APP_API_UUID='apiuuid'
    export COOLIFY_APP_FRONTEND_UUID='frontenduuid'
    export COOLIFY_APP_LIVE_WORKERS_UUID='liveworkersuuid'
    export COOLIFY_APP_WATCHDOG_UUID='watchdoguuid'
    export API_PUBLIC_URL='https://api.example.test/'
    export FRONTEND_PUBLIC_URL='https://www.example.test/'
    export IMAGE_DIGEST_DIR="$image_digest_dir"
    unset COOLIFY_APP_INGESTOR_UUID COOLIFY_APP_BACKUP_UUID
    unset COOLIFY_DEPLOY_TIMEOUT_SECS COOLIFY_POLL_INTERVAL_SECS
    unset COOLIFY_HEALTH_TIMEOUT_SECS COOLIFY_HEALTH_INTERVAL_SECS
}

line_of() {
    awk -v needle="$1" 'index($0, needle) { print NR; exit }' <<<"$output"
}

assert_before() {
    local first="$1" second="$2" first_line second_line

    first_line=$(line_of "$first")
    second_line=$(line_of "$second")
    [[ -n "$first_line" ]] || fail "missing output line containing: $first"
    [[ -n "$second_line" ]] || fail "missing output line containing: $second"
    if ((first_line >= second_line)); then
        fail "expected '$first' before '$second'"
    fi
}

count_lines() {
    grep -c "$1" <<<"$output" || true
}

# 1. The dry run succeeds and prints the ordered apps, PATCH lines, deploy
#    lines, waits, health checks, and digest checks.
if ! output=$(set_dummy_env; "$script" --dry-run 2>&1); then
    fail "dry run failed: $output"
fi

headers=$(grep -E '^== \[[0-9]/5\] ' <<<"$output" || true)
expected_headers=$'== [1/5] migrate ==\n== [2/5] api ==\n== [3/5] frontend ==\n== [4/5] live-workers ==\n== [5/5] watchdog =='
if [[ "$headers" != "$expected_headers" ]]; then
    fail "unexpected app order: ${headers}"
fi
pass "dry run app order"

[[ "$(count_lines '^PATCH ')" == "5" ]] || fail "expected 5 PATCH lines"
[[ "$(count_lines '^DEPLOY ')" == "5" ]] || fail "expected 5 DEPLOY lines"
[[ "$(count_lines '^WAIT ')" == "5" ]] || fail "expected 5 WAIT lines"
[[ "$(count_lines '^HEALTH ')" == "2" ]] || fail "expected 2 HEALTH lines"
pass "dry run action counts"

for image in api frontend live-workers watchdog; do
    grep -Fq "docker_registry_image_name=ghcr.io/example/rf-platform/${image}" <<<"$output" \
        || fail "missing PATCH image for ${image}"
done
grep -Fq "docker_registry_image_tag=${dummy_tag}" <<<"$output" \
    || fail "missing immutable image tag"
grep -Fq "VERIFY (dry-run) ghcr.io/example/rf-platform/api:${dummy_tag} has digest ${dummy_digest}" <<<"$output" \
    || fail "missing digest verification line"
grep -Fq "HEALTH api: GET https://api.example.test/ready" <<<"$output" \
    || fail "missing API /ready health check"
grep -Fq "HEALTH frontend: GET https://www.example.test/" <<<"$output" \
    || fail "missing frontend / health check"
pass "dry run image names, tag, digest, health checks"

if grep -Fq 'do-not-print-this-token' <<<"$output"; then
    fail "the dry run leaked COOLIFY_API_TOKEN"
fi
pass "token is not printed"

assert_before \
    "PATCH https://coolify.example.test/api/v1/applications/migrateuuid" \
    "DEPLOY https://coolify.example.test/api/v1/deploy?uuid=migrateuuid"
assert_before \
    "DEPLOY https://coolify.example.test/api/v1/deploy?uuid=migrateuuid" \
    "PATCH https://coolify.example.test/api/v1/applications/apiuuid"
assert_before \
    "HEALTH api: GET https://api.example.test/ready" \
    "PATCH https://coolify.example.test/api/v1/applications/frontenduuid"
pass "dry run ordering"

# 2. A missing required environment variable fails with a clear message.
if output=$(set_dummy_env; unset COOLIFY_BASE_URL COOLIFY_APP_API_UUID; "$script" --dry-run 2>&1); then
    fail "the dry run accepted missing required environment variables"
fi
grep -Fq 'missing required environment variables' <<<"$output" \
    || fail "missing required environment message: $output"
grep -Fq 'COOLIFY_BASE_URL' <<<"$output" || fail "missing COOLIFY_BASE_URL in the error"
grep -Fq 'COOLIFY_APP_API_UUID' <<<"$output" || fail "missing COOLIFY_APP_API_UUID in the error"
pass "missing environment variables fail closed"

# 3. A moving tag is rejected before any PATCH.
if output=$(set_dummy_env; export IMAGE_TAG='latest'; "$script" --dry-run 2>&1); then
    fail "the dry run accepted the latest tag"
fi
grep -Fq 'IMAGE_TAG must be sha-' <<<"$output" || fail "missing immutable tag error"
pass "moving tags are rejected"

# 4. Missing digest artifacts fail unless verification is explicitly skipped.
if output=$(set_dummy_env "$empty_digest_dir"; "$script" --dry-run 2>&1); then
    fail "the dry run accepted missing digest files"
fi
grep -Fq 'missing image digest file' <<<"$output" || fail "missing digest file error"
pass "missing digest files fail closed"

if ! output=$(set_dummy_env "$empty_digest_dir"; "$script" --dry-run --skip-digest-verify 2>&1); then
    fail "the skip-digest-verify dry run failed: $output"
fi
grep -Fq 'SKIP digest verification' <<<"$output" || fail "missing digest skip message"
pass "digest verification can be skipped explicitly"

# 5. Optional image-only apps are patched, never deployed, and do not change
#    the five-app deploy order.
if ! output=$(set_dummy_env; export COOLIFY_APP_INGESTOR_UUID='ingestoruuid' COOLIFY_APP_BACKUP_UUID='backupuuid'; "$script" --dry-run 2>&1); then
    fail "the optional image-only dry run failed: $output"
fi
grep -Fq '== [image-only] ingestor ==' <<<"$output" || fail "missing ingestor image-only step"
grep -Fq '== [image-only] backup ==' <<<"$output" || fail "missing backup image-only step"
[[ "$(count_lines '^PATCH ')" == "7" ]] || fail "expected 7 PATCH lines with image-only apps"
[[ "$(count_lines '^DEPLOY ')" == "5" ]] || fail "image-only apps must not be deployed"
if grep -Fq 'DEPLOY https://coolify.example.test/api/v1/deploy?uuid=ingestoruuid' <<<"$output"; then
    fail "the ingestor image-only app was deployed"
fi
if grep -Fq 'DEPLOY https://coolify.example.test/api/v1/deploy?uuid=backupuuid' <<<"$output"; then
    fail "the backup image-only app was deployed"
fi
pass "image-only apps are patch-only"

# 6. Unknown arguments and --help behave.
if output=$(set_dummy_env; "$script" --bogus 2>&1); then
    fail "an unknown argument was accepted"
fi
grep -Fq 'unknown argument' <<<"$output" || fail "missing unknown argument error"

if ! output=$(set_dummy_env; "$script" --help 2>&1); then
    fail "--help failed: $output"
fi
grep -Fq 'Usage: scripts/coolify-deploy.sh' <<<"$output" || fail "missing usage text"
pass "argument handling"

printf 'coolify deploy tests ok\n'
