# RF Platform UI BTSearch Rebuild Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Przebudować całą warstwę prezentacji RF Platform w kierunku btsearch.pl, zachowując API, funkcje i wdrożenie.

**Architecture:** Nowa warstwa UI na React 19 + Vite + Tailwind 4 + Radix + MapLibre. React Router w trybie data router, URL jako źródło prawdy dla stanu współdzielonego, osobne layouty `AppShell` i `MapShell`, własny system komponentów i wspólne wzorce danych.

**Tech Stack:** React 19, Vite, TypeScript, Tailwind 4, Radix, TanStack Query, MapLibre, Sonner, React Router 7, `@fontsource-variable/nunito-sans`. Nowe dev-dependencies: `eslint-plugin-jsx-a11y`, `@axe-core/playwright`.

**Spec:** zaakceptowany design z rozmowy oraz oba raporty audytowe (strony/responsywność i design system/dostępność/testy).

## Global Constraints

- Bez zmian w Rust API, bazie, auth/CSRF i kontraktach endpointów.
- Zachowujemy istniejące ścieżki tras i parametry deep-linków mapy/BTS.
- Interfejs wyłącznie po polsku; brak surowych `error.message`, enumów, JSON-a i angielskich „Close”.
- Domyślny motyw zgodny z systemem, jasny gdy brak preferencji; zapis w `ui-theme`.
- Brak pełnego i18n, Storybooka, nowego frameworka i nowej biblioteki stanu.
- MapLibre ładowany lazy tylko na `/map`; budżet obejmuje workera i fonty.
- Wszystkie kontrolki interaktywne mają min. 44 px na `pointer: coarse`.
- Brak poziomego scrolla viewportu na 360, 390, 768, 1024 i 1440 px.
- Bez zmian: marka RF Platform, style mapy `positron` (jasny) i `dark` (ciemny).

## Review Focus

1. Akcje mapowe z tras treściowych zawsze nawigują do `/map` i otwierają właściwy panel/zaznaczenie; nigdy nie są cichym no-opem.
2. Sheety i dialogi na 360 px i niskich ekranach: poprawna szerokość, przewijanie treści, przyklejona stopka, brak zagnieżdżonych modali, fokus uwięziony w oknie.
3. Stany asynchroniczne: ładowanie/błąd/pusto wykluczają się wzajemnie, także dla zapytań drugorzędnych i `/auth/me`; retry działa.
4. Brak surowych wartości: historia stacji bez JSON/`[object Object]`, popupy mapy ostylowane i przetłumaczone, zero angielskich komunikatów API.
5. Klawiatura, dotyk i overflow: mapa i jej obiekty dostępne bez myszy, motyw jasny/ciemny bez ciemnych pozostałości, brak przyciętych tabel i pasków.

## Etap 1 — Fundament

### Task 1: Tokeny, font, motyw, loader

**Files:** `src/index.css`, `index.html`, `src/theme/theme.ts`, `src/theme/ThemeProvider.tsx`, `src/theme/ThemeToggle.tsx`, `package.json`, `.env.example`, `Dockerfile`.

**Interfaces:**
- `type Theme = 'light' | 'dark'`
- `THEME_STORAGE_KEY = 'ui-theme'`
- `resolveTheme(stored: string | null, prefersDark: boolean): Theme`
- `applyTheme(theme: Theme): void`
- `useTheme(): { theme: Theme; setTheme(theme: Theme): void; toggleTheme(): void }`
- `getMapStyleUrl(theme: Theme): string` in `src/features/map/mapConfig.ts` (`VITE_MAP_STYLE_LIGHT_URL` default `https://tiles.openfreemap.org/styles/positron`, `VITE_MAP_STYLE_DARK_URL` default `https://tiles.openfreemap.org/styles/dark`).

**Requirements:**
- Light and dark tokens based on btsearch.pl: Nunito Sans Variable, blue primary, radius `.625rem`, semantic success/warning/info/destructive, light tokens on `:root`, dark overrides on `.dark`, `color-scheme` per theme.
- Load only `latin` and `latin-ext` subsets of `@fontsource-variable/nunito-sans`; remove `@fontsource-variable/geist`.
- `index.html` pre-paint script resolves theme from `ui-theme` or `prefers-color-scheme`, sets HTML class before paint; loader uses token-matching colors and Nunito Sans/system stack; `meta[name=theme-color]` updates per theme.
- `ThemeProvider` persists selection, reacts to system changes only when no stored value, updates class/`color-scheme`/meta; `ThemeToggle` has Polish accessible name.
- Move `Toaster` to root and bind its `theme` to current theme.
- Update `.env.example` and `Dockerfile` style URL build args for light/dark pair.
- Remove hardcoded dark surfaces from existing shell where touched by ThemeProvider, but full layout rewrite follows in Task 6.

