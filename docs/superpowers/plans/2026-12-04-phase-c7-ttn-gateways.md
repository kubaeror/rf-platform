# Phase C7 — TTN / LoRaWAN Gateways Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the Packet Broker Mapper LoRaWAN gateway layer to the RF Platform, shipping **disabled/pending** until written data-reuse permission is obtained.

**Architecture:** One `worker-runtime` process per source (`WORKER_SOURCE=lorawan-gateways`) polls the public Packet Broker Mapper API, filters a 500 km Poland circle to the national bbox, scrubs contacts, and upserts a separate `lorawan_gateways` table. API/MVT read only when the source catalog row is `enabled` **and** `license_status='approved'`; the frontend exposes a default-off layer and a list tab.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, serde, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (Phase C extension C7), research evidence `/tmp/opencode/research/phase-c/c7/REPORT.md`.

## Global Constraints

- Free-only source: `https://mapper.packetbroker.net/api/v2/gateways`, no key, no auth.
- **Production gate: `enabled=false`, `license_status='pending'`.** No API/MVT row is exposed until both flip. Written permission must be recorded before enabling.
- Never write or merge into UKE `stations` / `network_sites`; the table is separate.
- Scrub `administrativeContact` / `technicalContact` unconditionally; never expose owner identity.
- One deployable worker per source; no shared multi-source process.
- Tests never call the live network; fixtures are static and anonymised.
- Every row carries source, licence, attribution, confidence, `first_seen_at`, `last_synced_at`.
- Schema bumps to 31; update `EXPECTED_SCHEMA_VERSION`, `check-schema.sql`, `check-constraints.sql`, counts, docs, and restore-drill schema references.
- Attribution: `Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.`
- Do not label the data "open data" or claim a CC licence.
- Do not expose a bulk export endpoint.

## Review Focus

- **Future/absent source fields:** missing `eui`, `online`, placement, or location must not crash the parser or invent values.
- **Duplicate physical gateways:** EUI is not unique; dedupe display by EUI but keep `pb:{netID}:{tenantID}:{id}` as the row key.
- **Partial sync safety:** any page/parse/count failure aborts before hide/retire; a source outage must not empty the map.
- **Privacy:** contacts must never reach `raw`, the API, or the UI.
- **Pending gate:** a disabled/pending source must yield 404/empty from API/MVT even if rows are inserted manually.

---

### Task 1: Migration, seeds, schema contract

**Files:**
- Create: `backend/migrations/0031_phase_c7_ttn.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 31`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`
- Modify: `scripts/bootstrap-db-roles.sh`, `scripts/check-db-roles.sh`
- Modify: `scripts/check-counts.sql` / counts tests as established
- Test: fresh schema-31 scratch DB plus `check-schema`/`check-constraints`

**Interfaces:**
- Creates `lorawan_gateways`:
  - `id bigserial PRIMARY KEY`
  - `external_id text NOT NULL UNIQUE` (`pb:{netID}:{tenantID}:{id}`)
  - `net_id char(6) NOT NULL`, `tenant_id text NOT NULL`, `gateway_id text NOT NULL`
  - `eui char(16)`, `cluster_id text`
  - `latitude double precision NOT NULL`, `longitude double precision NOT NULL`
  - `geom geography(Point,4326) NOT NULL`
  - `altitude_m double precision`, `altitude_known boolean GENERATED ALWAYS AS (altitude_m IS NOT NULL AND altitude_m <> 0) STORED`
  - `accuracy_m double precision`, `online boolean`, `antenna_placement text`,
    `antenna_count smallint`, `fine_timestamps boolean`
  - `frequency_plan text`, `frequency_plan_source text NOT NULL DEFAULT 'unknown'`
  - `source_updated_at timestamptz NOT NULL`, `first_seen_at timestamptz NOT NULL`,
    `last_synced_at timestamptz NOT NULL`
  - `hidden_at timestamptz`, `retired_at timestamptz`,
    `missing_count integer NOT NULL DEFAULT 0`
  - `raw jsonb NOT NULL`, `raw_hash text NOT NULL`, `attribution text NOT NULL`
  - constraints: latitude/longitude ranges, `net_id ~ '^[0-9A-F]{6}$'`,
    `eui ~ '^[0-9A-F]{16}$'` or null, `antenna_count > 0`, `external_id LIKE 'pb:%'`
  - indexes: unique `(net_id, tenant_id, gateway_id)`, `(eui)`, `(tenant_id)`,
    `(online)`, `(source_updated_at)`, `(hidden_at)`, `(retired_at)`, GiST `(geom)`
- Seeds `source_catalog`:
  - key `LORAWAN`, name `Packet Broker Mapper (LoRaWAN gateways)`,
    category `MESH_LORA`, auth `FREE_NO_KEY`, `enabled=false`,
    `license_status='pending'`, licence text `No explicit data-reuse licence; OpenAPI metadata Apache-2.0 only`,
    terms `https://www.thethingsindustries.com/docs/concepts/packet-broker/api/`,
    freshness `LIVE`, `refresh_interval_secs=10800`, `daily_budget=60`,
    `stale_after_secs=86400`, confidence `MEDIUM`, attribution from Global Constraints.
