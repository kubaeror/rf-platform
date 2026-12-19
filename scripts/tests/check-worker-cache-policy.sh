#!/usr/bin/env bash
# Static policy gate for HTTP data-fetch modules.
#
# Every module that performs HTTP requests in worker-runtime, live-workers,
# uke-ingestor or watchdog-bot must use the shared fetch-runtime/fetch_cache
# contract, or be an explicit, documented exception in this allowlist.
#
# Usage:
#   scripts/tests/check-worker-cache-policy.sh [--root DIR]
#   scripts/tests/check-worker-cache-policy.sh --self-test
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/../.." && pwd)"

is_allowlisted() {
  local file="$1"
  local base name
  case "$file" in
    */watchdog-bot/*)
      return 0
      ;;
    */network-history-snapshot/*)
      return 0
      ;;
  esac

  base="$(basename -- "$file")"
  name="${base%.rs}"
  name="${name//_/-}"
  case "$name" in
    repeaterbook|bts-matcher|aprs|sondehub|network-history-snapshot)
      return 0
      ;;
    # Offline CLI imports (network-ref-import, network-route-import,
    # network-performance-import, network-bandwidth-import,
    # network-routing-import, network-ixp-traffic-import, network-ooni-import,
    # network-coverage-import, network-facility-context-import, ...).
    network-*-import)
      return 0
      ;;
  esac
  return 1
}

# Strip whole-line comments before looking for code references so a comment
# mentioning fetch_runtime cannot satisfy the gate.
code_lines() {
  local file="$1"
  sed '/^#\[cfg(test)\]/,$d' "$file" | grep -Ev '^[[:space:]]*//' || true
}

uses_http_client() {
  local file="$1"
  code_lines "$file" | grep -Eq \
    'reqwest::(Client|ClientBuilder|get|post|put|delete|patch|Request|Response|header|StatusCode|Method|redirect|blocking)|use[[:space:]]+reqwest|ureq::|hyper::|HttpClient|http_client|TcpStream::connect|https?://'
}

uses_fetch_runtime() {
  local file="$1"
  code_lines "$file" | grep -Eq 'fetch_runtime|fetch_cache'
}

