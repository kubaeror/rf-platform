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
  Node/SSR runtime. The older foundation roadmap still says Next.js and is now
  stale; update it when touching that document.
- Backend changes were limited to the three prerequisites above.
- `network_sites` has a popover only; Step 4 has no network-site detail endpoint.
- LOS uses `channel_key`; historical resolution still requires a live channel row.
- Scanner and CHIRP both use the current store `asOf`; scanner results re-run
  when the date changes.
- Auth logout/401 clears all non-`me` React Query cache.
- Time-travel URL state is currently `?as_of=` only; `station`, `panel`, `lat`,
  `lon`, and `z` were descoped and must be recorded or implemented in a follow-up.

## Deferred items / known debt

Full per-task list is in the archived ledger. Highest-value follow-ups:

- Add a 300ms `moveend` debounce before updating the station-list bbox.
- Extend URL state to `?station=` (and optionally `panel`/map view).
- Reset/clear Zustand UI state (`asOf`, selected station, scan/LOS overlays) on
  logout so a later login does not reopen the prior session's view.
- Validate provenance `source_url` protocols (http/https only) before rendering
  links.
- Clear scanner scroll position on `asOf` change; prior-date rows can remain
  visible briefly while the new scan loads.
- Add `AbortSignal` to admin user/ingest queries.
- Replace phantom `geojson`/style-spec type imports with direct types.
- Document `VITE_MAP_STYLE_URL` as a Docker build arg; consider brotli
  precompression.
- Backend ETag edge cases (weak/multi-line `If-None-Match`, `Vary`) and the
  wrong-current-password 401 UX (should return 400/422 or opt out of the global
  401 event).
- Add `eslint-plugin-react-hooks` to the frontend lint config.
- Trim unused `clsx`/`tailwind-merge` or standardize on `@/lib/utils`; remove
  dead `tsconfig.node.json`.

## Next steps

1. **Step 6 — live workers + watchdog:** BrandMeister, FM Poland, SondeHub,
   WebSDR, alerts. The Step 5 frontend is the consumer; no frontend work is
   required to start the workers.
2. Before or alongside Step 6, address the highest-value frontend follow-ups
   above (URL state, logout UI reset, source URL validation, moveend debounce).
3. Update `docs/superpowers/plans/2026-10-25-rf-platform-foundation.md` roadmap
   to record Vite instead of Next.js.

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

1. Read this handoff and the archived ledger.
2. Verify `git status` clean and HEAD `1566ea3`.
3. Start Step 6 with a new plan; do not reopen the Step 5 branch.
4. Use `opencode-go/deepseek-v4.1-flash#high` for implementers,
   `opencode-go/deepseek-v4.1-flash#max` for reviewers, and
   `opencode-go/glm-5.3-flash#max` for the final review unless the plan says
   otherwise.