- Seeds `worker_catalog`: `lorawan-gateways` / `LORAWAN` / `LIVE_POLL` / `HTTP_JSON`,
  endpoint `https://mapper.packetbroker.net/api/v2/gateways`, `10800s`, priority 80,
  `enabled=false`, `needs_network=true`, `retention_days=30`.
- Seeds `source_freshness` (`LORAWAN`, `LIVE`).
- Grants: `rf_api` SELECT; worker runtime roles as established for external sources;
  do **not** grant write to `rf_live` (this is a worker-runtime source).
- `check-db-roles` must expect the new table for the correct role.

- [ ] **Step 1: Write the migration and seeds.**
- [ ] **Step 2: Update schema version and schema/constraint/count contracts.**
- [ ] **Step 3: Apply to a fresh scratch DB and run `check-schema` / `check-constraints`.**
- [ ] **Step 4: Run role bootstrap/check and count tests.**
- [ ] **Step 5: Commit** `feat(db): add LoRaWAN gateway source`.

---

### Task 2: Worker parser, sync, and visibility lifecycle

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/lorawan.rs`
- Create: `backend/crates/worker-runtime/tests/lorawan.rs`
- Create: `backend/crates/worker-runtime/tests/lorawan_run.rs`
- Create fixtures: `backend/crates/worker-runtime/tests/fixtures/pb_gateways_page1.json`,
  `page2.json`, `empty.json`, `details_contacts.json`, `error_400.json`,
  `error_429.txt`, `error_500.html`
- Modify: `backend/crates/worker-runtime/src/sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `pub struct PacketBrokerGateway { net_id, tenant_id, gateway_id, eui, cluster_id, updated_at, location: Option<Location>, antenna_placement, antenna_count, fine_timestamps, online }`
- `pub fn parse_gateways(body: &[u8]) -> Result<Vec<PacketBrokerGateway>>`
- `pub fn normalize_gateway(raw: &PacketBrokerGateway, now: DateTime<Utc>) -> Option<LorawanGateway>`
- `pub fn external_id(gateway: &PacketBrokerGateway) -> String` → `pb:{netID}:{tenantID}:{id}`
- `pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> Result<Option<RunStats>>`
- `WorkerSource::LorawanGateways` → worker `lorawan-gateways`, source `LORAWAN`,
  CLI `lorawan-gateways`, interval `10800s`, retry `3600s`.
- `SourceKind`/`run_inner` dispatch; `WORKER_SOURCE` parse.

