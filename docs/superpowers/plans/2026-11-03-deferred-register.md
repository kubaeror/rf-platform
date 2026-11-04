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
| Logout/401 React Query cache clearing | fixed | n/a | `frontend/src/features/auth/AuthProvider.tsx` cancels queries and removes every non-`me` cache entry on logout and the unauthorized event. Zustand UI state is still Task 1.4. |
| Step 4 MVT cache headers | fixed | n/a | Closed in Step 5: strong `ETag`, per-layer `Cache-Control`, conditional 304, and `no-store` for JSON. Weak/multi-value `If-None-Match` and `Vary` remain Task 2.2. |
| Step 4 login hardening (trusted proxy IP, password-hash error detail) | fixed | n/a | `a9c3723` reads the last non-empty `X-Forwarded-For` hop and stops echoing password-hash internals; tests live in `auth/rate_limit.rs`. The single-trusted-proxy assumption is documented in `deploy/coolify.md`. |

## P0 — security and correctness

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Validate provenance `source_url` before rendering a link | planned | Task 1.1 | Allow only http/https; `javascript:`, `data:`, protocol-relative, and malformed values must render as text. |
| Redact `ApiConfig` secrets from `Debug` output | planned | Task 1.2 | Manual `Debug` keeps non-secret fields visible and replaces `database_url`/`redis_url` values. |
| Wrong current password must not log the user out | planned | Task 1.3 | Return 400/422 instead of 401 for an incorrect `current_password`, preserving the session and avoiding the global unauthorized event. |
| Reset Zustand UI state on logout/401 | planned | Task 1.4 | Reset `asOf`, panel, selected station, filters, map view, scan/LOS overlays, live selection, and tool state. React Query cache clearing is already fixed above. |
| Debounce map `moveend` by 300 ms | planned | Task 1.5 | One update per 300 ms burst; the initial view and explicit fly-to stay immediate; unmount clears the timer. |

## P1 — performance and quality

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| BBox predicate must use geography/GiST | planned | Task 2.1 | Replace the geometry envelope predicate in current and historical station lists so `stations_location_gist` is usable. |
| Harden ETag handling (weak, multi-value, `Vary`) | planned | Task 2.2 | Accept `W/"..."`, comma-separated validators, and `*`; add `Vary` to 200/304. Strong ETag/304 already shipped in Step 5. |
| Cancel admin/watchdog queries with `AbortSignal` | planned | Task 2.3 | Pass `{ signal }` through every admin/watchdog query; mutations remain non-cancellable. |
| Reset scanner scroll on `asOf`/filter change | planned | Task 2.4 | Scroll the results container to the top while preserving old rows until the new query settles. |
| Brotli precompression decision | accepted risk | n/a | Pinned `nginx:alpine` is Nginx 1.31.8, while Alpine's `nginx-mod-http-brotli` requires Nginx 1.30.6; gzip remains enabled and is the supported compression. Revisit when a compatible package exists. |
| Enable `eslint-plugin-react-hooks` | planned | Task 2.6 | Add the latest compatible plugin and fix real findings; narrow inline suppressions need a reason. |
| Declare phantom map type dependencies | planned | Task 2.7 | Add direct `geojson` and `@maplibre/maplibre-gl-style-spec` dev dependencies compatible with MapLibre 6, or replace the imports with local aliases. |
| Remove dead frontend config/deps | planned | Task 2.8 | Standardize on `@/lib/utils`; remove direct `clsx`/`tailwind-merge` only if unused; delete unreferenced `tsconfig.node.json`. |
| `?panel` / `?lat` / `?lon` / `?z` URL state | planned | Task 2.9 | Restore and write panel/map view with `history.replaceState`, validate ranges, and preserve `as_of`/`station`/`live`. |

