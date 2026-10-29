# RF Platform frontend

Private, map-first SPA for the RF Platform API. Built with Vite, React,
TypeScript, Tailwind CSS, and shadcn/ui.

## Requirements

- Node 24.20.0
- npm 11.19.0

## Commands

```bash
npm install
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
(`npx playwright install chromium`) and point `CHROME_PATH` at the binary.

The dev and preview servers proxy `/api`, `/health`, and `/ready` to the Rust
API at `http://127.0.0.1:8080`.

## Environment

Copy `.env.example` to `.env` and adjust if needed:

```text
VITE_MAP_STYLE_URL=https://tiles.openfreemap.org/styles/dark
```

## Testing

Vitest runs in jsdom with Testing Library and MSW. `src/test/setup.ts` starts
and stops the shared MSW server; add per-test handlers with `server.use(...)`.
Use `renderWithProviders` from `src/test/render.tsx` to get a query client and
a memory router.

## Structure

```text
src/
├── components/ui/  # shadcn/ui primitives
├── lib/            # shared helpers
├── test/           # Vitest setup, MSW server, render helper
├── App.tsx         # app shell and routes
├── index.css       # Tailwind entry and dark theme tokens
└── main.tsx        # browser entry
```
