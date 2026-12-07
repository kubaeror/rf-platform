# Phase C11b — UKE DVB-T/T2 Permits Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ingest the official UKE DVB-T/T2 permit snapshot (dane.gov.pl dataset 994) into the existing `broadcast_*` tables and expose a current DVB network/multiplex/site/transmitter map and list, with 5G Broadcast stored but excluded from the DVB surface.

**Architecture:** Generalize the reviewed C11a UKE broadcast adapter into one shared engine with a DAB profile and a DVB profile. The DVB worker discovers the newest ZIP in dataset 994, parses `pozwolenia_ntc_r` and `_h` (CP1250), merges the decision timeline, and upserts the same `broadcast_*` tables. The API gains a `{service}` path segment (`dab`/`dvb`) and a second MVT layer; the frontend gains a DVB layer and list without changing DAB behaviour.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, zip, csv, encoding_rs, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C11), research `/tmp/opencode/research/phase-c/c11/REPORT.md`, C11a plan `docs/superpowers/plans/2026-12-05-phase-c11a-uke-dab.md`.

## Global Constraints

- Source `UKE_DVB`, worker `uke-dvb-worker`, `enabled=true`, `license_status='approved'`, CC BY 4.0.
- Attribution: `Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.`
- Dataset `994`, resources `https://api.dane.gov.pl/1.4/datasets/994/resources?per_page=100`, ZIP `wykaz_pozwolen_telewizja.zip`, entries `pozwolenia_ntc_{r,h}_*.csv`.
- Discovery daily (`refresh_interval_secs=86400`, `daily_budget=4`); worker loop monthly (`2592000s`); retry `86400s`; stale `5184000s` (matches `UKE_DAB`; research's 35-day value is a future tightening).
- Never write `stations`, `station_channels`, `station_sources`, `station_history`, `network_sites`.
- Never infer ONID/NID/TSID/SID/LCN/EId; official ID columns stay null.
- DVB only in this plan. `5G Broadcast - eksperyment` is stored with `standard='5G_BROADCAST'` and `system='5G Broadcast'`, but excluded from DVB JSON/MVT/UI by default. RDS, EmiMaps, KRRiT automation, and DAB changes are out of scope.
- `MUX8` is VHF 7 MHz, `DVB-T/T2`; all other DVB multiplexes are UHF 8 MHz. Use the source frequency and bandwidth; never compute frequency from the channel number.
- `MUX Litwa` is `scope='cross_border'`; `MUXL*` is local; `DVB-T2 eksperyment` is experimental.
- Schema 35; counts 35 sources / 24 workers / 24 data_status.
- One worker per source; no shared multi-source process. Tests never call the live network.
- DAB behaviour, API responses, UI, and tests from C11a must remain unchanged except for the deliberate generalization named in the tasks.

## Review Focus

- **DAB regression after the shared-engine refactor:** parser/merge/sync counts, revocation, history, and the production budget test must pass unchanged.
- **`_R` is not complete:** DVB `_H` has 712 active rows and one `Uchylenie` (MUX8); union `_R` + `_H`, apply the revocation, and select by validity/decision.
- **5G exclusion:** 5G rows stay in the database and must not leak into DVB summary/networks/sites/MVT/UI counts.
- **Bandwidth:** MUX8 7 MHz VHF must not be treated as an 8 MHz UHF channel; store the source bandwidth per multiplex/transmitter.
- **Source scoping:** a DVB endpoint must never return DAB rows, and site/network detail by ID/key must be scoped to the requested service.
- **Local/cross-border flags:** `MUXL*` local, `MUX Litwa` cross-border, `DVB-T2 eksperyment` experimental; these drive the map legend and list filters.

---

### Task 1: Migration 0035, UKE_DVB seeds, schema 35 contract

**Files:**
- Create: `backend/migrations/0035_phase_c11b_uke_dvb.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 35`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`, `scripts/check-db-roles.sh` only if counts/allowlists change, tests `sources.rs`, `workers.rs`, `data_status.rs`
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`

**Interfaces:**
- `broadcast_networks_standard_chk`: `standard IN ('DAB', 'DVB-T2', 'DVB-T', 'DVB-T/T2', '5G_BROADCAST')`.
- `broadcast_transmitters_system_chk`: `system IN ('T-DAB', 'DVB-T2', 'DVB-T', 'DVB-T/T2', '5G Broadcast')`.
- Seed source `UKE_DVB` (`EXTERNAL_STATIC`, `CC BY 4.0`, exact attribution above, `FREE_NO_KEY`, `https://dane.gov.pl/pl/dataset/994`, `approved`, `MONTHLY`, `86400`, `4`, `5184000`, `HIGH`).
- Seed worker `uke-dvb-worker` (`UKE_DVB`, `BROADCAST`, `BROADCAST`, `FETCH_SYNC`, `HTTP_ZIP`, `service`/`interval`, dataset 994 resources URL, `2592000s`, priority `50`, enabled, network yes, secrets no, retention `3650`).
- Seed `source_freshness` (`UKE_DVB`, `MONTHLY`).
- No new tables/grants; `rf_api` loop/worker DSN pattern; no `rf_live`.
- Counts: sources 35, workers 24, data_status 24.

- [ ] **Step 1: Write migration 0035 and seeds.**

Drop/recreate the two checks with `ALTER TABLE ... DROP CONSTRAINT ...; ALTER TABLE ... ADD CONSTRAINT ...;` using the exact allowed lists. Keep the DAB rows valid. Add the source, worker, and freshness seeds with `ON CONFLICT DO NOTHING`.

- [ ] **Step 2: Update schema/constraint contracts and counts.**

In `check-schema.sql`, replace the C11a exact `standard='DAB'` / `system='T-DAB'` assertions with exact deparse assertions for the two allowed lists above, and add checks for the `UKE_DVB` source, worker, and freshness rows. In `check-constraints.sql`, add one negative insert for an unknown standard and one for an unknown system. Update the three count tests and the documented counts to 35/24/24.

- [ ] **Step 3: Update docs.**

README: migration 0035/schema 35, `UKE_DVB`, worker, attribution, 5G exclusion. `deploy/coolify.md`: migration list, `rf-uke-dvb-worker` (`WORKER_SOURCE=uke-dvb`), no secrets, first-run checks. Restore drill: schema 35 and expected `broadcast_*` tables (no new tables, but include the DVB source in the source count).

- [ ] **Step 4: Verify on a fresh schema-35 DB.**

Run: `bash scripts/check-schema.sh` (or the repository equivalent), `bash scripts/check-constraints.sh`, role bootstrap/check, and the `sources`, `workers`, `data_status` tests. Expected: all pass; 35/24/24.

- [ ] **Step 5: Commit.**

```bash
git add backend/migrations/0035_phase_c11b_uke_dvb.sql backend/crates/api-server/src/lib.rs scripts tests README.md deploy/coolify.md docs/runbooks/restore-drill.md
git commit -m "feat(db): add UKE DVB-T/T2 broadcast source"
```

---

### Task 2: Share the UKE broadcast adapter (DAB behaviour unchanged)

**Files:**
- Rename/generalize: `backend/crates/worker-runtime/src/sources/uke_dab.rs` → `uke_broadcast.rs`
- Create: `backend/crates/worker-runtime/src/sources/uke_dab.rs` (thin DAB wrapper)
- Modify: `backend/crates/worker-runtime/src/sources/mod.rs`, `run.rs`
- Test: existing `tests/uke_dab.rs`, `tests/uke_dab_run.rs` must pass without changing their assertions

**Interfaces:**
- `pub enum BroadcastKind { Dab, Dvb }`
- `pub struct BroadcastProfile { pub source_key: &'static str, pub license: &'static str, pub attribution: &'static str, pub resources_url: &'static str, pub user_agent: &'static str, pub zip_prefix: &'static str, pub title_prefix: &'static str, pub dataset_label: &'static str, pub default_bandwidth_hz: i32, pub kind: BroadcastKind }`
- `impl BroadcastProfile`: `provenance() -> Value`, `network_key(&self, label: &str) -> String`, `scope_for_key(&self, key: &str) -> &'static str`, `is_experimental(&self, status: &str, label: &str) -> bool`, `canonical_system(&self, raw: &str) -> Result<String>`, `standard_for_system(&self, system: &str) -> &'static str`.
- `pub const DAB_PROFILE: BroadcastProfile` (source `UKE_DAB`, license/attribution from C11a, dataset 723, `pozwolenia_dab`, title prefix `wykazy pozwole`, label `UKE DAB+`, bandwidth 1_536_000, `BroadcastKind::Dab`).
- Generic engine functions take `&BroadcastProfile`: `select_latest_resource`, `parse_zip`, `parse_csv`, `merge_reports`, `sync`, `run_at`.
- `NetworkDraft` gains `standard: String`; `sync` binds it instead of the hardcoded `'DAB'`.
- `DabRow`/`DabResource` are renamed to `PermitRow`/`UkeResource`; the DAB wrapper re-exports the existing names so C11a tests keep their imports.

- [ ] **Step 1: Extract the profile-driven engine.**

Move the current module to `uke_broadcast.rs`. Replace every `SOURCE`, `LICENSE`, `ATTRIBUTION`, `RESOURCES_URL`, `USER_AGENT_VALUE`, `DAB_BANDWIDTH_HZ`, `TITLE_PREFIX`, and literal `"UKE DAB"` error/label with `profile.*`. Pass `profile` into discovery, parsing, merging, network/multiplex/site building, sync, and `run_at`. Keep the source-row JSON and Hebrew/CSV behaviour byte-identical.

- [ ] **Step 2: Preserve the DAB wrapper.**

`uke_dab.rs` defines `pub const PROFILE: BroadcastProfile = DAB_PROFILE;` and thin wrappers with the C11a signatures:
`parse_csv(bytes, origin)`, `parse_zip(bytes)`, `select_latest_resource(body)`, `merge_reports(reports, as_of)`, `run(pool, policy)`, `run_at(pool, policy, now)`. Re-export `MergedSnapshot`, `TransmitterDraft`, `normalize_voivodeship`, and the report/resource types used by tests. `run.rs` keeps `sources::uke_dab::run_at(...)`.

- [ ] **Step 3: Run the C11a suite unchanged.**

Run: `cargo test -p worker-runtime --test uke_dab`, `cargo test -p worker-runtime --test uke_dab_run -- --ignored`, `cargo test -p worker-runtime`, `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`. Expected: all pass with the same counts and decisions as C11a.

- [ ] **Step 4: Commit.**

```bash
git add backend/crates/worker-runtime/src/sources backend/crates/worker-runtime/src/run.rs
git commit -m "refactor(worker): share UKE broadcast adapter"
```

---

### Task 3: UKE DVB profile, parser, merge, sync, and worker wiring

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/uke_dvb.rs`
- Create tests: `tests/uke_dvb.rs`, `tests/uke_dvb_run.rs`
- Create fixtures: `tests/fixtures/phase_c11b/dvb.zip` (the 2026-11-30 dataset-994 ZIP), `dvb_edge_r.csv`, `dvb_edge_h.csv`
- Modify: `backend/crates/worker-runtime/src/sources/mod.rs`, `run.rs`, `main.rs`
- Modify: `backend/crates/worker-runtime/Cargo.toml` only if a dependency is missing (it should not be)

**Interfaces:**
- `pub const PROFILE: BroadcastProfile = DVB_PROFILE` (source `UKE_DVB`, license/attribution above, dataset 994, `pozwolenia_ntc`, title prefix `wykazy pozwole`, label `UKE DVB-T/T2`, default bandwidth 8_000_000, `BroadcastKind::Dvb`).
- DVB `network_key` mapping: `MUX1`→`dvb:mux1`, `MUX2`→`dvb:mux2`, `MUX3`→`dvb:mux3`, `MUX4`→`dvb:mux4`, `MUX6`→`dvb:mux6`, `MUX8`→`dvb:mux8`, `MUXL1`→`dvb:muxl1` … `MUXL7`→`dvb:muxl7`, `MUX Litwa`→`dvb:mux-litwa`, `5G Broadcast - eksperyment`→`dvb:5g-broadcast-eksperyment`, `DVB-T2 eksperyment`→`dvb:dvb-t2-eksperyment`; unknown labels use `dvb:` + `slug(label)` and are logged.
- DVB `scope_for_key`: `dvb:mux-litwa`→`cross_border`; key contains `eksperyment`→`experimental`; key starts with `dvb:muxl`→`local`; else `national`.
- DVB `canonical_system`: case-insensitive `DVB-T2`, `DVB-T/T2`, `DVB-T`, `5G Broadcast`; anything else fails the row.
- `standard_for_system`: `DVB-T2`→`DVB-T2`, `DVB-T/T2`→`DVB-T/T2`, `DVB-T`→`DVB-T`, `5G Broadcast`→`5G_BROADCAST`.
- `WorkerSource::UkeDvb` → worker `uke-dvb-worker`, source `UKE_DVB`, CLI `uke-dvb`, interval `2592000s`, retry `86400s`.
- Snapshot expectations at `as_of=2026-12-05` from the full fixture: 731 unique source rows, 14 networks, 632 sites, 654 selected transmitters, 650 current. The 654 is reconciled as 634 active decision groups + 4 expired-only groups + 16 extra antenna rows; the naive 662 included 8 superseded validity windows that are dropped per research §4.3. 5G contributes 1 network and 3 rows and is excluded only at the API/UI layer. If the implementation's count differs, stop and reconcile the merge logic against the research, then pin the actual count in the report and tests.

- [ ] **Step 1: DVB parser/fixture tests RED.**

Add the full ZIP and edge CSVs. Tests must cover CP1250/headers, decimal comma, DMS, 8 MHz UHF vs 7 MHz VHF MUX8, `DVB-T/T2`, `DVB-T`, `5G Broadcast`, MUX Litwa, MUXL local, a revocation, a partial revocation, an experimental target plus a regular decision at the same site/mux, duplicate antenna rows, and out-of-Poland/invalid coordinates. Run the DVB parser test and confirm it fails for the missing profile/functions.

- [ ] **Step 2: Implement the DVB profile and wrappers GREEN.**

Add `uke_dvb.rs` with the C11a wrapper signatures. Ensure `build_networks` stores the dominant system's standard per network (MUX8 → `DVB-T/T2`), while each transmitter keeps its own canonical system. `MUX Litwa` is cross-border; `MUXL*` local; `DVB-T2 eksperyment` experimental.

- [ ] **Step 3: DB sync tests RED/GREEN.**

Add ignored tests using a scratch DB: first ingest, idempotent re-run (`changed=0`), history on row change, >50% drop guard with the real 654/650 snapshot, production-seed budget (daily retry, monthly loop), no UKE regulatory writes, provenance in `raw`, and 5G/MUX8/MUX Litwa rows. Run `cargo test -p worker-runtime --test uke_dvb_run -- --ignored`.

- [ ] **Step 4: Wire the worker and run the full suite.**

Add `UkeDvb` to `WorkerSource`, `worker_name`, `source_key`, `interval`, `retry_interval`, `run_inner`, `parse_source`, and `sources/mod.rs`. Run the parser tests, the ignored DB suite, the full worker suite, fmt, and clippy.

- [ ] **Step 5: Commit.**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add UKE DVB-T/T2 sync"
```

---

### Task 4: Generic broadcast API service and DVB MVT

**Files:**
- Modify: `backend/crates/api-server/src/db/broadcast.rs`, `routes/broadcast.rs`, `models.rs`, `db/tiles.rs`, `routes/map.rs`
- Modify tests: `tests/broadcast.rs`, `tests/broadcast_tiles.rs`, `tests/common/broadcast.rs`
- Create tests only if a shared fixture file is clearer

**Interfaces:**
- `pub enum BroadcastService { Dab, Dvb }` with `source_key()`, `path()`, `exclude_5g_sql()` (`""` for DAB, `"AND n.standard <> '5G_BROADCAST'"` for DVB), `from_path(&str)` (`dab`/`dvb`, else `None`).
- Routes become `/api/v1/broadcast/{service}/summary|networks|networks/{key}|sites|sites/{id}`; unknown service → 404. Existing DAB URLs and payloads remain valid.
- `BroadcastDabSummary` → `BroadcastSummary` with an added `service: String`; all db functions take `BroadcastService`.
- DVB endpoints filter `n.standard <> '5G_BROADCAST'`. `get_network`/`get_site` also scope by service; a DVB ID/key on the DAB route is 404.
- DVB summary expectations at the full fixture: 13 visible networks (14 stored), 93 multiplex layers (91 current), 629 sites (628 with current transmitters), 647 current transmitters. Assert these exact values in the DVB tests and record the stored 5G rows separately.
- MVT: keep `broadcast_sites` as the DAB layer; add `TileLayer::BroadcastDvbSites` mapped to `broadcast_dvb_sites`, whose `ST_AsMVT(..., 'broadcast_dvb_sites', ...)` uses the same properties (`site_id`, `external_id`, `name`, `voivodeship`, `transmitter_count`, `network`, `block`, `erp`) and the DVB source gate. Both are current-only and reject `as_of`/`category`.

- [ ] **Step 1: API tests RED.**

Add DAB regression assertions (same URLs/counts) and DVB tests for unauthenticated 401, summary counts, network list/detail, site filters/detail, service scoping, 5G exclusion, and disabled/pending/approved gate states. Add MVT tests for DVB tile properties, gate states, empty tile, and `as_of`/`category` rejection.

- [ ] **Step 2: Parameterize db queries and routes GREEN.**

Replace hardcoded `'UKE_DAB'` with a bound `$1` source key (or a trusted enum fragment for the optional 5G predicate). Keep the existing order/pagination and `raw` exclusion. Parse the service path segment once per handler. Update the frontend-facing `BroadcastSummary` type in Task 5.

- [ ] **Step 3: Verify.**

Run the focused broadcast tests, the full `api-server` suite, the ignored API DB suite, fmt, and clippy. Expected: all existing DAB tests pass with the same counts; DVB tests pass with the exact counts above.

- [ ] **Step 4: Commit.**

```bash
git add backend/crates/api-server
git commit -m "feat(api): add UKE DVB-T/T2 broadcast endpoints"
```

---

### Task 5: DVB map layer, popup, and open-data list

**Files:**
- Create: `frontend/src/features/broadcast/dvb.ts`, `useDvb.ts`, `DvbList.tsx`, tests `dvb.test.ts`, `DvbList.test.tsx`
- Create shared parts: `frontend/src/features/broadcast/BroadcastListParts.tsx` (extract `Summary`, `Pagination`, `SearchField`, `FilterSelect`, `SitesTable` from `DabList.tsx`; keep DAB output/tests unchanged)
- Modify: `frontend/src/features/map/mapConfig.ts`, `mapSources.ts`, `mapLayers.ts`, `MapView.tsx`, `LayerToggles.tsx`, `stores/ui.ts`
- Modify: `frontend/src/features/open-data/OpenDataPage.tsx`, `types/api.ts`, `DabList.tsx`, and tests `map.test.tsx`, `open-data.test.tsx`, `DabList.test.tsx`

**Interfaces:**
- `BroadcastSummary`/`BroadcastNetwork`/`BroadcastSite`/`BroadcastTransmitter` types gain `service` only on the summary; comments become service-neutral.
- `DVB_ATTRIBUTION` is the exact Global Constraints string; `DVB_LICENSE='CC BY 4.0'`; `DVB_SOURCE_URL='https://dane.gov.pl/pl/dataset/994'`; `DVB_SOURCE_LINK_LABEL='dane.gov.pl — zbiór 994'`; `DVB_LAYER_LABEL='Telewizja DVB-T'`.
- `dvbNetworkScope(label)`: `MUX LITWA`→`cross_border`, contains `EKSPERYMENT`→`experimental`, starts with `MUXL`→`local`, starts with `MUX`→`national`, else `unknown`.
- `DVB_SCOPE_COLORS = { national: '#0ea5e9', local: '#84cc16', experimental: '#f472b6', cross_border: '#a78bfa', unknown: '#94a3b8' }`; legend entries for each scope.
- `DVB_SCOPE_COLOR_EXPRESSION`: nested `case` conditions, never spread; experimental wins, then cross-border, local, national. Validate with `createExpression(..., 'circle-color', COLOR_PROPERTY_SPEC)` and evaluate `MUX3`, `MUXL1`, `DVB-T2 EKSPERYMENT`, `MUX LITWA`, and a mixed site.
- `useDvbSummary`, `useDvbNetworks`, `useDvbSites` hit `/api/v1/broadcast/dvb/*`.
- `DvbList` shows `Telewizja DVB-T`, filters voivodeship/network/scope, stale badge, exact attribution, and the `dane przetworzone` note. 5G is absent because the API excludes it.
- Map: `CONFIG.broadcastDvbSites = 'broadcast_dvb_sites'`; `showBroadcastDvbSites: false`; circle layer `broadcast-dvb-sites-circles`; popup fetches `/api/v1/broadcast/dvb/sites/{id}` for frequency/system/bandwidth/polarization/validity; missing ERP is an em dash.
- Open-data tab: `value="dvb"`, label `Telewizja DVB-T`, rendering `DvbList`.

- [ ] **Step 1: Tests RED.**

Add pure tests for DVB scope classification, legend, expression parse/evaluate, attribution literal, popup formatting, list filters/overflow/stale/error, map source/layer/toggle wiring, and open-data tab. Run them and confirm the expected failures.

- [ ] **Step 2: Extract shared list parts and keep DAB green.**

Move the presentational components out of `DabList` with props that reproduce the current DAB output exactly. Run `DabList.test.tsx` and `map.test.tsx`; no DAB assertion changes allowed.

- [ ] **Step 3: Implement DVB page/list/layer GREEN.**

Add the DVB constants, hooks, list, map source/layer/toggle/popup, and open-data tab. Use the API's `network` labels for filtering; do not invent 5G entries. Add the exact attribution to every DVB surface.

- [ ] **Step 4: Verify the frontend.**

Run focused tests, `npm test -- --run`, `npm run typecheck`, `npm run lint`, `npm run build`, and the bundle-size check. Expected: all pass; DAB tests unchanged; new DVB tests pass.

- [ ] **Step 5: Commit.**

```bash
git add frontend/src
git commit -m "feat(ui): add DVB-T/T2 broadcast layer"
```

---

### Task 6: Docs, full gates, PR, merge, deploy

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`, `docs/superpowers/plans/2026-12-05-phase-c11a-uke-dab.md` only if a cross-reference is needed
- Modify: Phase C plan/ledger under `.superpowers/sdd/`

**Interfaces:**
- Docs: source/licence/attribution, `_r`+`_h` merge, no inferred IDs, monthly cadence with daily retry, 5G stored-but-excluded, MUX8 7 MHz, MUX Litwa cross-border, no EmiMaps/RDS/KRRiT automation.
- Deploy: migration 0035, API/frontend, `rf-uke-dvb-worker` (`WORKER_SOURCE=uke-dvb`), no secrets. DAB worker unchanged.
- Post-deploy checks: 13 visible DVB networks, ~629 sites, 647 current transmitters, 5G absent from the DVB layer/list, UKE `stations`/`network_sites` counts unchanged, DAB counts unchanged.

- [ ] **Step 1: Update docs and ledger; commit `docs: document Phase C11b UKE DVB-T/T2`.**
- [ ] **Step 2: Run full local gates:** backend fmt/clippy/unit + ignored DB suites, frontend tests/typecheck/lint/build, docs checks, fresh schema-35 schema/constraints/roles. Fix only C11b regressions.
- [ ] **Step 3: Push, open a PR against `Master`, and watch CI.** Do not merge until green.
- [ ] **Step 4: Merge, deploy migration/API/frontend, then create `rf-uke-dvb-worker` with `WORKER_SOURCE=uke-dvb` and verify the first run and the post-deploy checks above.**