**Tests:** new `src/theme/theme.test.tsx`: `resolveTheme` stored/system/invalid; provider applies `dark`, persists `ui-theme`, updates meta theme-color; toggle switches and persists; system change ignored after explicit choice.

### Task 2: Router, strażnicy, błędy, `/auth/me`

**Files:** `src/app/router.tsx`, `src/app/RootErrorBoundary.tsx`, `src/app/RouteErrorPage.tsx`, `src/features/auth/RequireAuth.tsx`, `src/features/auth/RequireAdmin.tsx`, `src/features/auth/AuthProvider.tsx`, `src/lib/queryClient.ts`, `src/test/render.tsx`, `src/App.tsx`; delete nested `<Routes>` from 16 `src/routes/*Page.tsx` wrappers and point routes directly at feature pages.

**Interfaces:**
- `appRoutes: RouteObject[]`; `createAppRouter()`; `renderApp({ route?, user? })` test helper using `createMemoryRouter`; legacy `renderWithProviders` remains for hook/component tests.
- `AuthProvider` exposes `user`, `isLoading`, `isError`, `refetch`, `login`, `logout`.
- Route handles `{ title, breadcrumb? }` drive `document.title` and breadcrumbs.

**Requirements:**
- React Router data router with lazy feature routes, one auth guard layout and one nested admin guard, root/per-route `errorElement`, Polish 404 and access-denied with return to map.
- `/auth/me` failure is distinct from anonymous: show error state with retry, never redirect silently to login.
- Query retry only transient failures; no retry for 401/403/404; keep 401 unauthorized event behavior and CSRF.
- Root functional error boundary catches provider errors; route error page handles lazy chunk/render errors with retry/reload and link to map.
- Existing top-level paths preserved; delete wrapper double guards.
- `RouteFallback` remains Polish status skeleton.

**Tests:** route tests in `src/app/router.test.tsx`: anonymous redirects to login with returnTo; non-admin access denied; `/me` 500 shows error + retry calls refetch; route render error shows fallback with map link; title updates on navigation; invalid route shows 404.

### Task 3: Prymitywy akcji i formularzy

**Files:** `src/components/ui/button.tsx`, `input.tsx`, `field.tsx`, `checkbox.tsx`, `badge.tsx`, `card.tsx`, `skeleton.tsx`, plus tests in same folder or `src/components/ui/__tests__/`.

**Interfaces:**
- `Button` variants `default|outline|secondary|ghost|destructive|link`, sizes `sm|md|lg|icon|icon-sm`, supports `asChild`.
- `Input` `size?: 'sm' | 'md'`.
- `Field({ id, label, hint?, error?, required?, children })` render prop with `{ id, 'aria-invalid'?, 'aria-describedby'? }`.
- `Checkbox({ id, label, checked, onCheckedChange, description?, disabled? })`.
- `Card`, `CardHeader`, `CardTitle({ as?: 'h2'|'h3'|'h4' })`, `CardContent`, `CardFooter`.
- `Badge` semantic tones `default|secondary|outline|success|warning|info|destructive`; `Skeleton`.

**Requirements:**
- Shared touch-target behavior on `pointer: coarse` (min 44x44) via CSS utility/token, not viewport width; focus-visible ring; disabled states; `aria-invalid`.
- Inputs use 16px text on mobile (`text-base md:text-sm`) to avoid iOS zoom; no `"use client"`.
- `Field` always associates label, hint and error; label uses `htmlFor`.
- Tests verify behavior and accessible names, not just classes.

**Tests:** Button click/disabled/asChild; Field links hint/error and sets `aria-invalid`; Checkbox toggles by keyboard and has label/description; CardTitle as h3; Badge tones render.

### Task 4: Selektory, zakładki i nakładki

**Files:** `src/components/ui/select.tsx`, `tabs.tsx`, `segmented-control.tsx`, `dialog.tsx`, `sheet.tsx`, `alert-dialog.tsx`, `dropdown-menu.tsx`, `popover.tsx`, `tooltip.tsx`, `src/main.tsx`.

**Interfaces:**
- `Select` wrapper over Radix with `size?: 'sm' | 'md'`; no native selects left in features after migration tasks.
- `SegmentedControl<T extends string>({ value, onValueChange, options, ariaLabel })`.
- `DialogContent` and `SheetContent` take `size?: 'sm'|'md'|'lg'|'xl'|'full'`; sheet takes `side?: 'left'|'right'|'bottom'`; no width class overrides required by consumers.
- `AlertDialog` for confirmations; `TooltipProvider` mounted in app root.

