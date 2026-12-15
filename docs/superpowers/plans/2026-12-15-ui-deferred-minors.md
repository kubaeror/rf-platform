# UI Deferred Minors Closure Implementation Plan

**Goal:** Close every deferred minor finding from the 20-task UI rebuild reviews, the final whole-branch review, and its re-review, leaving no known minor unaddressed.

**Architecture:** Keep the approved React 19 + Vite + Tailwind 4 + Radix + MapLibre stack and API contracts. Replace the remaining transitional Zustand map bridge with URL-owned durable state plus a map-scoped React context; fix shared component/accessibility semantics, admin/forms/copy edges, and close test/CI/verification gaps.

**Tech Stack:** React 19, Vite, TypeScript, Tailwind 4, Radix, TanStack Query, MapLibre, Sonner, React Router 7, Playwright, axe-core, LHCI, ESLint jsx-a11y.

**Spec:** Approved conversational plan WP1–WP6 (2026-12-15) plus deferred lists from Task 1–20 reviews and final review/re-review.

## Global Constraints

- No changes to Rust API, DB, auth/CSRF, or endpoint contracts.
- Preserve existing top-level route paths and map/BTS deep-link parameters.
- Polish UI only; no raw `error.message`, enum values, JSON, or English "Close" in primary UI; raw codes only secondary/copyable.
- Default theme follows system (light when no preference), persisted in `ui-theme`.
- No full i18n, Storybook, new framework, or new state library.
- MapLibre lazy-loaded only on `/map`; bundle budgets include worker and fonts.
- Interactive controls >=44px on `pointer: coarse`; no horizontal viewport scroll at 360/390/768/1024/1440.
- RF Platform brand; map styles `positron` (light) and `dark` (dark).
- Existing tests and behavior must be preserved; update intentional text/structure expectations, never weaken behavioral assertions.

## Review Focus

1. Zustand removal must not regress deep links, back/forward, map camera, panel round-trip, tool open behavior, or reset-on-logout; no global store leaks between tests.
2. Container-aware DataTable/cards and semantic clickable cards must remain keyboard accessible, avoid nested interactive elements, and not overflow at 360–1440.
3. All previously raw English/domain values, copy nits, contrast, and heading-level issues are fixed in primary UI; raw source code stays secondary.
4. All error/retry/validation edge cases settle deterministically (no unhandled rejections, stale alerts, contradictory states, or nested live regions).
5. Test/CI coverage closes real gaps: 360/1024, tablet visuals/popovers, error-page axe/headings, and real-backend e2e evidence.

---

### Task 1: WP1 — Remove Zustand bridge and harden map URL state

**Files:** `frontend/src/stores/ui.ts` (delete), new `frontend/src/features/map/MapUiProvider.tsx` (or equivalent context/reducer), `frontend/src/routes/MapPage.tsx`, `frontend/src/features/map/{MapView.tsx,MapControls.tsx,MapShellControls.tsx,AnalysisPanel.tsx,MapFeaturePanel.tsx,LayerManager.tsx,layerCatalog.ts,mapSearch.ts,mapLinks.ts}`, `frontend/src/features/stations/*`, `frontend/src/features/live/*`, `frontend/src/features/scanner/*`, `frontend/src/features/los/*`, `frontend/src/features/auth/AuthProvider.tsx`, `frontend/src/features/bts/BtsPage.tsx`, `frontend/src/features/propagation/PropagationPage.tsx`, `frontend/package.json`/lockfile (remove `zustand` if unused), all affected tests.

