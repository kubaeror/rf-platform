# Deferred Register — Steps 4–6

This is the single status source for debt deferred by Steps 4, 5, and 6. It
supersedes the deferred-item sections of the Step 4/5/6 handoffs and the ledger
summaries. Every row has exactly one status:

- **fixed** — already implemented in the repo; evidence is a commit or code path.
- **planned** — owned by a task in
  `/home/ubuntu/.opencode/plan/2026-11-03-deferred-remediation.md`; the owner is
  `Task N.N`.
- **accepted risk** — consciously not fixed; residual risk and mitigation are
  stated.
- **out of scope** — explicitly excluded product scope; not planned here.

No row is unclassified, and no `planned` row lacks an owner. Later tasks update
their own rows; the register must not retain `planned` rows after the plan's
final phase.

## Already fixed

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Step 5 deep links `?station=` and `?live=` | fixed | n/a | Step 6b added both in `frontend/src/features/time/useDeepLink.ts`; `as_of` is preserved and a live selection wins over a stale station. |
| `VITE_MAP_STYLE_URL` as a Docker build arg | fixed | n/a | `frontend/Dockerfile` declares `ARG VITE_MAP_STYLE_URL` and exposes it to the Vite build; default remains OpenFreeMap dark. |
| Logout/401 React Query cache clearing | fixed | n/a | `frontend/src/features/auth/AuthProvider.tsx` cancels queries and removes every non-`me` cache entry on logout and the unauthorized event. Zustand UI state is reset by Task 1.4 (`394b3a8`). |
| Step 4 MVT cache headers | fixed | n/a | Closed in Step 5: strong `ETag`, per-layer `Cache-Control`, conditional 304, and `no-store` for JSON. Weak/multi-value `If-None-Match` and `Vary` landed in Task 2.2 (`dec37b3`). |
| Step 4 login hardening (trusted proxy IP, password-hash error detail) | fixed | n/a | `a9c3723` reads the last non-empty `X-Forwarded-For` hop and stops echoing password-hash internals; tests live in `auth/rate_limit.rs`. The single-trusted-proxy assumption is documented in `deploy/coolify.md`. |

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
| BBox predicate must use geography/GiST | fixed | n/a | `98ee2e7` replaces the geometry envelope predicate in current and historical station lists so `stations_location_gist` is usable; `bc5bb0d` adds the wide-bbox planar fallback. |
| Harden ETag handling (weak, multi-value, `Vary`) | fixed | n/a | `dec37b3` accepts `W/"..."`, comma-separated validators, and `*`, and adds `Vary` to 200/304. Strong ETag/304 shipped in Step 5. |
| Cancel admin/watchdog queries with `AbortSignal` | fixed | n/a | `e8e2657` passes `{ signal }` through every admin/watchdog query; mutations remain non-cancellable. |
| Reset scanner scroll on `asOf`/filter change | fixed | n/a | `1574ed6` scrolls the results container to the top while preserving old rows until the new query settles. |
| Brotli precompression decision | accepted risk | n/a | The current `nginx:alpine` image is Nginx 1.31.8, while Alpine's `nginx-mod-http-brotli` requires Nginx 1.30.6; gzip remains enabled and is the supported compression. Revisit when a compatible package exists. |
| Enable `eslint-plugin-react-hooks` | fixed | n/a | `e9d0316` adds the latest compatible plugin and fixes the real findings; narrow inline suppressions need a reason. |
| Declare phantom map type dependencies | fixed | n/a | `52fc793` adds direct `@types/geojson` and `@maplibre/maplibre-gl-style-spec` dev dependencies compatible with MapLibre 6. |
| Remove dead frontend config/deps | fixed | n/a | `dba6b9f` standardizes on `@/lib/utils`, removes direct `clsx`/`tailwind-merge` only where unused, and deletes the unreferenced `tsconfig.node.json`. |
| `?panel` / `?lat` / `?lon` / `?z` URL state | fixed | n/a | `dba6b9f..2b3fe7a` restores and writes panel/map view with `history.replaceState`, validates ranges, and preserves `as_of`/`station`/`live`; later fix rounds are included in the range. |