**Requirements:**
- Close button visible/accessible name `"Zamknij"`; no `"Close"` anywhere.
- Dialog/sheet content constrained to viewport (`max-h`, body scroll, sticky header/footer), closes on Escape/overlay by default, focus trap via Radix, focus returns to trigger.
- Sheet mobile sizes: left/right full width on mobile, desktop widths by `size`; bottom sheet max-height with scroll.
- SegmentedControl wraps/scrolls cleanly on narrow widths and supports arrow keys; prefer shared over custom button groups.
- Remove dead/deprecated primitives and `"use client"` directives.
- Dropdown menu items and select triggers honor 44px touch targets on coarse pointers.

**Tests:** Dialog/Sheet close via `"Zamknij"`, Escape, focus restoration; `SheetContent size` maps to expected `data-size` and no conflicting width classes; AlertDialog confirm/cancel; Select keyboard open/select; SegmentedControl keyboard and wrapping container; TooltipProvider available.

### Task 5: Wspólne wzorce danych, błędy API, etykiety, URL

**Files:** `src/components/data/query-state.tsx`, `empty-state.tsx`, `error-state.tsx`, `loading-state.tsx`, `data-table.tsx`, `pagination.tsx`, `filter-bar.tsx`, `search-field.tsx`, `metric-list.tsx`, `status-badge.tsx`, `src/lib/apiErrors.ts`, `src/lib/labels.ts`, `src/lib/useDebouncedValue.ts`, `src/lib/urlState.ts`.

**Interfaces:**
- `QueryState({ isPending, isError, error, onRetry, isEmpty, empty, loading, children })`.
- `ErrorState({ message, onRetry, retryLabel? })`, `EmptyState({ title, description?, action? })`, `LoadingState({ variant })`.
- `DataTable<T>({ rows, columns, rowKey, ariaLabel, mobileMode? })`; column `{ id, header, cell(row), align?, mobile?: 'title'|'meta'|'body'|'hidden'|'actions' }`; below `768px` renders cards instead of table.
- `Pagination({ page, pageCount, total, onPageChange, disabled? })`; hide/disable correctly and never render for zero data in consumers.
- `FilterBar({ children, onClear?, hasActiveFilters? })`, `SearchField({ label, value, onChange, placeholder? })`, `MetricList`, `StatusBadge`.
- `apiErrorMessage(error: unknown, fallback?: string): string`; maps `ApiError` status/code to Polish, never returns raw backend English message.
- `labelOf(group, value)` with groups covering station status/kind, channel roles, live statuses, data freshness, admin statuses, source categories, worker statuses.
- `useDebouncedValue<T>(value: T, delayMs = 250): T`.
- `useReplaceSearchParams(): (mutate: (params: URLSearchParams) => void) => void`; helpers `parseEnumParam`, `parseIntRange`, `parseAsOfParam`.

**Requirements:**
- `QueryState` makes loading/error/empty mutually exclusive; error never shows empty or children; pending shows skeleton by variant.
- `ErrorState` retry is a real button min 44px on touch, accessible name `"Spróbuj ponownie"` by default.
- DataTable table uses semantics/caption/aria-label; cards use list semantics; `onRowClick` rows keyboard operable or consumers provide action links; no viewport horizontal scroll.
- Labels have Polish translations for all known enum values; unknown raw codes are shown only as secondary codes.
- API error map covers 400/401/403/404/409/422/429/5xx/network/timeout; tests show no raw English backend message leaks.
- URL helpers omit defaults, reject out-of-range values, normalize `as_of`.

**Tests:** QueryState state matrix; ErrorState retry; apiErrorMessage codes and fallback; labelOf groups; DataTable desktop vs mobile using matchMedia stub; Pagination; URL parse/serialize round-trip/invalid; useDebouncedValue fake timers.

### Task 6: Layouty i nawigacja

**Files:** `src/components/layout/app-shell.tsx`, `map-shell.tsx`, `sidebar-nav.tsx`, `mobile-bottom-nav.tsx`, `mobile-nav-sheet.tsx`, `breadcrumbs.tsx`, `page-header.tsx`, `user-menu.tsx`, `src/app/navigation.ts`, tests in `src/components/layout/__tests__/`.

**Interfaces:**
- `NAV_GROUPS` sections: Mapa, Dane (BTS, Dane otwarte, Pokrycie, Watchdogi, Propagacja), Administracja (admin-only groups: System, BTS, Użytkownicy).
- `AppShell` layout with `<nav>`, labeled `<aside>`, `<main id="main-content">`, skip link, header with breadcrumbs, theme toggle, user menu; collapsible sidebar state persisted in localStorage (`rf-sidebar-collapsed`).
- `MapShell` layout with collapsed-by-default icon rail on desktop, no persistent side panel, slot for floating map controls, mobile bottom nav overlay.
- `PageHeader({ title, description?, actions?, breadcrumbs? })` renders exactly one `h1`.
- `Breadcrumbs` derives from route matches/handles; `MobileBottomNav` items: Mapa, BTS, Dane, Watchdogi, Więcej; More opens sheet with full nav/admin.
- `UserMenu` keeps logout, change password, account links and closes on navigation.

