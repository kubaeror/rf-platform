#!/usr/bin/env bash
# Restore a PostGIS custom-format dump into an empty scratch database and prove
# the schema and constraints survived the round trip.
#
# RESTORE_CONFIRM=restore is mandatory: this script overwrites objects in the
# target database. RESTORE_DATABASE_URL must carry DDL/owner rights (never a
# runtime role such as rf_api) because the extensions are created and
# pg_restore --clean rebuilds the public schema objects. Set
# RESTORE_ALLOW_NONEMPTY=1 only when intentionally rebuilding a database that
# already holds user tables; otherwise a non-empty target is refused before
# --clean can drop its objects.
#
# RESTORE_SOURCE is either a local dump produced by backup-postgis.sh or an
# s3:// object. The dump's public schema is restored, but the dump's
# "SCHEMA public" TOC entry is removed first: every new database already has
# public, and --clean cannot drop it while PostGIS depends on it.
#
# After the restore both scripts/check-schema.sql and check-constraints.sql run
# with ON_ERROR_STOP. Set RESTORE_CHECK_DIR when the repository scripts are not
# next to this script (for example when running the backup image).
# shellcheck disable=SC1091,SC2086,SC2154
set -euo pipefail
umask 077

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
lib_db=""
for candidate in \
  "$script_dir/lib-db.sh" \
  /usr/local/lib/rf/lib-db.sh \
  "$script_dir/../../scripts/lib-db.sh"; do
  if [[ -f "$candidate" ]]; then
    lib_db="$candidate"
    break
  fi
done
if [[ -z "$lib_db" ]]; then
  echo "restore-postgis: could not find lib-db.sh" >&2
  exit 1
fi
# shellcheck source=lib-db.sh
source "$lib_db"

fail() {
  echo "postgis restore failed: $*" >&2
  exit 1
}

if [[ "${RESTORE_CONFIRM:-}" != "restore" ]]; then
  fail "RESTORE_CONFIRM=restore is required; refusing to overwrite the target database"
fi
: "${RESTORE_DATABASE_URL:?RESTORE_DATABASE_URL must be set to the scratch database}"
: "${RESTORE_SOURCE:?RESTORE_SOURCE must be a local dump path or an s3:// object}"

require_python3 || exit 1
if ! parse_database_url "$RESTORE_DATABASE_URL" restore; then
  exit 1
fi
export_pg_options restore
[[ -n "$restore_HOST" && -n "$restore_DB" ]] || fail "RESTORE_DATABASE_URL must include a host and database"
[[ -n "$restore_USER" && -n "$restore_PASSWORD" ]] || fail "RESTORE_DATABASE_URL must include a user and password"
case "$restore_USER" in
  rf_api | rf_ingestor | rf_live | rf_watchdog | rf_backup | rf_maint | rf_bts_matcher | rf_worker | rf_network_worker | rf_app)
    fail "RESTORE_DATABASE_URL must use an owner/DDL role, not $restore_USER"
    ;;
esac

check_dir=""
for candidate in \
  "${RESTORE_CHECK_DIR:-}" \
  "$script_dir/../../scripts" \
  /app/scripts \
  "$PWD/scripts"; do
  [[ -n "$candidate" ]] || continue
  if [[ -f "$candidate/check-schema.sql" && -f "$candidate/check-constraints.sql" ]]; then
    check_dir="$candidate"
    break
  fi
done
if [[ -z "$check_dir" ]]; then
  fail "check-schema.sql and check-constraints.sql not found; set RESTORE_CHECK_DIR"
fi

tmp_root="${TMPDIR:-/tmp}"
mkdir -p "$tmp_root"
tmp_dir="$(mktemp -d "$tmp_root/rf-postgis-restore.XXXXXX")"