## Step 4 follow-ups (amended tasks)

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Auth timing and rate-limit hardening | planned | Task 1.6 | Redis login rate limiting already exists in `auth/rate_limit.rs`; trusted-proxy IP hardening and password-hash error detail landed in `a9c3723`. Remaining gap: verify a dummy Argon2 hash for unknown and inactive accounts so login timing does not distinguish them. |
| Duplicated SQL helpers | planned | Task 4.8 | Extract the shared filter predicates and error mapping for current/historical station summary and count queries in `db/stations.rs`; keep SQL semantics, bind order, and query plans identical. |
| Test-depth gaps | planned | Task 4.9 | `a9c3723` added schema/constraint coverage, but the named Step 4 test-depth gaps remain; Task 4.9 closes them with behavioral tests, not coverage padding. |
| Backfill metadata loss | planned | Task 4.9 | Preserve source/provenance fields available in `station_history.after` in `admin/backfill.rs` and assert the recovered metadata; `a9c3723` did not close this theme. |

## Step 6 minors

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| `check-schema` partial-retention watermark | planned | Task 3.1 | Replace the zero-max-only exception so a partially pruned `live_repeater_history` does not fail schema validation. |
| `run_health` HTTP/DB integration test | planned | Task 3.1 | Cover API probes, worker heartbeats, transition alerts, and recovery in an ignored DB/HTTP test. |
| Live `hasMore` after dedupe | planned | Task 3.2 | Compute the remaining count from raw accumulated rows so “Wczytaj więcej” disappears at the true end. |
| Shared coordinate-error clearing | planned | Task 3.2 | Clear only when both lat/lon are empty or revalidate the pair on each change; keep `aria-invalid`/`aria-describedby` correct. |
| Admin `/workers` NULL-interval alignment | planned | Task 3.3 | Align `healthy` with the health-loop fallback for NULL `expected_interval_secs`, or document the intentional difference. |
| WebSDR admin test gaps | planned | Task 3.3 | Cover cascade delete, duplicate URL 409, empty PATCH 400, normal-user PATCH/DELETE, and activate/deactivate. |
| `0010` non-concurrent index note | fixed | n/a | `deploy/coolify.md` (Migrations section) documents the write-blocking `alert_events` indexes in `0010`, the maintenance window for a large table, and the no-transaction `CREATE INDEX CONCURRENTLY` constraint; the applied migration file is unchanged. |
| DNS rebinding documentation | fixed | n/a | Documented in `README.md` (curated list, `WEBSDR_ALLOW_PRIVATE=false`, redirect/DNS validation, egress mitigation) and linked from `deploy/coolify.md`; the residual risk stays accepted below. |
| Vitest 20/30 s timeout scoping | accepted risk | n/a | The global 30 s `testTimeout` (`frontend/vite.config.ts`) and 20 s `asyncUtilTimeout` (`frontend/src/test/setup.ts`) are kept intentionally: lazy-route tests span every feature file, so per-test scoping would be easy to miss. Comments point at this register and behavioral assertions are unchanged. Residual cost: a hung test can take up to 30 s to fail, and cold transforms are still tolerated. |

## Ingestor debt (Phase 4)

| Item | Status | Owner | Evidence / residual risk |
| --- | --- | --- | --- |
| Parser edge cases and fixtures | planned | Task 4.1 | Cover blank fields, invalid values, a real 28-column fixture, and `limit=0`. |
| Raw JSON and typed-cell fidelity | planned | Task 4.2 | Normalize raw JSON consistently and preserve typed-cell values where the schema permits. |
| S3/config edge cases | planned | Task 4.3 | Cover filename sanitization, empty env values, URL-resolver failures, and the invalid-`RUST_LOG` fallback. |
| Network-site provenance and `ReferenceChannelRow.geometry` | planned | Task 4.4 | Fix provenance refresh/counts and reference-channel geometry handling. |
| `run_snapshots` semantics | planned | Task 4.5 | Respect `snapshot`/cutoff, report partial counts on error, and fix the `rows_read` maximum. |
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

Each later task updates its own rows with the evidence from its commit. At the
end of `/home/ubuntu/.opencode/plan/2026-11-03-deferred-remediation.md`, no
`planned` row may remain: every item must be `fixed`, `accepted risk`, or
`out of scope`, with the residual risk or exclusion still explicit.
