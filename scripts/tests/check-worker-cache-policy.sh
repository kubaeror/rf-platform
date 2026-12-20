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
analyze_rust_file() {
  local file="$1"
  python3 - "$file" <<'PY'
import pathlib
import re
import sys

text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace")
out = []
has_url_literal = False
i = 0
n = len(text)


def note_literal(start, end):
    global has_url_literal
    literal = text[start:end]
    if "http://" in literal or "https://" in literal:
        has_url_literal = True


while i < n:
    if (i == 0 or text[i - 1] == "\n") and text.startswith("#[cfg(test)]", i):
        break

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
            content_start = j + 1
            closing = '"' + "#" * hashes
            end = text.find(closing, content_start)
            if end == -1:
                note_literal(content_start, n)
                out.append('""')
                i = n
            else:
                note_literal(content_start, end)
                out.append('""')
                i = end + len(closing)
            continue

    if ch == '"':
        content_start = i + 1
        j = content_start
        while j < n:
            if text[j] == "\\":
                j += 2
                continue
            if text[j] == '"':
                break
            j += 1
        content_end = min(j, n)
        note_literal(content_start, content_end)
        out.append('""')
        i = j + 1 if j < n else n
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

sanitized = "".join(out)
HTTP_RE = re.compile(
    r'reqwest::(?:Client|ClientBuilder|get|post|put|delete|patch|Request|Response|header|StatusCode|Method|redirect|blocking)'
    r'|use[ \t\r\n]+reqwest|ureq::|hyper::|HttpClient|http_client|TcpStream::connect'
)
has_http = has_url_literal or bool(HTTP_RE.search(sanitized))

TOKEN_RE = re.compile(
    r'r#[A-Za-z_][A-Za-z0-9_]*|[A-Za-z_][A-Za-z0-9_]*|[0-9][A-Za-z0-9_]*'
    r'|::|->|=>|==|!=|<=|>=|&&|\|\||\.\.=|[^\s]',
    re.S,
)
matches = [(m.group(0), m.start(), m.end()) for m in TOKEN_RE.finditer(sanitized)]
toks = [m[0] for m in matches]


def base_ident(tok):
    return tok[2:] if tok.startswith("r#") else tok


def has_extern_crate(*names):
    wanted = set(names)
    for idx in range(len(toks) - 2):
        if (
            toks[idx] == "extern"
            and toks[idx + 1] == "crate"
            and base_ident(toks[idx + 2]) in wanted
        ):
            return True
    return False


def has_local_mod(*names):
    wanted = set(names)
    for idx in range(len(toks) - 1):
        if toks[idx] == "mod" and base_ident(toks[idx + 1]) in wanted:
            return True
    return False


def has_fake_use(names):
    wanted = set(names)
    for idx, tok in enumerate(toks):
        if tok != "use":
            continue
        path = []
        j = idx + 1
        while j < len(toks) and toks[j] != ";":
            path.append(toks[j])
            j += 1
            if len(path) > 256:
                break
        if not path:
            continue
        found = [k for k, t in enumerate(path) if base_ident(t) in wanted]
        if not found:
            continue
        if base_ident(path[0]) not in wanted or path[0].startswith("r#"):
            return True
    return False


def root_allowed(idx, expected):
    tok, start, _ = matches[idx]
    if tok != expected:
        return False
    if idx > 0 and toks[idx - 1] in ("::", "."):
        return False
    if start > 0:
        prev = sanitized[start - 1]
        if prev.isalnum() or prev in ("_", "#"):
            return False
    return True


FETCH_FUNCS = {
    "reserve_budget",
    "conditional_headers",
    "record_success",
    "record_not_modified",
    "record_error",
}
fetch_fake = has_fake_use({"fetch_runtime", "fetch_cache"}) or has_extern_crate(
    "fetch_runtime", "fetch_cache"
)
fetch_local_mod = has_local_mod("fetch_runtime", "fetch_cache")
has_fetch = False
has_helper = False
if not fetch_fake and not fetch_local_mod:
    for idx in range(len(toks) - 1):
        if toks[idx + 1] != "::":
            continue
        if root_allowed(idx, "fetch_runtime"):
            has_fetch = True
            if idx + 2 < len(toks):
                nxt = toks[idx + 2]
                if nxt in FETCH_FUNCS:
                    has_helper = True
                elif (
                    nxt == "policy"
                    and idx + 4 < len(toks)
                    and toks[idx + 3] == "::"
                    and toks[idx + 4] == "parse_retry_after"
                ):
                    has_helper = True
        if root_allowed(idx, "fetch_cache"):
            has_fetch = True

HTTP_CACHE_FUNCS = {
    "is_request_cap_exceeded",
    "reserve_run_budget",
    "acquire_request_slot",
    "cache_backoff_active",
    "invalidate_request",
    "redacted_key",
    "without_url_message",
    "sha256_hex",
    "conditional_headers",
    "cached_content_sha256",
    "record_success",
    "record_not_modified",
    "record_error",
    "record_request_error",
    "apply_conditionals",
    "response_validators",
    "retry_after_at",
    "last_success_at",
    "restore_last_success",
    "log_record_error",
}
http_cache_local_mod = has_local_mod("http_cache")
import_ok = False
for idx, tok in enumerate(toks):
    if tok != "use":
        continue
    if (
        idx + 6 < len(toks)
        and toks[idx + 1 : idx + 6] == ["crate", "::", "sources", "::", "http_cache"]
        and toks[idx + 6] in (";", "::")
    ):
        import_ok = True
        break

call_ok = False
if import_ok and not http_cache_local_mod:
    for idx, tok in enumerate(toks):
        if (
            tok == "crate"
            and idx + 7 < len(toks)
            and toks[idx + 1 : idx + 6] == ["::", "sources", "::", "http_cache", "::"]
            and toks[idx + 6] in HTTP_CACHE_FUNCS
            and toks[idx + 7] == "("
            and root_allowed(idx, "crate")
        ):
            call_ok = True
            break
        if (
            tok == "http_cache"
            and idx + 3 < len(toks)
            and toks[idx + 1] == "::"
            and toks[idx + 2] in HTTP_CACHE_FUNCS
            and toks[idx + 3] == "("
            and root_allowed(idx, "http_cache")
        ):
            call_ok = True
            break

has_shared = (not http_cache_local_mod) and import_ok and call_ok
print(f"{int(has_http)} {int(has_fetch)} {int(has_shared)} {int(has_helper)}")
PY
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
  local helper_valid=0
  if [[ -f "$helper_file" ]]; then
    local helper_analysis
    helper_analysis="$(analyze_rust_file "$helper_file")"
    helper_valid="${helper_analysis##* }"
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
      local analysis file_http file_fetch file_shared
      analysis="$(analyze_rust_file "$file")"
      read -r file_http file_fetch file_shared _ <<<"$analysis"
      if [[ "$file_http" == "1" && "$file_fetch" == "0" ]]; then
        if [[ "$file_shared" == "1" ]]; then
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
    let quote = '"';
    let _ = fetch_runtime::reserve_budget(0);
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
  cat >"$tmp/backend/crates/worker-runtime/src/sources/comment_url_only.rs" <<'RS'
// https://example.test/api
/* https://example.test/block */
pub fn docs() -> &'static str {
    ""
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
  local helper_content
  helper_content="$(cat <<'RS'
pub fn cached() -> isize {
    let quote = '"';
    let _ = fetch_runtime::reserve_budget(0);
    0
}
RS
)"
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
  for bypass_name in \
    inline_comment_http block_comment_http fake_helper_module \
    local_http_cache_mod nested_path_http_cache raw_mod_http_cache \
    unknown_http_cache_fn missing_import_http \
    nested_path_space_http nested_path_raw_http \
    inline_fetch_runtime block_fetch_runtime string_fetch_runtime \
    local_mod_fetch_runtime nested_fake_fetch_runtime \
    fake_use_fetch_runtime fake_space_fetch_runtime fake_raw_fetch_runtime \
    raw_string_http raw_string_cfg_test char_literal_fetch_runtime \
    url_only_http aliased_http_cache_import aliased_http_cache_item \
    extern_fetch_cache extern_fetch_runtime; do
    bypass_file="$tmp/backend/crates/worker-runtime/src/sources/$bypass_name.rs"
    case "$bypass_name" in
      inline_comment_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
