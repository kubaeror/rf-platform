#!/usr/bin/env bash
# Install PostgreSQL 18 client tools on a Debian/Ubuntu runner.
#
# ARC self-hosted runners ship PostgreSQL 16 client tools, which cannot dump or
# restore a PostgreSQL 18 server. The project pins PG18, so CI must use the
# matching client. The PGDG repository is the only source of the 18 client on
# Ubuntu 24.04; the binary directory is prepended for GitHub Actions.
set -euo pipefail

if command -v pg_dump >/dev/null 2>&1; then
  version="$(pg_dump --version | awk '{print $NF}')"
  major="${version%%.*}"
  if [[ "$major" =~ ^[0-9]+$ ]] && (( major >= 18 )); then
    echo "PostgreSQL client $version already installed"
    exit 0
  fi
fi

sudo apt-get update
sudo apt-get install -y --no-install-recommends curl ca-certificates gnupg
sudo install -d /usr/share/postgresql-common/pgdg
sudo curl -fsSL \
  https://www.postgresql.org/media/keys/ACCC4CF8.asc \
  -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc

# shellcheck disable=SC1091
. /etc/os-release
echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] \
https://apt.postgresql.org/pub/repos/apt ${VERSION_CODENAME}-pgdg main" \
  | sudo tee /etc/apt/sources.list.d/pgdg.list >/dev/null

sudo apt-get update
sudo apt-get install -y --no-install-recommends postgresql-client-18

if [[ -n "${GITHUB_PATH:-}" ]]; then
  echo "/usr/lib/postgresql/18/bin" >>"$GITHUB_PATH"
fi

pg_dump --version
