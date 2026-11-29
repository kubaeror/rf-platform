#!/usr/bin/env bash
# Install PostgreSQL 18 client tools on a Debian/Ubuntu runner.
#
# GitHub-hosted Ubuntu runners ship PostgreSQL 16 client tools, which cannot
# dump or restore a PostgreSQL 18 server. The project pins PG18, so CI must use
# the matching client. The PGDG repository is the only source of the 18 client
# on Ubuntu 24.04; the binary directory is prepended for GitHub Actions.
#
# Network calls are retried because hosted runners occasionally fail a single
# key download or apt index fetch.
set -euo pipefail

if command -v pg_dump >/dev/null 2>&1; then
  version="$(pg_dump --version | awk '{print $NF}')"
  major="${version%%.*}"
  if [[ "$major" =~ ^[0-9]+$ ]] && (( major >= 18 )); then
    echo "PostgreSQL client $version already installed"
    exit 0
  fi
fi

retry() {
  local attempt=1
  until "$@"; do
    if (( attempt >= 4 )); then
      echo "command failed after $attempt attempts: $*" >&2
      return 1
    fi
    echo "attempt $attempt failed: $*; retrying in 5s" >&2
    attempt=$((attempt + 1))
    sleep 5
  done
}

retry sudo apt-get update
retry sudo apt-get install -y --no-install-recommends curl ca-certificates gnupg

key_file="$(mktemp)"
trap 'rm -f "$key_file"' EXIT
retry curl --connect-timeout 20 --max-time 120 \
  --retry 3 --retry-delay 3 --retry-all-errors -fsSL \
  https://www.postgresql.org/media/keys/ACCC4CF8.asc \
  -o "$key_file"
sudo install -d /usr/share/postgresql-common/pgdg
sudo install -m 0644 "$key_file" \
  /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc

# shellcheck disable=SC1091
. /etc/os-release
echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] \
https://apt.postgresql.org/pub/repos/apt ${VERSION_CODENAME}-pgdg main" \
  | sudo tee /etc/apt/sources.list.d/pgdg.list >/dev/null

retry sudo apt-get update
retry sudo apt-get install -y --no-install-recommends postgresql-client-18

if [[ -n "${GITHUB_PATH:-}" ]]; then
  echo "/usr/lib/postgresql/18/bin" >>"$GITHUB_PATH"
fi

pg_dump --version