**Requirements:**
- Remove `stores/ui.ts` and Zustand dependency if no other production import remains. Durable map state (`as_of`, panel/panel_closed, selection station/live/bts, camera, `layers`) stays URL-owned via React Router. Ephemeral/session map state (scan point/radius, LOS target/station/channel/line, mapTool, search focus nonce, layer drawer open, map view/bbox + request sequence) moves into `MapUiProvider`/reducer scoped to `/map`, with hooks/API preserving existing behavior (`setFilters`, `setAsOf`, selection mutual exclusion, panel open/close, tool arming, etc.).
- Update all 22 production consumers to the new hooks/props; `AuthProvider` no longer resets Zustand (logout cleanup remains router/router cleanup + provider unmount). Content pages (`BtsPage`, `PropagationPage`) build map links via `mapHref` with explicit layer sets, no store mutation before navigation.
- Keep existing URL deep-link formats and behavior (including panel/panel_closed semantics, BTS current-only, live selection, map camera replace vs push). Preserve `MapUiProvider` unmount cleanup so leaving `/map`/logout cannot leak state between sessions/tests.
- Fix URL race edges: `suppressedCamerasRef` must not ignore returning to a previously suppressed camera; `pendingSearchesRef` must not keep stale entries when navigation resolves with unchanged search; `mapHref` must canonicalize combos through parse/build so output always round-trips (no conflicting panel/selection/layer combos silently dropped).
- Keep tests green; migrate tests that used `useUiStore` to render within provider or new hooks; add tests for provider reset/unmount, content-page map links with explicit layers, race/back-forward cases, `mapHref` canonicalization, and D-RAP/BTS link integration.

**Tests:** full Vitest, typecheck, lint, build; map/url/time/panel/BTS/propagation/scan/LOS tests; new race tests; `rg` proves no production `zustand` import.

### Task 2: WP2 — Map accessibility, popovers, labels and behavior

**Files:** `frontend/src/features/map/mapPopover.ts` (shared hook/behavior), `frontend/src/features/bts/BtsMapPopover.tsx`, `frontend/src/features/live/LiveDetailPopover.tsx`, `frontend/src/features/map/{MapShellControls.tsx,MapFeaturePanel.tsx,MapFeatureDetails.tsx,mapFeatureDetails.ts,MapView.tsx,mapConfig.ts,mapPalette.ts,layerCatalog.ts}`, domain files `features/{environment/airQuality.ts,atlas/atlas.ts,broadcast/dab.ts,broadcast/dvb.ts,maritime/maritime.ts,amateur/amateur.ts,cells/cells.ts,propagation/drapLayer.ts,satellites/satellitePositions.ts}`, fixture build/config (`frontend/vite.config.ts`, fixture server/scripts, `.env.example`, tests).

**Requirements:**
- Extract shared focus/Escape/restore/latest-callback behavior for BTS/live map popovers; both use it with tests covering both.
- Add persistent compact "Atrybucje" button/panel in map controls showing active-layer attributions/legal links independent of LayerManager (detailed legends stay in LayerManager); fits viewport/mobile and doesn't cover map.
- `MapFeaturePanel`: reset `layerFilter` on close and when selected layer becomes inactive; test reopen behavior.
- Map feature details/domain popups: translate remaining source-language terms (EMODnet habitat `energy_class`/`salinity`/`oxygen`, Atlas `Anchor`/tags) via labels/domain helpers; source codes only secondary; tests.
- `MapView`: preserve satellite source version (`?v=`) across theme style switch until next tick; ignore map keyboard shortcuts when Ctrl/Meta/Alt held; replace naive polygon ring average with validated interior point fallback (test concave polygon); gate runtime `window.__RF_MAP_STYLE_*__` override behind explicit fixture build flag (`VITE_FIXTURE_MODE`/equivalent) so production ignores it; fixture server/tests/build set the flag appropriately, production mapConfig test verifies ignore.
- Keep existing layer names (33 toggles) and behavior; update tests as needed; no raw hex outside approved palette/domain modules.

**Tests:** targeted MapView/popover/layer/Marquee tests; unit tests for shared popover hook; popup/details translation per family; satellite version across setStyle; modifier shortcuts; concave polygon; runtime style override gating; full Vitest/typecheck/lint/build.

### Task 3: WP3a — Container-aware DataTable and semantic cards

**Files:** `frontend/src/components/data/data-table.tsx`, `frontend/src/components/data/__tests__/data-table.test.tsx`, consumers needing config (`features/stations/StationDetailPanel.tsx`, possibly scanner results), related tests.

