# Deferred Register — Steps 4–6

This is the single status source for debt deferred by Steps 4, 5, and 6. It
supersedes the deferred-item sections of the Step 4/5/6 handoffs and the ledger
summaries. Every row has exactly one of the three final statuses:

- **fixed** — already implemented in the repo; evidence is a commit or code path.
- **accepted risk** — consciously not fixed; residual risk and mitigation are
  stated.
- **out of scope** — explicitly excluded product scope; not planned here.

No row is unclassified: every row uses one of the three final statuses, and the
register has no open planned work. Later tasks update their own rows; the
register must not retain `planned` rows after the plan's final phase.

## Already fixed

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Step 5 deep links `?station=` and `?live=` | fixed | n/a | Step 6b added both in `frontend/src/features/time/useDeepLink.ts`; `as_of` is preserved and a live selection wins over a stale station. |
| `VITE_MAP_STYLE_URL` as a Docker build arg | fixed | n/a | `frontend/Dockerfile` declares `ARG VITE_MAP_STYLE_URL` and exposes it to the Vite build; default remains OpenFreeMap dark. |
| Logout/401 React Query cache clearing | fixed | n/a | `frontend/src/features/auth/AuthProvider.tsx` cancels queries and removes every non-`me` cache entry on logout and the unauthorized event. Zustand UI state is reset by Task 1.4 (`394b3a8`). |
| Step 4 MVT cache headers | fixed | n/a | Closed in Step 5: strong `ETag`, per-layer `Cache-Control`, conditional 304, and `no-store` for JSON. Weak/multi-value `If-None-Match` and `Vary` landed in Task 2.2 (`dec37b3`). |
| Step 4 login hardening (trusted proxy IP, password-hash error detail) | fixed | n/a | `a9c3723` reads the last non-empty `X-Forwarded-For` hop and stops echoing password-hash internals; tests live in `auth/rate_limit.rs`. The single-trusted-proxy assumption is documented in `deploy/coolify.md`. |
| DNS rebinding for admin-curated WebSDR URLs | fixed | n/a | `dcb84a7` (`fix: pin websdr dns resolution`) resolves each request hop once and pins the approved addresses in the HTTP client while preserving `Host` and TLS SNI. Residual: network egress controls remain the defence against a compromised receiver host. |
| Historical LOS requires a live channel row | fixed | n/a | `86aa390` (`fix: resolve historical los from state history`) reads `channel_key` from state history, so a channel that exists only in history still resolves. Residual: a `channel_id`-only request still needs a live row to map the id to its key. |
| Historical scans/tiles anchor on live station rows | fixed | n/a | `001862e` (`fix: anchor historical scans on state history`) and `010e466` (`fix: anchor historical tiles on state history`) read state history alone, per decision G1 approved by the execution instruction; current scans/tiles still read live tables. Residual: a row deleted from live remains visible in historical scans/tiles by design. |
| Historical source provenance is current-only | fixed | n/a | `4d01585` (`feat: record station source history`) adds `0011_source_state_history.sql` with the `station_source_state_history` table, trigger, and backfill; `b29336d` (`feat: serve historical station provenance`) reads it for `as_of`. No `raw` is stored or returned. Residual: dates older than the backfill (the latest station snapshot at migration time, or before the first trigger write) return an empty `sources` array. |
| Pre-existing WebSDR English API message | fixed | n/a | `4c2d657` (`fix: localize websdr api messages`) localized the WebSDR admin/API messages and `b4a608c` (`fix: localize remaining websdr validation`) finished the field-validation copy; error codes are unchanged. |

## P0 — security and correctness

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Validate provenance `source_url` before rendering a link | fixed | n/a | `c15c68d` allows only http/https; `javascript:`, `data:`, protocol-relative, and malformed values render as text. `StationDetailPanel` and `safeExternalUrl` tests cover the cases. |
| Redact `ApiConfig` secrets from `Debug` output | fixed | n/a | `1d69691` keeps non-secret fields visible and replaces `database_url`/`redis_url` values in the manual `Debug` output. |
| Wrong current password must not log the user out | fixed | n/a | `5c8fe03` returns 422 for an incorrect `current_password`, preserving the session and avoiding the global unauthorized event; the frontend message/session test covers it. |
| Reset Zustand UI state on logout/401 | fixed | n/a | `394b3a8` resets `asOf`, panel, selected station, filters, map view, scan/LOS overlays, live selection, and tool state; React Query cache clearing is already fixed above. |
| Debounce map `moveend` by 300 ms | fixed | n/a | `8b9ec12` updates once per 300 ms burst; the initial view and explicit fly-to stay immediate, and unmount clears the timer. |

