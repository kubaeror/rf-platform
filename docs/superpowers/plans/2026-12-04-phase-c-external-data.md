# Phase C — External Open Data Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship Phase C's external data sources in order: C1 OSM, C3 OurAirports (OpenAIP pending), C4 satellite/transponder catalog, C5 APRS-IS + WebSDR policy, C6 Meshtastic/MeshCore, C7 Packet Broker Mapper LoRaWAN gateways (pending permission, not open data), C9a NOAA SWPC space weather (public domain, enabled), C10a GIOŚ air quality (CC BY 4.0, enabled), C11a UKE DAB+ permits (CC BY 4.0, enabled), C11b UKE DVB-T/T2 permits (CC BY 4.0, enabled), C8a amateur networks (PZK private/non-commercial, BrandMeister talkgroups, AllStar CC BY-SA 4.0, M17 CC BY 4.0, DVRef pending callsign), C12a maritime open data (SIPAM CC BY 3.0 PL; EMODnet Bathymetry, Seabed Habitats, Human Activities CC BY 4.0; EFIS/GFW disabled/pending), C13a RIPE Atlas probes (research/non-commercial, attribution `RIPE Atlas, RIPE NCC`, probes only; PeeringDB disabled/pending), and C14a OpenCelliD cell sites (CC BY-SA 4.0, Poland MCC 260, token only in the worker app environment, estimated positions). IMGW weather/hydrology remains deferred pending its CC BY-NC-ND legal review.

**Status ledger:** C1–C14a are implemented and merged on `Master`. C14a
OpenCelliD (migration 0039, schema 39, counts 49 sources / 38 workers / 38
data-status worker rows) added the `opencellid` worker and the source-isolated
`cell_sites` table; it is deployed with `rf-opencellid-worker`, and the first
live Poland export count is recorded after the upstream download quota resets.
The token lives only in the `rf-opencellid-worker` app environment. C15 adds a
static `Link-outy` tab for sources that stay pending, deferred, or rejected; it
creates no table, worker, or API. C4b adds SGP4 satellite positions as a
current-only MVT layer; it adds no migration or worker.

**Architecture:** Bulk/snapshot sources run in the shared `worker-runtime` image with one source per process. Live/current sources run in the existing `live-workers` service or a second instance of it. Each source gets its own migration, source/worker/freshness seed, API/MVT surface, UI, tests, docs, and deploy. The PRs are sequential; each starts from the then-current `Master` and is merged/deployed before the next.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, `csv`, `serde_json`, `quick-xml` (only if needed), Tokio, `rumqttc` (existing), React/TypeScript, MapLibre, MSW.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (Phase C, C1–C6), `/home/ubuntu/.opencode/plan/2026-12-01-rate-limits-and-offline-data.md`, `/home/ubuntu/.opencode/plan/2026-12-01-ci-images-coolify-deploy.md`.

## Program Constraints