cleanup() {
  local status=$?
  trap - EXIT INT TERM
  rm -rf "$tmp_dir"
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

dump_file="$tmp_dir/rf-restore.dump"
if [[ "$RESTORE_SOURCE" == s3://* ]]; then
  command -v aws >/dev/null 2>&1 || fail "aws CLI is required to fetch an s3:// restore source"
  aws_args=()
  if [[ -n "${BACKUP_S3_ENDPOINT:-}" ]]; then
    aws_args+=(--endpoint-url "$BACKUP_S3_ENDPOINT")
  fi
  region="${BACKUP_S3_REGION:-${AWS_DEFAULT_REGION:-}}"
  if [[ -n "$region" ]]; then
    aws_args+=(--region "$region")
  fi
  aws "${aws_args[@]}" s3 cp "$RESTORE_SOURCE" "$dump_file" >/dev/null
else
  [[ -f "$RESTORE_SOURCE" ]] || fail "dump not found: $RESTORE_SOURCE"
  cp "$RESTORE_SOURCE" "$dump_file"
fi
[[ -s "$dump_file" ]] || fail "restore archive is empty"

pg_client_image="postgis/postgis:18-3.7@sha256:7ef5be7f9886f2e5d47862ab9beb1f69e773e72d0148efaf77354784ed532142"

host_client_is_v18() {
  local binary="$1" version
  command -v "$binary" >/dev/null 2>&1 || return 1
  version="$("$binary" --version 2>/dev/null || true)"
  version="${version##* }"
  version="${version%%.*}"
  [[ "$version" =~ ^[0-9]+$ ]] || return 1
  (( version >= 18 ))
}

# The Docker fallback mounts the temporary directory at /work so pg_restore can
# read both the archive and the filtered TOC list.
tool_dir="$tmp_dir"
using_docker=0
if ! host_client_is_v18 pg_restore; then
  using_docker=1
  tool_dir="/work"
fi
dump_tool="$tool_dir/rf-restore.dump"
list_tool="$tool_dir/restore.list"

run_pg_restore() {
  if [[ "$using_docker" == 0 ]]; then
    pg_restore "$@"
  else
    docker run --rm -i --network host -v "$tmp_dir:/work:ro" \
      -e PGHOST \
      -e PGPORT \
      -e PGDATABASE \
      -e PGUSER \
      -e PGPASSWORD \
      ${PGSSLMODE:+-e PGSSLMODE} \
      ${PGCONNECT_TIMEOUT:+-e PGCONNECT_TIMEOUT} \
      ${PGSSLROOTCERT:+-e PGSSLROOTCERT} \
      ${PGSSLCERT:+-e PGSSLCERT} \
      ${PGSSLKEY:+-e PGSSLKEY} \
      "$pg_client_image" pg_restore "$@"
  fi
}

run_psql() {
  if host_client_is_v18 psql; then
    psql -X "$@"
  elif command -v docker >/dev/null 2>&1; then
    docker run --rm -i --network host \
      -e PGHOST \
      -e PGPORT \
      -e PGDATABASE \
      -e PGUSER \
      -e PGPASSWORD \
      ${PGSSLMODE:+-e PGSSLMODE} \
      ${PGCONNECT_TIMEOUT:+-e PGCONNECT_TIMEOUT} \
      ${PGSSLROOTCERT:+-e PGSSLROOTCERT} \
      ${PGSSLCERT:+-e PGSSLCERT} \
      ${PGSSLKEY:+-e PGSSLKEY} \
      "$pg_client_image" psql -X "$@"
  else
    fail "PostgreSQL 18 psql is not installed and docker is unavailable"
  fi
}

pg_env() {
  PGHOST="$restore_HOST" PGPORT="$restore_PORT" PGDATABASE="$restore_DB" \
  PGUSER="$restore_USER" PGPASSWORD="$restore_PASSWORD" \
    "$@"
}

# pg_restore --clean drops whatever already exists in the target. Restores are
# only meant for empty scratch databases, so refuse a non-empty target unless
# the operator explicitly opted in. Extension-owned relations (spatial_ref_sys,
# etc.) do not count as user data.
existing_relations="$(pg_env run_psql -v ON_ERROR_STOP=1 -Atq -c "
  SELECT count(*)
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
  WHERE n.nspname = 'public'
    AND c.relkind IN ('r', 'p')
    AND NOT EXISTS (
      SELECT 1 FROM pg_depend d
      WHERE d.classid = 'pg_class'::regclass
        AND d.objid = c.oid
        AND d.deptype = 'e'
    )")"
if [[ "${existing_relations:-0}" -gt 0 && "${RESTORE_ALLOW_NONEMPTY:-0}" != "1" ]]; then
  fail "$restore_DB already contains ${existing_relations} user table(s); refusing pg_restore --clean (set RESTORE_ALLOW_NONEMPTY=1 to override)"
fi

# The dump contains public-schema objects but not the extensions, so create the
# three extensions the migrations use before restoring the tables that depend
# on them. IF NOT EXISTS keeps reruns safe.
pg_env run_psql -v ON_ERROR_STOP=1 -q \
  -c 'CREATE EXTENSION IF NOT EXISTS postgis; CREATE EXTENSION IF NOT EXISTS pg_trgm; CREATE EXTENSION IF NOT EXISTS unaccent;' \
  >/dev/null

# Drop the "SCHEMA - public" entry from the TOC: public already exists in the
# target database and --clean must not try to drop it while PostGIS depends on
# it. The remaining entries still carry the migration history.
pg_env run_pg_restore --list "$dump_tool" >"$tmp_dir/raw.list"
grep -vE '^[0-9]+; [0-9]+ [0-9]+ SCHEMA - public( |$)' \
  "$tmp_dir/raw.list" >"$tmp_dir/restore.list"

pg_env run_pg_restore \
  --use-list "$list_tool" \
  --clean --if-exists --no-owner --no-acl --exit-on-error \
  --dbname="$restore_DB" "$dump_tool"

pg_env run_psql -v ON_ERROR_STOP=1 <"$check_dir/check-schema.sql" >/dev/null
pg_env run_psql -v ON_ERROR_STOP=1 <"$check_dir/check-constraints.sql" >/dev/null

echo "restored the archive into $restore_DB; schema and constraint checks passed"
