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

digest_dir="$tmp_dir/image-digests"
empty_digest_dir="$tmp_dir/empty-digests"
mkdir -p "$digest_dir" "$empty_digest_dir"
dummy_digest="sha256:$(printf 'a%.0s' {1..64})"
for image in migrate api frontend live-workers watchdog ingestor backup; do
    printf '%s\n' "$dummy_digest" >"$digest_dir/${image}.txt"
done

dummy_commit=$(printf 'b%.0s' {1..40})
dummy_tag="sha-${dummy_commit}"
fake_image_prefix="ghcr.io/example/rf-platform"
previous_tag="sha-$(printf 'e%.0s' {1..40})"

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
    unset POST_MIGRATE_SCRIPT
}

fake_server="$tmp_dir/fake-coolify.py"
cat >"$fake_server" <<'PY'
#!/usr/bin/env python3
"""Minimal fake Coolify API for test-coolify-deploy.sh."""
import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

SCENARIO = os.environ["SCENARIO"]
LOG_PATH = os.environ["LOG_PATH"]
PORT_FILE = os.environ["PORT_FILE"]
PREVIOUS_TAG = os.environ["PREVIOUS_TAG"]
PREVIOUS_NAME = os.environ.get("PREVIOUS_NAME", "ghcr.io/example/rf-platform/api")
deploy_counts = {}


def record(line):
    with open(LOG_PATH, "a", encoding="utf-8") as fh:
        fh.write(line + "\n")


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        return

    def send_json(self, status, payload):
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def send_status(self, status):
        self.send_response(status)
        self.send_header("content-length", "0")
        self.end_headers()

    def do_PATCH(self):
        length = int(self.headers.get("content-length", "0"))
        body = self.rfile.read(length).decode()
        record(f"PATCH {self.path} {body}")
        self.send_json(200, {"ok": True})

    def do_POST(self):
        parsed = urlparse(self.path)
        path = parsed.path
        length = int(self.headers.get("content-length", "0"))
        body = self.rfile.read(length).decode()
        record(f"POST {self.path} {body}")

        if path == "/api/v1/deploy":
            uuid = parse_qs(parsed.query).get("uuid", [""])[0]
            if SCENARIO == "migrate-no-uuid" and uuid == "migrateuuid":
                self.send_json(200, {"deployments": []})
                return
            if SCENARIO == "frontend-no-uuid" and uuid == "frontenduuid":
                self.send_json(200, {"deployments": []})
                return
            deploy_counts[uuid] = deploy_counts.get(uuid, 0) + 1
            self.send_json(200, {"deployments": [
                {"deployment_uuid": f"dep-{uuid}-{deploy_counts[uuid]}"}
            ]})
            return

        self.send_json(404, {"message": "not found"})

    def do_GET(self):
        parsed = urlparse(self.path)
        path = parsed.path
        record(f"GET {self.path}")

        if path == "/ready":
            self.send_status(503 if SCENARIO == "ready-fail" else 200)
            return
        if path == "/":
            self.send_status(200)
            return

        if path.startswith("/api/v1/deployments/"):
            self.send_json(200, {"status": "finished"})
            return

        if path.startswith("/api/v1/applications/"):
            uuid = path.rsplit("/", 1)[-1]
            if SCENARIO == "git-source" and uuid == "frontenduuid":
                self.send_json(200, {
                    "status": "running:healthy",
                    "docker_registry_image_name": "",
                    "docker_registry_image_tag": "",
                    "git_repository": "https://github.com/example/repo.git",
                    "build_pack": "nixpacks",
                })
                return
            if uuid == "apiuuid":
                self.send_json(200, {
                    "status": "running:healthy",
                    "docker_registry_image_name": PREVIOUS_NAME,
                    "docker_registry_image_tag": PREVIOUS_TAG,
                    "git_repository": None,
                    "build_pack": "dockerimage",
                })
                return
            self.send_json(200, {
                "status": "running:healthy",
                "docker_registry_image_name": "ghcr.io/example/rf-platform/app",
                "docker_registry_image_tag": PREVIOUS_TAG,
                "git_repository": None,
                "build_pack": "dockerimage",
            })
            return

        self.send_json(404, {"message": "not found"})


if __name__ == "__main__":
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    with open(PORT_FILE, "w", encoding="utf-8") as fh:
        fh.write(str(server.server_address[1]))
    server.serve_forever()
PY

server_pid=""
FAKE_RC=1
FAKE_LOG=""
FAKE_OUT=""
FAKE_PORT=""

cleanup() {
    if [[ -n "${server_pid:-}" ]]; then
        kill "$server_pid" 2>/dev/null || true
        wait "$server_pid" 2>/dev/null || true
    fi
    rm -rf "$tmp_dir"
}
trap cleanup EXIT

