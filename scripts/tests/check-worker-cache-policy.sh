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

# Strip Rust comments (line and nested block comments), string/raw-string and
# char literals, and #[cfg(test)] sections, so mentions in comments or strings
# cannot satisfy any policy check.
sanitized_code() {
  local file="$1"
  python3 - "$file" <<'PY'
import pathlib
import sys

text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace")
lines = text.splitlines(keepends=True)
cut = len(lines)
for idx, line in enumerate(lines):
    if line.lstrip().startswith("#[cfg(test)]"):
        cut = idx
        break
text = "".join(lines[:cut])

out = []
i = 0
n = len(text)
while i < n:
    ch = text[i]
    if ch == "/" and i + 1 < n and text[i + 1] == "/":
        out.append("  ")
        i += 2
        while i < n and text[i] != "\n":
            out.append(" ")
            i += 1
        continue
    if ch == "/" and i + 1 < n and text[i + 1] == "*":
        depth = 1
        out.append("  ")
        i += 2
        while i < n and depth:
            if text.startswith("/*", i):
                depth += 1
                out.append("  ")
                i += 2
            elif text.startswith("*/", i):
                depth -= 1
                out.append("  ")
                i += 2
            else:
                out.append("\n" if text[i] == "\n" else " ")
                i += 1
        continue

    raw_prefix = 0
    if ch == "r":
        raw_prefix = 1
    elif ch in ("b", "c") and i + 1 < n and text[i + 1] == "r":
        raw_prefix = 2
    if raw_prefix:
        j = i + raw_prefix
        hashes = 0
        while j < n and text[j] == "#":
            hashes += 1
            j += 1
        if j < n and text[j] == '"':
            out.append('""')
            j += 1
            closing = '"' + "#" * hashes
            end = text.find(closing, j)
            if end == -1:
                i = n
            else:
                i = end + len(closing)
            continue

    if ch == '"':
        out.append('""')
        i += 1
        while i < n:
            if text[i] == "\\":
                i += 2
                continue
            if text[i] == '"':
                i += 1
                break
            i += 1
        continue

    if ch == "'":
        if i + 1 < n and text[i + 1] == "\\":
            j = i + 2
            if j < n:
                j += 1
            while j < n and text[j] != "'" and text[j] != "\n":
                j += 1
            if j < n and text[j] == "'":
                out.append("''")
                i = j + 1
                continue
        elif i + 2 < n and text[i + 2] == "'" and text[i + 1] != "\n":
            out.append("''")
            i += 3
            continue
        out.append(ch)
        i += 1
        continue

    out.append(ch)
    i += 1

sys.stdout.write("".join(out))
PY
}

uses_http_client_code() {
  local code="$1"
  printf '%s\n' "$code" | grep -E \
    'reqwest::(Client|ClientBuilder|get|post|put|delete|patch|Request|Response|header|StatusCode|Method|redirect|blocking)|use[[:space:]]+reqwest|ureq::|hyper::|HttpClient|http_client|TcpStream::connect' >/dev/null
}

uses_fetch_runtime_code() {
  local code="$1"
  printf '%s\n' "$code" | grep -E \
    '(^|[^A-Za-z0-9_])(fetch_runtime::|fetch_cache([^A-Za-z0-9_]|$))' >/dev/null
}

# Actual invocation of a crate-provided shared `http_cache` item. A local
# `mod http_cache` or a lookalike module such as `my_http_cache::` is rejected.
uses_shared_http_cache_code() {
  local code="$1"
  printf '%s\n' "$code" | grep -E \
    '(^|[^A-Za-z0-9_])http_cache::[A-Za-z_][A-Za-z0-9_]*[[:space:]]*\(' >/dev/null || return 1
  if printf '%s\n' "$code" | grep -E \
    '(^|[^A-Za-z0-9_])mod[[:space:]]+http_cache([^A-Za-z0-9_]|$)' >/dev/null; then
    return 1
  fi
  if printf '%s\n' "$code" | grep -E \
    'crate::sources::http_cache::[A-Za-z_][A-Za-z0-9_]*[[:space:]]*\(' >/dev/null; then
    return 0
  fi
  printf '%s\n' "$code" | grep -E \
    'use[[:space:]]+crate::sources::http_cache([^A-Za-z0-9_]|$)' >/dev/null
}

