#!/usr/bin/env bash
# Shared helpers for scripts that connect to PostgreSQL. Sourced, not executed.
# shellcheck shell=bash
#
# Connection strings are handed to Python through mode-0600 files, never as
# process arguments; passwords therefore do not appear in ps or shell history.

# Fail with an actionable message when the URL parser is unavailable. The
# pinned PostGIS image has psql but no python3, so the PostGIS terminal alone
# is not enough unless python3 is installed there.
require_python3() {
  if ! command -v python3 >/dev/null 2>&1; then
    echo "python3 is required to parse *_DATABASE_URL; install python3 or run from a host that has it" >&2
    return 1
  fi
}

# Supported libpq URL query options. Mapping to PG* lets psql/pg_dump keep the
# TLS and timeout behavior while the connection string stays out of argv.
# Unknown options fail closed in parse_database_url.
#
# Application-name values are preserved in the URL/query but not exported as
# PGAPPNAME, so the API smoke's explicit application_name=rf_role_smoke cannot
# be shadowed by an ambient value.

# Parse a postgres:// URL into connection fields without printing it.
# Usage: parse_database_url "$URL" prefix
# Sets:
#   prefix_HOST, prefix_PORT, prefix_DB, prefix_USER, prefix_PASSWORD,
#   prefix_QUERY, prefix_SSLMODE, prefix_CONNECT_TIMEOUT,
#   prefix_APPLICATION_NAME, prefix_SSLROOTCERT, prefix_SSLCERT, prefix_SSLKEY.
parse_database_url() {
  local url="$1" prefix="$2" tmp url_file fields=() last_index
  require_python3 || return 1
  # A caller may reuse one prefix for several URLs. Clear every field first so
  # an option that is absent from this URL cannot survive from the previous
  # parse (for example a query URL followed by a query-less URL).
  unset "${prefix}_HOST" "${prefix}_PORT" "${prefix}_DB" "${prefix}_USER" \
    "${prefix}_PASSWORD" "${prefix}_QUERY" "${prefix}_SSLMODE" \
    "${prefix}_CONNECT_TIMEOUT" "${prefix}_APPLICATION_NAME" \
    "${prefix}_SSLROOTCERT" "${prefix}_SSLCERT" "${prefix}_SSLKEY"
  mkdir -p "${TMPDIR:-/tmp/opencode}"
  tmp="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl.XXXXXX")"
  url_file="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl-src.XXXXXX")"
  chmod 600 "$tmp" "$url_file"
  printf '%s' "$url" >"$url_file"

  if ! python3 - "$url_file" "$tmp" <<'PY'
import sys
import urllib.parse

SUPPORTED_OPTIONS = {
    "application_name",
    "connect_timeout",
    "sslcert",
    "sslkey",
    "sslmode",
    "sslrootcert",
}

with open(sys.argv[1], encoding="utf-8") as handle:
    url = handle.read()
parts = urllib.parse.urlsplit(url)
if parts.scheme not in ("postgres", "postgresql"):
    sys.exit("connection URL must start with postgres:// or postgresql://")
if not parts.hostname or not parts.path or parts.path == "/":
    sys.exit("connection URL must include a host and database name")

# Distinguish an omitted port from an explicit "0". `parts.port or 5432`
# would silently rewrite an explicit port 0 to the default.
try:
    port = parts.port
except ValueError:
    sys.exit("connection URL has an invalid port")
if port is None:
    port = 5432
if port == 0:
    sys.exit("connection URL must not use an explicit port 0")

pairs = urllib.parse.parse_qsl(parts.query, keep_blank_values=True)
for key, _ in pairs:
    if key not in SUPPORTED_OPTIONS:
        sys.exit(f"unsupported connection URL option: {key}")