check_root() {
  local root="$1"
  local scanned=0
  local allowlisted=0
  local failed=0
  local file rel
  local -a scan_dirs=(
    "backend/crates/worker-runtime/src/sources"
    "backend/crates/worker-runtime/src/bin"
    "backend/crates/live-workers/src/sources"
    "backend/crates/uke-ingestor/src"
    "backend/crates/uke-ingestor/src/sources"
    "backend/crates/watchdog-bot/src"
  )

  shopt -s nullglob
  for rel in "${scan_dirs[@]}"; do
    local dir="$root/$rel"
    [[ -d "$dir" ]] || continue
    for file in "$dir"/*.rs; do
      scanned=$((scanned + 1))
      if is_allowlisted "$file"; then
        allowlisted=$((allowlisted + 1))
        continue
      fi
      case "$(basename -- "$file")" in
        lib.rs|mod.rs)
          # Wiring/re-export files are not HTTP implementations.
          continue
          ;;
      esac
      if uses_http_client "$file" && ! uses_fetch_runtime "$file"; then
        echo "worker cache policy failed: $file uses HTTP without fetch_runtime/fetch_cache (add cache/budget/record_* or an explicit allowlist entry)" >&2
        failed=1
      fi
    done
  done
  shopt -u nullglob

  if (( failed != 0 )); then
    return 1
  fi
  echo "worker cache policy ok: $scanned scanned, $allowlisted allowlisted"
}

self_test() {
  local tmp ok_output bad_output failed=0 tmp_parent
  tmp_parent="${TMPDIR:-/tmp}"
  if [[ ! -d "$tmp_parent" ]]; then
    tmp_parent="/tmp"
  fi
  tmp="$(mktemp -d "$tmp_parent/worker-cache-policy.XXXXXX")"
  trap 'rm -rf "$tmp"' RETURN

  mkdir -p \
    "$tmp/backend/crates/worker-runtime/src/sources" \
    "$tmp/backend/crates/live-workers/src/sources" \
    "$tmp/backend/crates/uke-ingestor/src" \
    "$tmp/backend/crates/watchdog-bot/src"

  cat >"$tmp/backend/crates/worker-runtime/src/sources/good_http.rs" <<'RS'
use reqwest::Client;
pub async fn run() -> isize {
    let _ = fetch_runtime::reserve_budget;
    let _ = Client::new();
    0
}
RS
  cat >"$tmp/backend/crates/worker-runtime/src/sources/repeaterbook.rs" <<'RS'
use reqwest::Client;
pub fn manual() -> isize {
    let _ = Client::new();
    0
}
RS
  cat >"$tmp/backend/crates/worker-runtime/src/sources/network_ref_import.rs" <<'RS'
use reqwest::Client;
pub fn offline_cli() -> isize {
    let _ = Client::new();
    0
}
RS
  cat >"$tmp/backend/crates/live-workers/src/sources/brandmeister.rs" <<'RS'
use reqwest::Client;
pub fn poll() -> isize {
    let _ = fetch_runtime::record_success;
    let _ = Client::new();
    0
}
RS
  cat >"$tmp/backend/crates/live-workers/src/sources/sondehub.rs" <<'RS'
use reqwest::Client;
pub fn stream() -> isize {
    let _ = Client::new();
    0
}
RS
  cat >"$tmp/backend/crates/uke-ingestor/src/http.rs" <<'RS'
use reqwest::Client;
pub fn cached() -> isize {
    let _ = fetch_cache::conditional_headers;
    let _ = Client::new();
    0
}
RS
  cat >"$tmp/backend/crates/watchdog-bot/src/health.rs" <<'RS'
use reqwest::Client;
pub fn notify() -> isize {
    let _ = Client::new();
    0
}
RS

  if ! ok_output="$(check_root "$tmp" 2>&1)"; then
    echo "self-test failed: baseline fixture was rejected: $ok_output" >&2
    rm -rf "$tmp"
    return 1
  fi
  if [[ "$ok_output" != *"worker cache policy ok"* ]]; then
    echo "self-test failed: baseline fixture lacked success output: $ok_output" >&2
    rm -rf "$tmp"
    return 1
  fi

  for rel in \
    "backend/crates/worker-runtime/src/sources/new_http.rs" \
    "backend/crates/live-workers/src/sources/new_http.rs" \
    "backend/crates/uke-ingestor/src/new_http.rs"; do
    cat >"$tmp/$rel" <<'RS'
use reqwest::Client;
pub fn new_http_worker() -> isize {
    let _ = Client::new();
    0
}
RS
    if bad_output="$(check_root "$tmp" 2>&1)"; then
      echo "self-test failed: new HTTP module $rel was not rejected" >&2
      failed=1
    elif [[ "$bad_output" != *"new_http.rs"* ]]; then
      echo "self-test failed: rejection for $rel did not name the module: $bad_output" >&2
      failed=1
    fi
    rm -f "$tmp/$rel"
  done

  rm -rf "$tmp"
  if (( failed != 0 )); then
    return 1
  fi
  echo "worker cache policy self-test ok"
}

mode="check"
root="$repo_root"
while (($# > 0)); do
  case "$1" in
    --self-test)
      mode="self-test"
      shift
      ;;
    --root)
      if (($# < 2)); then
        echo "--root requires a directory" >&2
        exit 2
      fi
      root="$2"
      shift 2
      ;;
    -h|--help)
      echo "usage: $0 [--root DIR] | --self-test"
      exit 0
      ;;
    *)
      if [[ -d "$1" && "$mode" == "check" ]]; then
        root="$1"
        shift
      else
        echo "unknown argument: $1" >&2
        exit 2
      fi
      ;;
  esac
done

if [[ "$mode" == "self-test" ]]; then
  self_test
else
  check_root "$root"
fi