- Free-only sources. No paid/trial/credit-card service. OpenAIP and MeshCore stay **disabled/pending** until written licence/permission review; do not enable them in production.
- One worker per source. Bulk sources use `worker-runtime` + `WORKER_SOURCE`; live sources use `live-workers` or a second instance of the same image with `--source`.
- External data never overwrites UKE `stations`/`network_sites`.
- Every row carries source, licence, attribution, confidence, fetched_at (or current-state equivalent).
- Tests never call the live network; use local mock servers/fixtures.
- Schema changes bump `EXPECTED_SCHEMA_VERSION` and `scripts/check-schema.sql`; migrations are sequential 0026→0039 (C7 extends the series with 0031, C9a with 0032, C10a with 0033, C11a with 0034, C11b with 0035, C8a with 0036, C12a with 0037, C13a with 0038, C14a with 0039).
- Privacy: no APRS/mesh message contents; public node/position metadata only; mesh opt-outs honored.
- ODbL (OSM): keep OSM rows separate and provenance-tagged; do not merge into canonical UKE records; show `© OpenStreetMap contributors`.
- SatNOGS data is CC BY-SA 4.0; attribution and share-alike review before bulk re-export. CelesTrak/Space-Track usage policy: 6 h cadence, one fetch per 2-hour window, stop on non-200.
- OpenAIP is CC BY-NC 4.0; only anonymous daily GeoJSON exports, no key required for the export path; seed `license_status='pending'`, enabled=false.
- WebSDR.org and KiwiSDR directories may not be scraped/bulk-copied; use only an approved/curated import file or the existing manual path. Do not bypass the KiwiSDR gate.
- APRS-IS requires a licensed sponsor callsign; never invent one. Ship disabled until `APRS_CALLSIGN` is configured. Receive-only, passcode `-1`.
- C10a is GIOŚ only: CC BY 4.0, key-free, exact attribution `Źródło danych: GIOŚ - EKOINFONET`, no more than two requests per hour per resource. IMGW weather/hydrology stays deferred/pending its CC BY-NC-ND legal review; do not ingest or deploy it in C10a.
- C11a is UKE DAB+ only: CC BY 4.0, dataset 723, key-free, `broadcast_*` tables only, merge `_r` + `_h` by validity, never infer EId/SId/ONID/NID/TSID/LCN, and use a monthly snapshot with daily discovery/retry. Do not add EmiMaps coverage, RDS PI/PS, or automated KRRiT enrichment.
- C11b is UKE DVB-T/T2 only: CC BY 4.0, dataset 994, key-free, the same `broadcast_*` tables and append-only history, merge `_r` + `_h` by validity, and never infer ONID/NID/TSID/SID/LCN/EId. The worker runs monthly with daily discovery and a 24-hour fetch retry. MUX8 is VHF 7 MHz `DVB-T/T2`; `MUX Litwa` is cross-border, `MUXL*` local, and `DVB-T2 eksperyment` experimental. The 5G Broadcast experiment is stored with `standard='5G_BROADCAST'` but excluded from the DVB API/MVT/UI. Do not add EmiMaps, RDS, or automated KRRiT enrichment.
- C8a is amateur networks only: PZK (private/non-commercial conditional, Poland bbox `48.9,14.0,55.0,24.3`, Polish callsign prefixes, decoded `mode`/`status` masks, integer Hz, signed `rx - tx`, email-scrubbed `raw`), BrandMeister talkgroups only (`/v2/talkgroup` object map, about 1,851, never devices/hotspots), AllStar AllMon only (CC BY-SA 4.0, Polish prefixes, no `gennodes.php`, no IPs, no coordinates, about 66), and M17 host files (CC BY 4.0, licence/attribution metadata required, about 234 reflectors/3 PL). DVRef is CC BY 4.0 but stays disabled until `DVREF_CALLSIGN` and a DVRef contact are configured; no DVRef app or data in C8a. Opt-outs are checked before every upsert; no owner names, emails, postal addresses, or IPs. Schema 36, counts 40 sources / 29 workers / 29 data-status worker rows. Do not add source keys.
- C12a is maritime open data only: `SIPAM` (CC BY 3.0 PL, 14 WFS layers, about 1,944 features, monthly), `EMODNET_BATHY` (CC BY 4.0, DTM 2024 contours, 27, quarterly, **not for navigation**), `EMODNET_HABITATS` (CC BY 4.0, EUSeaMap 2025 EUNIS 2019, 410 modelled polygons, quarterly, HELCOM layer excluded), and `EMODNET_HA` (CC BY 4.0, selected wind-farm/pipeline/port layers, 26+7+17+6, weekly). SIPAM `description`/`comments`/`notes`/`additional_description` are CC BY-NC-SA 3.0 PL and must never be stored or served. Check each EMODnet layer's metadata before enabling it; the general CC BY 4.0 applies “unless indicated otherwise”. EFIS (no reuse licence) and GFW (CC BY-NC 4.0) stay `enabled=false, license_status='pending'` with no worker, app, API, MVT, or UI data. Three external tables (`external_maritime_features`, `external_bathymetry_contours`, `external_seabed_habitats`), schema 37, counts 46 sources / 35 workers / 35 data-status worker rows. Do not add source keys.
- C13a is RIPE Atlas probes only: `RIPE_ATLAS` is enabled/approved, key-free, daily with a one-hour retry, attribution `RIPE Atlas, RIPE NCC`, licence RIPE Atlas Service Terms v3.5. Anonymous read is for research/non-commercial use; if the deployment becomes commercial, obtain prior RIPE NCC permission and keep the notice visible. Fetch `https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500` as two 500-row pages into `infra_atlas_probe`; require at least 500 rows and half of the current catalog, reject more than 1,000, and abort without partial writes on any page failure or schema drift. Coordinates are approximate/obfuscated (`precision='obfuscated'`) and a null geometry is kept but never mapped; never fabricate coordinates. The owner `description` and address fields are never stored. Absent probes are marked `active=false`, never deleted. Probes only: no measurements, measurement results, or probe results. `PEERINGDB` stays `enabled=false, license_status='pending'` with no data, worker app, API, MVT, or UI layer; its AUP requires prior permission and forbids bulk pass-on. Schema 38, counts 48 sources / 37 workers / 37 data-status worker rows (one enabled Atlas worker plus one disabled PeeringDB seed). Do not add source keys.
- C14a is OpenCelliD only: `OPENCELLID` is enabled/approved, category `CELLULAR`, data category `CELL_SITES`, daily with a one-hour retry gate and a two-download daily budget, CC BY-SA 4.0 with the exact attribution `Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.` Fetch only the token-gated Poland country export `https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz`; the production gzip is headerless and mixes 14-column rows with 13-column rows that omit the deprecated trailing `averageSignal`; the parser accepts an optional exact header, pads the 13-column variant only when its coordinates are usable, and only MCC 260 is stored. The API token lives only in the `rf-opencellid-worker` app environment as `OPENCELLID_API_KEY`; never commit it, add it to CI, a shared environment, log it, or store it in `fetch_cache`/`raw`. Use the redacted cache key `opencellid:mcc:260`; a 304 skips writes but still consumes a budget reservation. Coordinates are estimates, not exact tower positions: expose `range_m`/`samples` and the estimated-position caveat, keep an unusable coordinate with `location=NULL` (detail-only, never mapped), and keep ShareAlike attribution on the derived cell layer. Require at least 25,000 valid rows and 50% of current active, batch-upsert in one transaction, mark absent rows `active=false`, never delete. The export covers 18 months; about 1.6M logical cells exist all-time, the observed 2024 export was about 96,348 rows, and the 2026-12-07 export had 107,795 rows; 38,274 were 14-column and the 13-column remainder is recovered by padding the omitted trailing `averageSignal`. One `cell_sites` table, schema 39, counts 49 sources / 38 workers / 38 data-status worker rows. Never write UKE/C11/C8a/C12a/C13a tables, and do not add source keys.