**Requirements:**
- DataTable automatically switches table→cards based on container width (ResizeObserver/container-aware, not viewport), with configurable breakpoint/override; desktop 400px analysis panel channel table must render cards (assert in test/real component).
- Keep existing table semantics/captions/aria labels/row/card priorities and viewport fallback when ResizeObserver unavailable.
- Fix clickable card semantics: never wrap block `<div>/<dl>` in `<button>`. Use a valid accessible pattern (e.g., card container with a real action button/link, or overlay/label button with proper accessible name) supporting Enter/Space, no nested interactive elements, no double-fire with actions; tests for keyboard/click/nested actions and valid DOM structure.
- Preserve `rowAttributes`, `ariaSort`, grouped tables, mobile card testids; no horizontal viewport overflow.
- Add tests covering narrow container cards, semantic clickable card, keyboard activation, actions not double firing, desktop wide table unchanged.

**Tests:** component tests via ResizeObserver/matchMedia stubs; station panel test; full Vitest/typecheck/lint/build.

### Task 4: WP3b — Shared components, accessibility, errors and scanner/panel edges

**Files:** `frontend/src/components/ui/{tabs.tsx,field.tsx,dialog.tsx,sheet.tsx}`, `frontend/src/components/data/{error-state.tsx,filter-bar.tsx,query-state.tsx}`, `frontend/src/features/auth/RequireAuth.tsx`, `frontend/src/lib/queryClient.ts`, `frontend/src/app/{RootErrorBoundary.tsx,RouteErrorPage.tsx,router.tsx}`, `frontend/src/components/layout/*`, `frontend/src/features/open-data/OpenDataLayout.tsx`/error boundary integration, `frontend/src/features/scanner/{ScanResults.tsx,ScannerPanel.tsx}`, `frontend/src/features/map/AnalysisPanel.tsx`/analysisPanelContext, `frontend/src/features/stations/StationDetailPanel.tsx`, `frontend/src/features/live/LiveDetailPopover.tsx`, `frontend/src/features/propagation/*` and admin BTS pages for heading levels, tests.

**Requirements:**
- Inline prose links (station sources/nearby, popover attributions) get `pointer-coarse` min 44px targets without breaking wrapping.
- `TabsTrigger` adds `pointer-coarse:min-w-11`; tests.
- `Field` render-prop exposes `required`/`aria-required` on controls; update tests/usages.
- Correct heading hierarchy: Propagation cards/hero and admin BTS metric cards use `h2` under page `h1` (no h3 skip); add heading-order/axe checks for these routes.
- Error/routing: `ErrorState` handles async retry promises (pending/disabled, no unhandled rejection); `RequireAuth` disables/shows pending retry during refetch; queryClient treats any AbortError (including plain Error named AbortError) as non-retryable and only retries known transient errors, not arbitrary programmer errors; remove redundant RootErrorBoundary layer (test provider error); fix duplicate h1 when `/open-data/*` child route errors (layout h1 + RouteErrorPage) and add axe/heading test; add error-page axe coverage.
- Dialog/Sheet header applies right padding only when close button shown; add tests for Dialog/Tabs className merging and Tabs wrapping/touch classes; replace source-regex TooltipProvider test with behavioral test via exported AppProviders or equivalent.
- `FilterBar`: explicit clear visibility semantics (`hasActiveFilters` required or default hide), update callers/tests.
- Scanner virtualized roving tab stop: handle unmounted active row and Home/End via `scrollToIndex`, keep active index independent, fallback tab stop on first rendered row; tests beyond first window/unmount.
- Unify mobile sheet/panel close breakpoint to 640px (AnalysisPanel/context/tests at 640/641).
- Add missing tests: station mobile `Pokaż na mapie` closes sheet; ChangePasswordDialog 400→new-password field mapping; long URL wrapping in shared links; AirQualityList retry button assertion (if not already in Task 7).

**Tests:** unit/component tests for all above; axe/heading tests; full Vitest/typecheck/lint/build.

### Task 5: WP4a — Users, dialogs and out-of-range pagination

**Files:** `frontend/src/features/admin/{UsersPage.tsx,UserDialog.tsx,UserTable.tsx,users.test.tsx}`, `frontend/src/features/auth/ChangePasswordDialog.tsx`/tests (if not in Task 4), paginated pages `features/admin/{IngestRunsPage.tsx}`, `features/admin/manual-imports/ManualImportsPage.tsx`, `features/admin/alerts/AlertEventsPage.tsx` + tests, shared pagination/url helpers as needed.

