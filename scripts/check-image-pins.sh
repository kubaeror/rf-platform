#!/usr/bin/env bash
# Keep the digest-pinned PostGIS and backup images in sync across runtime,
# CI, backup scripts, and deployment docs.
set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"

postgis_tag='postgis/postgis:18-3.7'
postgis_digest='sha256:57e61cca60b05756e56da5979c23f8360c13d3eb18d1cfbd9e44c467c5926c87'
postgis_ref="$postgis_tag@$postgis_digest"
postgres_backup_ref='postgres:18.7@sha256:64c8b0d31e4ab6ea665e8426ea406a94bf52de3c05b3a4a8bf713704eefa9328'

failed=0

require() {
    local file="$1" needle="$2"
    if ! grep -Fq -- "$needle" "$file"; then
        echo "missing '$needle' in $file" >&2
        failed=1
    fi
}

require_count() {
    local file="$1" needle="$2" minimum="$3" count
    count=$(grep -Fc -- "$needle" "$file" || true)
    if (( count < minimum )); then
        echo "expected at least $minimum copies of '$needle' in $file, found $count" >&2
        failed=1
    fi
}

require docker-compose.yml "$postgis_ref"
require_count .github/workflows/ci.yml "$postgis_ref" 3
require deploy/coolify.md "$postgis_ref"
require deploy/backup/backup-postgis.sh "$postgis_ref"
require deploy/backup/restore-postgis.sh "$postgis_ref"
require scripts/backup-restore-smoke.sh "$postgis_ref"
require deploy/backup/Dockerfile "$postgres_backup_ref"

for file in README.md deploy/coolify.md deploy/db/README.md; do
    require "$file" "$postgis_tag"
done

for file in scripts/*.sh; do
    if grep -Fq 'postgis/postgis:18-3' "$file"; then
        require "$file" "$postgis_tag"
    fi
done

# Historical design/plan documents are snapshots and are intentionally not
# checked. Operational files must not retain the previous image. Exclude this
# script because it contains the old strings in the grep patterns themselves.
if git grep -n -F -e 'postgis/postgis:18-3.6' \
    -e 'sha256:4a43e3c3e5d55b9208240fc71db543b79c638766280c625a425bd0a2390989c4' \
    -e 'postgres:18.6' \
    -- . ':(exclude)docs/superpowers/**' ':(exclude)scripts/check-image-pins.sh' \
    >/tmp/rf-old-image-refs.$$ 2>/dev/null; then
    echo "old PostGIS/PostgreSQL image references remain:" >&2
    cat "/tmp/rf-old-image-refs.$$" >&2
    failed=1
fi
rm -f "/tmp/rf-old-image-refs.$$"

if (( failed != 0 )); then
    exit 1
fi
echo "image pins ok"