for command_name in python3 jq curl; do
    if ! command -v "$command_name" >/dev/null 2>&1; then
        fail "fake-server tests require ${command_name}"
    fi
done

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

count_lines_in_file() {
    grep -c "$1" "$2" || true
}

count_fixed_in_file() {
    grep -Fc "$1" "$2" || true
}

run_fake_scenario() {
    local scenario="$1" port_file i
    FAKE_LOG="$tmp_dir/${scenario}.log"
    FAKE_OUT="$tmp_dir/${scenario}.out"
    port_file="$tmp_dir/${scenario}.port"
    FAKE_RC=1
    : >"$FAKE_LOG"
    rm -f "$port_file"

    SCENARIO="$scenario" \
        LOG_PATH="$FAKE_LOG" \
        PORT_FILE="$port_file" \
        PREVIOUS_TAG="$previous_tag" \
        PREVIOUS_NAME="${fake_image_prefix}/api" \
        python3 "$fake_server" 2>"$tmp_dir/${scenario}.server.err" &
    server_pid=$!

    for ((i = 0; i < 100; i++)); do
        [[ -s "$port_file" ]] && break
        sleep 0.05
    done
    if [[ ! -s "$port_file" ]]; then
        fail "fake server did not start for ${scenario}: $(cat "$tmp_dir/${scenario}.server.err" 2>/dev/null || true)"
    fi
    FAKE_PORT=$(cat "$port_file")

    if env \
        COOLIFY_BASE_URL="http://127.0.0.1:${FAKE_PORT}" \
        COOLIFY_API_TOKEN='do-not-print-this-token' \
        IMAGE_TAG="$dummy_tag" \
        GHCR_IMAGE_PREFIX="$fake_image_prefix" \
        COOLIFY_APP_MIGRATE_UUID='migrateuuid' \
        COOLIFY_APP_API_UUID='apiuuid' \
        COOLIFY_APP_FRONTEND_UUID='frontenduuid' \
        COOLIFY_APP_LIVE_WORKERS_UUID='liveworkersuuid' \
        COOLIFY_APP_WATCHDOG_UUID='watchdoguuid' \
        POST_MIGRATE_SCRIPT="${POST_MIGRATE_SCRIPT:-}" \
        API_PUBLIC_URL="http://127.0.0.1:${FAKE_PORT}" \
        FRONTEND_PUBLIC_URL="http://127.0.0.1:${FAKE_PORT}" \
        COOLIFY_POLL_INTERVAL_SECS=1 \
        COOLIFY_DEPLOY_TIMEOUT_SECS=5 \
        COOLIFY_HEALTH_TIMEOUT_SECS=2 \
        COOLIFY_HEALTH_INTERVAL_SECS=1 \
        "$script" --skip-digest-verify >"$FAKE_OUT" 2>&1; then
        FAKE_RC=0
    else
        FAKE_RC=$?
    fi

    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
    server_pid=""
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

for image in migrate api frontend live-workers watchdog; do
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

# 7. Fake Coolify server: normal order, migration gate, and API rollback.
run_fake_scenario normal
if [[ "$FAKE_RC" != "0" ]]; then
    fail "normal fake deploy failed (rc=${FAKE_RC}): $(cat "$FAKE_OUT")"
fi
[[ "$(count_lines_in_file '^PATCH ' "$FAKE_LOG")" == "5" ]] \
    || fail "normal fake deploy did not patch five apps"
[[ "$(count_fixed_in_file 'POST /api/v1/deploy?uuid=' "$FAKE_LOG")" == "5" ]] \
    || fail "normal fake deploy did not trigger five deployments"
[[ "$(count_fixed_in_file 'PATCH /api/v1/applications/apiuuid' "$FAKE_LOG")" == "1" ]] \
    || fail "normal fake deploy unexpectedly rolled back the API"
grep -Fq "Deploy complete: ${dummy_tag}" "$FAKE_OUT" || fail "normal fake deploy did not complete"
if grep -Fq 'do-not-print-this-token' "$FAKE_OUT"; then
    fail "the real deploy path leaked COOLIFY_API_TOKEN"
fi
pass "fake server: normal order"

run_fake_scenario migrate-no-uuid
if [[ "$FAKE_RC" == "0" ]]; then
    fail "a migration without a deployment UUID was accepted"
fi
grep -Fq 'no deployment UUID' "$FAKE_OUT" || fail "missing migration deployment UUID error"
[[ "$(count_fixed_in_file 'PATCH /api/v1/applications/apiuuid' "$FAKE_LOG")" == "0" ]] \
    || fail "the API was patched after the migration trigger returned no deployment UUID"
[[ "$(count_fixed_in_file 'POST /api/v1/deploy?uuid=apiuuid' "$FAKE_LOG")" == "0" ]] \
    || fail "the API was deployed after the migration trigger returned no deployment UUID"
pass "fake server: migration requires a deployment UUID"

run_fake_scenario frontend-no-uuid
if [[ "$FAKE_RC" == "0" ]]; then
    fail "a service app without a deployment UUID was accepted"
fi
grep -Fq 'no deployment UUID' "$FAKE_OUT" || fail "missing service deployment UUID error"
[[ "$(count_lines_in_file '^PATCH ' "$FAKE_LOG")" == "3" ]] \
    || fail "unexpected PATCH count after the frontend trigger returned no deployment UUID"
[[ "$(count_fixed_in_file 'PATCH /api/v1/applications/liveworkersuuid' "$FAKE_LOG")" == "0" ]] \
    || fail "live-workers was patched after the frontend trigger returned no deployment UUID"
[[ "$(count_fixed_in_file 'PATCH /api/v1/applications/watchdoguuid' "$FAKE_LOG")" == "0" ]] \
    || fail "watchdog was patched after the frontend trigger returned no deployment UUID"
[[ "$(count_fixed_in_file 'POST /api/v1/deploy?uuid=liveworkersuuid' "$FAKE_LOG")" == "0" ]] \
    || fail "live-workers was deployed after the frontend trigger returned no deployment UUID"
pass "fake server: every app requires a deployment UUID"

run_fake_scenario git-source
if [[ "$FAKE_RC" == "0" ]]; then
    fail "a Git-sourced application was accepted"
fi
grep -Fq 'not a Docker-image application' "$FAKE_OUT" \
    || fail "missing Git-source rejection error"
[[ "$(count_lines_in_file '^PATCH ' "$FAKE_LOG")" == "0" ]] \
    || fail "a Git-sourced application was patched before failing"
[[ "$(count_fixed_in_file 'POST /api/v1/deploy?uuid=' "$FAKE_LOG")" == "0" ]] \
    || fail "a Git-sourced application was deployed before failing"
pass "fake server: Git-sourced applications fail before PATCH"

run_fake_scenario ready-fail
if [[ "$FAKE_RC" == "0" ]]; then
    fail "an API /ready failure was accepted"
fi
grep -Fq 'ROLLBACK api' "$FAKE_OUT" || fail "missing API rollback log"
[[ "$(count_fixed_in_file 'PATCH /api/v1/applications/apiuuid' "$FAKE_LOG")" == "2" ]] \
    || fail "the API was not patched back to the previous tag"
[[ "$(count_fixed_in_file 'POST /api/v1/deploy?uuid=apiuuid' "$FAKE_LOG")" == "2" ]] \
    || fail "the API rollback deployment was not triggered"
grep -Fq "$previous_tag" "$FAKE_LOG" || fail "the rollback did not use the previous tag"
[[ "$(count_fixed_in_file 'PATCH /api/v1/applications/frontenduuid' "$FAKE_LOG")" == "0" ]] \
    || fail "the frontend was patched after the API /ready failure"
pass "fake server: API /ready failure rolls back and stops"

hook_ok="$tmp_dir/hook-ok"
hook_marker="$tmp_dir/hook-ran"
printf '#!/usr/bin/env bash\ntouch %q\n' "$hook_marker" >"$hook_ok"
chmod +x "$hook_ok"
if ! output=$(set_dummy_env; POST_MIGRATE_SCRIPT="$hook_ok" "$script" --dry-run 2>&1); then
    fail "dry run with POST_MIGRATE_SCRIPT failed: $output"
fi
[[ ! -e "$hook_marker" ]] || fail "POST_MIGRATE_SCRIPT ran during dry-run"
pass "dry run skips the post-migrate hook"

hook_fail="$tmp_dir/hook-fail"
printf '#!/usr/bin/env bash\nexit 7\n' >"$hook_fail"
chmod +x "$hook_fail"
POST_MIGRATE_SCRIPT="$hook_fail" run_fake_scenario post-migrate-fail
if [[ "$FAKE_RC" == "0" ]]; then
    fail "a POST_MIGRATE_SCRIPT failure was accepted"
fi
grep -Fq 'POST-MIGRATE' "$FAKE_OUT" || fail "missing post-migrate hook log"
[[ "$(count_fixed_in_file 'POST /api/v1/deploy?uuid=apiuuid' "$FAKE_LOG")" == "0" ]] \
    || fail "the API was deployed after the post-migrate hook failed"
pass "fake server: post-migrate hook failure stops before the API"

printf 'coolify deploy tests ok\n'
