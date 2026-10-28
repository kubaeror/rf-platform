# Step 5 Frontend Design

**Date:** 2026-10-28
**Status:** Approved
**Scope:** Private RF/spectrum intelligence frontend for the Step 4 API.

## Intent

Build the private, invite-only frontend for the RF platform: a map-first
analysis tool for Polish spectrum data. It serves an analyst at a desk and a
user on a tablet in the field, always online. The frontend consumes the
existing Step 4 API; it does not add public registration, data editing, or new
RF algorithms.

## Users and workflows

- **Analyst (desktop):** search a station, inspect channels and provenance,
  time-travel through snapshots, scan an area, run station-to-point LOS, export
  CHIRP, and review ingest status.
- **Field user (tablet):** the same core map, station, scanner, LOS, and export
  workflows with touch-friendly controls, assuming a working internet
  connection.
- **Admin:** create and manage accounts, reset passwords, deactivate users, and
  inspect ingestion runs.

## Goals

- Map-first interface with `stations`, `links`, and `network_sites` MVT layers.
- Exact `as_of` time travel across map, station detail, scanner, and LOS.
- Station search/list/detail/history with channels and provenance metadata.
- Channel scanner with link budget and audibility classification.
- Station-to-point LOS with curvature, Fresnel radius, and clear/blocked state.
- CHIRP export generated from the active scanner filter result.
- Admin user management and read-only ingest-run status.
- Responsive desktop/tablet layout; Polish UI; dark theme.
- Measured performance budgets and a static deployment with one origin.

## Non-goals

- Offline/PWA, native apps, or phone-first optimization.
- Public registration, email, invites, or password self-service.
- Community reports, watchdogs, live feeds, DEM/terrain, or the
  reference-channel map layer.
- Editing station/channel data or managing ingest runs.
- Server-side rendering or SEO.
- Internationalization beyond Polish.

## Anti-goals

- A map that re-renders through React on every pan/zoom.
- Time-travel that shows tiles and panel data from different dates.
- A desktop-only layout that is unusable on a tablet.
- Shipping MapLibre in the login/admin bundles.
- A second origin, CORS, or a Node server in front of the Rust API.

## Constraints

- One origin: static frontend and `/api/v1` behind the same reverse proxy.
- All data routes require the Step 4 session cookie; state-changing requests
  require `X-CSRF-Token` from the `rf_csrf` cookie.
- API base path is relative `/api/v1`; no configurable cross-origin API URL.
- `as_of=YYYY-MM-DD` is the only time-travel parameter; minimum is
  `2026-01-01`; absent means live.
- MVT URL: `/api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt?as_of=...`.
- Layers: `stations`, `links`, `network_sites`; no `reference_channels`.
- Scanner defaults: sensitivity `-100 dBm`, gain `0 dBi`, loss `0 dB`;
  `AUDIBLE` at/above sensitivity, `MARGINAL` down to 6 dB below, otherwise
  `OUT_OF_RANGE`.
- LOS is geometric only; no terrain/DEM.
- No API response exposes `station_sources.raw`.
- Rust API remains the authority; the frontend only adds the small backend
  changes listed below.
- Manual deployments only; no auto-deploy, webhooks, or previews.

## Approaches considered

### Next.js App Router (rejected)

Good for SSR, SEO, and server-side auth, but the product is a private,
client-heavy WebGL map. A Node runtime adds hydration and an extra deployment
unit without helping map rendering.

### Next.js static export (rejected)

Removes the Node server but keeps Next's runtime and build complexity. Vite
produces a smaller, simpler static SPA for the same result.

### Vite + React + TypeScript + Tailwind + shadcn/ui + MapLibre (chosen)

Static SPA, smallest runtime, direct static caching, and the simplest one-origin
deployment. MapLibre is loaded only on the map route. The trade-off is no
server-side route protection; the API remains the authority and the client
guard is UX only.

## Architecture

- `frontend/` is a Vite SPA. Production build is static files served by Nginx
  or a Coolify static resource; `/api/*`, `/health`, and `/ready` are proxied to
  the Rust API.
- TanStack Query owns server state; Zustand owns UI state (panel, `asOf`,
  selected station, scanner point, filters). React Router owns routes.
