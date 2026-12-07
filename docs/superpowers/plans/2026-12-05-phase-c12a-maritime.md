# Phase C12a — Maritime Open Data Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ingest official Polish maritime zones/ports/features from SIPAM and selected EMODnet bathymetry, seabed-habitat, and human-activity layers, then expose a current-only “Morze” map/list experience.

**Architecture:** Three external GIS tables (`external_maritime_features`, `external_bathymetry_contours`, `external_seabed_habitats`), four `worker-runtime` WFS adapters, one authenticated API service, six MVT layers, and a default-off “Morze” map group/tab. EFIS and GFW are seeded disabled/pending and have no code or deployment in C12a.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, serde_json, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C12), research `/tmp/opencode/research/phase-c/c12/REPORT.md`.

**Status:** Implemented on `feat/c12a-maritime` (migration 0037, schema 37); PR
and deploy are separate maintainer actions after CI is green.

## Global Constraints

- Sources: `SIPAM` (CC BY 3.0 PL), `EMODNET_BATHY` (CC BY 4.0), `EMODNET_HABITATS` (CC BY 4.0), `EMODNET_HA` (CC BY 4.0); `EFIS` and `GFW` seeded disabled/pending only.
- SIPAM vector datasets are CC BY 3.0 PL. **Do not store or republish** `description`, `comments`, `notes`, `additional_description` (CC BY-NC-SA 3.0 PL). Store factual identifiers, names, codes, dates, legal status, dimensions, and geometry only.
- EMODnet Bathymetry is **not for navigation**. Show that warning in the API metadata, popup, legend, and docs.
- EFIS has no reuse licence; GFW is CC BY-NC 4.0. Keep both `enabled=false, license_status='pending'`; do not implement or deploy their workers in C12a.
- Never write UKE `stations`/`network_sites`, C11 `broadcast_*`, or C8a `amateur_*`.
- All geometries EPSG:4326, 2D, `ST_MakeValid`; reject null/empty/out-of-envelope geometry. SIPAM envelope lon `13.0..25.0`, lat `48.5..56.5`; EMODnet Baltic lon `10.0..25.0`, lat `53.0..56.5`.
- Geometry is generic for `external_maritime_features`; `external_bathymetry_contours` is LineString; `external_seabed_habitats` is MultiPolygon.
- Schema 37; counts 46 sources / 35 workers / 35 data_status (four enabled workers + two disabled seeds).
- Cadences: SIPAM monthly, EMODnet Bathymetry quarterly, Habitats quarterly, Human Activities weekly; retry 1 h; EFIS/GFW disabled.
- Tests never call `ogc.sipam.gov.pl`, `ows.emodnet-*.eu`, `efisapi.cept.org`, or `gateway.api.globalfishingwatch.org`; use checked-in fixtures or a local mock.
- One worker per source; no source keys in CI.
- Exact attribution:
  - SIPAM: `Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)`
  - Bathy: `EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.`
  - Habitats: `Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the European Commission.`
  - Human Activities: `This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer. CC BY 4.0.`

## Review Focus

- **SIPAM host trap:** `sipam.gov.pl/geoserver/...` returns HTML with 200; require `ogc.sipam.gov.pl` and a valid `FeatureCollection`, never an empty parse.
- **CRS trap:** SIPAM defaults to EPSG:2180. Request `srsName=EPSG:4326`; reject coordinates around `(500000,700000)`.
- **Pagination:** use `count`/`startIndex`/`numberMatched`; a failed page aborts the layer without partial prune.
- **NC-SA text:** SIPAM `description/comments/notes/additional_description` must never reach `attributes`/raw/API/UI.
- **Geometry:** `ST_MakeValid`, `ST_Multi`/`ST_Force2D`, clip to the PL/Baltic envelope; skip null geometry and fail a layer if all features are null.
- **EMODnet habitats:** use `eusm2025_eunis2019_800`; the HELCOM layer returned null geometry and must not be used.
- **HA counts:** windfarms ~26 points, polygons ~7, pipelines ~17, ports ~6; guard each layer and 50% of current.
- **Gates:** EFIS/GFW remain absent; a disabled source returns no API/MVT rows.
- **MVT isolation:** SIPAM and EMODNET_HA features can overlap; keep separate tile layers/source filters so “official” vs “supplementary” is clear.
- **Navigation warning:** bathymetry UI and API must say “not for navigation”.