**Requirements:**
- No side panel/stations UI outside `/map`; top-level shell not place map-specific controls globally.
- Active item based on route prefix; admin only visible to admin; icon buttons have Polish labels; focus-visible and touch target sizes.
- Existing user menu functions preserved; password dialog mounted once per menu.

**Tests:** navigation groups render with roles; active nav state for nested routes; admin visibility by role; collapse persistence; mobile bottom nav and More sheet; skip link target; PageHeader h1 count; breadcrumbs labels; keyboard navigation.

## Etap 2 — Mapa

### Task 7: MapView — motyw, paleta, popupy, kontrolki, błędy

**Files:** `src/features/map/mapConfig.ts`, `mapPalette.ts`, `mapFeatureDetails.ts`, `MapView.tsx`, `mapLayers.ts`, `src/index.css`, `map.test.tsx`.

**Interfaces:**
- `getMapStyleUrl(theme: Theme): string` (already from Task 1); `MapPalette` with light/dark variants; `getMapPalette(theme): MapPalette`.
- `buildFeatureDetail(layerId: string, properties: Record<string, unknown>): { label: string; value: string }[]`.
- `renderFeaturePopupHtml(details, options?): string` uses token-styled `.rf-popup` CSS classes and HTML escaping.
- `MapHandle` extended with `zoomIn()`, `zoomOut()`, `resetNorth()`, `queryVisibleFeatures(): MapFeatureSummary[]`, `subscribeViewport(listener): () => void`.
- `MapFeatureSummary = { id: string; layerId: string; title: string; subtitle?: string; properties: Record<string, unknown>; lngLat: [number, number] }`.

**Requirements:**
- Map wrapper background uses theme token, no `bg-slate-950`; map styles switch through `map.setStyle` when theme changes and re-add all custom sources/layers; palette drives all map layer colors, label halo/text colors, legends and chart colors in both themes.
- All `rf-popup*` classes have definitions in `src/index.css` using theme tokens with max-width, word-break, scrollable max-height, spacing/typography; popup labels/values come from `buildFeatureDetail` with Polish labels; long values wrap.
- Localized map controls: custom React control rail (zoom, geolocate if supported, reset north) or MapLibre locale configured to Polish; buttons have Polish aria-labels and 44px touch targets.
- Map loading overlay while MapLibre/style loads; style/network failure shows error with retry button that reinitializes map; WebGL unavailable message; no blank dark canvas with controls floating.
- Make map region keyboard accessible: focusable canvas/container with accessible instructions and keyboard pan/zoom; remove `role="application"` unless full keyboard model provided; expose keyboard alternatives via feature list (Task 9).
- Keep deep-link camera and existing map behavior; remove dark-only hex from tests/classes.

**Tests:** theme style URL selection; palette values for light/dark; map re-init/retry on style failure; popup HTML uses escaped Polish labels and styled classes; controls call handle zoom; keyboard handlers pan/zoom; tests updated for no `bg-slate-950`; map unit tests pass (mock MapLibre).

### Task 8: MapShell, URL mapy i time travel

**Files:** `src/routes/MapPage.tsx`, `src/features/time/TimeTravelControl.tsx`, `src/features/map/mapSearch.ts`, `src/features/map/MapShellControls.tsx`, `src/features/map/AnalysisPanel.tsx`, `src/features/map/mapLinks.ts`, delete/replace `src/features/time/useAsOfUrl.ts`, `useDeepLink.ts`, `src/lib/url.ts` and map deep-link state in `src/stores/ui.ts`; update shell usages.

**Interfaces:**
- `parseMapSearch(search: string)` / `buildMapSearch(state: MapSearch): URLSearchParams` for `as_of, panel, station, live, bts, lat, lon, z, layers` (existing deep-link param names preserved).
- `mapHref(target): string` builds `/map?...` for `{ panel?, station?, live?, bts?, asOf?, layers? }`; exported from `features/map/mapLinks.ts`.
- `TimeTravelControl` appears as floating pill on map on all viewport sizes; offers date input, previous/next day, slider (with `aria-valuetext`), live/„Teraz” action, play/pause with reduced-motion respect; updates URL through router (replace for slider debounce).
- `MapSearchControls`: floating status chips (date/live, active layers count), search/filter pill opening analysis panel, right control rail, mobile bottom nav.
- `AnalysisPanel` slide-in overlay with Stacje/Live/Skaner/LOS tabs, closed by default; no permanent width loss; panel opened via `panel` query param or search/filter/tool.

