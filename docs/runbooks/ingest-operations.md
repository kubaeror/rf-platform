# Ingest operations runbook

Operate and diagnose the scheduled UKE/PLK ingestor. The data model and source
table are in [`README.md`](../../README.md#data-ingestion); deployment, roles,
and the host timer are in
[`deploy/coolify.md`](../../deploy/coolify.md#6-scheduled-ingestion).

## Objawy

Start here when an ingest looks slow, stuck, or missing.

| Symptom | First check | Likely cause |
| --- | --- | --- |
| Ingest container runs for hours with no log summary | `/admin/ingest-runs` or `ingest_runs` phase | Large snapshot is still downloading, parsing, or writing. |
| Panel shows `WRITE` but `rows_processed` is not moving | `last_progress_at`, then `pg_stat_activity`, then container logs | A single write batch is taking longer than 2 min, a lock is blocking the transaction, or the run died without updating the row. |
| Badge `Zawieszony` (**stalled**) | Age of `last_progress_at` and the current phase | Only `WRITE` can be stalled. `DOWNLOAD` and `PARSE` never show the badge. |
| Source marked **stale** | Newest `SUCCEEDED` run for that source | No successful ingest for more than 35 days. The watchdog uses the same threshold. |
| `FAILED` row with a parse error | `ingest_runs.error`, container log | Publisher changed a file, or noisy PDF rows need `--skip-invalid`. |
| Snapshot skipped after a failure | `ingest_runs` for that snapshot | Reruns skip a snapshot that already succeeded; a failed snapshot is retried. |
| A run finishes but station/channel counts look unchanged | `rows_read`, `rows_total`, `rows_inserted`, `rows_updated`, `rows_expired` | The run was idempotent, or a limited/snapshot-filtered run never expires missing rows. |
| Quality counters show `—` on an old run | Run date and the applied migration | Expected for runs recorded before migration 0018; `NULL` means “not recorded”, not zero. |
| A full run did not expire missing rows | `rows_skipped` / skipped-row issues | A non-zero `rows_skipped` (a dropped row or validation error under `--skip-invalid`) disables expiration for that snapshot; warnings do not. |
| “Źródła z błędem” differs from `failed_runs_7d` | Latest attempt per source versus all failed runs | They measure different things: current failing sources versus failed runs in the last 7 days. |
| BTS card or map layer is empty | `network_sites.site_category`, `cell_sites.active`, and the `BTS_MATCH` gate | The card separates raw UKE `network_sites` from `bts_sites` and `cell_sites`; check the raw source runs and that the hourly `bts-matcher` has a successful run. The canonical layer stays empty until the first matcher success. |

A run that is still `RUNNING` after 24 hours is treated as stuck by the
watchdog (`WATCHDOG_INGEST_RUNNING_MAX_SECS`). A source with no successful run
for 35 days is stale (`WATCHDOG_INGEST_STALE_SECS`, default `3024000` seconds).

## Fazy

Every run moves through four phases recorded in `ingest_runs.phase`:

| Phase | What happens | `rows_total` | `rows_processed` |
| --- | --- | --- | --- |
| `DOWNLOAD` | Discover, download, hash (SHA-256), and archive the raw snapshot to S3 (except Amateur, which is RODO-exempt). | `NULL` | `0` |
| `PARSE` | Extract, parse, validate, geocode, accumulate, and deduplicate source rows. | `NULL` | `0` |
| `WRITE` | Write stations/channels/sites/registries/history and expire missing rows inside the snapshot's transaction. | Set once, when `WRITE` starts | Grows with each completed batch |
| `DONE` | The snapshot committed and the run is `SUCCEEDED`. | Final prepared total | Equal to `rows_total` |

Failed runs keep the last phase they reached; `last_progress_at` is updated at
failure time so an operator can see where it stopped.

Row semantics:

- `rows_read` — source rows read from the snapshot, before validation and
  deduplication.
- `rows_skipped` (`0018`) — source rows intentionally not imported. It counts
  parser row drops plus validation failures dropped under `--skip-invalid`
  (for example an invalid band, date, or required field). A warning about a row
  that is still imported does **not** increment it.
- `rows_deduplicated` (`0018`) — source rows collapsed or grouped into unique
  prepared records after validation. This is **not only exact duplicates**: it
  includes exact duplicate rows, multiple source rows merged into one station
  by `StationAccumulator`, duplicate network sites, and duplicate registry
  entries. It is computed as
  `rows_read.saturating_sub(rows_skipped).saturating_sub(prepared_rows)`.
  For sources where each source row produces at most one prepared row, this
  gives the identity
  `rows_read - rows_skipped - rows_deduplicated = prepared rows`. Registry
  `rlok` can emit several entries per source record, so its
  `rows_deduplicated` is clamped at zero when entries exceed source records.
- `rows_total` — prepared rows written for the snapshot (for `REGISTRY`, the
  emitted registry entries). It is `NULL` until `WRITE` starts. For sources
  where each source row produces at most one prepared row it equals
  `rows_read - rows_skipped - rows_deduplicated`; registry `rlok` can exceed
  that because one record expands to several frequency entries.
- `rows_processed` — rows handled by completed write batches in this run. It is
  monotonic in normal production use and never exceeds `rows_total` (database
  check constraint). For sources where each source row produces at most one
  prepared row it also satisfies `rows_processed <= rows_read`; registry `rlok`
  expansion can make `rows_processed` exceed `rows_read`. A lowered
  `set_total` can reduce it: the reporter clamps accumulated progress to the
  new total so the database constraint still holds.
- `last_progress_at` — last time any phase or batch progress was written. It is
  set at run start, on every flush, and on finish/failure.

Every run that completes under the Phase 0 ingestor writes both quality
counters, including `0`. Runs recorded before migration `0018` keep `NULL` in
those columns; the API returns `null` and the admin UI renders `—`. `NULL`
means the counter was not recorded, not that the run had no skipped or
deduplicated rows.

A non-zero `rows_skipped` is a data-quality signal and disables expiration for
that snapshot, so a partial worksheet cannot expire valid rows that were
merely not understood. Warnings do not block expiration because their rows are
retained.

Progress is written on a separate connection from the snapshot data
transaction, so the panel can show a growing count while the write transaction
is still open. After a batch completes, the writer flushes when at least 500
prepared rows or one second have passed since the previous flush. A single
long batch cannot report progress until it completes, which is why a batch over
2 minutes looks stalled. A failed progress write is logged and never fails the
ingest.

### Stalled versus stale

- **Stalled** is a `RUNNING` run in phase `WRITE` whose `last_progress_at` is
  older than **2 minutes** (120 s). A single batch that legitimately takes
  longer than 2 minutes will look stalled; confirm with logs and
  `pg_stat_activity` before killing the run. `DOWNLOAD` and `PARSE` never get
  the stalled badge, even when a large file takes a long time.
- **Stale** is a source whose newest `SUCCEEDED` run is older than **35 days**.
  It is a freshness signal, not a statement that a run is hung.

## Source behaviour (Phase 0)

The ingestor expects ten sources: `RRL`, `RADIOLINK`, `PWP`,
`BROADCAST_RADIO`, `BROADCAST_TV`, `AMATEUR`, `AIRPORT`, `GSM`, `REGISTRY`,
and `PKP`. PKP has two datasets (`PKP_LINES`, `PKP_GSM_R`) and the registry
source has several BIP documents; one source can therefore have more than one
`ingest_runs` row per snapshot date.

### BTS canonical layer (`BTS_MATCH`)

Cellular sites stay source-isolated in two raw tables: UKE GSM permits in
`network_sites` and OpenCelliD observations in `cell_sites`. Migration `0018`
added `network_sites.site_category` (`text NOT NULL DEFAULT 'BTS'`,
`CHECK (site_category IN ('BTS', 'OTHER'))`) plus an index. Existing and new
GSM rows default to `BTS`; `OTHER` is reserved for future non-BTS site kinds.
`network_type` still records the radio generation from the workbook: `GSM`,
`GSM-R`, `UMTS`, `LTE`, `NR` (5G), `CDMA`, `IOT`, or `UNKNOWN`. `IOT900`
imports as `IOT` with an 880–960 MHz band.

`BTS_MATCH` is a **derived source, not an external feed**. Its `bts-matcher`
worker is DB-only: `fetch_mode='DATABASE'`, hourly (`3600s`), no network, no
API key, and no secret. It reads `network_sites` (`site_category='BTS'`),
active `cell_sites`, `operators`, the catalogs, and the active admin
`bts_operator_mnc_aliases` map, then rebuilds
`bts_sites`/`bts_site_members` and maintains `bts_site_aliases` (old `cell:`
keys whose cells moved together) in one transaction. The admin map overrides
the built-in verified MNC constants on the next run; unknown/null MNCs remain
unmatched, and it never stores `unknown`. Active admin `bts_match_overrides`
are applied during scoring: `MATCH` pins an AMBIGUOUS cell to the chosen UKE
site (`match_method='manual_override'`, confidence from distance/range capped
at 99), `LEAVE_CELL_ONLY` keeps it OpenCelliD-only, and a target that no
longer exists is skipped, never silently re-attached. It never inserts,
updates, or deletes a raw `network_sites` or `cell_sites` row; a full rebuild
is idempotent and a failed run leaves the previous derived snapshot intact.

- **Data status separates the layers.** `BTS UKE` is the raw
  `network_sites.site_category='BTS'` subtotal; `BTS połączone` is
  `bts_sites`; `OpenCelliD` is the active physical `cell_sites` inventory.
  `Dopasowane`/`Wymagają weryfikacji` are the `MATCHED`/`AMBIGUOUS` derived
  states. The OpenCelliD inventory is an admin count and does not depend on the
  source gate.
- **Reads are gated.** `/api/v1/bts` and the `bts_sites` MVT require
  `BTS_MATCH` to be enabled and licence-approved. OpenCelliD members also
  require `OPENCELLID` to be enabled and approved, so disabling either source
  hides stale canonical members instead of leaking them.
- **A site needs a visible member.** A site with no visible UKE or OpenCelliD
  member disappears from the list and map. A cell with no usable coordinate
  stays a detail-only `cell:{id}` site and is never mapped.
- **Licence is per member.** `bts_sites` stores no licence or attribution. The
  API derives the visible UKE **CC BY 4.0** and OpenCelliD **CC BY-SA 4.0**
  entries from the members, and ShareAlike applies to the combined derived
  layer. Keep both notices and the OpenCelliD estimated-position caveat visible
  wherever the layer is shown or exported.
- **The change stream is append-only.** The hourly matcher diffs the rebuilt
  snapshot against the previous one and appends at most one event per site to
  `bts_site_events` (`BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`, or
  `BTS_EXPIRED`) in the same transaction as the rebuild. The table has no
  foreign key to `bts_sites`/`bts_site_members`, so events survive rebuilds;
  `site_key` is a logical reference and may describe a site that no longer
  exists. `summary` holds only sanitized old/new comparison fields, never a raw
  source payload. Retention is 30 days by `created_at`, and pruning deletes a
  row only while `id <= alert_scan_state.last_id` for the `bts_site_events`
  stream; a missing cursor deletes nothing, so a lagging watchdog never loses
  an unconsumed event. The watchdog scans this stream as its fourth history
  stream with that cursor.
- **The first successful snapshot is baselined.** When the previous
  `bts_sites` snapshot and `bts_site_events` are both empty and `BTS_MATCH`
  has no `source_freshness.last_success_at`, the run rebuilds normally but
  writes zero events. This is the deliberate flood guard: a fresh deployment
  does not announce every existing site as `BTS_NEW`. After that durable
  marker, later sites emit `BTS_NEW` normally; a matcher rerun with unchanged
  inputs emits zero events.
- **Quality is admin-only and aggregate-only.** `/admin/bts/quality` and
  `GET /api/v1/admin/bts/quality` show the current snapshot: totals and ratios,
  confidence and location-delta buckets, freshness, and the newest ten matcher
  runs. Location delta uses the nearest UKE/OpenCelliD member pair (best case,
  not worst case), confidence covers `MATCHED` only, and the percentages are
  independently rounded, so they may not sum exactly to 100.0. The endpoint
  never returns raw payloads or source tokens.
- **BTS watchdog alerts are area-only.** A derived site has no TERYT code and
  no channel frequency, so only the area filter can match a `BTS_SITE` event;
  TERYT/frequency-only watchdogs never fire. The `/watchdogs` dialog states
  this limitation.
- **`acquisition_mode` is nominal.** The catalog row uses `AUTO_BULK` for
  consistency with other workers, but this DB-only worker performs no fetch and
  has no URL, budget, or API key.
- **The map layer is labelled BTS połączone** and filters the derived
  `bts_sites` layer; the raw UKE BTS layer and the raw OpenCelliD layer remain
  separate. A successful `GSM` run produces the raw UKE rows, and a successful
  `opencellid` run produces the raw cells; neither is sufficient without a
  matcher run.

### Missing coordinates

For station and site sources, a missing or malformed coordinate does not drop
the row:

- `GSM`, `PWP`, `BROADCAST_RADIO`, `BROADCAST_TV`, and `AIRPORT` import the
  record with `location = NULL` and emit a warning. Station rows use
  `location_precision = 'UNKNOWN'`; broadcast rows also degrade data quality to
  `MEDIUM`. PWP first tries the strict packed-DMS parser, then the lenient one,
  and keeps a separately warned `NULL` only when both fail.
- `RRL` and `AMATEUR` already retained rows with a missing location; their
  retained-row issues are now warnings instead of skipped rows.
- `RADIOLINK` is the exception: a link is only meaningful with both endpoints,
  so a link row with a missing endpoint remains skipped and contributes to
  `rows_skipped`.

Warnings never block strict runs or expiration. A genuine skipped row does.

### Registry `rlok` multi-frequency records

One `rlok` source record can list several discrete frequencies or ranges. The
registry parser splits each record into one `registry_entries` row per
frequency/range, sharing the permit, user/name, validity, status, provenance,
and location. For example `3035, 3050, 9410 Szczecin`, `9170 MHz, 9438 MHz`, a
`1327,5 - 1372,5 MHz` range, and a `76,35-76,67 GHz` range each produce
separate entries; a range keeps its inclusive bounds.

`rows_read` stays the number of source records, so `registry_entries` and
`rows_total`/`rows_processed` can exceed `rows_read`. `rows_deduplicated` is
clamped at zero when the emitted entries exceed the source-record count. For
example, one record with two frequencies records `rows_read = 1`,
`rows_total = 2`, `rows_processed = 2`, and `rows_deduplicated = 0`. A record
with no parseable frequency still imports as one entry with
`frequency_min_hz = NULL` and `frequency_max_hz = NULL` and emits a warning; it
is not skipped.

### PLK discovery

PLK discovery starts at the stable index
`https://www.plk-sa.pl/udostepnianie-infrastruktury-kolejowej/zasady-udostepniania-infrastruktury-kolejowej/regulamin-sieci/`
and filters attachments by filename: `ZAL_1_` becomes `PKP_LINES` and
`ZAL_2.3_` becomes `PKP_GSM_R`; any year directory is accepted. If the index
lists no attachments, the client follows the newest
`regulamin-sieci-YYYY/YYYY` page once and parses that page.

When several attachments match a dataset, the newest year pair
(`Regulamin_sieci_YYYY-YYYY`, falling back to the `_Reg_YY-YY_` filename form)
wins, and within that year the highest `v.N` wins. This makes the latest
regulamin attachment the selected snapshot without hardcoding a year.

## Batch size

`--batch-size N` controls how many prepared rows the writer handles in one
batch:

- Default: **500**.
- Accepted range: **1–2000**. Out-of-range values are rejected at argument
  parsing; the writer also clamps defensively.
- It is an upper bound. Station batches are additionally capped at 500,
  channels at 1000, history rows at 250, and source provenance rows at 1000.
  Source rows are also deduplicated by `(station_id, source_type,
  source_record_id, row_hash)` within the batch, last row wins, before the
  insert/update.
- It does **not** change transaction boundaries: each snapshot is still
  written in **one transaction**. Batching bounds memory, statement size, lock
  hold time, and how often progress advances.
- It does **not** change progress flush cadence; the thresholds stay about 500
  prepared rows or one second, evaluated as batches complete.

Use `--batch-size 1` as a diagnostic and regression setting: the code must
produce the same final state for `1`, `2`, and `500`. It is slower, so do not
leave it set for a full production run without a reason.

Typical runs (prefix with the container wrapper used on the host, for example
`docker run --rm --network coolify --env-file /etc/rf/ingest.env rf-ingestor`):

```bash
# Limited validation: stop after 100 source rows.
uke-ingestor run --source rrl --limit 100

# Full RRL snapshot; no manual interruption expected.
uke-ingestor run --source rrl

# Every source in canonical order; seeds the PKP reference CSV after PKP.
uke-ingestor run --all
```

`--limit` and `--snapshot` runs never expire missing rows; expiry requires a
full unfiltered run.

## Panel

Both pages require the `admin` role. They are read-only.

- `/admin/ingest-runs` — recent runs, with source, snapshot, status, phase,
  prepared/total rows, progress bar, skipped/deduplicated counters,
  inserted/updated/expired counts, start and finish times, last progress, and
  the `Zawieszony` badge. Use the status and source filters to find a specific
  run. Backed by `GET /api/v1/admin/ingest-runs`.
- `/admin/data-status` — snapshot of database versions, summary counts,
  including the raw UKE BTS subtotal, the derived BTS canonical/matched/
  ambiguous counts, and the active OpenCelliD inventory, counts per source,
  active-only data quality, per-source freshness (stale badge), active
  `RUNNING` runs with phase/progress/stalled state, source errors, and live
  worker health. The full snapshot refreshes every 60 s; active imports poll
  every 5 s. Backed by `GET /api/v1/admin/data-status`.

The data-status quality grid separates two different error measures:

- **Źródła z błędem** (`sources_failing`) — expected sources whose **latest
  attempt** is `FAILED`. This is the current-state signal to act on.
- `failed_runs_7d` — all `FAILED` runs started in the last 7 days, including
  runs for a source that has since recovered. This is the historical volume
  signal.

For historical runs, `rows_skipped` and `rows_deduplicated` are shown as `—`
when `NULL`.

How to read a long run:

1. Open `/admin/data-status` and find the row under active imports.
2. Expect `DOWNLOAD`, then `PARSE`, then `WRITE`. Only `WRITE` should show a
   steadily increasing `rows_processed` / `rows_total`.
3. `last_progress_at` should advance as each write batch completes. A gap
   over 2 minutes is a stalled write, not a normal download or parse.
4. At the end the run disappears from active imports and appears as
   `SUCCEEDED` / `DONE` in `/admin/ingest-runs`, with
   `rows_processed = rows_total` and the quality counters populated (including
   zero).

SQL equivalent when the panel is unavailable:

```sql
SELECT id, source_type, dataset_id, snapshot_date, status, phase,
       rows_read, rows_skipped, rows_deduplicated, rows_total, rows_processed,
       rows_inserted, rows_updated, rows_expired,
       started_at, finished_at, last_progress_at, error
FROM ingest_runs
ORDER BY started_at DESC
LIMIT 20;
```

Count raw UKE BTS, the derived canonical layer, and OpenCelliD with:

```sql
SELECT site_category, network_type, count(*)
FROM network_sites
GROUP BY site_category, network_type
ORDER BY site_category, network_type;

SELECT match_state, count(*)
FROM bts_sites
GROUP BY match_state
ORDER BY match_state;

SELECT count(*) FROM bts_site_events;

SELECT last_id FROM alert_scan_state WHERE stream = 'bts_site_events';

SELECT count(*) FROM cell_sites
WHERE source_key = 'OPENCELLID' AND active;
```

## Benchmark

A live benchmark needs outbound access to the UKE/PLK publishers and the
production S3 archive credentials. It is therefore run on staging, not in a
local worktree; local fixture runs are too small to represent RRL timing.

Baseline (only if the previous ingestor image is still available):

```bash
time docker run --rm --network coolify --env-file /etc/rf/ingest.env \
  rf-ingestor-previous run --source rrl --limit 1000
```

After deploying the new image, run the same limited command and then the full
source:

```bash
time docker run --rm --network coolify --env-file /etc/rf/ingest.env \
  rf-ingestor run --source rrl --limit 1000

time docker run --rm --network coolify --env-file /etc/rf/ingest.env \
  rf-ingestor run --source rrl
```

From a checkout, build the release binary first and replace the container
command with:

```bash
time uke-ingestor run --source rrl --limit 1000

# Or via cargo; build first so compile time is not measured.
(cd backend && cargo run --release -p uke-ingestor -- run --source rrl --limit 1000)
```

Record in the change/PR:

| Metric | Baseline | New, `--limit 1000` | New, full RRL |
| --- | --- | --- | --- |
| Wall time (s) | | | |
| `rows_read` | | | |
| Rows/s (`rows_read / wall time`) | | | |
| `batch_size` | 500 | 500 | 500 |
| Stations after run | | | |
| Channels after run | | | |

Get the final row counts with:

```sql
SELECT count(*) FROM stations;
SELECT count(*) FROM station_channels;
```

Success criteria:

- `run --source rrl --limit 100` ends `SUCCEEDED` with `phase = 'DONE'`,
  `rows_processed = rows_total`, and `rows_processed <= rows_read`.
- The full `run --source rrl` completes without manual interruption and the
  panel shows increasing `rows_processed` and a recent `last_progress_at`.
- No run is marked stalled while a normal batch is under 2 minutes; `DOWNLOAD`
  and `PARSE` are never marked stalled.
- `batch_size` `1`, `2`, and `500` produce identical final station, channel,
  source, and history state for pipeline input (covered by `tests/db.rs` in
  `backend/crates/uke-ingestor`, not the acceptance suite).
- `CONFIRMED_DEAD`, `EXPIRED`, reactivation, and expiry behavior are unchanged.

## Verification

Use the read-only Phase 0 check against the database the ingestor writes to:

```bash
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f scripts/verify-ingest-phase0.sql
```

It fails unless the newest successful migration version is `18` or newer. It
then prints:

- the latest successful run per source and dataset, with
  `rows_skipped`/`rows_deduplicated`;
- `network_sites` grouped by `network_type` and `site_category`;
- counts of network sites with a `NULL` location, grouped by source type,
  network type, and site category;
- the 20 most recent runs with phase and counters;
- the expected ten sources with `last_success`, the latest attempt status, and
  `failed_runs_7d`.

After a fresh deployment `last_success` is legitimately `NULL` for a source
that has not run yet, and the counters are `NULL` for runs recorded before
migration 0018. Treat a missing `last_success` after the source's first
successful run as a finding.

The database acceptance test covers the same database contract end to end,
including a GSM-like site with no coordinates, a non-default `site_category`,
and a duplicate row reported through `rows_deduplicated`:

```bash
(cd backend && DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
  cargo test -p uke-ingestor --test acceptance -- --ignored)
```

## Rollout

Deploy in this order; do not start a full ingest before the limited run passes.

1. **Migration 0018** — run the `rf-migrate` one-off job
   (`sqlx migrate run --source /app/migrations`) or `sqlx migrate run` against
   staging. Confirm `0018_ingest_quality_and_site_category.sql` is applied and
   `scripts/check-schema.sql` passes. The migration is additive: it adds
   nullable counters and a defaulted site category, with no table rewrite.
2. **API 18** — deploy the API that expects `EXPECTED_SCHEMA_VERSION = 18`.
   `/ready` must return `200` with
   `{"status":"ready","db":"ok","redis":"ok"}`; the response does not include
   the schema version. Confirm `0018` from the migration job output or with
   `SELECT max(version) FROM _sqlx_migrations WHERE success`.
3. **New ingestor** — deploy the Phase 0 image and retag it for the host
   timer.
4. **Limited run** — `run --source rrl --limit 100`; verify `phase`,
   `rows_processed`, and `DONE` in `/admin/ingest-runs`.
5. **Phase 0 sources** — run `gsm` and `pkp` first, then the parser-fixed
   sources `pwp`, `radio`, `tv`, `airport`, and `registry`. Check that GSM
   wrote `site_category = 'BTS'` rows, `IOT` sites appear when an IOT900
   workbook is present, and the counters are populated (including zero).
6. **Full run** — run `--all --skip-invalid`. Warnings are expected for
   coordinate-less rows; a `FAILED` source must still be understood and fixed.
7. **Verify** — run `scripts/verify-ingest-phase0.sql`; all ten sources should
   have `last_success`, the raw UKE BTS subtotal should be greater than zero,
   and recent runs should show populated counters. Check the raw BTS map layer
   and popup; the derived BTS połączone layer additionally needs a successful
   `bts-matcher` run.
8. **Cleanup** — repair or remove the stopped `rf-ingestor` resource; confirm
   `rf-migrate` is not needed as a permanent application.
9. **Admin password** — rotate the admin password after the rollout.

Watch the container logs and the panel during steps 4–7. A run that skipped
rows still completes under `--skip-invalid`, but it does not expire missing
rows; review the skipped-row issue before treating the snapshot as complete.

## Rollback

Migrations 0017 and 0018 are additive. Application rollback does not require
reversing the schema.

- **Old ingestor keeps writing.** An ingestor-16 binary still writes data, but
  its completed runs leave `phase = 'DOWNLOAD'`, `rows_processed = 0`, and
  `rows_total` unset. The API normalizes legacy `SUCCEEDED` runs without a
  recorded total: `DOWNLOAD` becomes `DONE` and `rows_processed = rows_read`, so
  the panel does not misreport them. Runs that did record a prepared total are
  never rewritten. Stored rows are not modified.
- **Rollback to the pre-Phase-0 ingestor.** An ingestor-17 binary does not read
  or write the quality counters and leaves them `NULL`; it also omits
  `site_category` on insert, so the database default `BTS` applies. That is
  acceptable for a rollback window and does not require a schema change. An
  API 17 binary also tolerates the extra columns. The older image also lacks
  the Phase 0 parser fixes, so expect the IOT900/PLK discovery failures and
  coordinate-less row skips to return until the Phase 0 image is restored.
- **New ingestor is the problem.** Stop it and deploy the previous image. Data
  and migrations 0017/0018 stay in place.
- **Batching is the problem.** Switch to `--batch-size 1` without changing the
  image. The writer must behave correctly at 1; this is also the regression
  setting for batch equivalence.
- **Progress reporting is the problem.** `ProgressReporter` is best effort and
  must never fail an ingest. Check the `ingest progress` log lines first. A
  temporary patch can omit `with_progress` from the pipeline, but that removes
  panel visibility and is not a normal rollback.
- **Schema rollback.** Do not reverse migration 0017 or 0018 in production
  without a verified backup. The added columns and index are additive; the API
  and older ingestor tolerate them.