---

### Task 1: Migration 0037, maritime tables/seeds, schema 37 contract

**Files:**
- Create: `backend/migrations/0037_phase_c12a_maritime.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 37`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`, `scripts/check-db-roles.sh`, tests `sources.rs`, `workers.rs`, `data_status.rs`
- Modify: backend `db/live.rs` source/worker category allowlists; frontend admin worker/source filter lists
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`

**Interfaces:**
- Add `MARITIME` and `SPECTRUM` to `source_catalog_category_chk`, `worker_catalog_category_chk`, and `worker_catalog_data_category_chk`.
- `external_maritime_features(id uuid default gen_random_uuid(), source, dataset, external_id, feature_type, name, name_short, status, country, valid_from, valid_to, geom geometry(Geometry,4326), attributes jsonb, license, attribution, source_url, confidence, fetched_at, updated_at, retired_at; unique(source,dataset,external_id); GiST geom; indexes(source,feature_type))`.
- `external_bathymetry_contours(id bigserial, source default 'EMODNET_BATHY', dataset_version, external_id, elevation_m int, geom geometry(LineString,4326) not null, license, attribution, source_url, fetched_at, retired_at; unique(source,dataset_version,external_id); GiST)`.
- `external_seabed_habitats(id bigserial, source default 'EMODNET_HABITATS', dataset_version, external_id, eunis2019_code, eunis2019_description, eunis_level2, substrate, biozone, energy_class, salinity, oxygen, msfd_bbht, geom geometry(MultiPolygon,4326) not null, license, attribution, source_url, confidence, fetched_at, retired_at; unique(...); GiST; index(eunis2019_code))`.
- Seeds: SIPAM/EMODNET_BATHY/EMODNET_HABITATS/EMODNET_HA enabled+approved; EFIS/GFW disabled+pending; workers `sipam-maritime` (2592000s, daily 30, stale 3888000), `emodnet-bathymetry` (7776000s, daily 4, stale 15552000), `emodnet-seabed-habitats` (7776000s, daily 4, stale 31536000), `emodnet-human-activities` (604800s, daily 20, stale 5184000), `efis-spectrum` (disabled, needs_secrets false), `gfw-fishing` (disabled, needs_secrets true, prefix `GFW_`).
- Counts: sources 46, workers 35, data_status 35. No new grants/`rf_live`.
- Admin filters: add MARITIME/SPECTRUM to worker/source category lists; keep source and worker lists separate.

- [ ] **Step 1: Migration/tables/checks/seeds/admin filters.**
- [ ] **Step 2: Schema/constraint/role/count/docs contracts.**
- [ ] **Step 3: Fresh schema-37 check-schema/constraints/roles/counts/admin tests.**
- [ ] **Step 4: Commit `feat(db): add maritime open-data catalog`.**

---