**Rules:**
- GET `https://mapper.packetbroker.net/api/v2/gateways` with:
  `distanceWithin[latitude]=52.0`, `distanceWithin[longitude]=19.2`,
  `distanceWithin[distance]=500000`, `limit=1000`, `offset=0,1000,...`;
  max 10 pages; `User-Agent: rf-platform-lorawan/0.1`; 30 s connect / 60 s total;
  8 MB body cap; gzip accepted.
- Parse a **bare JSON array**; ignore unknown fields; skip rows missing
  `netID`, `tenantID`, `id`, or location; drop `administrativeContact` /
  `technicalContact` before `raw`.
- Filter to `lat 49.0..=54.9`, `lon 14.1..=24.2`; dedupe by `external_id`
  (last row wins) and count duplicates.
- Uppercase `net_id` and `eui`; validate net ID hex; `eui` optional.
- `source_updated_at = updatedAt` (label it "Source updated", never "last seen");
  `first_seen_at` preserved on conflict; `last_synced_at = now`.
- Infer `frequency_plan='EU_863_870'` with `frequency_plan_source='inferred_pl'`
  for rows inside the bbox; otherwise `null`/`unknown`.
- Sync: reserve budget once; abort on 400/401/403, honour `Retry-After` on 429,
  retry 5xx up to 3×. A complete sync requires all pages fetched, no parse
  errors, and row count ≥80% of the previous visible count (unless previous is 0).
  Empty first page aborts as a source outage.
- Only after a complete sync: seen rows clear `hidden_at`/`retired_at`/
  `missing_count`; unseen visible rows get `missing_count+1` and `hidden_at`;
  at `missing_count>=2` set `retired_at`. Reappearance clears all three.
- Never hide/retire on a failed or partial sync.
- Tests: complete/sparse rows, contact scrub, ID/EUI, bbox, duplicate boundary
  rows, pagination, empty page abort, 429/5xx, partial sync keeps visibility,
  first miss hides, second retires, reappearance clears, no-network mock.

- [ ] **Step 1: Write parser tests and fixtures; run them to fail.**
- [ ] **Step 2: Implement parser/normalizer; make parser tests pass.**
- [ ] **Step 3: Write DB sync tests; run them to fail.**
- [ ] **Step 4: Implement sync/lifecycle; make DB tests pass.**
- [ ] **Step 5: Wire `WorkerSource`, CLI, config, and worker catalog.**
- [ ] **Step 6: Run focused and full worker suites; commit** `feat(worker): add Packet Broker gateway sync`.

---

### Task 3: API and MVT with the pending gate

**Files:**
- Create: `backend/crates/api-server/src/db/lorawan.rs`
- Create: `backend/crates/api-server/src/routes/lorawan.rs`
- Create: `backend/crates/api-server/tests/lorawan.rs`
- Create: `backend/crates/api-server/tests/lorawan_tiles.rs`
- Modify: `backend/crates/api-server/src/db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`
- Modify: `backend/crates/api-server/src/db/tiles.rs`, `routes/map.rs`

**Interfaces:**
- `GET /api/v1/lorawan/gateways` with `q`, `bbox`, `online`, `tenant`,
  `placement`, `limit`, `offset`; returns `Page<LorawanGateway>`.
- `GET /api/v1/lorawan/gateways/{external_id}` returns one gateway or 404.
- `TileLayer::LorawanGateways` → `"lorawan_gateways"`; current-only; no `as_of`.
- MVT properties: `external_id`, `gateway_id`, `net_id`, `tenant_id`, `eui`,
  `online`, `antenna_placement`, `antenna_count`, `altitude_m`,
  `frequency_plan`, `frequency_plan_source`, `source_updated_at`.
- Visibility predicate used by list, detail, and MVT:
  `EXISTS (SELECT 1 FROM source_catalog sc WHERE sc.key='LORAWAN' AND sc.enabled AND sc.license_status='approved')`
  plus `hidden_at IS NULL AND retired_at IS NULL`.

**Rules:**
- `bbox=minLon,minLat,maxLon,maxLat`; reject malformed/inverted boxes and
  requests over a whole-country area cap (follow `parse_bbox` conventions).