## Review Focus

- C1: Overpass bbox order is `(south,west,north,east)`; clip to Poland; no frequency channels from OSM; no prune on partial/failed requests; ODbL separation.
- C3: OurAirports units (feet, kHz, MHz) and blank ICAO fallback; OpenAIP metres/mixed units, `properties._id`, CC BY-NC gate; directional OpenAIP runways.
- C4: CelesTrak 2-hour download window and 6-digit NORAD/OMM; no TLE-only assumptions; SatNOGS `satellite__norad_cat_id` filter and CC BY-SA; no positions in C4.
- C5: APRS sponsor callsign, bbox/rate validation, dedupe, retention; WebSDR no scraping and SSRF/privacy guards.
- C6: Meshtastic `lat/lon ×1e7`, 8 h stale; MeshCore 58k+ nodes and no data licence → disabled; opt-out removal before launch.
- C12a: SIPAM host trap (`ogc.sipam.gov.pl`, valid `FeatureCollection`, never the HTML alias), EPSG:4326 not 2180, `count`/`startIndex` pagination, NC-SA free text absent, `ST_MakeValid`/`ST_Multi`/`ST_Force2D`, per-layer prune only after a complete layer and above 50% of current. EMODnet bathymetry is not for navigation; habitats use only `eusm2025_eunis2019_800` (HELCOM geometry was null); Human Activities guards are 26/7/17/6 with per-layer licence metadata checks.
- C13a: two-page 500-row Atlas snapshot validation (`count`/`results`/positive `id`, no duplicate/partial writes, >1,000 rejected), status from `status.name`, current-only list defaults to connected/PL while the MVT intentionally renders all active statuses, null geometry kept and unmapped, absent probes `active=false`, `description`/address never stored, `precision='obfuscated'`, source gate on `RIPE_ATLAS` enabled/approved, exact attribution and research/non-commercial notice visible, and no PeeringDB app/data.
- C14a: token redaction (no token in URL logs, errors, `fetch_cache.request_key`, or `raw`), headerless gzip/CSV parsing and MCC 260 filter, composite `radio:mcc:mnc:lac:cid[:unit]` IDs with last-wins dedupe, 25,000-row/50% guard with no partial writes, 304/401/429/5xx behavior, bbox-required list with radio/MCC/MNC filters and 5,000 cap, z>=10 MVT with exact properties and no raw, null-location detail-only behavior, source gate on `OPENCELLID` enabled/approved, estimated-position caveat and exact CC BY-SA 4.0/ShareAlike attribution in API/MVT/UI, and no writes to UKE/C11/C8a/C12a/C13a.
- All: current-only layers reject `as_of`; stable pagination; provenance visible; feature flags default safe.