**Requirements:**
- Map route renders `MapShell` and full-area map; no 400px side panel in shell; map controls don't overflow at 360px; time travel accessible on mobile and desktop.
- URL is source of truth for map state; camera updates use replace, selection/panel updates push; back/forward restores; invalid params dropped; no manual `history.replaceState`.
- Deep links for station/live/BTS still fly/open correct details; BTS current-only behavior preserved.
- Old `useAsOfUrl`/`useDeepLink`/`effectiveLocation` hacks removed; AuthProvider URL cleanup uses router-safe approach; tests updated.
- Removing `stores/ui.ts` map fields as far as possible; ephemeral state local; layer filters kept if needed but URL-backed for durable parts.

**Tests:** map search parse/build round-trip and invalid; MapPage deep-link navigation; back/forward restores panel/as_of/camera; time travel on 390px accessible, date buttons update; camera replace doesn't pollute history; search pill opens panel; no SidePanel in DOM on content routes.

### Task 9: Menedżer warstw i dostępne obiekty mapy

**Files:** `src/features/map/LayerManager.tsx`, `MapFeatureList.tsx`, `MapFeatureDetails.tsx`, `LayerToggles.tsx` (replace/remove), `MapView.tsx` integration, `map.test.tsx`.

**Interfaces:**
- `LayerManager({ open, onOpenChange })`: categories, search, active layer count chips, layer toggles grouped, active legends collapsible; uses URL-mapped layer state or local store consumed by MapView.
- `MapFeatureList({ layerId, onSelect })`, `MapFeatureDetails({ feature })` use `MapHandle.queryVisibleFeatures` and detail builder.
- `MapFeatureList` row keyboard activatable (Enter/Space), `aria-live` count updates, selection flies to feature (`flyTo`) and expands details in DOM panel.

**Requirements:**
- 33 checkboxes replaced by grouped, searchable manager opened on demand from floating chip/button; layer panel no longer open over map by default.
- All active layers have compact collapsible legend only when relevant; legends never cover full map on mobile; long attribution fits viewport.
- Map-only features are reachable without pointer: active layer feature list from rendered features, translated detail rows, keyboard focus, close/escape.
- Layer filtering/visibility still updates map via existing setFilter logic; no regression in existing map layer tests.
- Accessible names for toggles in Polish; 44px touch rows; no horizontal overflow.

**Tests:** categories/search/active count; toggles update map filters; feature list renders mock features and opens details by keyboard; select flies to feature; legends hidden when layer off; mobile layout e2e later; existing layer tests adapted.

### Task 10: Panel analizy, formularze, historia stacji

**Files:** `src/features/map/AnalysisPanel.tsx`, `src/features/stations/StationPanel.tsx`, `StationFilters.tsx`, `StationList.tsx`, `StationDetailPanel.tsx`, `StationHistory.tsx`, `historyFormat.ts`, `src/features/live/*`, `src/features/scanner/ScanFilters.tsx`, `ScannerPanel.tsx`, `ScanResults.tsx`, `src/features/los/LosPanel.tsx`, `LosResult.tsx`, related tests.

**Interfaces:**
- `formatHistoryChange(field: string, before: unknown, after: unknown): string` and `formatChannelDiff(entry: unknown): string` return Polish human-readable lines; no JSON/raw field names/`[object Object]`.
- All inputs use shared `Input`/`Select`/`Checkbox`/`Field`; every form is `<form onSubmit>` and focuses first invalid field.
- Scanner/LOS coordinate inputs are keyboard/touch alternatives to map point picking.

**Requirements:**
- Analysis panel tabs Stacje/Live/Skaner/LOS on shared primitives; Live segmented control uses shared `SegmentedControl`; no 5-column overflow on 320px.
- Station filters use wrapping/flexible layout, no 3-column native select overflow, no fixed widths; all touch targets >=44px.
- Station detail channels use `DataTable` cards on narrow/mobile panel; long URLs wrap (`break-all`); raw enums `source_type`, `data_quality`, `channel_role`, `AUDIBLE`, `MARGINAL`, `POSITION`, etc. translated via `labelOf`; source/callsign IDs secondary.
- Station history readable diff and channel changes; no raw JSON or `[object Object]`; unknown action labels translated.
- Live lists debounce search, close mobile sheet before flying/opening map popover; scanning/LOS results keep row actions keyboard accessible without every row in tab order (roving or list buttons).
- All map actions from this panel work via parent map; no `flyTo` no-op outside map.
- Polish labels for all statuses; error/loading/empty via shared QueryState/ErrorState/EmptyState; map actions links/buttons 44px touch.