## P1 — performance and quality

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| BBox predicate must use geography/GiST | fixed | n/a | `b78bcd8` removes the geography envelope and uses `ST_Intersects` against generated `location_geom` columns with GiST indexes (`backend/migrations/0014_station_bbox_geometry.sql`); the earlier `98ee2e7` GiST work remains. |
| Harden ETag handling (weak, multi-value, `Vary`) | fixed | n/a | `dec37b3` accepts `W/"..."`, comma-separated validators, and `*`, and adds `Vary` to 200/304. Strong ETag/304 shipped in Step 5. |
| Cancel admin/watchdog queries with `AbortSignal` | fixed | n/a | `e8e2657` passes `{ signal }` through every admin/watchdog query; mutations remain non-cancellable. |
| Reset scanner scroll on `asOf`/filter change | fixed | n/a | `1574ed6` scrolls the results container to the top while preserving old rows until the new query settles. |
| Brotli precompression decision | accepted risk | n/a | Blocked on 2026-11-07. The deployed `nginx:alpine` base is Nginx 1.31.8. The attempted pin `nginx:1.30.6-alpine` (Alpine 3.24.4) ships `nginx-1.30.6-r1`, while `nginx-mod-http-brotli-1.30.6-r0` requires exactly `nginx=1.30.6-r0`; `apk add --no-cache nginx-mod-http-brotli` fails with `nginx-1.30.6-r1 breaks nginx-mod-http-brotli-1.30.6-r0[nginx=1.30.6-r0]`. The built baseline image returns no `br` and still negotiates `gzip`, so gzip remains the supported compression. Revisit when Alpine publishes a Brotli module for a usable base image. |
| Enable `eslint-plugin-react-hooks` | fixed | n/a | `e9d0316` adds the latest compatible plugin and fixes the real findings; narrow inline suppressions need a reason. |
| Declare phantom map type dependencies | fixed | n/a | `52fc793` adds direct `@types/geojson` and `@maplibre/maplibre-gl-style-spec` dev dependencies compatible with MapLibre 6. |
| Remove dead frontend config/deps | fixed | n/a | `dba6b9f` standardizes on `@/lib/utils`, removes direct `clsx`/`tailwind-merge` only where unused, and deletes the unreferenced `tsconfig.node.json`. |
| `?panel` / `?lat` / `?lon` / `?z` URL state | fixed | n/a | `dba6b9f..2b3fe7a` restores and writes panel/map view with `history.replaceState`, validates ranges, and preserves `as_of`/`station`/`live`; follow-ups `8735e96`, `006d7cf`, `a16b7eb`, `6cffcf9`, `01c3de3`, `4a9dd6f`, `aea5fb4`, `42d5af8` add invalid-param cleanup, popstate/logout resets, cross-route dedupe, live-location cleanup, and `returnTo` resync. |

## Step 4 follow-ups (amended tasks)

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Auth timing and rate-limit hardening | fixed | n/a | `e689296` always verifies an Argon2 hash for unknown and inactive accounts; Redis login rate limiting was already present in `auth/rate_limit.rs`, and trusted-proxy IP/password-hash detail landed in `a9c3723`. |
| Duplicated SQL helpers | fixed | n/a | `2e1900d` extracts the shared filter predicates and error mapping for current/historical station summary and count queries in `db/stations.rs` while keeping SQL semantics, bind order, and query plans identical. |
| Test-depth gaps | fixed | n/a | Phases 1–3 map the named gaps to passing tests: DNS `pinned_client_reaches_a_host_without_dns` plus `websdr_checker_follows_redirects_and_revalidates_every_hop`/`websdr_guard_rechecks_redirect_hops`; historical LOS `los_as_of_uses_a_history_only_channel_by_key` and `los_as_of_rejects_a_history_only_channel_by_id`; WebSDR localization `admin_web_sdr_missing_receiver_is_localized`/`admin_web_sdr_localizes_field_validation` and the `frontend/src/features/admin/web-sdrs` suite; scans `historical_scan_survives_live_station_deletion`; tiles `historical_station_and_link_tiles_survive_live_station_deletion`; provenance `station_detail_returns_historical_source_provenance`/`source_state_history_records_old_and_new_provenance_without_raw`; reload payload `load_station_state_preserves_channels_and_empty_lists`. The Brotli row keeps its accepted-risk status until a compatible package exists; city geocoding was fixed in Phase 5. |
| Backfill metadata loss | fixed | n/a | `a4be6c8` and `e7502c7` source history from persisted `station_history.after` state and assert the recovered source/provenance metadata. |

