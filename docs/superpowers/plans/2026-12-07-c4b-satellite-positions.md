# C4b Satellite Positions Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add SGP4-propagated satellite positions as a default-off MVT map layer.

**Architecture:** The API server reads active CelesTrak TLEs, propagates them with the `sgp4` crate, caches the result for 10 seconds, and renders a `satellite_positions` MVT layer with the standard tile route. The frontend adds a current-only vector source/layer, a 10-second refresh while visible, a popup/legend, and a default-off toggle. No migration and no new worker.

**Tech Stack:** Rust, `sgp4` 2.4, SQLx/PostGIS, MapLibre, React, MSW/Vitest.

**Spec:** `docs/superpowers/plans/2026-12-04-phase-c-external-data.md` (optional C4b).

## Global Constraints

- Positions are computed from public CelesTrak TLEs; attribution stays `CelesTrak / Dr. T.S. Kelso`.
- Never expose TLE lines or raw catalog payloads in the API/MVT.
- The layer is current-only, source-gated on `CELESTRAK` enabled/approved, and hidden below zoom 4.
- No database migration; schema stays 39.
- No live network in tests; use fixture TLEs.
- MVT properties are exactly `norad_cat_id`, `name`, `altitude_km`, `velocity_km_s`, `tle_age_hours`.
- SGP4 output is a prediction; the popup says it can differ from the real position.

## Review Focus

- Antimeridian/pole tiles: positions must not crash or appear in the wrong tile.
- Stale or malformed TLEs: skip the satellite instead of failing the whole tile.
- Source disabled/not approved: return an empty tile.
- Zoom below 4: no SQL work and an empty body.
- Concurrent tile requests: the 10-second cache must not compute repeatedly or deadlock.

---

### Task 1: SGP4 geodetic conversion

**Files:**
- Create: `backend/crates/api-server/src/db/satellite_positions.rs`
- Modify: `backend/crates/api-server/src/db/mod.rs`
- Modify: `backend/crates/api-server/Cargo.toml`

**Interfaces:**
- Produces: `SatellitePosition { norad_cat_id: i64, name: String, lat: f64, lon: f64, altitude_km: f64, velocity_km_s: f64, tle_age_hours: f64 }`
- Produces: `pub fn position_from_tle(norad: i64, name: &str, line1: &str, line2: &str, now: DateTime<Utc>) -> Option<SatellitePosition>`

- [ ] Write a unit test with the documented ISS TLE and `2026-12-06T12:00:00Z`: assert lat/lon finite and in range, altitude 300–500 km, velocity 7.4–7.9 km/s.
- [ ] Add an invalid-TLE test returning `None`.
- [ ] Implement TLE parsing, `Constants::from_elements`, `propagate`, TEME→ECEF (GMST), and WGS84 geodetic conversion.
- [ ] Run `cargo test -p api-server satellite_positions --lib`.
- [ ] Commit.

### Task 2: Cached DB positions and MVT tile

**Files:**
- Modify: `backend/crates/api-server/src/db/satellite_positions.rs`
- Modify: `backend/crates/api-server/src/db/tiles.rs`
- Modify: `backend/crates/api-server/src/routes/map.rs`
- Test: `backend/crates/api-server/tests/satellite_positions_tiles.rs`

**Interfaces:**
- Produces: `pub async fn mvt_tile(pool: &PgPool, coords: TileCoords) -> Result<Vec<u8>, ApiError>`
- Produces: `pub async fn mvt_from_positions(pool: &PgPool, coords: TileCoords, positions: &[SatellitePosition]) -> Result<Vec<u8>, ApiError>`
- `TileLayer::SatellitePositions` and `SATELLITE_POSITIONS_MIN_ZOOM = 4`.

- [ ] Add fixture tests: authentication, z<4 empty, `as_of`/`category`/`source` rejected, source gate, exact MVT properties with a synthetic position.
- [ ] Add the DB query (`status='IN_ORBIT'`, TLE present, CelesTrak enabled/approved, TLE newer than 30 days) and a 10-second process cache.
- [ ] Render the MVT with `ST_AsMVT` over bound arrays, filtering to the tile bbox in Rust first.
- [ ] Add the tile enum/route arms and a 10-second `Cache-Control` for this layer.
- [ ] Run the ignored tile suite against PostGIS.
- [ ] Commit.

### Task 3: Frontend map layer

**Files:**
- Create: `frontend/src/features/satellites/satellitePositions.ts`
- Modify: `frontend/src/features/map/mapConfig.ts`, `mapSources.ts`, `mapLayers.ts`, `MapView.tsx`, `LayerToggles.tsx`
- Modify: `frontend/src/stores/ui.ts`
- Test: `frontend/src/features/satellites/satellitePositions.test.ts`, `frontend/src/features/map/map.test.tsx`

**Interfaces:**
- `SATELLITE_POSITIONS_LAYER_LABEL = 'Pozycje satelitów (SGP4)'`
- `CELESTRAK_ATTRIBUTION = 'CelesTrak / Dr. T.S. Kelso'`
- `satellitePositionPopupHtml(properties)` HTML-escapes every value and includes the attribution/prediction caveat.
- `syncSatelliteSourceTiles(map, version)` re-points the source tiles.

- [ ] Write RED tests for the popup, toggle default off, source/layer addition, visibility, and refresh version.
- [ ] Add the source/layer (`minzoom: 4`), toggle under `Kosmos`, popup wiring, legend, and 10-second interval refresh while visible.
- [ ] Run `npm test -- --run`, typecheck, lint, build, size.
- [ ] Commit.

### Task 4: Docs and deployment

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/superpowers/plans/2026-12-04-phase-c-external-data.md`

- [ ] Document SGP4, the 10-second refresh/cache, z>=4, properties, attribution, and no TLE exposure.
- [ ] Run full frontend/backend gates and open the PR.