**Tests:** history diff no JSON/`[object Object]`, handles added/removed/changed channels; form Enter submits and focuses first error; mobile segmented control no overflow (e2e later); station channel table cards on mobile; all raw enum labels mapped; debounce; selection closes sheet; row keyboard activation.

## Etap 3 — Strony danych

### Task 11: BTS

**Files:** `src/features/bts/BtsPage.tsx`, `BtsTable.tsx`, `BtsDetailDrawer.tsx`, `BtsMapPopover.tsx`, `btsSearch.ts`, `bts.ts`, `BtsPage.test.tsx`, `map.test.tsx`.

**Interfaces:**
- `BtsSearch = { q: string; source: string; operator: string; network: string; status: string; page: number; site: string | null }`; `parseBtsSearch(search: string)` and `buildBtsSearch(value): URLSearchParams`.
- `BtsMapPopover` uses shared accessible map-popover behavior (focus to close/title, Escape closes, focus restored, `aria-describedby`).

**Requirements:**
- `PageHeader` with one h1, `FilterBar`, `SearchField`, `Select`, `DataTable` (cards on mobile) and `QueryState`; pagination only on successful data; URL stores q/source/operator/network/status/page/site.
- `site` deep link opens `Sheet` with `size="xl"`; close button `"Zamknij"`; tables inside drawer responsive with cards on mobile; no 384px width bug.
- Polish labels from `labelOf`; no raw `site_ref`/matcher jargon in placeholders or empty states; raw `site_key` secondary copyable.
- „Pokaż na mapie” uses `mapHref({ bts: siteKey })`; disabled button reason visible/accessible, not only `title`.
- BTS current-only message Polish; clear filters resets page.

**Tests:** URL round-trip and refresh restores filters/page; deep-link site opens drawer; error state hides empty and pagination; show map navigates to `/map?bts=...`; close label Polish; mobile cards; map popover keyboard/Escape/focus.

### Task 12: Open Data — routing sekcji + pierwsza grupa

**Files:** `src/features/open-data/OpenDataLayout.tsx`, `sections.ts`, `OpenDataPage.tsx` (layout), `useOpenData.tsx`, `sections/{OperatorsTab,EquipmentTab,NumberingTab,SatellitesTab,ExternalSourcesTab}.tsx`, `src/app/router.tsx`, tests.

**Interfaces:**
- `OPEN_DATA_SECTIONS` metadata with `id`, `label`, `element`; routes `/open-data` redirects/defaults to first section `/open-data/operators`, `/open-data/:section` renders section inside layout via `<Outlet>` or route elements.
- `OpenDataLayout` has `PageHeader` with h1, section nav (desktop vertical/sidebar, mobile scrollable pill list or select with accessible label), outlet.
- Each section search parser/builder in `sections/<section>/search.ts` or shared `openDataSearch.ts`; filters/search/page in URL.

**Requirements:**
- Delete 12-tab strip; each section deep-linkable, no state reset on back/forward; filters/search/pagination persist in URL and back button restores.
- Operators/Equipment/Numbering/Satellites/External on shared `FilterBar`/`DataTable`/`QueryState`; raw legal form JSON summarized into readable Polish; raw satellite categories/zone/service codes translated; provenance consistent.
- No section-level duplicate h2 when PageHeader h1 exists; headings consistent across sections.
- Secondary query errors visible; loading/empty/error mutually exclusive; pagination only with data.
- External link cards use shared Card and safe external links; heading "Linki zewnętrzne" Polish (no "Link-outy" unclarity).

**Tests:** `/open-data` redirects to `/open-data/operators`; section navigation, unknown section 404; URL state restore; no JSON in operators table; external links count/labels updated tests; mobile nav select/pills.

### Task 13: Open Data — pozostałe sekcje

**Files:** `sections/{LorawanSection,AirQualitySection,DabSection,DvbSection,AmateurSection,MaritimeSection,AtlasSection}.tsx` (or existing list components refactored), relevant tests.

**Requirements:**
- All remaining sections use `QueryState`/`DataTable`/`FilterBar`/`Pagination`/labels; debounce all search/filter inputs (LoRaWAN, AirQuality, maritime bathymetry, DAB/DVB if needed).
- Network/error states for networks/summary queries (DAB/DVB) and secondary list errors visible; Amateur/Atlas errors use ErrorState role alert; loading with zero rows shows loading state not blank.
- Translate maritime statuses/substrates/codes, LoRaWAN placement/frequency labels, raw IDs secondary; English `Pending data-reuse permission` translated to Polish.
- Remove fixed widths; metric/provenance blocks use shared components; cards/table wrappers consistent.
- Existing tests for DAB/DVB/Amateur/Maritime/AirQuality/Lorawan/Atlas updated for new labels/URLs/layout, behavior preserved.