## Step 6 minors

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| `check-schema` partial-retention watermark | fixed | n/a | `86c5592` replaces the zero-max-only exception so a partially pruned `live_repeater_history` does not fail schema validation. |
| `run_health` HTTP/DB integration test | fixed | n/a | `86c5592` adds the ignored DB/HTTP test covering API probes, worker heartbeats, transition alerts, and recovery. |
| Live `hasMore` after dedupe | fixed | n/a | `624be7e` computes the remaining count from raw accumulated rows so “Wczytaj więcej” disappears at the true end. |
| Shared coordinate-error clearing | fixed | n/a | `624be7e` clears only when both lat/lon are empty or revalidates the pair on each change, keeping `aria-invalid`/`aria-describedby` correct. |
| Admin `/workers` NULL-interval alignment | fixed | n/a | `3d0e2a9` aligns `healthy` with the health-loop fallback for NULL `expected_interval_secs`. |
| WebSDR admin test gaps | fixed | n/a | `2983fba` covers cascade delete, duplicate URL 409, empty PATCH 400, normal-user PATCH/DELETE, and activate/deactivate. |
| `0010` non-concurrent index note | fixed | n/a | `deploy/coolify.md` (Migrations section) documents the write-blocking `alert_events` indexes in `0010`, the maintenance window for a large table, and the no-transaction `CREATE INDEX CONCURRENTLY` constraint; the applied migration file is unchanged. |
| DNS rebinding documentation | fixed | n/a | Documented in `README.md` (curated list, `WEBSDR_ALLOW_PRIVATE=false`, redirect/DNS validation, egress mitigation) and linked from `deploy/coolify.md`; pinned-address resolution landed in `dcb84a7` and the closed risk is recorded above. |
| Vitest 20/30 s timeout scoping | accepted risk | n/a | `7e33e75` lowered the global `testTimeout` to 10 s (`frontend/vite.config.ts`) and `asyncUtilTimeout` to 5 s (`frontend/src/test/setup.ts`), but the final gate showed that experiment is not stable: the first cold run passed 326/326, while a second consecutive cold run failed the lazy-route tests `App.test.tsx > renders the dark RF Platform shell without errors` and `shell.test.tsx > shows the persistent panel...` on `route-loading`/`side-panel` with the 5 s `asyncUtilTimeout`. The final-gate fix restored the proven 30 s/20 s global ceilings because lazy-route transforms span every feature file; no per-test override was added. Residual: a hung test can take up to 30 s to fail, and cold transforms are tolerated globally. |
| jsdom canvas notices | fixed | n/a | `4744ea2` stubs `HTMLCanvasElement.prototype.getContext` to return `null` in `frontend/src/test/setup.ts`; `npm test -- --run` passes 326/326 with no `Not implemented: HTMLCanvasElement` notice. |

## Ingestor debt (Phase 4)

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Parser edge cases and fixtures | fixed | n/a | `3f708c1` covers blank fields, invalid values, a synthetic 28-column RRL fixture, and `limit=0`; the real 28-column Radiolink workbook is covered by the fixture row below. |
| Raw JSON and typed-cell fidelity | fixed | n/a | `09ad60c` normalizes raw JSON consistently and preserves typed-cell values where the schema permits. |
| S3/config edge cases | fixed | n/a | `1da8457` and `3a4d47b` cover filename sanitization, empty env values, URL-resolver failures, and the invalid-`RUST_LOG` fallback. |
| Network-site provenance and `ReferenceChannelRow.geometry` | fixed | n/a | `b7f8207` changes the reference-channel geometry handling; network-site provenance refresh/counts were verified by the existing `network_sites_upsert_and_expire` test. |
| `run_snapshots` semantics | fixed | n/a | `4c936f5` adds cutoff/snapshot filtering and partial-count reporting, with tests for both; the `rows_read` max logic pre-existed and is now tested there. |
| `pdftotext` local skip and RRL one-time note | fixed | n/a | `8deb496` adds `make ingest-test-pdf`, which fails with an install hint when `pdftotext` is absent and otherwise runs the ignored `extracts_text_with_pdftotext` test; `README.md` records the `poppler-utils` prerequisite and that CI installs it and exercises the ignored suite via `cargo test -p uke-ingestor -- --ignored` (`.github/workflows/ci.yml`). The README also records that the first RRL re-ingest after the `source_row_hash` change re-inserts affected `station_sources` rows once, with later ingests idempotent. |

