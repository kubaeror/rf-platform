# Step 4 API + RF Handoff — merged to Master

## Current state

- **Repository:** `/home/ubuntu/rf-platform`
- **Branch:** `Master`
- **Merge commit:** `7372959` — `merge: add api server and rf engine step 4`
- **Base before Step 4:** `8bca7e9` — `merge: add uke ingestor step 3`
- **Final pre-merge commit:** `a9c3723` — `fix: harden login rate-limit ip and final review findings`
- **Step 4 branch:** `step4-api-rf`, merged and retired
- **Plan:** `/home/ubuntu/.opencode/plan/2026-10-27-step4-api-rf.md`
- **Deferred register:** `docs/superpowers/plans/2026-11-03-deferred-register.md`

Step 4 is complete: all 12 tasks, the final whole-branch review, and its fixes
landed before the merge. This document records the merged state; it is not a
resumption checklist.

## Progress

| Task | Scope | Commit(s) | State |
| --- | --- | --- | --- |
| 1 | RF engine propagation + CHIRP | `a9d681a` | complete, review clean |
| 2 | API config/errors/auth primitives | `7180697` | complete, review clean |
| 3 | Auth/admin/seed CLI | `7f1a905`, `5c80d19` | complete after 3 Important fixes |
| 4 | State-history migration + ingestor GUC | `35a97d3` | complete, review clean |
| 5 | State-history backfill CLI | `c67bce7`, `1932c32` | complete after 2 Important fixes |
| 6 | Station list/detail/history | `27af6e9` | complete, review clean |
| 7 | Authenticated MVT tiles | `0ddf6c3`, `8a66135`, `30f042d`, `bad37f6` | complete after 3 Important tile fixes |
| 8 | Channel scanner with link budget | `69ae400` | complete, review clean |
| 9 | Station-to-point LOS | `c60288f` | complete, review clean |
| 10 | CHIRP export | `63edcbe` | complete, review clean |
| 11 | Admin ingest-run status | `9710551` | complete, review clean |
| 12 | Integration, smoke, CI, docs | `e2944ab`, `0c8024a`, `a9c3723` | complete after final-review fixes |

Merge: `7372959` (`merge: add api server and rf engine step 4`).

## What shipped

- **Auth and admin:** session auth with HttpOnly cookie + CSRF, Argon2 password
  hashing, login rate limiting from the trusted proxy hop, admin user
  management (create/edit/reset/deactivate), and the `admin`/seed-admin CLI.
  Every route requires a session except `/health`, `/ready`, and login.
- **Historical state:** migration `0007_state_history.sql` adds station,
  channel, and network-site state history plus the ingestor GUC/triggers; the
  `admin backfill-state` CLI rebuilds history. Time travel is exact from `0007`
  onward; earlier network-site history is backfilled current-only.
- **Stations:** list/search with bbox and filters, detail with channels and
  provenance metadata (never `raw`), and dated history diffs.
- **Map:** authenticated MVT tiles for `stations`, `links`, and `network_sites`,
  current and historical. The Step 4 tiles did not carry cache validators;
  Step 5 added strong ETags and per-layer cache headers.
- **RF:** channel-centric scanner with free-space link budget and audibility,
  station-to-point LOS with curvature/Fresnel result, and CHIRP CSV export.
- **Operations:** read-only admin ingest-run status, `make smoke` coverage for
  login/MVT/scan, CI Redis and API DB tests, and Coolify deployment docs. All
  Coolify deploys remain manual; no auto-deploy or webhook was added.

## Verification

The Task 12 gate on the final Step 4 branch covered:

```bash
cd backend && cargo test --workspace
cd backend && cargo fmt --all --check
cd backend && cargo clippy --workspace --all-targets -- -D warnings
cd backend && DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
  REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server -- --ignored
bash -n scripts/smoke.sh scripts/seed-admin.sh
shellcheck scripts/smoke.sh scripts/seed-admin.sh
python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml'))"
make smoke
```

Result at merge time: all green; `make smoke` printed `smoke ok`. The final
whole-branch review findings were fixed in `a9c3723` (trusted-proxy
`X-Forwarded-For` handling, password-hash error detail, schema/constraint
coverage, and historical live-row comments) before `7372959` merged.

Step 5 later re-ran `cargo test --workspace` on the merged `Master` tree and
confirmed the Step 4 backend prerequisites it consumed (MVT cache headers, LOS
`channel_key`, and scanner-matching CHIRP filters).