- A single `apiFetch` wrapper handles JSON, credentials, CSRF, the API error
  envelope, and 401 events. A separate `apiDownload` handles CHIRP blobs.
- MapLibre is instantiated imperatively in `MapView`; React never re-renders
  the map on pan/zoom. MVT sources use relative URLs and browser HTTP cache.
- URL query params (`as_of`, `station`, `panel`, `lat`, `lon`, `z`) make the
  current view shareable and survive reloads.

## Routes and layout

- `/login` — public login.
- `/map` — protected map shell.
- `/admin/users` — admin-only user management.
- `/admin/ingest-runs` — admin-only ingestion status.
- Unknown routes redirect to `/map` (or `/login` when unauthenticated).

Desktop (≥1024px): full-screen map, 56px top bar, persistent 400px left panel
with tabs **Stacje / Skaner / LOS**, time slider docked at the bottom.

Tablet (768–1023px): full-screen map, condensed top bar, left slide-over panel
(max 420px) with backdrop, 44px minimum touch targets, time slider above the
bottom safe area.

Phone (<768px): best-effort full-screen panel; not a primary target.

## Feature design

### Authentication

- Login form with username/password, loading and error states.
- On success, the API sets `rf_session` and `rf_csrf`; the app fetches
  `/auth/me` and redirects to `returnTo` or `/map`.
- 401 from any JSON request clears auth state and redirects to login with
  `returnTo`. 403 shows an access-denied state.
- Logout and change-password use CSRF. Change-password keeps the current
  session; the API revokes the others.
- Rate-limit 429 shows a retry-later message.

### Map

- OpenFreeMap `dark` style, configurable through `VITE_MAP_STYLE_URL`.
- MapLibre GL JS directly; `tileSize: 512`, `maxzoom: 14`, overzoom beyond.
- Stations: circles colored by status (`ACTIVE` green, `EXPIRED` amber,
  `CONFIRMED_DEAD` gray), labels from callsign or name at z≥10.
- Selected station: GeoJSON halo/ring source.
- Links: lines colored by status; dashed for expired.
- Network sites: points/squares; click shows a popover with tile properties.
  There is no network-site detail endpoint in Step 4.
- Layer toggles and kind/status/source filters apply client-side with
  `setFilter`; the station list uses the same filters through the API.
- `moveend` updates the list bbox after 300ms; hover is throttled.

### Time travel

- Global `asOf`: `null` = live, date = historical.
- Slider from `2026-01-01` to today, plus a **Live** button. Dragging updates a
  local draft; after 150ms the global `asOf` changes.
- Optional play advances one month per 1.5s; pause on interaction.
- Changing `asOf` updates MVT source URLs and invalidates station/scan/LOS
  query keys. Previous data stays visible while loading.
- A station absent at `asOf` shows a clear "not present on this date" state.

### Stations

- Panel list: search (250ms debounce), kind/status/source filters, current map
  bbox when no search query, virtualization, pagination.
- Detail: header badges; operator/permit/network/location/precision/coverage/
  valid_to/data_quality/first/last seen; channels table; provenance metadata;
  paginated history with a readable diff (changed fields and channel
  added/removed/changed).
- Actions: fly to station, open LOS for a channel, export CHIRP for the station.

### Scanner

- Receiver point by map click or map center; marker and radius circle.
- Inputs: radius 1–500km (default 50), frequency min/max in MHz, modulation,
  channel status, source type, advanced sensitivity/gain/loss.
- Results: audibility badge, station, frequency, distance, bearing, EIRP, path
  loss, received power; server order; virtualization; pagination.
- Click a result to select the station and highlight it on the map.
- CHIRP export uses the exact scanner filters (requires backend extension).

### LOS

- Entry from a station channel or the LOS tab.
- Inputs: station, channel (TX/LINK/BROADCAST), target point, target height
  (default 2m), sensitivity/gain/loss.
- Result: distance, bearing, EIRP, path loss, received power, audibility,
  curvature drop, Fresnel radius, clear/blocked.
- Map line: green when clear, red when blocked; target marker.
- Specific 422/404 messages for missing location, missing power, or unknown
  station/channel.

