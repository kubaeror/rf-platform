# RF Platform frontend

Private, map-first SPA for the RF Platform API. Built with Vite 8, React 19,
TypeScript, Tailwind CSS 4, Radix/shadcn UI primitives, TanStack Query,
MapLibre GL, and Sonner.

## Requirements

- Node 24.20.0
- npm 11.19.0

## Commands

```bash
npm ci
npm run dev        # Vite dev server on http://localhost:5173
npm run build      # type-check and produce static assets in dist/
npm run preview    # serve the production build
npm run size       # enforce gzip bundle budgets (entry, map+worker, CSS, fonts, total)
npm run test:size-budget # node:test coverage of the bundle budget checker
npm run lighthouse # Lighthouse CI on fixture /login, /map, /bts, /network, /admin/network (desktop + mobile)
npm run lint       # ESLint + jsx-a11y + colour-token restrictions
npm run typecheck  # tsc --noEmit
npm test -- --run  # Vitest once
npx playwright test # fixture app/axe/visual suite (desktop, tablet, mobile)
```

`npm run size` requires a fresh `npm run build` (it reads
`dist/.vite/manifest.json` and emitted `dist/assets/`). It counts the MapLibre
`maplibre-gl-worker-*.js` asset and the two WOFF2 fonts, fails if an unexpected
font subset is emitted, and enforces gzip budgets: entry JS <= 220 KB, MapLibre
chunk + worker <= 700 KB, CSS <= 90 KB, fonts <= 60 KB, total JS + worker <=
1600 KB (measured baseline ~179.6/452.3/27.3/57.7/1027.5 KB; after Wave 7
~181.8/452.3/27.5/57.7/1104.9 KB; see the script comments). These limits were
raised on 2026-12-18 from 180/500/60/60/1100 KB for the Wave 6 `/network`
page and Wave 7 lazy tabs (`Trasy`, `Punkty lądowania`, `Łączność`,
`Przepustowość`, `ASN i routing`, `Awarie i ruch`, `Pokrycie`, `Historia i
trendy`, `Ścieżki i odporność`), lazy `/admin/network`, new map layers
(`fiber-routes`, `submarine-cables`, `submarine-landings`,
`network-performance`, `network-coverage`, `network-asn-presence`,
`network-outage-events`, `path-highlight`), and dependency-free charts/SVG
(no chart library). Fonts stay at 60 KB, MapLibre must stay in the lazy `/map`
chunk and is not imported by the `NetworkPage`/`NetworkAdminPage` chunks, and
Lighthouse/axe/overflow gates are unchanged. `npm run test:size-budget` runs
the `node:test` suite for the checker and is enforced in CI.

`npm run lighthouse` builds the fixture bundle once with
`VITE_FIXTURE_MODE=true`, then starts the deterministic fixture server for each
profile and audits `/login`, `/map`, `/bts`, `/network`, and `/admin/network`
(admin fixture cookie via `scripts/fixtures/lhci-auth.cjs`) in both desktop
and mobile profiles (three runs per URL, median assertions) with
accessibility audits required to score 1. The fixture server does not rebuild per profile. It uses
`CHROME_PATH` when set and otherwise falls back to Playwright's bundled
Chromium (`npx playwright install chromium`); reports are written to
`lighthouse-report/desktop/` and `lighthouse-report/mobile/`. `npm run
lighthouse` needs no live backend or external tile host.

The dev and preview servers proxy `/api`, `/health`, and `/ready` to the Rust
API at `http://127.0.0.1:8080`.

`playwright.config.ts` has two modes:

- Default `npx playwright test` runs `e2e/app/*.spec.ts` in `app-desktop`
  (1440x900), `app-tablet` (768x1024, touch), and `app-mobile` (390x844,
  touch), with `app-mobile-360` (360x800) and `app-desktop-1024` (1024x768)
  dedicated to the overflow suite, against `scripts/fixtures/fixture-server.mjs`,
  which serves `dist/` with SPA fallback, mocked `/api/v1/...` JSON/MVT
  responses, local MapLibre styles, and fixture auth (`rf_fixture_auth=admin`;
  `/login` stays anonymous). It covers every route smoke/axe, error screens
  (top-level and nested 404, `/auth/me` failure, route chunk failure), no
  horizontal overflow, responsive navigation (mobile bottom nav hidden and
  desktop sidebar active at 1024px), both themes, keyboard navigation,
  dialogs/sheets with Polish close and focus restore, the `?` help dialog
  (input exclusion, tabs, glossary search, axe and overflow), `/changelog` and
  `/settings` smoke/axe/overflow, settings export/import and default-map-view
  scenarios, map keyboard/time-travel
  controls, saved view/preset and favorite flows, station/BTS watchdog creation
  from detail panels, the measurement deep link, and quiet-hours/daily-digest
  scheduling, map views menu geometry,
  tablet map popover geometry, the `/network` (**Sieć i miasta**) fixtures
  (city list/detail/compare, facilities, IXPs, sources with pending source,
  analytics, declared self-reported IXP capacity note, 360/1024 overflow and
  axe), four current-only Wave 6 network map layers (`network_cities`,
  `network_city_boundaries`, `network_facilities`, `network_ixps`, with
  `?layers=network-cities,network-facilities` deep link), the Wave 7 route/
  performance/coverage/ASN/outage/path layers and PNG export, `/admin/network`
  fixture admin console, and visual baselines in
  `e2e/app/visual.spec.ts-snapshots/` (desktop, tablet and mobile; update with
  `npx playwright test e2e/app/visual.spec.ts --update-snapshots`, or delete
  the PNGs and use `--update-snapshots=missing` to force a full rewrite below
  the 1% pixel tolerance). The open-data external-links baseline runs on
  desktop/tablet only and the bottom-nav More sheet baseline runs on
  mobile/tablet only; each popover geometry test is scoped to its viewport
  project.
- Real-backend specs remain `e2e/smoke.spec.ts`, `e2e/live.spec.ts`, and
  `e2e/watchdogs.spec.ts`. Run them with `make frontend-e2e` from the
  repository root (or `PW_REAL_BACKEND=1 npx playwright test --project=real-chromium`,
  or `PW_REAL_BACKEND=1 npx playwright test` which selects only the
  real-backend project); that mode starts `vite preview` on port 4173 proxying to the API at 8080 and
  reads credentials as documented in the root `README.md`.

The fixture server injects runtime MapLibre style overrides
(`window.__RF_MAP_STYLE_*_URL__`) into `index.html`. `getMapStyleUrl()` honors
those globals only when the bundle is built with `VITE_FIXTURE_MODE=true`; the
Playwright and Lighthouse fixture commands set that flag for their fixture
builds, while production and Docker builds leave it unset and still use the
build-time `VITE_MAP_STYLE_*` values (defaults: positron/dark). `frontend/.npmrc`
sets `legacy-peer-deps=true` because `eslint-plugin-jsx-a11y` 6.10.2 declares an
ESLint <=9 peer range while the project uses ESLint 10 flat config.

## Help, shortcuts, glossary, and changelog

The app and map shells register a global `?` shortcut (ignored inside
`input`/`textarea`/`select`/`contenteditable`, with Ctrl/Cmd/Alt modifiers or
auto-repeat, or while another Radix dialog/alert dialog/menu is open) that
opens the lazy `HelpDialog` from
`src/features/help/`. The lazy chunk shows an accessible `Ładowanie pomocy…`
status while loading and a local Polish error with retry/dismiss if loading
fails. Its tabs show the accessible shortcuts table
(`ShortcutsTab.tsx` + `shortcuts.ts`, matching the actual map and shell
bindings), a locally searchable Polish glossary (`GlossaryTab.tsx` +
`glossary.ts` + `SearchField`), and links to About/RODO, export pages, map,
tools, and the changelog. The user menu exposes **Pomoc i skróty** and **Co
nowego**; the About footer and Tools header open the glossary dialog or link to
`/changelog`. `/changelog` is a lazy AppShell route rendering the static
newest-first entries from `src/features/changelog/changelog.ts` and is listed
in `searchStatic` (`/settings`, `/changelog`, and the admin-only `/admin/flags`
are listed now that their routes exist). The dialog is lazily imported so it
does not add to the entry JS chunk.

## Environment

Copy `.env.example` to `.env` and adjust if needed:

```text
VITE_MAP_STYLE_LIGHT_URL=https://tiles.openfreemap.org/styles/positron
VITE_MAP_STYLE_DARK_URL=https://tiles.openfreemap.org/styles/dark
```

Both values are build-time settings baked into the bundle; `frontend/Dockerfile`
exposes matching build arguments with the same defaults. `VITE_FIXTURE_MODE=true`
is only for fixture/Playwright/Lighthouse builds and enables the runtime
`window.__RF_MAP_STYLE_*_URL__` overrides injected by the fixture server;
leave it unset in production and Docker builds. `getMapStyleUrl(theme)`
in `src/features/map/mapConfig.ts` selects the light or dark style. The map
style, glyph, sprite, and tile requests go to `tiles.openfreemap.org` by
default. `API_UPSTREAM` is a runtime-only variable for the Nginx container
(default `http://api:8080`), not read by Vite.

## Theming and fonts

- Design tokens live in `src/index.css`: light values on `:root`, dark
  overrides on `.dark`, including semantic `success`, `warning`, `info`, and
  overlay tokens. Components use token utilities rather than hardcoded palette
  classes or raw hex colours; domain/map/chart palette modules own their data
  colour constants.
- `ThemeProvider` (`src/theme/ThemeProvider.tsx`) persists an explicit choice
  under `ui-theme` in `localStorage`, otherwise follows
  `prefers-color-scheme`. A pre-paint script in `index.html` applies the theme
  class and `theme-color` meta before render to avoid a flash. The header and
  login screen expose a Polish-labelled `ThemeToggle`.
- The UI uses the Nunito Sans Variable font via
  `@fontsource-variable/nunito-sans`. `src/index.css` declares only the latin
  and latin-ext WOFF2 subsets with their unicode ranges.
- The MapLibre style follows the active theme through `getMapStyleUrl(theme)`;
  MapLibre chrome and popup labels are localized through `POLISH_MAP_LOCALE`.

## PWA and WebPush UI

- `public/manifest.webmanifest`, `public/icons/icon-{192,512}.png`,
  `public/icons/icon-maskable-512.png`, and `public/offline.html` make the
  production bundle installable. `index.html` links the manifest and Apple
  touch icon while keeping the pre-paint theme script.
- `src/pwa/register.ts` registers `/sw.js` only when `import.meta.env.PROD`
  is true, `VITE_FIXTURE_MODE` is unset, and `serviceWorker` is available. The
  fixture/Playwright builds therefore never install a worker.
- `public/sw.js` caches only `/offline.html` for a navigation-request fallback
  (no API, asset, tile, or font caching), parses WebPush JSON payloads
  `{ title, body, url, tag }`, validates notification click targets as
  same-origin paths, and relays `pushsubscriptionchange` to open clients.
- `src/features/push/push.ts` wraps the browser Push API:
  `isPushSupported()`, `urlBase64ToUint8Array()`, `subscribeToPush()`,
  `unsubscribeFromPush({ deleteServer })`, and
  `handlePushSubscriptionChange()`. `usePush.ts` exposes
  `usePushConfig` (`['push','config']`) and `usePushSubscriptions`
  (`['push','subscriptions']`), and `PushNotificationsCard.tsx` renders the
  Polish states on `/watchdogs`; the watchdog dialog adds the `WEBPUSH`
  channel with no target endpoint. `AuthProvider` removes the browser
  subscription on logout (and the server row while the session/CSRF token is
  valid) and only unsubscribes locally on `UNAUTHORIZED_EVENT`.
- Browser Push, notifications, and service workers require HTTPS in
  production; `http://127.0.0.1` is considered a secure context for local
  fixture testing. Nginx marks `/sw.js` as
  `no-cache, no-store, must-revalidate` and the manifest as `no-cache`.

## Real-time alerts (SSE)

