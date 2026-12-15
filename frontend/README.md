# RF Platform frontend

Private, map-first SPA for the RF Platform API. Built with Vite 8, React 19,
TypeScript, Tailwind CSS 4, Radix/shadcn UI primitives, TanStack Query,
Zustand, MapLibre GL, and Sonner.

## Requirements

- Node 24.20.0
- npm 11.19.0

## Commands

```bash
npm ci
npm run dev        # Vite dev server on http://localhost:5173
npm run build      # type-check and produce static assets in dist/
npm run preview    # serve the production build
npm run size       # enforce gzip bundle budgets from the Vite manifest
npm run lighthouse # Lighthouse CI against the built /login page
npm run lint       # ESLint
npm run typecheck  # tsc --noEmit
npm test -- --run  # Vitest once
```

`npm run size` requires a fresh `npm run build` (it reads
`dist/.vite/manifest.json`). `npm run lighthouse` needs a Chrome/Chromium
binary; if Lighthouse cannot find one, install Playwright's Chromium
(`npx playwright install chromium`) and point `CHROME_PATH` at it.

The dev and preview servers proxy `/api`, `/health`, and `/ready` to the Rust
API at `http://127.0.0.1:8080`.

End-to-end Playwright specs live in `e2e/` (`smoke.spec.ts`, `live.spec.ts`,
`watchdogs.spec.ts`). They target the real API and seeded data, and are run
from the repository root with `make frontend-e2e`; see the root `README.md`
for prerequisites, seeding, and credential handling. `playwright.config.ts`
builds the app and starts `vite preview` on port 4173 when run directly.

## Environment

Copy `.env.example` to `.env` and adjust if needed:

```text
VITE_MAP_STYLE_LIGHT_URL=https://tiles.openfreemap.org/styles/positron
VITE_MAP_STYLE_DARK_URL=https://tiles.openfreemap.org/styles/dark
```

Both values are build-time settings baked into the bundle; `frontend/Dockerfile`
exposes matching build arguments with the same defaults. `getMapStyleUrl(theme)`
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

## Testing

Vitest runs in jsdom with Testing Library and MSW. `src/test/setup.ts` starts
and stops the shared MSW server and installs jsdom shims for Radix pointer,
scroll, and ResizeObserver APIs; add per-test handlers with `server.use(...)`.
Use `renderWithProviders` for UI wrapped in the query client, theme, tooltip
provider, router, and auth context, or `renderApp` for the full router with
optional `/auth/me` overrides from `src/test/render.tsx`.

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
├── stores/          # transitional Zustand UI bridge shared with legacy map/feature panels
├── theme/           # ThemeProvider, ThemeToggle, chartPalette
├── test/            # Vitest setup, MSW server, render helpers
├── types/           # API types
├── App.tsx          # RouterProvider mount
├── index.css        # Tailwind entry, tokens, font faces
└── main.tsx         # browser entry and root providers
```
