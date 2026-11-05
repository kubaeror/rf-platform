# Step 5 Frontend Handoff — merged to Master

## Current state

- **Repository:** `/home/ubuntu/rf-platform`
- **Branch:** `Master`
- **HEAD:** `1566ea3` — `merge: add frontend step 5`
- **Parent:** `5d41e81` — `fix: bind scanner to current as-of and clear auth cache`
- **Base before Step 5:** `59eba91` — `docs: add step 5 frontend design`
- **Working tree:** clean
- **Step 5 branch:** `step5-frontend` merged and deleted
- **Step 5 worktree:** removed
- **Plan:** `/home/ubuntu/.opencode/plan/2026-10-28-step5-frontend.md`
- **Spec:** `docs/superpowers/specs/2026-10-28-step5-frontend-design.md` (commit `59eba91`)
- **SDD artifacts:** `/tmp/opencode/step5-frontend-sdd-artifacts/2026-10-28-step5-frontend/`

Step 5 is complete: the private, map-first frontend is built, reviewed, and
merged. The final whole-branch review returned one Important scanner/time-travel
defect, which was fixed and re-reviewed clean.

**Post-Step 6 reconciliation (2026-11-03):** Step 6b implemented `?station=` and
`?live=` URL state in `frontend/src/features/time/useDeepLink.ts`, and Task 2.9
fixed `?panel`/`?lat`/`?lon`/`?z`. Every Step 5 debt item now has one status in
`2026-11-03-deferred-register.md`.

## What shipped

### Backend prerequisites

- `GET /api/v1/map/tiles/...` now returns strong `ETag` and `Cache-Control`
  (`private, max-age=60` live; `private, max-age=86400, immutable` historical);
  conditional `If-None-Match` returns 304. JSON API responses are `no-store`.
- `GET /api/v1/los` accepts exactly one of `channel_id` or `channel_key`; the
  response always reports the live numeric channel id.
- `GET /api/v1/export/chirp` accepts optional `lat`, `lon`, `radius_km`,
  `modulation`, `status`, and `source_type`, matching the scanner filter.

### Frontend

- Vite 8 + React 19 + TypeScript 5.9 + Tailwind 4 + shadcn/ui (Radix) +
  MapLibre GL JS 6; static SPA behind the same origin as the API.
- Session auth: login/logout/change-password, HttpOnly cookie + CSRF,
  401 redirect, protected/admin routes, open-redirect-safe `returnTo`.
- Responsive desktop/tablet shell: persistent sidebar on desktop, slide-over
  with 44px touch targets on tablet; Polish dark UI.
- MapLibre map with `stations`, `links`, `network_sites` MVT layers, layer
  toggles/filters, selected-station halo, network-site popover, scan circle,
  LOS line/target, and style-load-safe lifecycle.
- Exact `as_of` time travel: URL/store sync, 150ms debounce, Live button,
  monthly playback; map, station detail/list/history, scanner, LOS and CHIRP
  all follow the current date.
- Station explorer: search/filters/bbox list with virtualization, detail with
  channels/provenance, history diff, fly-to, LOS and CHIRP actions.
- Scanner: point/radius, frequency/modulation/status/source filters, receiver
  defaults, audibility badges, link-budget columns, pagination, CHIRP export.
- LOS: station/channel/target form, link budget + curvature/Fresnel/clear
  result, green/red map overlay with target marker.
- Admin: user management (create/edit/reset/deactivate) and read-only
  ingest-run status with 15s polling while `RUNNING`.
- Performance: route-level lazy loading, MapLibre isolated to the map route,
  budget script (entry 109.0KB, map 288.7KB, CSS 21.7KB, total 492.0KB gzip),
  Lighthouse 0.98/1.00 on `/login`.
- Deployment: multi-stage Dockerfile, Nginx SPA fallback + `/api` proxy +
  cache/security headers/CSP, Coolify docs, CI frontend job, Makefile targets,
  smoke integration, Playwright E2E.

## Verification

On the merged `Master` tree:

- `cd backend && cargo test --workspace` — green.
- `cd frontend && npm ci` — green.
- `npm test -- --run` — **147/147**.
- `npm run lint`, `npm run typecheck`, `npm run build` — green.
- `npm run size` — all budgets PASS (see above).

On the final Step 5 branch (same tree as the merge):

- `make frontend-e2e` — green (login → map tile 200 → station search/detail →
  scan → CHIRP download).
- `SMOKE_SKIP_COMPOSE=1 make smoke` — `smoke ok`.
- Final review re-ran `tsc --noEmit` and 141/141 Vitest before the last fix
  wave; the fix wave then reached 147/147.

## Environment

- Project PostGIS for local DB tests: `postgres://rf:rf_dev_password@localhost:5433/rf_platform`
  (`rf-postgis-test`). Port `5432` is an unrelated listener.