---

## Task C1: OSM / Overpass external sites

**Branch:** `feat/c1-osm` from current `Master`. **Migration:** 0026. **Schema:** 26.

**Files:**
- Create: `backend/migrations/0026_phase_c1_osm.sql`
- Create: `backend/crates/worker-runtime/src/sources/osm_overpass.rs`
- Create: `backend/crates/worker-runtime/tests/osm_overpass.rs`
- Create: `backend/crates/worker-runtime/tests/osm_overpass_run.rs`
- Create: `backend/crates/api-server/tests/osm_sites.rs`
- Modify: `backend/crates/worker-runtime/src/{sources/mod.rs,run.rs,main.rs}`
- Modify: `backend/crates/api-server/src/{db/tiles.rs,routes/map.rs,db/external.rs}`
- Modify: `frontend/src/features/map/{mapConfig,mapSources,mapLayers,MapView,LayerToggles}.ts(x)` and `frontend/src/stores/ui.ts`
- Modify: `scripts/check-schema.sql`, `backend/crates/api-server/src/lib.rs`, counts/tests, `README.md`, `deploy/coolify.md`

**Interfaces:**
- Seed `OSM` source: category `GEOSPATIAL`, licence `ODbL-1.0`, attribution `© OpenStreetMap contributors`, `FREE_NO_KEY`, `AUTO_BULK`, weekly `604800`, daily budget 50, stale 1209600, confidence `MEDIUM`.
- Seed `osm-overpass-worker`: `EXTERNAL_SITES`, `FETCH_SYNC`, `HTTP_POST`, interval `604800s`, priority 40, enabled.
- `WorkerSource::OsmOverpass` (`osm-overpass-worker`/`OSM`/7 days/CLI `osm-overpass`).
- `pub fn parse_overpass(body: &[u8]) -> anyhow::Result<ParseReport>`; `Hotspot`-style `OsmSite { external_id, category, name, operator, lat, lon, tags }`.
- `pub async fn upsert(pool, sites, run_start) -> Result<RunStats>`; `pub async fn run(pool, policy) -> Result<Option<RunStats>>`.

