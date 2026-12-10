# Phase C Closure Report

**Date:** 2026-12-07 (counts updated 2026-12-09 for C14b)
**Schema:** 40
**Catalogs:** 50 sources / 39 workers / 39 data-status worker rows
**Status:** implemented and deployed; two verification items remain (see
“Open items”).

## Delivered sources

| Phase | Source | Status | Notes |
| --- | --- | --- | --- |
| C1 | OSM Overpass | enabled | ODbL, isolated `external_*` rows, never merged into UKE. |
| C3 | OurAirports | enabled | Public domain; OpenAIP remains disabled/pending. |
| C4 | CelesTrak + SatNOGS | enabled | Catalog/transponders; CC BY-SA 4.0 for SatNOGS. |
| C4b | Satellite positions | enabled | SGP4 from stored TLEs, current-only MVT at z>=4, 10 s cache/refresh. |
| C5 | APRS-IS / WebSDR | policy only | APRS receive-only blocked on a real licensed sponsor callsign. |
| C6 | Meshtastic / MeshCore | enabled | MeshCore only when its source gate is enabled. |
| C7 | Packet Broker LoRaWAN | pending | Disabled/pending written data-reuse permission. |
| C8a | PZK / BrandMeister / AllStar / M17 | enabled | DVRef disabled pending a licensed callsign. |
| C9a | NOAA SWPC | enabled | Public domain; D-RAP HAF overlay. |
| C10a | GIOŚ air quality | enabled | CC BY 4.0, 288 stations / 2,304 AQI rows. |
| C11a | UKE DAB+ | enabled | CC BY 4.0; 99 sites / 17 networks / 105 transmitters. |
| C11b | UKE DVB-T/T2 | enabled | CC BY 4.0; 14 networks / 632 sites / 654 selected / 650 current. |
| C12a | SIPAM + EMODnet | enabled | SIPAM 1,944 features/14 layers; bathymetry 27; habitats 410; HA 26+7+17+6. EFIS/GFW disabled. |
| C13a | RIPE Atlas | enabled | 831 probes, research/non-commercial, obfuscated coordinates; PeeringDB disabled/pending. |
| C14a | OpenCelliD | enabled | Poland MCC 260, CC BY-SA 4.0, estimated positions; 38,274 valid cells loaded. |
| C14b | BTS canonical layer | enabled | Derived `BTS_MATCH`, hourly DB-only matcher over UKE `network_sites` and OpenCelliD `cell_sites`; not an external feed; UKE CC BY 4.0 + OpenCelliD CC BY-SA 4.0. |
| C15 | Link-outs | static UI | GPSJam, SOTA, POTA, IOTA, HamQTH, PeeringDB, OpenAIP, BeaconDB, IMGW, WWFF, QRZ; no ingestion. |

## Deployables

- 24 deployable Phase B/C apps plus the worker fleet; Coolify currently runs
  25 `worker-runtime` apps, all on the same immutable tag (`c3aae3d` on
  2026-12-08). The C14b release adds `rf-bts-matcher` as the 26th
  `worker-runtime` app; the remaining `worker_catalog` rows are disabled/
  pending or run in `live-workers`, not missing apps.
- `scripts/coolify-worker-fleet.sh` discovers and updates those 26 apps
  sequentially without merging them into one process; `make worker-fleet-status`
  and `make worker-fleet-dry-run` are the safe entry points.
- `rf-opencellid-worker` is the only Phase C worker with a source API secret;
  `OPENCELLID_API_KEY` is app-scoped and absent from CI, the repository,
  `fetch_cache`, `raw`, and logs.
- Migration 0039 added `cell_sites`, CELLULAR/CELL_SITES, and the OpenCelliD
  source/worker/freshness seeds. Migration 0040 adds the derived
  `bts_sites`/`bts_site_members` tables, the `BTS_MATCH` source, the
  `bts-matcher` worker, and the `rf_bts_matcher` role. No later migration was
  needed for C4b/C15.

## Verification

- Backend: full Rust test/clippy gates and every ignored DB suite.
- Frontend: 42 Vitest files / full suite, typecheck, lint, build, size budgets
  (total JS budget raised to 800 KB after the MapLibre/lucide updates; the map
  chunk keeps its 500 KB budget).
- CI: test, frontend, lighthouse, migrations, backup-restore, docker, e2e,
  audit, dependency-review.
- Ops: `bootstrap-db-roles.sh` + `check-db-roles.sh` passed on the C14a schema
  and again on schema 40 with the C14b derived tables (including `cell_sites`,
  `bts_sites`, and `bts_site_members`); `backup-restore-smoke.sh` restored a
  seeded database.
- Deployment: API `/ready` 200, frontend `/` 200, unauthenticated satellite/
  cell tiles 401.

## Open items

1. **C14a malformed-row diagnosis (next check 2026-12-10 02:18 UTC).**
   The 13-column theory was wrong. The 2026-12-09 12:13 run logged
   `malformed_lengths={14: 69537}` and `thirteen_column=0`: the rejected rows
   have the documented 14 columns and fail a later field/layout validation.
   PR #101 adds per-reason counters (`layout`, `mcc`, `mnc`, `lac`, `cid`,
   `unit`) plus first examples; the worker is on `c9d2724`. The 13:20 restart
   found the local daily budget exhausted until 2026-12-10 00:05, and the
   upstream export is refreshed after 02:00 GMT. The next forced run is
   02:10 with a log read at 02:18. Until then, the map serves the 38,231
   confirmed cells from the 12:13 run.
2. **Permission-gated sources.** OpenAIP, IMGW, PeeringDB, GPSJam,
   SOTA/POTA/IOTA, HamQTH, TGIF/FreeDMR/EchoLink/RadioID/NXDN, GFW, and EFIS
   stay disabled or link-out only until written terms are on file.
3. **APRS / DVRef.** Both require a real licensed callsign; never invent one.
4. **Optional C4b polish.** The Playwright smoke is delivered; a satellite
   detail panel and richer position filtering remain future work. Positions are
   predictions, not ephemerides.
5. **Dependency PRs / fleet.** The Dependabot cargo/npm/actions/docker groups
   were merged; all 25 deployed `worker-runtime` apps share `c3aae3d`. Phase D
   is recorded separately in `docs/phase-d-closure.md`.

## Lessons

- A rolling 24-hour budget is not the same as an upstream calendar-day quota;
  OpenCelliD needs a UTC-midnight reset.
- Export row-count floors must be re-observed against the live file, not copied
  from a previous year.
- “Headerless” does not imply a single fixed column count; validate each
  variant and never shift columns silently.
- Source-isolated tables plus explicit source gates kept every external layer
  out of UKE `stations`/`network_sites`.
- Token redaction and app-scoped secrets are enforceable and testable.

## Suggested next phase

1. Coverage analytics (per band/operator/region, freshness heatmaps).
2. Read-only cross-reference between external layers and UKE stations.
3. Saved map views, watchlists, and change alerts.
4. Permission outreach for the pending sources; ingest only after written terms.