### Task 2: Shared WFS client and SIPAM worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/wfs.rs`, `sipam.rs`
- Tests: `tests/wfs.rs`, `tests/sipam.rs`, `tests/sipam_run.rs`
- Fixtures: `tests/fixtures/c12/sipam_eez.json`, `sipam_port.json`, `sipam_wreck.json`, `sipam_hits.xml`, `sipam_alias_html.html`
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::Sipam` → `sipam-maritime`, source `SIPAM`, CLI `sipam-maritime`, 2592000s/3600s.
- Shared WFS: `fetch_features(client, url, user_agent) -> FeatureCollection`; validate `type=FeatureCollection`, `crs` EPSG:4326, `numberMatched`; paginate `count=500`, `startIndex`; use `Accept: application/json`; 60 s timeout; hash body.
- SIPAM layers: `a_view_eez`, `a_view_territorial_sea`, `a_view_contiguous_zone`, `a_view_baseline`, `a_view_coastline`, `a_view_port`, `a_view_roadstead`, `a_view_marina`, `a_view_restricted_zone`, `a_view_traffic_route`, `a_view_wreck`, `a_view_cable_pipeline_permit`, `a_view_construction_safety_zone`, `Morskie_farmy_wiatrowe`.
- Feature-type mapping: EEZ, TERRITORIAL_SEA, CONTIGUOUS_ZONE, BASELINE, COASTLINE, PORT, ROADSTEAD, MARINA, RESTRICTED_ZONE, TRAFFIC_ROUTE, WRECK, CABLE_PIPELINE, SAFETY_ZONE, WIND_FARM.
- External ID: `sys_uuid`, then domain id (`eez_id`, `port_id`, `wreck_id`, `restricted_zone_id`, `traffic_route_id`, `owf_id`, `document_id`), then `{layer}:{geometry_hash}`.
- Store only factual properties in `attributes`; explicitly drop NC-SA free text. Name from `full_name`/`short_name`; status from `legal_status`/codes.
- Envelope `13.0..25.0 / 48.5..56.5`; reject empty/null; `ST_MakeValid`, multi/force2d.
- Upsert each layer; prune only after a complete layer and >=50% of current; a failed layer leaves its rows/prune untouched; source freshness records the partial failure.
- Tests: host HTML trap, CRS 4326, pagination, NC-SA text absent, geometry validation, idempotence, 50% guard, no UKE/C11 writes.

- [ ] **Step 1: WFS/fixture tests RED; shared client GREEN.**
- [ ] **Step 2: SIPAM parser/DB tests RED/GREEN; wire source/CLI.**
- [ ] **Step 3: Full worker suite, ignored DB, fmt/clippy.**
- [ ] **Step 4: Commit `feat(worker): add SIPAM maritime sync`.**

---

### Task 3: EMODnet bathymetry and seabed-habitat workers

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/emodnet_bathymetry.rs`, `emodnet_habitats.rs`
- Tests: `tests/emodnet_bathymetry.rs`, `tests/emodnet_bathymetry_run.rs`, `tests/emodnet_habitats.rs`, `tests/emodnet_habitats_run.rs`
- Fixtures: `tests/fixtures/c12/emodnet_bathy.json`, `emodnet_habitats.json`, `emodnet_habitats_null.json`
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::EmodnetBathymetry` → `emodnet-bathymetry`, `EMODNET_BATHY`, 7776000s/3600s. One WFS request `emodnet:contours`, bbox `13.5,53.0,20.0,55.5,EPSG:4326`; parse 27 LineStrings, `elevation_m` int; external_id `DTM_2024:{feature.id}` or `contours:{id}`; guard >=20 and 50%.
- `WorkerSource::EmodnetHabitats` → `emodnet-seabed-habitats`, `EMODNET_HABITATS`, 7776000s/3600s. WFS `emodnet_view:eusm2025_eunis2019_800`, bbox `14.2,53.8,19.0,54.9,EPSG:4326`, paginate `count=500`; 410 features; parse EUNIS fields; external_id `EUSeaMap_2025:{feature.id}`; MultiPolygon; guard >=300 and 50%; null geometry skips/fails layer; HELCOM layer not used.
- Store exact attribution; bathymetry API metadata includes “not for navigation”.
- Tests: contours, EUNIS fields, pagination 410, null geometry, guards, idempotence, no writes.

- [ ] **Step 1: Bathymetry tests/worker GREEN.**
- [ ] **Step 2: Habitats tests/worker GREEN.**
- [ ] **Step 3: Full worker suite, fmt/clippy; commit `feat(worker): add EMODnet bathymetry and habitats`.**

---

### Task 4: EMODnet Human Activities worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/emodnet_ha.rs`
- Tests: `tests/emodnet_ha.rs`, `tests/emodnet_ha_run.rs`
- Fixtures: `tests/fixtures/c12/emodnet_ha_windfarms.json`, `emodnet_ha_pipelines.json`, `emodnet_ha_ports.json`
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::EmodnetHa` → `emodnet-human-activities`, `EMODNET_HA`, 604800s/3600s.
- Layers: `windfarms` (points, ~26), `windfarmspoly` (polygons, ~7), `pipelines` (~17), `portlocations` (~6); CQL `country='Poland'`/`country='PL'`; `count=100`.
- Feature types WIND_FARM_POINT, WIND_FARM_AREA, PIPELINE, PORT_POINT; external_id `layer:feature.id` or `port_id`; factual attributes only (`name`, `status`, `power_mw`, `n_turbines`, `area_sqkm`, `length_m`, `year`, `dist_coast`, operator code).
- Guards per layer: windfarms >=10, windfarmspoly >=3, pipelines >=5, ports >=3, and 50% current; failed layer leaves its rows untouched.
- Tests: layer parsing, counts, guards, idempotence, null IDs, no writes.

- [ ] **Step 1: Tests RED/GREEN; wire source/CLI.**
- [ ] **Step 2: Full worker suite, fmt/clippy; commit `feat(worker): add EMODnet human activities`.**

---

### Task 5: Maritime API and MVT

**Files:**
- Create: `backend/crates/api-server/src/db/maritime.rs`, `routes/maritime.rs`, tests `maritime.rs`, `maritime_tiles.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`, `db/tiles.rs`, `routes/map.rs`

**Interfaces:**
- Routes: `/api/v1/maritime/{zones,ports,features,bathymetry,habitats,human-activities}` with the report filters; current-only; `as_of` 400.
- Zones: type eez/territorial_sea/contiguous_zone/baseline; ports: port/roadstead/marina; features: wreck/restricted_zone/traffic_route/cable_pipeline/safety_zone/wind_farm/investment_permit; human activities: wind_farm/pipeline/port.
- Items include source, dataset, external_id, name, feature_type/status, license, attribution, source_url, fetched_at, confidence, compact `properties`, geometry (GeoJSON) or bbox; never SIPAM NC-SA free text.
- MVT: `maritime_zones`, `maritime_ports`, `maritime_features`, `bathymetry`, `seabed_habitats`, `human_activities`; current-only; source gates; `bathymetry` property `elevation_m`; habitats `eunis2019_code`/level2; no `as_of`.
- Tests: gates (SIPAM approved, EFIS/GFW absent), filters/bbox/pagination, 400 as_of, MVT source isolation/properties, no raw/NC-SA text, no UKE/C11/amateur writes.

- [ ] **Step 1: API/MVT tests RED.**
- [ ] **Step 2: db/routes/models/tiles GREEN.**
- [ ] **Step 3: Full api-server, ignored DB suite, fmt/clippy; commit `feat(api): add maritime endpoints`.**

---

### Task 6: “Morze” UI and map layers

**Files:**
- Create: `frontend/src/features/maritime/MaritimePage.tsx`, `maritime.ts`, `useMaritime.ts`, tests
- Modify: `OpenDataPage.tsx`, `types/api.ts`, map config/sources/layers/MapView/LayerToggles, `stores/ui.ts`
- Modify: map/open-data tests

**Interfaces:**
- Tab `Morze` with sections/segmented control: `Strefy i porty`, `Bezpieczeństwo`, `Infrastruktura`, `Dno morskie`, `Aktywność człowieka`.
- Map layer group `Morze` with sub-toggles default off: zones, ports, features, bathymetry, habitats, human activities; source filters SIPAM vs EMODNET_HA.
- Popups: name, type/status, depth/length/MW/turbines/area, source/licence/attribution; bathymetry “nie do nawigacji”; habitats “modelowane”.
- Legends: depth intervals, EUNIS level-2 colours, restriction/wind status; attribution visible.
- No EFIS/GFW data; keep pending notes only.
- Tests: tab/filters/tables/popups/legends/attribution/default-off toggles; no live network.

- [ ] **Step 1: Tests RED.**
- [ ] **Step 2: Implement GREEN; keep existing tabs/layers unchanged.**
- [ ] **Step 3: Full frontend suite, typecheck/lint/build/size; commit `feat(ui): add maritime tab and map layers`.**

---

### Task 7: Docs, full gates, PR, merge, deploy

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`, Phase C plan/ledger.

**Interfaces:**
- Docs: source/licence/attribution, SIPAM NC-SA free-text exclusion, EMODnet per-layer licence check, bathymetry not-for-navigation, EFIS/GFW disabled, cadences, counts.
- Deploy: migration 0037, API/frontend, `rf-sipam-maritime-worker`, `rf-emodnet-bathymetry-worker`, `rf-emodnet-seabed-habitats-worker`, `rf-emodnet-human-activities-worker`; no EFIS/GFW apps.
- Post-deploy: SIPAM about 1,944 features across 14 layers (2026-12-06 live
  probe; the original ~2,500 estimate was high, allow for source growth), bathy
  27 contours, habitats 410 polygons, HA 26+7+17+6; UKE/C11/amateur counts
  unchanged; EFIS/GFW absent.
- Full gates, PR/CI/merge/deploy.
