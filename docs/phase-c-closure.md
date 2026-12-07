# Phase C Closure Report

**Date:** 2026-12-07
**Schema:** 39
**Catalogs:** 49 sources / 38 workers / 38 data-status worker rows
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
| C15 | Link-outs | static UI | GPSJam, SOTA, POTA, IOTA, HamQTH, PeeringDB, OpenAIP, BeaconDB, IMGW, WWFF, QRZ; no ingestion. |

## Deployables

- 23 deployable Phase B/C apps, including one worker per source.
- `rf-opencellid-worker` is the only Phase C worker with a source API secret;
  `OPENCELLID_API_KEY` is app-scoped and absent from CI, the repository,
  `fetch_cache`, `raw`, and logs.
- Migration 0039 added `cell_sites`, CELLULAR/CELL_SITES, and the OpenCelliD
  source/worker/freshness seeds. No later migration was needed for C4b/C15.

## Verification

- Backend: full Rust test/clippy gates and every ignored DB suite.
- Frontend: 42 Vitest files / full suite, typecheck, lint, build, size budgets.
- CI: test, frontend, lighthouse, migrations, backup-restore, docker, e2e,
  audit, dependency-review.
- Ops: `bootstrap-db-roles.sh` + `check-db-roles.sh` passed on schema 39,
  including `cell_sites`; `backup-restore-smoke.sh` restored a seeded database.
- Deployment: API `/ready` 200, frontend `/` 200, unauthenticated satellite/
  cell tiles 401.

## Open items

1. **C14a 13-column recovery (verification due 2026-12-08 00:14 UTC).**
   The 2026-12-07 export had 107,795 rows: 38,274 were the documented
   14-column layout and 69,521 omitted the deprecated trailing
   `averageSignal`. PR #91 pads the 13-column variant only when lon/lat stay
   usable; the next post-midnight download must confirm
   `thirteen_column≈69,521` and a final `changed` near 107,795. Until then the
   map serves the 38,274 confirmed cells.
2. **Permission-gated sources.** OpenAIP, IMGW, PeeringDB, GPSJam,
   SOTA/POTA/IOTA, HamQTH, TGIF/FreeDMR/EchoLink/RadioID/NXDN, GFW, and EFIS
   stay disabled or link-out only until written terms are on file.
3. **APRS / DVRef.** Both require a real licensed callsign; never invent one.
4. **Optional C4b polish.** A Playwright smoke for the satellite toggle and a
   future satellite detail panel; positions are predictions, not ephemerides.
5. **Dependency PRs.** Dependabot has grouped cargo/npm/actions/docker PRs open;
   triage them separately from Phase C behavior.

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