**Rules:**
- Overpass POST `https://overpass-api.de/api/interpreter` with 16 voivodeship bboxes (`49.0,14.1,54.9,24.2` national order); 3–5 s between requests; `User-Agent: rf-platform-osm/0.1`.
- Query filters: `tower:type=communication`, `man_made=communications_tower`, `man_made=antenna`, `amenity=repeater`, `communication=repeater`, `amenity=bts`, `telecom=exchange`; `out center tags`.
- Validate HTTP 200 and absence of `remark`; clip points to the Poland polygon (use `core-models` or a local bbox/geometry check; no new geo crate).
- Category precedence: REPEATER → BTS → ANTENNA → TOWER → OTHER. Store `external_id = "{type}/{id}"`.
- Do not populate `external_site_channels`; OSM frequency tags are too sparse/inconsistent.
- Upsert `external_sites` with `source='OSM'`, `license='ODbL-1.0'`, attribution, confidence, fetched_at; prune only after all 16 requests succeed and only with the 50% guard.
- Extend the `external_sites` MVT `source` filter and category allowlist: allow `TOWER/ANTENNA/BTS/REPEATER/OTHER`; frontend OSM layer uses `?source=OSM` (one layer, color by category) and popup with source/licence/attribution.
- Tests: bbox order fixture, polygon clip (foreign feature excluded), category precedence, dedupe, empty/remark response no prune, 429/5xx no prune, upsert/prune, MVT source isolation, frontend toggle/popup.

**Commit:** `feat(db): add OSM source; feat(worker): add OSM Overpass worker; feat(api): add OSM tile filter; feat(ui): add OSM layer`.

---

## Task C3: OurAirports + OpenAIP (OpenAIP pending)

**Branch:** `feat/c3-aviation` from current `Master`. **Migration:** 0027. **Schema:** 27.

**Files:**
- Create: `backend/migrations/0027_phase_c3_aviation.sql`
- Create: `backend/crates/worker-runtime/src/sources/ourairports.rs`, `openaip.rs`
- Create tests: `ourairports.rs`, `ourairports_run.rs`, `openaip.rs`, `openaip_run.rs`
- Create: `backend/crates/api-server/src/db/aviation.rs`, `routes/aviation.rs`, `tests/aviation.rs`, `tests/aviation_tiles.rs`
- Modify: `worker-runtime/{sources/mod,run,main}.rs`, `api-server/{db/mod,routes/mod,lib,models}.rs`, `db/tiles.rs`, `routes/map.rs`
- Modify frontend map/types/tests, `scripts/check-schema.sql`, counts/tests, docs.

**Interfaces:**
- Tables: `external_airports`, `external_runways`, `external_runway_ends` (if needed), `external_navaids`, `external_airport_frequencies`, `external_airspaces`; all with `source`, `external_id`, provenance, `fetched_at`, `updated_at`, `raw`.
- `OURAIRPORTS` source: public domain, enabled, daily 86400, budget 10, confidence HIGH. `OPENAIP`: CC BY-NC 4.0, `license_status='pending'`, `enabled=false`, daily, budget 10.
- Workers `ourairports-worker` (enabled) and `openaip-worker` (disabled until review).
- APIs: `GET /api/v1/airports`, `/airports/{id}`, `/navaids`, `/airspaces`, with q/bbox/icao/type/country filters; MVT `airports`, `navaids`, `airspaces` current-only.
- Frontend: airports/navaids toggles (airports ON, navaids ON only if OpenAIP approved; airspaces OFF by default); popups with units/licence/attribution; OpenAIP attribution in the map attribution control if enabled.

**Rules:**
- OurAirports URLs: `https://davidmegginson.github.io/ourairports-data/{airports,runways,navaids,airport-frequencies}.csv`; `iso_country='PL'`; `id` external ID; `icao_code` first then guarded `ident` fallback; feet→metres, kHz/MHz→Hz; ETag/Last-Modified per URL; reserve budget once per run.
- OpenAIP anonymous exports: `https://storage.openaip.net/openaip-system-exports/{pl_apt,pl_nav,pl_asp}.geojson`; `properties._id` stable; GeoJSON `[lon,lat]`; metres; unit 1 kHz/2 MHz; airspace unit 0 m/1 ft/6 FL; `ST_GeomFromGeoJSON`/`ST_Multi`; directional runways; never fetch signed S3 links.
- Upsert/soft-delete with `missing_since`; prune only on complete snapshots with a 50% guard.
- Do not write `stations`; no UKE BIP data in these tables. Linking to UKE AIRPORT stations can be a follow-up (document).
- Tests: CSV headers/units/counts, blank ICAO fallback, OpenAIP ID/units/geometry, 304/429, partial snapshot no prune, API filters/pagination, tile layers, frontend toggles/popups.

