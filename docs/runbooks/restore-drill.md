# Restore drill runbook

Run this drill **quarterly** and after any change to the backup image, the
backup schedule, the PostGIS image, the SeaweedFS layout, or the migration
tooling. A quarter without a recorded drill is a finding, not a pass.

## Purpose

Prove, with evidence, that the latest off-host backups can be restored into an
isolated environment and that the resulting platform serves authenticated
reads with the least-privilege runtime roles. The drill measures the real
recovery point objective (RPO) and recovery time objective (RTO), and it
exercises the same scripts that would be used in a disaster.

## Scope

In scope:

- PostGIS: restore the latest custom-format dump into an empty scratch
  database, require `scripts/check-schema.sql` and
  `scripts/check-constraints.sql` to pass, and start the API against it.
- SeaweedFS: quiesce or snapshot the data volume, restore the archive into a
  scratch directory, start a disposable SeaweedFS instance, and compare one
  raw object's checksum with the source.
- Staging: confirm the same source commit (or promoted image digest), the same
  migrations, the same roles, and sanitized data are used before a production
  deploy.

Out of scope:

- Redis. It is a cache; there is no backup and no restore. A cold Redis only
  means a slower first request.
- Point-in-time recovery (PITR), streaming replicas, and full host rebuilds.
  Those are post-launch improvements and need a separate runbook.
- Restoring over production. This runbook never writes to the production
  database or production volumes.

## Roles and responsibilities

| Role | Responsibility |
| --- | --- |
| Drill owner (platform/DBA) | Schedules the window, owns the scratch environment, runs the PostGIS restore, records timings and failures. |
| Service operator | Deploys the API against the restored database, runs `scripts/role-smoke.sh`, validates the staging frontend, queues a staging test alert. |
| Approver / reviewer | Confirms the evidence, checks that no secret or personal data leaked into the record, accepts the measured RPO/RTO, and closes or escalates findings. |
| On-call | Watches production during the drill, aborts the drill if production is impacted, and owns any production incident. |

A small team may combine roles, but the drill record must name who did what.
The person who ran the restore should not be the only person who signs it off.

## Required secrets and access (names only)

Never put a value in this runbook, a ticket, a shell argument, or a commit.
Read values from Coolify's secret store or an injected secret manager. Where a
command needs an environment variable, source a mode-0600 file that is deleted
after the drill.

| Name | Used for |
| --- | --- |
| `OWNER_DATABASE_URL` | Owner/DDL connection for `bootstrap-db-roles.sh`, `check-db-roles.sh`, and scratch-database creation. |
| `RESTORE_DATABASE_URL` | Owner/DDL URL pointing at the empty scratch database; rejected by the restore script if it names a runtime role. |
| `RESTORE_SOURCE` | Local dump path or `s3://` object for the latest PostGIS dump. |
| `RESTORE_CONFIRM` | Must be exactly `restore`; the safety interlock in `restore-postgis.sh`. |
| `RESTORE_CHECK_DIR` | Directory containing `check-schema.sql` and `check-constraints.sql` (normally `$PWD/scripts`). |
| `BACKUP_S3_ENDPOINT` | Off-host S3 endpoint that holds the backups. |
| `BACKUP_S3_REGION` | Region for the backup bucket. |
| `BACKUP_S3_BUCKET` | Bucket that holds the PostGIS dumps and SeaweedFS archives (for example `rf-backups`). |
| `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY` | Read-only credentials for the backup bucket during the drill. |
| `RF_API_DATABASE_URL` | `rf_api` URL for the restored database, consumed by `role-smoke.sh`. |
| `RF_API_PASSWORD`, `RF_INGESTOR_PASSWORD`, `RF_LIVE_PASSWORD`, `RF_WATCHDOG_PASSWORD`, `RF_BACKUP_PASSWORD`, `RF_MAINT_PASSWORD`, `RF_BTS_MATCHER_PASSWORD`, `RF_WORKER_PASSWORD`, `RF_NETWORK_WORKER_PASSWORD` | Staging-only role passwords for `bootstrap-db-roles.sh`. Never the production values. |
| `REDIS_URL` | Staging Redis used by `role-smoke.sh`. |
| `API_SERVER_BIN` | Optional path to a built `api-server`; otherwise the smoke finds the workspace target. |
| `SEAWEEDFS_DATA_DIR` | Scratch data directory for the extracted SeaweedFS archive. |
| `DRILL_S3_ENDPOINT` | Loopback endpoint of the disposable SeaweedFS instance, for example `http://127.0.0.1:18333`. |
| `DRILL_S3_ACCESS_KEY` / `DRILL_S3_SECRET_KEY` | Staging-only throwaway credentials created for the disposable instance; never the production `S3_ACCESS_KEY`/`S3_SECRET_KEY`. |
| `DRILL_SOURCE_S3_ENDPOINT` | Endpoint of a separate read-only copy of `rf-raw`, or the production endpoint when using a read-only one-object/prefix key. |
| `DRILL_SOURCE_S3_ACCESS_KEY` / `DRILL_SOURCE_S3_SECRET_KEY` | Read-only source credentials. Prefer a staging-only copy; if production is the only copy, scope the key to the sample object/prefix, grant read/list only, and revoke it after the drill. |
| `PGPASSFILE` | Optional mode-0600 pgpass file for direct `psql` scratch-database creation, for example `/run/secrets/rf-owner.pgpass`. It carries the same staging `rf_owner` secret as the raw password file below. |
| `rf-owner-password` (file) | Mode-0600 file with the raw staging `rf_owner` password, for example `/run/secrets/rf-owner-password`, read only to build `RESTORE_DATABASE_URL`. Never the production password. |