# The shared wrapper must itself contain non-comment code calling the
# fetch_runtime budget/conditional/record functions.
uses_shared_http_cache_helper_code() {
  local code="$1"
  printf '%s\n' "$code" | grep -E \
    '(^|[^A-Za-z0-9_])fetch_runtime::(reserve_budget|conditional_headers|record_success|record_not_modified|record_error)' >/dev/null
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

  local helper_file="$root/backend/crates/worker-runtime/src/sources/http_cache.rs"
  local helper_code=""
  local helper_valid=0
  if [[ -f "$helper_file" ]]; then
    helper_code="$(sanitized_code "$helper_file")"
  fi
  if [[ -n "$helper_code" ]] && uses_shared_http_cache_helper_code "$helper_code"; then
    helper_valid=1
  fi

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
      local file_code
      file_code="$(sanitized_code "$file")"
      if uses_http_client_code "$file_code" && ! uses_fetch_runtime_code "$file_code"; then
        if uses_shared_http_cache_code "$file_code"; then
          if (( helper_valid == 1 )); then
            continue
          fi
          echo "worker cache policy failed: $file uses HTTP via http_cache but $helper_file is missing or lacks fetch_runtime/fetch_cache (budget/conditional/record_*)" >&2
          failed=1
        else
          echo "worker cache policy failed: $file uses HTTP without fetch_runtime/fetch_cache (add cache/budget/record_* or an explicit allowlist entry)" >&2
          failed=1
        fi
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

  cat >"$tmp/backend/crates/worker-runtime/src/sources/http_cache.rs" <<'RS'
pub fn cached() -> isize {
    let _ = fetch_runtime::reserve_budget;
    0
}
RS
  cat >"$tmp/backend/crates/worker-runtime/src/sources/shared_helper_http.rs" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;

pub async fn run() -> isize {
    let _ = http_cache::last_success_at(0);
    let _ = Client::new();
    0
}
RS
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

  local helper_file="$tmp/backend/crates/worker-runtime/src/sources/http_cache.rs"
  local helper_content='pub fn cached() -> isize {
    let _ = fetch_runtime::reserve_budget;
    0
}'
  local bad_output=""

  # Merely mentioning the helper (unused import, comment, or string) is not
  # enough: the module must actually invoke an http_cache item.
  cat >"$tmp/backend/crates/worker-runtime/src/sources/mention_only.rs" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
// http_cache::last_success_at(pool)
pub fn mention_only() -> isize {
    let _ = "http_cache::last_success_at(pool)";
    let _ = Client::new();
    0
}
RS
  if bad_output="$(check_root "$tmp" 2>&1)"; then
    echo "self-test failed: module merely mentioning http_cache was not rejected" >&2
    failed=1
  elif [[ "$bad_output" != *"mention_only.rs"* ]]; then
    echo "self-test failed: mention-only rejection did not name module: $bad_output" >&2
    failed=1
  fi
  rm -f "$tmp/backend/crates/worker-runtime/src/sources/mention_only.rs"

  # Inline/block comments, strings, fake module names and a local `mod
  # http_cache` must not satisfy the shared-helper or fetch_runtime checks.
  local bypass_name bypass_file bypass_output
  for bypass_name in     inline_comment_http block_comment_http fake_helper_module \
    local_http_cache_mod inline_fetch_runtime block_fetch_runtime \
    string_fetch_runtime raw_string_http; do
    bypass_file="$tmp/backend/crates/worker-runtime/src/sources/$bypass_name.rs"
    case "$bypass_name" in
      inline_comment_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn inline_comment() -> isize {
    let _ = Client::new(); // http_cache::last_success_at(pool)
    0
}
RS
        ;;
      block_comment_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