**Commit:** one commit per source/API/UI slice, final `feat: add aviation open data`.

---

## Task C4: Satellite/transponder catalog (positions deferred)

**Branch:** `feat/c4-satellites` from current `Master`. **Migration:** 0028. **Schema:** 28.

**Files:**
- Create: `backend/migrations/0028_phase_c4_satellites.sql`
- Create: `backend/crates/worker-runtime/src/sources/celestrak.rs`, `satnogs.rs` + tests
- Create: `backend/crates/api-server/src/db/satellites.rs`, `routes/satellites.rs`, `tests/satellites.rs`
- Modify: `worker-runtime/{sources/mod,run,main}.rs`, `api-server/{db/mod,routes/mod,lib,models}.rs`
- Modify frontend `features/open-data` with a `Satelity` tab, `types/api.ts`, tests
- Modify `scripts/check-schema.sql`, counts/tests, docs.

**Interfaces:**
- Tables `satellites` (NORAD unique, nullable TLE pair, `omm jsonb`, TLE epoch/source/licence, metadata source/licence, categories) and `satellite_transponders` (source UUID unique, Hz ranges, mode, baud, status, `withdrawn_at`, generated `int8range` + GiST).
- `CELESTRAK` source (enabled, 6 h, budget 4, confidence HIGH); `SATNOGS` source (enabled, daily, budget 4, confidence MEDIUM, licence CC BY-SA 4.0).
- Workers `celestrak-worker` (CSV/OMM groups `active`, `amateur`, `weather`, `stations`; TLE only for small groups if needed) and `satnogs-worker` (satellites + transmitters).
- API `GET /api/v1/satellites` (`q`, `category`, `status`, `norad_id`, `freq_hz`/range, `direction`, `mode`, `has_transponders`, pagination) and `GET /api/v1/satellites/{norad_id}`.
- No map positions in C4; C4b adds SGP4 + `satellite_positions` + MVT.

**Rules:**
- CelesTrak `gp.php` with uppercase `GROUP`/`FORMAT`; 6 h cadence; 403 “has not updated” = not modified; stop on non-200/5xx; no ETag, use SHA/2-hour window; CSV/OMM primary; nullable TLE; 6-digit NORAD.
- SatNOGS `?format=json` full snapshots; `satellite__norad_cat_id` for transmitters; CC BY-SA attribution; soft prune only on complete snapshots.
- Frequency search uses `int8range` operators; filter active transmitters.
- Tests: CSV/OMM parse, 6-digit row, 403/429, join by NORAD, transmitter filters, API frequency search, Open Data tab, no positions.

**Commit:** `feat: add satellite catalog and transponder search`.

---

## Task C5: APRS-IS + WebSDR policy

**Branch:** `feat/c5-aprs` from current `Master`. **Migration:** 0029. **Schema:** 29.

**Files:**
- Create: `backend/migrations/0029_phase_c5_aprs.sql`
- Create: `backend/crates/live-workers/src/sources/aprs.rs`, tests `aprs.rs`/`aprs_stream.rs`
- Create: `backend/crates/api-server/src/db/aprs.rs`, `routes/aprs.rs`, `tests/live_aprs.rs`, `tests/live_aprs_tiles.rs`
- Modify: `live-workers/{sources/mod,cli,config,main,db,heartbeat}.rs`, `live-workers/Cargo.toml` (`tokio` io-util/sync)
- Modify: `api-server/{db/mod,routes/mod,lib,models}.rs`, `db/tiles.rs`, `routes/map.rs`
- Modify frontend live panel/map/types/tests, `scripts/check-schema.sql`, `scripts/bootstrap-db-roles.sh`, docs, `.env.example`