## Step 4 follow-ups (amended tasks)

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Auth timing and rate-limit hardening | fixed | n/a | `e689296` always verifies an Argon2 hash for unknown and inactive accounts; Redis login rate limiting was already present in `auth/rate_limit.rs`, and trusted-proxy IP/password-hash detail landed in `a9c3723`. |
| Duplicated SQL helpers | fixed | n/a | `2e1900d` extracts the shared filter predicates and error mapping for current/historical station summary and count queries in `db/stations.rs` while keeping SQL semantics, bind order, and query plans identical. |
| Test-depth gaps | accepted risk | n/a | `a9c3723` plus Task 4.9 added schema/constraint/backfill coverage, and no further named gaps were reproducible from the repo. Residual: additional coverage could be broader. |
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
| DNS rebinding documentation | fixed | n/a | Documented in `README.md` (curated list, `WEBSDR_ALLOW_PRIVATE=false`, redirect/DNS validation, egress mitigation) and linked from `deploy/coolify.md`; the residual risk stays accepted below. |
| Vitest 20/30 s timeout scoping | accepted risk | n/a | The global 30 s `testTimeout` (`frontend/vite.config.ts`) and 20 s `asyncUtilTimeout` (`frontend/src/test/setup.ts`) are kept intentionally: lazy-route tests span every feature file, so per-test scoping would be easy to miss. Comments point at this register and behavioral assertions are unchanged. Residual cost: a hung test can take up to 30 s to fail, and cold transforms are still tolerated. |

## Ingestor debt (Phase 4)

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Parser edge cases and fixtures | fixed | n/a | `3f708c1` covers blank fields, invalid values, a synthetic 28-column fixture, and `limit=0`; the fixture's shape is tracked as an accepted risk below. |
| Raw JSON and typed-cell fidelity | fixed | n/a | `09ad60c` normalizes raw JSON consistently and preserves typed-cell values where the schema permits. |
| S3/config edge cases | fixed | n/a | `1da8457` and `3a4d47b` cover filename sanitization, empty env values, URL-resolver failures, and the invalid-`RUST_LOG` fallback. |
| Network-site provenance and `ReferenceChannelRow.geometry` | fixed | n/a | `b7f8207` changes the reference-channel geometry handling; network-site provenance refresh/counts were verified by the existing `network_sites_upsert_and_expire` test. |
| `run_snapshots` semantics | fixed | n/a | `4c936f5` adds the test covering `rows_read`; the snapshot/cutoff handling and the max logic pre-existed. |
| City-level geocoding decision | accepted risk | n/a | Task 4.6 decided not to geocode city-only amateur records; see `docs/superpowers/specs/2026-11-03-city-geocoding-decision.md`. Residual: records stay `location NULL`/`UNKNOWN`, and implementation is not planned. |
| `pdftotext` local skip and RRL one-time note | fixed | n/a | `README.md` (PDF sources and RRL one-time re-insert paragraphs) records that the ignored `extracts_text_with_pdftotext` test needs `poppler-utils`, which CI installs and exercises via `cargo test -p uke-ingestor -- --ignored` (`.github/workflows/ci.yml`), and that the first RRL re-ingest after the `source_row_hash` change re-inserts affected `station_sources` rows once, with later ingests idempotent. |