### CHIRP and admin

- CHIRP: fetch blob, use the `Content-Disposition` filename, toast on success;
  limit 5000.
- Admin users: list/search/pagination, create, edit role, activate/deactivate,
  reset password, self-protection errors.
- Admin ingest-runs: list/filter/pagination, auto-refresh every 15s while a run
  is `RUNNING`, read-only.

## Required backend changes

1. **Cache policy:** MVT responses get `ETag` and `Cache-Control`
   (`private, max-age=60` live, `private, max-age=86400, immutable` historical);
   JSON API responses get `Cache-Control: no-store`. Conditional `If-None-Match`
   returns 304.
2. **LOS `channel_key`:** `/api/v1/los` accepts exactly one of `channel_id` or
   `channel_key`. The UI has `channel_key` from station detail; `ChannelSummary`
   has no numeric id. Historical resolution still uses the live channel row and
   `channel_key`.
3. **CHIRP scanner filters:** `/api/v1/export/chirp` accepts optional `lat`,
   `lon`, `radius_km`, `modulation`, `status`, `source_type` so the export
   matches the scanner result exactly.

## Performance budgets

- Login/admin route JS: <180KB gzip.
- Map route JS: <500KB gzip (including MapLibre).
- CSS: <60KB gzip.
- Total initial JS: <700KB gzip.
- Route-level code splitting; MapLibre lazy-loaded only on `/map`.
- TanStack Query caching; MVT HTTP cache + MapLibre tile cache.
- Imperative MapLibre updates; `setFilter` instead of re-rendering.
- Debounce/abort on the time slider; monthly playback.
- Virtualized station and scan tables.
- Hashed assets `immutable`; `index.html` no-cache; gzip/brotli in Nginx.
- CI bundle-size check; Lighthouse on `/login`; map trace with a seeded session.

## Testing

- Vitest + React Testing Library + MSW for API client, auth guard, station
  list/detail/history, scanner, LOS, CHIRP, admin, time slider debounce.
- MapLibre pure helpers tested directly; `MapView` tested with a mock.
- Playwright smoke (optional/CI): login → map tile 200 → station click →
  scanner → CHIRP.
- `tsc --noEmit`, ESLint, `vite build`, size check; existing `make smoke`
  extended with a frontend build/preview check.

## Deployment

- `frontend/Dockerfile`: Node 24 build stage → Nginx alpine runtime.
- Nginx: SPA fallback, `/api` proxy, gzip/brotli, cache headers, CSP allowing
  MapLibre workers (`worker-src blob:`) and OpenFreeMap (`connect-src`,
  `img-src`).
- Coolify: static frontend resource + `/api` proxy; manual deployments only.
- CI: Node 24 job with `npm ci`, lint, typecheck, tests, build, size check.

## Risks

- MapLibre bundle size: lazy load and enforce budgets.
- Missing cache headers: backend change is a prerequisite.
- LOS channel identity: backend `channel_key` change is a prerequisite.
- CHIRP/scanner filter mismatch: backend filter extension is a prerequisite.
- Tablet touch UX: test at 768–1023px and on a real tablet if available.
- CSP vs MapLibre workers/OpenFreeMap: verify the production build.
- Large station sets: MVT + maxzoom + filters + virtualization.
- OpenFreeMap availability: configurable style URL and attribution.

## Decisions

| Decision | Choice | Why |
| --- | --- | --- |
| Framework | Vite + React + TypeScript | Static SPA, smallest runtime, best one-origin caching |
| Map | MapLibre GL JS directly | Avoid React wrapper re-renders; maximum map performance |
| Server state | TanStack Query | Caching, cancellation, stale-while-revalidate |
| UI state | Zustand | Small, selector-based, no Redux overhead |
| UI kit | Tailwind + shadcn/ui | Accessible primitives, small tree-shaken bundle |
| Styling | Dark, OpenFreeMap dark | Matches the RF map product |
| Language | Polish | Primary users and data are Polish |
| Device target | Desktop + tablet, always online | Confirmed by the product owner |
| Time travel | Date slider + Live, monthly play | Interactive without hammering the API |
| Deployment | Static Nginx/Coolify + API proxy | One origin, no Node server |