**Interfaces:**
- `live_aprs` current row per `(source, callsign)` with packet type, base/SSID, location geography, altitude/speed/course, symbol, weather/telemetry JSONB, observed/last_seen, packet_count, raw, licence/attribution/confidence; GiST location, last_seen/callsign indexes; 36 h retention.
- `APRS_IS` source seeded disabled/pending until a sponsor callsign is configured; `aprs` live source kind; `APRS_CALLSIGN`, `APRS_PASSCODE=-1`, `APRS_FILTER=a/55.2/13.8/48.8/24.8`, server `poland.aprs2.net:14580`.
- API `GET /api/v1/live/aprs`, `/live/aprs/{callsign}`; MVT `live_aprs`; frontend APRS layer/toggle/popup/LivePanel section.
- WebSDR: extend existing `web_sdr_receivers` with `sdr_type`, `external_id`, `users_max`, `bands_hz`, `ext_api`, `source_url`, `attribution`, `confidence`, `last_imported_at`, `health_fail_count`; `web_sdr_checks` add `users_max`/`sdr_type`; Kiwi import only via an approved/curated file, `is_active=false`; no scraping.

**Rules:**
- APRS parser: TNC2, uncompressed/compressed/Mic-E positions, weather, telemetry; bbox/rate/range validation; dedupe 30 s; no messages stored; receive-only; 90 s read timeout; reconnect/backoff 1→300 s; heartbeat RUNNING/OK/DEGRADED/FAILED; prune 36 h.
- Sponsor callsign required; no invented callsigns. Ship disabled unless env is set.
- WebSDR health: Kiwi `/status`, WebSDR `~~status`, fallback marker; SSRF/redirect guards; no directory scraping; 5 min interval, PL subset only.
- Tests: parser fixtures, local TCP mock, invalid/spoofed packets, reconnect/backoff, retention, API/MVT, UI, WebSDR type/health.

**Commit:** `feat: add APRS live layer and WebSDR source policy`.

---

## Task C6: Meshtastic + MeshCore (MeshCore disabled)

**Branch:** `feat/c6-mesh` from current `Master`. **Migration:** 0030. **Schema:** 30.

**Files:**
- Create: `backend/migrations/0030_phase_c6_mesh.sql`
- Create: `backend/crates/live-workers/src/sources/mesh.rs` + tests `mesh.rs`/`mesh_stream.rs`
- Create: `backend/crates/api-server/src/db/mesh.rs`, `routes/mesh.rs`, `tests/live_mesh.rs`, `tests/live_mesh_tiles.rs`
- Modify: `live-workers/{sources/mod,cli,config,main,db,heartbeat}.rs`
- Modify: `api-server/{db/mod,routes/mod,lib,models}.rs`, `db/tiles.rs`, `routes/map.rs`, `routes/live_admin.rs`
- Modify frontend map/live/types/tests, optional admin opt-out UI, `scripts/check-schema.sql`, `scripts/bootstrap-db-roles.sh`, docs, `.env.example`

**Interfaces:**
- Tables `live_mesh_nodes` current (`source` MESHTASTIC/MESHCORE, `node_id`, names, role, hardware, firmware, region, preset, location, altitude, precision, battery, voltage, snr, rssi, hops, last_seen, first_seen, raw, provenance, unique(source,node_id), GiST), `live_mesh_positions` history, `live_mesh_optouts` (unique source/node, admin-managed).
- `MESHTASTIC` source enabled/pending licence with attribution; `MESHCORE` disabled/pending until written permission; workers `meshtastic` and `meshcore` (same image, source selection), 120 s Meshtastic, 900 s MeshCore when enabled.
- Endpoints `GET /api/v1/live/mesh-nodes`, detail/summary; MVT `mesh_nodes`; Mesh parent toggle + Meshtastic/MeshCore sub-toggles; popups; admin opt-out create/delete.
- Opt-out filter in every write and tile query; delete live row + history within 24 h.

**Rules:**
- Meshtastic `https://meshmap.net/nodes.json`; `lat/lon` int32 ×1e7; `last_seen = max(seenBy.values())`; 8 h stale prune; ETag/Last-Modified; no SNR/RSSI/hops unless present/nullable.
- MeshCore `https://map.meshcore.io/api/v1/nodes`; 75k nodes, 58 MB; enable only behind `LIVE_MESHCORE_ENABLED=false`, 900 s; no ETag, SHA-256; `last_advert` only; no liveness from `updated_date`; no telemetry assumptions.
- No message contents; public metadata only; opt-outs authoritative; attribution/trademark notices.
- Tests: fixture parse/normalize, stale prune, opt-out removal, Meshtastic 304/429, MeshCore disabled gate, API/MVT/UI, admin opt-out permissions.