`src/features/events/AlertStreamBridge.tsx` is mounted in `RootLayout` and
wires `useAlertStream.ts` to React Router navigation. The hook opens a
same-origin `EventSource('/api/v1/events/stream')` only for signed-in users
when `EventSource` exists and `VITE_FIXTURE_MODE` is unset; fixture mode
therefore makes no SSE request (the fixture server also returns `204` for the
route as a safety net). Valid `alert` frames invalidate the watchdogs,
watchdog-events, admin-alert-events, and notifications query caches and show a
Sonner toast with the alert title, Polish event label, and a **Pokaż** action
using `alertDeepLink.ts` (BTS site, map station/channel with stations layer,
live repeater, or `/watchdogs` fallback for `TEST`/unknown/malformed ids).
Malformed JSON is ignored, repeated ids in the latest 50 alerts are
deduplicated, `error` marks the stream disconnected while the browser retries
natively, and logout/user change/unmount closes the source. Existing polling
remains unchanged as a fallback. The hook reads `usePreferences` (key
`['me','preferences']`): `toast_enabled=false` suppresses the toast while query
invalidation still runs, and `sound_enabled=true` independently plays a short
Web Audio beep (lazily created/resumed `AudioContext`; unsupported or blocked
audio is ignored without blocking SSE).

## Notification center and preferences

- `src/features/notifications/useNotifications.ts` exposes `useNotifications`
  (key `['notifications', status, page]`, page size 20), `useUnreadCount`
  (key `['notifications','unread']`), and read/dismiss/read-all mutations that
  invalidate the `['notifications']` prefix; SSE alerts refresh both keys.
- `NotificationBell` is mounted in the `AppShell` and `MapShell` topbars and
  linked from the user menu. It shows the unread badge (capped at `99+`) and
  accessible label `Powiadomienia: N (N nieprzeczytanych)` and navigates to
  `/notifications`.
- The lazy `/notifications` `NotificationsPage` (in `searchStatic`) keeps its
  `?status=unread|all|dismissed` tabs and `page` canonicalized through
  `notificationsSearch.ts`, renders notification cards with Polish event
  labels (`labelOf('eventType', …)`, including `SATELLITE_PASS`), supports
  **Otwórz**, **Oznacz jako przeczytane**, **Ukryj**, pagination, and
  **Oznacz wszystkie jako przeczytane** on the unread tab, plus the
  **Preferencje powiadomień** panel (`Pokazuj powiadomienia toast`,
  `Dźwięk nowego alertu`) backed by `usePreferences` /
  `useUpdatePreferences` (`['me','preferences']`).

## User settings, preferences provider and formatters

- `src/features/preferences/PreferencesProvider.tsx` exposes
  `usePreferencesContext()` (`preferences`, `isLoading`, `isError`, `refetch`,
  `updatePreferences`) around the `['me','preferences']` TanStack Query key and
  is mounted in `RootLayout` inside `AuthProvider`. Children render immediately
  with fallback defaults (`toast_enabled=true`, `sound_enabled=false`,
  `default_map_query=null`, `frequency_unit=auto`, `distance_unit=km`); the
  protected query is enabled only when a session user exists, so `/login` and
  anonymous visits make no preferences request. `useUpdatePreferences` writes
  each PATCH response into the cache; `AuthProvider` logout/401 cleanup removes
  `['me','preferences']` along with other personal `['me', …]` keys.
- The lazy `/settings` route (title **Ustawienia**, user-menu link,
  `searchStatic`) has sections **Mapa**, **Jednostki i format**,
  **Powiadomienia**, **Dane lokalne**, and **Kopia ustawień**. Map default
  actions PATCH `default_map_query` (clear via `null`; saved empty views clear
  too); the map **Widoki** menu item **Ustaw jako domyślny widok mapy** PATCHes
  the current `savedViewQueryFromSearch` query without `site`/unknown params and
  invalidates preferences. `MapPage` applies a non-null default query only for
  an empty `/map` search via a one-shot `replace` navigation guarded by a ref;
  explicit deep links and later clears never loop or override the URL.
- Settings export downloads
  `{ version: 1, preferences: { toast_enabled, sound_enabled,
  default_map_query, frequency_unit, distance_unit } }` as
  `rf-settings-YYYYMMDD.json`. Import (`input type=file`, ≤ 64 KB) uses strict
  `settingsExport.ts` validation (`version=1`, exact known fields only,
  booleans/enums, `default_map_query` null or shared allowlist query, no extra
  IDs/secrets), shows Polish `Nieprawidłowy plik ustawień: …` errors, and
  PATCHes all five fields on success with a toast. `settingsExport.test.ts`
  covers round-trip/error cases.