## Accepted risks

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| WebPush delivery is deferred | accepted risk | n/a | Deferred feature, not planned in this remediation. The schema keeps `WEBPUSH` as a future channel type, while watchdog validation rejects it with 422. Residual: no push delivery path exists yet. |
| City-level geocoding implementation | fixed | n/a | Gate G4 reversed the 2026-11-04 decision. `7cbdb6d` adds the pinned GeoNames `PL.zip` dump (CC BY 4.0, SHA-256 in `data/geonames-pl-cities.README.md`), derived `data/geonames-pl-cities.tsv`, and `0015_city_centroids.sql`; `5a72535` geocodes only no-coordinate `UNKNOWN` rows during ingest and records the GeoNames provenance; `da0df72` adds `api-server admin backfill-city-centroids [--dry-run] [--batch-size N]`; `a5818eb` labels `CITY` as `Centroid miejscowości` with the approximate note. Exact rows are untouched. Residual: ambiguous or unmatched cities stay `UNKNOWN`, and a centroid is area-level, not an exact station location. |
| Real 28-column Radiolink fixture | fixed | n/a | `backend/crates/uke-ingestor/tests/fixtures/radiolink_28.zip` is a sanitized real 28-column workbook from dane.gov.pl dataset `1066` (resource published 2026-09-30, `linie_radiowe_stan_na_2026-09-25.xlsx`, sheet `wykaz_pozwolen_na_strone_intern`). Operator names, permit numbers, and street addresses were replaced with synthetic values; column order, sheet name, coordinates, frequencies, date/number cell types, and blank patterns are preserved. `parses_real_28_column_workbook` asserts all 28 headers in order, a clean parse, canonical AB/BA grouping, representative fields, and the extra-column raw payload. Residual: future schema drift is not covered until the fixture is refreshed. |

## Final review follow-ups

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Backfill/ingest per-station reload performance | fixed | n/a | `1e72bec` collapses `load_station_state` to one LEFT JOIN query, so a modified station performs three queries instead of five (one existing-row lookup plus before/after reloads). The characterization test `load_station_state_preserves_channels_and_empty_lists` pins both channel entries, channel frequency/ERP/antenna/status fields, and `channels: []`; the full ignored DB suite passes (24 tests). Full cross-station batching remains deferred. |
| Medium-span geodesic bbox edge | fixed | n/a | `b78bcd8` replaces the geography envelope with planar viewport semantics for every span. `0014_station_bbox_geometry.sql` adds generated 4326 geometry columns and GiST indexes to `stations` and `station_state_history` (a table rewrite to schedule in a maintenance window); `push_summary_filters` always uses `s.location_geom` + `ST_MakeEnvelope`. `bbox_uses_planar_high_latitude_corners` covers current and `as_of` reads, and shape tests cover medium, wide-longitude, and 180-degree spans. Residual: a bbox now follows the visible planar rectangle rather than a geodesic envelope. |

## Out of scope

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| APRS | out of scope | n/a | Excluded product scope in the remediation plan's global constraints. |
| Signal Wiki | out of scope | n/a | Excluded product scope in the remediation plan's global constraints. |
| Uniden | out of scope | n/a | Excluded product scope in the remediation plan's global constraints. |
| Device registry dataset 53 | out of scope | n/a | Excluded product scope in the remediation plan's global constraints. |
| Community reports | out of scope | n/a | Excluded product scope in the remediation plan's global constraints. |
| OpenAIP | out of scope | n/a | Excluded airband source; no loading or map layer is planned. |
| DEM/terrain | out of scope | n/a | Excluded product scope; LOS remains geometric and does not use terrain tiles. |
| Reference-channel map layer | out of scope | n/a | Reference-channel data may exist in the schema, but no map layer or API is planned. |
| Raw network-site detail/history endpoints | out of scope | n/a | Superseded in part by C14b: the canonical BTS list/detail is delivered by `/api/v1/bts` and `/bts`, while raw `network_sites` rows keep only their map popover. No raw network-site detail page, endpoint, or history is planned. |
| Automatic deploys/webhooks/previews | out of scope | n/a | Coolify deploys stay manual; no CD webhook, preview, or auto-deploy step may be added. |