**Commit:** `feat: add mesh live sources with opt-outs`.

---

## Execution Order

1. C1 OSM → merge/deploy (migration 0026, API/frontend, OSM worker).
2. C3 OurAirports → merge/deploy (migration 0027; OpenAIP disabled).
3. C4 satellite catalog → merge/deploy (migration 0028; no positions).
4. C5 APRS/WebSDR → merge/deploy (migration 0029; APRS disabled until callsign).
5. C6 Meshtastic/MeshCore → merge/deploy (migration 0030; MeshCore disabled).
6. C7 Packet Broker Mapper LoRaWAN gateways → merge/deploy (migration 0031;
   source disabled/pending, no worker app until written permission).
7. C9a NOAA SWPC space weather → merge/deploy (migration 0032; public domain,
   source enabled/approved, API/frontend first, then `rf-noaa-swpc-worker`).
8. C10a GIOŚ air quality → merge/deploy (migration 0033; CC BY 4.0,
   source enabled/approved, API/frontend first, then
   `rf-gios-air-quality-worker`; IMGW remains deferred).
9. C11a UKE DAB+ permits → merge/deploy (migration 0034; CC BY 4.0,
   source enabled/approved, `broadcast_*` only, API/frontend first, then
   `rf-uke-dab-worker`).
10. C11b UKE DVB-T/T2 permits → merge/deploy (migration 0035; CC BY 4.0,
    source enabled/approved, same `broadcast_*` tables plus the DVB MVT layer,
    API/frontend first, then `rf-uke-dvb-worker`; 5G stored but excluded).
11. C8a amateur networks → merge/deploy (migration 0036; PZK
    private/non-commercial, BrandMeister talkgroups, AllStar CC BY-SA 4.0, M17
    CC BY 4.0, DVRef disabled/pending; API/frontend first, then the four
    amateur workers; no DVRef app and no PZK layer if the deployment becomes
    public/commercial).
12. C12a maritime open data → merge/deploy (migration 0037; SIPAM CC BY 3.0 PL,
    EMODnet Bathymetry/Seabed Habitats/Human Activities CC BY 4.0, EFIS/GFW
    disabled/pending; API/frontend first, then the four maritime workers; no
    EFIS/GFW apps; bathymetry is not for navigation and SIPAM NC-SA free text
    stays absent).
13. C13a RIPE Atlas probes → merge/deploy (migration 0038; RIPE Atlas Service
    Terms v3.5 research/non-commercial, attribution `RIPE Atlas, RIPE NCC`,
    probes only, approximate/obfuscated geometry; API/frontend first, then
    `rf-c13-atlas-worker`; PeeringDB stays disabled/pending with no app).
14. C14a OpenCelliD cell sites → merge/deploy (migration 0039; CC BY-SA 4.0,
    Poland MCC 260, estimated positions, token only in the worker app
    environment;
    API/frontend first, then `rf-opencellid-worker` with `OPENCELLID_API_KEY`;
    never deploy before merge).
15. C15 link-outs → `/open-data` `Link-outy` tab only (GPSJam, SOTA, POTA,
    IOTA, HamQTH, PeeringDB, OpenAIP, BeaconDB, IMGW, WWFF, QRZ). No table,
    worker, API, MVT, or ingestion; statuses and licence positions stay
    visible, and a source moves to ingestion only after a separate approved
    plan and written permission.
16. C4b satellite positions → API/frontend deploy only (SGP4 from the stored
    CelesTrak TLEs, 10-second cache/refresh, `satellite_positions` MVT at
    z>=4, default-off **Pozycje satelitów (SGP4)** layer; no migration, no
    worker, no TLE exposure).

Each PR: implement with SDD, run full verification, open PR, wait for green CI, merge, deploy migration + app/image, verify logs/freshness.