`/run/secrets/rf-owner-password` and `/run/secrets/rf-owner.pgpass` are two
views of the same staging-only owner credential: the raw password is
interpolated into `RESTORE_DATABASE_URL`, and the pgpass file lets `psql`
authenticate without a password in argv. Create both, mode 0600, from one
staging secret. Never use the production owner password for the drill.

The drill must not use production `TELEGRAM_BOT_TOKEN`,
`WATCHDOG_ADMIN_DISCORD_WEBHOOK`, production S3 credentials, production
database passwords, or production user data. Use staging-only values even if
the restored data came from production.

## Preconditions

- [ ] A backup object exists for both PostGIS and SeaweedFS. Record its
      timestamp and size. The newest object should be no older than the 24 h
      RPO target; an older object is a finding even if the restore succeeds.
- [ ] The staging Coolify project (or another isolated PostgreSQL 18 cluster)
      is available. Never run `bootstrap-db-roles.sh` against the production
      cluster with drill passwords: it sets role passwords cluster-wide (the
      grants it applies are scoped to the current database) and would overwrite
      production role passwords.
- [ ] The scratch volume has free space for at least twice the compressed dump
      plus the restored database, and at least twice the SeaweedFS archive for
      the extraction.
- [ ] The image and migrations match the dump. Migrations are forward-only;
      the API binary reports `EXPECTED_SCHEMA_VERSION` (currently 69) and
      refuses readiness when the database is behind.
- [ ] The restored PostgreSQL major version matches production (18). The
      schema checks assert exact `pg_get_expr` strings for generated columns
      and partial-index predicates, plus exact view definitions; those strings
      are deparsed by the server and are pinned to PostgreSQL 18. Re-verify
      `scripts/check-schema.sql` after any major PostgreSQL upgrade before
      accepting a drill or restore.
- [ ] Staging has its own Redis, SeaweedFS bucket, credentials, and domain. It
      is not reachable from the public internet, or it is behind Basic Auth
      over HTTPS.
- [ ] A maintenance/change record is open and the on-call knows the drill is
      running.

## Step 1 — Create the scratch database

Run this against the **staging** PostGIS service or another isolated
PostgreSQL 18 host. Do not create the scratch database on the production
cluster.

```bash
# Override DRILL_DB to name a specific drill. The default includes the UTC
# minute so a same-day rerun gets a fresh database; two runs in the same minute
# still need an explicit override.
export DRILL_DB="${DRILL_DB:-rf_restore_drill_$(date -u +%Y%m%dT%H%M)}"
export PGHOST='<staging-postgis-service>'
export PGPORT=5432
export PGUSER=rf_owner
export PGDATABASE=postgres
export PGPASSFILE=/run/secrets/rf-owner.pgpass
psql -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"$DRILL_DB\""
```

If the staging project already restores into a dedicated drill database, drop
and recreate only that database. The restore script refuses runtime roles and
requires an owner/DDL role. Keep the name in `$DRILL_DB`; every later step uses
the variable instead of a hard-coded database name.

## Step 2 — Restore PostGIS

The repository checkout must contain `scripts/check-schema.sql` and
`scripts/check-constraints.sql`. Use the latest successful dump object, not a
hand-picked older file unless the latest object is the thing under
investigation.

```bash
# Values come from the secret store; do not paste them into shell history.
export RESTORE_DATABASE_URL="postgres://rf_owner:$(cat /run/secrets/rf-owner-password)@<staging-postgis-service>:5432/$DRILL_DB"
export BACKUP_S3_ENDPOINT='https://<off-host-s3-endpoint>'
export BACKUP_S3_REGION='<region>'
export BACKUP_S3_BUCKET='rf-backups'
export RESTORE_SOURCE="s3://$BACKUP_S3_BUCKET/postgis/rf-postgis-<YYYY-MM-DD>.dump"
export RESTORE_CONFIRM=restore
export RESTORE_CHECK_DIR="$PWD/scripts"
export AWS_ACCESS_KEY_ID='<read-only-key>'
export AWS_SECRET_ACCESS_KEY='<read-only-secret>'

start_utc="$(date -u +%FT%TZ)"
./deploy/backup/restore-postgis.sh
end_utc="$(date -u +%FT%TZ)"
```

Expected output:

```text
restored the archive into $DRILL_DB; schema and constraint checks passed
```

The script also verifies (when the backup job created the dump) that the dump
table of contents contains `public._sqlx_migrations` and `public.stations`
before upload; an empty or wrong-database dump fails at backup time. The
restore refuses a target that already contains user tables unless
`RESTORE_ALLOW_NONEMPTY=1` is set; the drill always targets a freshly created
empty database, so leave it unset. The restore itself creates `postgis`,
`pg_trgm`, and `unaccent`, restores with
`pg_restore --clean --if-exists --no-owner --no-acl`, then runs both SQL checks
with `ON_ERROR_STOP=1`. It removes the dump's `SCHEMA - public` entry so the
restore does not try to drop a schema PostGIS depends on. Do not add
`--clean` or `--no-acl` by hand; the script already owns those choices.

The same restore can run from the backup image when the host has no
PostgreSQL 18 client:

```bash
docker run --rm --network host --entrypoint /usr/local/bin/restore-postgis.sh \
  -e RESTORE_DATABASE_URL -e RESTORE_SOURCE -e RESTORE_CONFIRM -e RESTORE_CHECK_DIR \
  -e BACKUP_S3_ENDPOINT -e BACKUP_S3_REGION -e AWS_ACCESS_KEY_ID -e AWS_SECRET_ACCESS_KEY \
  -v "$PWD/scripts:/app/scripts:ro" rf-backup
```

Record the start/end UTC times, dump date, object size, and restore duration.
A failing check here is a drill failure; stop and follow
[Failure and rollback](#failure-and-rollback).

## Step 3 — Verify the restored data

Run the checks independently of the restore script so the drill has its own
evidence. Use the owner role for these read-only queries.

```bash
# Use PG* variables and PGPASSFILE; do not put the owner password in argv.
PGHOST='<staging-postgis-service>' PGPORT=5432 \
PGDATABASE="$DRILL_DB" PGUSER=rf_owner \
PGPASSFILE=/run/secrets/rf-owner.pgpass \
psql -X -v ON_ERROR_STOP=1 <<'SQL'
SELECT postgis_full_version();

SELECT version, description, success
FROM _sqlx_migrations
ORDER BY version DESC
LIMIT 3;

SELECT 'stations' AS table_name, count(*) FROM stations
UNION ALL SELECT 'station_channels', count(*) FROM station_channels
UNION ALL SELECT 'ingest_runs', count(*) FROM ingest_runs
UNION ALL SELECT 'source_catalog', count(*) FROM source_catalog
UNION ALL SELECT 'env_stations', count(*) FROM env_stations
UNION ALL SELECT 'env_current', count(*) FROM env_current
UNION ALL SELECT 'broadcast_networks', count(*) FROM broadcast_networks
UNION ALL SELECT 'broadcast_multiplexes', count(*) FROM broadcast_multiplexes
UNION ALL SELECT 'broadcast_sites', count(*) FROM broadcast_sites
UNION ALL SELECT 'broadcast_transmitters', count(*) FROM broadcast_transmitters
UNION ALL SELECT 'broadcast_transmitter_history', count(*) FROM broadcast_transmitter_history
UNION ALL SELECT 'amateur_networks', count(*) FROM amateur_networks
UNION ALL SELECT 'amateur_talkgroups', count(*) FROM amateur_talkgroups
UNION ALL SELECT 'amateur_nodes', count(*) FROM amateur_nodes
UNION ALL SELECT 'amateur_reflectors', count(*) FROM amateur_reflectors
UNION ALL SELECT 'amateur_optouts', count(*) FROM amateur_optouts
UNION ALL SELECT 'external_maritime_features', count(*) FROM external_maritime_features
UNION ALL SELECT 'external_bathymetry_contours', count(*) FROM external_bathymetry_contours
UNION ALL SELECT 'external_seabed_habitats', count(*) FROM external_seabed_habitats
UNION ALL SELECT 'infra_atlas_probe', count(*) FROM infra_atlas_probe
UNION ALL SELECT 'cell_sites', count(*) FROM cell_sites
UNION ALL SELECT 'geo_countries', count(*) FROM geo_countries
UNION ALL SELECT 'network_cities', count(*) FROM network_cities
UNION ALL SELECT 'network_city_external_refs', count(*) FROM network_city_external_refs
UNION ALL SELECT 'network_city_boundaries', count(*) FROM network_city_boundaries
UNION ALL SELECT 'network_operators', count(*) FROM network_operators
UNION ALL SELECT 'network_facilities', count(*) FROM network_facilities
UNION ALL SELECT 'network_ixps', count(*) FROM network_ixps
UNION ALL SELECT 'network_ixp_members', count(*) FROM network_ixp_members
UNION ALL SELECT 'network_facility_operators', count(*) FROM network_facility_operators
UNION ALL SELECT 'network_ixp_facilities', count(*) FROM network_ixp_facilities
UNION ALL SELECT 'network_import_runs', count(*) FROM network_import_runs
UNION ALL SELECT 'bts_sites', count(*) FROM bts_sites
UNION ALL SELECT 'bts_site_members', count(*) FROM bts_site_members
UNION ALL SELECT 'bts_site_aliases', count(*) FROM bts_site_aliases
UNION ALL SELECT 'bts_operator_mnc_aliases', count(*) FROM bts_operator_mnc_aliases
UNION ALL SELECT 'bts_match_overrides', count(*) FROM bts_match_overrides
UNION ALL SELECT 'backup_runs', count(*) FROM backup_runs
UNION ALL SELECT 'users', count(*) FROM users;
SQL
```

Verify the C12a licence exclusions with the same owner connection:

```bash
PGHOST='<staging-postgis-service>' PGPORT=5432 \
PGDATABASE="$DRILL_DB" PGUSER=rf_owner \
PGPASSFILE=/run/secrets/rf-owner.pgpass \
psql -X -v ON_ERROR_STOP=1 <<'SQL'
SELECT count(*) AS sipam_ncsa_rows
FROM external_maritime_features
WHERE source = 'SIPAM'
  AND attributes ?| array['description', 'comments', 'notes', 'additional_description'];

SELECT count(*) AS sipam_rows,
       count(DISTINCT dataset) AS sipam_datasets
FROM external_maritime_features
WHERE source = 'SIPAM';

SELECT count(*) AS bathymetry_not_for_navigation
FROM external_bathymetry_contours
WHERE attribution LIKE '%Not for navigation.%';

SELECT key, enabled, license_status
FROM source_catalog
WHERE key IN ('EFIS', 'GFW')
ORDER BY key;
SQL
```

`sipam_ncsa_rows` must be `0` and `bathymetry_not_for_navigation` must equal the
contour count.

Verify the C13a Atlas licence/privacy guard with the same owner connection:

```sql
SELECT key, enabled, license_status, consent_required, attribution, terms_url
FROM source_catalog
WHERE key IN ('RIPE_ATLAS', 'PEERINGDB', 'GEONAMES', 'GHSL_UCDB',
              'EUROSTAT_GISCO', 'WIKIDATA')
ORDER BY key;

SELECT count(*) FILTER (WHERE description IS NOT NULL) AS descriptions,
       count(*) FILTER (WHERE precision <> 'obfuscated') AS bad_precision,
       count(*) FILTER (WHERE geom IS NULL) AS null_geometry
FROM infra_atlas_probe;
```

`descriptions` and `bad_precision` must be `0`; `null_geometry` may be non-zero
and those rows must remain unmapped. Keep the `RIPE Atlas, RIPE NCC` attribution
and the research/non-commercial notice visible after the restore (commercial use
requires prior RIPE NCC permission); probes are not measurements or results.

Accept the restore only when:

- `postgis_full_version()` returns a PostGIS 3.7 build;
- the newest `_sqlx_migrations` row is the version the deployed binary expects
  (currently 62) and `success` is true;
- table counts are plausible for the dump date or match the source counts
  recorded before the drill. A zero count on every table means the wrong dump
  or a partial restore;
- `source_catalog` contains 54 sources including `UKE_DAB`, `UKE_DVB`, the
  five amateur sources `PZK`, `BRANDMEISTER_TALKGROUPS`, `ALLSTAR`, `M17`, and
  `DVREF`, the maritime/spectrum sources `SIPAM`, `EMODNET_BATHY`,
  `EMODNET_HABITATS`, `EMODNET_HA`, `EFIS`, and `GFW`, the geospatial
  sources `RIPE_ATLAS` and `PEERINGDB`, the network sources `GEONAMES`,
  `GHSL_UCDB`, `EUROSTAT_GISCO`, and `WIKIDATA`, the cellular source
  `OPENCELLID`, and the derived `BTS_MATCH` source; the five `broadcast_*`,
  five `amateur_*`, three `external_*` maritime, `infra_atlas_probe`,
  `cell_sites`, the Wave 6 network tables (`geo_countries`,
  `network_cities`, `network_city_boundaries`, `network_city_external_refs`,
  `network_operators`, `network_facilities`, `network_ixps`,
  `network_facility_operators`, `network_ixp_members`,
  `network_ixp_facilities`, `network_import_runs` — all read-only `SELECT` for
  `rf_api`/`rf_backup`, other runtime roles and PUBLIC denied), and derived
  `bts_sites`/`bts_site_members`/`bts_site_aliases` tables are present, plus
  the API-owned `bts_operator_mnc_aliases` admin map and the API-owned
  `bts_match_overrides` review decisions.
  `bts_sites` is a rebuildable current-only layer: zero rows is valid before
  the first matcher run, and a non-zero count must match `bts_site_members`
  plus the visible UKE and OpenCelliD inputs. `bts_site_aliases` may validly be
  empty: it records only old `cell:` keys, and an alias may point at a target
  that no longer exists (the API then returns 404). `bts_operator_mnc_aliases`
  may validly be empty (the matcher then uses its built-in MNC constants);
  restore its rows exactly as dumped, never invent an `unknown` operator key.
  `bts_match_overrides` may validly be empty too; its `target_site_key` is a
  logical reference and the matcher skips a target that no longer exists.
  Never fabricate rows or copy raw rows into `bts_sites`.
- The amateur counts are plausible for the dump date: PZK about 647 nodes (646
  with a point), AllStar about 66 nodes, BrandMeister about 1,851 talkgroups,
  and M17 about 234 reflectors (3 PL). `amateur_optouts` may be non-zero and
  must be preserved; zero rows in `amateur_optouts` is not by itself a restore
  failure.
- The C12a maritime counts are plausible for the dump date: SIPAM about 1,944
  features across 14 datasets (allow for official source growth),
  `external_bathymetry_contours` about 27, `external_seabed_habitats` about 410,
  and `external_maritime_features` `source='EMODNET_HA'` about 56 rows (26
  wind-farm points, 7 wind-farm polygons, 17 pipelines, 6 ports). A zero count
  on every maritime table means the worker has not run, not necessarily a bad
  restore; compare with the counts recorded before the drill.
- The C13a Atlas count is plausible for the dump date: the 2026-12-06 snapshot
  had 831 `infra_atlas_probe` rows (285 connected, 45 disconnected, 398
  abandoned, 80 written off, 23 never connected; 14 connected anchors), all
  marked `precision='obfuscated'`, with approximate points; null geometry is
  allowed and must be preserved. The reserved `description` column is always
  `NULL`. In schema-62 dumps (Wave 6), `PEERINGDB` is present with
  `enabled=true`, `license_status='approved'`, `consent_required=false` on
  its AUP basis (research/non-commercial, no bulk pass-on); its network rows
  live only in the Wave 6 `network_*` tables (imported by the approved
  `c13-peeringdb` worker, or still empty before its first run) and are served
  by `/api/infra/v1/network/*` and the four network MVT layers/`/network` UI
  (`PEERINGDB` is not served by the C13a probe routes). Pre-Wave-6 dumps
  (schema < 62) instead have the old `enabled=false`/`license_status='pending'`
  seed with no network tables, rows, API/MVT layer, or worker app; such a dump
  is valid only for its older schema, not as a schema-62 restore. Keep the
  `RIPE Atlas, RIPE NCC` attribution and the research/non-commercial notice
  (commercial use requires prior RIPE NCC permission) visible after the
  restore.
- The C14a OpenCelliD count is plausible for the dump date. `OPENCELLID` is
  present with `enabled=true`, `license_status='approved'`,
  `category='CELLULAR'`, `auth_mode='FREE_ACCOUNT'`,
  `api_key_env='OPENCELLID_API_KEY'`, and a daily budget of two; the token
  itself is never in the dump, repository, or logs. `cell_sites` rows (Poland
  MCC 260) keep their exact CC BY-SA 4.0 attribution, estimated
  `range_m`/`samples`, and `active` flag; null locations are valid, are
  detail-only, and must stay unmapped. The export covers only 18 months: about
  1.6M logical cells exist all-time, an observed 2024 Poland export was about
  96,348 rows, and the worker requires at least 50,000 valid rows and 50% of
  the current active count before replacing the last good snapshot. Absent
  cells stay `active=false`; do not delete them. The `opencellid` worker is
  enabled with `data_category='CELL_SITES'` and 730-day retention. If the
  worker has not run yet, zero `cell_sites` rows are expected; do not fabricate
  cells to make the restore look populated. `cell_sites` is separate from the
  UKE/C11/C8a/C12a/C13a tables, whose counts must remain unchanged.
- SIPAM `attributes` contain no `description`, `comments`, `notes`, or
  `additional_description` keys: C12a stores factual identifiers, names, codes,
  dates, status, dimensions, and geometry only, never the CC BY-NC-SA free text
  or a `raw` column. The bathymetry attribution contains `Not for navigation.`;
  keep that warning in the restored API/UI. `EFIS` and `GFW` must be present
  with `enabled=false` and `license_status='pending'`, with zero rows and no
  worker app.
- `DVREF` is present with `enabled=false` and no `amateur_*` rows. Zero DVRef
  rows are expected because the source is callsign-gated; do not "fix" the
  restore by enabling it or inventing data.

`backup_runs` (migration `0057`) is the append-only backup status history. A
restored database from a fresh backup should contain earlier POSTGIS/SEAWEEDFS
status rows; the dump is taken before the job appends its own terminal row, so
an empty table is valid only for a dump taken before backup status recording
was deployed. The status history is operational metadata only and does not
replace the object-store and healthcheck checks in
[`deploy/coolify.md`](../../deploy/coolify.md#backups). The restored staging
API's `/admin/slo` page should render the backup cards and recent-runs table
once the runtime role can read `backup_runs`.

Do not copy production users, sessions, watchdog targets, community reports,
or alert bodies into a shared record. The counts are enough.

## Step 4 — Create roles and validate the API

The restore deliberately skips ACLs, so the scratch database has no
least-privilege grants until the bootstrap runs. Run it against the scratch
database on the **staging** cluster with staging-only passwords:

```bash
export OWNER_DATABASE_URL="$RESTORE_DATABASE_URL"
export RF_API_PASSWORD='<staging-rf_api-password>'
export RF_INGESTOR_PASSWORD='<staging-rf_ingestor-password>'
export RF_LIVE_PASSWORD='<staging-rf_live-password>'
export RF_WATCHDOG_PASSWORD='<staging-rf_watchdog-password>'
export RF_BACKUP_PASSWORD='<staging-rf_backup-password>'
export RF_MAINT_PASSWORD='<staging-rf_maint-password>'
export RF_BTS_MATCHER_PASSWORD='<staging-rf_bts_matcher-password>'
export RF_WORKER_PASSWORD='<staging-rf_worker-password>'
export RF_NETWORK_WORKER_PASSWORD='<staging-rf_network_worker-password>'

./scripts/bootstrap-db-roles.sh
./scripts/check-db-roles.sh
```

Both commands must succeed. The bootstrap is idempotent and runs in one
transaction; the check asserts the grant matrix and rejects over-grants.

For this isolated drill, `OWNER_DATABASE_URL` intentionally aliases
`RESTORE_DATABASE_URL` at the drill database. When seeding **staging** instead,
both must name the staging target database (for example `rf_staging`), not the
scratch/sanitization database; see
[`deploy/coolify.md`](../../deploy/coolify.md#sanitizing-the-staging-seed).
Bootstrap sets role passwords cluster-wide, so never run it against production
with drill passwords.

Build the API from the same commit, then point it at the restored database
with the `rf_api` role and the staging Redis:

```bash
(cd backend && cargo build -p api-server)
export API_SERVER_BIN="$PWD/backend/target/debug/api-server"
export RF_API_DATABASE_URL="postgres://rf_api:$(cat /run/secrets/rf-api-drill-password)@<staging-postgis-service>:5432/$DRILL_DB"
export REDIS_URL='redis://<staging-redis-service>:6379'
export ROLE_SMOKE_BIND='127.0.0.1:18080'   # optional; omit for a dynamic port

start_utc="$(date -u +%FT%TZ)"
./scripts/role-smoke.sh
end_utc="$(date -u +%FT%TZ)"
```

`RF_API_PASSWORD` and the password in `/run/secrets/rf-api-drill-password`
must be the same staging secret: the bootstrap sets the `rf_api` role password
from the former, and `role-smoke.sh` authenticates with the URL built from the
latter.

`role-smoke.sh` starts `api-server serve` on a loopback port, waits for
`/ready`, creates a throwaway admin, logs in, and requires `200` from
`/api/v1/auth/me`, a station MVT tile, `/api/v1/scan`, and
`/api/v1/live/summary`. It deletes the throwaway admin and stops the API on
exit. It sets `RF_ENV=development` internally so the loopback run is allowed;
the staging deployment, not this smoke, exercises the production config
guards.

If the staging API resource is already deployed against the restored
database, also run the post-deploy checks from
[`deploy/coolify.md`](../../deploy/coolify.md#post-deploy-checks) against the
staging origin: `/health`, `/ready`, login, tile, scan, live summary,
watchdogs, and a staging test alert. Record the HTTP statuses. A staging test
alert must go to a staging-only Discord/Telegram channel.

## Step 5 — Restore SeaweedFS

The SeaweedFS archive is a compressed tar of a data volume. It is only
consistent when the writer is quiesced or the underlying volume/filesystem
snapshot was taken atomically. Never tar a live volume and never unpack over a
live data directory.

### 5a. Pick the sample object, then quiesce or snapshot

Record `seaweed_start_utc` at the start of this step. The SeaweedFS RTO includes
quiesce/snapshot, extraction, and scratch startup. If the archive snapshot was
taken outside the drill window, record its age separately and state that the
RTO excludes the snapshot wait.

Choose one known object in `rf-raw` and record its key, size, and SHA-256
**before** quiescing. This is the object checked in Step 5d. Select an object
that is part of the same snapshot you will archive: an object written after the
snapshot date may not exist in the restored volume. Prefer a separate
read-only copy of `rf-raw`; if production is the only copy, use a read-only key
scoped to the sample object/prefix and revoke it after the drill. Do not put
production keys in `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY`; use the
dedicated `DRILL_SOURCE_S3_*` values below.

```bash
export DRILL_DIR="$PWD/scratch/seaweedfs-drill"
umask 077
mkdir -p "$DRILL_DIR"
export DRILL_SAMPLE_KEY='<source>/<snapshot>/<object>'
export DRILL_SOURCE_S3_ENDPOINT='https://<read-only-rf-raw-copy>'
export DRILL_SOURCE_S3_ACCESS_KEY='<staging-read-only-key>'
export DRILL_SOURCE_S3_SECRET_KEY='<staging-read-only-secret>'

AWS_ACCESS_KEY_ID="$DRILL_SOURCE_S3_ACCESS_KEY" \
AWS_SECRET_ACCESS_KEY="$DRILL_SOURCE_S3_SECRET_KEY" \
  aws --endpoint-url "$DRILL_SOURCE_S3_ENDPOINT" \
    s3api head-object --bucket rf-raw --key "$DRILL_SAMPLE_KEY"

AWS_ACCESS_KEY_ID="$DRILL_SOURCE_S3_ACCESS_KEY" \
AWS_SECRET_ACCESS_KEY="$DRILL_SOURCE_S3_SECRET_KEY" \
  aws --endpoint-url "$DRILL_SOURCE_S3_ENDPOINT" \
    s3 cp "s3://rf-raw/$DRILL_SAMPLE_KEY" - |
  sha256sum | awk '{print $1}' | tee "$DRILL_DIR/sample-object.sha256"
```

Record the output in the drill record. If no read-only source is available, record
that the object checksum cannot be verified, mark Step 5d as **NOT VERIFIED**
(a finding), and do not claim a checksum pass.

Then choose one archive method and record it:

- **Stop the service:** stop the staging SeaweedFS service (or its writer),
  confirm no process is writing the data directory, then archive the directory.
- **Volume/filesystem snapshot:** take an atomic snapshot of the mounted
  volume, mount the snapshot read-only, and archive the snapshot. This is
  preferred when a stop is not acceptable.

Do not run `backup-seaweedfs.sh` against a live volume just to finish the
drill. A tar of a live volume can contain torn volume files and is a failed
backup even if `tar` exits 0.

### 5b. Fetch and inspect the archive

```bash
export SEAWEEDFS_DATA_DIR="$PWD/scratch/seaweedfs-restore"
export BACKUP_S3_ENDPOINT='https://<off-host-s3-endpoint>'
export BACKUP_S3_REGION='<region>'
export BACKUP_S3_BUCKET='rf-backups'
archive="/tmp/seaweedfs-<YYYY-MM-DD>.tgz"

aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$BACKUP_S3_REGION" \
  s3 cp "s3://$BACKUP_S3_BUCKET/seaweedfs/seaweedfs-<YYYY-MM-DD>.tgz" "$archive"

# Confirm the downloaded size matches the object metadata.
aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$BACKUP_S3_REGION" \
  s3api head-object --bucket "$BACKUP_S3_BUCKET" --key "seaweedfs/seaweedfs-<YYYY-MM-DD>.tgz"

stat -c '%s %n' "$archive"
gzip -t "$archive"
tar -tzf "$archive" | head -n 20
tar -tzf "$archive" | wc -l
sha256sum "$archive"
```

Save the archive size, tar entry count, and archive SHA-256 in the drill
record. A failed `gzip -t` or a tar listing that stops early means the archive
is corrupt; try the previous daily object before declaring a backup failure.

### 5c. Extract into scratch

```bash
mkdir -p "$SEAWEEDFS_DATA_DIR"
tar -C "$SEAWEEDFS_DATA_DIR" -xzf "$archive"
find "$SEAWEEDFS_DATA_DIR" -type f | wc -l
du -sh "$SEAWEEDFS_DATA_DIR"
```

The archive is created with `tar -C "$SEAWEEDFS_DATA_DIR" -czf ... .`, so it
has no leading directory component. Extract into an empty scratch directory,
never into the live `/data` directory. If the volume contains volume files
(`*.dat`, `*.idx`) rather than one file per object, that is expected: SeaweedFS
stores objects inside volume files.

### 5d. Verify one raw object checksum

Start a **disposable** SeaweedFS instance from the same image reference as the
deployed service. Do not use a floating `:latest` tag unless that is exactly
what the service runs.

```bash
SEAWEEDFS_IMAGE="$(docker inspect -f '{{.Config.Image}}' <seaweedfs-container>)"
echo "$SEAWEEDFS_IMAGE"
```

Create a scratch S3 identity file with throwaway credentials and start the
instance. Publish only on loopback; never on `0.0.0.0` or the production
network.

```bash
export DRILL_S3_ENDPOINT='http://127.0.0.1:18333'
export DRILL_S3_ACCESS_KEY="drill-$(openssl rand -hex 8)"
export DRILL_S3_SECRET_KEY="$(openssl rand -hex 24)"

cat > "$DRILL_DIR/s3.json" <<JSON
{
  "identities": [
    {
      "name": "restore-drill",
      "credentials": [
        {
          "accessKey": "$DRILL_S3_ACCESS_KEY",
          "secretKey": "$DRILL_S3_SECRET_KEY"
        }
      ],
      "actions": ["Read", "List"]
    }
  ]
}
JSON
chmod 600 "$DRILL_DIR/s3.json"

docker run --rm -d --name rf-seaweedfs-drill \
  --user "$(id -u):$(id -g)" \
  --entrypoint weed \
  -p 127.0.0.1:18333:8333 \
  -v "$SEAWEEDFS_DATA_DIR:/data" \
  -v "$DRILL_DIR/s3.json:/etc/seaweedfs/s3.json:ro" \
  "$SEAWEEDFS_IMAGE" \
  server -dir=/data -s3 -s3.port=8333 \
    -s3.config=/etc/seaweedfs/s3.json

aws_drill() {
  AWS_ACCESS_KEY_ID="$DRILL_S3_ACCESS_KEY" \
  AWS_SECRET_ACCESS_KEY="$DRILL_S3_SECRET_KEY" \
    aws --endpoint-url "$DRILL_S3_ENDPOINT" --region us-east-1 "$@"
}

for _ in $(seq 1 60); do
  aws_drill s3 ls >/dev/null 2>&1 && break
  sleep 1
done
aws_drill s3 ls
```

If the extracted archive was produced with separate `-master.dir`/`-volume.dir`
paths, start the instance with those same paths instead of `-dir=/data`; use the
service's own entrypoint and args from `docker inspect` as the source of truth.
The official image's default entrypoint is `/entrypoint.sh` with `mini`;
`--entrypoint weed` above runs `server` directly so the scratch data directory
is used. If a deployed image lacks `weed`, use its own entrypoint with the
equivalent server flags.

Hash the sample object through the scratch gateway and compare it with the
digest recorded in Step 5a:

```bash
aws_drill s3 cp "s3://rf-raw/$DRILL_SAMPLE_KEY" - |
  sha256sum | awk '{print $1}'
```

The digest must equal the value in `"$DRILL_DIR/sample-object.sha256"`. A
mismatch means the archive is corrupt or the sample key is wrong; stop and try
the previous archive. If the scratch instance cannot list `rf-raw`, check the
S3 identity/config, the data directory layout, and the volume logs
(`docker logs rf-seaweedfs-drill`).

Also count the restored objects and compare with the source inventory or the
previous drill's count. A small drift is expected if the archive was taken at a
different time; a large drop is a finding. The count is a sanity check, not a
substitute for the sample-object digest.

```bash
aws_drill s3 ls s3://rf-raw | wc -l
```

Clean up:

```bash
docker rm -f rf-seaweedfs-drill
rm -rf "$SEAWEEDFS_DATA_DIR" "$archive" "$DRILL_DIR"
```

Removing the extracted data directory, the downloaded archive, and `$DRILL_DIR`
is part of the success path, not only the failure path: the scratch volume
contains production raw snapshots, and `$DRILL_DIR/s3.json` contains throwaway
S3 credentials. Neither may survive the drill.

Record the image reference, scratch endpoint, object key, both digests, and the
result. The only source of truth for the source digest is the value recorded in
Step 5a; if that was not available, record **NOT VERIFIED** rather than a pass.

## RPO and RTO

RPO is the maximum acceptable data loss at the moment of an incident. In this
drill, measured RPO is the age of the newest backup object at the drill start
(incident time minus backup timestamp). RTO is the elapsed time from the start
of the restore to the last passing validation, including role bootstrap,
schema/constraint checks, API readiness, and `role-smoke.sh`.

| Data set | RPO target | RTO target | Basis and measurement |
| --- | --- | --- | --- |
| PostGIS | 24 h | < 4 h | Daily `pg_dump` at 02:00 UTC; measure from `start_utc` in Step 2 to the end of Step 4. |
| SeaweedFS | 24 h | < 4 h | Daily archive after quiesce/snapshot; record `seaweed_start_utc` at the start of Step 5a and measure to the checksum match in Step 5d. If the snapshot was taken outside the drill window, record its age separately and state that RTO excludes the snapshot wait. |
| Redis | None (cache only) | Minutes | No backup; a restart repopulates caches. Record the observed warm-up only if it affects the API. |

Targets are not guarantees. The measured value is what the drill reports. An
RTO over 4 h is a finding even if every check eventually passes; record the
bottleneck (download, restore, index build, role bootstrap, API start) and
open an improvement item.

## Latest drill result

Keep this table current. Replace the placeholder row with the real result and
attach the raw logs to the drill ticket. Do not put passwords, connection
strings, user data, or webhook URLs in this file.

| Quarter | Drill date (UTC) | PostGIS dump age | PostGIS restore | Schema/constraint checks | Role smoke | SeaweedFS archive age | SeaweedFS extract + checksum | Measured RPO | Measured RTO | Verdict | Notes / findings |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| YYYY-Qn | YYYY-MM-DD | e.g. 18 h | e.g. 42 min | PASS/FAIL | PASS/FAIL | e.g. 20 h | PASS/FAIL | e.g. 18 h | e.g. 1 h 05 min | PASS/FAIL | Link to ticket; list bottlenecks and follow-ups. |

Drill record minimum:

- operator, reviewer, and date/time window;
- commit SHA and image digests used for the API and backup image;
- backup object keys (not presigned URLs), sizes, and timestamps;
- every command exit status, including `check-schema.sql`,
  `check-constraints.sql`, `check-db-roles.sh`, and `role-smoke.sh`;
- measured RPO/RTO and the slowest step;
- any manual step or deviation from this runbook;
- cleanup confirmation (scratch database, SeaweedFS directory, archive, and
  `$DRILL_DIR` gone).

## Failure and rollback

The drill is isolated. Production is never the restore target, so a failed
drill normally needs no production rollback. Stop, protect production, and
clean up.

1. **Stop the drill immediately** if production latency, error rate, or
   availability changes, or if a command is about to touch a production
   database or volume. The on-call decides whether the drill can resume.
2. **Do not restore over production** to "fix" a failed drill. A failed schema
   check or checksum is evidence about the backup, not a reason to overwrite
   the system of record.
3. **Keep the failed artifacts** long enough to diagnose: the scratch database
   (or a `pg_dump` of it), the downloaded archive, command logs, and the exact
   error. Do not delete evidence before the reviewer sees it.
4. **Try the previous daily object** when the newest dump or archive is
   unreadable, truncated, or fails its checksum. Record which object was used
   and the resulting RPO. If two consecutive objects fail, escalate as a
   backup-system incident and check the backup healthchecks, the off-host
   bucket, and retention rules.
5. **Role or API failure:** inspect `bootstrap-db-roles.sh` and
   `check-db-roles.sh` output, confirm the scratch database name in
   `RESTORE_DATABASE_URL`, and confirm the API binary's
   `EXPECTED_SCHEMA_VERSION` matches the restored `_sqlx_migrations`. Do not
   weaken the grant matrix or the smoke to make the drill pass.
6. **SeaweedFS checksum mismatch:** discard the scratch instance, try the
   previous archive, and verify the source object was not modified after the
   backup. If the mismatch is reproducible, treat the archive as corrupt and
   fix the backup/quiesce procedure before the next drill.
7. **RTO exceeded:** finish the validation if it is safe, record the measured
   value as a failure against the target, and open a follow-up for the
   bottleneck. Do not change the target to match the measurement.
8. **If a real disaster restore has already switched traffic** to a
   replacement instance and then fails validation, point the frontend/API
   domain back to the old production instance. Migrations are forward-only:
   rollback restores code, not schema. If the old database must be reused,
   restore it from the last verified backup and follow
   [`deploy/coolify.md`](../../deploy/coolify.md#upgrades-and-rollback)
   before reopening traffic.
9. **Clean up in every outcome:**

   ```bash
   # Staging/scratch only. Confirm the database name before running.
   PGDATABASE=postgres psql -v ON_ERROR_STOP=1 \
     -c "DROP DATABASE \"$DRILL_DB\" WITH (FORCE)"

   # Scratch SeaweedFS instance, extracted data, archive, and drill directory
   # (contains s3.json with throwaway credentials).
   docker rm -f <scratch-seaweedfs-container> || true
   rm -rf "$SEAWEEDFS_DATA_DIR" "$archive" "$DRILL_DIR"
   ```

   Remove the mode-0600 environment file, unset the drill variables, and
   revoke any temporary S3 key. Confirm the scratch database, data directory,
   archive, and `$DRILL_DIR` are gone before closing the ticket.

## Related documents

- [`deploy/coolify.md`](../../deploy/coolify.md#backups) — scheduled backup
  resources, retention, S3 lifecycle, and the short drill summary.
- [`deploy/coolify.md`](../../deploy/coolify.md#staging) — staging project,
  sanitized seed, and promotion gate.
- [`README.md`](../../README.md#backups) — backup/restore overview and local
  round-trip smoke.
- [`deploy/db/README.md`](../../deploy/db/README.md) — role grant matrix and
  role bootstrap/check scripts.
- [`post-launch-backlog.md`](post-launch-backlog.md) — deferred PITR/HA and
  other production hardening that this drill does not cover.