## Environment

- Local PostGIS for DB tests: `postgres://rf:rf_dev_password@localhost:5433/rf_platform`
  (`rf-postgis-test`). Port `5432` may be an unrelated listener.
- Redis: `redis://127.0.0.1:6379`.
- DB/Redis tests are `#[ignore]`; run them explicitly.
- The repository uses a gitignored `.env`; pass `DATABASE_URL`/`REDIS_URL`
  directly when running the ignored suites.
- `pdftotext` is not installed on the local host; it is not needed for the
  Step 4 API tests. CI installs `poppler-utils` for the ingestor suite.

## Rulings and notes carried forward

- `admin create` uses only `DATABASE_URL`; `serve` uses full `ApiConfig`.
- Test state reads `REDIS_URL` (fallback 6379); DB tests use 5433 locally.
- Deactivating a user deletes their sessions; reactivation does not restore old
  cookies.
- State-history triggers record multiple rows per snapshot; readers take the
  newest `(snapshot_date, id)`.
- Historical station/channel state is exact from `0007` onward; network-site
  history is exact from `0007` onward and backfilled current-only before it.
- MVT uses `ST_Transform(...,3857)` because `ST_TileEnvelope` is 3857 while the
  live geometry is 4326; the plan's literal SQL mixed SRIDs.
- The MVT route is registered without the suffix and accepts `.mvt` on the `y`
  segment.
- Historical scans and tiles anchor on the live `stations` row. A station
  deleted from live disappears from historical scans/tiles even though its
  state rows remain, while the historical list/detail can still time-travel it.
  This asymmetry is documented in `db/scan.rs` and `db/tiles.rs`; revisit it
  with any station-deletion policy.
- No community data, live feeds, watchdogs, DEM, reference-channel map layer,
  network-site detail endpoint, or frontend shipped in Step 4.

## Known limitations and deferred findings

All deferred Step 4–6 findings are tracked with exactly one status in
`2026-11-03-deferred-register.md`. The old Step 4 themes map as follows:

- **Auth timing/rate-limit hardening** — trusted-proxy IP handling and
  password-hash error detail were fixed in `a9c3723`; equalizing Argon2
  verification for unknown/inactive accounts was fixed in Task 1.6. See
  `2026-11-03-deferred-register.md`.
- **Duplicated SQL helpers** — fixed in Task 4.8; see
  `2026-11-03-deferred-register.md`.
- **Test-depth gaps** — `a9c3723` added schema/constraint coverage, and Task 4.9
  closed the named gaps with the residual risk recorded as accepted in
  `2026-11-03-deferred-register.md`.
- **Backfill metadata loss** — fixed in Task 4.9; see
  `2026-11-03-deferred-register.md`.
- **Historical source provenance is current-only** — accepted risk. Station and
  channel state time-travel; `station_sources` metadata does not.
- **MVT cache-header gaps** — fixed in Step 5 (strong ETag, per-layer
  `Cache-Control`, 304, JSON `no-store`). Weak/multi-value `If-None-Match` and
  `Vary` were fixed by Task 2.2; see `2026-11-03-deferred-register.md`.
- **`ApiConfig` secret Debug redaction** — fixed by Task 1.2; see
  `2026-11-03-deferred-register.md`.
- **BBox geography/GiST predicate** — fixed by Task 2.1; see
  `2026-11-03-deferred-register.md`.
- **Historical scan/tile live-row anchor** — accepted limitation pending a
  station-deletion policy; documented in code.

Do not use this handoff as an open to-do list; update the register rows instead.

## Useful commands

```bash
cd /home/ubuntu/rf-platform

# Backend
cd backend && cargo test --workspace
cd backend && cargo fmt --all --check
cd backend && cargo clippy --workspace --all-targets -- -D warnings
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
REDIS_URL=redis://127.0.0.1:6379 \
  cargo test -p api-server -- --ignored

# End-to-end smoke
cd /home/ubuntu/rf-platform && make smoke

# Docs and register
./scripts/check-docs.sh
git diff --check -- docs/superpowers/plans
```

## Compact checklist

1. Read this handoff and `2026-11-03-deferred-register.md`.
2. Step 4 is merged at `7372959`; do not reopen the `step4-api-rf` branch.
3. Run the API checks above against current `Master` when validating a change.
4. Record any new deferral in the register with a status and owner.