**Tests:** each section renders with MSW; error vs empty exclusive; debounce; URL filter state; maritime Polish statuses; LoRaWAN Polish pending text; long URLs wrap.

### Task 14: Pokrycie i Propagacja

**Files:** `src/features/analytics/AnalyticsPage.tsx`, `src/features/propagation/PropagationPage.tsx`, `PropagationCards.tsx`, `PropagationCard.tsx`, `Sparkline.tsx`, `format.ts`, tests.

**Requirements:**
- PageHeader h1, MetricList/Card shared, DataTable, QueryState; fresh table translates `source` keys and `data_freshness` values; no raw internal codes; no duplicate h2.
- Series queries in PropagationPage handle `isError` individually; failed series shows inline ErrorState with retry, not "Brak danych do wykresu".
- Chart/gauge/color tokens from theme palette, adapt on light/dark; Sparkline respects reduced motion and has accessible label/values.
- Propagation cards/stat cards use responsive grid based on container/available width; test at 1024 with sidebar no cramped 2-col.
- Palette/hardcoded hex removed from these files except palette module.

**Tests:** failed series error + retry; stale states/values; theme changes chart color; freshness row labels; no raw `source`/`FETCH`; layout check via e2e later.

### Task 15: Watchdogi

**Files:** `src/features/watchdogs/WatchdogsPage.tsx`, `WatchdogDialog.tsx`, `WatchdogEvents.tsx`, `useWatchdogs.tsx`, `src/lib/watchdogLabels.ts`, tests.

**Interfaces:** `WatchdogEvents` scope label matches actual data; admin toggle either passes scope or clearly labels own alerts.

**Requirements:**
- `DataTable` with mobile cards, `FilterBar`/`QueryState`, pagination if applicable; labels via `labelOf`; 44px actions; destructive actions use `AlertDialog` + destructive button.
- Watchdog form on shared `Field`/`Select`/`Checkbox`, Enter submits, field errors focus, all copy Polish, no nested modal issue.
- Admin "show all" consistent: list shows all watchdogs, events clearly labeled as own alerts if API only returns own (no false implication); inline notice + toast duplication removed; notice cleared on next action.
- Empty/error/loading exclusive; error retry button.
- Touch/keyboard accessible tables/forms.

**Tests:** admin show all vs own alerts label; form errors focus/submit; delete requires AlertDialog confirm; empty/error exclusive; mobile cards; no duplicate notice.

## Etap 4 — Logowanie i administracja

### Task 16: Logowanie, zmiana hasła, użytkownicy

**Files:** `src/features/auth/LoginPage.tsx`, `ChangePasswordDialog.tsx`, `src/features/admin/UsersPage.tsx`, `UserDialog.tsx`, `UserTable.tsx`, `useAdminUsers.tsx`, tests.

**Requirements:**
- Login page on new design system with `<main>`, brand card, theme toggle, accessible labels, Field-based inputs/errors mapped via `apiErrorMessage`, loading button, password show/hide 44px, Polish copy; no raw backend error.
- Users page PageHeader/filters/search/DataTable/pagination QueryState; URL state for search/page; touch targets.
- UserDialog scrollable, Field validation, Enter submit; password reset flow with field errors; deactivation confirmation uses proper `AlertDialog`/dialog step, does not close outer flow on cancel, focus contained/restored; destructive actions consistent.
- All raw role/status labels Polish; unknown values secondary.
- Tests updated for Polish labels/behavior.

**Tests:** login 401/429/500 Polish messages; Enter submits; deactivation cancel keeps dialog, confirm calls mutation; validation focus; mobile cards; URL search persists.

### Task 17: Admin — dane, źródła, workery, importy, WebSDR, alerty

**Files:** `src/features/admin/DataStatusPage.tsx`, `DataStatusCards.tsx`, `IngestRunsPage.tsx`, `IngestRunsTable.tsx`, `IngestProgress.tsx`, `src/features/admin/{sources,workers,manual-imports,web-sdrs,alerts}/*`, tests.

**Requirements:**
- All admin pages on PageHeader/FilterBar/DataTable/QueryState; filters/search/page/sort in URL where reasonable; debounce all search/text filters.
- Translate all raw enums/badges: `STALE`/`OK`, `UPLOADED`/`PARSING`/`SUCCEEDED`/`FAILED`, source acquisition/categories/license, worker categories/kinds/data categories, statuses; Polish column headers (no Worker/Kind/Dataset as headings where Polish exists); raw keys secondary details.
- Wide tables (IngestRuns 16 cols, Workers 11, Sources 11, DataStatus 10) use DataTable mobile cards with priority fields; no horizontal viewport scroll.
- ManualImports error has retry, error and empty mutually exclusive; copy matches manual imports; delete destructive; forms submit via `<form>`, field-level errors and focus; upload dialog select uses shared Select; WebSdr dialog max-height/scroll.
- Workers/Sources sheet confirmations no nested Dialog inside Sheet: replace with inline confirm step or AlertDialog rendered outside sheet; focus behavior tested.
- Alerts/pagination touch targets; no duplicate raw values; `Providers` etc Polish.
- All existing feature behavior/tests preserved, tests adapted.