fields = [
    parts.hostname,
    str(port),
    urllib.parse.unquote(parts.path.lstrip("/")),
    urllib.parse.unquote(parts.username or ""),
    urllib.parse.unquote(parts.password or ""),
    parts.query,
]
fields.extend(f"{key}={value}" for key, value in pairs)
# A non-empty sentinel is required: with an empty query the last field is
# empty, and a trailing NUL would make `mapfile -d ''` drop that field.
fields.append("__rf_fields_end__")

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
  last_index=$(( ${#fields[@]} - 1 ))
  if (( last_index < 6 )) || [[ "${fields[$last_index]}" != "__rf_fields_end__" ]]; then
    echo "could not parse database URL into connection fields" >&2
    return 1
  fi
  # Drop the sentinel; the remaining fields are the six fixed values plus any
  # option pairs.
  fields=("${fields[@]:0:last_index}")
  if [[ ${#fields[@]} -lt 6 ]]; then
    echo "could not parse database URL into connection fields" >&2
    return 1
  fi

  printf -v "${prefix}_HOST" '%s' "${fields[0]}"
  printf -v "${prefix}_PORT" '%s' "${fields[1]}"
  printf -v "${prefix}_DB" '%s' "${fields[2]}"
  printf -v "${prefix}_USER" '%s' "${fields[3]}"
  printf -v "${prefix}_PASSWORD" '%s' "${fields[4]}"
  printf -v "${prefix}_QUERY" '%s' "${fields[5]}"

  local pair key value
  for pair in "${fields[@]:6}"; do
    key="${pair%%=*}"
    value="${pair#*=}"
    case "$key" in
      sslmode) printf -v "${prefix}_SSLMODE" '%s' "$value" ;;
      connect_timeout) printf -v "${prefix}_CONNECT_TIMEOUT" '%s' "$value" ;;
      application_name) printf -v "${prefix}_APPLICATION_NAME" '%s' "$value" ;;
      sslrootcert) printf -v "${prefix}_SSLROOTCERT" '%s' "$value" ;;
      sslcert) printf -v "${prefix}_SSLCERT" '%s' "$value" ;;
      sslkey) printf -v "${prefix}_SSLKEY" '%s' "$value" ;;
    esac
  done
}

# Export non-secret libpq options for host psql/pg_dump and the Docker
# fallback. Always clear ambient values first so a URL without an option does
# not silently inherit one from the caller's shell.
export_pg_options() {
  local prefix="$1" spec var value
  unset PGSSLMODE PGCONNECT_TIMEOUT PGAPPNAME PGSSLROOTCERT PGSSLCERT PGSSLKEY
  unset PGSERVICE PGSERVICEFILE
  for spec in \
    SSLMODE:PGSSLMODE \
    CONNECT_TIMEOUT:PGCONNECT_TIMEOUT \
    SSLROOTCERT:PGSSLROOTCERT \
    SSLCERT:PGSSLCERT \
    SSLKEY:PGSSLKEY; do
    var="${prefix}_${spec%%:*}"
    value="${!var:-}"
    if [[ -n "$value" ]]; then
      printf -v "${spec#*:}" '%s' "$value"
      export "${spec#*:}"
    fi
  done
}

# Build a postgres:// URL from already-parsed fields and a query string. The
# result is meant for a child process environment, never for argv or output.
# The password and query pass through a mode-0600 file.
build_database_url() {
  local tmp
  mkdir -p "${TMPDIR:-/tmp/opencode}"
  tmp="$(mktemp "${TMPDIR:-/tmp/opencode}/rf-dburl-build.XXXXXX")"
  chmod 600 "$tmp"
  printf '%s\0%s\0%s\0%s\0%s\0%s\0' \
    "$1" "$2" "$3" "$4" "$5" "${6:-}" >"$tmp"
  require_python3 || {
    rm -f "$tmp"
    return 1
  }
  python3 - "$tmp" <<'PY'
import sys
import urllib.parse

with open(sys.argv[1], "rb") as handle:
    fields = handle.read().split(b"\0")
host, port, database, user, password, query = (
    value.decode("utf-8") for value in fields[:6]
)
netloc = host
if ":" in host and not host.startswith("["):
    netloc = f"[{host}]"
quote = urllib.parse.quote
url = (
    "postgres://"
    f"{quote(user, safe='')}:{quote(password, safe='')}"
    f"@{netloc}:{port}/{quote(database, safe='')}"
)
if query:
    url += f"?{query}"
print(url)
PY
  rm -f "$tmp"
}

# Return the URL with application_name set (replacing any existing value).
# All other query options are preserved.
add_application_name() {
  local url="$1" name="$2" url_file
  require_python3 || return 1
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