pub fn inline_comment() -> isize {
    let _ = Client::new(); // http_cache::last_success_at(pool)
    0
}
RS
        ;;
      block_comment_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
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
use crate::sources::http_cache;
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
      nested_path_http_cache)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
pub fn nested_path() -> isize {
    let _ = other::http_cache::last_success_at(0);
    let _ = Client::new();
    0
}
RS
        ;;
      raw_mod_http_cache)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
mod r#http_cache {
    pub fn last_success_at(_: i32) {}
}
pub fn raw_mod() -> isize {
    http_cache::last_success_at(0);
    let _ = Client::new();
    0
}
RS
        ;;
      unknown_http_cache_fn)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
pub fn unknown_fn() -> isize {
    let _ = http_cache::totally_fake(0);
    let _ = Client::new();
    0
}
RS
        ;;
      missing_import_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn missing_import() -> isize {
    let _ = http_cache::last_success_at(0);
    let _ = Client::new();
    0
}
RS
        ;;
      nested_path_space_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
pub fn nested_path_space() -> isize {
    let _ = other:: http_cache::last_success_at(0);
    let _ = Client::new();
    0
}
RS
        ;;
      nested_path_raw_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
pub fn nested_path_raw() -> isize {
    let _ = other::r#http_cache::last_success_at(0);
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
      local_mod_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
mod fetch_runtime {
    pub fn reserve_budget(_: i32) {}
}
pub fn local_fetch_runtime() -> isize {
    fetch_runtime::reserve_budget(0);
    let _ = Client::new();
    0
}
RS
        ;;
      nested_fake_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn nested_fake_fetch_runtime() -> isize {
    let _ = fake::fetch_runtime::reserve_budget(0);
    let _ = Client::new();
    0
}
RS
        ;;
      fake_use_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use fake::fetch_runtime;
pub fn fake_use_fetch_runtime() -> isize {
    let _ = fetch_runtime::reserve_budget(0);
    let _ = Client::new();
    0
}
RS
        ;;
      fake_space_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn fake_space_fetch_runtime() -> isize {
    let _ = fake:: fetch_runtime::reserve_budget(0);
    let _ = Client::new();
    0
}
RS
        ;;
      fake_raw_fetch_runtime)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