- `limit` default 200, max 2000; stable pagination by `gateway_id`.
- Never select `raw` or contact fields.
- MVT uses the same pending gate and excludes hidden/retired rows.
- Tests: disabled→empty/404, approved→visible, hidden/retired excluded,
  bbox/online/tenant filters, detail 404, MVT layer gate, no raw/contacts.

- [ ] **Step 1: Write API tests against a seeded DB; run to fail.**
- [ ] **Step 2: Implement db/routes/models and wire the router.**
- [ ] **Step 3: Write MVT tests; run to fail.**
- [ ] **Step 4: Implement the tile layer and source-layer registration.**
- [ ] **Step 5: Run API/worker suites; commit** `feat(api): expose LoRaWAN gateways when approved`.

---

### Task 4: Frontend map layer and list

**Files:**
- Modify: `frontend/src/features/map/mapSources.ts`, `mapLayers.ts`, `MapView.tsx`,
  `LayerToggles.tsx`, `mapConfig.ts`, `map.test.tsx`
- Modify: `frontend/src/stores/ui.ts` (toggle default off)
- Create: `frontend/src/features/open-data/LorawanList.tsx` + test
- Modify: `frontend/src/types/api.ts`, open-data page/tabs, attribution footer

**Interfaces:**
- `CurrentTileLayer` adds `'lorawan_gateways'`, source ID `lorawanGateways`,
  MVT source URL `/api/v1/map/tiles/lorawan_gateways/{z}/{x}/{y}.mvt`.
- Toggle label `LoRaWAN` (default **off**), tooltip "Pending data-reuse permission".
- Map circles: green `online=true`, grey `online=false`, blue unknown; a
  low-zoom translucent footprint (true server-side clustering is deferred until
  the source is enabled); popup fields exactly from Task 3 (no owner/contact).
- List tab `LoRaWAN` with search, online/tenant/placement filters, source-updated
  age, attribution, and a "pending permission" banner when the API is empty.
- Do not render a layer control if the source is rejected; pending stays visible
  but off.

- [ ] **Step 1: Write map/list tests; run to fail.**
- [ ] **Step 2: Implement sources/layers/toggle/popup.**
- [ ] **Step 3: Implement the list tab and attribution.**
- [ ] **Step 4: Run frontend tests/typecheck/lint/build; commit** `feat(ui): add LoRaWAN gateway layer`.

---

### Task 5: Docs, deploy, and final gates

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `.env.example`,
  `docs/runbooks/restore-drill.md`, `docs/superpowers/plans/2026-12-04-phase-c-external-data.md`
- Modify: `scripts/check-docs.sh` if it pins schema/count values
- Modify: `.superpowers/sdd/2026-12-04-phase-c-external-data/progress.md` after deploy

**Rules:**
- Document the source as **disabled/pending**, exact permission needed
  (`ops@packetbroker.net`), no owner/contact exposure, and the inferred frequency plan.
- Deploy migration 0031. **Do not deploy a worker app while the source is
  disabled/pending** (matching OpenAIP and MeshCore). Once written permission is
  recorded and `LORAWAN` is flipped to enabled/approved, deploy a new
  `rf-lorawan-worker` from the `worker-runtime` image with
  `WORKER_SOURCE=lorawan-gateways`.
- Post-migration: confirm `/api/v1/lorawan/gateways` is empty/404 and the map
  toggle is off. No API/frontend deploy is required for data (UI ships with the branch).

- [ ] **Step 1: Update docs, env, restore-drill schema 31, and counts.**
- [ ] **Step 2: Run the full gates:** backend fmt/clippy/workspace tests,
  ignored DB suites, frontend tests/typecheck/lint/build, check-schema/constraints,
  check-docs, image builds.
- [ ] **Step 3: Rebase onto current Master, open PR, wait for green CI, merge, deploy.**
- [ ] **Step 4: Record deploy evidence in the SDD ledger.**