## BTS deferred items (C14b)

These rows are the explicit C14b deferrals. Each has one register status and
the trigger that would reopen it.

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| BTS-D01 Manual `merge`/`split` review queue for `AMBIGUOUS` cells and operator/technology conflicts | fixed | n/a | Fala 1, PR #106 (`2294d23`): migration `0043_bts_match_overrides.sql`, `bts_match_overrides` with soft revoke, `GET /api/v1/admin/bts/ambiguous` and override CRUD, `/admin/bts/review-queue`, matcher applies `manual_override` on the next run. Residual: only compatible candidates are offered; incompatible cells stay cell-only by design. |
| BTS-D02 Country-wide BTS search without a map bbox | out of scope | n/a | The API intentionally requires `bbox`; `/bts` is viewport-first. Reopen only with a server-side search design that bounds cost. |
| BTS-D03 Canonical BTS `as_of` history / time travel | out of scope | n/a | The canonical layer is current-only; UKE raw history remains on the existing raw layer and `/bts` rejects `as_of`. Reopen when OpenCelliD history retention and matcher versioning are designed. |
| BTS-D04 OpenCelliD observation history and diffing (`first_seen`/`last_seen` beyond current snapshots) | out of scope | n/a | `cell_sites` is current-only and marks absent rows `active=false`; full historical state is a retention/volume decision. Reopen only when an observation-history retention budget is approved. |
| BTS-D05 Stable cluster aliases for `cell:{min id}` cluster keys | fixed | n/a | Fala 1, PR #106 (`2294d23`): migration `0041_bts_site_aliases.sql`, `bts_site_aliases` stores stable aliases; detail resolves exact site key, then alias, then legacy `cell:{id}`, then 404. Residual: an alias is written only for a matched cluster whose stable key can be derived; a never-matched cell keeps its legacy key. |
| BTS-D06 Additional BTS sources: OSM `external_sites` category BTS, future community reports, other operators/MVNO data | out of scope | n/a | Source isolation forbids merging them into `cell_sites`/`network_sites`; each source needs its own licence and matcher policy. Reopen only for a source with recorded written terms and its own isolation/matcher plan. |
| BTS-D07 BTS watchdogs and alert event types (`BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`, `BTS_EXPIRED`) | fixed | n/a | Migration `0044_bts_site_events.sql` adds the append-only `bts_site_events` stream, its seeded `alert_scan_state` cursor, the `BTS_SITE` entity type, and the matcher/watchdog/API grants; the matcher writes the four event types (one event per site; a direct `site_key` continuation wins over an alias, and absorbed merge predecessors stay silent), prunes only below the cursor after 30 days, and baselines the first successful snapshot with zero events; the watchdog scans the stream as a fourth history stream and builds `BTS_SITE` alerts with the `/bts?site=<site_key>` deep link; the API accepts 13 event types and `/watchdogs` groups the BTS types under **BTS (warstwa pochodna)**. Tests: `cargo test -p worker-runtime --test bts_matcher_db -- --ignored`, `cargo test -p watchdog-bot -- --ignored`, `cargo test -p api-server --test watchdogs -- --ignored`, and the frontend `npm test -- --run`. Residual: BTS alerts are area-only and a TERYT/frequency-only watchdog never matches; the first population is baselined and not announced; retention runs only on successful matcher runs; cluster-key merges/splits cannot be represented perfectly; production delivery is verified with staging or a temporary override, never synthetic rows; event volume scales with changed sites and can burst after a source-gate change. |
| BTS-D08 BTS CSV/GeoJSON export and bulk download | out of scope | n/a | CC BY-SA attribution/ShareAlike and raw-source isolation need a legal/export design first. Reopen only after that design and legal sign-off exist. |
| BTS-D09 BTS coverage/nearest analytics and site-level aggregation beyond the existing `/nearby` cell list | out of scope | n/a | Current `/nearby` returns cells, not canonical sites; revisit after BTS matching stabilises. |
| BTS-D10 Map clustering/heatmap and dense-urban BTS rendering | out of scope | n/a | v1 uses a zoom gate and MVT cap; clustering/aggregation needs a render/perf design. Reopen with measured dense-urban rendering data and a design. |
| BTS-D11 Mobile card layout for the BTS table/detail beyond the shared responsive table | out of scope | n/a | The page follows existing table patterns; dedicated mobile cards can follow after usage data. |
| BTS-D12 Admin-managed MNC/operator aliases (Aero2, CenterNet, MVNOs) | fixed | n/a | Fala 1, PR #106 (`2294d23`): migration `0042_bts_operator_aliases.sql`, `bts_operator_mnc_aliases` with API CRUD, `/admin/bts/operator-aliases`, matcher SELECT and active-alias precedence over the built-in MNC map. Residual: `unknown` is rejected; an MNC with no active alias still stays unmatched. |
| BTS-D13 Shared-mast / multi-operator physical-site grouping | out of scope | n/a | v1 groups by operator site; a shared physical mast needs a separate parent entity and explicit UI semantics. Reopen when a shared-mast parent entity is designed. |
| BTS-D14 Legal sign-off and export policy for CC BY-SA ShareAlike | accepted risk | n/a | Required before public/commercial distribution. Residual: private internal use keeps attribution/notice but does not waive ShareAlike. Reopen before any public or commercial release/export. |
| BTS-D15 BTS data-quality dashboard: unmatched ratio, ambiguous ratio, confidence distribution, location deltas, stale observation counts | fixed | n/a | `GET /api/v1/admin/bts/quality` returns `BtsQualityResponse` (totals, ratios, fixed confidence and location-delta buckets, freshness with stale OpenCelliD cell counts, and the newest ten `bts-matcher` runs) from one read-only repeatable-read snapshot; `/admin/bts/quality` renders the Polish dashboard and links from `/admin/bts` and the admin menu. Aggregates only, never raw payloads. Tests: `cargo test -p api-server --test bts_quality -- --ignored`, `cargo test -p api-server bts_quality`, the frontend `btsQuality.test.tsx`, and `npm test -- --run`. Residual: current snapshot only, no historical warehouse; location delta uses the nearest UKE/OpenCelliD member pair (best case, not worst case); confidence buckets cover `MATCHED` only; percentages are independently rounded and may not sum exactly to 100.0. |
| BTS-D16 Raw OpenCelliD/UKE observation debug UI | out of scope | n/a | v1 shows source members in detail but no raw payload; raw remains unexposed by policy. Reopen only if the raw-exposure policy changes. |
| BTS-D17 `site_category='OTHER'` network sites in the BTS category | out of scope | n/a | `network_sites.OTHER` is still hidden/undefined; decide separately whether it is a separate layer or excluded. |
| BTS-D18 Matcher chained immediately after each OpenCelliD/GSM ingest | out of scope | n/a | v1 runs hourly and is idempotent; event-driven cadence needs worker orchestration/idempotency guarantees. |
| BTS-D19 BTS source/worker admin UX (quality badges, review actions, last match run) beyond Data status | fixed | n/a | Fala 1, PR #106 (`2294d23`): read-only `/admin/bts` overview and `GET /api/v1/admin/bts/overview` show `BTS_MATCH`/`OPENCELLID` state, matcher heartbeat and recent runs, derived counts, and active overrides/applied MCC 260 aliases, with links to the alias and review-queue pages. Residual: `D15` adds the dedicated quality dashboard; this row only covers the overview. |
| BTS-D20 BTS full UI audit follow-ups not specific to BTS: shared map/list filters, admin layout/nav, auth race, `as_of` history for BTS-adjacent panels | out of scope | n/a | These are tracked by the separate UI audit; they are not silently folded into this plan. |

## Closing note

Closed on 2026-11-04 after the remediation branch's Phase 4 and updated on
2026-11-07 for the Phase 5 city-geocoding reversal. The C14b BTS rows were
added on 2026-12-09 and updated on 2026-12-13: BTS-D01, D05, D12, and D19 are
delivered by Fala 1 (PR #106, `2294d23`). Each later task updates its
own rows with the evidence from its commit. At the end of
`/home/ubuntu/.opencode/plan/2026-11-03-deferred-remediation.md`, no `planned`
row may remain: every item must be `fixed`, `accepted risk`, or `out of scope`,
with the residual risk or exclusion still explicit.