**Requirements:**
- `UsersPage.clearFilters`: avoid pushing duplicate history when URL already canonical/empty (use replace appropriately); test.
- `UserDialog` focus restore never targets connected `<body>`; restore only to a meaningful previously focused interactive element/trigger; fallback to dialog submit/trigger; test clicking unfocused button.
- Out-of-range URL page on Users, IngestRuns, ManualImports, Alerts: when `data.total > 0` and page > last page/empty items, replace URL to last valid page (or equivalent recoverable behavior) instead of misleading empty state hiding pagination; tests.
- Ensure ChangePassword 400 field mapping covered if not done Task 4.
- Preserve all CSRF/mutation/validation behavior.

**Tests:** focused tests, full Vitest/typecheck/lint/build.

### Task 6: WP4b — Admin sources/workers/imports/BTS review queue and watchdogs

**Files:** `features/admin/sources/{SourcesPage.tsx,sources.test.tsx}`, `features/admin/workers/{WorkersPage.tsx,workers.test.tsx}`, `features/admin/manual-imports/{UploadImportDialog.tsx,ManualImportsPage.tsx,tests}`, `features/admin/bts/{BtsReviewQueuePage.tsx,BtsQualityPage.tsx,btsOverview.ts,tests}`, `features/watchdogs/*`, `src/lib/watchdogLabels.ts`, labels/helpers, tests.

**Requirements:**
- Sources unknown deep-linked manual `source` in Select shows secondary raw key alongside unknown label; SourceLicenseBadge normalizes case consistently with labelOf; tests for mixed/unknown case; copy terms “Ostatnia migawka”, “Punkt końcowy...” handled here or Task 8 (ensure all).
- UploadImportDialog rejects extensionless filename via extension validation; test.
- BtsReviewQueue: ActiveOverridesSection preserves existing data on stale refresh error (shows inline stale error, not replace); clear stale API error when a subsequent invalid validation attempt occurs; QueueNotice avoids nested live regions; `approved` comparisons case-insensitive in BtsQualityPage/btsOverview; candidate raw metadata moved from debug-ish `<details>` to readable Polish secondary fields; tests.
- Watchdog labels uses own-property safe lookup (`hasOwnProperty`/Map); replace brittle source-text test with behavioral test; remove redundant coarse classes; restore prior field IDs (`watchdog-lat`, `watchdog-lon`, `watchdog-teryt-code`, etc.) while preserving error IDs; tests for IDs/prototype key.
- Preserve CSRF/decisions/validation/behavior.

**Tests:** focused tests, full Vitest/typecheck/lint/build.

### Task 7: WP4c — Station history and Open Data edge cases

**Files:** `features/stations/{historyFormat.ts,StationHistory.tsx,stations.test.tsx,historyFormat.test.ts}`, `features/open-data/{useOpenDataSearch.ts,openDataSearch.ts,OpenDataLayout.tsx,openData.test.tsx,openDataSearch.test.ts}`, `features/maritime/{MaritimePage.tsx,tests}`, `features/environment/{AirQualityList.tsx,tests}`, shared link/date tests as needed.

**Requirements:**
- History: defensive channel entry with only `channel_key` preserves unknown fields (labels or secondary pairs) instead of dropping; unknown enum renders Polish fallback in main sentence with raw code separately as secondary `<code>` (no `Nieznana wartość (SUSPENDED)` inline); unknown actions/fields raw codes secondary only; tests.
- OpenData `useOpenDataSearch`: back during debounce cancels timer and resets draft even if URL equals last committed value (lane with other params); fake-timer test.
- Nested unknown path `/open-data/operators/nie-ma` does not mark parent section active; test.
- Seabed parser/builder consistently handles `q`/`page` (either supported through URL/API or rejected in parser with invalidKeys); test round-trip/canonicalization.
- Seabed attribution blocks/test IDs remain visible in loading/error/empty (outside QueryState or duplicated) while licence text/page-level attribution stays.
- Add missing tests: long URL wrap assertion, AirQuality retry button assertion (if not done Task 4).
- Preserve all API behavior and existing OpenData URL tests.

**Tests:** focused tests, full Vitest/typecheck/lint/build.

### Task 8: WP5 — Copy, labels and contrast

