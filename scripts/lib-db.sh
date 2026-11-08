#!/usr/bin/env bash
# Shared helpers for scripts that connect to PostgreSQL. Sourced, not executed.
# shellcheck shell=bash
#
# Connection strings are handed to Python through mode-0600 files, never as
# process arguments; passwords therefore do not appear in ps or shell history.

# Parse a postgres:// URL into connection fields without printing it.
# Usage: parse_database_url "$URL" prefix
# Sets prefix_HOST, prefix_PORT, prefix_DB, prefix_USER, prefix_PASSWORD.
parse_database_url() {
  local url="$1" prefix="$2" tmp url_file fields=()
  mkdir -p "${TMPDIR:-/tmp/opencode}"
  tmp="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl.XXXXXX")"
  url_file="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl-src.XXXXXX")"
  chmod 600 "$tmp" "$url_file"
  printf '%s' "$url" >"$url_file"

  if ! python3 - "$url_file" "$tmp" <<'PY'
import sys
import urllib.parse

with open(sys.argv[1], encoding="utf-8") as handle:
    url = handle.read()
parts = urllib.parse.urlsplit(url)
if parts.scheme not in ("postgres", "postgresql"):
    sys.exit("connection URL must start with postgres:// or postgresql://")
if not parts.hostname or not parts.path or parts.path == "/":
    sys.exit("connection URL must include a host and database name")

fields = (
    parts.hostname,
    str(parts.port or 5432),
    urllib.parse.unquote(parts.path.lstrip("/")),
    urllib.parse.unquote(parts.username or ""),
    urllib.parse.unquote(parts.password or ""),
)
with open(sys.argv[2], "wb") as handle:
    handle.write(b"\0".join(value.encode("utf-8") for value in fields))
PY
  then
    rm -f "$tmp" "$url_file"
    return 1
  fi
  rm -f "$url_file"

  mapfile -d '' -t fields <"$tmp"
  rm -f "$tmp"
  if [[ ${#fields[@]} -ne 5 ]]; then
    echo "could not parse database URL into connection fields" >&2
    return 1
  fi

  printf -v "${prefix}_HOST" '%s' "${fields[0]}"
  printf -v "${prefix}_PORT" '%s' "${fields[1]}"
  printf -v "${prefix}_DB" '%s' "${fields[2]}"
  printf -v "${prefix}_USER" '%s' "${fields[3]}"
  printf -v "${prefix}_PASSWORD" '%s' "${fields[4]}"
}

# Build a postgres:// URL from already-parsed fields. The result is meant for
# a child process environment, never for argv or output. The password is
# passed through a mode-0600 file.
build_database_url() {
  local tmp
  mkdir -p "${TMPDIR:-/tmp/opencode}"
  tmp="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl-build.XXXXXX")"
  chmod 600 "$tmp"
  printf '%s\0%s\0%s\0%s\0%s\0' \
    "$1" "$2" "$3" "$4" "$5" >"$tmp"
  python3 - "$tmp" <<'PY'
import sys
import urllib.parse

with open(sys.argv[1], "rb") as handle:
    fields = handle.read().split(b"\0")
host, port, database, user, password = (
    value.decode("utf-8") for value in fields[:5]
)
netloc = host
if ":" in host and not host.startswith("["):
    netloc = f"[{host}]"
quote = urllib.parse.quote
print(
    "postgres://"
    f"{quote(user, safe='')}:{quote(password, safe='')}"
    f"@{netloc}:{port}/{quote(database, safe='')}"
)
PY
  rm -f "$tmp"
}

# Return the URL with application_name set (replacing any existing value).
add_application_name() {
  local url="$1" name="$2" url_file
  mkdir -p "${TMPDIR:-/tmp/opencode}"
  url_file="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl-app.XXXXXX")"
  chmod 600 "$url_file"
  printf '%s' "$url" >"$url_file"
  python3 - "$url_file" "$name" <<'PY'
import sys
import urllib.parse

with open(sys.argv[1], encoding="utf-8") as handle:
    url = handle.read()
parts = urllib.parse.urlsplit(url)
query = [
    (key, value)
    for key, value in urllib.parse.parse_qsl(parts.query, keep_blank_values=True)
    if key != "application_name"
]
query.append(("application_name", sys.argv[2]))
print(
    urllib.parse.urlunsplit(
        (
            parts.scheme,
            parts.netloc,
            parts.path,
            urllib.parse.urlencode(query),
            parts.fragment,
        )
    )
)
PY
  rm -f "$url_file"
}