- Redis: `redis://127.0.0.1:6379`.
- Node 24.20.0, npm 11.19.0.
- Playwright Chromium installed under `~/.cache/ms-playwright`; Lighthouse uses
  `CHROME_PATH` pointing at it.
- Docker available; no sudo.
- `pdftotext`/poppler is not installed, so the pre-existing
  `extracts_text_with_pdftotext` ingestor test fails locally; CI installs
  `poppler-utils`.
- The frontend has no committed `.env`; defaults use OpenFreeMap dark. A local
  `.env` is gitignored.

## Important decisions

- Frontend stack: **Vite + React**, not Next.js. Static SPA, one origin, no
  Node/SSR runtime. This is the historical rejected-stack note; the older
  foundation, core-models, and uke-ingestor roadmaps were reconciled to Vite 8 +
  React 19 + MapLibre in Task 0.1 (2026-11-03).
- Backend changes were limited to the three prerequisites above.
- `network_sites` has a popover only; Step 4 has no network-site detail endpoint.
- LOS uses `channel_key`; historical resolution still requires a live channel row.
- Scanner and CHIRP both use the current store `asOf`; scanner results re-run
  when the date changes.
- Auth logout/401 clears all non-`me` React Query cache.
- Time-travel URL state is `?as_of=` (Step 5), plus `?station=` and `?live=`
  (Step 6b, `useDeepLink.ts`). `panel`, `lat`, `lon`, and `z` were implemented
  in Task 2.9; the status is tracked in
  `2026-11-03-deferred-register.md`.

## Deferred items / known debt

Full per-task list is in the archived ledger; every item now has one status in
`2026-11-03-deferred-register.md`. After Step 6:

- **Fixed in Step 6b:** `?station=` and `?live=` deep links. The URL carries at
  most one selection, and `as_of` survives.
- **Fixed in Step 5:** `VITE_MAP_STYLE_URL` is a Docker build arg
  (`frontend/Dockerfile`); logout/401 clears the non-`me` React Query cache; MVT
  cache headers closed the Step 4 gap.
- **Fixed during remediation:** 300 ms `moveend` debounce (Task 1.5); Zustand UI
  reset on logout/401 (Task 1.4); `source_url` protocol validation (Task 1.1);
  scanner scroll reset on `asOf` change (Task 2.4); `AbortSignal` for
  admin/watchdog queries (Task 2.3); phantom map type imports (Task 2.7);
  `eslint-plugin-react-hooks` (Task 2.6); dead `clsx`/`tailwind-merge`/
  `tsconfig.node.json` (Task 2.8); ETag edge cases (Task 2.2);
  wrong-current-password 422 UX (Task 1.3); `?panel`/map-view URL state
  (Task 2.9). Evidence is in `2026-11-03-deferred-register.md`.
- **Accepted risk:** historical source provenance is current-only; brotli
  accepted risk (Task 2.5) — gzip-only; city-level geocoding was decided
  against by Task 4.6, so city-only records stay `location NULL`/`UNKNOWN`
  (`docs/superpowers/specs/2026-11-03-city-geocoding-decision.md`).
- **Out of scope:** `network_sites` keeps its popover only; network-site detail
  endpoints are an explicit product exclusion.

This section is a reconciled pointer, not an open to-do list. Do not read it as
work outside the register.

## Next steps

1. **Step 6 is complete:** live feeds and watchdogs merged at `18e6cb9`
   (`merge: add live feeds and watchdogs`). This handoff stays as the Step 5
   record; do not reopen the Step 5 branch.
2. Step 5 debt is not tracked here. Use
   `2026-11-03-deferred-register.md`; `?panel`/map-view URL state was fixed by
   Task 2.9 of
   `/home/ubuntu/.opencode/plan/2026-11-03-deferred-remediation.md`, and the
   register records the evidence.
3. The foundation, core-models, and uke-ingestor roadmaps now record Vite 8 +
   React 19 + MapLibre instead of Next.js (Task 0.1).

## Useful commands

```bash
cd /home/ubuntu/rf-platform

# Backend
cd backend && cargo test --workspace
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
REDIS_URL=redis://127.0.0.1:6379 \
  cargo test -p api-server -- --ignored

# Frontend
cd frontend
npm ci
npm test -- --run
npm run lint
npm run typecheck
npm run build
npm run size

# E2E / smoke (API + DB + Redis + seeded data required)
cd /home/ubuntu/rf-platform && make frontend-e2e
cd /home/ubuntu/rf-platform && SMOKE_SKIP_COMPOSE=1 make smoke
```

## Compact checklist

1. Read this handoff and `2026-11-03-deferred-register.md`.
2. Step 5 is merged at `1566ea3`; do not reopen the Step 5 branch.
3. Step 6 is merged at `18e6cb9`; live/watchdog work is complete.
4. Deferred items map to tasks in
   `/home/ubuntu/.opencode/plan/2026-11-03-deferred-remediation.md`; the
   register rows carry their final status. Update the register rather than this
   historical handoff.