**Files:** `src/lib/labels.ts`, `src/lib/labels.test.ts`, `src/theme/chartPalette.ts`/test, `features/admin/sources/SourcesPage.tsx`, `features/admin/workers/WorkersPage.tsx`, `features/stations/StationDetailPanel.tsx`, `features/stations/historyFormat.ts`, `features/amateur/AmateurPage.tsx`, `features/maritime/MaritimePage.tsx`, `features/atlas/AtlasPage.tsx`/domain modules, tests.

**Requirements:**
- Copy/Polish: `AUTO_BULK` → „Automatyczny zbiorczy”; „Ostatni snapshot” → „Ostatnia migawka” (stations, sources, history); „Endpoint (zredagowany przez API)” → „Punkt końcowy (zredagowany przez API)”; `Designator` → „Oznaczenie”; Atlas `Anchor` → Polish equivalent with source term secondary if needed; `(Coarse substrate)` placeholder Polish only; source-language EMODnet/Atlas detail terms translated with raw code secondary.
- Light Kp `unsettled` token darkened to achieve >=3:1 contrast against light card background; add contrast ratio test in chartPalette test (and keep tests passing).
- Unknown enum/copy consistency: check labels tests; raw codes only secondary.
- Update any affected snapshots/docs only in Task 10.

**Tests:** labels/palette/contrast tests, feature tests for copy, full Vitest/typecheck/lint/build.

### Task 9: WP6a — ESLint scope, Lighthouse build dedup, docs

**Files:** `frontend/eslint.config.js`, `frontend/lighthouserc.cjs`, `frontend/scripts/run-lighthouse.mjs`, `.github/workflows/ci.yml`, `frontend/README.md`, `.github/workflows` if needed, `frontend/src/test/setup.ts`, `scripts/check-docs.sh` if needed.

**Requirements:**
- ESLint: narrow color-rule test override from all test files to only files that genuinely assert color constants (or import palette constants rather than literal hex); production/source still protected; `npm run lint` passes.
- Lighthouse: avoid rebuilding `dist` three times. Build once in `run-lighthouse.mjs`/CI, run desktop+mobile fixture profiles using fixture server without rebuilding (local `npm run lighthouse` still works from clean checkout); verify CI job builds appropriately and still asserts `/login`, `/map`, `/bts` desktop+mobile. Update timings/docs; run Lighthouse if feasible.
- Docs: correct `frontend/README.md` setup shims wording (only ResizeObserver/canvas global; pointer/scroll shims per-test); remove stale Popover mention in `frontend/src/test/setup.ts`; update README for new state architecture (MapUiProvider, Zustand removed) and any new fixture flag (`VITE_FIXTURE_MODE`); check-docs passes.
- Ensure no stale docs/test comments remain from prior tasks.

**Tests:** `npm run lint`, Lighthouse config/run, docs check; full Vitest/typecheck/build.

### Task 10: WP6b — Tablet visuals, coverage gaps, snapshots and real-backend e2e evidence

**Files:** `frontend/playwright.config.ts`, `frontend/e2e/app/*` (visual/popovers/overflow/smoke/accessibility), snapshots, `.github/workflows/ci.yml` if needed, docs, scripts.

**Requirements:**
- Add tablet visual snapshots for key screens (currently skipped) and popover tests on tablet (768px), removing intentional tablet skips; justify any remaining skips.
- Add overflow assertion at 1024px that mobile bottom nav is hidden/desktop layout active; keep 360/390/768/1024/1440 coverage.
- Add axe/heading checks for 404/auth/route-error screens; ensure all routes/dialogs covered.
- Regenerate only intentionally changed visual baselines across desktop/tablet/mobile after all UI/copy/DataTable/state changes; review baseline list and ensure no hidden unexpected changes.
- Run real-backend e2e (`make frontend-e2e` / `scripts/frontend-e2e.sh`) against local Docker/DB/API stack if environment supports; fix selectors/flakiness; if impossible locally, document exact blocker and ensure CI job is required and verified via config; report commands/results.
- Final full gates: lint, typecheck, Vitest (`--run`), build, size, check-docs, full fixture Playwright all projects, Lighthouse desktop+mobile; report numbers and any deferred items (must be zero).
- Update docs for any test/CI changes.

**Tests:** all commands above; real-backend e2e evidence or blocker; final full review.