pub fn fake_raw_fetch_runtime() -> isize {
    let _ = fake::r#fetch_runtime::reserve_budget(0);
    let _ = Client::new();
    0
}
RS
        ;;
      raw_string_http)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache;
pub fn raw_string_http() -> isize {
    let _ = r#"noise " http_cache::last_success_at(pool) "#;
    let _ = Client::new();
    0
}
RS
        ;;
      raw_string_cfg_test)
        cat >"$bypass_file" <<'RS'
pub const DOC: &str = r#"
    #[cfg(test)]
"#;
use reqwest::Client;
pub fn raw_string_cfg_test() -> isize {
    let _ = Client::new();
    0
}
RS
        ;;
      char_literal_fetch_runtime)
        cat >"$bypass_file" <<'RS'
pub const QUOTE: char = '"';
use reqwest::Client;
pub fn char_literal_fetch_runtime() -> isize {
    let _ = Client::new(); // fetch_runtime::reserve_budget
    0
}
RS
        ;;
      url_only_http)
        cat >"$bypass_file" <<'RS'
pub const URL: &str = "https://example.test/api";
RS
        ;;
      aliased_http_cache_import)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache as hc;
pub fn aliased_import() -> isize {
    let _ = hc::last_success_at(0);
    let _ = Client::new();
    0
}
RS
        ;;
      aliased_http_cache_item)
        cat >"$bypass_file" <<'RS'
use reqwest::Client;
use crate::sources::http_cache::last_success_at as last;
pub fn aliased_item() -> isize {
    let _ = last(0);
    let _ = Client::new();
    0
}
RS
        ;;
      extern_fetch_cache)
        cat >"$bypass_file" <<'RS'
extern crate fetch_cache;
use reqwest::Client;
pub fn extern_fetch_cache() -> isize {
    let _ = fetch_cache::conditional_headers;
    let _ = Client::new();
    0
}
RS
        ;;
      extern_fetch_runtime)
        cat >"$bypass_file" <<'RS'
extern crate fetch_runtime;
use reqwest::Client;
pub fn extern_fetch_runtime() -> isize {
    let _ = fetch_runtime::reserve_budget;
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
  for helper_mode in inline_comment block_comment string_mention fake_module \
    local_mod_fetch_runtime nested_fake_module fake_use fetch_space fetch_raw \
    raw_string_mention char_literal_mention; do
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
      local_mod_fetch_runtime)
        cat >"$helper_file" <<'RS'
mod fetch_runtime {
    pub fn reserve_budget(_: i32) {}
}
pub fn cached() -> isize {
    let _ = fetch_runtime::reserve_budget(0);
    0
}
RS
        ;;
      nested_fake_module)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    let _ = fake::fetch_runtime::reserve_budget(0);
    0
}
RS
        ;;
      fake_use)
        cat >"$helper_file" <<'RS'
use fake::fetch_runtime;
pub fn cached() -> isize {
    let _ = fetch_runtime::reserve_budget(0);
    0
}
RS
        ;;
      fetch_space)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    let _ = fake:: fetch_runtime::reserve_budget(0);
    0
}
RS
        ;;
      fetch_raw)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    let _ = fake::r#fetch_runtime::reserve_budget(0);
    0
}
RS
        ;;
      raw_string_mention)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    let _ = r#"noise " fetch_runtime::reserve_budget(0) "#;
    0
}
RS
        ;;
      char_literal_mention)
        cat >"$helper_file" <<'RS'
pub fn cached() -> isize {
    let quote = '"';
    0
} // fetch_runtime::reserve_budget(0)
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
