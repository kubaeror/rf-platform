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
- `rows_total` — rows prepared for writing after validation, accumulation, and
  deduplication (`StationAccumulator`). It is `NULL` until `WRITE` starts and
  is not necessarily equal to `rows_read`.
- `rows_processed` — rows handled by completed write batches in this run. It is
  monotonic in normal production use, never exceeds `rows_total` (database
  check constraint), and for pipeline input satisfies
  `rows_processed <= rows_read`. A lowered `set_total` can reduce it: the
  reporter clamps accumulated progress to the new total so the database
  constraint still holds.
- `last_progress_at` — last time any phase or batch progress was written. It is
  set at run start, on every flush, and on finish/failure.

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
  prepared/total rows, progress bar, inserted/updated/expired counts, start and
  finish times, last progress, and the `Zawieszony` badge. Use the status and
  source filters to find a specific run. Backed by
  `GET /api/v1/admin/ingest-runs`.
- `/admin/data-status` — snapshot of database versions, summary counts, counts
  per source, active-only data quality, per-source freshness (stale badge),
  active `RUNNING` runs with phase/progress/stalled state, and live worker
  health. The full snapshot refreshes every 60 s; active imports poll every
  5 s. Backed by `GET /api/v1/admin/data-status`.

How to read a long run:

1. Open `/admin/data-status` and find the row under active imports.
2. Expect `DOWNLOAD`, then `PARSE`, then `WRITE`. Only `WRITE` should show a
   steadily increasing `rows_processed` / `rows_total`.
3. `last_progress_at` should advance as each write batch completes. A gap
   over 2 minutes is a stalled write, not a normal download or parse.
4. At the end the run disappears from active imports and appears as
   `SUCCEEDED` / `DONE` in `/admin/ingest-runs`, with
   `rows_processed = rows_total`.

SQL equivalent when the panel is unavailable:

```sql
SELECT id, source_type, dataset_id, snapshot_date, status, phase,
       rows_read, rows_total, rows_processed, rows_inserted, rows_updated,
       rows_expired, started_at, finished_at, last_progress_at, error
FROM ingest_runs
ORDER BY started_at DESC
LIMIT 20;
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

## Rollout

Deploy in this order; do not start a full ingest before the limited run passes.

1. **Migration 0017** — run the `rf-migrate` one-off job
   (`sqlx migrate run --source /app/migrations`) or `sqlx migrate run` against
   staging. Confirm `0017_ingest_progress.sql` is applied.
2. **API 17** — deploy the API that expects `EXPECTED_SCHEMA_VERSION = 17`
   and check `/ready` reports schema version 17.
3. **New ingestor** — deploy the new image and retag it for the host timer.
4. **Limited run** — `run --source rrl --limit 100`; verify `phase`,
   `rows_processed`, and `DONE` in `/admin/ingest-runs`.
5. **Full RRL** — `run --source rrl`; watch `/admin/data-status` until
   `DONE`.
6. **Remaining sources** — run `radiolink`, `pwp`, `radio`, `tv`, `amateur`,
   `airport`, `gsm`, `pkp`, and `registry` (or `run --all`, which runs them in
   the canonical order and seeds the PKP reference CSV after PKP succeeds).
7. **Cleanup** — repair or remove the stopped `rf-ingestor` resource; confirm
   `rf-migrate` is not needed as a permanent application.
8. **Admin password** — rotate the admin password after the rollout.

Watch the container logs and the panel during steps 4–6. A `FAILED` source must
be understood and fixed before the monthly timer is enabled.

## Rollback

Migration 0017 is additive. Application rollback does not require reversing
the schema.

- **Old ingestor keeps writing.** An ingestor-16 binary still writes data, but
  its completed runs leave `phase = 'DOWNLOAD'`, `rows_processed = 0`, and
  `rows_total` unset. The API normalizes legacy `SUCCEEDED` runs without a
  recorded total: `DOWNLOAD` becomes `DONE` and `rows_processed = rows_read`, so
  the panel does not misreport them. Runs that did record a prepared total are
  never rewritten. Stored rows are not modified.
- **New ingestor is the problem.** Stop it and deploy the previous image. Data
  and migration 0017 stay in place.
- **Batching is the problem.** Switch to `--batch-size 1` without changing the
  image. The writer must behave correctly at 1; this is also the regression
  setting for batch equivalence.
- **Progress reporting is the problem.** `ProgressReporter` is best effort and
  must never fail an ingest. Check the `ingest progress` log lines first. A
  temporary patch can omit `with_progress` from the pipeline, but that removes
  panel visibility and is not a normal rollback.
- **Schema rollback.** Do not reverse migration 0017 in production without a
  verified backup. The added columns and index are additive; the API and old
  ingestor tolerate them.
