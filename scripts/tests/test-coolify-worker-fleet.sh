#!/usr/bin/env bash
# Offline regression tests for scripts/coolify-worker-fleet.sh.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
script="$repo_root/scripts/coolify-worker-fleet.sh"
self="$repo_root/scripts/tests/test-coolify-worker-fleet.sh"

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

tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/rf-worker-fleet-test.XXXXXX")
log_file="$tmp_dir/requests.log"
port_file="$tmp_dir/port"
scenario_file="$tmp_dir/scenario"
: >"$log_file"
printf 'ok' >"$scenario_file"

python3 - "$port_file" "$log_file" "$scenario_file" <<'PY' &
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

port_file, log_file, scenario_file = sys.argv[1:4]
apps = [
    {"uuid": "a-uuid", "name": "rf-alpha-worker",
     "docker_registry_image_name": "ghcr.io/example/rf-platform/worker-runtime",
     "docker_registry_image_tag": "sha-old", "status": "running:unknown"},
    {"uuid": "b-uuid", "name": "rf-beta-worker",
     "docker_registry_image_name": "ghcr.io/example/rf-platform/worker-runtime",
     "docker_registry_image_tag": "sha-old", "status": "running:unknown"},
    {"uuid": "c-uuid", "name": "rf-live-workers",
     "docker_registry_image_name": "ghcr.io/example/rf-platform/live-workers",
     "docker_registry_image_tag": "sha-old", "status": "running:healthy"},
]


def log(line):
    with open(log_file, "a", encoding="utf-8") as fh:
        fh.write(line + "\n")


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        return

    def send_json(self, status, payload):
        body = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        parsed = urlparse(self.path)
        log(f"GET {self.path}")
        if parsed.path == "/api/v1/applications":
            self.send_json(200, apps)
            return
        if parsed.path.startswith("/api/v1/applications/"):
            uuid = parsed.path.rsplit("/", 1)[-1]
            app = next((item for item in apps if item["uuid"] == uuid), None)
            self.send_json(200, app) if app else self.send_json(404, {"message": "not found"})
            return
        if parsed.path.startswith("/api/v1/deployments/"):
            dep = parsed.path.rsplit("/", 1)[-1]
            failed = open(scenario_file).read().strip() == "fail-b" and dep == "dep-b-uuid"
            self.send_json(200, {"status": "failed" if failed else "finished"})
            return
        self.send_json(404, {"message": "not found"})

    def do_POST(self):
        parsed = urlparse(self.path)
        length = int(self.headers.get("content-length", "0"))
        body = self.rfile.read(length).decode()
        log(f"POST {self.path} {body}")
        if parsed.path == "/api/v1/deploy":
            uuid = parse_qs(parsed.query).get("uuid", [""])[0]
            self.send_json(200, {"deployments": [{"deployment_uuid": f"dep-{uuid}"}]})
            return
        self.send_json(404, {"message": "not found"})

    def do_PATCH(self):
        length = int(self.headers.get("content-length", "0"))
        body = self.rfile.read(length).decode()
        log(f"PATCH {self.path} {body}")
        self.send_json(200, {"ok": True})


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
with open(port_file, "w", encoding="utf-8") as fh:
    fh.write(str(server.server_address[1]))
server.serve_forever()
PY
server_pid=$!
cleanup() {
    kill "$server_pid" 2>/dev/null || true
    rm -rf "$tmp_dir"
}
trap cleanup EXIT

for _ in $(seq 1 50); do
    [[ -s "$port_file" ]] && break
    sleep 0.1
done
[[ -s "$port_file" ]] || fail "fake server did not start"
port=$(cat "$port_file")

export COOLIFY_BASE_URL="http://127.0.0.1:${port}"
export COOLIFY_API_TOKEN="dummy-token"
dummy_tag="sha-$(printf 'a%.0s' {1..40})"
export IMAGE_TAG="$dummy_tag"
unset COOLIFY_WORKER_IMAGE COOLIFY_WORKER_TIMEOUT_SECS COOLIFY_WORKER_POLL_SECS

: >"$log_file"
status_output=$("$script" --status)
grep -q "rf-alpha-worker" <<<"$status_output" || fail "status misses alpha"
grep -q "rf-beta-worker" <<<"$status_output" || fail "status misses beta"
! grep -q "rf-live-workers" <<<"$status_output" || fail "status includes live-workers"
! grep -q "PATCH" "$log_file" || fail "status must not patch"
pass "status discovery"

: >"$log_file"
dry_output=$("$script" --dry-run --only rf-alpha-worker)
grep -q "would patch a-uuid" <<<"$dry_output" || fail "dry-run misses alpha"
! grep -q "PATCH" "$log_file" || fail "dry-run must not patch"
pass "dry-run"

: >"$log_file"
"$script" >/dev/null
grep -q "PATCH /api/v1/applications/a-uuid" "$log_file" || fail "alpha not patched"
grep -q "PATCH /api/v1/applications/b-uuid" "$log_file" || fail "beta not patched"
! grep -q "PATCH /api/v1/applications/c-uuid" "$log_file" || fail "live-workers must not be patched"
! grep -q "POST /api/v1/deploy?uuid=c-uuid" "$log_file" || fail "live-workers must not be deployed"
grep -q "POST /api/v1/deploy?uuid=a-uuid" "$log_file" || fail "alpha not deployed"
grep -q "POST /api/v1/deploy?uuid=b-uuid" "$log_file" || fail "beta not deployed"
pass "fleet update"

printf 'fail-b' >"$scenario_file"
: >"$log_file"
if "$script" >/dev/null 2>&1; then
    fail "failed beta deployment must exit non-zero"
fi
grep -q "PATCH /api/v1/applications/a-uuid" "$log_file" || fail "alpha not attempted before failure"
grep -q "PATCH /api/v1/applications/b-uuid" "$log_file" || fail "beta failure not attempted"
pass "failure is reported after attempting every worker"

pass "all worker-fleet tests"