- `src/lib/format.ts` adds preference-aware `formatFrequencyHz(hz,
  unitPreference='auto')` (`auto` keeps existing MHz output, `mhz` forces MHz,
  `ghz` forces GHz), `formatDistanceKm(km, unit='km')` (`mi` converts with
  `1 mi = 1.609344 km`), `formatKm(value, unit)` and
  `formatDistanceMeters(meters, unit)`. `src/lib/useFormat.ts` binds them to
  the preferences context; applied to `ToolsPage`, `MeasurePanel`,
  `StationDetailPanel` (channels, coverage, nearby distances), `ScanResults`,
  and satellite transponder frequencies while `auto`/`km` remains the existing
  display everywhere else.

## State and routing

- `/network` (**Sieć i miasta**, rozszerzona w **Warstwa łączności Europy —
  Wave 7**) is a lazy, MapLibre-free page whose 14
  URL-owned tabs are **Miasta**, **Obiekty**, **IXP**, **Trasy**, **Punkty
  lądowania**, **Łączność**, **Przepustowość**, **Analityka**, **ASN i
  routing**, **Awarie i ruch**, **Pokrycie**, **Źródła**, **Historia i
  trendy**, and **Ścieżki i odporność**; tabs/filters are URL-owned (`tab`,
  `country`, `q`, `city`, `compare`, `operator`, `type`, `status`,
  `traffic_class`, `page`, plus route/facility/bandwidth/routing/outages/
  coverage/history/graph keys documented in the root README; 50-row pages,
  compare at most 3 cities). City detail uses `?city=`, route detail
  `?route=`, facility detail `?facility=`, ASN detail `?asn=`, comparison
  `?compare=`; map links go to `/map?lat=…&lon=…&z=10&layers=network-cities,network-facilities`
  and `/map?layers=fiber-routes,submarine-cables,submarine-landings` /
  `path-highlight&pathFrom=…&pathTo=…&pathMaxHops=…&pathIndex=…`. Source
  attributions and the note **Deklarowana pojemność portów IXP (PeeringDB,
  samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras
  backbone** are rendered on lists, detail, compare, sources, map popups and
  legends; pending/disabled sources show „Oczekuje na zgodę”/„Brak danych”
  and never render rows (`consent_reference`/`consent_date` are never
  exposed). Wave 7 tabs show the exact notices (logical BGP, Cloudflare
  sample/OONI anomaly/PCH unit, coverage aggregates, „Brak danych — nie
  szacujemy.”, history notices, logical path/resilience notices) and max 5
  pure-SVG trend charts without a chart library; watchlists reuse existing
  user watchdogs and show `Brak kanału powiadomień — dodaj w Watchdogach` when
  none exists.
- **Admin `/admin/network`** is a lazy admin-only console (regular users see
  access denied and make no admin requests) with URL tabs `?tab=sources`
  (default omitted), `imports`, `conflicts`, `rules`, `export`: source
  freshness/health, import runs, conflict review (MERGE/SUPPRESS/APPROXIMATE/
  DISMISS with reason and critical-infrastructure confirmation), active rules
  and CSV/GeoJSON export. **Dane sieci** is listed in admin navigation.
  `/favorites` supports the six `NETWORK_*` entity types; `NETWORK_ASN`
  favorites use the `subtitle` `AS<number>` to link
  `/network?tab=routing&asn=<number>` (fallback `/network?tab=routing`).
- `/map` has the Wave 6 network layers (`network-cities`,
  `network-city-boundaries`, `network-facilities`, `network-ixps`) plus Wave 7
  layers `fiber-routes`, `submarine-cables`, `submarine-landings`,
  `network-performance` (separate declared/measured scales),
  `network-coverage` (URL `coverageMetric=gigabit|ftth|5g|fwa`, default
  `gigabit`), `network-asn-presence`, `network-outage-events`, and
  `path-highlight` (client GeoJSON from `/network/graph/paths`), all
  current-only/default off/hidden in `as_of`, with legends/popup notes/
  attributions. **Eksport mapy (PNG)** saves `rf-map-YYYYMMDD.png` with
  active attribution footer and disclaimer; saved views/default map query
  store the 16-key allowlist (including `coverageMetric`, `pathFrom`,
  `pathTo`, `pathMaxHops`, `pathIndex`; `pathMinHops` accepted as alias).
- Durable map state (`as_of`, panel/panel-closed, station/live/BTS selection,
  camera, and active layers) is URL-owned: `src/routes/MapPage.tsx` parses and
  writes the query string through React Router and mirrors it into map state.
- Ephemeral map-session state (filters, scan/LOS overlays, armed map tool,
  layer drawer, search focus, and camera requests) lives in the route-scoped
  `MapUiProvider` (`src/features/map/MapUiProvider.tsx`), backed by a reducer
  and React context. Leaving `/map` or logging out unmounts the provider and
  resets all state; there is no module-level UI store.
- Server data is cached by TanStack Query. Zustand was removed from direct
  dependencies; it remains only as a transitive dependency of MapLibre GL.
- Personal saved map views, layer presets, and favorites live in
  `src/features/views/` and `src/features/favorites/`. The map top-left
  **Widoki** menu saves the canonical `stripMapSessionParams(location.search)`
  query (without a leading `?`), applies saved views through the router URL
  bridge, and applies the BTS/Live/open-data/amateur `LAYER_PRESETS` while
  preserving the current `as_of`. Favorites appear as star toggles in station,
  BTS, and repeater detail surfaces, on the lazy `/favorites` page (nav group
  **Dane**, breadcrumb **Ulubione**), and in the dashboard **Ulubione** card.
  Mutations use Polish toasts, optimistic favorite cache updates, and clear
  duplicate-name conflicts as field errors. The fixture server keeps saved
  views, favorites, notifications, and preferences in memory (with sample
  data, read/dismiss mutations, and reset hooks for e2e isolation) and mirrors
  backend validation/status codes for e2e scenarios.

## Testing

Vitest runs in jsdom with Testing Library and MSW. `src/test/setup.ts` starts
and stops the shared MSW server and installs the only global jsdom shims:
`HTMLCanvasElement.getContext` (a null canvas stub) and `ResizeObserver`.
Radix pointer-capture and scroll (`scrollIntoView`) shims are installed per
test file by specs that render those overlays. Add per-test handlers with
`server.use(...)`. Use `renderWithProviders` for UI wrapped in the query
client, theme, tooltip provider, router, auth context, and `MapUiProvider`
(pass `mapUi` initial state when needed), or `renderApp` for the full router
with optional `/auth/me` overrides from `src/test/render.tsx`.

ESLint enables the `jsx-a11y` recommended flat config and rejects hardcoded
Tailwind palette utilities and raw hex colour literals outside the approved
palette/domain modules (`src/theme/chartPalette.ts`,
`src/features/map/mapPalette.ts`, and the feature colour modules listed in
`eslint.config.js`) and the specific tests listed there that assert exact
colour constants. Use semantic token utilities from `src/index.css` in
components.

## Structure

```text
src/
├── app/             # data router, route guards wiring, error boundaries, navigation config
├── components/
│   ├── data/        # QueryState, DataTable, FilterBar, Pagination, MetricList, etc.
│   ├── layout/      # AppShell, MapShell, SidebarNav, MobileBottomNav, Breadcrumbs, UserMenu
│   └── ui/          # Radix/shadcn primitives and design-system wrappers
├── features/        # lazy route pages, hooks, forms, domain modules, and colocated tests
├── routes/          # MapPage route composition and NotFound (feature pages are lazy-imported directly)
├── lib/             # API client/errors, formatting, labels, query client, shared helpers
├── theme/           # ThemeProvider, ThemeToggle, chartPalette
├── test/            # Vitest setup, MSW server, render helpers
├── types/           # API types
├── App.tsx          # RouterProvider mount
├── index.css        # Tailwind entry, tokens, font faces
└── main.tsx         # browser entry and root providers
```

```text
e2e/
├── app/             # fixture smoke/axe/theme/keyboard/visual specs + routes/helpers
├── smoke.spec.ts    # real-backend smoke flow (make frontend-e2e)
├── live.spec.ts     # real-backend live flow
└── watchdogs.spec.ts
scripts/
├── fixtures/        # deterministic API data, fixture-server.mjs, LHCI auth script
├── check-frontend-size.mjs
└── run-lighthouse.mjs
```