**Tests:** error/empty exclusive and retry; URL filters; mobile cards; no raw badge labels; cancel sheet confirm doesn't close sheet; form validation focus; expected headers Polish.

### Task 18: Admin BTS

**Files:** `src/features/admin/bts/BtsAdminPage.tsx`, `OperatorAliasesPage.tsx`, `BtsReviewQueuePage.tsx`, `BtsQualityPage.tsx`, admin BTS hooks/tests.

**Requirements:**
- Pages on PageHeader/Card/MetricList/DataTable/QueryState; Polish labels for `AMBIGUOUS`, network types, radio, license status, `bts-matcher`, worker statuses; raw `last_error` moved to expandable details/secondary.
- Review queue cards keep responsive card layout, headings/labels Polish; decision dialog uses Field validation, Enter submit, focus first error, max-height scroll; raw candidate IDs secondary copyable.
- BTS overview avoids showing empty message plus zero cards simultaneously; loading uses Skeleton/LoadingState.
- Alias dialog/form max-height, field validation, Polish; whole pages 44px touch, keyboard accessible.
- Update tests for new texts/states.

**Tests:** overview empty XOR cards; decision validation focus; aliases form validation; no raw English/raw enum in primary text; dialog fits 360x640 e2e later.

## Etap 5 — Domknięcie i bramki jakości

### Task 19: Usunięcie legacy i porządek w kodzie

**Files:** remove old `src/features/shell/AppShell.tsx`, `TopBar.tsx`, `SidePanel.tsx`, old deep-link/url hooks, obsolete `src/stores/ui.ts` if unused, unused primitives (`scroll-area.tsx`, `separator.tsx`, redundant tooltip if unused), old route wrappers/tests not used; update `frontend/README.md` and relevant docs.

**Requirements:**
- No dead imports/files; `rg` checks clean for removed modules and hardcoded palette/hex/Close/error.message patterns in components (except approved palette modules).
- Update README commands/stack/env vars (`VITE_MAP_STYLE_LIGHT_URL`, `VITE_MAP_STYLE_DARK_URL`) and theme/font notes.
- All unit tests migrated; no tests asserting Tailwind classes/data-testid-only when role/label possible; preserve meaningful regression tests.
- `npm run lint`, `npm run typecheck`, `npm test -- --run`, `npm run build`, `npm run size` pass.

**Tests:** full frontend verification commands; grep/audit checks.

### Task 20: Playwright, axe, wizualne, Lighthouse, lint i budżet

**Files:** `frontend/playwright.config.ts`, `frontend/e2e/*`, `frontend/lighthouserc.cjs`, `frontend/scripts/fixtures/*` (deterministic mock API/fixture server for visual/a11y/Lighthouse), `frontend/eslint.config.js`, `frontend/scripts/check-frontend-size.mjs`, `.github/workflows/ci.yml`, `frontend/package.json`.

**Requirements:**
- Playwright projects desktop (1440x900), tablet (768x1024), mobile (390x844); tests for all routes smoke, both themes, keyboard nav, dialogs/sheets focus and Polish close, map controls/keyboard, time travel, no horizontal overflow (`document.scrollingElement.scrollWidth <= clientWidth` and key containers), axe-core scan zero serious/critical on every route and key dialogs; visual snapshots of key screens; existing smoke/live/watchdogs flows preserved (updated for new UI).
- Deterministic fixture mode/mock API for authenticated route tests (visual/a11y/Lighthouse) so tests don't depend on live workers; real-backend e2e smoke remains.
- Lighthouse CI audits `/login`, `/map`, `/bts` (or another content route) desktop + mobile against fixture mock; config asserts performance/accessibility/color-contrast/label/target-size/heading-order/landmark-one-main; job required in CI `needs` for images/promote (check `.github/workflows/ci.yml`).
- ESLint adds `jsx-a11y` recommended rules and restricts hardcoded Tailwind palette classes / raw hex outside palette modules; no errors.
- Size script counts MapLibre worker and font assets; budgets set to measured baseline with worker+fonts included (map worker within limits, fonts only latin/latin-ext); all pass.
- Tests/commands: `npm run lint`, `npm run typecheck`, `npm test -- --run`, `npm run build`, `npm run size`, Playwright suite, Lighthouse suite.