## Accepted risks

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| DNS rebinding for admin-curated WebSDR URLs | accepted risk | n/a | The worker revalidates DNS and redirects, and the receiver list is curated. Residual: an allowed hostname can still resolve differently between validation and fetch; network egress controls are the mitigation. |
| Historical source provenance is current-only | accepted risk | n/a | Station/channel state is historical, but `station_sources` metadata is returned current-only. Residual: an old snapshot cannot show the provenance exactly as it stood then. |
| Historical LOS requires a live channel row | accepted risk | n/a | LOS resolves `channel_key` against live rows even with `as_of`. Residual: a channel that exists only in state history cannot be used for historical LOS. |
| WebPush delivery is deferred | accepted risk | n/a | Deferred feature, not planned in this remediation. The schema keeps `WEBPUSH` as a future channel type, while watchdog validation rejects it with 422. Residual: no push delivery path exists yet. |
| City-level geocoding implementation | accepted risk | n/a | Task 4.6 decided against it (`docs/superpowers/specs/2026-11-03-city-geocoding-decision.md`): a city centroid is not a station location, and the license/maintenance cost is not justified. Residual: city-only amateur records stay `location NULL`/`UNKNOWN`; any future `CITY`-precision feature needs a versioned dataset, attribution, and a separate migration/backfill task. |
| Historical scans/tiles anchor on live station rows | accepted risk | n/a | Documented in `backend/crates/api-server/src/db/scan.rs` and `db/tiles.rs`. Residual: a station deleted from live disappears from historical scans/tiles while list/detail can still time-travel it; revisit with a deletion policy. |
| Real 28-column Radiolink fixture | accepted risk | n/a | No sanitized real 28-column Radiolink workbook is available. The parser is covered by the 18-column fixture that uses the real Radiolink headers (`backend/crates/uke-ingestor/tests/radiolink.rs`) plus the RRL extra-column forward-compatibility test (`backend/crates/uke-ingestor/tests/rrl.rs`). Residual: future Radiolink schema drift is not covered. Revisit when a sanitized real workbook is available. |

## Final review follow-ups

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Backfill/ingest per-station reload performance | accepted risk | n/a | Documented above `load_station_state` in `backend/crates/uke-ingestor/src/db.rs`: history payloads need the persisted first/last-seen snapshots, operator/source provenance, and channel last-seen values after each station's writes. Each reload is two queries, and a modified station costs up to five probes (existing-row lookup plus before/after reloads). Batching would have to correlate station and channel rows across the batch and risks changing history payloads. Residual: extra queries on large batches. Revisit when profiling shows the DB reload dominates ingest time. |
| Medium-span geodesic bbox edge | accepted risk | n/a | The bbox predicate uses a geography envelope for spans under 180°, so its edges are geodesics, while spans of 180° or more keep the planar fallback. Residual: a medium-span box at high latitude can include points outside its planar corners (the geodesic bulge); the geodesic semantics are intentional and `db/stations.rs` pins the predicate with a high-latitude shape test. |
| Popstate to missing/malformed map params, logout URL map params, remaining Task 2.9 URL edges | accepted risk | n/a | Valid `panel`/`lat`/`lon`/`z` params are restored and written, and malformed map params are ignored (`time.test.tsx`). Residual: a popstate without a complete map view keeps the current view, and logout does not strip map query params. |
| Synthetic 28-column fixture is not a real Radiolink shape | accepted risk | n/a | The fixture exercises the 28-column parser path. Residual: it does not prove compatibility with actual Radiolink output, so a real sample should be added if one becomes available. |
| Pre-existing WebSDR English API message | accepted risk | n/a | The message predates this remediation and is unchanged. Residual: the API copy remains English-only; localization is outside this branch's scope. |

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
| Network-site detail endpoints | out of scope | n/a | Explicit product exclusion: `network_sites` keeps its map popover only; no network-site detail page, endpoint, or history is planned. |
| Automatic deploys/webhooks/previews | out of scope | n/a | Coolify deploys stay manual; no CD webhook, preview, or auto-deploy step may be added. |

## Closing note

Closed on 2026-11-04 after the remediation branch's Phase 4. Each later task
updates its own rows with the evidence from its commit. At the end of
`/home/ubuntu/.opencode/plan/2026-11-03-deferred-remediation.md`, no `planned`
row may remain: every item must be `fixed`, `accepted risk`, or `out of scope`,
with the residual risk or exclusion still explicit.