/* http_cache::last_success_at(pool) */
pub fn block_comment() -> isize {
    let _ = Client::new();
    0
}
RS
        ;;
      fake_helper_module)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
pub fn fake_helper_module() -> isize {
    let _ = my_http_cache::last_success_at(0);
    let _ = Client::new();
    0
}
RS
        ;;
      local_http_cache_mod)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
mod http_cache {
    pub fn last_success_at(_: i32) {}
}
pub fn local_mod() -> isize {
    http_cache::last_success_at(0);
    let _ = Client::new();
    0
}
RS
        ;;
      inline_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn inline_fetch_runtime() -> isize {
    let _ = Client::new(); // fetch_runtime::reserve_budget
    0
}
RS
        ;;
      block_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
/* fetch_runtime::reserve_budget */
pub fn block_fetch_runtime() -> isize {
    let _ = Client::new();
    0
}
RS
        ;;
      string_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn string_fetch_runtime() -> isize {
    let _ = "fetch_runtime::reserve_budget";
    let _ = Client::new();
    0
}
RS
        ;;
      raw_string_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn raw_string_http() -> isize {
    let _ = r#"http_cache::last_success_at(pool)"#;
    let _ = Client::new();
    0
}
RS
        ;;
    esac
    if bypass_output="$(check_root "$tmp" 2>&1)"; then
      echo "self-test failed: bypass fixture $bypass_name.rs was not rejected" >&2
      failed=1
    elif [[ "$bypass_output" != *"$bypass_name.rs"* ]]; then
      echo "self-test failed: bypass rejection did not name $bypass_name.rs: $bypass_output" >&2
      failed=1
    fi
    rm -f "$bypass_file"
  done

  # A shared-helper HTTP module is rejected while the helper file is missing.
  rm -f "$helper_file"
  if bad_output="$(check_root "$tmp" 2>&1)"; then
    echo "self-test failed: missing http_cache helper was not rejected" >&2
    failed=1
  elif [[ "$bad_output" != *"shared_helper_http.rs"* ]]; then
    echo "self-test failed: missing-helper rejection did not name module: $bad_output" >&2
    failed=1
  fi

  # The helper must itself use fetch_runtime/fetch_cache (not just exist).
  cat >"$helper_file" <<'RS'
// fetch_runtime::reserve_budget
pub fn cached() -> isize {
    0
}
RS
  if bad_output="$(check_root "$tmp" 2>&1)"; then
    echo "self-test failed: http_cache helper lacking fetch_runtime was not rejected" >&2
    failed=1
  elif [[ "$bad_output" != *"shared_helper_http.rs"* ]]; then
    echo "self-test failed: invalid-helper rejection did not name module: $bad_output" >&2
    failed=1
  fi
  # Helper validity must also ignore inline comments, block comments, strings
  # and fake module names; a comment/string-only helper is not a cache layer.
  local helper_mode
  for helper_mode in inline_comment block_comment string_mention fake_module; do
    case "$helper_mode" in
      inline_comment)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    0
} // fetch_runtime::reserve_budget
RS
        ;;
      block_comment)
        cat >"$helper_file" <<'RS'
/* fetch_runtime::reserve_budget */
pub fn cached() -> isize {
    0
}
RS
        ;;
      string_mention)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    let _ = "fetch_cache";
    0
}
RS
        ;;
      fake_module)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    let _ = my_fetch_runtime::reserve_budget;
    0
}
RS
        ;;
    esac
    if bad_output="$(check_root "$tmp" 2>&1)"; then
      echo "self-test failed: invalid helper fixture mode $helper_mode was accepted" >&2
      failed=1
    elif [[ "$bad_output" != *"shared_helper_http.rs"* ]]; then
      echo "self-test failed: invalid helper mode $helper_mode did not name shared module: $bad_output" >&2
      failed=1
    fi
  done
  printf '%s\n' "$helper_content" >"$helper_file"
  if ! check_root "$tmp" >/dev/null 2>&1; then
    echo "self-test failed: restored valid helper fixture was rejected" >&2
    failed=1
  fi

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
