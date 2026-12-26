# RF Platform

## Overview

RF Platform is a self-hosted, private platform for Polish RF and spectrum
intelligence. It collects licensed station data, radio-link records, reference
geometry, live repeater/radiosonde/WebSDR feeds, and (later) community
observations into one queryable PostGIS database, then serves them through a
Rust API and map frontend.

The platform is operated privately: there is no public sign-up, no public
data dump, and no third-party analytics.

## Architecture

- **Rust workspace** (`backend/`) — Axum HTTP API, ingestors, RF engine, live
  workers, and watchdog, split into small crates.
- **PostgreSQL 18 + PostGIS 3.7** — system of record. Stations, channels,
  provenance, reference geometry, and change history all live here. The
  `postgis/postgis:18-3.7` image used by Compose and production Coolify is
  pinned to the same multi-arch digest; do not replace it with a floating tag.
- **Redis 8.10.2** — cache and ephemeral coordination only. Losing Redis never
  loses data.
- **S3-compatible storage** — the `rf-raw` bucket holds raw source snapshots
  (written by the scheduled ingestor) and manual-import objects (uploaded and
  downloaded through the API and consumed by the RepeaterBook worker).
  SeaweedFS provides it in local Compose and Coolify; any compatible S3
  provider works. The scheduled ingestor, the API manual-import store, and
  every `worker-runtime` process receive the five `S3_*` variables; the worker
  apps share the API's manual-import bucket/credentials unless a dedicated
  worker credential is provisioned. Live workers, the watchdog, and the
  migration job have no S3 credentials. Backups use a separate off-host bucket
  with their own `BACKUP_S3_*` / `AWS_*` credentials.
- **Frontend** (`frontend/`) — Vite + React SPA served as static files by
  Nginx. MapLibre GL renders the map, and the SPA reaches the API on the same
  origin through `/api`.

Local infrastructure runs through Docker Compose. Production runs on Coolify;
see [`deploy/coolify.md`](deploy/coolify.md), including the separate
[staging project](deploy/coolify.md#staging),
[resource limits and log rotation](deploy/coolify.md#resource-limits-log-rotation-and-disk-alerts),
and the quarterly
[restore drill runbook](docs/runbooks/restore-drill.md). Production hardening
that is deliberately deferred past launch is tracked in the
[post-launch backlog](docs/runbooks/post-launch-backlog.md).

## Repository layout

```text
rf-platform/
├── .env.example
├── .github/
│   ├── dependabot.yml
│   └── workflows/
│       └── ci.yml
├── .gitignore
├── LICENSE
├── Makefile
├── README.md
├── docker-compose.yml
├── deploy/
│   ├── coolify.md
│   ├── backup/             # PostGIS/SeaweedFS backup image and scripts
│   │   ├── Dockerfile
│   │   ├── backup-postgis.sh
│   │   ├── restore-postgis.sh
│   │   ├── backup-seaweedfs.sh
│   │   ├── lib-db.sh       # synced copy of scripts/lib-db.sh
│   │   └── lib-status.sh   # fail-open backup_runs status recorder
│   └── db/
│       └── README.md       # per-service roles and grant matrix
├── docs/
│   └── runbooks/
│       ├── post-launch-backlog.md # deferred production hardening + priority
│       ├── source-onboarding.md # mandatory new-source onboarding checklist
│       ├── worker-http-cache.md # HTTP cache, budget, redaction and exception policy
│       ├── network-data.md # Europe network sources, import, gates, attribution and RODO
│       ├── network-routes.md # routes, submarine cables, landing points and HELCOM/OFDS import
│       ├── network-bandwidth.md # PeeringDB, ITU DataHub/World Bank archive, M-Lab, Ookla and throughput
│       ├── network-routing.md # logical BGP/ASN layer and RouteViews offline import
│       ├── network-outages.md # Cloudflare Radar, OONI, PCH IXP traffic and outages
│       ├── network-coverage.md # country coverage packs FR/UK/AT/PT and import
│       ├── network-facility-energy.md # facility energy, water and context data
│       ├── network-history.md # snapshots, changes, trends and watchlists
│       ├── network-admin.md # curation, conflicts, audit, exports and sensitivity policy
│       ├── network-source-outreach.md # restored research sources access/outreach matrix
│       ├── admin-audit.md # admin audit log, grants, and retention
│       ├── api-request-log.md # API request log, redaction, and retention
│       ├── metrics.md      # Prometheus /metrics endpoint, scrape, and alerts
│       └── restore-drill.md # quarterly PostGIS/SeaweedFS restore drill
├── frontend/
│   ├── Dockerfile          # Node 24 build -> Nginx runtime
│   ├── nginx.conf.template # SPA fallback, API proxy, cache, CSP
│   ├── docker-entrypoint.sh
│   ├── scripts/
│   │   └── check-frontend-size.mjs
│   └── src/
├── scripts/
│   ├── backfill-role-smoke.sh # rf_maint backfill in a scratch database
│   ├── backup-restore-smoke.sh # dump/restore/schema round-trip smoke
│   ├── bootstrap-db-roles.sh # create/converge per-service DB roles
│   ├── check-db-roles.sh     # assert the least-privilege grant matrix
│   ├── check-db-url.sh       # URL option parsing regression check
│   ├── check-schema.sql
│   ├── check-constraints.sql
│   ├── check-source-catalog.sh # source_catalog onboarding gate
│   ├── check-docs.sh
│   ├── frontend-e2e.sh     # Playwright harness (API + preview build)
│   ├── ingest-smoke.sh     # ingestor fixture smoke test
│   ├── lib/
│   │   └── test-db-guard.sh # local-database guard for destructive scripts
│   ├── lib-db.sh           # shared URL parsing / PG* helpers
│   ├── role-behavior-smoke.sh # trigger path, negative writes, pg_dump
│   ├── role-smoke.sh       # API runtime smoke as rf_api
│   ├── seed-admin.sh       # one-off admin bootstrap
│   ├── setup-branch-protection.sh # required CI checks on Master
│   ├── smoke.sh            # end-to-end foundation and API smoke test
│   └── tests/
│       ├── test-coolify-deploy.sh # Coolify deploy script regression tests
│       ├── test-coolify-worker-fleet.sh # worker fleet script regression tests
│       ├── test-db-guard.sh # regression test for the database guard
│       ├── test-source-catalog.sh # source catalog gate regression tests
│       ├── test-source-catalog-gate.sh # end-to-end source gate on local DB
│       └── check-worker-cache-policy.sh # HTTP cache/budget/redaction policy gate
└── backend/
    ├── .dockerignore
    ├── Cargo.toml
    ├── Cargo.lock
    ├── Dockerfile
    ├── Dockerfile.ingestor  # scheduled UKE/PLK ingestion job
    ├── Dockerfile.live-workers # live feed workers
    ├── Dockerfile.watchdog  # watchdog matcher, delivery, and health alerts
    ├── rust-toolchain.toml
    ├── data/
    │   └── reference/
    │       └── pkp_channels.csv
    ├── migrations/
    │   ├── 0001_extensions.sql
    │   ├── 0002_core.sql
    │   ├── 0003_channels_sources.sql
    │   ├── 0004_reference.sql
    │   ├── 0005_auth_community.sql
    │   ├── 0006_indexes_triggers.sql
    │   ├── 0007_state_history.sql
    │   ├── 0008_live.sql
    │   ├── 0009_watchdogs.sql
    │   ├── 0010_watchdog_indexes.sql
    │   ├── 0011_source_state_history.sql
    │   ├── 0012_historical_link_geometry.sql
    │   ├── 0013_historical_link_geometry_3857.sql
    │   ├── 0014_station_bbox_geometry.sql
    │   ├── 0015_city_centroids.sql
    │   ├── 0016_station_source_identity.sql
    │   ├── 0017_ingest_progress.sql
    │   ├── 0018_ingest_quality_and_site_category.sql
    │   ├── 0019_sorting_indexes.sql
    │   ├── 0020_source_worker_catalog.sql
    │   ├── 0021_fetch_runtime.sql
    │   ├── 0022_manual_imports.sql
    │   ├── 0023_manual_worker.sql
    │   ├── 0024_radioid_worker.sql
    │   ├── 0025_phase_b_uke_open_data.sql
    │   ├── 0026_phase_c1_osm.sql
    │   ├── 0027_phase_c3_aviation.sql
    │   ├── 0028_phase_c4_satellites.sql
    │   ├── 0029_phase_c5_aprs.sql
    │   ├── 0030_phase_c6_mesh.sql
    │   ├── 0031_phase_c7_ttn.sql
    │   ├── 0032_phase_c9_space_weather.sql
    │   ├── 0033_phase_c10_gios_air_quality.sql
    │   ├── 0034_phase_c11_uke_dab.sql
    │   ├── 0035_phase_c11b_uke_dvb.sql
    │   ├── 0036_phase_c8a_amateur_networks.sql
    │   ├── 0037_phase_c12a_maritime.sql
    │   ├── 0038_phase_c13a_atlas_probes.sql
    │   ├── 0039_phase_c14a_opencellid.sql
    │   ├── 0040_bts_category.sql
    │   ├── 0041_bts_site_aliases.sql
    │   ├── 0042_bts_operator_aliases.sql
    │   ├── 0043_bts_match_overrides.sql
    │   ├── 0044_bts_site_events.sql
    │   ├── 0045_expansion_time_analytics.sql
    │   ├── 0046_saved_views_favorites.sql
    │   ├── 0047_watchdog_targets.sql
    │   ├── 0048_watchdog_schedule_digest.sql
    │   ├── 0049_watchdog_feed_tokens.sql
    │   ├── 0050_webpush_subscriptions.sql
    │   ├── 0051_realtime_notify.sql
    │   ├── 0052_admin_audit_log.sql
    │   ├── 0053_api_request_log.sql
    │   ├── 0054_notification_center.sql
    │   ├── 0055_satellite_pass_watch.sql
    │   ├── 0056_search_indexes.sql
    │   ├── 0057_backup_runs.sql
    │   ├── 0058_feature_flags.sql
    │   ├── 0059_alert_notify_bounds.sql
    │   ├── 0060_network_source_gate.sql
    │   ├── 0061_network_cities.sql
    │   ├── 0062_network_facilities.sql
    │   ├── 0063_network_backbone.sql
    │   ├── 0064_worker_runtime_fixes.sql
    │   ├── 0065_worker_roles.sql
    │   ├── 0066_network_worker_spatial_ref.sql
    │   ├── 0067_api_worker_tables_read_only.sql
    │   ├── 0068_api_partial_writes.sql
    │   └── 0069_itu_datahub_and_archive_bandwidth.sql
    └── crates/
        ├── api-server/     # Axum HTTP process
        ├── blob-store/     # manual-import S3 object store
        ├── core-models/    # shared domain types
        ├── fetch-runtime/  # budgets, conditional GET, freshness, heartbeats
        ├── live-workers/   # live feed workers
        ├── rf-engine/      # propagation and RF calculations
        ├── uke-ingestor/   # UKE dataset ingest
        ├── watchdog-bot/   # matcher, alert delivery, and health notifications
        └── worker-runtime/ # one manual/open-data worker per process
```

`docker-compose.yml` is local infrastructure only; the API is not part of the
Compose stack. Migrations live in `backend/migrations/`, one concern per file.

## CI and release gates

`.github/workflows/ci.yml` runs on every pull request and on pushes to
`Master`. All jobs use GitHub-hosted `ubuntu-24.04` runners; no self-hosted
runner labels are required. The jobs are:

| Job | What it enforces |
| --- | --- |
| `test` | Rust formatting, clippy with `-D warnings`, workspace tests, build, `scripts/check-docs.sh`, the worker cache policy self-test + full scan (`scripts/tests/check-worker-cache-policy.sh`), and `scripts/backup-s3-verify-smoke.sh`. |
| `frontend` | `npm ci`, lint (including jsx-a11y and colour rules), type-check, unit tests, production build, bundle budgets, and the fixture Playwright/axe suite (desktop, tablet, mobile, plus 360x800 and 1024x768 overflow projects, including `/network`). |
| `lighthouse` | Fixture bundle built once with `VITE_FIXTURE_MODE=true`, Playwright Chromium, and Lighthouse CI performance/accessibility budgets for `/login`, `/map`, `/bts`, `/network`, and `/admin/network` in desktop and mobile profiles (three runs, median assertions). |
| `migrations-schema` | Migrations, schema and constraint checks, least-privilege role bootstrap and smokes, `scripts/check-source-catalog.sh` source catalog gates with `scripts/tests/test-source-catalog.sh` and `scripts/tests/test-source-catalog-gate.sh`. |
| `db-tests` | Ignored DB suites in a parallel matrix with isolated PostGIS and Redis services: `api-server` split into two deterministic file shards, `worker-runtime`, and `uke-ingestor` + `live-workers` + `watchdog-bot`. |
| `migrations` | Required aggregate gate that succeeds only after `migrations-schema` and every `db-tests` matrix leg pass; keeps the branch-protection check name stable. |
| `docker` | Builds the API, frontend, ingestor, live workers, and watchdog images; asserts the API runs as uid 10001 and validates the frontend nginx configuration. |
| `e2e` | PostGIS and Redis services, migrations, Playwright Chromium, and `make frontend-e2e`. |
| `audit` | `(cd backend && cargo audit)` with the documented `rustls-webpki` and optional-SQLite ignores, plus `npm audit --omit=dev`. |
| `dependency-review` | Reviews dependency changes on pull requests and fails on high-severity additions; advisory until promoted to the required set. |

The `migrations-schema` job runs `./scripts/check-source-catalog.sh` in the
`Check source catalog gates` step after migrations and role bootstrap, using
`OWNER_DATABASE_URL`; the script prefers `OWNER_DATABASE_URL` and falls back to
`DATABASE_URL`. It then runs `scripts/tests/test-source-catalog.sh` and
`scripts/tests/test-source-catalog-gate.sh` (disposable schema clone, no
catalog changes left behind). The required `migrations` check is an aggregate
gate over `migrations-schema` and all `db-tests` matrix legs, so no DB suite
can fail while the branch-protection context still reports success. Follow
the mandatory
[source onboarding runbook](docs/runbooks/source-onboarding.md) before adding
or enabling any source, and run the same gate locally with
`make check-source-catalog`. For a network-layer source, follow the
[network data runbook](docs/runbooks/network-data.md); for any new worker/CLI
HTTP fetch, follow the [HTTP cache policy](docs/runbooks/worker-http-cache.md)
and run `./scripts/tests/check-worker-cache-policy.sh --self-test` and
`./scripts/tests/check-worker-cache-policy.sh` (also enforced by the `test`
job).

The `backup-restore` job also runs the PostGIS backup/restore smoke and
SeaweedFS smoke on every pull request and push to `Master` but is not part of
the required branch-protection set; the smoke asserts PostGIS/SeaweedFS
`backup_runs` SUCCESS/FAILED recording, error truncation/redaction, and
fail-open behavior when status insertion is denied.

The `lighthouse` job runs on every pull request and push to `Master`. It builds
the fixture bundle once with `VITE_FIXTURE_MODE=true`, then runs the desktop and
mobile profiles against the deterministic fixture server without rebuilding per
profile, and uploads `frontend/lighthouse-report` (desktop and mobile
subdirectories). The `images` and `promote` jobs require `lighthouse` in
`needs`, so the staging and production deploy jobs behind them cannot publish
images without green Lighthouse budgets. It collects three runs per URL and
asserts on the median score, so one noisy run cannot fail the budget;
accessibility audits (`color-contrast`, `label`, `button-name`, `link-name`,
`heading-order`, `landmark-one-main`, `label-content-name-mismatch`,
`target-size`) must score 1. The fixture server mocks `/api/v1/...` and map
styles, so no live backend or external tile host is required.

The `docker` job is capped at 45 minutes. It keeps BuildKit enabled so the five
image builds reuse layers from the shared backend context, prunes stale build
cache before starting, and prunes the cache again when the job ends. The
`audit` job caches the `cargo-audit` binary per tool version, OS, and
architecture so it is compiled only when the cache misses.

A scheduled run every Monday at 05:17 UTC executes only the `audit` job, so a
new advisory is caught even when no code changed. The `dependency-review` job
runs on pull requests and fails on high-severity dependency additions; keep it
advisory until it has two green runs.

Dependabot opens weekly update pull requests for Cargo (`/backend`), npm
(`/frontend`), GitHub Actions (repository root), the backend, frontend and
backup Dockerfiles, and Docker Compose. Patch and minor Cargo/npm updates are
grouped into one PR per ecosystem, and GitHub Actions updates are grouped into
one PR. `@lhci/cli` is excluded from the npm group because its 0.x minor
releases have shipped breaking changes and deserve their own PR and Lighthouse
run. Major frontend upgrades (TypeScript, `@types/node`, `jest-dom`) and 0.x
Cargo migrations (`argon2`, `proj4rs`, `rust_xlsxwriter`) are ignored until
planned; MapLibre GL and `@maplibre/maplibre-gl-style-spec` majors must be
bumped together manually. Rust toolchain updates are also manual because they
must move with `rust-toolchain.toml`, the `dtolnay/rust-toolchain` action, and
all four backend Dockerfiles.

Protect `Master` so a pull request cannot merge unless the required checks
(`test`, `frontend`, `lighthouse`, `migrations`, `docker`, `e2e`, `audit`) pass
on an up-to-date branch, force pushes and deletions are blocked, and
administrators keep an emergency override:

```bash
# Preview the exact JSON; makes no API call.
./scripts/setup-branch-protection.sh --dry-run

# Requires gh authenticated with admin rights on the repository.
./scripts/setup-branch-protection.sh --apply
```

Set `BRANCH=<name>` if the protected branch is not `Master`.

A green `Master` CI run can deploy staging through the `deploy-staging` job when
the staging Coolify variables are configured. Production deploy jobs run only
on `v*` tags after `promote` and the `production` GitHub Environment approval;
Coolify's own Git auto-deploy stays disabled. See
[`deploy/coolify.md`](deploy/coolify.md).

## Prerequisites

- Docker Engine with Docker Compose v2
- Rust 1.100.0 (pinned by `backend/rust-toolchain.toml`)
- `sqlx-cli` 0.9.0 with the `postgres` and `rustls` features
- `psql` (PostgreSQL 18 client) for manual database inspection
- Python 3 for the role bootstrap/check/smoke URL and JSON helpers; the
  PostGIS container terminal alone is not sufficient unless `python3` is
  installed there. The scripts fall back to a Docker `psql` client when the
  host has no `psql`, but still need host `python3`.
- Node.js 24.20.0 and npm 11.19.0 for the frontend

## Quickstart

```bash
# 1. Local configuration. Review the values before starting anything.
cp .env.example .env

# 2. Start PostGIS, Redis, and SeaweedFS and wait for healthchecks.
make up
# equivalent to:
docker compose up -d --wait

# 3. Install the pinned migration tool (once).
cargo install sqlx-cli --version 0.9.0 --no-default-features --features postgres,rustls

# 4. Apply the schema.
make migrate
# equivalent to:
cd backend && sqlx migrate run

# 5. Build the API and create the first admin account. The generated password
#    is written to .secrets/admin-initial.txt; move it to a password manager
#    and change it after the first login.
(cd backend && cargo build -p api-server)
API_SERVER_BIN=backend/target/debug/api-server ./scripts/seed-admin.sh

# 6. Run the API.
(cd backend && cargo run -p api-server)

# 7. Verify liveness and readiness. Readiness also checks PostgreSQL, Redis,
#    and that the applied migration version is current.
curl http://localhost:8080/health
curl http://localhost:8080/ready
```

`make up` waits for all three containers to report healthy. If it exits
non-zero, inspect the failing service with `docker compose logs <service>`.

The local Compose stack publishes 5432 (PostGIS), 6379 (Redis), and 8333
(SeaweedFS S3 API) on `127.0.0.1` only, so they are not reachable from other
hosts. The API listens on 8080.

## Smoke test

`make smoke` (equivalent to `./scripts/smoke.sh`) runs the end-to-end check: it
sources `.env`, starts the Compose stack, asserts that PostGIS, Redis, and
SeaweedFS are healthy, verifies authenticated S3 access and that the
`S3_BUCKET` bucket exists, applies migrations twice (idempotency), validates
the schema and constraints, runs the Rust tests, and probes `/health` and
`/ready` on a locally started API.

It then builds `api-server`, seeds a throwaway `smoke-admin`, logs in with the
credentials from `.secrets/admin-initial.txt`, and asserts that
`/api/v1/auth/me` returns that admin, the station MVT tile
(`/api/v1/map/tiles/stations/0/0/0.mvt`) returns a non-empty vector tile, and
`/api/v1/scan` returns `200`. The scratch station/channel, the smoke admin, and
the generated credentials file are removed on exit, including after a failure,
so reruns are idempotent.

After the API checks, the script runs `npm ci` and `npm run build` in
`frontend/`, starts `vite preview` on port 4173 with `--strictPort`, and asserts
that `/` serves the SPA shell (`<div id="root">`) before stopping the preview.

It needs Docker Compose v2, `sqlx-cli` 0.9.0, `ss` (from `iproute2`), Node.js 24
with npm, and a `curl` built with `--aws-sigv4` support (curl 7.75 or newer;
confirm with `curl --version`). The script refuses to run if port 8080 is
already in use, and the frontend check fails if port 4173 is occupied.

When PostGIS and Redis already run outside this Compose project, set
`SMOKE_SKIP_COMPOSE=1`. That mode skips Compose startup, the container health
assertions, and the S3 check, and runs the schema/constraint files through
`psql "$DATABASE_URL"` (or, when `psql` is not installed, a throwaway
`postgis/postgis:18-3.7` client container) instead of `docker compose exec`:

```bash
SMOKE_SKIP_COMPOSE=1 make smoke
```

The external database and Redis must already be reachable at the URLs in
`.env`; the smoke script still applies migrations and validates the schema
itself.

Both `scripts/smoke.sh` and `scripts/frontend-e2e.sh` seed and delete rows, so
they run only when `DATABASE_URL` points at the local development database:
`postgres`/`postgresql` scheme, host `localhost` or `127.0.0.1`, port `5432` or
`5433`, user `rf`, and no query string. Otherwise they exit with a "refusing"
message before touching the database. `ALLOW_REMOTE_TESTS=1` bypasses the guard
with a warning; set it only for a deliberate throwaway remote database, never
for production. The scripts snapshot this variable from the shell before they
source `.env`, and `make` does not load `.env` as Make syntax at all: recipes
that need it source it only as shell environment. Setting
`ALLOW_REMOTE_TESTS=1` inside `.env` therefore cannot enable the override, and
`override`/`$(shell ...)` directives in that file are never executed. Run
`make test-db-guard` to exercise the guard without a database.

## Frontend

The frontend is a private, map-first SPA built with Vite 8, React 19,
TypeScript, Tailwind CSS 4, shadcn/ui, TanStack Query, and MapLibre GL. It
builds to static files in `frontend/dist/`; Nginx serves the bundle and proxies
the API paths, so the browser only talks to one origin.

### Development

```bash
cd frontend
npm ci
npm run dev        # http://localhost:5173, proxying /api to 127.0.0.1:8080
```

The dev server and `vite preview` proxy `/api`, `/health`, and `/ready` to the
Rust API at `http://127.0.0.1:8080`. Start the API first, or the login page
still renders but API requests return `502`.

### Build and test

| Command | Purpose |
| --- | --- |
| `make frontend-dev` | Vite dev server with API proxy. |
| `make frontend-build` | Type-check and build `frontend/dist/`. |
| `make frontend-test` | Vitest once in jsdom. |
| `make frontend-size` | Enforce gzip bundle budgets from the Vite manifest. |
| `make frontend-e2e` | Playwright end-to-end tests against the real API and a preview build. |
| `make test-db-guard` | Regression tests for the local-database guard (no database connection). |
| `cd frontend && npm run lint` | ESLint. |
| `cd frontend && npm run typecheck` | `tsc --noEmit`. |
| `cd frontend && npm run lighthouse` | Build the fixture bundle once and run Lighthouse CI against fixture `/login`, `/map`, `/bts`, `/network`, and `/admin/network` in desktop and mobile profiles. |

`make frontend-size` needs a fresh `make frontend-build` because it reads
`frontend/dist/.vite/manifest.json`; budgets cover entry JS (220 KB gzip),
MapLibre chunk + worker (700 KB), CSS (90 KB), latin/latin-ext WOFF2 fonts
(60 KB), and total JS + worker (1600 KB). `npm run lighthouse` builds the
fixture bundle once with `VITE_FIXTURE_MODE=true`, then starts the
deterministic fixture server for the desktop and mobile profiles and audits
`/login`, `/map`, `/bts`, `/network`, and `/admin/network` (three runs, median assertions). It falls back to
Playwright's Chromium when `CHROME_PATH` is unset; install it with
`npx playwright install chromium` or point `CHROME_PATH` at a system Chrome.

### PWA and WebPush notifications UI

The production bundle is an installable PWA. `/manifest.webmanifest` declares
the Polish name/description, standalone display, token-derived background and
theme colours, and 192/512/maskable icons checked in under
`frontend/public/icons/`; `index.html` links the manifest and Apple touch icon.
`/offline.html` is a minimal Polish offline page with no scripts or external
assets. `frontend/src/pwa/register.ts` registers `/sw.js` only for production
builds when `VITE_FIXTURE_MODE` is unset and `serviceWorker` is available; a
failed registration is logged without breaking the SPA.

The service worker only intercepts full-page navigations: it tries the network
and falls back to the cached `/offline.html` when offline. It never caches API
responses, hashed assets, tiles, or fonts. It also handles WebPush payloads
`{ title, body, url, tag }` with a Polish fallback title
(`Nowe powiadomienie RF Platform`) and tag (`rf-alert`), a same-origin-only
notification target, and focus/navigate-or-open behavior on click;
`pushsubscriptionchange` posts `{ type: 'rf-push-subscription-change' }` to open
clients so `handlePushSubscriptionChange()` can resubscribe from
`/api/v1/push/config`. Nginx serves `/sw.js` with
`Cache-Control: no-cache, no-store, must-revalidate` and the manifest with
`no-cache`; the CSP allows same-origin workers (`worker-src 'self' blob:`) and
the manifest (`manifest-src 'self'`).

The `/watchdogs` page renders the **Powiadomienia przeglądarki** card
(`src/features/push/PushNotificationsCard.tsx`). It explains insecure or
unsupported browsers, shows when WebPush is disabled server-side, handles the
`default`/`denied`/`granted` Notification permission states in Polish, and for
granted permission registers or removes this device's subscription through the
API, shows the subscription count and latest success/failure timestamps, and
offers a test alert through the first active `WEBPUSH` watchdog (or the hint to
create one). The watchdog dialog offers the **Powiadomienie w przeglądarce
(WebPush)** channel, hides the target endpoint field and submits an empty
`target_endpoint`. Logout unsubscribes and deletes the server row while the
session/CSRF token is still valid; an `UNAUTHORIZED_EVENT` only unsubscribes
locally (the server removes stale endpoints after a 410). Browser Push and
service workers require a secure context, so production must be served over
HTTPS (`http://127.0.0.1` is treated as secure for local development); VAPID
keys are configured as described in
[WebPush delivery and security](#webpush-delivery-and-security).

### Local API cache (IndexedDB) and „Dane lokalne”

The SPA keeps a small, explicit allowlist of reference/operational API
responses in browser IndexedDB (`rf-platform-offline` database, `responses`
object store, schema version 1) so read-only screens remain useful during
network or API outages. This is an app-level layer in `frontend/src/lib/api.ts`,
`offlineCachePolicy.ts`, and `offlineCache.ts`; the PWA service worker still
does not cache API responses, tiles, assets, or fonts, and only falls back to
`/offline.html` for full-page navigations.

- **Allowlist and TTL:** station list/detail/history/diff (7 days; nearby and
  diff 24 h), BTS list/detail (7 days; events 24 h), live repeaters/sondes/
  APRS/mesh-nodes/web-SDRs/summary (24 h max age offline; online fetches always
  refresh), propagation (6 h), analytics coverage and derived BTS analytics
  (`/api/v1/analytics/bts`) (24 h), open/reference data
  (`external-*`, `equipment*`, `numbering-plans`, `satellites*`, `lorawan*`,
  `environment/*`, `broadcast/*`, `amateur/*`, `maritime/*`, `/api/infra/v1/*`,
  `data-sources`) for 7 days. Query parameters are part of the sorted cache key.
- **Always excluded:** `/api/v1/auth/*`, `/api/v1/me/*`, `/api/v1/watchdogs*`,
  `/api/v1/push*`, `/api/v1/admin/*`, `/api/v1/events/*`, `/api/v1/feeds/*`,
  `/api/v1/search*`, `/api/v1/export/*`, `/api/v1/map/tiles/*`, everything
  outside `/api/`, and every non-GET mutation (POST/PATCH/PUT/DELETE never read
  or write the cache). `rf_session`/`rf_csrf` stay in cookies and are never
  stored in IndexedDB.
- **Request flow:** online GETs fetch fresh data and store only `200` JSON
  responses (fire-and-forget) up to 2 MB per entry; errors, HTML, blobs, MVT
  tiles, and oversized payloads are not cached. The cache enforces 2 MB per
  entry, 25 MB total, and 500 entries, evicting least-recently-accessed/oldest
  records. When the browser is offline, a fresh cached entry is returned without
  a fetch. Network `TypeError` failures and HTTP `502`/`503`/`504` responses
  fall back to a fresh cache entry; `400`/`401`/`403`/`404`/`409`/`422`/`429`/
  `500` never do, and a `401` always dispatches `rf:unauthorized`. Requests use
  a combined 9-second timeout; caller aborts are always rethrown and never
  masked by cached data.
- **Security note:** the API sends `Cache-Control: no-store` on JSON
  responses. The app-level cache intentionally ignores that header only for the
  allowlisted safe GETs above; it is not a general HTTP cache and never exposes
  excluded data. All cache read/write failures are swallowed with at most one
  warning so they never break a request.
- **UI and clearing:** an `OfflineBanner` in the app/map shells shows either
  „Jesteś offline — część danych może być niedostępna” or the cached-data notice
  with the last update time, and hides after `rf:network-ok`/`online`. The user
  menu item **Dane lokalne** opens a dialog with entry/byte statistics, the
  allowlist policy, **Wyczyść dane offline** (confirmation alert dialog), and
  **Eksportuj cache do JSON** (`rf-cache-YYYYMMDD.json`, disabled for an empty
  cache). Logout and `UNAUTHORIZED_EVENT` clear the cache alongside TanStack
  Query and browser-push cleanup. Without IndexedDB the UI reports „Ta
  przeglądarka nie obsługuje lokalnego cache” and cache calls are safe no-ops.
  The `/about` RODO section documents the scope, absence of personal data,
  logout/manual clearing, and cache export. It also explains that map tiles
  are not available offline: the OpenFreeMap ToS requires a unique app
  User-Agent that a browser cannot set, and the service worker never caches
  tiles, styles, glyphs or sprites.
- **Offline map pack (ToS gate):** offline tile caching is **not implemented**.
  OpenFreeMap's ToS (`https://openfreemap.org/tos/`, Last Updated 2026-12-17)
  permits offline downloads only when each download is at most 3,000 tiles and
  50 MB, uses at most 4 parallel requests (or MapLibre Native's default offline
  download), and is sent with a unique User-Agent identifying the app. Browser
  JavaScript/service workers cannot set `User-Agent`, so the web build cannot
  meet that condition. The „Dane lokalne” dialog shows a static Polish note
  (no map-pack controls) and the decision, OSM/ODbL analysis and future
  self-hosted/native/licensed options are recorded in
  [`docs/runbooks/offline-map-pack.md`](docs/runbooks/offline-map-pack.md).
  `/api/v1/map/tiles/*` stays excluded from the Wave 3 IndexedDB API cache.

### Help dialog, keyboard shortcuts, glossary, and „Co nowego”

The app shell and map shell register a global `?` shortcut that opens the
lazy-loaded **Pomoc i skróty** dialog. The listener ignores keystrokes typed in
`input`, `textarea`, `select`, and `contenteditable` elements and ignores
Ctrl/Cmd/Alt combinations and auto-repeat (Shift is allowed for layouts where
`?` needs it), and ignores `?` while another Radix dialog, alert dialog, or
menu is already open. The lazy help chunk shows an accessible
`Ładowanie pomocy…` status while loading and a local Polish error with
retry/dismiss if loading fails. Radix dialogs close on Escape and restore
focus to the previously focused element. The dialog has three tabs: **Skróty klawiszowe** renders an accessible
table with `<kbd>` keycaps for the real bindings (Ctrl/Cmd+K global search,
`?` help, Esc dialogs/menus, map arrows pan, `+`/`-` zoom, `0`/`Home` north),
**Słowniczek** searches the local Polish glossary (`ERP/EIRP`, `dBm/dBW`, LOS
and Fresnel zone, Maidenhead locator, TERYT, BTS, 5G NR, SGP4/TLE) by name,
aliases, and definition, and **Pomoc** links to `/about`, the RODO section
(`/about?sekcja=rodo`), `/export`, `/export/policy`, `/map`, `/tools`, and
`/changelog`. The user menu adds **Pomoc i skróty** and **Co nowego**; the
About footer and Tools header open the glossary/help dialog or link to the
changelog.

`/changelog` is a lazy AppShell route with a static Polish changelog
(`src/features/changelog/changelog.ts`) ordered newest first and free of
internal PR numbers. It is listed in `searchStatic` for all signed-in roles;
`/settings` is listed as well now that its route exists, and `/admin/flags` is
listed for admins only now that its admin route exists.
The help dialog code is split into its own lazy chunk so the entry JS budget
stays unchanged.

### End-to-end browser tests

#### Deterministic fixture suite (default)

`cd frontend && npx playwright test` runs `frontend/e2e/app/*.spec.ts` against
the built SPA served by `frontend/scripts/fixtures/fixture-server.mjs` in three
main viewport projects (`app-desktop` 1440x900, `app-tablet` 768x1024,
`app-mobile` 390x844) plus dedicated hard-viewport projects for the overflow
suite (`app-mobile-360` 360x800 and `app-desktop-1024` 1024x768). The server
provides stable JSON/MVT responses for every route, injects local MapLibre
styles (no external tile requests), and supports fixture auth: `/login` is
anonymous while protected routes use the `rf_fixture_auth=admin` cookie (the
login form also sets it). The suite covers smoke/no-overflow and axe scans on
every route and error screen (top-level and nested 404, auth `/auth/me`
failure, lazy route chunk failure), responsive navigation at 360/390/768/1024/
1440 (desktop sidebar replaces the mobile bottom nav at 1024px), tablet map
popover geometry, light/dark theme toggles, keyboard navigation and focus
restoration in dialogs/sheets, the `?` help dialog (input exclusion, tabs,
glossary search, axe and 360/1024 overflow), `/changelog` smoke/axe/overflow,
map keyboard controls, time-travel controls
(playback steps, pause, stop at today), and visual baselines in
`frontend/e2e/app/visual.spec.ts-snapshots/` (desktop,
tablet and mobile; regenerate with `--update-snapshots`, or delete the PNGs and
use `--update-snapshots=missing` to force a full rewrite below the 1% pixel
tolerance). The only skipped visual cases are project-specific by layout:
the open-data external-links baseline is desktop/tablet only (mobile is covered
by operators and dialogs), and the bottom-nav More sheet baseline is mobile/
tablet only (desktop has no More sheet). The popover geometry tests each run
in their own viewport project (390x844/390x640 mobile, 768x1024 tablet, and
1024x768 desktop). Visual baselines require animations disabled, which the
test helper handles. The fixture suite needs no Rust API, database, or network.

#### Real-backend flows (`make frontend-e2e`)

`make frontend-e2e` runs `frontend/e2e/smoke.spec.ts`,
`frontend/e2e/live.spec.ts`, and `frontend/e2e/watchdogs.spec.ts` with
Playwright against the real API and a production preview build. It invokes
`PW_REAL_BACKEND=1 npx playwright test --project=real-chromium` (or simply
`PW_REAL_BACKEND=1 npx playwright test`, which selects only the real-backend
project); the fixture app projects stay available for `npx playwright test`. The target:

1. applies migrations and builds `api-server`, then starts it on
   `127.0.0.1:8080` (or reuses a healthy API already listening there);
2. seeds a throwaway `frontend-e2e-admin`, a Warsaw `Smoke Station` with a
   145.500 MHz TX channel at 20 dBW ERP, plus one live BrandMeister repeater
   (`SP5E2E`), one active sonde with a position, and one WebSDR receiver; it
   also seeds an `E2E Watchdog` owned by that admin with a test Discord webhook
   and one queued `TEST` alert;
3. writes the admin credentials to `.secrets/admin-initial.txt` (gitignored,
   restored or removed on exit);
4. builds the frontend and starts `vite preview` on port 4173;
5. logs in, waits for a station MVT tile to return `200`, searches for and
   opens the station, runs a scan from its location, and downloads the CHIRP
   CSV; then opens the Live tab, asserts the seeded repeater/sonde/WebSDR rows,
   waits for a live repeater MVT tile to return `200`, and toggles a live map
   layer; finally opens `/watchdogs`, asserts the seeded watchdog and queued
   alert, and checks that an empty target is rejected in the create dialog;
6. removes the scratch station, live rows, watchdog, queued alert, and admin,
   and stops any API it started.

Prerequisites:

- a `.env` with reachable `DATABASE_URL` and `REDIS_URL` values (see
  [Quickstart](#quickstart)); `make up` starts the local stack;
- Node.js 24 with npm;
- outbound HTTPS access to `tiles.openfreemap.org` for the MapLibre style and
  basemap;
- Playwright's Chromium: `cd frontend && npx playwright install chromium`
  (CI runners with apt access can use `npx playwright install --with-deps
  chromium`);
- `sqlx-cli` 0.9.0, `ss` from `iproute2`, and either `psql` or Docker for the
  seed SQL;
- ports 8080 and 4173 available. A healthy API on 8080 is reused, but any
  other process on that port fails the target with an explicit message.

```bash
cd frontend && npx playwright install chromium
cd .. && make frontend-e2e
```

`make frontend-e2e` always seeds and uses its throwaway admin. When running
Playwright directly, `ADMIN_USERNAME` and `ADMIN_PASSWORD` in the environment
override the generated credentials. The test fails, rather than skips, when
credentials, the API, or the seed data are missing. `.secrets/` is ignored by
Git and must never be committed.

### Architecture

- `src/app/router.tsx` defines the lazy-loaded route tree; `src/App.tsx` mounts
  the router provider and `src/features/` holds the feature pages and views.
- `src/features/` holds the map, station, scanner, line-of-sight, export, and
  propagation views. `src/components/ui/` contains the shadcn/ui primitives.
- The authenticated `/` **Pulpit** (`src/features/dashboard/`) is the start
  page and no longer redirects to `/map`. It composes existing read-only APIs —
  `/api/v1/analytics/coverage`, `/api/v1/propagation/summary`,
  `/api/v1/watchdogs/events?limit=5`, and `/api/v1/live/summary` — into a hero
  with “Otwórz mapę” plus shortcuts (BTS, scanner, LOS, propagation, watchdogs,
  open data, tools), KPI cards (active stations, channels, operators,
  fresh/stale sources), live-feed counts, a propagation card (Kp, solar wind,
  space-weather alerts), recent watchdog alerts, and a source-freshness table.
  Every data widget has its own loading, error-with-retry, and empty state, and
  admins also get shortcuts to `/admin/data-status` and `/admin/workers`.
- The global search palette (`src/features/search/`) opens with Ctrl+K / Cmd+K
  or the “Szukaj” header/bottom-nav button in both shells. It queries the
  authenticated `GET /api/v1/search?q=&limit=5` endpoint after a 200 ms debounce
  for two or more characters, renders static pages and the matching Open Data
  sections (plus existing admin routes for admins only, plus the `/tools` and
  `/about` routes), and maps every result to a deep link (station → map
  selection with the stations layer, BTS → `/bts?site=…`, operators/equipment/
  DAB/DVB/amateur → their Open Data section `?q=` search). Results are grouped
  as “Strony”, “Stacje”, “BTS”, “Operatorzy”, “Urządzenia”, “Radiofonia”, and
  “Sieci amatorskie”, with a keyboard-driven combobox/listbox (`aria-activedescendant`,
  arrows/Home/End/Enter, Escape and Polish “Zamknij”), inline loading/error with
  “Ponów”, an empty state, and up to five recent text queries in `localStorage`
  under `rf-search-recent`. Backend search normalizes Polish diacritics and
  case with `rf_unaccent(lower(...))` on both sides (so `lodz` finds `Łódź`),
  escapes literal `%`/`_`/`\`, and ranks prefix matches before substring
  matches, then `similarity(...)` descending and name/identifier ascending.
  Migration `0056_search_indexes.sql` backs the six search groups with
  trigram GIN expression indexes; run `./scripts/bench-search.sh` against a
  local migrated database for approximate per-expression plans and timings
  (it is not the full endpoint SQL).
- The `/tools` page (`src/features/tools/`) is a purely client-side RF toolbox:
  Maidenhead locator conversion (lat/lon ↔ locator, 4/6/8 precision, map link),
  decimal ↔ DMS coordinate conversion with copy, a free-space link-budget
  calculator (ERP dBW or EIRP dBm, FSPL, received power, audibility badge with
  the same formulas and 6 dB marginal margin as `backend/crates/rf-engine`), and
  distance/azimuth between two coordinates or locators. No tool calls the API.
  The map **Pomiar** tool measures distance/azimuth or a radius circle with
  ephemeral GeoJSON overlays (`measure-line`, `measure-circle`,
  `measure-points`), clears on tool/panel/Escape, can hand a measured radius to
  the scanner, and links to a prefilled `/watchdogs?new=1&lat=&lon=&radius_m=`
  dialog; the URL prefill is validated (lat ±90, lon ±180, radius 100–500000 m)
  and removed with `replace` on close while other query parameters survive.
- The station detail panel enriches a selected station with a channel spectrum
  overview, coordinates plus Maidenhead locator, and a copyable permalink
  (`/map?station=…&layers=stations`, including `as_of` when viewing a snapshot).
  A comparison panel opens from the map for up to three ephemerally selected
  stations side by side (status, operator, permit, location, channels, and
  frequencies), and never mixes historical and current snapshots.
- **Eksporty w UI i raporty do druku.** The station list and station detail
  expose an **Eksportuj** menu (`src/features/export/`) for UKE stations in
  GeoJSON, CSV, KML, and GPX. The menu forwards the current filters (`q`,
  `status`, `kind`, `source_type`, `as_of`, and the map bbox, falling back to
  `POLAND_BOUNDS` for a nationwide export) and sets the format-specific
  `Accept` header. The station-detail panel exports by `q` = station name or
  callsign because the export API has no station-id filter. The Live repeater
  list offers the same menu for repeaters with `q`, `source_type`, `status`,
  and map bbox (never `as_of`, since live data is current-only). Downloads
  reuse the blob/anchor mechanism and show Polish success/error toasts. BTS has
  no file-export menu or endpoint under the export policy.

  Printable reports live outside the app shells under `RequireAuth`.
  `/stations/:id/print` (optional `?as_of=` historical snapshot) shows station
  data, the channels table, current-only **W pobliżu** with a historical note,
  sources without `raw`, attribution/licenses, and the footer “Wygenerowano w
  RF Platform — dane referencyjne”. `/bts/:siteKey/print` shows canonical BTS
  data, UKE permits, OpenCelliD observations with the estimated-position
  caveat, exact UKE CC BY 4.0 and OpenCelliD CC BY-SA 4.0 attribution, and the
  footer “Brak eksportu plikowego BTS — raport do użytku wewnętrznego”. Both
  pages have **Drukuj** controls (with a Polish “Wróć” fallback when opened
  directly) hidden in `@media print`, which also sets `print-color-adjust` and
  keeps tables readable without clipping. See the
  [data export policy](docs/runbooks/data-export-policy.md) and the
  `export/stations` / `export/repeaters` endpoints below.

  The authenticated `/export` page (**Zrzut danych**) is lazy-loaded in the app
  shell, appears in the **Dane** navigation group and **Menu użytkownika**,
  and loads `GET /api/v1/export/manifest`. It renders a manifest-driven form:
  a resource select (unavailable resources are disabled with their reason,
  including BTS), a format select bounded to the resource formats, dynamic
  Polish-labelled filter inputs (text/number/date/enum/bbox with client
  validation), a `limit` input (1–5000, default `default_rows`), and the
  **Pobierz zrzut** action. The action calls
  `apiDownload('/api/v1/export/dataset', …)` with format `Accept` headers,
  maps errors to Polish toasts (including `export_unavailable`), and saves the
  result with `saveBlob`. The page shows the resource description, full
  licence/attribution, the limit hint „Maksymalnie 5000 wierszy — zawęź
  filtry, jeśli wynik jest większy”, the RODO note, and a working link to the
  in-app policy route `/export/policy` (**Polityka eksportu danych**,
  lazy-loaded in the app shell). That route renders the policy summary
  (scope/limits, source gates, `analytics/coverage` ungated parity note,
  BTS-D08 hold, PZK authenticated private/non-commercial exception, RODO/no
  `raw`) mirroring the runbook `docs/runbooks/data-export-policy.md` as the
  source of truth. URL state (`resource`, `format`, `limit`, simple filters)
  is canonicalized by `src/features/export/exportSearch.ts`. The static search
  palette includes `/export` as „Zrzut danych”.
- The `/about` page (`src/features/about/`) has four tabs whose active section
  is stored in the URL (`?sekcja=zrodla`, `?sekcja=metodologia`,
  `?sekcja=rodo`; the default is the overview): **O platformie** (purpose,
  privacy, architecture, shortcuts to `/map`, `/bts`, and `/tools`),
  **Źródła i licencje** (catalog from `GET /api/v1/data-sources` grouped by
  category with name and key, licence, full attribution, a safe http/https
  terms link only after `safeExternalUrl`, status „Aktywne” / „Wyłączone” /
  „Oczekuje na zgodę”, freshness and last success, the banners “Dane
  referencyjne — nie do nawigacji” for maritime and aviation layers, and an
  attribution annex linking to `/open-data/external`), **Metodologia**
  (`as_of` snapshots rather than live data, estimated OpenCelliD positions,
  BTS as a derivative of UKE + OpenCelliD, SGP4 satellite predictions rather
  than ephemerides, geometric LOS without terrain, audibility thresholds), and
  **RODO i prywatność** (data minimisation, no names/addresses from club
  records, mesh/amateur opt-outs, no raw community submissions, account data
  used only for authentication, `rf_session`/`rf_csrf` cookies, no external
  analytics, the local reference-data cache scope with no personal data and
  logout/manual clearing in „Dane lokalne”, and cache export to
  `rf-cache-YYYYMMDD.json`). The sources tab uses `QueryState` with loading,
  error/retry, and empty states. The catalog endpoint is available to every authenticated
  user, not only admins; pending and disabled sources stay listed with their
  status and never expose data.
- The `/propagation` page (`src/features/propagation/`) renders the NOAA SWPC
  now-cast: Kp estimated and 3-hour, R/S/G scales, solar wind/IMF, X-ray,
  ≥10 MeV proton, D-RAP Poland HAF, F10.7/solar cycle, and latest alerts. Every
  card carries `as_of` and a stale badge, and the page links to the default-off
  D-RAP map overlay. D-RAP values are HAF for 1 dB vertical absorption in MHz,
  not absorption decibels.
- The `/open-data` **Jakość powietrza** tab lists current GIOŚ stations with
  search, a numeric AQI filter, overall AQI/category, a stale badge, and the
  exact GIOŚ attribution. The default-off `air_quality` map layer shows the same
  current stations and opens a popup with overall AQI, pollutant sub-indices,
  source time, and the same attribution. Both are current-only and never render
  historical `as_of` data.
- The `/open-data` **Satelity** tab lists the CelesTrak/SatNOGS catalog with
  search by name/NORAD, category/status/frequency filters, and 50-row paging.
  Rows and „Szczegóły” open a right-hand detail drawer through the `?sat=`
  URL parameter (preserving list filters; closing clears `sat` and malformed
  ids are dropped with the canonical URL). The drawer shows metadata with
  Polish category/status labels, operator, countries, launch/decay dates, TLE
  epoch with a >7-day age warning, provenance, a safe external website link
  only after `safeExternalUrl`, and active transponders (mode, uplink/downlink
  MHz, status, licence/attribution, and `unconfirmed`/`frequency_violation`
  badges; never raw fields or TLE lines). The „Przeloty” panel defaults to
  Warszawa (52.2297, 21.0122), 24 hours, and 10° minimum elevation, supports
  “Użyj mojej lokalizacji” with permission/error handling, validates
  observer/window ranges in Polish before querying, and renders SGP4 passes in
  local `pl-PL` time with maximum elevation, AOS/LOS azimuths, and duration.
  It shows „Brak przelotów w wybranym oknie” for an empty window, a dedicated
  Polish message for `422 satellite_has_no_tle`, retry for transient errors,
  **Eksportuj .ics** (downloads the current observer window via `apiDownload`
  with `Accept: text/calendar`), **Przypomnij o przelotach** (opens the
  watchdog dialog prefilled with the satellite and current observer), and the
  caveat that positions and passes are SGP4 predictions from TLE, not
  ephemerides.
- The `/open-data` **Radiofonia DAB+** and **Telewizja DVB-T** tabs list current
  UKE permit sites with search, voivodeship/network/scope filters, a stale
  badge, and the exact UKE attribution. The default-off `broadcast_sites` and
  `broadcast_dvb_sites` map layers show the same current sites and open a
  popup with network/block/ERP plus, for DVB, frequency, system, bandwidth,
  polarization, and permit validity. DVB never renders the stored 5G Broadcast
  experiment; both views are current-only.
- The `/open-data` **Sieci amatorskie** tab lists BrandMeister talkgroups,
  PZK/AllStarLink nodes, and M17 reflectors with a segmented control,
  network/mode/status/country filters, 50-row pagination, and the exact
  per-source attribution. The default-off `amateur_nodes` map layer shows only
  PZK repeaters and opens a popup with callsign, modes, TX/RX, signed offset,
  status, location, update time, and PZK attribution. DVRef is listed as
  pending/disabled and never renders data.
- The `/open-data` **Morze** tab groups current-only maritime data into
  **Strefy i porty**, **Bezpieczeństwo**, **Infrastruktura**, **Dno morskie**,
  and **Aktywność człowieka**, with search/type/status filters, bbox pagination
  above 200 rows, and a source/licence/attribution block per section. SIPAM
  rows are labelled official; EMODnet Human Activities rows are supplementary.
  The map group **Morze** has six default-off sub-layers (`maritime_zones`,
  `maritime_ports`, `maritime_features`, `bathymetry`, `seabed_habitats`, and
  `human_activities`), keeps SIPAM and EMODNET_HA features in separate sources,
  and shows the bathymetry warning **nie do nawigacji** in the popup, legend,
  and attribution. EFIS/GFW are shown only as pending notes and never render
  data.
- The `/open-data` **Infrastruktura sieci** tab lists current RIPE Atlas Poland
  probes with status (`connected` by default) and search filters, 50-row
  pagination, the exact `RIPE Atlas, RIPE NCC` attribution, a terms link, and
  the research/non-commercial notice. Every row is labelled **Lokalizacja
  przybliżona**; a probe without coordinates stays in the table with its
  country only and is never given a fabricated point. The default-off **RIPE Atlas
  probes** layer in the map group **Infrastruktura sieci** colours probes by
  status, opens the enriched popup with the approximate-location note, and is
  hidden in historical mode. PeeringDB and the wider Europe network data are
  available in the lazy **`/network`** page (see
  [Warstwa sieciowa Europy — Wave 6](#warstwa-sieciowa-europy-wave-6)),
  not in C13a.
- The `/network` page (**Sieć i miasta**) has URL-owned tabs **Miasta**,
  **Obiekty**, **IXP**, **Trasy**, **Punkty lądowania**, **Łączność**,
  **Przepustowość**, **Analityka**, **ASN i routing**, **Awarie i ruch**,
  **Pokrycie**, **Źródła**, **Historia i trendy**, and **Ścieżki i odporność**
  (see the Wave 7 section below) with filters (country,
  search, operator, facility type/status, traffic class), 50-row
  pagination, city detail sheet (`?city=`), comparison of up to three cities
  (`?compare=`), and map links to `/map?lat=…&lon=…&z=10&layers=network-cities,network-facilities`.
  Every list/detail/compare/legend/popup shows the source attribution and the
  exact note **Deklarowana pojemność portów IXP (PeeringDB, samodzielnie
  zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone**.
  Pending/disabled sources show „Oczekuje na zgodę”/„Brak danych” and never
  render rows; `consent_reference`/`consent_date` are never exposed. The
  network UI bundle does not import MapLibre (MapLibre stays in `/map`).
- The map has four current-only, default-off network MVT layers from
  `GET /api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt`: `network_cities` and
  `network_ixps` (min zoom 4), `network_city_boundaries` and
  `network_facilities` (min zoom 5), gated on enabled/approved sources and
  hidden in historical `as_of` mode. Legends/popups carry the exact
  attributions: GeoNames CC BY 4.0, GHSL UCDB CC BY 4.0, OSM ODbL,
  Eurostat/GISCO **© EuroGeographics for the administrative boundaries**
  (non-commercial), PeeringDB AUP (research/non-commercial, no bulk pass-on),
  and Wikidata CC0. `location_precision='CITY'` is labelled **Miasto** (city
  point, not exact facility address); no raw/contact fields are rendered.
- The `/bts` page is the single cellular-site list: the canonical BTS layer
  with UKE/OpenCelliD provenance, filters, search, detail, the **estimated
  position** caveat, and the exact CC BY-SA 4.0 attribution. The raw
  **Stacje bazowe (OpenCelliD)** map layer stays default off and renders only
  at zoom 10 or higher; it colours points by radio and opens a popup with
  radio/MCC/MNC/LAC/CID, `range_m`, `samples`, the estimated-position caveat,
  the external OpenCelliD link, and the same attribution. `/open-data` no
  longer exposes a standalone OpenCelliD tab and links to `/bts` instead.
  The `/bts` list renders as mobile cards below the container breakpoint
  (site key, operator, status/match/source badges, confidence, location and
  keyboard-accessible **Pokaż na mapie** / **Szczegóły** actions without nested
  interactive controls). On the map, the default-off **BTS — klastry (zoom <
  10)** and **BTS — zagęszczenie (heatmapa)** layers complement the unified
  layer: clusters aggregate dense sites at zooms 5–9 with a count popup and
  **Przybliż** action, while the heatmap visualizes density on the `bts_sites`
  source; both are current-only and hidden in historical mode.
  Admins get a read-only quality dashboard at `/admin/bts/quality` with the
  unmatched/ambiguous ratios, confidence and location-delta buckets, freshness,
  and the recent matcher runs; it serves aggregates only and never raw fields.
- The `/changes` page (`src/features/changes/`, menu item **Zmiany** under
  **Dane**) has two URL-owned tabs: **Stacje** (`?tab=stations`, default) and
  **BTS** (`?tab=bts`). The station tab calls
  `GET /api/v1/stations/diff` with two date inputs defaulting to today and 30
  days earlier, validates `YYYY-MM-DD` and `from <= to` with a Polish message
  before querying, shows totals cards (Dodane, Usunięte, Zmienione, Bez
  zmian), and renders a paginated table/mobile cards (change badge, changed
  fields, status transition, TERYT/operator). Its „Pokaż na mapie” link targets
  `mapHref({ station, asOf: to, layers: ['stations'] })`, using `from` as
  `as_of` for REMOVED stations; the empty state is „Brak różnic między
  wybranymi datami”. The BTS tab calls `GET /api/v1/bts/events` with an
  allowlisted event-type select and a debounced (250 ms) `site_key` input that
  validates the documented `uke:`/`cell:` shape client-side while accepting an
  empty value, renders date, type badge, site link to `/bts?site=…`, operator,
  match state, and confidence, and paginates with empty/error/retry states.
  Both tabs canonicalize `tab`, `from`, `to`, `page`, `eventType`, and
  `siteKey` in the URL (invalid/unknown parameters are replaced) and keep
  previous data while the next page loads. The static search palette includes
  `/changes` as „Zmiany”.
- The authenticated `/analytics` page (**Pokrycie**) shows current UKE coverage
  with URL-canonicalized optional filters `band` (`HF`–`EHF`), `region` (16
  TERYT voivodeships, a 4-digit county TERYT code, or `none` for
  “Nieprzypisane”), `operator` (top 20 names or `none`) and `source`, plus the
  view state `regionLevel` (`1` voivodeships default, `2` counties; invalid
  values are dropped and normalized back to level 1), a “Pokazano dane dla
  wybranych filtrów” banner with a result counter, and a “Wyczyść filtry”
  action. Aggregates cover active stations/channels per source, band, top
  operator, and the static TERYT voivodeship map plus “Nieprzypisane”, with
  quality gaps and global enabled/approved worker freshness; invalid/blank
  parameters are dropped and replaced in the URL. The API is
  `GET /api/v1/analytics/coverage` (filtering restricts stations for
  `source`/`region`/`operator` and requires at least one active channel in
  `band`, with `as_of` rejected); `region` matches `left(teryt_code, 2)` for
  2 digits and `left(teryt_code, 4)` for 4 digits in both `/coverage` and
  `/coverage/regions`. Historical `as_of` snapshots and external layers are out
  of scope. A “Trendy” section renders a dependency-free accessible SVG line
  chart with a 6/12/24-month selector, “Stacje”/“Kanały” legend, and the same
  points in a table from
  `GET /api/v1/analytics/coverage/trends?months=12` (newest snapshot date per
  month from the state-history mirrors, ascending, max 24 months). The page
  uses CSS bars/tables/own SVG (no chart library); the empty state is based on
  zero active stations. A “Choroplet województw”/“Choroplet powiatów” section
  renders an inline SVG (no MapLibre) from
  `GET /api/v1/analytics/coverage/regions?level=1|2` (protected, read-only,
  same optional `band`/`region`/`operator`/`source` filters and `as_of`
  rejection as `/coverage`; invalid `level` is `400`). It joins filtered
  coverage stats to level-1 `admin_boundaries` with `left(teryt_code, 2)`
  (`ST_SimplifyPreserveTopology(geom, 0.02)`, 5 decimals, at most 16 features)
  or level-2 county boundaries with `left(teryt_code, 4)` (`0.03`
  simplification, 5 decimals, sorted by TERYT and capped at 400 features, so
  all ~380 Polish counties fit while the response stays bounded), and returns
  `features: []` with the matching `level` field when no boundaries exist. It
  has a „Stacje”/„Kanały” metric selector (default „Stacje”), a
  „Województwa”/„Powiaty” level toggle (default „Województwa”, URL
  `regionLevel=2`), a five-class theme-aware legend with contrast-tested
  `chartPalette` tokens, `<title>` tooltips, and a keyboard-accessible
  region/county button list; clicking a path or list button sets the canonical
  `region` URL filter (`14` for voivodeships, `1465` for counties) and
  „Wyczyść wybór regionu” removes only that filter while preserving the level
  and other filters. Missing boundaries show „Brak granic administracyjnych w
  bazie — pokazano tabelę regionów” (counties: „Brak granic powiatów w bazie —
  pokazano tabelę regionów”) while the static regions table stays visible. The
  `/analytics` visual baseline is refreshed when this layout changes.
- The `/analytics` page also renders the **BTS (warstwa pochodna)** section
  from `GET /api/v1/analytics/bts` (protected, read-only, current-only,
  `as_of` rejected). The snapshot aggregates only the derived
  `bts_sites`/`bts_site_members` tables: totals (sites, matched, UKE-only,
  OpenCelliD-only, ambiguous, UKE permits, OpenCelliD cells), top 20 operators
  (with the same UKE operator label as `/api/v1/bts`), match states, member
  sources, location precisions, and the `BTS_MATCH` freshness row (from
  `source_freshness`/`source_catalog`). `BTS_MATCH` gates the endpoint: when
  `BTS_MATCH` is disabled, pending, or rejected, the endpoint returns HTTP 200
  with `gated: true`, zero totals, empty lists, and `freshness: null`; the UI
  shows an explicit disabled-source empty state instead of an error. While the
  `OPENCELLID` source is gated (disabled, pending, or rejected), OpenCelliD
  members/cells are excluded from the aggregates — cell-only sites disappear,
  OpenCelliD cell/member counts drop to zero, and matched sites degrade to
  UKE-only — but the UKE snapshot remains available with `gated: false`. When
  populated it shows seven KPI cards, tables for operators/match
  states/sources/precision, loading/error/retry states, a link to `/bts`, and
  full attribution: UKE
  CC BY 4.0 + OpenCelliD CC BY-SA 4.0 (including the exact OpenCelliD notice)
  with a “warstwa pochodna — szacowane pozycje” note. No raw rows or payloads
  are exposed.
- The station detail drawer shows **W pobliżu** for current data: a 5 km
  (bounded 100 m–50 km) cross-reference to OpenCelliD, UKE DAB+/DVB-T, PZK,
  OurAirports, OSM, SIPAM, and EMODnet Human Activities points. Each group is
  source-gated, lifecycle-filtered, and capped to 100 items total;
  OpenCelliD rows keep the estimated-position caveat, and the panel never
  fetches for a historical snapshot. The API is
  `GET /api/v1/stations/{id}/nearby`; see
  [`docs/phase-d-closure.md`](docs/phase-d-closure.md).
- The map is MapLibre GL with theme-specific OpenFreeMap styles from
  `VITE_MAP_STYLE_LIGHT_URL` (default `positron`) and
  `VITE_MAP_STYLE_DARK_URL` (default `dark`). The style, glyph, sprite, and tile
  requests go to `tiles.openfreemap.org`; MapLibre workers are created from
  blob URLs. The map is created with `preserveDrawingBuffer: true` so the „Zapisz
  mapę jako PNG” action can capture the rendered WebGL frame; the tradeoff is a
  small GPU-memory/compositing cost in exchange for reliable snapshots. Offline
  tile caching is gated off by OpenFreeMap's ToS — see
  [`docs/runbooks/offline-map-pack.md`](docs/runbooks/offline-map-pack.md).
- **Mapa 2.0 helpers:** the default-off `maidenhead-grid` toggle (**Siatka Maidenhead**, group **Wyświetlanie**, URL layer key `maidenhead-grid`) adds a
  client-side GeoJSON overlay (`maidenhead-grid` source +
  `maidenhead-grid-lines`/`maidenhead-grid-labels` layers) computed from the
  current viewport and zoom: 2-character fields at zoom 5, 4-character squares
  from zoom 6 and 6-character subsquares from zoom 9, capped at 400 cells and
  empty below zoom 5 or for oversized areas. Labels use the Wave 1
  `latLonToMaidenhead` conversion, colours come from light/dark map palette
  tokens, the layers are non-clickable/pointer-passive, and the data-independent
  grid also works in historical `as_of` mode. `src/lib/geo.ts` provides
  `metersPerPixel` and `scaleBarForZoom` (Web Mercator, 512px tiles) for
  snapshot scale bars. `src/features/linkouts/contextLinks.ts` builds HTTPS
  context links (GPSJam with `lat`/`lon`/`z`, OpenStreetMap, SOTLAS/SOTA, POTA,
  IOTA, HamQTH, QRZ, OpenAIP, IMGW) validated through `safeExternalUrl`; the
  „Linki zewnętrzne” section renders them with `target="_blank"
  rel="noopener noreferrer"` and `(otwiera nową kartę)` labels in station
  details, map feature details/popups (when the feature has a point) and the
  measure panel, and hides without valid coordinates. The „Zapisz mapę jako
  PNG” button in the map shell captures the rendered canvas with a
  semi-transparent footer containing active-layer attributions from
  `activeMapAttributions` together with the always-present OpenFreeMap /
  OpenStreetMap basemap attribution (`© autorzy OpenStreetMap (ODbL) ·
  OpenFreeMap.`) even when no data layer is active, a local ISO timestamp,
  scale bar and north arrow
  (optional title), downloads `rf-map-YYYYMMDD-HHMM.png`, and reports
  loading/error toasts. Fixture e2e covers the Maidenhead toggle, a popup with
  context links (fixture network-site point), and a non-empty PNG download with
  axe/overflow checks.
- Map state is URL-owned for durable fields (`as_of`, selection, panel, camera,
  and active layers); `src/routes/MapPage.tsx` mirrors the URL into the
  route-scoped `MapUiProvider` (`src/features/map/MapUiProvider.tsx`), which
  also holds ephemeral map-session state and resets on unmount/logout. Server
  state uses TanStack Query; the frontend has no direct Zustand dependency
  (Zustand remains only as a transitive dependency of MapLibre GL).
- The floating map time-travel pill drives URL-owned `as_of` snapshots and
  playback: date input, bounded slider, previous/next-day buttons, step sizes
  of 1, 7 (default), and 30 days, and Odtwórz/Zatrzymaj controls with
  `aria-pressed` Polish labels. Playback advances every 800 ms from the last
  emitted date without crossing today; on reaching today it stops and emits
  `as_of = null` („Teraz”). Playback pauses on Zatrzymaj, Teraz, manual date
  changes and any external `as_of` change (deep link or back/forward), always
  replaces the current history entry, and only changes the `as_of` query
  parameter. Playback never starts automatically; with
  `prefers-reduced-motion: reduce` explicit Odtwórz/Zatrzymaj playback stays
  available (it changes dates in discrete jumps without animation and disables
  the control's CSS transitions). The live date chip and badge show „Teraz”;
  historical labels use `dd.MM.yyyy`.
- Auth uses the API's `rf_session` and `rf_csrf` cookies. State-changing
  requests echo the CSRF cookie in the `x-csrf-token` header.
- `vite.config.ts` splits MapLibre and the React vendor code into separate
  chunks and enables the build manifest used by the size check.
- `@maplibre/maplibre-gl-style-spec` (26.11.0) is declared directly as a dev
  dependency at the version compatible with `maplibre-gl@6.20.0`. When MapLibre
  is upgraded, update the style-spec dev dependency in lockstep and re-run
  `npm run typecheck` and `npm run build`; this is a manual lockstep, not an
  automated check (Task 2.7).

### Performance budgets

`make frontend-size` fails the build when a gzip budget is exceeded:

| Chunk | Budget |
| --- | --- |
| Entry JS (static imports) | 220 KB |
| Map chunk + worker JS | 700 KB |
| CSS | 90 KB |
| Fonts (latin + latin-ext WOFF2) | 60 KB |
| Total JS + worker | 1600 KB |

The total includes every route chunk and counts the MapLibre worker once. On
2026-12-18 the budgets were explicitly raised from 180/500/60/60/1100 KB to
220/700/90/60/1600 KB (entry +40 KB, map +200 KB, CSS +30 KB, total +500 KB)
for the Wave 6 `/network` page, Wave 7 `/network` tabs (`Trasy`, `Punkty
lądowania`, `Łączność`, `Przepustowość`, `ASN i routing`, `Awarie i ruch`,
`Pokrycie`, `Historia i trendy`, `Ścieżki i odporność`) and lazy
`/admin/network`, new map layers (`network-cities`,
`network-city-boundaries`, `network-facilities`, `network-ixps`,
`fiber-routes`, `submarine-cables`, `submarine-landings`,
`network-performance`, `network-coverage`, `network-asn-presence`,
`network-outage-events`, `path-highlight`), and dependency-free charts/SVG
(the chart and sparkline components load no chart library). The measured
baseline at that time was 179.6 KB entry, 452.3 KB map chunk + worker,
27.3 KB CSS, 57.7 KB fonts, and 1027.5 KB total (after Wave 7 measured
~181.8/452.3/27.5/57.7/1104.9 KB), so the raise is headroom for the planned
features rather than catching existing debt. Fonts stay at 60 KB until a new
subset is justified by a separate PR with measurements. No new heavy
map/chart/UI dependency may be added, MapLibre must stay in the lazy `/map`
chunk, and these budgets do not replace the Lighthouse, axe, or overflow
gates.

Lighthouse CI audits fixture `/login`, `/map`, `/bts`, `/network`, and
`/admin/network` (admin fixture cookie via `scripts/fixtures/lhci-auth.cjs`)
on desktop and mobile with three runs per URL and median assertions.
Accessibility (and the listed accessibility audits) must score 1, with
performance floors of 0.8 on desktop and 0.65 on mobile.

### Deployment

`frontend/Dockerfile` is a two-stage build: Node 24 runs `npm ci` and
`npm run build`, then the static bundle is copied into `nginx:alpine`. At
container start, `docker-entrypoint.sh` renders `nginx.conf.template` with
`envsubst`, substituting `API_UPSTREAM` (default `http://api:8080`), and starts
Nginx.

The runtime image:

- serves the SPA with history fallback and marks `index.html`, `/sw.js`, and
  `/manifest.webmanifest` no-cache (the service worker is `no-store`);
- caches hashed `/assets/*` files for one year as immutable;
- gzips text responses (gzip only) and sets a CSP that allows MapLibre blob
  workers, the same-origin manifest, and OpenFreeMap tiles, with
  `frame-ancestors 'none'`;
- sends `Strict-Transport-Security: max-age=31536000; includeSubDomains` when
  the request arrived over HTTPS (`X-Forwarded-Proto: https`) and omits it for
  plain HTTP;
- proxies `/api/`, `/health`, and `/ready` to `API_UPSTREAM`;
- proxies `/api/v1/events/stream` with `proxy_buffering off`, `proxy_cache off`,
  and one-hour read/send timeouts so SSE alerts stream immediately without
  buffering; the API sends `X-Accel-Buffering: no` and leaves
  `text/event-stream` uncompressed;
- masks the public Atom feed token in the Nginx access log with a custom
  `rf_main` format, logging `/api/v1/feeds/watchdogs/<redacted>.atom` instead
  of the raw request line and omitting `Referer`; the feed location disables
  Nginx error logging so proxy failures cannot echo the token to stderr (the
  Coolify/Traefik proxy access logs are outside this mask; see
  [`deploy/coolify.md`](deploy/coolify.md#4-api)).

Brotli is not enabled. The deployed `nginx:alpine` base is Nginx 1.31.8. An
attempt to pin `nginx:1.30.6-alpine` found that Alpine 3.24.4's image ships
Nginx `1.30.6-r1`, while Alpine's `nginx-mod-http-brotli-1.30.6-r0` requires
exactly `nginx=1.30.6-r0`, so the module cannot be installed at that pin
either. Gzip remains the supported compression; brotli is an accepted risk to
revisit when Alpine publishes a module for a usable base image.

If you point `VITE_MAP_STYLE_LIGHT_URL` or `VITE_MAP_STYLE_DARK_URL` at a
different map host, add that host to the `connect-src`, `img-src`, and
`style-src` directives in `frontend/nginx.conf.template`; otherwise the browser
blocks the style and tiles.

Build and syntax-check the image locally:

```bash
docker build -t rf-frontend frontend
docker run --rm -e API_UPSTREAM=http://api:8080 rf-frontend nginx -t
```

Production runs the same image in Coolify with `API_UPSTREAM` pointing at the
API service. Attach the public domain to the frontend and keep the API
internal so cookies and CSRF stay on one origin; see
[`deploy/coolify.md`](deploy/coolify.md).

## Environment variables

Copy `.env.example` to `.env` and adjust values. Secrets in `.env.example` are
throwaway local development values and must never be reused in production.
The frontend reads `frontend/.env` (see `frontend/.env.example`) for
`VITE_MAP_STYLE_LIGHT_URL` and `VITE_MAP_STYLE_DARK_URL` at build time.

| Key | Purpose |
| --- | --- |
| `DATABASE_URL` | PostgreSQL connection string used by the API, `sqlx`, and scripts. In production each service uses its own role URL. |
| `OWNER_DATABASE_URL` | Owner/migration connection string; used by migrations, `scripts/bootstrap-db-roles.sh`, `scripts/check-db-roles.sh`, and `scripts/check-source-catalog.sh` (preferred over `DATABASE_URL`). |
| `RF_API_DATABASE_URL` | `rf_api` connection string used by `scripts/role-smoke.sh`. |
| `RF_MAINT_DATABASE_URL` | `rf_maint` connection string for `api-server admin backfill-state`. |
| `RF_WORKER_DATABASE_URL` | `rf_worker` connection string for local legacy `worker-runtime` commands. |
| `RF_NETWORK_WORKER_DATABASE_URL` | `rf_network_worker` connection string for local Wave 6/7 network worker commands. |
| `BACKUP_DATABASE_URL` | `rf_backup` connection string for both automated backup jobs (`/etc/rf/backup-postgis.env` and `/etc/rf/backup-seaweedfs.env`) and their append-only `backup_runs` status inserts; the scripts refuse any other role for the dump. |
| `BACKUP_S3_ENDPOINT` | S3-compatible endpoint for PostGIS and SeaweedFS backups (separate bucket/prefix from `rf-raw`). |
| `BACKUP_S3_REGION` | S3 region for backups; falls back to `AWS_DEFAULT_REGION`. |
| `BACKUP_S3_BUCKET` | Off-host bucket for backups, for example `rf-backups`. |
| `BACKUP_S3_PREFIX` | Object prefix; `postgis` for the database job, `seaweedfs` for the volume job. |
| `BACKUP_LOCAL_DIR` | Optional local directory instead of S3; used by the smoke and CI. Unset in production. |
| `BACKUP_LOCK_WAIT_TIMEOUT` | How long `pg_dump` waits for table locks, default `60s`; the job fails instead of stalling indefinitely. |
| `BACKUP_HEALTHCHECK_URL` | Optional healthcheck ping sent after a successful backup; use a **separate URL per backup job** (PostGIS vs SeaweedFS) so an external monitor names the stopped job. |
| `AWS_ACCESS_KEY_ID` | Access key for the off-host backup bucket, read by the AWS CLI; stored in the host scheduler's mode-0600 `/etc/rf/backup-*.env` file, never committed. |
| `AWS_SECRET_ACCESS_KEY` | Secret key for the off-host backup bucket; stored in the host scheduler's mode-0600 `/etc/rf/backup-*.env` file, never committed. |
| `AWS_DEFAULT_REGION` | Fallback region for the AWS CLI when `BACKUP_S3_REGION` is unset. |
| `RESTORE_DATABASE_URL` | Empty scratch database with DDL/owner rights for a restore drill; never a runtime role. |
| `RESTORE_SOURCE` | Local dump path or `s3://` object passed to `restore-postgis.sh`. |
| `RESTORE_CONFIRM` | Must equal `restore`; a safety interlock that prevents accidental overwrites. |
| `RESTORE_CHECK_DIR` | Directory containing `check-schema.sql` and `check-constraints.sql`; defaults to the repository `scripts/` or `/app/scripts` in the image. |
| `RESTORE_ALLOW_NONEMPTY` | Set to `1` only to let `restore-postgis.sh` run `pg_restore --clean` into a database that already has user tables. Leave unset for normal empty-scratch restores. |
| `SEAWEEDFS_DATA_DIR` | SeaweedFS data root for the tar backup, default `/data`. |
| `RF_API_PASSWORD` | Password assigned to `rf_api` by `scripts/bootstrap-db-roles.sh`; never commit a production value. |
| `RF_INGESTOR_PASSWORD` | Password assigned to `rf_ingestor`; never commit a production value. |
| `RF_LIVE_PASSWORD` | Password assigned to `rf_live`; never commit a production value. |
| `RF_WATCHDOG_PASSWORD` | Password assigned to `rf_watchdog`; never commit a production value. |
| `RF_BACKUP_PASSWORD` | Password assigned to `rf_backup`; never commit a production value. |
| `RF_MAINT_PASSWORD` | Password assigned to `rf_maint`; never commit a production value. |
| `RF_BTS_MATCHER_PASSWORD` | Password assigned to `rf_bts_matcher`; never commit a production value. |
| `RF_WORKER_PASSWORD` | Password assigned to `rf_worker` (legacy `worker-runtime` apps); never commit a production value. |
| `RF_NETWORK_WORKER_PASSWORD` | Password assigned to `rf_network_worker` (Wave 6/7 network apps); never commit a production value. |
| `REDIS_URL` | Redis connection string for caching and readiness checks. |
| `S3_ENDPOINT` | S3-compatible endpoint for raw snapshots and manual imports (SeaweedFS in local Compose and Coolify; any compatible provider). Required by the scheduled ingestor, the API manual-import store, and every `worker-runtime` process. |
| `S3_REGION` | S3 region for the ingestor, API manual imports, and `worker-runtime`; SeaweedFS accepts `us-east-1`. |
| `S3_ACCESS_KEY` | S3 access key ID for the scheduled ingestor, API manual imports, and `worker-runtime`. The worker apps share the API's manual-import credentials unless a dedicated worker credential is provisioned. Never grant it to live workers, the watchdog, the migration job, or backup jobs. |
| `S3_SECRET_KEY` | S3 secret access key for the scheduled ingestor, API manual imports, and `worker-runtime`; generate a unique production value. The worker apps share the API's manual-import credentials unless a dedicated worker credential is provisioned. |
| `S3_BUCKET` | Bucket for raw snapshots and manual-import objects (`rf-raw`), used by the ingestor, the API, and `worker-runtime`. |
| `API_BIND` | API listen address, default `0.0.0.0:8080`. |
| `ROLE_SMOKE_BIND` | Optional fixed `host:port` for `scripts/role-smoke.sh`; unset means a dynamic free loopback port, and a pinned address must be free. |
| `RUST_LOG` | `tracing` filter, for example `info` or `debug`. |
| `RF_ENV` | `development` (default) or `production`. Set `RF_ENV=production` in production: the API and live-workers fail startup unless `WEBSDR_ALLOW_PRIVATE=false` (the API also requires `COOKIE_SECURE=true`); the watchdog fails startup unless `PUBLIC_BASE_URL` is a public `https://` origin. An explicitly empty `RF_ENV=` is rejected by the API, live-workers, and watchdog; omit the variable to use `development`. Session/login limits must be in range. |
| `COOKIE_SECURE` | Marks auth cookies `Secure`; `false` locally, `true` behind HTTPS in production. |
| `SESSION_TTL_DAYS` | Session and CSRF cookie lifetime in days, default `30`. |
| `LOGIN_MAX_ATTEMPTS` | Failed login attempts allowed per username/IP in the window, default `5`. |
| `LOGIN_WINDOW_SECS` | Login rate-limit window in seconds, default `900`. |
| `API_REQUEST_LOG_ENABLED` | Enable the API request log middleware, batch writer, and retention pruner, default `true`; `false` disables all three. `ApiConfig::for_test*` starts disabled so tests opt in explicitly. |
| `API_REQUEST_LOG_RETENTION_DAYS` | Request log retention in days, default `30`, clamped to `1`–`365`; the pruner runs every 6 h in batches of 10,000 rows. |
| `API_REQUEST_LOG_QUEUE_CAPACITY` | Bounded queue between middleware and writer, default `1024`, clamped to `64`–`16384`; a full queue drops entries without blocking requests. |
| `METRICS_ENABLED` | Enable the Prometheus `/metrics` endpoint, HTTP metrics middleware, and 60 s gauge updater, default `true`; `false` disables all of them and `/metrics` returns `404`. `ApiConfig::for_test*` starts disabled. |
| `METRICS_BEARER_TOKEN` | Non-empty bearer token required by `GET /metrics` (`Authorization: Bearer <token>`). Unset/empty → `/metrics` returns `404` (no startup failure); invalid/missing header → `401`. Secret, redacted in `Debug`, never logged; set only in Coolify. |
| `VITE_MAP_STYLE_LIGHT_URL` | Build-time light-theme map style URL for the frontend (`frontend/.env`); defaults to the OpenFreeMap positron style. |
| `VITE_MAP_STYLE_DARK_URL` | Build-time dark-theme map style URL for the frontend (`frontend/.env`); defaults to the OpenFreeMap dark style. |
| `VITE_FIXTURE_MODE` | Set to `true` only for fixture/Playwright/Lighthouse frontend builds so the client honors the fixture server's runtime `window.__RF_MAP_STYLE_*_URL__` overrides; leave unset in production and Docker builds. |
| `API_UPSTREAM` | Nginx runtime upstream for `/api`, `/health`, and `/ready` in the frontend image; default `http://api:8080`. |
| `APRS_ENABLED` | Enable the receive-only APRS-IS stream, default `false`; requires `APRS_CALLSIGN`. See the live-worker table below. |
| `LIVE_MESHTASTIC_ENABLED` | Enable the Meshtastic MeshMap.net poller, default `true`. |
| `LIVE_MESHTASTIC_INTERVAL_SECS` | Meshtastic poll interval, default `120` (minimum `60`). |
| `LIVE_MESHTASTIC_MAX_BYTES` | Meshtastic response body cap, default `16777216` (minimum 4 MiB). |
| `LIVE_MESHCORE_ENABLED` | Enable the MeshCore Map poller, default `false`; keep it off until written data-reuse permission is accepted. |
| `LIVE_MESHCORE_INTERVAL_SECS` | MeshCore poll interval, default `900` (minimum `300`; the snapshot is ~13 MiB gzip). |
| `LIVE_MESHCORE_MAX_BYTES` | MeshCore response body cap, default `67108864` (minimum 64 MiB; the JSON snapshot is about 59 MB). |
| `LIVE_MESH_POSITION_RETENTION_DAYS` | Mesh position-history retention, default `30` (minimum `7`). |
| `LIVE_USER_AGENT` | Contactable User-Agent for BrandMeister, FM Poland, and WebSDR requests, for example `"rf-platform-live-workers/0.1 (+https://example.org/contact)"`; quote values containing spaces. |
| `LIVE_HTTP_TIMEOUT_SECS` | HTTP timeout for live source requests, default `30`. |
| `LIVE_BRANDMEISTER_INTERVAL_SECS` | BrandMeister poll interval, default `900`. |
| `LIVE_FM_POLAND_INTERVAL_SECS` | FM Poland poll interval, default `600`. |
| `LIVE_WEBSDR_INTERVAL_SECS` | WebSDR health-check interval, default `300`. |
| `LIVE_WEBSDR_TIMEOUT_SECS` | Per-receiver WebSDR timeout, default `10`. |
| `WEBSDR_ALLOW_PRIVATE` | Allow private/loopback WebSDR URLs; development only, `false` by default. When `RF_ENV=production` the live-workers service refuses to start with this set to `true`. |
| `SONDEHUB_ENABLED` | Enable the SondeHub stream, default `true`. |
| `SONDEHUB_BBOX` | `min_lon,min_lat,max_lon,max_lat` acceptance box for new sondes, default `10,45,28,58`. |
| `SONDEHUB_TOPIC` | MQTT topic, default `sondes/#`; set it in the process environment when it contains `#`. |
| `SONDEHUB_MAX_RECONNECT_SECS` | SondeHub reconnect backoff cap, default `60`. |
| `SONDEHUB_ONCE_SECS` | Duration of a `--once` SondeHub stream, default `30`. |
| `API_BASE_URL` | API base URL used by the watchdog health loop, default `http://api:8080`. |
| `PUBLIC_BASE_URL` | Public frontend origin used for absolute links in the Atom alert feed and watchdog alert deep links, default `http://localhost:5173` for the watchdog. On the API it is optional: when unset, the Atom feed uses relative self and entry links; set an `https://` origin to make them absolute. In production the watchdog requires a public `https://` origin; empty, localhost, loopback, and private addresses are rejected. |
| `WEBPUSH_VAPID_PUBLIC_KEY` | Base64url VAPID public key (at least 80 characters) shared by `rf-api` and `rf-watchdog`. Generate with `npx web-push generate-vapid-keys`; leave empty locally, set it in Coolify only, and never commit a real key. |
| `WEBPUSH_VAPID_PRIVATE_KEY` | Base64url VAPID private key for `rf-watchdog` (signing). Secret, Coolify only, redacted from `Debug`; never commit a real key. If either VAPID key is missing or the public key is malformed, `/api/v1/push/config` reports `enabled: false` and watchdog WebPush events fail with `webpush_not_configured` instead of crashing. |
| `WEBPUSH_SUBJECT` | Optional VAPID contact URI, usually `mailto:admin@example.org`; not a secret. Used in the `sub` claim of signed push requests. |
| `WATCHDOG_HEALTHCHECK_URL` | Optional external dead-man switch. The watchdog sends a `GET` after every completed health pass (5 s timeout); a failed ping only logs a warning. |
| `TELEGRAM_BOT_TOKEN` | Telegram bot token for watchdog delivery; empty locally, Coolify secret in production. |
| `WATCHDOG_ADMIN_DISCORD_WEBHOOK` | Discord webhook for watchdog health alerts; empty locally, Coolify secret in production. |
| `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID` | Optional Telegram chat id for watchdog health alerts. |
| `WATCHDOG_POLL_SECS` | Watchdog matcher interval, default `60`. |
| `WATCHDOG_DISPATCH_SECS` | Watchdog dispatcher interval, default `10`. |
| `WATCHDOG_HEALTH_SECS` | Watchdog health-check interval, default `60`. |
| `PASS_REMINDER_INTERVAL_SECS` | Satellite pass reminder scheduler interval, default `300` (minimum `60`; smaller values fail startup); also sets the minimum effective reminder lead (`max(configured minutes, interval)`), so `0` alerts on the next run. |
| `WATCHDOG_MAX_ATTEMPTS` | Delivery retries before an alert is marked `FAILED`, default `5`. |
| `WATCHDOG_INGEST_STALE_SECS` | Maximum age of the newest successful ingest run before the watchdog alerts, default `3024000` (35 days). |
| `WATCHDOG_INGEST_RUNNING_MAX_SECS` | Maximum time a `RUNNING` ingest is treated as in progress, default `86400` (24 hours); longer runs alert as stuck. |
| `WATCHDOG_INGEST_SOURCES` | Comma-separated ingest sources monitored for staleness, default `RRL,RADIOLINK,PWP,BROADCAST_RADIO,BROADCAST_TV,AMATEUR,GSM,AIRPORT,REGISTRY,PKP` (the `Source::as_str()` values). Set `WATCHDOG_INGEST_SOURCES=none` to disable ingest staleness monitoring. |
| `CLOUDFLARE_RADAR_API_TOKEN` | Secret Cloudflare Radar API token (bearer) for the Wave 7 `cloudflare-radar` worker; Coolify secret/env only, never committed or stored in the database/`fetch_cache`/logs. Missing/blank token ⇒ zero HTTP, zero writes, and a `SKIPPED` heartbeat/run (not a success). |
| `HISTORY_RETENTION_DAYS` | Network history retention in days for DB-only `network-history-snapshot`, default `730` (range `1`–`365000`; blank/unset = 730, invalid rejected). |

Production values belong in Coolify environment variables, not in the
repository. See [`deploy/coolify.md`](deploy/coolify.md).

## Database

The schema is applied by the numbered migrations in `backend/migrations/` and
asserted by `scripts/check-schema.sql` and `scripts/check-constraints.sql`.
The current schema is migration `0069` (schema 69, `EXPECTED_SCHEMA_VERSION` 69).
Migration `0069_itu_datahub_and_archive_bandwidth.sql` adds the approved
`ITU_DATAHUB_BANDWIDTH` source (ITU DataHub series 242/451, CC BY-NC-SA 3.0
IGO, offline CLI only), retires the legacy live `worldbank-bandwidth` worker
(`worker_catalog.enabled=false`, API v2 now returns only stale Africa
Development Indicators without usable ISO3 codes), and keeps
`WORLD_BANK_BANDWIDTH` as an offline archival source (World Bank DataBank WDI
Database Archives 2000–2008, CC BY 4.0). Migration
`0068_api_partial_writes.sql` narrows the remaining partial API
writes: `source_catalog`/`worker_catalog` allow only `SELECT` plus column-level
`UPDATE (enabled)`; `live_mesh_nodes`/`mesh_node_positions` are
`SELECT`/`DELETE` only; `mesh_node_optouts` is `SELECT`/`INSERT`/`UPDATE` without
`DELETE`; `web_sdr_receivers` keeps full admin CRUD. Migration
`0067_api_worker_tables_read_only.sql` narrows `rf_api` to
`SELECT`-only on worker-owned source/runtime tables where the API has no DML
(legacy external/broadcast/amateur/satellite/maritime/space-weather/environment
tables, worker runtime bookkeeping, BTS derived sites/members, and read-only
live-worker tables); writes stay with workers, owner/CLI, or API-owned/admin
tables. Migration `0066_network_worker_spatial_ref.sql` grants `rf_network_worker`
`SELECT` on the PostGIS `spatial_ref_sys` SRID catalog needed by
`ST_DWithin`/`ST_Distance` on geography values (PeeringDB/OSM/EMODnet cable
matching); `rf_worker` remains denied. Migration `0065_worker_roles.sql` adds the least-privilege worker login roles
`rf_worker` and `rf_network_worker` as NOLOGIN skeletons plus their exact
table/sequence/function grant matrix (bootstrap converges LOGIN/passwords):
legacy `worker-runtime` apps use `rf_worker`; Wave 6/7 network apps use
`rf_network_worker`; neither can connect as `rf_owner` or touch unrelated
API/personal/regulatory tables. Migration `0064_worker_runtime_fixes.sql` adds
the explicit `SKIPPED`
worker heartbeat/run status for intentional budget/gate skips and grants
`rf_live` the fetch-runtime bookkeeping tables (`SELECT` on `source_catalog`;
`SELECT/INSERT/UPDATE` on `fetch_budget`, `fetch_cache`, and
`source_freshness`; no `DELETE`). Migration `0063_network_backbone.sql` is the
single consolidated Wave 7 network
backbone migration: it adds 22 tables (`network_landing_points`,
`network_routes`, `network_route_segments`, `network_route_landings`,
`network_country_bandwidth`, `network_performance_samples`, `network_asns`,
`network_prefixes`, `network_peering_edges`, `network_routing_observations`,
`network_outage_events`, `network_network_metrics`,
`network_ixp_traffic_samples`, `network_coverage_units`,
`network_coverage_stats`, `network_facility_energy`,
`network_facility_context`, `network_entity_snapshots`,
`network_change_events`, `network_trend_points`, `network_watchlist`,
`network_curation_rules`), 21 bigserial sequences, source/worker seeds, enum
extensions (`network_import_runs.import_kind`, `alert_events.entity_type`,
`user_favorites.entity_type`), and grant convergence. All new tables grant
`rf_api`/`rf_backup` `SELECT`-only except API-owned `network_watchlist` and
`network_curation_rules` (`rf_api` DML, admin-audited) and append-only
`admin_audit_log`; PUBLIC and other runtime roles are revoked. `0063` seeds
16 new approved+enabled `NETWORK_INFRA` sources, keeps `OPEN_FIBRE_DATA`,
`RIPE_RIS`, `RIPESTAT`, `EU_EED_DC_REPORTING` pending+disabled
(`consent_required=false`) and `IODA`/`IXP_TRAFFIC_OPTIONAL` pending+disabled
(`consent_required=true`), and seeds the 39 restored research sources
(12 `approved+disabled`, 27 `pending+disabled` — 10 false/17 true) all
`enabled=false` with no data/workers/imports; `OPENCELLID` stays the single
0039 approved+enabled cellular context row. `worker_catalog` adds only
`osm-network-routes`, `emodnet-ha-cables`, `cloudflare-radar`, and
`network-history-snapshot`; `worldbank-bandwidth` stays in the catalog but is
disabled by migration 0069 (offline archive import only). All 22 tables are
owner/CLI/worker-written; no contact/raw/IP/address/postcode/raster-cell
columns exist. Full details:
[`deploy/db/README.md`](deploy/db/README.md#network-backbone-routes-routing-outages-coverage-context-history-and-curation-migration-0063)
and [`docs/runbooks/network-data.md`](docs/runbooks/network-data.md).
Migration `0045` adds only read-path indexes for the changes feed and
historical station diff (snapshot/date/station indexes on the state-history
tables and `bts_site_events`; no grant changes). Migration `0046` adds the
personal `saved_map_views` and `user_favorites` tables with their per-user
indexes, the `saved_map_views` `updated_at` trigger, and API-owned DML grants
(no new roles or sequences). Migration `0047` adds nullable `station_id` and
`bts_site_key` target columns to `watchdogs`, widens `watchdogs_target_chk`,
and adds their partial indexes (no grant changes). Migration `0048` adds
nullable paired `quiet_hours_start_min`/`quiet_hours_end_min` columns, fixed
`Europe/Warsaw` `quiet_hours_timezone`, `digest_enabled`, `digest_hour`,
`last_digest_at`, and their check constraints to `watchdogs` (no grant
changes). Migration `0049` adds the API-owned `watchdog_feed_tokens` table
(one rotating Atom feed token per user, storing only a SHA-256 token hash:
`rf_api` DML, `rf_backup` SELECT, explicit denial for all other roles and
PUBLIC; no new roles or sequences). Migration `0050` adds the API-owned
`push_subscriptions` table (per-user WebPush endpoints with browser keys and
delivery statistics: `rf_api` DML, `rf_watchdog` SELECT/UPDATE/DELETE without
INSERT, `rf_backup` SELECT, explicit denial for every other service role and
PUBLIC; no new roles or sequences). Migration `0051` adds the real-time alert
NOTIFY trigger: `notify_alert_event()` is a SECURITY INVOKER trigger function
on `alert_events` (AFTER INSERT and AFTER UPDATE OF status) that publishes the
small public alert envelope on `rf_alert_events` (id, user_id, watchdog_id,
event_type, entity_type, entity_id, status, title, created_at; never body,
payload, dedupe_key, or endpoints). PUBLIC EXECUTE is revoked and only
`rf_api` and `rf_watchdog` may execute it; table grants and roles are
unchanged. Migration `0052_admin_audit_log.sql` adds the append-only
`admin_audit_log` table for admin mutations (`rf_api` SELECT/INSERT only,
`rf_backup` SELECT, explicit denials for every other service role and PUBLIC;
three read-path indexes; no new roles). See the
[admin audit runbook](docs/runbooks/admin-audit.md). Migration
`0053_api_request_log.sql` adds the retention-prunable `api_request_log`
table for operational API request metadata (`rf_api` SELECT/INSERT/DELETE
without UPDATE/TRUNCATE, `rf_backup` SELECT, explicit denials for all other
service roles and PUBLIC, API-only sequence, four read-path indexes; no new
roles). See the
[API request log runbook](docs/runbooks/api-request-log.md). Migration
`0054_notification_center.sql` adds per-user notification read/dismiss state on
`alert_events` (existing rows are backfilled as read from
`COALESCE(sent_at, created_at)`; new rows start unread; partial unread and
ordered list indexes), the `user_preferences` table with its check constraints
and `updated_at` trigger, and least-privilege grants: `rf_api` may `SELECT`
`alert_events` and column-level `UPDATE (read_at, dismissed_at)` only (no
table-level UPDATE/INSERT/DELETE or other columns), `rf_watchdog` keeps its
existing DML including INSERT, `rf_backup` gets `SELECT` on both tables, and
`rf_api` gets full DML on `user_preferences` with explicit denials for every
other service role and PUBLIC; no new roles or sequences. Migration
`0055_satellite_pass_watch.sql` adds nullable `satellite_norad_id` (FK to
`satellites(norad_cat_id)` with `ON DELETE RESTRICT`),
`satellite_min_elevation_deg` (default 10, 0–90) and
`satellite_notify_before_min` (default 15, 0–180) to `watchdogs`, widens
`watchdogs_target_chk` and adds `watchdogs_satellite_chk` (satellite target
requires observer `center_point`), creates the partial
`watchdogs_satellite_idx`, extends `alert_events_entity_chk` with
`SATELLITE`, and grants `rf_watchdog` SELECT on `satellites` for the pass
reminder scheduler; no new roles or sequences. Migration
`0056_search_indexes.sql` adds `rf_unaccent(text)`, an IMMUTABLE PARALLEL SAFE
STRICT SQL wrapper around `public.unaccent('public.unaccent'::regdictionary,
$1)`, and trigram GIN expression indexes for the six search tables
(`stations_search_trgm_idx`, `bts_sites_search_trgm_idx`,
`external_operators_search_trgm_idx`, `external_equipment_search_trgm_idx`,
`broadcast_sites_search_trgm_idx`, `amateur_nodes_search_trgm_idx`, plus the
`broadcast_sites_search_details_trgm_idx` and
`amateur_nodes_search_details_trgm_idx` legacy detail-field expressions) whose
expressions match the normalized
`rf_unaccent(lower(...))` queries in `backend/crates/api-server/src/db/`.
PUBLIC and the non-search runtime roles are denied EXECUTE on `rf_unaccent`;
`rf_api`, `rf_ingestor` (stations writer), and `rf_bts_matcher` (`bts_sites`
writer) receive EXECUTE because PostgreSQL evaluates expression-index
functions with the writing role's privileges, while `rf_api` also executes
`similarity()` for ranking. The indexes are plain non-concurrent `CREATE
INDEX` builds inside the SQLx transaction, so schedule a maintenance window on
a populated database (especially for `stations`); no new tables, roles, or
sequences are introduced. The benchmark helper is `scripts/bench-search.sh`.
Migration `0057_backup_runs.sql` adds the append-only `backup_runs` table
(`backup_kind` POSTGIS/SEAWEEDFS, `status` RUNNING/SUCCESS/FAILED,
`started_at`/`finished_at`, `size_bytes`, bounded `error` ≤ 1000 chars,
`created_at`, and `backup_runs_kind_finished_idx`). `rf_backup` may `SELECT`
and `INSERT` only (never `UPDATE`/`DELETE`/`TRUNCATE`) plus `USAGE`/`SELECT`
on `backup_runs_id_seq`; `rf_api` may `SELECT` only; `rf_ingestor`, `rf_live`,
`rf_watchdog`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are denied on table
and sequence. `deploy/backup/lib-status.sh` records one final row per run
(SUCCESS after upload/write+verification with measured size, FAILED with a
safe truncated/redacted error) and is fail-open: a status failure logs a
warning and never changes the backup exit status or logs `BACKUP_DATABASE_URL`.
`/api/v1/admin/slo` exposes the latest SUCCESS per kind (24 h RPO, stale after
26 h = `93600` s), and up to ten recent runs; no successful run returns
`null` per kind. `/metrics` emits
`rf_backup_last_success_timestamp_seconds{kind}` from the latest SUCCESS per
kind (or `0` when none exists). No new roles are introduced.
Migration `0058_feature_flags.sql` adds the API-owned `feature_flags` table
(`key varchar(64) PRIMARY KEY` with `CHECK (key ~ '^[a-z][a-z0-9_]{1,63}$')`,
`enabled boolean NOT NULL DEFAULT false`, `description text NOT NULL DEFAULT
''`, `updated_by uuid REFERENCES users(id) ON DELETE SET NULL`, and
`updated_at timestamptz NOT NULL DEFAULT now()` maintained by the shared
`set_updated_at()` trigger). It seeds three default-off flags:
`maintenance_mode`, `read_only_mode`, and `experimental_map_layers`. `rf_api`
has `SELECT/INSERT/UPDATE/DELETE` for the admin flags API, middleware, and
public config endpoint; `rf_backup` has `SELECT`; every other service role
and PUBLIC are explicitly denied. No new roles or sequences are introduced.
Migration `0059_alert_notify_bounds.sql` bounds the real-time NOTIFY payload
from `notify_alert_event()` with `left(NEW.entity_id, 128)` and
`left(NEW.title, 512)` so even worst-case JSON escaping stays below
PostgreSQL's 8 KB NOTIFY limit; the SECURITY INVOKER trigger, nine public
keys, channel, and `rf_api`/`rf_watchdog` EXECUTE grants are unchanged. It also
converges the extension-function grants: PUBLIC EXECUTE is revoked on
`public.unaccent(regdictionary, text)` and `public.similarity(text, text)`,
with guarded role grants matching `scripts/bootstrap-db-roles.sh` (`rf_api`,
`rf_ingestor`, and `rf_bts_matcher` for `unaccent`; `rf_api` only for
`similarity`; all other runtime roles denied). The same migration adds the
narrowly scoped `queue_watchdog_test_alert(...)` SECURITY DEFINER function used
by `POST /api/v1/watchdogs/{id}/test` to insert one `TEST` alert event while
`rf_api`'s direct `alert_events` grant remains `SELECT` plus column-level
`UPDATE (read_at, dismissed_at)` only; the function pins `search_path = public,
pg_temp`, validates and bounds its six inputs, verifies the watchdog belongs to
the supplied user, and returns the new alert id. PUBLIC and every other runtime
role (including `rf_watchdog`) are denied; EXECUTE is granted only to `rf_api`.
No new tables, roles, or sequences are introduced.
Migration `0060_network_source_gate.sql` adds additive consent columns to
`source_catalog` (`consent_required boolean NOT NULL DEFAULT false`,
`consent_reference text` limited to 1–500 characters, `consent_date date`),
extends the source/worker category allowlists with `NETWORK_INFRA` and the
worker data categories with `NETWORK_CITIES`/`NETWORK_FACILITIES`/
`NETWORK_ROUTES`/`SUBMARINE_CABLES`, and approves/enables `PEERINGDB` on its
AUP basis with `consent_required=false`. Consent columns inherit existing
table grants; the public API exposes only the additive `consent_required`
boolean and never `consent_reference`/`consent_date`. Migration
`0061_network_cities.sql` adds `geo_countries` (50 European countries),
`network_cities`, `network_city_external_refs`, and
`network_city_boundaries` with PostGIS indexes, allowlists, triggers, and
`SELECT`-only grants to `rf_api`/`rf_backup` (all other roles and PUBLIC
denied). Migration `0062_network_facilities.sql` adds `network_operators`,
`network_facilities`, `network_ixps`, `network_facility_operators`,
`network_ixp_members`, `network_ixp_facilities`, and `network_import_runs`,
seeds the approved/enabled `GEONAMES`, `GHSL_UCDB`, `EUROSTAT_GISCO`, and
`WIKIDATA` network sources plus the `geonames-cities-europe` worker, and
grants the seven new tables `SELECT` only to `rf_api`/`rf_backup` (all other
runtime roles and PUBLIC denied). No contact/email/phone/address/IP/`raw`
columns exist on the network tables.
After migration `0063` the catalogs contain 115 `source_catalog` rows and 45
`worker_catalog` rows (54/40 after Wave 6), and the `/admin/data-status`
worker list has the same rows; the
`UKE_DAB` and `UKE_DVB` sources are seeded
`enabled=true, license_status='approved'` (CC BY 4.0, key-free); the `PZK`,
`BRANDMEISTER_TALKGROUPS`, `ALLSTAR`, and `M17` amateur sources are seeded
`enabled=true, license_status='approved'`, while `DVREF` is seeded
`enabled=false, license_status='approved'` with `auth_mode='FREE_APPROVAL'` and
`api_key_env='DVREF_CALLSIGN'` until a licensed callsign is configured. PZK is
enabled only under its private/non-commercial exception and must be disabled if
the deployment becomes public or commercial. The four C12a maritime sources
`SIPAM`, `EMODNET_BATHY`, `EMODNET_HABITATS`, and `EMODNET_HA` are seeded
`enabled=true, license_status='approved'` (key-free); `EFIS` and `GFW` stay
`enabled=false, license_status='pending'` because their reuse licences are not
confirmed. The four enabled maritime sources use `refresh_interval_secs=3600`
because the shared fetch-budget engine also uses it as the minimum retry
interval, so a failed run may retry after one hour; their real cadence remains
the worker `schedule` values: SIPAM monthly (`2592000s`), EMODnet Bathymetry and
Seabed Habitats quarterly (`7776000s`), and Human Activities weekly (`604800s`).
The C13a `RIPE_ATLAS` source is seeded enabled/approved (key-free, daily,
attribution `RIPE Atlas, RIPE NCC`) for research/non-commercial use; commercial
use needs prior RIPE NCC permission. Probes are stored in `infra_atlas_probe`
with approximate/obfuscated coordinates. `PEERINGDB` is approved/enabled on
its AUP basis (`consent_required=false`) as a `NETWORK_INFRA` source used by
the Wave 6 `c13-peeringdb` worker and network API/MVT/UI (not by C13a probe
routes). The network sources `GEONAMES`, `GHSL_UCDB`, `EUROSTAT_GISCO`, and
`WIKIDATA` are seeded approved/enabled with `consent_required=false` in
migration `0062`; `OSM` remains the existing approved/enabled ODbL source.
Restored research-source seeds are intentionally absent from Wave 6 and live
in Wave 7 migration `0063` (12 `approved+disabled`, 27 `pending+disabled`,
all `enabled=false`, no data/workers/imports; see the Wave 7 section and
[`network-source-outreach.md`](docs/runbooks/network-source-outreach.md)). The C14a `OPENCELLID` source is
seeded enabled/approved as `CELLULAR`, `auth_mode='FREE_ACCOUNT'`,
`key_free=false`, `api_key_env='OPENCELLID_API_KEY'`, CC BY-SA 4.0, daily,
`daily_budget=2`, `stale_after_secs=172800`, `confidence='MEDIUM'`; the token
stays in the Coolify runtime environment and is never stored in the repository,
database, `fetch_cache`, `raw`, or logs. Its `opencellid` worker is seeded
enabled as `BATCH_INGEST`/`HTTP_ZIP` with the Poland MCC 260 export and 730-day
retention. The C14b `BTS_MATCH` source is a **derived source, not an external
feed**: a current-only layer over UKE `network_sites` and OpenCelliD
`cell_sites`. Its `bts-matcher` worker is DB-only (`fetch_mode='DATABASE'`, no
network, no secret); `acquisition_mode='AUTO_BULK'` is nominal for this DB-only
worker and implies no fetch URL, budget, or key. It writes only
`bts_sites`/`bts_site_members`/`bts_site_aliases`, never a raw row. It also
reads the API-owned `bts_operator_mnc_aliases` map, where an admin alias wins
over the built-in verified MNC constants; unknown/null MNCs stay unmatched,
and the API-owned `bts_match_overrides` review decisions, where an admin pins
an AMBIGUOUS cell to a chosen UKE site (`MATCH`, stamped
`match_method='manual_override'`) or leaves it OpenCelliD-only
(`LEAVE_CELL_ONLY`); a target that no longer exists is skipped, never
silently re-attached.
`bts_sites` stores no licence: per-source **UKE CC BY 4.0** and **OpenCelliD
CC BY-SA 4.0** attribution is derived from the visible members at read time,
and ShareAlike applies to the derived layer. The matcher runs hourly and reuses
the stable `uke:<16 hex>`/`cell:<id>` `site_key`; when a cluster's anchor
disappears but all of its cells move together, the old `cell:` key is kept as
a stable alias in `bts_site_aliases`, while list/MVT never expose alias rows.
`location_precision` is `UKE_PERMIT`, `ESTIMATED`, or `UNKNOWN`, never an exact
antenna position. The data-status
summary separates the raw UKE BTS subtotal, the derived canonical/matched/
ambiguous counts, and the active OpenCelliD inventory. The shared
fetch-budget engine reserves one unit per worker run, not per HTTP request: a
SIPAM run makes 14 first-page requests plus pagination/retries but consumes one
of its 30 daily budget units. The `GIOS` source is seeded `enabled=true,
license_status='approved'` (CC BY 4.0, key-free), and the
`NOAA_SWPC` source is also seeded `enabled=true, license_status='approved'`
(public domain, key-free), while the `LORAWAN` source is seeded
`enabled=false, license_status='pending'`
until written permission is recorded, and its `lorawan-gateways` worker is
seeded `enabled=false`. The `GIOS` source is the only C10a environment source:
IMGW weather/hydrology is not seeded or enabled and remains deferred pending its
CC BY-NC-ND legal review.
The checks include exact `pg_get_expr` strings for generated columns and
partial-index predicates, plus exact view definitions. Those strings are
deparsed by the server and pinned to PostgreSQL 18; re-verify them after any
major PostgreSQL upgrade before restoring or migrating production.

- **`stations`** — one row per licensed station, site, or point-to-point link.
  `business_key` is the stable identity, `station_kind` distinguishes kinds
  such as `FB`, `LINK`, or `AIRPORT`, and `location` is a PostGIS
  `geography(Point, 4326)`. A null `location` is allowed only when
  `location_precision = 'UNKNOWN'`, enforced by the
  `stations_location_precision_chk` constraint. Exact coordinates are never
  fabricated; a city-only record may receive a labelled `CITY` centroid from
  the pinned GeoNames table (see
  [`data/geonames-pl-cities.README.md`](data/geonames-pl-cities.README.md)).
  `station_history` records every observed change.
- **`station_channels`** — one row per frequency or channel of a station.
  Frequencies are stored as integer hertz (`freq_tx_hz`, `freq_rx_hz`) with
  bandwidth, emission code, modulation, ERP/EIRP, antenna height, azimuth, and
  polarization. `station_id` plus `channel_key` is unique.
- **`station_sources`** — per-source provenance for each station: dataset,
  file, URL, license, retrieval time, and the raw JSON record. Multiple sources
  can describe the same station, and `raw` keeps the original row for audit.
- **`env_stations`** — current-only environment station registry separate from
  the UKE `stations` tables, keyed by `(source_key, external_id)`. C10a fills it
  with GIOŚ air-quality stations (name, city, voivodeship, optional location,
  licence, and attribution).
- **`env_current`** — latest value per station/variable, unique on
  `(station_id, variable)`. C10a stores the overall `aqi` plus the
  `aqi_<pollutant>` sub-indices for each station. C10a has no history table, and
  API/MVT reads never join by station name or write the regulatory tables.
- **`broadcast_networks`**, **`broadcast_multiplexes`**, **`broadcast_sites`**,
  **`broadcast_transmitters`** — C11a UKE DAB+ and C11b UKE DVB-T/T2 permit
  view kept separate from the regulatory `stations` tables. Networks group
  block-layer multiplexes (DAB: MUXR3, seven local MUXRL layers, nine
  experimental layers; DVB: MUX1–4, MUX6, MUX8 (MUX5/7 absent), local MUXL layers, `MUX Litwa`,
  `DVB-T2 eksperyment`, and the stored-only 5G Broadcast experiment), sites use
  the UKE `identyfikator` as `external_id`, and current transmitters carry
  ERP/antenna/polarization parameters and permit validity. DVB MUX8 is VHF
  7 MHz; the UHF multiplexes are 8 MHz. The official
  EId/SId/ONID/NID/TSID/LCN fields stay `NULL`; they are never inferred from
  labels or frequencies. 5G Broadcast rows (`standard='5G_BROADCAST'`) stay in
  the database but are excluded from the DVB API, MVT, and UI surface.
- **`broadcast_transmitter_history`** — append-only DAB+ and DVB-T/T2
  transmitter changes, keyed by the canonical `row_hash`; a repeat snapshot
  appends nothing.
- **`amateur_networks`**, **`amateur_talkgroups`**, **`amateur_nodes`**,
  **`amateur_reflectors`**, **`amateur_optouts`** — C8a amateur-network catalog
  kept separate from the UKE `stations`/`network_sites` and C11 `broadcast_*`
  tables. Networks are seeded for PZK, BrandMeister, AllStarLink, M17, and
  DVRef; nodes carry optional PostGIS points (PZK only maps in C8a), and
  opt-outs are checked before every worker upsert. Rows store public callsigns
  and repeater/reflector metadata only: no owner names, emails, postal
  addresses, or IPs, and no public bulk export.
- **`external_maritime_features`** — one generic PostGIS table for SIPAM
  maritime zones, ports, wrecks, restricted zones, traffic routes, cables,
  safety zones, and offshore wind farms and for selected EMODnet Human
  Activities layers. Geometry is generic because the sources mix points, lines,
  and polygons; `source` and `feature_type` separate the official SIPAM layers
  from supplementary EMODnet data. `attributes` is factual data only: SIPAM
  CC BY-NC-SA free-text descriptions, comments, notes, and
  `additional_description` are never stored. The SIPAM worker covers 14 layers
  (about 1,944 features in the 2026-12-06 probe) and the Human Activities worker
  covers four layers (26+7+17+6 = 56 features); both guard each layer separately
  and prune only a complete snapshot above 50% of current.
- **`external_bathymetry_contours`** — EMODnet DTM 2024 depth contours in
  EPSG:4326, one `LineString` per contour with integer `elevation_m` (27 in the
  probe). The data is CC BY 4.0 and **not for navigation**; API metadata, map
  popups, legends, and docs must keep that warning visible.
- **`external_seabed_habitats`** — modelled EUSeaMap 2025 EUNIS 2019 (800 m)
  seabed-habitat `MultiPolygon`s clipped to the Polish Baltic bbox (410 in the
  probe), including the EUNIS code/description, level-2 class, substrate,
  biozone, energy, salinity, oxygen, and MSFD broad-scale habitat fields. The
  HELCOM layer is not used because its sampled geometry was null.
- **`infra_atlas_probe`** — C13a RIPE Atlas probes, one row per `probe_id`,
  kept separate from the UKE `stations`/`network_sites` and every other source
  table. It stores status, ASN v4/v6, prefixes, anchor/public flags, tags,
  first/last connected, uptime, and an optional approximate `Point` marked
  `precision='obfuscated'`. A null geometry is kept but never mapped; probes
  that disappear from the API are marked `active=false`, not deleted.
  PeeringDB has no table or data in C13a; its network data lives in the
  Wave 6 `network_*` tables and `/network`.
- **`geo_countries`**, **`network_cities`**, **`network_city_external_refs`**,
  **`network_city_boundaries`**, **`network_operators`**,
  **`network_facilities`**, **`network_ixps`**, **`network_facility_operators`**,
  **`network_ixp_members`**, **`network_ixp_facilities`**,
  **`network_import_runs`** — Wave 6 Europe network schema (migrations
  `0061`–`0062`): 50 in-scope European countries; canonical cities/boundaries
  with PostGIS geometry; operators/facilities/IXPs and presence relations;
  PeeringDB declared `info_*` and `netixlan` speed/port aggregates in
  `network_ixp_members`; sanitized import audit runs. All are owner/CLI-written
  and `SELECT`-only for `rf_api`/`rf_backup` (all other roles and PUBLIC denied);
  no contact/address/IP/`raw` columns. Declared IXP capacity is self-reported,
  not measured traffic or backbone capacity.
- **`cell_sites`** — C14a OpenCelliD community-observed cell/BTS rows for
  Poland (MCC 260), one row per `source_key + external_id`
  (`radio:mcc:mnc:lac:cid[:unit]`). It stores `radio`, MCC/MNC/LAC/CID,
  PSC/PCI, an optional estimated `Point`, `range_m`, `samples`, first-seen and
  upstream update times, `fetched_at`, `active`, per-row `license`/
  `attribution`, and `raw`. A row with an unusable coordinate keeps
  `location=NULL` and is never mapped or derived. Absent cells are marked
  `active=false`, never deleted. Data stay in `cell_sites` and never write
  UKE/C11/C8a/C12a/C13a tables.

Reference data lives in `network_sites`, `registry_entries`,
`reference_channels`, `reference_sectors`, `pkp_lines`, and
`pkp_gsm_r_segments`. Authentication and community tables (`users`,
`sessions`, `community_reports`, `report_votes`, `watchdogs`) are created by
`0005_auth_community.sql`.

Useful commands:

```bash
# Export .env values into the current shell first.
set -a && . ./.env && set +a

(cd backend && sqlx migrate info)          # applied vs pending migrations
psql "$DATABASE_URL" -c '\dt'              # list tables
psql "$DATABASE_URL" -f scripts/check-schema.sql
./scripts/bench-search.sh                  # manual EXPLAIN ANALYZE search benchmark
```

### Database roles

Migrations use the owner role. One-off maintenance jobs use `rf_maint` (or the
owner role in a separate job); runtime processes never connect as the owner.
The owner/CLI connection is reserved for offline reference/import CLIs
(`network-ref-import` and the `network-*-import` tools); the network workers
use `rf_network_worker`, which can write only the network tables those workers
own. `scripts/bootstrap-db-roles.sh` creates the nine service roles and applies the
least-privilege grants documented in
[`deploy/db/README.md`](deploy/db/README.md). `rf_api` is read-only on
worker-owned source/runtime tables (migration 0067); catalog writes are limited
to column-level `UPDATE (enabled)`, mesh admin tables to their audited partial
operations, and full DML remains only where the API actually performs it
(migration 0068). It is idempotent, converges role
attributes (`NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS`)
and removes role memberships, uses `CREATE ROLE ... \gexec` and
`ALTER ROLE ... PASSWORD :'var'`, runs in one transaction, and must be re-run
after every migration job so new tables are covered. `rf_ingestor` is the only
service role with `TEMP`; every other role has it revoked, as does `PUBLIC`.
`rf_api`, `rf_ingestor`, `rf_bts_matcher`, `rf_worker`, and
`rf_network_worker` may execute the search wrapper
`rf_unaccent(text)` and its underlying extension `unaccent(regdictionary,
text)` (migration 0056/0065; expression-index writes for legacy worker tables
and network name normalization need it), while `rf_api` alone may execute
`similarity(text, text)` for ranking; `rf_live`, `rf_watchdog`, `rf_backup`,
and `rf_maint` are denied all three functions, the other runtime roles are
denied `similarity()`, and PUBLIC is denied all three. Migration 0059 revokes the default PUBLIC EXECUTE
on `unaccent`/`similarity` and converges the role matrix with
`scripts/bootstrap-db-roles.sh`. For migration 0057, `rf_backup` may append to
`backup_runs` (`SELECT`/`INSERT` only, no `UPDATE`/`DELETE`/`TRUNCATE`) and use
`backup_runs_id_seq` (`USAGE`/`SELECT`); `rf_api` reads it `SELECT` only;
every other service role and PUBLIC are denied both. For migration 0058,
`rf_api` owns DML on `feature_flags`; `rf_backup` has `SELECT` only and every
other service role and PUBLIC are denied.

| Role | Used by |
| --- | --- |
| `rf_api` | API server (`DATABASE_URL`). |
| `rf_ingestor` | Scheduled UKE/PLK ingestor. |
| `rf_live` | Live workers. |
| `rf_watchdog` | Watchdog matcher and dispatcher. |
| `rf_backup` | Read-only `pg_dump` + append-only `backup_runs` status job (`BACKUP_DATABASE_URL`). |
| `rf_maint` | `api-server admin backfill-state` and state-history truncation. |
| `rf_bts_matcher` | DB-only derived `bts-matcher` worker. Reads the raw UKE/OpenCelliD inputs, catalogs, `bts_operator_mnc_aliases` and `bts_match_overrides` (SELECT only), and the PostGIS `spatial_ref_sys` SRID catalog (required by `ST_Transform`/`ST_ClusterDBSCAN`); writes only `bts_sites`, `bts_site_members`, `bts_site_aliases`, `worker_heartbeats`, `worker_runs`, and `source_freshness`. No DML on `network_sites`, `cell_sites`, `bts_operator_mnc_aliases`, `bts_match_overrides`, or `spatial_ref_sys`. |
| `rf_worker` | Legacy `worker-runtime` apps (RepeaterBook, RadioID, UKE, amateur, aviation, satellite, maritime, space-weather, environment, RIPE Atlas, OpenCelliD). Reads catalogs, writes heartbeat/run/freshness/fetch bookkeeping and the RepeaterBook manual inbox, and has DML only on legacy worker-owned source tables. No API/user/watchdog/BTS/network/regulatory table access and no `TEMP`. |
| `rf_network_worker` | Wave 6/7 network workers (`geonames-cities-europe`, `c13-peeringdb`, `osm-network-routes`, `emodnet-ha-cables`, `cloudflare-radar`, `network-history-snapshot`); legacy `worldbank-bandwidth` worker is retired/disabled (offline archive import only). Reads catalogs/reference tables (`geo_countries`, `spatial_ref_sys` for geography distance functions), writes fetch/heartbeat/run bookkeeping and only the network tables owned by those workers, appends `NETWORK_CHANGE` rows to `alert_events`, and may prune the history tables. No legacy/API/user/regulatory table access and no `TEMP`. |

Export the owner URL and nine role passwords, then bootstrap and assert the
matrix:

```bash
set -a && . ./.env && set +a
./scripts/check-db-url.sh
./scripts/bootstrap-db-roles.sh
./scripts/check-db-roles.sh

# Trigger path, negative history writes, and pg_dump as rf_backup.
./scripts/role-behavior-smoke.sh

# rf_maint backfill against a scratch database that is dropped afterwards.
# Requires sqlx-cli on PATH and a built api-server.
API_SERVER_BIN=backend/target/debug/api-server \
  ./scripts/backfill-role-smoke.sh

# Start the API as rf_api and exercise login, /auth/me, a station tile, the
# scanner, the live summary, and a CSRF-protected watchdog create -> test
# alert -> delete write path (the test alert is queued by the rf_api-only
# SECURITY DEFINER helper introduced in migration 0059). The default is a
# dynamic free loopback port; set ROLE_SMOKE_BIND to pin one, which must then
# be free.
RF_API_DATABASE_URL="$RF_API_DATABASE_URL" REDIS_URL="$REDIS_URL" \
  ./scripts/role-smoke.sh
```

The API role has DML on application tables but only `SELECT` on
`_sqlx_migrations` and `spatial_ref_sys`, and no `TRUNCATE`. The ingestor has
no access to `users`, `sessions`, or `watchdogs`. It has direct `INSERT` on the
four `*_state_history` tables because the triggers are `SECURITY INVOKER`;
runtime trigger functions stay exactly as migrations 0007/0011 define them.
The watchdog only reads `worker_heartbeats`, history streams, current
station rows, satellite TLEs for pass reminders (`SELECT` on `satellites`,
migration 0055; TLE lines are never returned or logged), and the tables noted
above; it writes only `watchdogs`, `alert_events`, and `alert_scan_state`. If `psql` is not installed, the scripts use a one-off
`postgis/postgis:18-3.7` client container on the host network.

Connection strings are supplied in child environments. psql and pg_dump use
scoped `PG*`/`PGPASSWORD` variables, and the role-smoke login body is a
mode-0600 file passed with `curl --data-binary @file`; no password appears in
psql, docker, or curl arguments. The API process necessarily reads
`DATABASE_URL` from its environment.

`api-server admin backfill-state` truncates and rebuilds the derived history
tables, so run it with `RF_MAINT_DATABASE_URL` (the `rf_maint` role) or the
owner role in a one-off job, never with `rf_api`. Creating an admin only needs
`users` DML, so `api-server admin create` works with `rf_api`.

## Backups

PostGIS is the system of record and SeaweedFS holds raw snapshots that may not
be re-downloadable, so both have automated backups. PostGIS has an automated
restore round-trip smoke; SeaweedFS has a documented manual restore drill.
The backup image lives in `deploy/backup/` and is based on the pinned
`postgres:18.7` client (which supplies `pg_dump`, `pg_restore`, and `psql` for
status rows), and its Docker client fallback uses the same digest-pinned
`postgis/postgis:18-3.7` image as production, so `pg_dump`/`pg_restore` and
the server cannot drift apart silently.

```bash
docker build -t rf-backup deploy/backup

# Local/CI smoke: three scratch databases (source, restore target, empty
# negative control), a seeded station, dump as rf_backup, restore,
# schema/constraints, seeded-row assertion, PostGIS/SeaweedFS backup_runs
# SUCCESS+FAILED status, error truncation/redaction, fail-open check, cleanup.
OWNER_DATABASE_URL="$OWNER_DATABASE_URL" \
  RF_BACKUP_PASSWORD="$RF_BACKUP_PASSWORD" \
  ./scripts/backup-restore-smoke.sh

# SeaweedFS volume validation: an empty/mis-mounted directory must fail before
# upload; a directory with one regular file must produce an archive.
./scripts/backup-seaweedfs-smoke.sh

# Offline S3 upload/verification checks with a fake AWS CLI: matching CRC32,
# size and checksum mismatches, multipart composite checksums, checksum-mode
# metadata, and the SeaweedFS checksum-header/checksum-mode fallback.
./scripts/backup-s3-verify-smoke.sh
```

`deploy/backup/backup-postgis.sh` runs
`pg_dump --format=custom --no-owner --schema=public --no-tablespaces
--lock-wait-timeout` as `rf_backup`, verifies the local copy or the S3
`head-object --checksum-mode ENABLED` result, and optionally pings
`BACKUP_HEALTHCHECK_URL`. S3 uploads request a full-object
`--checksum-algorithm CRC32`; the uploaded object must match the local file's
`ContentLength` and, when the endpoint stores one, its CRC32 or SHA-256
checksum. Composite multipart (`...-N`) checksums are non-comparable and are
skipped rather than false-failing a valid object. If a SeaweedFS/older endpoint
rejects the checksum header, the script retries with
`AWS_REQUEST_CHECKSUM_CALCULATION=when_required` and
`AWS_RESPONSE_CHECKSUM_VALIDATION=when_required` so AWS CLI v2 adds no default
checksum headers. If the endpoint rejects `--checksum-mode`, it retries a plain
`head-object` once and warns that verification is `ContentLength`-only. A
mismatch fails the job. Before
uploading it
reads the archive's table of contents and refuses a dump that lacks
`public._sqlx_migrations` or `public.stations`, so an empty or wrong-database
target fails at backup time rather than at restore time. A failed ping only
prints a warning; it never fails the backup, because the verified backup
already completed. Give the PostGIS and SeaweedFS jobs **separate** healthcheck
URLs, one per backup resource, so an external monitor can tell which job
stopped. `BACKUP_LOCAL_DIR` selects a local target written through a temporary
file and atomic rename; otherwise the archive is written to
`s3://$BACKUP_S3_BUCKET/$BACKUP_S3_PREFIX/rf-postgis-YYYY-MM-DD.dump`.
`deploy/backup/restore-postgis.sh` requires `RESTORE_CONFIRM=restore`, creates
the three extensions in an empty scratch database, restores with
`pg_restore --clean --if-exists --no-owner --no-acl --exit-on-error`, and runs
`scripts/check-schema.sql` and `scripts/check-constraints.sql`. It refuses a
target with existing user tables unless `RESTORE_ALLOW_NONEMPTY=1` is set, and
rejects `rf_maint` and every other runtime role as the restore user. The
restore skips ACLs so a disaster-recovery cluster does not need the roles
before the restore; run `scripts/bootstrap-db-roles.sh` afterwards. Never point
a backup or restore at a runtime role: backups use `rf_backup`, restores use an
owner/DDL role.

`deploy/backup/backup-seaweedfs.sh` archives `SEAWEEDFS_DATA_DIR` (default
`/data`) to `seaweedfs-YYYY-MM-DD.tgz` and uploads it under the
`BACKUP_S3_PREFIX` (default `seaweedfs`). Its local target uses the same
temporary-file-and-rename rule, and its S3 upload requests CRC32 and is checked
against `ContentLength` plus any comparable full-object CRC32/SHA-256 checksum;
composite multipart checksums are skipped. It refuses an
empty or mis-mounted data directory before creating the archive or pinging the
healthcheck. A tar of
a live volume is **not** a consistent snapshot: stop the SeaweedFS service or
take a volume/filesystem snapshot first, then archive the quiesced data.

Production schedules these one-shot images from **host systemd timers**, not
from Coolify scheduled tasks: a Coolify task execs into a running container,
but the backup and ingestor containers exit after each run. The units, timers,
mode-0600 env files, UTC schedule, journal logs, failure webhook, and release
checks are in [`deploy/scheduler/`](deploy/scheduler/README.md).

Operational rules:

- Keep backups in an off-host bucket or prefix separate from `rf-raw`; do not
  share the raw-snapshot credentials or lifecycle policy.
- Retain 14 daily copies plus one monthly copy per data set. The monthly
  archive is a copy of the first-of-month object under a `*-monthly/` prefix
  with a longer lifecycle rule.
- Run a restore drill every quarter into an empty scratch database and require
  both schema/constraint scripts to pass.
- RPO is 24 h for PostGIS and 24 h for SeaweedFS (daily schedule). The RTO
  target is under 4 h for PostGIS and under 4 h for SeaweedFS, measured in the
  drill.
- `/admin/slo` shows the latest SUCCESS per kind (stale after 26 h = 24 h RPO
  + 2 h tolerance) and the ten newest runs; `postgis`/`seaweedfs` is `null`
  when no SUCCESS row exists for that kind yet (even if FAILED runs do), shown
  as “Brak zapisu backupu”. `/metrics` emits
  `rf_backup_last_success_timestamp_seconds{kind}` (0 when a kind has no
  successful run) for the `RfBackupLastSuccessStale` alert.
- An external monitor alerts when the healthcheck ping stops; also verify
  object timestamps after deploy changes.

See [`deploy/coolify.md`](deploy/coolify.md#backups) for the host scheduler,
S3 lifecycle rules, and the short quarterly drill. The step-by-step procedure,
roles, evidence template, checksum verification, and failure handling are in
[`docs/runbooks/restore-drill.md`](docs/runbooks/restore-drill.md). Rehearse a
release in the separate [staging project](deploy/coolify.md#staging) before
promoting the same commit to production; staging is seeded from a sanitized
dump, never a raw production copy.

## Data ingestion

`uke-ingestor` downloads the published UKE and PLK datasets, archives raw
snapshots in S3 except Amateur snapshots, parses them, and writes stations,
channels, provenance, and reference data to PostGIS. Every snapshot gets an
`ingest_runs` row with its counts and status, so reruns skip snapshots that
already succeeded.

| Source | Dataset | Format | Content |
| --- | --- | --- | --- |
| RRL | dane.gov.pl `1070` | ZIP (XLSX) | Radiocommunication licence register. |
| Radiolink | dane.gov.pl `1066` | ZIP (XLSX) | Point-to-point radio links. |
| PWP | dane.gov.pl `940` | ZIP (XLSX) | Licence register with channel assignments. |
| Radio (`radio`) | dane.gov.pl `723` | ZIP | FM/AM broadcast stations. |
| TV (`tv`) | dane.gov.pl `994` | ZIP | DVB-T broadcast stations. |
| Amateur | dane.gov.pl `1051` | ZIP | Amateur licences, minimised to technical fields. |
| GSM | dane.gov.pl `1075` | ZIP | GSM/UMTS/LTE network sites. |
| Airport | UKE BIP | PDF | Airport and airband assignments. |
| Registries | UKE BIP | PDF | Ship, aircraft, coast, and `rlok` registries. |
| PKP | PLK BIP | XLSX | Line register and GSM-R coverage register. |
| Reference CSV | bundled | CSV | Curated PKP reference channels. |

`sources` prints the canonical download format for each source. PWP is
published as a ZIP archive (`zip`), and its parser also accepts a direct XLSX
snapshot.

The ten source rows (source, dataset, and format) are also printed by the
binary:

```bash
(cd backend && cargo run -p uke-ingestor -- sources)
```

Common commands:

```bash
# Full run: archive snapshots to S3, write PostGIS, then seed the PKP
# reference CSV. `--source <SOURCE>` ingests one source and never seeds.
make ingest

# Fetch, parse, and validate without writing to the database or S3.
make ingest-dry

# Parser and unit tests; the ignored tests need a migrated database.
make ingest-test
make ingest-test-db

# The ignored pdftotext extraction test; needs `poppler-utils` locally.
# CI installs `poppler-utils` and runs the ignored suite automatically.
make ingest-test-pdf

# End-to-end fixture run in a throwaway database. Needs `sqlx-cli` 0.9.0, a
# running PostGIS container, and `poppler-utils` when the fixtures include
# PDF sources. `.env` must use a local, query-free DATABASE_URL.
make ingest-smoke

# Re-seed the bundled reference channels only.
(cd backend && cargo run -p uke-ingestor -- seed-reference --file data/reference/pkp_channels.csv)
```

`run --all` processes RRL, Radiolink, PWP, Radio, TV, Amateur, GSM, Airport,
Registries, and PKP in that order. PKP runs last so its reference CSV can be
seeded immediately afterwards. `--fail-fast` stops at the first failing source;
without it, a failing source is reported and the remaining sources still run.

Raw snapshots are uploaded to the `S3_BUCKET` archive with their SHA-256
digest and a manifest before any derived rows are written, so the derived
data can be traced back to the exact bytes that produced it. **RODO exception:**
Amateur raw ZIPs are not archived because they contain personal data. Only
sanitized parsed records and their provenance are stored for Amateur. A failed
upload of an archived source fails that snapshot without writing derived rows.

The default cutoff is **2026-01-01** (`INGEST_CUTOFF`): older snapshots are
ignored. `--dry-run` never connects to PostgreSQL or S3, and
`--fixture-dir <DIR>` replaces discovery with a local `manifest.json` plus
fixture files, which is how parser tests and `make ingest-smoke` run without
network access. `--snapshot YYYY-MM-DD` selects one date and `--limit N`
stops after `N` rows; both snapshot-filtered and limited runs never expire
missing rows. Expiration requires a full unfiltered discovery run.
`--batch-size N` controls how many rows the writer handles per batch inside
the snapshot's single transaction, default `500` and accepted in the range
`1`–`2000` (out-of-range values are rejected); it does not change how often run
progress is flushed to `ingest_runs`. Long runs record `phase` (`DOWNLOAD`,
`PARSE`, `WRITE`, `DONE`), prepared rows, write progress, and `last_progress_at`
in `ingest_runs`; `/admin/ingest-runs` and `/admin/data-status` show them live.
Each completed run also records `rows_skipped` (rows intentionally not imported,
including validation drops under `--skip-invalid`) and `rows_deduplicated`
(source rows collapsed or grouped into unique records, not only exact
duplicates); runs recorded before migration 0018 keep `NULL` and the admin UI
renders `—`. Cellular sites stay in `network_sites` with
`site_category = 'BTS'` (or `OTHER`), and raw OpenCelliD observations stay in
`cell_sites`; `BTS_MATCH` is a derived DB-only source that rebuilds the
canonical `bts_sites` layer from both, while `network_type` continues to
distinguish GSM, LTE, NR (5G), IOT, and the other generations. GSM, PWP,
broadcast radio/TV, and airport
rows with missing coordinates import with `location = NULL` and a warning;
RADIOLINK link rows still require both endpoints and remain skipped when one is
missing. See the [ingest operations runbook](docs/runbooks/ingest-operations.md)
for the source-specific behaviour, symptom triage, stalled/stale thresholds,
benchmark criteria, rollout order, rollback, and the read-only
`scripts/verify-ingest-phase0.sql` verification query set.

The committed fixture set lives in
`backend/crates/uke-ingestor/tests/fixtures/`. Its `manifest.json` lists one
small snapshot for every source — four registry documents and the two PKP
workbooks — using the same `source`, `dataset_id`, and `filename` fields that
`--fixture-dir` reads. `rrl_removed.zip` is the reduced RRL snapshot used by
the expiration/reappearance acceptance test and is intentionally absent from
the manifest. Regenerating rewrites tracked files, so it is gated behind an
explicit variable:

```bash
# Warning: rewrites the tracked files under tests/fixtures/.
(cd backend && REGENERATE_FIXTURES=1 cargo test -p uke-ingestor --test fixtures -- --ignored regenerate_fixtures)
```

For a live discovery/parse check that never writes to PostgreSQL or S3, run a
single source at a published date:

```bash
(cd backend && cargo run -p uke-ingestor -- run --source rrl --snapshot 2026-09-30 --dry-run)
(cd backend && cargo run -p uke-ingestor -- run --source radiolink --snapshot 2026-09-30 --dry-run)
(cd backend && cargo run -p uke-ingestor -- run --source gsm --snapshot 2026-09-30 --dry-run)
```

The live dry-run reports row counts, not channel counts; channel counts are
verified by the acceptance database test.

PDF sources (Airport and Registries) require `pdftotext` from
`poppler-utils` and the `timeout`/`head` commands from coreutils; the
`Dockerfile.ingestor` runtime image installs Poppler and Debian's coreutils
provides both commands. PDF input and output files are created under
`INGEST_TEMP_DIR`, and `head -c` bounds the extracted text while `pdftotext`
runs. The
`extracts_text_with_pdftotext` integration test is ignored by default because a
local host may not have `poppler-utils`; run it with `make ingest-test-pdf`
after installing `poppler-utils` on the host. CI installs it and runs the
ignored ingestor suite, which includes that test
(`.github/workflows/ci.yml`). Amateur
data follows RODO minimisation: the parser reads only an allowlist of technical
fields (callsign, city, club coordinates, frequencies, power, emission), and
applicant/end-user names, street/house addresses, and station numbers are never
parsed or kept in `station_sources.raw`. Club records carry their published
coordinates; individual records have none. Since the source ZIP contains
personal data, it is the RODO exception to the general raw-archive rule and is
never persisted to S3; only sanitized parsed records and provenance remain. UKE
datasets are **CC BY 4.0** and must be attributed to UKE with a link to the
dataset; PKP/PLK rows keep their own attribution.

RRL one-time re-insert: a historical change to RRL raw-JSON/typed-cell handling
altered `source_row_hash` for affected rows. Affected rows are `station_sources`
rows whose RRL raw JSON contains at least one typed XLSX cell (numeric or date),
because the typed-cell serialization changed `source_row_hash`; rows with only
text cells are unaffected. The first successful RRL re-ingest after that change
therefore re-inserts the affected `station_sources` rows once. This is expected,
needs no manual migration, and later ingests are idempotent.

For `make ingest-smoke`, `DATABASE_URL` must point to local Compose PostGIS
(`localhost` or `127.0.0.1`, port `5432`, user `rf`) and must not contain a
query string. The script rejects query parameters so they cannot override its
validated throwaway database target.

There is no scheduler inside the binary. Run it from an external scheduler —
for example the monthly host systemd timer described in
[`deploy/scheduler/`](deploy/scheduler/README.md) and
[`deploy/coolify.md`](deploy/coolify.md) — and inspect `ingest_runs` plus the
container logs for failures. Out of scope for the regulatory ingestor: APRS
(handled by the live workers), Signal Wiki, Uniden exports, and device registry 53.

Ingestion-specific environment variables:

| Key | Purpose |
| --- | --- |
| `INGEST_USER_AGENT` | User agent sent to publishers; set a contactable value in production. |
| `INGEST_CUTOFF` | Earliest snapshot date to ingest, default `2026-01-01`. |
| `INGEST_TEMP_DIR` | Scratch directory for downloads and extraction, default under the system temp directory. |
| `INGEST_HTTP_TIMEOUT_SECS` | Per-request HTTP timeout, default `60`. |
| `INGEST_MAX_RETRIES` | Retries for transient HTTP failures, default `3`. |
| `INGEST_MAX_DOWNLOAD_BYTES` | Maximum size of one downloaded payload, default `268435456` (256 MiB). |
| `INGEST_MAX_UNCOMPRESSED_BYTES` | Maximum combined uncompressed size of ZIP entries, default `536870912` (512 MiB). |
| `INGEST_MAX_PDF_BYTES` | Maximum PDF input size, default `67108864` (64 MiB). |
| `INGEST_MAX_PDF_OUTPUT_BYTES` | Maximum extracted PDF text size, default `33554432` (32 MiB). |
| `INGEST_PDF_TIMEOUT_SECS` | Per-document `pdftotext` timeout, default `60`. |

The five size/time limits protect the ingestor from OOM and runaway extraction
when a publisher serves an unexpectedly large or hostile file. A snapshot that
exceeds any limit fails with an error before its derived rows are written, so
the run is never left with a partial snapshot. ZIP limits are enforced per
entry and on the running uncompressed total before memory is allocated, and
downloads are streamed and checked against `Content-Length` as well as the
actual number of bytes received.

## Worker runtime

`worker-runtime` is one shared image that selects exactly one source per process
with `WORKER_SOURCE`. It reads the source policy from `source_catalog` for every
source. Auto-bulk sources enforce the fetch budget and conditional GET
(`ETag`/`Last-Modified`); the `repeaterbook` source is the manual-inbox worker
and does no HTTP fetch. Every source records `worker_heartbeats`,
`worker_runs`, and `source_freshness`. An intentional fetch-budget or gate
skip is recorded as status `SKIPPED` with no `last_error` and does not advance
`last_success_at`; it is not treated as a failed or degraded run. External data
never writes the regulatory `stations`/`network_sites` tables.

| `WORKER_SOURCE` | Source key | Cadence | Content |
| --- | --- | --- | --- |
| `repeaterbook` | `REPEATERBOOK` | 5 min | Manual-inbox RepeaterBook imports. |
| `radioid` | `RADIOID` | Daily | RadioID callsign directory. |
| `uke-hotspots` | `UKE_HOTSPOTS` | 30 days | UKE JST hotspots (February 2026 snapshot), `external_sites` category `HOTSPOT`. |
| `uke-telecom-operators` | `UKE_TELECOM_OPERATORS` | 7 days | UKE telecom-operator register; removed entries stay with status `removed`. |
| `uke-unlicensed-equipment` | `UKE_UNLICENSED_EQUIPMENT` | 30 days | UKE unlicensed-equipment register; the ZIP is about 273 MB and contains base-station conditions, not a product catalogue. |
| `uke-siib-broadband` | `UKE_SIIB_BROADBAND` | 365 days | SIIS 2020 broadband nodes, archival only. The first non-304 run downloads the 1.15 GB archive and imports only `2020/infrastructure_node_view.csv`. Failures retry hourly (up to 4 attempts/day); normal cadence is yearly. |
| `uke-numbering` | `UKE_NUMBERING` | 7 days | UKE numbering plans from 14 DataTables JSON categories; each run is all-or-nothing. |
| `uke-dab` | `UKE_DAB` | 30 days (24-hour fetch retry) | UKE DAB+ permit snapshot from dane.gov.pl dataset 723 (`pozwolenia_dab_{r,h}`) into `broadcast_networks`/`broadcast_multiplexes`/`broadcast_sites`/`broadcast_transmitters` and append-only transmitter history. Merges `_r` and `_h` by validity, keeps regular and experimental rows, and never infers EId/SId/ONID/NID/TSID/LCN. CC BY 4.0, key-free; the worker checks the monthly resource list on its monthly run, downloads only a changed ZIP (`daily_budget=4`), and retries a failed fetch after 24 hours. Data stay in `broadcast_*` and never write UKE `stations`/`network_sites`. |
| `uke-dvb` | `UKE_DVB` | 30 days (24-hour fetch retry) | UKE DVB-T/T2 permit snapshot from dane.gov.pl dataset 994 (`pozwolenia_ntc_{r,h}`) into the same `broadcast_*` tables and append-only transmitter history. Merges `_r` and `_h` by validity, keeps regular/local/cross-border/experimental decisions, stores MUX8 as VHF 7 MHz `DVB-T/T2`, and never infers ONID/NID/TSID/SID/LCN/EId. CC BY 4.0, key-free; the worker runs monthly, downloads only a changed ZIP (`daily_budget=4`), and retries a failed fetch after 24 hours. 5G Broadcast rows are stored but excluded from the DVB API/MVT/UI; data stay in `broadcast_*` and never write UKE `stations`/`network_sites`. This is deliberately separate from the legacy `uke-ingestor` TV dataset 994 import into regulatory `stations`. |
| `pzk-repeaters` | `PZK` | Daily (1 h retry) | PZK all-mode Poland repeater snapshot. Keeps only visible, non-deleted rows with a Polish callsign prefix (`SP`/`SQ`/`SR`/`SN`/`SO`/`HF`/`3Z`) inside the Poland bbox `48.9,14.0,55.0,24.3`; decodes the `mode` bitmask (4 FM, 32 D-STAR, 256 ATV, 1024 DMR, 2048 P25, 4096 C4FM, 8192 TETRA, 16384 M17) and the `status` bitmask (1 on_air, 2 off_air, 4 unknown, 8 testing, 16 building, 32 planned). Stores integer Hz and signed `rx - tx`, uses a locator fallback, and keeps a no-point row as `LOW` rather than dropping it. PZK `notes` may contain emails and are never copied into `raw`. **Private/non-commercial only**: no public export or monetisation; disable PZK and remove its map layer if the deployment becomes public or commercial. Data stay in `amateur_*` and never write UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `brandmeister-talkgroups` | `BRANDMEISTER_TALKGROUPS` | 7 days | BrandMeister `/v2/talkgroup` object map (`{tgid: name}`) only; never devices, hotspots, coordinates, or the existing live BrandMeister layer. Rejects a snapshot below 1,000 unique talkgroups or half of the stored catalog. About 1,851 talkgroups; opt-outs are checked before every upsert. Data stay in `amateur_*` and never write UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `allstar-nodes` | `ALLSTAR` | 6 hours (1 h retry) | AllStarLink **AllMon only** (`allmondb.php`), filtered to Polish callsign prefixes (`SP`/`SQ`/`SR`/`SN`/`SO`/`HF`/`3Z` plus a district digit). About 66 nodes; the free-text location is kept as text and never geocoded. **Never fetch `gennodes.php`; store no IP addresses**, and do not invent coordinates. Rejects a snapshot below 30 Polish nodes or half of the stored catalog; opt-outs are checked. Data stay in `amateur_*` and never write UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `m17-reflectors` | `M17` | Daily (1 h retry) | M17 Project `M17Hosts.json` reflector directory, accepted only when `_metadata.license` is CC BY 4.0 and the attribution credits DVRef. About 234 reflectors (3 PL); public designator/name/modules/port/country/sponsor metadata only, with the public DNS hostname when present; raw IPv4 addresses are never stored or served, and there are no coordinates. Rejects a snapshot below 100 reflectors or half of the stored catalog; opt-outs are checked. Data stay in `amateur_*` and never write UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `osm-overpass` | `OSM` | 7 days (1 h retry) | OpenStreetMap communication infrastructure from 16 voivodeship Overpass requests, clipped to Poland. Tries `overpass-api.de`, then the dresel Europe, VK Maps, and Private.coffee mirrors on 429/502/503/504 or network errors; `overpass.kumi.systems` is deliberately not used because it aliases the Private.coffee backend. Rows use `external_sites` categories `TOWER`/`ANTENNA`/`BTS`/`REPEATER`/`OTHER`, source `OSM`, ODbL 1.0 attribution, and never write `external_site_channels`. Failures retry hourly; success returns to the weekly cadence. |
| `ourairports` | `OURAIRPORTS` | Daily | OurAirports public-domain airports, runways, navaids, and voice frequencies for Poland. One run fetches four CSVs, reserves one budget slot, converts feet/metres and kHz/MHz to metres/hertz, and only prunes complete snapshots. |
| `celestrak` | `CELESTRAK` | 6 hours | CelesTrak GP CSV/OMM for the `active`, `amateur`, `weather`, and `stations` groups. One budget reservation covers four requests; TLE lines stay nullable because six-digit NORAD objects have no TLE representation. A repeat 403 “has not updated” is a skip, not a failure; 5xx pauses requests for at least 15 minutes. |
| `satnogs` | `SATNOGS` | Daily | Full SatNOGS satellite and transmitter snapshots, joined by NORAD ID then `sat_id`. CC BY-SA 4.0 with attribution; transponders are soft-pruned only on complete snapshots of at least 4,000 rows and 50% of the current catalog. |
| `noaa-swpc` | `NOAA_SWPC` | 5 min | NOAA SWPC space-weather products from `https://services.swpc.noaa.gov/`: Kp, solar wind/IMF, X-ray, proton flux, R/S/G scales, alerts, F10.7/solar cycle, Dst, and the numeric D-RAP HAF grid. Public domain, key-free, no secrets; attribute NOAA SWPC (“Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.”). One budget unit per run (`daily_budget=350`). Data stay in `space_weather_*` tables and never write UKE `stations`/`network_sites`. |
| `gios-air-quality` | `GIOS` | 1 hour | GIOŚ EKOINFONET active air-quality stations (about 288) and the current AQ index on the 0–5 scale (0 best, 5 worst) plus per-pollutant sub-indices. CC BY 4.0, key-free, no secrets; attribute “Źródło danych: GIOŚ - EKOINFONET”. The hourly sweep fetches the active station list and each station's index at most once per hour (`daily_budget=24`). Data stay in `env_stations`/`env_current` and never write UKE `stations`/`network_sites`. |
| `sipam-maritime` | `SIPAM` | 30 days (1 h retry) | Official Polish maritime zones, ports/roadsteads/marinas, wrecks, restricted/traffic/safety zones, cable/pipeline permits, and offshore wind farms from the `ogc.sipam.gov.pl` WFS across 14 layers (about 1,944 features in the 2026-12-06 probe). CC BY 3.0 PL, key-free, `HIGH` confidence. Requests `srsName=EPSG:4326`, paginates with `count`/`startIndex`, rejects the HTML host trap, and stores factual identifiers, names, codes, dates, status, dimensions, and geometry only: SIPAM `description`, `comments`, `notes`, and `additional_description` are CC BY-NC-SA and are never stored or served. A failed layer leaves its rows and prune untouched; a complete layer is pruned only above 50% of current. Data stay in `external_maritime_features`. |
| `emodnet-bathymetry` | `EMODNET_BATHY` | 90 days (1 h retry) | EMODnet DTM 2024 depth contours (`emodnet:contours`, Baltic bbox `13.5,53.0,20.0,55.5`) as EPSG:4326 `LineString`s with integer `elevation_m`; 27 contours in the probe. CC BY 4.0, key-free. The stored attribution includes **“Not for navigation.”** and the API, popup, legend, and docs repeat it. A run needs at least 20 contours; prune only on a complete snapshot above 50% of current. Data stay in `external_bathymetry_contours`. |
| `emodnet-seabed-habitats` | `EMODNET_HABITATS` | 90 days (1 h retry) | EMODnet Seabed Habitats EUSeaMap 2025 EUNIS 2019 (800 m), layer `emodnet_view:eusm2025_eunis2019_800`, Polish Baltic bbox `14.2,53.8,19.0,54.9`; 410 modelled `MultiPolygon`s in the probe. CC BY 4.0, key-free; `MEDIUM` confidence because the map is modelled, not surveyed. The HELCOM layer is never requested because its sampled geometry was null. A run needs at least 300 polygons; prune only on a complete snapshot above 50% of current. Data stay in `external_seabed_habitats`. |
| `emodnet-human-activities` | `EMODNET_HA` | 7 days (1 h retry) | Four selected EMODnet Human Activities layers: `windfarms` (26 Polish points), `windfarmspoly` (7 polygons), `pipelines` (17 lines), and `portlocations` (6 ports), each fetched completely with its own country CQL filter. CC BY 4.0, key-free, `MEDIUM` confidence. Before enabling a layer, read its GeoNetwork metadata: EMODnet general terms are CC BY 4.0 “unless indicated otherwise”, and a layer with a different originator licence must be disabled individually. Only factual attributes are stored (`name`, `status`, `power_mw`, `n_turbines`, `area_sqkm`, `length_m`, `year`, `dist_coast`, `operator`); `notes` and place free text are dropped. Per-layer minimums and 50% guards apply; a failed layer keeps its rows. Data stay in `external_maritime_features` with `source='EMODNET_HA'` and never merge into SIPAM rows. |
| `c13-atlas` | `RIPE_ATLAS` | Daily (1 h retry) | RIPE Atlas Poland probe directory (`https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500`) fetched as two 500-row pages into `infra_atlas_probe`. The 2026-12-06 snapshot had 831 probes: 285 connected, 45 disconnected, 398 abandoned, 80 written off, and 23 never connected, with 14 connected anchors. The worker validates `count`/`results` and every positive `id`, rejects more than two pages (1,000 rows), requires at least 500 rows and half of the current catalog, aborts without partial writes on a short/empty/schema-drift response, and retries 429/5xx three times with backoff. Coordinates are the published approximate/obfuscated points stored with `precision='obfuscated'`; null geometry stays NULL and is never mapped or derived. Absent probes are marked `active=false`, never deleted. Owner `description` and address text are never parsed or stored. RIPE Atlas Service Terms v3.5: research/non-commercial use, attribution `RIPE Atlas, RIPE NCC`; commercial use requires prior RIPE NCC permission. Probes only, never measurements or results. Data stay in `infra_atlas_probe` and never write UKE/C11/C8a/C12a tables. |
| `geonames-cities-europe` | `GEONAMES` | 7 days | Official GeoNames `cities15000.zip` (CC BY 4.0, key-free) into `network_cities`/`network_city_external_refs` filtered to `geo_countries.in_scope`; allowlisted columns only, ≥500 valid cities per complete snapshot, soft-delete only `GEONAMES` rows absent from a successful snapshot. Cache key `geonames:cities15000`, 304/hash skip, one `reserve_budget`/run, `RequestCap` 4. Never writes UKE/C11/C8a/C12a tables. |
| `c13-peeringdb` | `PEERINGDB` | Daily snapshot | Nine official daily snapshots `https://public.peeringdb.com/{fac,ix,org,net,carrier,netfac,netixlan,carrierfac,ixfac}-0.json` (no API key; AUP research/non-commercial, no bulk pass-on) into `network_operators`/`network_facilities`/`network_ixps` and relations, filtered to Europe; allowlisted fields only, no contacts/addresses/IP/raw; offline fallback `PEERINGDB_SNAPSHOT_DIR` (files from `peeringdb-py`); atomic full snapshot with `verify_snapshot_fail_atomic`; cache keys `peeringdb:{object}:0`, one `reserve_budget`/run, `RequestCap` 27. |
| `osm-network-routes` | `OSM` | 7 days (1 h retry) | Wave 7 routes/landing stations from one Europe-wide Overpass POST (`communication=line`, `telecom=cable_landing_station`); ODbL 1.0, UA `rf-platform-osm-network/0.1`, `RequestCap` 3, POST conditional-cache exception with key `osm-network-routes:overpass:europe:{endpoint_alias}` and body-hash skip; allowlisted tags only (no `contact:*`/phone/email/website/people/raw); unmatched landings only when an active gated city is within 5 km, segments snap airports/cities within 15 km; atomic rollback, soft-delete only `OSM`. |
| `emodnet-ha-cables` | `EMODNET_HA` | 7 days (1 h retry) | Six EMODnet Human Activities WFS cable layers (`bshcontiscables` DE, `cicacables` ES, `shomcables` FR, `sigcables` FR, `maltacables` MT, `ukfibrecables` UK); CC BY 4.0 with originator per layer, UA `rf-platform-emodnet-cables/0.1`, `count=100`/`startIndex`, `RequestCap` 360, keys `emodnet_ha_cables:{layer}:page:{start_index}`; all six layers fetched before one atomic commit; partial failure preserves prior rows and skips audit/prune; allowlisted fields only, no contacts/notes/raw. |
| `worldbank-bandwidth` | `WORLD_BANK_BANDWIDTH` | retired (offline archive only) | Legacy World Bank Indicators API v2 worker retired by migration 0069: API v2 currently returns only Africa Development Indicators 1960–2012 with empty `countryiso3code`, zero in-scope rows. Historical 2000–2008 data (World Bank DataBank WDI Database Archives, CC BY 4.0) is imported only through offline `network-bandwidth-import`; the app must not run a live poll. |
| `itu-datahub-bandwidth` | `ITU_DATAHUB_BANDWIDTH` | manual/yearly offline | No worker app: import official ITU DataHub CSV (`codesid=242`; series 242 `International bandwidth usage, in Mbit/s` → `IT.NET.BNDW`/`Mbps`, and 451 per inhabitant → `IT.NET.BNDW.PC`/`bps_per_user`, years 2000–2025, 45 in-scope countries, CC BY-NC-SA 3.0 IGO) with `network-bandwidth-import --source ITU_DATAHUB_BANDWIDTH --format itu-csv --file <export.csv> --dry-run`, then without `--dry-run`. |
| `cloudflare-radar` | `CLOUDFLARE_RADAR` | Daily (1 h retry) | Cloudflare Radar `annotations/outages`, `quality/iqi/summary`, `http/timeseries` (7d, CC BY-NC 4.0, non-commercial sample of the Cloudflare network); token only from env `CLOUDFLARE_RADAR_API_TOKEN` (Coolify secret); missing token ⇒ zero HTTP, zero writes, and a `SKIPPED` heartbeat/run; keys `cloudflare_radar:{outages,quality_iqi,http_timeseries}`, one `reserve_budget`/run, `RequestCap` 9, conditional GET/304, bearer via shared `http_cache` helper, no token/body in `fetch_cache`/logs. |
| `network-history-snapshot` | — (DB-only, `source_key=NULL`) | Daily | Wave 7 history: snapshots/diffs (9 entity types), 13 trend metrics, watchlist alerts `NETWORK_CHANGE` via existing dispatcher, retention `HISTORY_RETENTION_DAYS` default 730; no HTTP/fetch_cache/budget, no `source_freshness` or `network_import_runs` writes, reports via `worker_heartbeats`/`worker_runs`; explicit allowlist exception. |
| `bts-matcher` | `BTS_MATCH` | 1 hour | DB-only derived BTS canonical layer. Reads UKE `network_sites` (`site_category='BTS'`), active OpenCelliD `cell_sites`, the active admin `bts_operator_mnc_aliases` map, and the active admin `bts_match_overrides` review decisions, matches by operator/technology/distance, and rebuilds `bts_sites`/`bts_site_members` while maintaining `bts_site_aliases` in one transaction. A `MATCH` override pins a cell to a chosen UKE site (`match_method='manual_override'`); `LEAVE_CELL_ONLY` keeps it OpenCelliD-only; a missing target is skipped. Writes only the derived tables plus its own `worker_heartbeats`/`worker_runs`/`source_freshness`; never writes the raw UKE/OpenCelliD rows, the operator alias map, or the overrides. No HTTP, no `OPENCELLID_API_KEY`, no secrets. |
| `opencellid` | `OPENCELLID` | Daily (1 h retry) | OpenCelliD Poland MCC 260 country export (`https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz`, token-gated) into `cell_sites`; at most two file downloads per day. The token comes only from `OPENCELLID_API_KEY`, and the real URL, token, and error URL are never logged or stored in `fetch_cache`/`raw`; conditional requests use the redacted key `opencellid:mcc:260`. The worker reads its endpoint from the `worker_catalog` row; `source_catalog.bulk_source_url` is only a test/ops override. The production export is headerless and the 2026 export mixes 14-column rows with 13-column rows that omit the deprecated trailing `averageSignal`; the parser accepts an optional exact header, pads the 13-column variant only when its coordinates are usable, and filters to MCC 260. Coordinates are published estimates: values outside the Poland envelope keep `location=NULL` and are never mapped or derived. A run requires at least 25,000 valid rows and 50% of the current active count, batch-upserts in one transaction, marks absent cells `active=false` instead of deleting them, and keeps two years of retention. 401/429 gate the next attempt until the next day; the local two-download budget resets at UTC midnight; 5xx is attempted up to three times (two retries); a 304 skips writes but still consumes one of the two daily budget reservations. CC BY-SA 4.0 with the exact attribution on every row; data stay in `cell_sites` and never write UKE/C11/C8a/C12a/C13a tables. The export covers only 18 months; about 1.6M logical cells exist all-time, an observed 2024 Poland export was about 96,348 rows, and the 2026-12-07 export had 107,795 rows; 38,274 were 14-column and the 13-column remainder is recovered by padding the omitted trailing `averageSignal`. |
| `openaip` | `OPENAIP` | Daily (gated) | OpenAIP Poland airports, navaids, and airspaces. The source is **disabled** and `license_status='pending'` (CC BY-NC 4.0); the worker refuses to run until legal approval. Do not deploy an OpenAIP worker app. |
| `lorawan-gateways` | `LORAWAN` | 3 hours (gated) | Packet Broker Mapper LoRaWAN gateways within a 500 km circle around central Poland, clipped to the national bbox. The worker scrubs `administrativeContact` and `technicalContact` before storing raw data and infers `frequency_plan='EU_863_870'` with source `inferred_pl` for rows inside the bbox; the upstream API publishes no frequency plan. The source is **disabled** and `license_status='pending'` because Packet Broker Mapper has no explicit data-reuse licence (its OpenAPI metadata is Apache-2.0 only). Written permission must be recorded from `ops@packetbroker.net` before flipping the row to enabled/approved. The worker exits before any network request while gated, and no API/MVT row is exposed. Do not deploy a LoRaWAN worker app while pending. |

The `DVREF` source and its `dvref-ysf` worker row are seeded `enabled=false`;
there is no DVRef `WORKER_SOURCE` and no DVRef app in C8a. Do not implement or
deploy one until a licensed `DVREF_CALLSIGN` and a DVRef contact are configured
and the source is flipped to enabled. Never invent a callsign. DVRef rows and
the `Reflector data provided by DVRef` attribution stay absent until then; the
network catalogue may list DVRef as pending.

The NOAA SWPC worker polls with per-product due times backed by
`space_weather_feed_state`: fast products every 300 s (1-minute Kp, scales,
alerts, solar-wind and F10.7 summaries, latest X-ray/flares, D-RAP text),
medium products every 900 s (3-hour Kp, Kp forecast, 1-day X-ray/proton), slow
products every 3600 s (1-minute wind/IMF), and daily products every 86400 s
(F10.7 30-day, solar cycle, Dst). It uses conditional GET and reserves one
budget unit per run (`refresh_interval_secs=300`, `daily_budget=350`). The
source-level `stale_after_secs=1800` is the catalog default; each product's
`space_weather_feed_state.stale_after_secs` is three missed intervals (900 s
for fast products, 2700 s medium, 10,800 s slow, 259,200 s daily). The worker
keeps the last good snapshot when one product fails. D-RAP values are the
Highest Affected Frequency for 1 dB vertical absorption in MHz, not absorption
dB. If SWPC moves a product path or changes a
response shape, the worker fails that product loudly (404/schema/range error),
records it in `space_weather_feed_state`, and leaves the old rows visible as
stale; do not paper over it with empty writes. The operational procedure is in
[`deploy/coolify.md`](deploy/coolify.md#worker-runtime-runbook).

Run one source once, or run the service form and repeat on the source interval:

```bash
# One pass; no scheduler. S3_* is required because the image always builds the
# manual-import store, even when the selected source does not read it.
DATABASE_URL=... S3_ENDPOINT=... S3_REGION=... \
  S3_ACCESS_KEY=... S3_SECRET_KEY=... S3_BUCKET=... \
  WORKER_SOURCE=uke-hotspots cargo run --manifest-path backend/Cargo.toml -p worker-runtime -- run --once

# Service form: repeat on the source interval until stopped.
WORKER_SOURCE=uke-numbering cargo run --manifest-path backend/Cargo.toml -p worker-runtime -- run
```

In Coolify, deploy one Docker-image application per `WORKER_SOURCE` with the
shared `S3_*` environment and the role-appropriate `DATABASE_URL`: legacy
workers use `rf_worker`; network workers (`geonames-cities-europe`,
`c13-peeringdb`, `osm-network-routes`, `emodnet-ha-cables`,
`cloudflare-radar`, `network-history-snapshot`) use
`rf_network_worker`; `rf-bts-matcher` keeps `rf_bts_matcher`; live workers
keep `rf_live`. No source API key or secret is needed for the key-free
workers. Set `ports_exposes=8080` (unused), no
domain or healthcheck, one replica, and restart always. Use the API's
manual-import `S3_*` values; the worker apps share that bucket/credentials
unless a dedicated worker credential is provisioned. `S3_*` values are runtime
secrets and must never be baked into the image or CI. Deploy migration `0062`
first, then the API/frontend release, then the deployable Phase B/C/F worker apps
(including `rf-bts-matcher` with `WORKER_SOURCE=bts-matcher` — the
DB-only derived matcher, image-only, key-free, no `OPENCELLID_API_KEY`). Deploy
`rf-noaa-swpc-worker` with `WORKER_SOURCE=noaa-swpc`,
`rf-gios-air-quality-worker` with `WORKER_SOURCE=gios-air-quality`,
`rf-uke-dab-worker` with `WORKER_SOURCE=uke-dab`, and
`rf-uke-dvb-worker` with `WORKER_SOURCE=uke-dvb` after the API and frontend so
the propagation, air-quality, and broadcast data can render against a reachable
source; none needs a source API secret. Deploy
`rf-pzk-repeaters-worker` with `WORKER_SOURCE=pzk-repeaters`,
`rf-brandmeister-talkgroups-worker` with
`WORKER_SOURCE=brandmeister-talkgroups`,
`rf-allstar-nodes-worker` with `WORKER_SOURCE=allstar-nodes`, and
`rf-m17-reflectors-worker` with `WORKER_SOURCE=m17-reflectors` only after the
API and frontend release; none needs a source API secret. Deploy PZK only while
this deployment remains private/non-commercial. Do not deploy a DVRef app.
Deploy the four C12a maritime workers after the API/frontend release:
`rf-sipam-maritime-worker` (`WORKER_SOURCE=sipam-maritime`),
`rf-emodnet-bathymetry-worker` (`WORKER_SOURCE=emodnet-bathymetry`),
`rf-emodnet-seabed-habitats-worker`
(`WORKER_SOURCE=emodnet-seabed-habitats`), and
`rf-emodnet-human-activities-worker`
(`WORKER_SOURCE=emodnet-human-activities`). They are key-free and need no
source API secret. **Do not deploy EFIS or GFW apps**: both sources stay
`enabled=false, license_status='pending'`, and C12a has no `efis-spectrum` or
`gfw-fishing` code path. After the maritime workers' first runs, confirm about
1,944 SIPAM rows across 14 datasets, 27 `external_bathymetry_contours`, 410
`external_seabed_habitats`, and 56 EMODNET_HA rows (26 wind-farm points, 7
wind-farm polygons, 17 pipelines, 6 ports). Confirm the maritime API and six
default-off map layers render, bathymetry shows **not for navigation**, SIPAM
`attributes` contain none of `description`/`comments`/`notes`/
`additional_description`, and UKE `stations`/`network_sites`, C11
`broadcast_*`, and C8a `amateur_*` counts are unchanged.
Deploy `rf-c13-atlas-worker` with `WORKER_SOURCE=c13-atlas` after the
API/frontend release; it is key-free and needs no source API secret. Deploy
`rf-geonames-cities-europe-worker` (`WORKER_SOURCE=geonames-cities-europe`) and
`rf-c13-peeringdb-worker` (`WORKER_SOURCE=c13-peeringdb`) after the Wave 6
migration `0062` and API/frontend release: both are key-free (no source API
secret), use the least-privilege `rf_network_worker` role for `network_*`
writes, and PeeringDB is used under its AUP (research/non-commercial, no bulk
pass-on).
PeeringDB can also be imported offline with `PEERINGDB_SNAPSHOT_DIR` after a
`peeringdb-py` export. Offline reference imports use the one-off
`network-ref-import` CLI (`DATABASE_URL=<owner>`; no secrets in repo/CI); the
binary is not baked into the `worker-runtime` image, so run it from a checkout
with `(cd backend && cargo run -p worker-runtime --bin network-ref-import -- …)` or copy a
`(cd backend && cargo build --release -p worker-runtime --bin network-ref-import)` binary to a
one-off owner-connected job.
After the first Atlas run, confirm 831 `infra_atlas_probe` rows (285
connected, 45 disconnected, 398 abandoned, 80 written off, 23 never connected,
14 connected anchors) and `active=831` with `precision='obfuscated'`. The
2026-12-06 live snapshot had geometry for every probe, but null geometry is
valid and must stay unmapped. Confirm `/api/infra/v1/sources` lists
`RIPE_ATLAS` enabled/approved with `RIPE Atlas, RIPE NCC`; the network sources
endpoint lists `PEERINGDB`/`GEONAMES`/`GHSL_UCDB`/`EUROSTAT_GISCO`/`WIKIDATA`/
`OSM` as active with zero rows until their own import runs, the JSON list
defaults to connected/PL, the
default-off `atlas_probes` MVT and **RIPE Atlas probes** layer render, and UKE
`stations`/`network_sites`, C11 `broadcast_*`, C8a `amateur_*`, and C12a
maritime counts unchanged.
Create `rf-opencellid-worker` with `WORKER_SOURCE=opencellid` only after this
branch is merged and the API/frontend release is live. It needs a scoped
`OPENCELLID_API_KEY` in the worker app environment; never put the token in CI,
the repository, the image, logs, `fetch_cache`, or the database. The worker
reads `file=260.csv.gz`, allows at most two downloads per day, and keeps the
last good snapshot when the export is short (below 25,000 valid rows or half of
the current active count), unauthorised, or rate limited. It reads the endpoint
from the admin-visible `worker_catalog` row; `source_catalog.bulk_source_url`
is only a test/ops override. After the first successful run record the actual
`cell_sites` count;
the 18-month export has been observed at about 96,348 rows in 2024, while about
1.6M logical cells exist all-time; the 2026-12-07 live export had 38,274 valid
rows, so the 25,000-row floor is deliberately conservative. Confirm the radio/MNC distribution, that `active` rows have
`precision` exposed as `estimated` through the API with `range_m`/`samples`,
and that null-location rows stay detail-only and unmapped. Confirm the
default-off `cell_sites` MVT renders above zoom 10, the `/bts` page shows the
canonical BTS layer, and the raw **Stacje bazowe (OpenCelliD)** layer shows the
exact CC BY-SA 4.0 attribution and estimated-position caveat; and UKE
`stations`/`network_sites`, C11 `broadcast_*`, C8a `amateur_*`, C12a maritime,
and C13a `infra_atlas_probe` counts are unchanged.
After the GIOŚ worker's first run,
confirm about 288 rows in `env_stations`, current `aqi` rows in `env_current`,
and data in the environment API and the default-off `air_quality` map layer,
and confirm the UKE `stations`/`network_sites` counts did not change. After the
UKE DAB+ worker's first run, confirm about 99 `broadcast_sites` and 17
`broadcast_networks` for `UKE_DAB`, current transmitters, and unchanged UKE
`stations`/`network_sites` counts. The first DAB run after the C11b
shared-engine update may report about 105 changed and append a one-time
history backfill as the canonical row hash becomes content-complete; this is a
hash migration, not a source data change. After the UKE DVB-T/T2 worker's first run,
confirm about 632 stored `broadcast_sites` (629 DVB-visible after the 5G
exclusion) and 13 visible `broadcast_networks` for `UKE_DVB` (14 stored
including the 5G experiment), 650 stored current transmitters (647
DVB-visible), no 5G rows in the DVB API/MVT, and unchanged UKE
`stations`/`network_sites` counts. After the four amateur workers' first runs,
confirm about 647 PZK nodes (646 geolocated: 608 `HIGH` and 38 `MEDIUM`, plus
one `LOW` row without a point), 1,851 BrandMeister talkgroups, 66 AllStar
nodes, and 234 M17 reflectors (3 PL). Confirm the `amateur_*` API, the
default-off **Repeatery społecznościowe** (`amateur_nodes`) map layer, and the
`Sieci amatorskie` tab render with the exact attributions; DVRef has no data,
no attribution, and no app. UKE `stations`/`network_sites` and C11
`broadcast_*` counts must stay unchanged. The DAB API, DAB UI, and `UKE_DAB` counts must stay unchanged. IMGW
weather/hydrology is not part of this
release and remains deferred pending its CC BY-NC-ND legal review. The image
deploy workflow does not patch these app UUIDs. Do not deploy a `rf-lorawan-worker` app while
`LORAWAN` is `enabled=false` and `license_status='pending'`; once written
permission is recorded and the row is flipped, deploy it from the same image
with `WORKER_SOURCE=lorawan-gateways`. See
[`deploy/coolify.md`](deploy/coolify.md) for the complete list.

## Warstwa sieciowa Europy — Wave 6

Wave 6 (17 zadań) dodaje europejską warstwę sieciową: miasta, granice
administracyjne, obiekty (centra danych/kolokacja), punkty wymiany (IXP) i
operatorów. Schemat to migracje `0060`–`0062` i wersja 62 (historyczny
`schema 62`, `EXPECTED_SCHEMA_VERSION = 62`); polityka cache HTTP nie dodaje migracji i
ponownie używa `0021_fetch_runtime.sql`. Pełny runbook operatorski (bramki,
komendy, atrybucje, RODO, soft-delete, troubleshooting): [`docs/runbooks/network-data.md`](docs/runbooks/network-data.md).

**API i UI.** Chronione sesją endpointy JSON (current-only; `as_of` → `400`;
bramka `enabled AND license_status='approved'`; bez `raw`/kontaktów/PII):
`GET /api/infra/v1/network/{sources,cities,cities/{id},facilities,ixps,operators}`
oraz `GET /api/v1/analytics/network`; MVT
`GET /api/v1/map/tiles/{network_cities,network_city_boundaries,network_facilities,network_ixps}/{z}/{x}/{y}.mvt`.
Lazy strona `/network` (**Sieć i miasta**) ma zakładki Miasta / Obiekty / IXP /
Analityka / Źródła, filtry (kraj, wyszukiwanie, operator, typ/status obiektu,
klasa ruchu), paginację po 50, panel szczegółów miasta, porównanie do
3 miast i linki do `/map` z warstwami sieciowymi. MapLibre pozostaje wyłącznie
w `/map`; cztery warstwy `network_cities`/`network_city_boundaries`/
`network_facilities`/`network_ixps` są domyślnie wyłączone, current-only,
źródłowo bramkowane i ukryte w trybie historycznym.

**Źródła i atrybucje** (wszystkie zatwierdzone i włączone; `consent_required=false`
dla dwóch podstaw niekomercyjnych):
`GEONAMES` (CC BY 4.0, worker `geonames-cities-europe`), `GHSL_UCDB` (CC BY
4.0, offline CLI GeoJSON), `OSM` (ODbL, istniejący approved/enabled; obiekty
`building=data_center`/`building=data_centre`), `EUROSTAT_GISCO`
(niekomercyjne, zaakceptowane 2026-12-18, widoczna atrybucja
„© EuroGeographics for the administrative boundaries”), `PEERINGDB` (AUP:
badania/niekomercyjne, bez bulk pass-on; dzienne oficjalne snapshoty
`https://public.peeringdb.com/{fac,ix,org,net,carrier,netfac,netixlan,carrierfac,ixfac}-0.json`,
bez klucza API, fallback offline `PEERINGDB_SNAPSHOT_DIR`/`peeringdb-py`),
`WIKIDATA` (CC0, opcjonalne metadane miast CSV/GeoJSON; `--kind cities --format csv`). `consent_required` pozostaje
opcjonalną bramką przyszłych źródeł: `approved` + `true` wymaga wewnętrznych
`consent_reference`/`consent_date`, nigdy zwracanych w API/UI. Przywrócone
źródła badawcze pozostają wyłączonymi seedami w Wave 7 (`0063`: 12
`approved+disabled`, 27 `pending+disabled`; bez danych, workerów i importów w
Wave 6/7). `OPENCELLID` (0039) pozostaje istniejącym, opcjonalnym kontekstem
komórkowym z notą jakościową/share-alike i nie jest mieszany z UKE/pokryciem.
Brak scrapingu; żadnych danych/sekretów/`raw`/PII w repo, testach i bazie.

**Deklarowana pojemność portów IXP (PeeringDB).** Zapisywana w
`network_ixp_members` z `netixlan.speed`/`operational`/`is_rs_peer` i
`network_operators` z `net.info_traffic`/`info_scope`/`info_types`/
`info_prefixes4`/`info_prefixes6`; filtrowana przez `traffic_class`/`scope`.
API i MVT zwracają wyłącznie liczbowe pola deklarowane/operacyjne
(`declared_*`/`operational_*`) i nie zawierają tekstu noty; UI, popupy mapy i
legendy renderują wymaganą notę: „Deklarowana pojemność portów IXP
(PeeringDB, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani
pojemnością tras backbone”. To dane self-reported, nigdy zmierzony ruch ani
pojemność backbone.

**Workery i CLI** (zapisują tylko własne tabele `network_*` w zakresie Europy;
nie ruszają `network_sites`/`stations`/`external_sites`; bez sekretów):

```bash
# GeoNames (worker zapisuje jako rf_network_worker, API czyta; bez sekretów)
WORKER_SOURCE=geonames-cities-europe \
  DATABASE_URL='postgres://rf_network_worker:<password>@<postgis-service>:5432/rf_platform' \
  worker-runtime run --once

# PeeringDB (oficjalne snapshoty; opcjonalnie PEERINGDB_SNAPSHOT_DIR)
WORKER_SOURCE=c13-peeringdb \
  DATABASE_URL='postgres://rf_network_worker:<password>@<postgis-service>:5432/rf_platform' \
  worker-runtime run --once

# Offline CLI (owner; --dry-run waliduje bez zapisu, też dla pending/disabled)
network-ref-import --kind {cities,boundaries,facilities} \
  --source {GHSL_UCDB|OSM|EUROSTAT_GISCO|WIKIDATA} \
  --format {geojson|csv} --file <path> --dataset-name <name> \
  [--dataset-version <ver>] [--dry-run]
```

Przykład: `(cd backend && cargo run -p worker-runtime --bin network-ref-import -- --kind
boundaries --source GHSL_UCDB --format geojson --file ghsl.geojson
--dataset-name ghsl-ucdb-r2024a --dataset-version R2024A)` (lub
`network-ref-import …` z ręcznie zbudowanej binarki). CLI **nie jest** zawarte
w obrazie `worker-runtime` (`backend/Dockerfile.worker-runtime` kopiuje tylko
`/app/worker-runtime`): uruchom je z checkoutu na hoście operatorskim przez
`(cd backend && cargo run -p worker-runtime --bin network-ref-import -- …)` albo zbuduj
`(cd backend && cargo build --release -p worker-runtime --bin network-ref-import)` i skopiuj
binarkę do jednorazowego zadania z owner `DATABASE_URL`. GeoPackage konwertuj
do GeoJSON przez `ogr2ogr` poza zależnościami
projektu. OSM obiekty: tagi `building=data_center`/`building=data_centre`,
allowlista operatorów. Soft-delete dotyczy wyłącznie wierszy własnego źródła
nieobecnych w udanym pełnym snapshotcie; PeeringDB/GeoNames zapisują
atomowo (`verify_snapshot_fail_atomic`).

**Cache HTTP/budżety.** Workery `worker-runtime` (w tym nowe
`geonames-cities-europe` i `c13-peeringdb`), `live-workers`, `uke-ingestor` i
`watchdog-bot` podlegają polityce [`docs/runbooks/worker-http-cache.md`](docs/runbooks/worker-http-cache.md)
i skryptowi `scripts/tests/check-worker-cache-policy.sh` (self-test + pełny
skan w CI): stabilne zredagowane klucze per żądanie (`request_key`,
conditional GET/304, hash skip), jedno `reserve_budget` na run + jawny
`RequestCap` per-run (m.in. GIOS 400, SIPAM 60, EMODnet BATHY/HABITATS 20, HA
40, Atlas 8, LoRaWAN 40, OSM 64, CelesTrak 4, SatNOGS 2, NOAA 17, UKE
Numbering 14, OpenAIP 3, OurAirports 4, UKE broadcast 2, snapshoty 1,
GeoNames 4, PeeringDB 27), per-request backoff w `fetch_cache.next_allowed_at`
i transakcyjny `record_request_error` (zwykły błąd nie przesuwa bramki budżetu
źródła; `RateLimited` przesuwa ją transakcyjnie). `fetch_cache` to wyłącznie
metadane (bez body/sekretów/presigned URL), `expires_at` jest nieużywane;
`source_catalog.daily_budget`/`refresh_interval_secs` pozostają bramką biegu.
Jawne wyjątki: offline CLI, DB-only `bts-matcher`/`network-history-snapshot`,
`repeaterbook` (manual blob), APRS TCP, SondeHub MQTT/WSS + presigned (bez
cache, redakcja, limiter), `watchdog-bot`; OSM Overpass POST bez nagłówków
warunkowych z hashem/kluczem/budżetem; UKE broadcast z capem 2/run. Testy i
CI: `(cd backend && cargo test -p worker-runtime -- --ignored)` (w tym nowe testy
GeoNames/PeeringDB/CLI), `scripts/tests/test-source-catalog-gate.sh`,
`scripts/tests/check-worker-cache-policy.sh`, testy API/MVT/bramek, Vitest
About/RODO i Playwright `/network` (axe/overflow). Lighthouse `/network` jest
w `npm run lighthouse` z niezmienionymi progami.

## Warstwa łączności Europy — Wave 7

Wave 7 (26 zadań) rozwija europejską warstwę sieciową o **fizyczne i logiczne
połączenia**: trasy światłowodowe i kable podmorskie z punktami lądowania,
deklarowaną i zmierzoną przepustowość, logiczną warstwę BGP/ASN, awarie i
ruch IXP, krajowe paczki pokrycia, kontekst energetyczny/wodny obiektów,
historię/trendy/watchlisty, graf ścieżek i odporności oraz konsolę kuracyjną
administratora z eksportami. Schemat to jedna skonsolidowana migracja
`0063_network_backbone.sql` (**schema 63**, `EXPECTED_SCHEMA_VERSION = 63`);
polityka HTTP/cache korzysta z `0021_fetch_runtime.sql` (bez nowej migracji).
Zakres jest **wyłącznie niekomercyjny/badawczy**: brak scrapingu, brak
omijania ToS/rejestracji/płatności, brak realnych danych źródłowych w
repo/testach/DB, brak `raw`/IP/UUID/adresów/postcode/komórek rastra/geometrii
kafelków/kontaktów/PII. Wszystkie warstwy są current-only (poza jawną
historią z `from`/`to`) i source-gated (`enabled AND license_status='approved'`;
dla `consent_required=true` także kompletne `consent_reference`/`consent_date`
— wewnętrzne, nigdy w API/UI). Runbooki operacyjne:
[`network-routes.md`](docs/runbooks/network-routes.md),
[`network-bandwidth.md`](docs/runbooks/network-bandwidth.md),
[`network-routing.md`](docs/runbooks/network-routing.md),
[`network-outages.md`](docs/runbooks/network-outages.md),
[`network-coverage.md`](docs/runbooks/network-coverage.md),
[`network-facility-energy.md`](docs/runbooks/network-facility-energy.md),
[`network-history.md`](docs/runbooks/network-history.md),
[`network-admin.md`](docs/runbooks/network-admin.md),
[`network-source-outreach.md`](docs/runbooks/network-source-outreach.md) oraz
[`network-data.md`](docs/runbooks/network-data.md).

**Migracja `0063` i tabele.** 22 nowe tabele: trasy/landingi/przepustowość
(`network_landing_points`, `network_routes`, `network_route_segments`,
`network_route_landings`, `network_country_bandwidth`,
`network_performance_samples`), logiczny routing (`network_asns`,
`network_prefixes`, `network_peering_edges`,
`network_routing_observations`), awarie/ruch (`network_outage_events`,
`network_network_metrics`, `network_ixp_traffic_samples`), pokrycie
(`network_coverage_units`, `network_coverage_stats`), energia/kontekst
obiektów (`network_facility_energy`, `network_facility_context`),
historia/watchlista (`network_entity_snapshots`, `network_change_events`,
`network_trend_points`, `network_watchlist`) i kuracya
(`network_curation_rules`). Rozszerzono `network_import_runs.import_kind`
(`ROUTING,METRICS,COVERAGE,ENERGY,HISTORY,CURATION`),
`alert_events.entity_type` (`NETWORK`) i `user_favorites.entity_type`
(`NETWORK_CITY,NETWORK_ROUTE,NETWORK_IXP,NETWORK_ASN,NETWORK_LANDING,
NETWORK_FACILITY`). Granty: `rf_api`/`rf_backup` `SELECT` na wszystkich nowych
tabelach poza API-owned `network_watchlist` i `network_curation_rules` (DML
`rf_api`, mutacje admina z audytem `NETWORK_CURATION_CREATE`/`REMOVE`);
`PUBLIC` i pozostałe role runtime odwołane. 21 nowych sekwencji jest
ograniczonych (rf_backup `USAGE, SELECT`; `rf_api` tylko `USAGE` na sekwencjach
watchlisty/kuracyi). Pełna macierz grantów/sekwencji:
[`deploy/db/README.md`](deploy/db/README.md). Brak tabel z kontaktami/raw/IP/
adresami/postcode/komórkami rastra.

**API — konwencja.** Wszystkie endpointy Wave 7 wymagają sesji (`401` bez
sesji), zwracają `Cache-Control: no-store`, błędy w kopercie
`{error:{code,message}}` (400 walidacja/`as_of`, 403 CSRF dla mutacji, 404
brak/obcy/ukryty, 409 konflikt/limit). GET nie wymaga CSRF. Bieżące endpointy
sieciowe odrzucają `as_of` kodem 400 z komunikatem `as_of is not supported for
current data`; endpointy historii odrzucają `as_of` komunikatem `as_of is not
supported for history data; use from and to` i wymagają jawnego `from`/`to`
(domyślnie 90 dni, max 730 dni). Katalog źródeł
`GET /api/infra/v1/network/sources` obejmuje teraz wszystkie źródła
`NETWORK_INFRA` + `OSM`/`EMODNET_HA` z licencją, atrybucją, terms, statusem,
`consent_required`, świeżością i licznikami (w tym nowe tabele).

| Metoda | Ścieżka | Zakres |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/routes` | Lista tras (`Page`) z filtrami `country`, `route_type`, `status`, `owner`, `cross_border`, `year`, `source`, `bbox`, `q`, `limit` (1–200, domyślnie 50), `offset`; sort `normalized_name ASC, id ASC`; `has_approximate_segments`, znana długość/pojemność tylko z danych. |
| `GET` | `/api/infra/v1/network/routes/{id}` | Szczegół trasy: max 100 segmentów (GeoJSON) i max 100 landingów, atrybucja źródła, metryki źródłowe (`capacity_gbps`/`fiber_pairs`/`length_km`/`rfs_year` lub null), geometria przybliżona vs źródłowa. |
| `GET` | `/api/infra/v1/network/landings` | Punkty lądowania; `scope=EUROPE` (domyślnie)/`EXTERNAL`/`ALL`; `external_country` tylko EXTERNAL/ALL, `city_id` tylko EUROPE; filtry `country`, `status`, `source`, `bbox`, `q`; `scope`, `external_country_code/name`, `location_precision`, `lat/lon` wyłącznie z `location` (null gdy brak). |
| `GET` | `/api/infra/v1/network/cities/{id}/connectivity` | Bezpośrednie aktywne gated segmenty miasta/landingów (limit 200, `is_approximate`, sort `route_name,route_id,segment_id`); `404` dla miasta brakującego/nieaktywnego/zgated. |
| `GET` | `/api/v1/analytics/network/backbone` | Analityka backbone (`country`, `route_type`, `status`): `totals`, `known_length_km` (null gdy brak), `by_country` (top 50), `by_status`, `by_type`, `top_owners` (top 20), `by_source`, `freshness`; `gated=true` gdy żadne źródło backbone nie jest approved+enabled (zbiór z `source_key` tras/landingów/segmentów/relacji + scaffoldowe `OSM`/`EMODNET_HA`/`WIKIDATA`/`OPEN_FIBRE_DATA`); brak pól capacity/latency i bez sumowania niepełnej pojemności. |
| `GET` | `/api/v1/analytics/network/bandwidth` | Trzy niezależne sekcje (`country`, `city_id`, `source`, `network_kind`, `year`, `limit` 1–200): deklarowana pojemność IXP (PeeringDB), krajowa przepustowość ITU DataHub / archiwum World Bank (`IT.NET.BNDW` Mbps, `IT.NET.BNDW.PC` bps/użytkownika, najnowszy rok; przy remisie roku preferowany ITU DataHub), zmierzona wydajność M-Lab/Ookla (`sample_count >= 100`). Flagi `*_available`, `by_source`, `freshness`; brak mieszania/sumowania/uzupełniania; `source` zawęża tylko swoją sekcję. |
| `GET` | `/api/infra/v1/network/asns` | Logiczne ASN (`country`, `q`, `has_ixp`, `has_prefix`, `relationship`, `limit`, `offset`): `id,asn,name,country_code,operator_id,operator_name,ixp_count,city_count,prefix_count_v4/v6,prefix_count_invalid_rpki,sources,observed_at` + `logical_notice`. |
| `GET` | `/api/infra/v1/network/asns/{asn}` | Szczegół ASN: max 100 prefiksów, max 100 krawędzi (bez `as_path`), max 50 obecności IXP (`ix_name,city_name,country_code,location_precision`), `logical_notice`; 400 zły ASN, 404 brak/pending/inactive. |
| `GET` | `/api/infra/v1/network/prefixes` | Prefiksy (`prefix` CIDR/adres kanoniczowany, `origin_asn`, `country`, `rpki_status`, `limit`, `offset`): `prefix,af,origin_asn,origin_name,country_code,rpki_status,observed_at,source_key`; `rpki_status` domyślnie `UNKNOWN` (brak aktywnego RPKI). |
| `GET` | `/api/infra/v1/network/peering` | Krawędzie peeringu (`asn`, `relationship`, `limit`, `offset`): `from_asn,from_name,to_asn,to_name,relationship,collectors_count,observed_at,source_key`; bez `as_path`/IP/next-hop. |
| `GET` | `/api/v1/analytics/network/routing` | `country`: `totals{asns,prefixes_v4,prefixes_v6,edges,peering_edges,observations,collectors}`, `by_country` (top 30), `by_relationship`, `by_source`/`freshness` (8 źródeł routingu), `logical_notice`; `edges`/`by_country.edges`/`by_relationship.edges` = distinct uporządkowane pary, `peering_edges` = wiersze, `by_source.edges` = wszystkie gated aktywne wiersze krawędzi źródła (w tym duplikaty pary/relacji/obserwacji). |
| `GET` | `/api/infra/v1/network/outages` | `country`, `asn`, `scope` (`COUNTRY|ASN`), `from`/`to` (domyślnie 30 dni, max 366 dni), `limit` 1–200 (domyślnie 50), `offset`; tylko gated `CLOUDFLARE_RADAR`/`IODA` (IODA z pisemną zgodą); sort `detected_at DESC, id DESC`. |
| `GET` | `/api/v1/analytics/network/outages` | `country`, `from`, `to`: flagi dostępności, `notices` (Cloudflare sample, OONI anomaly, PCH unit, warunkowo IXP pending), `totals`, `by_country`, `by_metric`, `outages` (max 50), `ixp_samples` (max 50), `by_source`/`freshness` (6 źródeł: `CLOUDFLARE_RADAR,OONI,PCH_IXP_DIRECTORY,IODA,IXP_TRAFFIC_OPTIONAL,ISOC_PULSE`). |
| `GET` | `/api/v1/analytics/network/ixp-traffic` | `ixp_id`, `from`, `to`, `limit` 1–200: próbki `source_key,ixp_id,ixp_external_id,ixp_name,metric,period_start,period_end,value,unit:'Gbps',sample_kind`; tylko PCH `PUBLIC_STATS`/`Gbps` lub źródła z pełną zgodą; `available`/`gated`/`notice`. |
| `GET` | `/api/infra/v1/network/coverage` | `Page` jednostek pokrycia (`country`, `technology`, `metric`, `level`, `source` — 4 paczki, `geography_type`, `period_date`, `limit`, `offset`); domyślnie najnowszy okres per jednostka/technologia/metryka z preferencją `PREMISES`; `has_geometry`, bez geometrii w JSON. |
| `GET` | `/api/infra/v1/network/coverage/packs` | Katalog approved+enabled paczek (FR/GB/AT/PT): `source_key,country_code,license,attribution,terms_url,dataset_version,latest_period,unit_count,data_available` (metadane/nullable, UK = ISO2 `GB`). |
| `GET` | `/api/v1/analytics/network/coverage` | `country`, `technology`: `packs`, `by_country`, `by_technology` (min/mediana/max/jednostka/liczba/okres — **bez nieważonej średniej**), `by_source`, `available`/`gated`. |
| `GET` | `/api/infra/v1/network/facilities/{id}` | Szczegół obiektu z energią (max 100, provenance, `source_url`) i kontekstem (max 50), atrybucjami i notami (`Brak danych energii/PUE — nie szacujemy.`, OSM grid, WRI GPPD v1.3.0 2021); 404 brak/nieaktywny/zgated. |
| `GET` | `/api/v1/analytics/network/facility-depth` | `country`, `metric` (16-wartościowa suma metryk energii+kontekstu): `energy_metrics`/`context_metrics` (count/min/median/max/period_max/source_breakdown), `by_country`, `by_source`, `notices`; `available` oparte na wierszach; bez średniej. |
| `GET` | `/api/infra/v1/network/graph/paths` | `from_city_id`, `to_city_id`, `max_hops` 1–6 (domyślnie 4), `limit` 1–10, `offset`, `avoid_country`/`avoid_route_id`/`avoid_landing_id` (CSV lub powtórzone, max 20); ścieżki max 10, `total_length_km`/`bottleneck_capacity_gbps` tylko gdy wszystkie odcinki mają dane (inaczej null — bez częściowych sum), `has_approximate_segment`, `complete_capacity`, `logical_notice`, simplify 0.005. |
| `GET` | `/api/infra/v1/network/graph/resilience` | Dokładnie jedno z `fail_city_id`/`fail_landing_id`/`fail_route_id`/`fail_country`: logiczna symulacja uszkodzenia (`removed`, `before/after`, `affected_routes` max 200, `isolated_cities` max 50, `logical_notice`), 404 nieznany/nieaktywny/zgated cel, 200 `gated=true` przy wyłączonych źródłach. |
| `GET` | `/api/infra/v1/network/changes` | Historia zmian (`entity_type` 9 typów, `entity_key`, `from`/`to`, `limit` 1–200, `offset`): `id,entity_type,entity_id,entity_key,source_key,change_kind,changed_fields,before,after,snapshot_date,created_at`; sort `snapshot_date DESC, created_at DESC, id DESC`; sanityzacja JSON. |
| `GET` | `/api/v1/analytics/network/trends` | `metric` (13 metryk), `entity_type` (`COUNTRY|CITY|IXP|ROUTE|SOURCE|COVERAGE`), `entity_key`, `from`/`to`: max 20 serii, max 730 punktów, `available`/`gated`, `notices` (stała historia + nota mediany LAU dla pokrycia). |
| `GET` | `/api/infra/v1/network/watchlist` | Bezpośrednia tablica aktywnych wpisów bieżącego użytkownika (max 50; `id,watchdog_id,entity_type,entity_key,change_filter,active,created_at,updated_at`). |
| `POST` | `/api/infra/v1/network/watchlist` | CSRF; body `{watchdog_id(uuid),entity_type,entity_key,change_filter}` → 201 item; 400 walidacja, 404 obcy/brak watchdog, 409 duplikat lub limit 50; reaktywuje nieaktywny pasujący wpis. |
| `DELETE` | `/api/infra/v1/network/watchlist/{id}` | CSRF; soft-deaktywacja `active=false` → 204; brak/obcy/nieaktywny → 404. |
| `GET` | `/api/admin/network/overview` | Admin (401/403), `no-store`: źródła/świeżość, ostatnie importy, liczba konfliktów/reguł (bez sekretów/dowodu zgody). Alias `/api/v1/admin/network/overview` również dostępny (dotyczy wszystkich tras admina). |
| `GET` | `/api/admin/network/import-runs` | Filtry `source`, `status` (`RUNNING|SUCCEEDED|FAILED`), `limit` 1–200, `offset`; zredagowane błędy. |
| `GET` | `/api/admin/network/conflicts` | Kandydaci konfliktów (max 100) z deterministycznym `conflict_key` (SHA-256): miasta (ten sam kraj + nazwa lub ≤10 km), obiekty (ten sam kraj + nazwa i miasto lub ≤200 m), trasy (nazwa+typ); bez `raw`/PII. |
| `GET` | `/api/admin/network/rules` | Aktywne reguły kuracyjne, sort `created_at DESC, id DESC`. |
| `POST` | `/api/admin/network/curation` | CSRF; body `{action,entity_type,entity_id?,target_id?,conflict_key?,reason}` (reason 1–500) → 201; akcje `SUPPRESS|MERGE|APPROXIMATE|DISMISS_CONFLICT`; MERGE fan-in dozwolony, łańcuchy/cykle/ponowne źródło → 409; duplikat aktywny → 409; audyt `NETWORK_CURATION_CREATE`. |
| `DELETE` | `/api/admin/network/curation/{id}` | CSRF; soft-deaktywacja (`active=false`) → 200 lub 404; audyt `NETWORK_CURATION_REMOVE`. |
| `GET` | `/api/admin/network/export` | `dataset=routes|landings|facilities|ixps|operators|coverage`, `format=csv|geojson`, opcjonalnie `source`/`country`; bezpieczne allowlistowane pola, kuracya (SUPPRESS/MERGE/APPROXIMATE), limit 100 000 wierszy (`400 export_too_large`); CSV RFC4180 + neutralizacja formuł (`=+-@` tekst → wiodący apostrof, liczby ujemne zachowane), nagłówki `X-RF-Network-License`, `X-RF-Network-Attribution`, `X-RF-Network-Sources`, `X-RF-Network-Terms-Url`, `Content-Disposition: attachment; filename="rf-network-<dataset>-<YYYYMMDD>.<ext>"`; GeoJSON `FeatureCollection` z `metadata {generated_at,dataset,source_keys,license,attribution,terms_url,notices,counts}` (bez geometrii dla `routes`/`operators`, geometrie z `location_precision` dla pozostałych). |

Działające w tle reguły kuracyjne (`SUPPRESS` ukrywa, `APPROXIMATE` zeruje
współrzędne/geometrię w JSON/MVT/eksporcie i wyklucza z bbox, `MERGE` to
semantyka single-hop z fan-inem, `DISMISS_CONFLICT` zdejmuje kandydata) są
stosowane spójnie w publicznym API, MVT, grafie, ulubionych i eksportach;
`reason`/aktor nigdy nie trafiają do publicznych odpowiedzi. Polityka
wrażliwości infrastruktury krytycznej: brak prywatnych/niepublicznych
dokładnych lokalizacji, SUPPRESS/APPROXIMATE z potwierdzeniem w UI, przegląd
wrażliwości bram satelitarnych/cloud przed publikacją.

**MVT i mapa (tylko `/map`).** Nowe current-only warstwy source-gated,
domyślnie wyłączone, ukryte w `as_of`, z limitami/zoomem/uproszczeniem i bez
`raw`/kontaktów/PII:

- `network_routes` (minzoom 2, limit 5000; `route_id,segment_id,name,
  route_type,status,cross_border,is_approximate,geometry_kind,confidence,
  owners,capacity_gbps,fiber_pairs`) i `network_landing_points` (minzoom 4,
  limit 2000; `landing_id,name,scope,country_code,external_country_code,
  city_name,location_precision,status`), odpowiednio warstwy `fiber-routes`,
  `submarine-cables`, `submarine-landings` (linia przerywana = przybliżenie;
  `Punkt zewnętrzny poza Europą` dla `scope='EXTERNAL'`; legenda precyzji).
- `network_performance` (minzoom 4, limit 2000; `city_id,name,country_code,
  declared_ixp_speed_mbps,declared_ixp_port_count,
  measured_median_download_mbps,measured_median_upload_mbps,
  measured_median_latency_ms,measured_sample_count,measured_period_end,
  source_keys`) z **dwoma osobnymi warstwami stylu** (deklarowana Gb/s vs
  zmierzona Mbps) i warstwą mapy `network-performance` („Wydajność i pojemność
  IXP”).
- `network_coverage` (minzoom 5, limit 2000; `unit_id,unit_code,country_code,
  period_date,gigabit_pct,ftth_pct,5g_pct,fwa_pct`); parametr `coverageMetric`
  ∈ `gigabit|ftth|5g|fwa` (domyślnie `gigabit`; walidacja 400), warstwa
  `network-coverage` („Pokrycie krajowe”), brak geometrii → tylko tabela.
- `network_asn_presence` (minzoom 4, limit 2000; `asn,name,country_code,
  city_id,city_name,ixp_count,prefix_count,prefix_count_kind,
  location_precision`) — wyłącznie logiczna obecność w mieście, bez krawędzi
  BGP; nota „logiczna topologia BGP ≠ fizyczna trasa”; warstwa
  `network-asn-presence` („Obecność ASN (logiczna)”).
- `network_outage_events` (minzoom 3, limit 1000; `event_id,title,scope,
  country_code,asn,severity,detected_at,source_key`) — tylko zdarzenia z
  rozpoznaną lokalizacją miasta/IXP (bez sztucznego geokodowania); warstwa
  `network-outage-events` („Awarie/ruch”).
- `path-highlight` — warstwa kliencka (nie MVT): GeoJSON z
  `/api/infra/v1/network/graph/paths` dla `/map?layers=path-highlight&pathFrom=…
  &pathTo=…&pathMaxHops=…&pathIndex=0` (alias `pathMinHops` przyjmowany i
  kanonikalizowany do `pathMaxHops`); błędy/404 nie blokują mapy.
- Eksport PNG mapy: przycisk **Eksport mapy (PNG)** (`rf-map-YYYYMMDD.png`),
  `preserveDrawingBuffer: true`, aktywna stopka atrybucji i nota/disclaimer w
  UI przed pobraniem; bez nowych zależności. Zapisane widoki i domyślny widok
  mapy akceptują 16 kluczy query, w tym `coverageMetric`, `pathFrom`, `pathTo`,
  `pathMaxHops`, `pathIndex`. Katalog/legendy/atrybucje pokazują wyłącznie
  zatwierdzone źródła i noty `Brak danych ≠ brak zjawiska`.

**UI `/network` (lazy, bez MapLibre).** 14 zakładek URL-owned (`tab`):
Miasta, Obiekty, IXP, Trasy, Punkty lądowania, Łączność, **Przepustowość**,
Analityka, **ASN i routing**, **Awarie i ruch**, **Pokrycie**, Źródła,
**Historia i trendy**, **Ścieżki i odporność**. Wybrane parametry URL:
`route_type,route_status,owner,year,cross_border,route,facility,source,
network_kind,city_id,asn,routing_country,relationship,prefix,outages_from,
outages_to,outages_country,outages_asn,coverage_tech,coverage_metric,
coverage_level,coverage_period,history_range,history_metric,
history_entity_type,history_entity_key,history_from,history_to,graph_from,
graph_to,graph_max_hops,avoid_countries,avoid_routes,avoid_landings` (obok
istniejących `tab,country,q,city,compare,operator,type,status,traffic_class,
page`). Trasy/punkty lądowania/łączność: filtry, szczegół trasy, badge
przybliżenia, „Deklarowana przepustowość (dane źródłowe)”/„Brak danych”,
zewnętrzne landingi. **Przepustowość**: trzy rozdzielone bloki (PeeringDB
deklarowana, ITU/World Bank krajowa, M-Lab/Ookla zmierzona), noty i
atrybucje. **ASN i routing**: logiczna nota/pending RIPE/RPKI, filtry
kraj/relacja/prefix/ASN, tabela ASN/peering/prefiksów, panel `?asn=`.
**Awarie i ruch**: noty Cloudflare/OONI/PCH, filtry kraj/ASN/daty, uczciwy
znacznik najnowszej metryki bez wymyślonej serii, tabela IXP. **Pokrycie**:
karty paczek (FR/GB/AT/PT), filtry `coverage_*`, min/mediana/max bez średniej,
nota o agregatach. **Historia i trendy**: zakresy `7d/30d/90d/1y/2y` + własne
daty (max 730 dni, walidacja pojedynczego ograniczenia), max 5 wykresów w
czystym SVG (bez biblioteki chartów), tabela zmian, watchlista z dokładnym
komunikatem `Brak kanału powiadomień — dodaj w Watchdogach` i pokryciem tylko
`COUNTRY` dla alertów pokrycia. **Ścieżki i odporność**: formularz ścieżek
(1–6 hopów, unikanie krajów/tras/landingów), karty wyników z „Pokaż na mapie”
(`path-highlight`), symulacja uszkodzenia (logiczna, nie prognoza awarii, z
osobnymi notami). **Obiekty**: panel szczegółu `?tab=facilities&facility=<id>`
z sekcjami energii/wody/kontekstu/atrybucji i „Brak danych — nie szacujemy.”.
Sekcje źródła pokazują statusy „Oczekuje na zgodę”/„Wyłączone”/„Brak danych”
bez wierszy danych. Ulubione obejmują sześć typów sieciowych (`NETWORK_CITY`,
`NETWORK_ROUTE`, `NETWORK_IXP`, `NETWORK_ASN`, `NETWORK_LANDING`,
`NETWORK_FACILITY`), a link ulubionego ASN używa podtytułu `AS<number>`.

**Admin `/admin/network` (lazy, tylko `admin`, fixture cookie admin w
Lighthouse).** Zakładki `?tab=sources|imports|conflicts|rules|export`:
„Źródła i świeżość” (FRESH/STALE/UNKNOWN, progress, licencje/terms),
„Importy” (ostatnie przebiegi, filtry źródło/status, zredagowane błędy),
„Konflikty” (kandydaci, akcje Scal/Suppress/Approximate/Dismiss z powodem i
potwierdzeniem wrażliwości), „Reguły” (aktywne, dezaktywacja), „Eksport”
(dataset/format/filtry, komunikat licencji/atrybucji/wrażliwości, CSV/GeoJSON).
Zwykły użytkownik dostaje 403/brak dostępu i nie wykonuje zapytań admina.

**Workery Wave 7** (nowe wpisy `worker_catalog`; offline CLI poza obrazem
`worker-runtime`, uruchamiane z checkoutu lub skopiowanej binarki z owner
`DATABASE_URL`):

```bash
# OSM/Overpass routes + EMODnet HA cables (key-free, rf_network_worker, shared S3_*)
WORKER_SOURCE=osm-network-routes DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" worker-runtime run --once
WORKER_SOURCE=emodnet-ha-cables DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" worker-runtime run --once
# Historical World Bank archive 2000-2008 (offline only; live API retired)
network-bandwidth-import --source WORLD_BANK_BANDWIDTH --format csv \
  --file worldbank_archive_2000-2008.csv --dry-run
# ITU DataHub current/complete series (official export, CC BY-NC-SA 3.0 IGO)
network-bandwidth-import --source ITU_DATAHUB_BANDWIDTH --format itu-csv \
  --file itu_datahub_codesid_242.csv --dry-run
# Cloudflare Radar (token ONLY env/Coolify; missing token = zero HTTP)
WORKER_SOURCE=cloudflare-radar DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" \
  CLOUDFLARE_RADAR_API_TOKEN="<secret>" worker-runtime run --once
# DB-only history snapshots/diffs/trends/watchlist alerts (no HTTP/cache)
WORKER_SOURCE=network-history-snapshot DATABASE_URL="$RF_NETWORK_WORKER_DATABASE_URL" \
  HISTORY_RETENTION_DAYS=730 worker-runtime run --once

# Offline CLI (owner; --dry-run validates without writes, also for pending/disabled)
network-route-import --source OSM --format json|geojson|csv-dir \
  --file <path> --dataset-name <name> [--dataset-version <v>] [--dry-run]
network-bandwidth-import --source WORLD_BANK_BANDWIDTH --format csv|json \
  --file <worldbank.csv> [--dry-run]
network-bandwidth-import --source ITU_DATAHUB_BANDWIDTH --format itu-csv \
  --file <itu_datahub_codesid_242.csv> [--dry-run]
network-performance-import --source MLAB_NDT|OOKLA_OPEN --format csv|json \
  --file <agg.csv|json> --dataset-name <name> [--dry-run]
network-routing-import --source ROUTEVIEWS|RIPE_RIS|RIPESTAT --format csv|json \
  --file <obs> [--edges-file <edges.csv>] --dataset-name <name> [--dry-run]
network-ixp-traffic-import --source PCH_IXP_DIRECTORY|IXP_TRAFFIC_OPTIONAL \
  --format csv|json|directory-csv|directory-json --file <path> \
  --dataset-name <name> [--dry-run]
network-ooni-import --source OONI --format csv|json --file <aggregates> \
  --dataset-name <name> [--dry-run]
network-coverage-import --source ARCEP_COVERAGE|OFCOM_CONNECTED_NATIONS|RTR_BROADBAND_ATLAS|ANACOM_COVERAGE \
  --format csv|json --file <stats> [--areas <areas.geojson>] \
  --dataset-name <name> [--dry-run]
network-facility-context-import --kind energy|water-risk|solar|wind|grid|power-plant \
  --source <KEY> --format csv|json --file <rows> --dataset-name <name> [--dry-run]
```

Wszystkie workery HTTP (w tym `osm-network-routes` POST z jawnym wyjątkiem
cache i `emodnet-ha-cables`, `cloudflare-radar`) używają
`fetch-runtime`/`http_cache`: stabilne zredagowane `request_key`, conditional
GET/304 (poza POST OSM) lub hash skip, jedno `reserve_budget`/run + jawny
`RequestCap` (`OSM` 3, `EMODNET_HA` 360, `WORLD_BANK_BANDWIDTH` 6 legacy,
`CLOUDFLARE_RADAR` 9), `record_success`/`record_not_modified`/`record_error`
na każdej ścieżce, brak body/sekretów/tokenów w `fetch_cache`/logach/błędach,
`fetch_cache.expires_at` nieużywane. Offline CLI i DB-only
`network-history-snapshot` są jawnymi wyjątkami allowlisty
`scripts/tests/check-worker-cache-policy.sh` (`95 scanned, 27 allowlisted`).
Polityka i checklista: [`worker-http-cache.md`](docs/runbooks/worker-http-cache.md).
`network-history-snapshot` nie zapisuje `source_freshness` ani
`network_import_runs`; raportuje przez `worker_heartbeats`/`worker_runs`,
retencja domyślnie 730 dni, idempotencja snapshotów, alerty `NETWORK_CHANGE`
przez istniejący dispatcher (dedupe SHA-256, kanoniczne klucze encji,
`FRESHNESS_STALE` wg predykatu platformy). Szczegóły:
[`network-history.md`](docs/runbooks/network-history.md).

**Źródła, licencje i atrybucje (Wave 7 — approved+enabled; niekomercyjny
zakres badawczy).** Większość wymaga atrybucji i linku do regulaminu w
UI/eksportach; pełne warunki i linki w tabeli poniżej oraz w runbookach:

| Źródło | Licencja / atrybucja / warunki |
| --- | --- |
| `OSM` (trasy, granice, obiekty) | **ODbL 1.0** — `© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)`; fair use Overpass, bez `contact:*`/osób/raw. |
| `EMODNET_HA` (kable + istniejące warstwy morskie) | **CC BY 4.0** — `This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer (EMODnet Human Activities).`; weryfikacja metadanych per warstwa. |
| `WIKIDATA` | **CC0 1.0** — `Wikidata (https://www.wikidata.org/)`; tylko metadane, bez osób/kontaktów. |
| `HELCOM_CABLES` | **CC-BY** — `HELCOM HOLAS 3 Dataset (2023) — Submarine cables HOLAS 3, HELCOM MADS`; `https://helcom.fi/baltic-sea-trends/data/data-policy/`; wyłącznie Baltic Sea 2016–2021, rekord `9026b43c-7da8-4a8f-8854-4a4dba50fb12`, offline CLI. |
| `WORLD_BANK_BANDWIDTH` | **CC BY 4.0** — `International Telecommunication Union (ITU) via World Bank Open Data (CC BY 4.0)`; `https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets`; offline archive 2000–2008 only. |
| `ITU_DATAHUB_BANDWIDTH` | **CC BY-NC-SA 3.0 IGO** — `International Telecommunication Union, ITU DataHub, https://datahub.itu.int/`; wyłącznie niekomercyjnie/badawczo z atrybucją i share-alike dla bazy pochodnej; offline import CSV. |
| `MLAB_NDT` | **CC0 1.0** — `The M-Lab NDT (Network Diagnostic Tool) Dataset, https://measurementlab.net/data/ndt/`; offline BigQuery eksport (M-Lab Discuss/projekt), minimum 100 próbek. |
| `OOKLA_OPEN` | **CC BY-NC-SA 4.0** — `Speedtest by Ookla Global Fixed and Mobile Network Performance Map Tiles (CC BY-NC-SA 4.0)`; tylko niekomercyjnie z atrybucją i share-alike; offline S3/DuckDB/ogr2ogr, min. 100 testów, bez geometrii kafelków. |
| `ROUTEVIEWS` | **CC BY 4.0** — `RouteViews (University of Oregon)`; `https://www.routeviews.org/routeviews/`; offline MRT→CSV/JSON przez bgpdump/bgpkit, bez parsera MRT w runtime. |
| `CLOUDFLARE_RADAR` | **CC BY-NC 4.0** — `Cloudflare Radar (https://radar.cloudflare.com/)`; użycie niekomercyjne, token env; próbka sieci Cloudflare (brak zdarzenia ≠ brak awarii). |
| `OONI` | **CC BY-NC-SA 4.0** — `Open Observatory of Network Interference (OONI) — data CC BY-NC-SA 4.0`; tylko zagregowany `ANOMALY_INDEX` kraj/ASN, offline S3 `ooni-data-eu-fra`/API, bez surowych pomiarów. |
| `PCH_IXP_DIRECTORY` | **CC BY-NC-SA 3.0 Unported** (dane API; strona 4.0) — `PCH IXP Directory (https://www.pch.net/ixp/data) — CC BY-NC-SA`; katalog/publiczne statystyki offline po weryfikacji jednostki (`Gbps`, `PUBLIC_STATS`), bez mieszania z PeeringDB. |
| `ARCEP_COVERAGE` | **Licence Ouverte / Open Licence (Etalab)** — `ARCEP — Mon réseau mobile / données ouvertes (data.gouv.fr, Licence Ouverte)`; tylko agregaty gmina/LAU. |
| `OFCOM_CONNECTED_NATIONS` | **OGL v3.0** — `© Ofcom — Connected Nations (Open Government Licence v3.0)`; tylko pliki LAU/national, UK = ISO2 `GB`. |
| `RTR_BROADBAND_ATLAS` | **CC BY 3.0 AT** (według DCAT; nie CC BY 4.0/cc-by-sa) — `Breitbandatlas — © RTR-GmbH / Breitbandbüro (CC BY 3.0 AT)`; offline agregacja rastra 100×100 m do LAU/gminy, bez komórek rastra/adresów. |
| `ANACOM_COVERAGE` | **CC BY 4.0** — `ANACOM — Cobertura da Rede Fixa de Comunicações Eletrónicas (GEO.ANACOM, CC BY 4.0)`; nowy zbiór z 2026-12-07, tylko agregaty LAU/gmina offline, bez adresów/postcode. |
| `WRI_AQUEDUCT` | **CC BY 4.0** — `Source: WRI Aqueduct 4.0 (World Resources Institute, CC BY 4.0)`; basenowy water risk offline. |
| `WRI_POWER_PLANTS` | **CC BY 4.0** — `Global Energy Observatory, Google, KTH Royal Institute of Technology in Stockholm, Enipedia, World Resources Institute. 2021. Global Power Plant Database v1.3.0 (CC BY 4.0)`; wersja 2021, nieaktualizowana od 2022; tylko kontekst `POWER_PLANT_PROXIMITY` (km/2021), nie gwarancja przyłącza/mocy. |
| `GLOBAL_SOLAR_ATLAS` / `GLOBAL_WIND_ATLAS` | **CC BY 4.0** — `Global Solar Atlas 2.0` (Solargis/World Bank/ESMAP) i `Global Wind Atlas 4.0` (DTU/World Bank/ESMAP); offline próbki, bez pełnego rastra. |
| `PEERINGDB` (Wave 6) | **AUP** — badania/niekomercyjne, atrybucja `PeeringDB`, brak bulk pass-on; deklarowana pojemność portów IXP self-reported, nie zmierzony ruch/backbone. |
| `GEONAMES`, `GHSL_UCDB`, `EUROSTAT_GISCO`, `OPENCELLID` (istniejące) | GeoNames/GHSL **CC BY 4.0**; Eurostat/GISCO niekomercyjnie z `© EuroGeographics for the administrative boundaries`; **`OPENCELLID` `approved+enabled` (0039), CC BY-SA 4.0, crowdsourced/estymowane lokalizacje, opcjonalny kontekst komórkowy z notą jakościową/share-alike — nie regulator/5G, nie mieszać z UKE/pokryciem; brak danych pokrycia w repo.** |
| `IT_AGCOM_COVERAGE`, `OSPAR_ODIMS`, `ICES_DATA`, `UNEP_MAP`, `GLOBAL_ENERGY_MONITOR`, `FCC_FSS`, `FCC_SUBMARINE_LANDING_LICENSES`, `GREENCALCULUS_PUE_WUE`, `EDF_DC_BENCHMARKS`, `ENTSOE_TRANSPARENCY`, `MARINE_REGIONS`, `NATURAL_EARTH` | **12 `approved+disabled`** (bez danych/workerów/importów): IT AGCOM **CC BY 4.0** (backlog kolejnej paczki pokrycia); OSPAR ODIMS **CC0 1.0/OAP CC BY 4.0**; ICES **CC BY 4.0** (wyjątki restricted); UNEP-MAP **CC BY 4.0** (Decision IG.25/10, wyjątki third-party); GEM **CC BY 4.0 + rekordy TZ CC BY-NC 4.0** (formularze offline); FCC **public domain USA** (US-only); GreenCalculus **CC BY 4.0** i EDF **Licence Ouverte 2.0** (benchmark, nie inwentarz); ENTSO-E **CC BY 4.0 tylko free-list** (reszta zgoda Primary Owner); Marine Regions **CC BY 4.0** (bez rehostowania); Natural Earth **public domain**. |
| `OPEN_FIBRE_DATA`, `RIPE_RIS`, `RIPESTAT`, `EU_EED_DC_REPORTING` | **`pending+disabled`, `consent_required=false`**, bez danych: OFDS licencja per zbiór; RIPE RIS/RIPEstat T&C (badania/offline, bez redystrybucji; RIPEstat publikacja e-mail `stat@ripe.net`); EED Article 12/2024/1364 tylko agregaty UE/państwa. |
| `IODA`, `IXP_TRAFFIC_OPTIONAL` | **`pending+disabled`, `consent_required=true`**, bez danych: IODA wymaga pisemnej zgody Georgia Tech; IXP traffic umowa per IXP/IX-API. |
| 27 przywróconych `pending+disabled` (10 `consent_required=false`: `RPKI_RIPE`, `NLR_ESIF_BENCHMARKS`, `BGP_TOOLS`, `ISOC_PULSE`, `BEACONDB`, `CEF_TEN_T`, `EU_BROADBAND_COVERAGE`, `EU_DESI_DIGITAL_DECADE`, `EU_NATIONAL_COVERAGE`, `TOPOLOGY_ZOO`; 17 `consent_required=true`: `TELEGEOGRAPHY`, `INFRAPEDIA`, `DATACENTER_MAP`, `SUBMARINE_NETWORKS`, `ITU_BBMAPS`, `IX_F_IXPDB`, `BAXTEL`, `CLOUDSCENE`, `DATACENTERS_COM`, `FIBERLOCATOR`, `LIGHTSOURCE`, `VETRO_FIBERMAP`, `CAIDA_AS_RANK`, `CAIDA_ITDK`, `CLOUD_CDN_POPS`, `ITU_SNS`, `FACILITY_ENERGY_PUBLIC`) | **Bez danych/workerów/importów.** Warunki i ścieżki dostępu/outreachu: RIPE RPKI/RIS/RIPEstat (T&C, lokalne/offline badania, bez redystrybucji; `rpki_status` w core `UNKNOWN`), bgp.tools (ToS/UA/credit), ISOC Pulse (token/T&C, tylko agregaty), CAIDA ASRank/ITDK (AUA, wewnętrzne badania, zgoda), IX-F/IXPDB (AUP restrykcyjne, zgoda per IXP), TeleGeography/Infrapedia/Data Center Map/Submarine Networks/ITU BBMaps/katalogi komercyjne (umowa/licencja/outreach), cloud/CDN PoP i ITU SNS (zgoda), EU/CEF/BeaconDB/Topology Zoo/NLR ESIF (weryfikacja licencji/ToS), `FACILITY_ENERGY_PUBLIC` (jawne ujawnienia per obiekt z licencją/provenance/consent). Pełna macierz: [`network-source-outreach.md`](docs/runbooks/network-source-outreach.md). |
| Bez seedu / comparison-only | OpenInfraMap (OSM ODbL, brak scrapowania kafelków), OpenGridWorks/PeeringDB viz (informacyjne), kopie GitHub/Kaggle (`rejected as primary`, wyłącznie comparison-only po weryfikacji pierwotnej licencji). |

**RODO, wrażliwość, brak danych i jakość.** Brak IP/UUID/adresów/postcode/
surowych pomiarów/geometrii kafelków/komórek rastra/kontaktów/PII/`raw` w
API/MVT/UI/eksportach/bazie. Trasy/landingi/właściciele to dane biznesowe
(owners = nazwy firm bez `@`); agregaty przepustowości bez IP/UUID;
historia przechowuje tylko bezpieczne pola (`location_precision`/
`has_location`, bez dokładnych współrzędnych). Źródła warunkowe i przywrócone
pozostają bez danych; nie ma automatycznego przełączania licencji/ToS ani
scrapingu. Brakujące wartości są `NULL`/„Brak danych”/„Brak danych — nie
szacujemy” (nigdy nie fabrykujemy długości, pojemności, opóźnień, geometrii
ani lokalizacji); geometria przybliżona (`STRAIGHT_APPROX`/`CURVED_APPROX`) ma
`is_approximate=true`, linię przerywaną i notę „Trasa przybliżona —
połączenie miasto–miasto, nie dokładny przebieg kabla.”; cztery pojęcia
przepustowości są rozdzielone w API/UI/MVT; wyłączenie źródła natychmiast
usuwa jego dane z API/MVT/UI. Szczegóły RODO/atrybucji: `/about` oraz
[`network-data.md`](docs/runbooks/network-data.md).

**Budżet frontendu (jawne limity 2026-12-18).** Entry JS ≤ **220 KB**, map
chunk + worker ≤ **700 KB**, CSS ≤ **90 KB**, fonts ≤ **60 KB**, total JS +
worker ≤ **1600 KB** (gzip; `frontend/scripts/check-frontend-size.mjs` i
`npm run test:size-budget` w CI). Podniesienie z 180/500/60/60/1100 KB
(2026-12-18) jest uzasadnione nowymi zakładkami `/network`, lazy
`/admin/network`, nowymi warstwami mapy i wykresami/SVG bez bibliotek
chartów; MapLibre pozostaje wyłącznie w lazy `/map` (nie w `/network` ani
`/admin/network`), a progi Lighthouse/axe/overflow bez zmian. Lighthouse
audytuje fixture `/login`, `/map`, `/bts`, `/network` i `/admin/network`
(admin cookie z `lhci-auth.cjs`). Szczegóły: [`frontend/README.md`](frontend/README.md).

**Wdrożenie i testy.** Coolify: worker-apps `osm-network-routes`,
`emodnet-ha-cables`, `cloudflare-radar` (sekret
`CLOUDFLARE_RADAR_API_TOKEN` tylko env/Coolify; brak tokena = zero HTTP) i
`network-history-snapshot` (DB-only) po migracji `0063`, bootstrapie ról i
API/frontendzie; brak aplikacji dla `OPEN_FIBRE_DATA`, M-Lab/Ookla, źródeł
`pending`/`approved+disabled` i przywróconych; offline CLI jednorazowo z
owner `DATABASE_URL`. Szczegóły: [`deploy/coolify.md`](deploy/coolify.md).
Bramki: `(cd backend && cargo test --workspace)` + ignored DB (`api-server`, `worker-runtime`,
`live-workers`, `uke-ingestor`), `./scripts/tests/check-worker-cache-policy.sh`
(`95 scanned, 27 allowlisted`), `(cd backend && cargo test -p worker-runtime --test network_history)` i testy schema/API/MVT W7, Vitest/Playwright/axe/overflow/
visual, `./scripts/check-docs.sh` (w tym nowe runbooki i wymagane stringi),
`./scripts/check-source-catalog.sh`, `check-schema.sql`,
`check-constraints.sql`, `check-db-roles.sh`, `check-image-pins.sh`.

## Live feeds

Step 6a adds four live sources next to the regulatory data; Phase C5 adds
APRS-IS and Phase C6 adds the two mesh sources. Phase C9a adds the separate
NOAA SWPC `/propagation` dashboard and default-off D-RAP overlay, not another
live feed. The live sources live in their own tables
(`live_repeaters`, `live_sondes` + `sonde_positions`, `live_aprs`,
`live_mesh_nodes` + `mesh_node_positions`, `web_sdr_receivers` +
`web_sdr_checks`, and `worker_heartbeats`). Live rows never rewrite
`stations`/`station_channels` and never appear in `as_of` time travel. While a
historical date is selected, the map hides every live layer and the Live tab
shows **Dane live są dostępne tylko dla teraz.**

| Source | Content | Cadence | Attribution |
| --- | --- | --- | --- |
| BrandMeister | DMR repeaters and hotspots (callsign, TX/RX, colour code, mode, status, location). | 15 min (`LIVE_BRANDMEISTER_INTERVAL_SECS=900`); never poll faster. | BrandMeister public API; link to [brandmeister.network](https://brandmeister.network). |
| FM Poland | FM/DMR nodes from the FM Poland reflector map. | 10 min (`LIVE_FM_POLAND_INTERVAL_SECS=600`). | FM Poland; link to [fm-poland.pl](https://fm-poland.pl). |
| SondeHub | Radiosonde telemetry streamed over MQTT/WebSocket, with a 2 h track per selected sonde. | Continuous stream; reconnect backoff capped at 60 s. | **Dane: SondeHub (CC BY-SA 2.0)**; link to [sondehub.org](https://sondehub.org). |
| APRS-IS | Receive-only APRS station positions, weather and telemetry from the filtered Poland feed, with 24 h map/API current state and 36 h retention. | Continuous TCP stream; server heartbeat every 20 s, 90 s read timeout, reconnect backoff 1→300 s. | `APRS-IS / T2POLAND` and the originating stations; no formal open-data licence. The worker ships disabled until `APRS_ENABLED=true` and a licensed `APRS_CALLSIGN` are configured. |
| Meshtastic | Public node metadata from the MeshMap.net `nodes.json` snapshot: names, role, hardware, firmware, region/preset, int32 coordinates, altitude, precision, battery/voltage, and `max(seenBy)` as last heard. | Every 2 min (`LIVE_MESHTASTIC_INTERVAL_SECS=120`); ETag/Last-Modified; 8 h map/API visibility and 24 h retention. | `Meshtastic MQTT via MeshMap.net`; data licence pending written permission. Meshtastic® is a registered trademark of Meshtastic LLC; this site is not affiliated with or endorsed by the project. |
| MeshCore | Public advert metadata from the MeshCore map: public key, advertised name, type/role, position and radio parameters. `last_advert` is liveness; `updated_date` is not. | Every 15 min (`LIVE_MESHCORE_INTERVAL_SECS=900`) only when `LIVE_MESHCORE_ENABLED=true`; SHA-256 change detection, 30 d visibility and 90 d retention. **Disabled by default** pending written permission. | `MeshCore Map`; no explicit data licence. No telemetry is exposed by the public API. API/MVT hide MeshCore rows unless the source catalog is enabled and licence-approved. |
| WebSDR | Admin-curated receiver list with online/offline health, KiwiSDR `sdr_type`/users/bands/API metadata, and a permission-gated Kiwi import. | Health check every 5 min (`LIVE_WEBSDR_INTERVAL_SECS=300`). | The receiver operator and its own URL; the platform never scrapes websdr.org or a Kiwi directory. |

The Live tab has five sections: **Przemienniki** (search, source and status
filters), **Sondy** (active/landed filter and track), **APRS** (callsign search,
packet-type filter, confidence), **Mesh** (Meshtastic/MeshCore source and role
filters), and **WebSDR** (type filter, name, bands, status, users/max, external
link). Repeater, sonde, APRS and mesh clicks fly the map to the item; repeater,
sonde, APRS and WebSDR detail popovers keep their source attribution.

Live data is current-state only. `as_of` is rejected on live JSON and MVT
endpoints with `400`. The worker writes history only for meaningful repeater
changes and enforces retention daily: `sonde_positions` and `web_sdr_checks`
for 7 days, `live_repeater_history` for 90 days, `live_sondes` 7 days after
`last_seen_at`, `live_aprs` for 36 hours (clamped 24-48 h) after
`last_seen_at`, `live_mesh_nodes` for 24 h (Meshtastic) or 90 days (MeshCore),
and `mesh_node_positions` for 30 days (configurable with
`LIVE_MESH_POSITION_RETENTION_DAYS`). Active mesh opt-outs are authoritative in
every worker write and in the API/MVT queries; revocation keeps `revoked_at` and
`revoked_by` for audit and re-activation clears them. MeshCore rows are visible
only while its `source_catalog` row is enabled and licence-approved.

### Local live commands

```bash
# Unit tests for the crate; no database or network access.
make live-test

# Ignored DB tests; needs a migrated PostGIS selected by DATABASE_URL.
make live-db-test

# Run every selected source once and exit. This uses the live source APIs.
make live-once

# Run a single source once.
(cd backend && cargo run -p live-workers -- run --source brandmeister --once)
(cd backend && cargo run -p live-workers -- run --source fm-poland --once)
(cd backend && cargo run -p live-workers -- run --source sondehub --once)
(cd backend && cargo run -p live-workers -- run --source web-sdr --once)
(cd backend && cargo run -p live-workers -- run --source aprs --once)
(cd backend && cargo run -p live-workers -- run --source meshtastic --once)
(cd backend && LIVE_MESHCORE_ENABLED=true cargo run -p live-workers -- run --source meshcore --once)

# Bootstrap the curated WebSDR list from a CSV.
(cd backend && cargo run -p live-workers -- seed-websdr --file receivers.csv)

# Import an approved/curated KiwiSDR directory snapshot; new rows are inactive.
(cd backend && cargo run -p live-workers -- import-websdr --file kiwi.json)
```

`make live-once` is a manual smoke/backfill helper, not part of `make smoke`:
the test suite uses fixtures and local mocks, never the external APIs. The
WebSDR CSV has the columns `name,url,lat,lon,location_name,bands` and is
idempotent by URL; duplicate URLs in one file are collapsed to the first row.
The worker holds a Postgres advisory lock per source, so a second replica skips
a source instead of double-ingesting it. Poll intervals below the documented
minimums (the defaults for BrandMeister, FM Poland, and WebSDR) make
`live-workers` exit at startup; there is no fast-poll override.

The WebSDR receiver list is admin-curated, never scraped. The Kiwi importer
reads only a permissioned/approved JSON snapshot; imported rows are staged
inactive for admin review and never delete receivers missing from the file.
`websdr.org`'s live JSON explicitly forbids automated reuse without written
permission, so no directory scraper exists. Set `RF_ENV=production` on the live-workers resource: startup then refuses
`WEBSDR_ALLOW_PRIVATE=true`, so `WEBSDR_ALLOW_PRIVATE` stays `false` in
production. An explicitly empty `RF_ENV=` is rejected rather than treated as
unset; omit the variable only in development. The worker validates each receiver URL plus every redirect/DNS hop
against loopback, private, link-local, and multicast ranges. For every hop the
worker resolves the hostname once, validates every answer, and pins the
validated address in the request client with `resolve_to_addrs`; `Host` and TLS
SNI stay on the receiver hostname. Pinned checks force direct egress with
`.no_proxy()`, and network egress controls remain defense in depth. This closes
DNS rebinding for the pinned path; the fix is recorded in the
[deferred register](docs/superpowers/plans/2026-11-03-deferred-register.md).

Live worker environment variables:

| Key | Purpose |
| --- | --- |
| `LIVE_USER_AGENT` | Contactable User-Agent for source APIs, e.g. `"rf-platform-live-workers/0.1 (+https://example.org/contact)"`; quote values with spaces and set a real contact URL in production. |
| `LIVE_HTTP_TIMEOUT_SECS` | Per-request HTTP timeout, default `30`. |
| `LIVE_BRANDMEISTER_INTERVAL_SECS` | BrandMeister poll interval, default `900`; do not poll faster than 15 minutes. |
| `LIVE_FM_POLAND_INTERVAL_SECS` | FM Poland poll interval, default `600`. |
| `LIVE_WEBSDR_INTERVAL_SECS` | WebSDR health-check interval, default `300`. |
| `LIVE_WEBSDR_TIMEOUT_SECS` | Per-receiver WebSDR timeout, default `10`. |
| `WEBSDR_ALLOW_PRIVATE` | Allow private/loopback receiver URLs; development only, keep `false` in production. |
| `WEBSDR_IMPORT_BBOX` | `min_lon,min_lat,max_lon,max_lat` for the approved Kiwi import, default `14.0,49.0,24.5,55.0`. |
| `SONDEHUB_ENABLED` | Enable the SondeHub stream, default `true`. |
| `SONDEHUB_BBOX` | `min_lon,min_lat,max_lon,max_lat` for accepting new sondes, default `10,45,28,58`. |
| `SONDEHUB_TOPIC` | MQTT subscription topic, default `sondes/#`. Set it in the process environment when it contains `#`. |
| `SONDEHUB_MAX_RECONNECT_SECS` | Reconnect backoff cap, default `60`. |
| `SONDEHUB_ONCE_SECS` | How long `--once` streams SondeHub before exiting, default `30`. |
| `APRS_ENABLED` | Enable the receive-only APRS-IS stream, default `false`. Enabling requires a licensed `APRS_CALLSIGN`; `N0CALL` is rejected at startup. |
| `APRS_SERVER` | APRS-IS server, default `poland.aprs2.net`; fallback `APRS_FALLBACK_SERVER=euro.aprs2.net`. |
| `APRS_PORT` | Filtered APRS-IS port, must be `14580` (the full feed port `10152` is rejected). |
| `APRS_CALLSIGN` | Licensed sponsor callsign used only for the receive-only login; never commit a real callsign to the repository. |
| `APRS_PASSCODE` | Must be `-1`; the platform never transmits or generates a passcode. |
| `APRS_FILTER` | Login-line area filter, default `a/55.2/13.8/48.8/24.8`. |
| `APRS_BBOX` | Client-side position filter `min_lon,min_lat,max_lon,max_lat`, default `13.8,48.8,24.8,55.2`. |
| `APRS_RETENTION_HOURS` | APRS current-state retention, default `36`, clamped 24-48. |
| `APRS_ONCE_SECS` | How long `--once` reads APRS-IS before exiting, default `30`. |

### Live admin pages

All pages require the `admin` role and are linked from the user menu:

- `/admin/ingest-runs` — read-only run list with status, phase, prepared/total
  rows, write progress, inserted/updated/expired counts, and the `Zawieszony`
  (stalled) badge. See the
  [ingest operations runbook](docs/runbooks/ingest-operations.md).
- `/admin/data-status` — read-only dashboard with summary counts, active
  imports (phase, row progress, stalled writes), per-source UKE freshness,
  active-only data quality, live worker health, and database versions. The
  full snapshot refreshes every 60 s; active imports poll every 5 s.
- `/admin/workers` — read-only worker cards/table with status, last success,
  expected interval, items seen/changed, and last error; refreshed every 15 s.
- `/admin/web-sdrs` — create, edit, deactivate, and delete WebSDR receivers,
  including URL validation and the active toggle.
- `/admin/audit` — read-only audit log (`GET /api/v1/admin/audit`) with
  action, actor, and date-range filters, Polish outcomes (`Sukces`, `Odmowa`,
  `Błąd`), pagination, and a detail dialog that renders the stored `detail`
  JSON as plain text. Retention, security, and role rules are documented in
  the [admin audit runbook](docs/runbooks/admin-audit.md).
- `/admin/request-log` — read-only API request log browser
  (`GET /api/v1/admin/request-log`) with username (exact, case-insensitive),
  method, endpoint substring, status, and date-range filters, pagination,
  plain-text detail dialog (`query`, `query_keys`, `user_agent`), and CSV/JSON
  exports (`GET /api/v1/admin/request-log/export`, UI limit 10 000 rows, API
  max 50 000). The page describes the 30-day retention, does not store body,
  cookie, or secret data, and links to the RODO section on `/about`; see the
  [API request log runbook](docs/runbooks/api-request-log.md).
- `/admin/slo` — read-only SLO/health dashboard (`GET /api/v1/admin/slo`)
  with summary cards for sources in norm %, healthy workers %, and successful
  24 h imports (thresholds `>= 95` success, `>= 80` warning, `< 80` danger;
  `None` renders as neutral `Brak danych`), detail tables for sources, workers,
  and recent ingest failures, plus a **Backupy** section with “Backup PostGIS”
  and “Backup SeaweedFS” cards (last SUCCESS, age, size, `Aktualny`/
  `Nieaktualny` stale badge; missing rows render “Brak zapisu backupu” and no
  recent-runs table rows render an empty state) and the ten newest runs
  (kind/status/times/size/error). The backup section reports 24 h RPO, a 26 h
  (`93600` s) stale threshold, and a restore-drill note; `Zobacz szczegóły`
  links point to `/admin/data-status`, `/admin/workers`, and
  `/admin/ingest-runs`. Source rows
  are enabled + license-approved catalog entries; `UNTRIED` (no attempted
  freshness) is counted in `total` and separately, so
  `fresh_percent = fresh / total * 100` (`None` when `total = 0`). Worker
  health shares the `/admin/workers` rule (`expected_interval_secs * 2 + 60`).
  Ingest counters cover runs started in the trailing 24 h;
  `success_percent = succeeded / (succeeded + failed) * 100` (`None` without
  finished runs), and up to five recent failed runs expose only the existing
  admin error field. Healthchecks and network status remain outside the API and
  are covered by the runbook and external monitoring.

A worker is stale when `last_success_at` is older than
`expected_interval_secs * 2 + 60`; the 6b watchdog health loop uses the same
rule to notify the admin channel. A heartbeat without `last_success_at` or a
positive `expected_interval_secs` is treated as unknown and does not alert
until the worker reports its first usable success.

## Watchdogs

Step 6b adds per-user watchdogs. A watchdog combines one or more target filters
(area, TERYT code, frequency range, exact station, exact derived BTS site) with
an event-type filter and delivers matching platform events to a Discord webhook
or Telegram chat. All specified filters are ANDed; if a watchdog specifies a
filter and the entity lacks that value, it does not match. TERYT watchdogs match
UKE stations/channels only, because live repeaters have no TERYT code. A
`station_id` target matches only STATION and CHANNEL events for that station
(the channel candidate carries its parent station), never another station,
repeaters, or BTS sites. A `bts_site_key` target matches only `BTS_SITE`
alerts for that exact canonical `uke:<16 lowercase hex>` / `cell:<digits>` key;
it is trimmed and validated against the current derived `bts_sites` layer on
write. Station and BTS targets may coexist with each other and with the area,
TERYT, and frequency filters. Legacy payloads without the new fields remain
valid.

Supported events are station new/changed/expired, channel new/changed/expired,
repeater new/changed/status, and BTS new/changed/match-changed/expired
(`BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`, `BTS_EXPIRED`), grouped in the
UI under **BTS (warstwa pochodna)**. Sondes and WebSDR availability do not
generate alerts in Step 6. Channel expiry caused by a mass station expiry is
suppressed. An area-only BTS watchdog still works as before: a derived BTS site
has no TERYT code and no channel frequency, so a watchdog with only a TERYT or
frequency filter never matches a BTS event. Use `bts_site_key` to target one
BTS site, or give an area-only BTS watchdog an area filter (or a very large
radius for nationwide coverage); the UI states this limitation.

Each watchdog can also configure nightly quiet hours and a daily digest.
`quiet_hours_start_min`/`quiet_hours_end_min` are local minutes since midnight
in `Europe/Warsaw` (either both null or both set, distinct, 0–1439; a window
with start > end wraps past midnight). During quiet hours the dispatcher
defers non-test events by setting `next_attempt_at` to the next local quiet-end
instant (correct across midnight and DST) without changing status or attempt
count; `TEST` alerts bypass quiet hours. With `digest_enabled` and
`digest_hour` (0–23, default 8), non-test events stay `PENDING` for the bot's
digest pass instead of individual delivery, and `TEST` alerts are still sent
immediately. Quiet hours apply to the digest too: a daily digest due at
`digest_hour` inside a quiet window is pushed to that window's end and caught
up once the window ends, and no digest runs while quiet hours are active. Once
per local calendar day at or after its effective due instant, the digest pass
groups up to 100 due events into one message titled
`Podsumowanie dzienne: <watchdog name>` listing up to 20 entries with deep
links and `… i N więcej` when more are grouped. The pass claims the selected
events in a short transaction by setting their `next_attempt_at` to a 5-minute
delivery lease, commits, sends the grouped message (including WebPush), and
records the outcome in a second transaction; concurrent passes skip leased
events, and a crash after claiming leaves them `PENDING` until the lease
expires. Delivery is at-least-once across a crash between provider acceptance
and the completion commit. Success marks the grouped events `SENT` and records
`last_digest_at`, while failure leaves them pending and reschedules them
through the normal retry policy (a missing Telegram token or permanent response
marks them `FAILED`). A due watchdog with no events simply advances
`last_digest_at`.

### Delivery and retries

`watchdog-bot` runs a matcher (60 s), dispatcher (10 s) followed by the digest
pass on the same interval, health loop (60 s), and daily retention. The matcher
writes deduplicated rows to the `alert_events`
outbox; the dispatcher sends them and retries transient failures on the
**1 min, 5 min, 15 min, 1 h, 6 h** schedule. It makes up to 5 retries; the next
failed delivery marks the event `FAILED`. Discord 429 responses honor
`retry_after`; 4xx responses are
permanent failures. The outbox stores a sanitized reason such as
`retryable delivery failure (HTTP 503)` and redacts URLs and token-like text
from provider error details. Bodies are truncated to Discord 2000 and Telegram
4096 UTF-16 code units (the provider limit), so an emoji is never split. A
missing `TELEGRAM_BOT_TOKEN` fails Telegram delivery permanently with a clear
error. `alert_events.attempts` counts every delivery attempt, including a
successful one; `WATCHDOG_MAX_ATTEMPTS` is the separate retry budget.

The health loop probes `API_BASE_URL/health` and `/ready` and every
`worker_heartbeats` row, using the same stale rule as `/admin/workers`. A
worker without `last_success_at` or a positive `expected_interval_secs` is
treated as unknown and skipped until it reports a usable heartbeat, so startup
does not page operators. The loop sends an admin alert to
`WATCHDOG_ADMIN_DISCORD_WEBHOOK` and, when configured,
`WATCHDOG_ADMIN_TELEGRAM_CHAT_ID` on failure and recovery. Without an admin
channel it logs a warning and continues.

The watchdog cannot alert anyone about its own death: if the process crashes or
the whole host disappears, no health transition or dead-man ping runs. A
database outage inside a still-running process is different: the health pass
returns an error, admin delivery may fail while the database is unreachable,
but the process still pings the dead-man switch because it is alive. Set
`WATCHDOG_HEALTHCHECK_URL` to an external dead-man switch (Healthchecks.io,
self-hosted Uptime Kuma, or an equivalent) that expects a ping every
`WATCHDOG_HEALTH_SECS`. The watchdog sends one `GET` with a 5 s timeout after
every completed health pass, including a pass that failed on a database error
while the process stayed alive. A failed ping only logs a warning with a
generic reason or HTTP status; the URL itself is never logged because it may
contain a monitor token. Configure the external monitor to alert when pings are
missing for longer than two intervals plus a grace period. Pause or silence the
external monitor during a planned shutdown; otherwise it alerts on the expected
gap. Health state is in memory, so after a restart the first unhealthy
observation (and the later recovery) alerts again even if the pre-restart
process had already reported it.

Set `RF_ENV=production` on the watchdog resource. In production the process
refuses to start unless `PUBLIC_BASE_URL` is a public `https://` origin; empty,
localhost, loopback, private, and plain-HTTP origins are rejected, so alert
deep links cannot silently point at a developer machine or leak over plain
HTTP.

### Ownership and limits

Owners manage their own watchdogs. Admins may list all watchdogs with
`?all=true` and may also update, delete, test, and read events for any
watchdog; `target_endpoint` is returned only to the owner and is masked for
non-owners, including admins. A user can have at most 20 watchdogs, create at
most 10 per hour, and queue a test alert at most once per minute per watchdog.
Webhook URLs and bot tokens are never logged. Telegram targets are numeric chat
ids or `@channel` names; Discord targets must start with
`https://discord.com/api/webhooks/` or
`https://discordapp.com/api/webhooks/`.

The UI at `/watchdogs` lists name, channel, target type, filters, event types,
active state, and last alert, with create/edit, test, and delete actions. The
create/edit dialog lets you pick a station (`Stacja`, debounced search over
`/api/v1/search`) and a BTS site (`BTS`, operator and site key), clear either
target, and edit the event-type selection; selecting a station or BTS target is
enough to satisfy the target requirement, and clearing an edited target sends
`null` so the stored target is removed. The **Harmonogram** section has a
`Cisza nocna (Europe/Warsaw)` checkbox with `type="time"` start/end inputs
(validated to differ, converted to/from minutes) and a `Dzienny digest`
checkbox with an hour selector (`o 08:00`); disabling quiet hours sends both
bounds as `null`. The filter summary shows station and BTS
targets as links to `/map?station=<id>` and `/bts?site=<key>`, plus
`Cisza 22:00–07:00` and `Digest 08:00` when configured. Station detail
has an **Obserwuj stację** button and BTS detail has an **Obserwuj BTS** button;
both open the watchdog dialog prefilled with that target and sensible default
event types, then show an **Utworzono watchdog** toast whose action navigates to
`/watchdogs`. The recent-alerts table shows time, event, title, status, and
attempts, never the endpoint. `/admin/alerts` is the read-only admin outbox
view. The watchdog dialog also has a **Tryb celu** selector with a **Przelot
satelity** mode: it searches `GET /api/v1/satellites?q=&limit=5` (debounced
250 ms), stores `satellite_norad_id`, `satellite_min_elevation_deg` (0–90),
`satellite_notify_before_min` (0–180), uses the observer `center` coordinates
(radius ignored), and submits only `event_types: ["SATELLITE_PASS"]` while
blocking mixture with station/BTS/TERYT/frequency targets. The summary shows
`Przeloty: <satelita> (min. X°, Y min przed)` linked to
`/open-data/satellites?sat=<norad_id>`.

Each user can also expose their recent alerts as a public Atom 1.0 feed. The
section **Kanał Atom (RSS/Atom)** at `/watchdogs` shows whether an address is
active, its creation and last-use times, and buttons to **Wygeneruj adres
Atom**, **Obróć adres**, or **Odwołaj** (rotation and revocation ask for
confirmation). The raw address is displayed only once, right after creation or
rotation, in a readonly field with **Kopiuj**; it is never returned by a later
GET or kept in the query cache, so reloading the page cannot reveal it again.
The warning tells the owner to copy the address immediately because the secret
cannot be shown again. One token per user can be active: rotation replaces the
stored hash and invalidates the previous feed URL immediately; revocation
deletes it and is idempotent. The token is 32 random bytes encoded as base64url
with the `rfwf_` prefix, and only its SHA-256 hex digest is stored in
`watchdog_feed_tokens`; the raw token and hash are never logged. The frontend
Nginx access log masks the feed path as
`/api/v1/feeds/watchdogs/<redacted>.atom`, the feed location disables Nginx
error logging to avoid echoing the token on upstream failures, and API request
tracing spans also redact the token; proxy logs outside those layers must be
restricted and masked as noted in
[`deploy/coolify.md`](deploy/coolify.md#4-api). The public feed
is intentionally outside session auth and CSRF, validates the token shape
(`^rfwf_[A-Za-z0-9_-]{40,100}$`), answers `404` with the JSON error envelope
for invalid, unknown, rotated, or revoked tokens, updates `last_used_at`, and
returns at most 50 recent alert events for the owner, newest first. It never
includes `target_endpoint`, `payload`, `dedupe_key`, or `user_id`. The response
is Atom 1.0 XML (`application/atom+xml; charset=utf-8`,
`Cache-Control: no-store`, `X-Content-Type-Options: nosniff`) with `<feed
xml:lang="pl">`, `<title>RF Platform — alerty</title>`,
`<id>urn:rf-platform:feeds:watchdogs</id>`, a self link, and entries with
`<id>urn:rf-platform:alert:{uuid}</id>`, escaped title/body, RFC3339 timestamp,
`<author><name>RF Platform</name></author>`, and an alternate deep link:
`STATION`/`CHANNEL` → `/map?station=<id>`, `REPEATER` →
`/map?live=repeater%3A<id>`, `BTS_SITE` → `/bts?site=<encoded site_key>`, and
`TEST`/other → `/watchdogs`. XML escaping drops XML 1.0-invalid control
characters before applying the shared `xml_escape` helper. When the API has
`PUBLIC_BASE_URL` configured, the self and alternate links are absolute with
that origin; otherwise they remain relative paths.

### Local watchdog commands

```bash
# Unit tests; no database or network access.
make watchdog-test

# Ignored DB tests; needs a migrated PostGIS selected by DATABASE_URL.
make watchdog-db-test

# One matcher, dispatcher, health, and maintenance pass. This can deliver
# queued alerts to the configured endpoints, so point it at test channels only.
make watchdog-once
```

`watchdog-once` is a manual smoke/operations helper, not part of `make smoke`.
The test suite uses local mock servers and never contacts Discord, Telegram, or a
real push service. WebPush tests generate throwaway VAPID/subscription keys at
runtime and send through a test-only sender wrapper against localhost; the
production endpoint allowlist is not weakened.

Watchdog environment variables:

| Key | Purpose |
| --- | --- |
| `DATABASE_URL` | PostgreSQL connection string; required. |
| `API_BASE_URL` | API base URL for health probes, default `http://api:8080`. |
| `PUBLIC_BASE_URL` | Public frontend origin used in alert deep links, default `http://localhost:5173`; in production it must be a public `https://` origin, and empty, localhost, loopback, or private addresses are rejected. |
| `RF_ENV` | `development` (default) or `production`. With `production`, the watchdog refuses to start unless `PUBLIC_BASE_URL` is a public `https://` origin. An explicitly empty `RF_ENV=` is rejected. |
| `WEBPUSH_VAPID_PUBLIC_KEY` | Base64url VAPID public key shared with the API; empty locally, Coolify only in production. |
| `WEBPUSH_VAPID_PRIVATE_KEY` | Base64url VAPID private key for signing push requests; secret, Coolify only, redacted from `Debug`. |
| `WEBPUSH_SUBJECT` | Optional VAPID contact URI (`mailto:...`) used as the `sub` claim. |
| `WATCHDOG_HEALTHCHECK_URL` | Optional external dead-man switch URL pinged after every completed health pass; a failed ping only warns. |
| `TELEGRAM_BOT_TOKEN` | Bot token for Telegram delivery; secret, Coolify only. |
| `WATCHDOG_ADMIN_DISCORD_WEBHOOK` | Admin health-alert Discord webhook; secret, Coolify only. |
| `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID` | Optional admin Telegram chat id for health alerts. |
| `WATCHDOG_POLL_SECS` | Matcher interval, default `60`. |
| `WATCHDOG_DISPATCH_SECS` | Dispatcher interval, default `10`. |
| `WATCHDOG_HEALTH_SECS` | Health-loop interval, default `60`. |
| `WATCHDOG_MAX_ATTEMPTS` | Delivery retries before `FAILED`, default `5`. |
| `WATCHDOG_INGEST_STALE_SECS` | Maximum age of the newest successful ingest run, default `3024000` (35 days). |
| `WATCHDOG_INGEST_RUNNING_MAX_SECS` | Maximum time a `RUNNING` ingest is treated as in progress, default `86400` (24 hours). |
| `WATCHDOG_INGEST_SOURCES` | Monitored ingest sources, default `RRL,RADIOLINK,PWP,BROADCAST_RADIO,BROADCAST_TV,AMATEUR,GSM,AIRPORT,REGISTRY,PKP`; set `WATCHDOG_INGEST_SOURCES=none` to disable ingest monitoring. |

The health loop also reads the newest `ingest_runs` row per configured source.
It sends an admin alert when a source has no run at all, its newest run is
`FAILED`, its newest successful run is older than `WATCHDOG_INGEST_STALE_SECS`,
or a `RUNNING` run has been in progress longer than
`WATCHDOG_INGEST_RUNNING_MAX_SECS`. A `RUNNING` run within that limit is treated
as healthy, so a normal long ingest does not alert. Like API and worker alerts,
ingest alerts fire only on a healthy/unhealthy transition, so a persistently
stale or stuck source is reported once rather than every pass. Set
`WATCHDOG_INGEST_SOURCES=none` to disable ingest staleness monitoring
entirely; the health pass then skips the `ingest_runs` query. The transition
state is in memory, so a watchdog restart re-alerts once for every source that
is still failing or stale when the new process starts.

Retention: `SENT` alerts older than 30 days and `FAILED`/`SKIPPED` alerts older
than 90 days are pruned daily; `PENDING` alerts are never pruned.

### Watchdog deployment

The CI build of `backend/Dockerfile.watchdog` produces `watchdog-bot` in
release mode, copies it into `debian:trixie-slim` with `ca-certificates`, and
runs as the unprivileged `rf` user (uid 10001). The entrypoint is
`/app/watchdog-bot`; the default command is `run`. In Coolify it is a Docker
image application (`rf-watchdog`,
`ghcr.io/kubaeror/rf-platform/watchdog:sha-<commit>`) with **no public port**
and no domain, restart always, one replica, and manual deployments only.
Coolify does not build it; see the
[conversion checklist](deploy/coolify.md#converting-a-git-application-to-a-docker-image).
Secrets belong in Coolify, never in the repository. See
[`deploy/coolify.md`](deploy/coolify.md).

## API

The API is private: **all routes require an authenticated session**, except
`GET /health`, `GET /ready`, `GET /api/v1/config`,
`POST /api/v1/auth/login`, the public
token-gated Atom feed `GET /api/v1/feeds/watchdogs/{token}.atom`, and the
bearer-token-gated operations endpoint `GET /metrics` (which returns `404`
unless explicitly enabled with a token). The feed token is the only credential
for the feed path; invalid, unknown, rotated, or revoked tokens return `404`.
There is no other public data endpoint.

### Health and readiness

- `GET /health` — liveness. Always returns `200` with `{"status":"ok"}` while
  the process is running; it does not touch dependencies. Use it as the
  process-liveness probe and for restart decisions.
- `GET /ready` — readiness. Checks PostgreSQL (`SELECT 1`), the applied schema
  version (`SELECT max(version) FROM _sqlx_migrations WHERE success` must be at
  least `EXPECTED_SCHEMA_VERSION` in
  `backend/crates/api-server/src/lib.rs`, currently `59`), and Redis (`PING`)
  with a 2 second timeout. Returns `200` with
  `{"status":"ready","db":"ok","redis":"ok"}`, or `503` with
  `{"status":"not_ready"}` when a dependency is unavailable or the schema is
  behind the binary. The response never includes the found version; the
  mismatch is logged at error level. Use it as the traffic-gating probe.
  `EXPECTED_SCHEMA_VERSION` must be bumped in the same change that adds a
  migration under `backend/migrations/`; if it is not bumped, `/ready` can
  report ready for a database that is missing the newest migration.

Both endpoints are unauthenticated so Coolify and uptime checks can reach them.

### Authentication

| Method | Path | Purpose |
| --- | --- | --- |
| `POST` | `/api/v1/auth/login` | Exchange `{"username","password"}` for a session. Public. |
| `POST` | `/api/v1/auth/logout` | Delete the current session and clear cookies. |
| `GET` | `/api/v1/auth/me` | Return the current `{"user":{"id","username","role"}}`. |
| `POST` | `/api/v1/auth/change-password` | Change `{"current_password","new_password"}` and revoke other sessions. |

Login sets two `SameSite=Lax` cookies: `rf_session` (`HttpOnly`, the session
token) and `rf_csrf` (readable by the frontend). Every authenticated
state-changing request must echo the CSRF cookie in the `x-csrf-token` header;
`GET`/`HEAD`/`OPTIONS` are exempt, and the public `POST /api/v1/auth/login` is
the only state-changing exception. Send both cookies back on every request.
`COOKIE_SECURE=true` adds the `Secure` flag and is required behind HTTPS.
Set `RF_ENV=production` for production deployments: the API refuses to start
when `COOKIE_SECURE` is not `true` or `WEBSDR_ALLOW_PRIVATE` is not `false`.
Unknown or explicitly empty `RF_ENV` values also fail startup; `SESSION_TTL_DAYS` must be 1–365,
`LOGIN_MAX_ATTEMPTS` 1–100, and `LOGIN_WINDOW_SECS` 60–86400.

Sessions expire after `SESSION_TTL_DAYS`. Failed logins are rate-limited per
username and client IP (the last `X-Forwarded-For` hop appended by the trusted
proxy, else the socket address) to `LOGIN_MAX_ATTEMPTS` per
`LOGIN_WINDOW_SECS`; a successful login resets the counter. The API uses Redis
for this limiter, so Redis must be reachable for login to work.

Example login and authenticated request:

```bash
curl -sS -c /tmp/rf-cookies.txt -H 'content-type: application/json' \
  -d '{"username":"admin","password":"<password>"}' \
  http://localhost:8080/api/v1/auth/login

curl -sS -b /tmp/rf-cookies.txt http://localhost:8080/api/v1/auth/me
```

### Public data-source catalog

`GET /api/v1/data-sources` is available to every authenticated user. It returns
`{"generated_at":"...","sources":[...]}` ordered by `category`, `name`, and
`key`, with only the explicit allowlist `key`, `name`, `category`, `license`,
`attribution`, `terms_url`, `enabled`, `license_status`, `data_freshness`, and
`last_success_at`. `terms_url` is emitted only when it parses as an absolute
`http` or `https` URL; any other value becomes `null`. The query joins
`source_catalog` with `source_freshness` and never selects `api_key_env`,
`bulk_source_url`, `privacy_review`, `confidence`, `refresh_interval_secs`,
`daily_budget`, or `auth_mode`, nor any secret value or data table row.
Pending and disabled catalog entries remain visible for the About page so
their status is explicit. The endpoint returns `401` without a session.

### Admin bootstrap and maintenance

Create the first admin after migrations, before starting the API for the first
time:

```bash
# Build once, then seed. The generated password is written to
# .secrets/admin-initial.txt (gitignored, mode 0600).
(cd backend && cargo build -p api-server)
API_SERVER_BIN=backend/target/debug/api-server ADMIN_USERNAME=admin \
  ./scripts/seed-admin.sh

# Equivalent direct command; the password is read from stdin.
printf '%s\n' '<password>' | \
  api-server admin create --username admin --password-stdin
```

`scripts/seed-admin.sh` refuses a duplicate username, so it is a one-off
bootstrap. Passwords must be **12–128 characters**, must not be blank, and must
not equal the username (Unicode-aware, case-insensitive). The same policy applies to admin
user creation, admin password resets, and self-service password changes. Create
additional accounts through the admin API. After deploying
migrations `0007_state_history.sql` and `0009_watchdogs.sql` to a database that
already holds stations, rebuild the derived state-history tables once:

```bash
DATABASE_URL="$RF_MAINT_DATABASE_URL" api-server admin backfill-state
```

The backfill truncates the derived state-history tables, so use the `rf_maint`
role (`RF_MAINT_DATABASE_URL`) or the owner role in a one-off job, never
`rf_api`. It prints the number of station, channel, and network-site state rows
written. It requires both migrations: `0009_watchdogs.sql` provides the
`alert_scan_state` row it locks and advances so a backfill cannot replay
rebuilt channel history as new alerts.

City-only geocoding uses the pinned GeoNames reference table documented in
[`data/geonames-pl-cities.README.md`](data/geonames-pl-cities.README.md).
`0015_city_centroids.sql` intentionally seeds no rows: while the table is
empty, city geocoding is inert and city-only stations keep `UNKNOWN`. Import
the TSV, then backfill existing city-only stations (`--dry-run` first):

```bash
docker compose cp data/geonames-pl-cities.tsv postgis:/tmp/geonames-pl-cities.tsv
docker compose exec -T postgis psql -U rf -d rf_platform -v ON_ERROR_STOP=1 <<'SQL'
BEGIN;
TRUNCATE city_centroids;
CREATE TEMP TABLE city_centroids_staging (
    name text NOT NULL, normalized_name text NOT NULL,
    lat double precision NOT NULL, lon double precision NOT NULL
);
\copy city_centroids_staging (name, normalized_name, lat, lon) \
  FROM '/tmp/geonames-pl-cities.tsv' WITH (FORMAT csv, DELIMITER E'\t', HEADER true)
INSERT INTO city_centroids (name, normalized_name, lat, lon, source_version, attribution)
SELECT name, normalized_name, lat, lon, '2026-11-07', 'GeoNames, CC BY 4.0'
FROM city_centroids_staging;
COMMIT;
SQL

# Preview the number of existing rows that would receive a centroid, then apply.
api-server admin backfill-city-centroids --dry-run
api-server admin backfill-city-centroids
```

The import truncates and replaces `city_centroids` inside one transaction, so
it is repeatable. The backfill only needs `DATABASE_URL`; it updates live
station state and the GeoNames provenance row and is idempotent.

### Operational modes and feature flags (migration 0058)

`GET /api/v1/config` is public (no session, outside CSRF) and returns only
`{ maintenance_mode, read_only_mode, features: { experimental_map_layers },
version }`; `version` is the API crate version. The response is `no-store` and
never contains credentials, database/Redis details, or user data. Flag reads
use a per-`AppState` `RwLock` cache with a 5 s TTL.
`PATCH /api/v1/admin/flags/{key}` invalidates the local replica immediately, while other API replicas may
be up to 5 s stale. Database errors fail open: the public config still returns
200 with all flags disabled and the middleware does not block requests, so a
database blip cannot lock users out or break the login/maintenance screen; the
failure is logged and cached for the same TTL.

The protected router runs `feature_flag_middleware` after `require_auth` and
`require_csrf`, before handlers. Admins bypass both modes. For regular users:

- `maintenance_mode` blocks every protected route with `503
  {"error":{"code":"maintenance_mode","message":"service is under
  maintenance"}}` except the auth exceptions `/api/v1/auth/me`,
  `/api/v1/auth/logout`, and `/api/v1/auth/change-password`. Public routes
  (`/api/v1/config`, `/api/v1/auth/login`, `/health`, `/ready`, `/metrics`) are
  unaffected. Because the middleware runs inside auth/CSRF, unauthenticated
  requests remain `401` and missing CSRF remains `403`.
- `read_only_mode` blocks unsafe methods (`POST`/`PATCH`/`PUT`/`DELETE`)
  outside `/api/v1/auth/*` with `503 {"error":{"code":"read_only_mode",
  "message":"service is in read-only mode"}}`; reads, HEAD/OPTIONS, SSE, and
  auth routes keep working. When both flags are on, `maintenance_mode` takes
  precedence. CSRF is still validated before a mutation can receive the 503.

`GET /api/v1/admin/flags` returns `{ flags: FlagRow[] }` sorted by key, where
`FlagRow` is `{ key, enabled, description, updated_by_username, updated_at }`.
`PATCH /api/v1/admin/flags/{key}` accepts only `{"enabled": bool}`, updates
`updated_by` to the current admin and the trigger-maintained `updated_at`,
invalidates the local flag cache, and returns the updated row. The key
allowlist is exactly `maintenance_mode`, `read_only_mode`, and
`experimental_map_layers`; unknown keys return `404 feature_flag_not_found`,
unknown/typed-invalid bodies return `422`, and the existing admin audit
middleware records the mutation automatically (including 403 denials).

Frontend: `ConfigProvider` lives in `RootLayout` outside `AuthProvider`, polls
`GET /api/v1/config` every 30 s and on window focus, renders children
immediately with fail-open defaults (`maintenance_mode=false`,
`read_only_mode=false`, `experimental_map_layers=false`, `version=null`), and
keeps defaults on error. Non-admin users see the full-screen
**„Trwają prace konserwacyjne…”** `MaintenanceScreen` (with **Odśwież**, plus
**Wyloguj się** only when signed in) on every route including `/login`;
unauthenticated visitors have no logout button. Admins bypass it and see the
yellow **„Tryb konserwacji włączony”** banner with a `/admin/flags` link.
Read-only mode shows **„Tryb tylko do odczytu — zmiany są chwilowo wyłączone”** to regular users and a matching banner with the flags link to
admins. `apiErrors` maps both 503 codes to Polish messages for forms that still
attempt writes. `experimental_map_layers` gates the BTS cluster, BTS heatmap,
and Maidenhead grid toggles (and renders those layers only when enabled); the
map layer manager hides them by default. The offline map pack is not
implemented per the ToS gate in
[`docs/runbooks/offline-map-pack.md`](docs/runbooks/offline-map-pack.md), so
there is no offline-pack toggle to gate. The lazy `/admin/flags` page (**Flagi
systemu**) is admin-only, listed in `searchStatic` and the **System** admin
navigation, shows each flag's description, switch, editor and timestamp, asks
for confirmation before enabling `maintenance_mode` or `read_only_mode`
(„Użytkownicy stracą dostęp do…”), links to `/admin/audit`, updates the flags
and public config queries, and shows loading/error/retry/empty states.

Emergency procedure: an admin toggles the flag at `/admin/flags`; if the UI is
unavailable, run as the owner role
`UPDATE feature_flags SET enabled = false WHERE key = 'maintenance_mode';`
(and/or `read_only_mode`), then allow up to 5 s per replica for the cache to
expire (restarting API replicas makes it immediate). Do not edit the table as
`rf_api` from the shell; `scripts/check-db-roles.sh` enforces `rf_api` DML only
for the API process and `rf_backup` SELECT only.

### Admin user management

All admin routes require the `admin` role. They never return `password_hash`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/admin/users` | List users. Query: `q`, `limit` (1–200), `offset`. |
| `POST` | `/api/v1/admin/users` | Create `{"username","password","role"}`; role is `admin` or `user`. |
| `PATCH` | `/api/v1/admin/users/{id}` | Update `role`, `is_active`, or `password`; password resets and deactivation revoke sessions. |
| `GET` | `/api/v1/admin/ingest-runs` | Read-only ingest status. Query: `status` (`RUNNING`, `SUCCEEDED`, `FAILED`), `source_type`, `limit`, `offset`. |
| `GET` | `/api/v1/admin/data-status` | Read-only data snapshot: database versions, counts, active-only quality, source freshness, active runs, and workers. |
| `GET` | `/api/v1/admin/audit` | Read-only admin audit log, sorted `created_at DESC, id DESC`. Query: `action` (exact), `actor` (exact username), `from`/`to` (inclusive RFC3339, `from <= to`), `limit` (1–200), `offset`. |
| `GET` | `/api/v1/admin/request-log` | Read-only API request log, sorted `created_at DESC, id DESC`. Query: `username` (exact case-insensitive, max 128 chars), `method` (exact allowlist `GET`/`POST`/`PUT`/`PATCH`/`DELETE`/`HEAD`/`OPTIONS`), `route` (literal case-insensitive substring, max 120 chars), `status` (100–599), `from`/`to` (inclusive RFC3339, `from <= to`), `limit` (clamped 1–200, default 50), `offset`. Returns `Page<RequestLogEntry>`; redacted log columns only. |
| `GET` | `/api/v1/admin/request-log/export` | Admin-only attachment export with the same filters. Required `format=csv|json`; `limit` (1–50,000, default 10,000). CSV header `id,created_at,username,method,route,query,query_keys,status,duration_ms,response_bytes,source_ip,user_agent`; JSON `{generated_at,filters,row_count,limit,truncated,items}`. Headers include `Content-Disposition: attachment; filename="rf-request-log-YYYYMMDD.<ext>"`, `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, and `X-Export-Truncated: true|false`. |
| `GET` | `/api/v1/admin/slo` | Read-only SLO/health snapshot: enabled+approved source freshness (`FRESH`/`STALE`/`UNTRIED`, `fresh_percent` over all monitored sources), worker health (`HEALTHY`/`UNHEALTHY`/`UNKNOWN`/`NEVER_RUN`), trailing-24h ingest counters with up to five recent failures, and `backups` (`rpo_hours: 24`, `stale_after_secs: 93600`, latest SUCCESS `postgis`/`seaweedfs` rows with kind/status/started_at/finished_at/age_seconds/size_bytes/stale/error or `null`, plus ten newest `recent_runs` with id/kind/status/started_at/finished_at/size_bytes/error). Admin-only, read-only; reads migration 0057 `backup_runs` via `rf_api` SELECT. |
| `GET` | `/api/v1/admin/flags` | List the allowlisted flags as `{ flags: [{ key, enabled, description, updated_by_username, updated_at }] }`, sorted by key. Admin-only, read-only. |
| `PATCH` | `/api/v1/admin/flags/{key}` | Toggle one of `maintenance_mode`, `read_only_mode`, `experimental_map_layers` with `{"enabled": bool}`; updates `updated_by`/`updated_at`, invalidates the local 5 s flag cache, returns the updated `FlagRow`, and is recorded in `admin_audit_log`. Unknown keys return `404 feature_flag_not_found`; invalid bodies return `422`. |
| `GET` | `/api/v1/admin/workers` | Worker heartbeats with derived `healthy` and `age_seconds`. |
| `GET` | `/api/v1/admin/web-sdrs` | All WebSDR receivers, including inactive. |
| `POST` | `/api/v1/admin/web-sdrs` | Create a receiver; URL is validated and must be http/https. |
| `PATCH` | `/api/v1/admin/web-sdrs/{id}` | Update name, URL, location, bands, notes, or active state. |
| `DELETE` | `/api/v1/admin/web-sdrs/{id}` | Delete a receiver and its checks. |
| `GET` | `/api/v1/admin/alert-events` | Alert outbox with status filter; no endpoints, payloads, or dedupe keys. |
| `GET` | `/api/v1/admin/bts/overview` | Read-only source state for `BTS_MATCH` and `OPENCELLID`, `bts-matcher` worker/run state, derived counts, and active admin decisions. |
| `GET` | `/api/v1/admin/bts/quality` | Read-only current-snapshot quality aggregates: totals/ratios, confidence and location-delta buckets, freshness, and recent matcher runs; aggregates only, never raw payloads. |
| `GET` | `/api/v1/admin/bts/operator-aliases` | Every MNC → operator alias, active or inactive. |
| `POST` | `/api/v1/admin/bts/operator-aliases` | Create/upsert `{"mcc","mnc","operator_key","operator_name","is_active"}`; `mcc` defaults to 260. |
| `PATCH` | `/api/v1/admin/bts/operator-aliases/{mcc}/{mnc}` | Update `operator_key`, `operator_name`, or `is_active`. |
| `DELETE` | `/api/v1/admin/bts/operator-aliases/{mcc}/{mnc}` | Hard-delete an alias; the matcher falls back to its built-in map. |
| `GET` | `/api/v1/admin/bts/ambiguous` | Gated-visible AMBIGUOUS cells with compatible UKE candidates and active overrides. |
| `GET` | `/api/v1/admin/bts/overrides` | Every active match override. |
| `POST` | `/api/v1/admin/bts/overrides` | Create `{"cell_site_id","action","target_site_key","reason"}`; `MATCH` validates the target with the matcher's operator/technology policy. |
| `DELETE` | `/api/v1/admin/bts/overrides/{id}` | Soft-revoke an override; the next matcher run uses the automatic result. |

An admin cannot deactivate or demote their own account.

BTS admin routes require the `admin` role and mutations require CSRF. The
overview and review queue expose derived summaries only — never raw payloads
or source tokens. The matcher applies operator aliases only for
MCC 260, and the overview counts that applied set; `MATCH` override targets
must be current `uke:` sites compatible with the cell operator and technology.

Password create/update/reset paths enforce 12–128 characters, reject a blank
password, and reject a password equal to the target username (Unicode-aware,
case-insensitive). A rejected request returns `400` and no account or session is changed.

### Admin audit log

Every state-changing admin request under `/api/v1/admin/` (`POST`, `PUT`,
`PATCH`, `DELETE`) is appended by middleware to `admin_audit_log` with the
authenticated actor (`actor_user_id`/`actor_username`), normalized
`action` (`METHOD /api/v1/admin/...` with UUID/numeric/`uke:`/`cell:`
segments replaced by `:id`, max 120 chars), `target_type`/`target_id`,
outcome (`SUCCESS`, `DENIED`, `ERROR`), a small `detail` object containing
only `method` and `path`, `source_ip`, and `created_at`. `403` denials from
the admin guard are recorded as `DENIED` with the actor; unauthenticated
`401`s and `GET`/`HEAD`/`OPTIONS` reads are not recorded. Request bodies, query
strings, headers, cookies, passwords, and tokens never enter the audit log.
The table is append-only (`rf_api` SELECT/INSERT only, never UPDATE/DELETE or
TRUNCATE); retention is 365 days with owner-only manual cleanup. See the
[admin audit runbook](docs/runbooks/admin-audit.md).

### API request log

The request-log middleware records one row per HTTP request in
`api_request_log` (migration `0053`): authenticated actor (`user_id`,
`username`), method, normalized `route` (UUID/numeric/`uke:`/`cell:`
segments become `:id`; the public feed token in
`/api/v1/feeds/watchdogs/<token>.atom` is masked as `[redacted]`), redacted
`query` and sorted unique `query_keys` (each key name truncated to 100 characters
before deduplication and pair rendering), `status`, `duration_ms`,
optional response `Content-Length` as `response_bytes`, trusted-proxy
`source_ip`, and `User-Agent` truncated to 300 characters. Request bodies, cookies,
authorization/CSRF headers, raw feed tokens, and raw values of sensitive query
keys (`token`/`secret`/`password`/`passcode`/`key`/`auth`/`csrf`/`code`
substrings or `api_key`) are never stored. `401` responses have no actor;
`403` responses from protected/admin guards keep the actor set by
`require_auth`. Entries are queued non-blockingly; a full queue drops entries
and increments a counter without changing the response. A background writer
batches 100 rows or 500 ms, and a pruner deletes rows older than the configured
retention (default 30 days, clamp 1–365) every 6 h in batches of 10,000
(`API_REQUEST_LOG_ENABLED`, `API_REQUEST_LOG_RETENTION_DAYS`,
`API_REQUEST_LOG_QUEUE_CAPACITY`). The table allows `rf_api`
SELECT/INSERT/DELETE (never UPDATE/TRUNCATE) and `rf_backup` SELECT. Admin
list/export (`/api/v1/admin/request-log`, `/api/v1/admin/request-log/export`)
and the UI browser at `/admin/request-log` apply the same filters and expose
only the already-redacted log columns; no bodies, cookies, or secrets are
returned or exported. See the
[API request log runbook](docs/runbooks/api-request-log.md).

### Prometheus metrics

`GET /metrics` exposes Prometheus text format `0.0.4` for scraping from the
internal Coolify/Docker network. It is mounted on the public router (outside
session/CSRF) but requires `Authorization: Bearer <METRICS_BEARER_TOKEN>`
compared in constant time. `METRICS_ENABLED=false` or a missing/empty
`METRICS_BEARER_TOKEN` makes the endpoint return `404` without failing startup;
a missing or wrong token returns `401` with `WWW-Authenticate: Bearer`, and a
valid token returns `200` with `Content-Type:
text/plain; version=0.0.4; charset=utf-8` and `Cache-Control: no-store`.
Non-GET methods (including `HEAD`) return `405` with `Allow: GET` and never
render metrics. The token is redacted from `Debug` and never logged.

Metrics:

- `rf_http_requests_total{method,route,status}` — counter for every response
  except `/metrics` itself; `route` uses the request-log normalization
  (UUID/numeric/`uke:`/`cell:` → `:id`, feed token → `[redacted]`, query/IP/
  headers/body never labeled), is capped at 200 distinct routes with overflow
  mapped to `other`, and status is the exact numeric code (`4xx`/`5xx`
  distinguishable).
- `rf_http_request_duration_seconds_bucket{method,route,le}` +
  `_sum`/`_count` — histogram with buckets `0.05, 0.1, 0.25, 0.5, 1, 2.5, 5,
  10` seconds.
- `rf_request_log_dropped_total` — counter (no labels) for total dropped
  request-log queue entries from `RequestLogHandle.dropped`.
- `rf_sources_enabled_total`, `rf_sources_stale_total`, `rf_workers_total{state}`
  (`healthy|unhealthy|unknown|never_run`), `rf_ingest_runs_24h{status}`,
  `rf_alert_events_pending_total` — read-only database gauges aligned with
  `/api/v1/admin/slo` and `/api/v1/admin/workers`, refreshed every 60 s in the
  background and on demand with a 15 s cache (2 s timeout). Gauge query errors
  are logged with `tracing::error!` without sensitive data; `/metrics` still
  returns `200` with available metrics.
- `rf_backup_last_success_timestamp_seconds{kind}` — latest successful backup
  timestamp per kind (`POSTGIS`/`SEAWEEDFS`) from `backup_runs` (migration
  0057, only SUCCESS rows with `finished_at`; newest wins). Both kinds always
  emit a series; a kind with no successful run reports `0` so the 26 h stale
  alert also catches a never-succeeded backup. If collection fails the error is
  logged and the scrape still returns `200`.

Example alert rules (5xx ratio > 5%, p95 > 2 s, scrape missing, sources stale,
unhealthy workers, request-log drops, backup age > 26 h) live in
`deploy/prometheus/alerts.yml`. See the
[metrics runbook](docs/runbooks/metrics.md) for scrape config, token rotation,
cardinality, and disabling.

### Stations and time travel

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/stations` | Paginated station list. Query: `q`, `kind`, `status`, `source_type`, `bbox=min_lon,min_lat,max_lon,max_lat`, `as_of`, `limit` (1–200), `offset`. |
| `GET` | `/api/v1/stations/{id}` | Station detail with channels and provenance metadata (never raw source records). |
| `GET` | `/api/v1/stations/{id}/history` | Paginated `station_history` change log. Query: `limit`, `offset`. |
| `GET` | `/api/v1/stations/diff` | Historical diff between two snapshots. Required `from`/`to` (`YYYY-MM-DD`, `from <= to`, range ≤ 3660 days); `limit` (1–200, default 50) and `offset`. Returns `from`, `to`, totals (`added`, `removed`, `changed`, `unchanged`), and paginated `items` excluding unchanged stations. |

`as_of=YYYY-MM-DD` (on or after `2026-01-01`) reads the latest
`station_state_history` row at or before that date, giving exact historical
state rather than the current row. Omit it for live data.

### Changes feed and station diff

Both endpoints require a session and return JSON with `Cache-Control: no-store`.
`GET /api/v1/bts/events` exposes the append-only BTS site-event history
(`BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`, `BTS_EXPIRED`) as
`Page<BtsSiteEventSummary>`, sorted `created_at DESC, id DESC`. Optional
filters are `event_type` (strict case-sensitive uppercase allowlist: `BTS_NEW`,
`BTS_CHANGED`, `BTS_MATCH_CHANGED`, or `BTS_EXPIRED`; surrounding whitespace
is trimmed, blank/whitespace is treated as absent, and any other value including
lowercase returns `400`) and
`site_key` (`^(uke:[0-9a-f]{16}|cell:[0-9]+)$`, otherwise `400`), with `limit`
(1–200, default 50) and `offset`. Each item carries `id`, `event_type`,
`site_key`, `operator_key`, `match_state`, `confidence`, `match_method`,
`location`, and `created_at`; the stored `summary` JSON and raw payloads are
never selected or returned. Like `/api/v1/bts`, a disabled, pending, or
unapproved `BTS_MATCH` source returns an empty page with `total=0` rather than
an error.

`GET /api/v1/stations/diff` reconstructs each station's latest
`station_state_history` row at or before `from` and `to` (`DISTINCT ON
(station_id)` ordered by `snapshot_date DESC, id DESC`), full-joins the two
snapshots, and classifies ADDED, REMOVED, CHANGED, or UNCHANGED. A transition
to `EXPIRED` at `to` (the ingestor's marker for a station missing from the
source) is REMOVED, so a deleted/expired station remains visible in the
historical diff with its `from` description; expired stations already expired
at `from` remain UNCHANGED. `items` excludes UNCHANGED rows, is sorted by
`station_id`, and reports `changed_fields` in `status`, `station_name`,
`operator_id`, `teryt_code`, `location`, `network_type`, `callsign`,
`source_type` order (location matches within 1 m). `total` is
`added + removed + changed`; `totals.unchanged` still counts every unchanged
station. Identical dates return an empty item list with zero
added/removed/changed counts. Missing or malformed dates, `from > to`, and
ranges above 3660 days return `400`.

### External open data

All Phase B open-data endpoints require an authenticated session. The list
endpoints return the same paginated `Page` envelope as the other list routes
(`limit` is capped at 200); `/api/v1/equipment/{id}` returns a single
`EquipmentDetail`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/external-sites` | External sites. Query: `source`, `category`, `bbox`, `q`, `limit`, `offset`. |
| `GET` | `/api/v1/external-operators` | Telecom-operator register. Query: `source`, `status` (`active`/`removed`), `q`, `nip`, `limit`, `offset`. |
| `GET` | `/api/v1/equipment` | Unlicensed-equipment register entries. Query: `source`, `status`, `q`, `limit`, `offset`. |
| `GET` | `/api/v1/equipment/{id}` | One equipment entry with up to 500 station conditions. |
| `GET` | `/api/v1/broadband-sites` | SIIS 2020 broadband nodes (archival). Query: `source`, `q`, `bbox`, `limit`, `offset`. |
| `GET` | `/api/v1/numbering-plans` | UKE numbering plans. Query: `category` (the 14-value allowlist), `provider`, `zone`, `q`, `limit`, `offset`. |
| `GET` | `/api/v1/airports` | Approved airports. Query: `q`, `icao`, `type`, `bbox`, `limit`, `offset`. |
| `GET` | `/api/v1/airports/{id}` | One airport with its runways and voice frequencies. |
| `GET` | `/api/v1/navaids` | Approved navaids. Query: `q`, `ident`, `type`, `min_frequency_hz`, `max_frequency_hz`, `bbox`, `limit`, `offset`. |
| `GET` | `/api/v1/airspaces` | Approved airspaces. Query: `q`, `class`, `type`, `bbox`, `limit`, `offset`. |
| `GET` | `/api/v1/satellites` | Satellite catalog. Query: `q` (name/NORAD), `category` (comma-separated `active`/`amateur`/`weather`/`stations`), `status`, `norad_id`, `freq_hz` or `freq_min_hz`/`freq_max_hz`, `direction` (`any`/`uplink`/`downlink`), `mode`, `has_transponders`, `limit`, `offset`. |
| `GET` | `/api/v1/satellites/{norad_id}` | One satellite with metadata and up to 500 current transponders, active first. |
| `GET` | `/api/v1/satellites/{norad_id}/passes` | Protected SGP4 pass predictions for an observer. Required `lat` (−90..90) and `lon` (−180..180); optional `hours` (1–72, default 24), `min_elevation_deg` (0–90, default 10), `limit` (1–50, default 20). `as_of`, unknown, or invalid parameters return `400`; an unknown satellite returns `404`; a missing or unusable TLE returns `422` with code `satellite_has_no_tle`. Returns the exact JSON envelope `{ norad_cat_id, observer: { lat, lon }, generated_at, hours, min_elevation_deg, passes }` (no `meta` key); each pass has `aos_at`, `los_at`, `max_elevation_at`, `max_elevation_deg`, `aos_azimuth_deg`, `los_azimuth_deg`, `max_azimuth_deg`, and `duration_secs`. TLE lines are never returned and predictions are not ephemerides. |
| `GET` | `/api/v1/satellites/{norad_id}/passes.ics` | Protected RFC 5545 calendar export of the same pass query/validation. Returns `text/calendar; charset=utf-8`, `Content-Disposition: attachment; filename="rf-passes-<norad_id>-YYYYMMDD.ics"`, `Cache-Control: no-store`; CRLF lines, 75-octet UTF-8-safe folding, escaped TEXT fields, UTC `DTSTAMP`/`DTSTART`/`DTEND`, `UID:rf-pass-<norad_id>-<aos_epoch>@rf-platform`, `SUMMARY:Przelot <name>`, max-elevation/AOS/LOS azimuth description, and `CATEGORIES:SATELLITE`. A valid TLE with zero passes returns a valid empty calendar; an unknown satellite is `404` and a missing/unusable TLE is `422` (never a silent empty success). |
| `GET` | `/api/v1/lorawan/gateways` | Current LoRaWAN gateways grouped by physical gateway: EUI when present, otherwise the `pb:{netID}:{tenantID}:{id}` registration key. Query: `q`, `bbox`, `online`, `tenant`, `placement`, `limit` (default 200, max 2000), `offset`; returns an empty page while `LORAWAN` is disabled/pending. Never returns `raw` or administrative/technical contacts. |
| `GET` | `/api/v1/lorawan/gateways/{external_id}` | One gateway by its `pb:{netID}:{tenantID}:{id}` key; `404` while the source is pending, or when the row is hidden, retired, or unknown. |

`bbox` is `min_lon,min_lat,max_lon,max_lat`. LoRaWAN bbox requests are capped at
100 square degrees. Equipment `status` is free text;
operator `status` and numbering `category` are allowlists and an invalid value
returns `400`. Numbering values such as `01` and `12(5,7)` are returned verbatim.
Satellite frequency search uses active, non-withdrawn transponders and the
generated `int8range` columns; positions and map tiles are deferred to C4b.
Satellite pass predictions are computed locally from the stored active TLE
with SGP4 over the requested observer window; they are predictions, not
ephemerides, and the TLE lines themselves are never exposed.

### Broadcast permits (UKE DAB+ / DVB-T/T2)

All broadcast routes require a session and are read-only. The `{service}`
segment is `dab` (`UKE_DAB`, dataset 723) or `dvb` (`UKE_DVB`, dataset 994);
any other value returns `404`. Both sources are CC BY 4.0 and key-free. The
summary carries the source licence and exact attribution, site rows repeat it,
and every list/map surface renders it. A network or site ID from the other
service also returns `404`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/broadcast/{service}/summary` | Visible network/site/current-transmitter counts, `as_of`/`stale`, and the source licence/attribution metadata. `service` is echoed in the payload. |
| `GET` | `/api/v1/broadcast/{service}/networks` | Networks for the service. Query: `q`, `scope` (`national`/`local`/`cross_border`/`experimental`), `limit` (1–200), `offset`. |
| `GET` | `/api/v1/broadcast/{service}/networks/{key}` | One network with its multiplex layers and sites; `404` when scoped to the other service. |
| `GET` | `/api/v1/broadcast/{service}/sites` | Current sites. Query: `q`, `bbox`, `voivodeship`, `network`, `limit` (1–200), `offset`. |
| `GET` | `/api/v1/broadcast/{service}/sites/{id}` | One site with current transmitters (frequency, system, bandwidth, polarization, validity, ERP); `404` when scoped to the other service. |

Both services are current-only and never expose `raw` records. DVB stores the
5G Broadcast experiment with `standard='5G_BROADCAST'` but excludes it from the
summary, networks, sites, and MVT counts; MUX8 is VHF 7 MHz `DVB-T/T2`, `MUX
Litwa` is cross-border, `MUXL*` is local, and `DVB-T2 eksperyment` is
experimental. Official ONID/NID/TSID/SID/LCN/EId values stay `NULL` and are
never inferred. The `/open-data` page has **Radiofonia DAB+** and **Telewizja
DVB-T** tabs, and the map has default-off DAB+ and DVB-T layers
(`broadcast_sites` and `broadcast_dvb_sites`); the DVB list and layer never show
5G. The permit registers describe licensed transmitter parameters, not
confirmed on-air status.

### Amateur networks (C8a)

All amateur routes require a session and are read-only. The `amateur_*` tables
are separate from the UKE `stations`/`network_sites` and C11 `broadcast_*`
tables, and the internal `raw` column is never returned. Networks, nodes, and
reflectors default to `country=PL`; `country=all` opens the global catalogue.
Talkgroups are global because BrandMeister talkgroups carry no country. A
network whose source is disabled or not licence-approved stays in the catalogue
with zero counts but exposes no rows; this is how DVRef appears while `DVREF` is
disabled/pending. PZK, AllStar, and M17 store public callsigns and
repeater/reflector metadata only: no owner names, emails, postal addresses, or
IP addresses.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/amateur/summary` | Totals, per-network state, and per-mode node counts. Query: `country` (default `PL`, `all` for global). |
| `GET` | `/api/v1/amateur/networks` | Network catalogue, including disabled networks with zero counts. Query: `country`, `limit` (1–200), `offset`. |
| `GET` | `/api/v1/amateur/talkgroups` | BrandMeister talkgroups ordered by network and TGID. Query: `network`, `q`, `limit` (1–200), `offset`. |
| `GET` | `/api/v1/amateur/nodes` | Repeater/node rows. Query: `network`, `mode`, `status`, `country`, `bbox`, `q`, `limit` (1–200), `offset`. A bbox only matches rows with a point. |
| `GET` | `/api/v1/amateur/nodes/{network}/{external_id}` | One visible node with provenance; unknown or disabled networks return `404`. |
| `GET` | `/api/v1/amateur/reflectors` | M17 reflectors (and DVRef when enabled). Query: `network`, `country`, `q`, `limit` (1–200), `offset`. |

The PZK-only `amateur_nodes` MVT layer is current-only, rejects `as_of` with
`400`, and returns no feature for the one PZK row without coordinates. The
`/open-data` **Sieci amatorskie** tab has `Talkgrupy` / `Węzły` / `Reflektory`,
and the map toggle **Repeatery społecznościowe** is off by default. Exact
attribution: `Dane: przemienniki.net / PZK`, `Dane: BrandMeister`,
`Dane: AllStarLink (CC BY-SA 4.0)`, and
`M17 Project hostfiles (CC BY 4.0); data provided by DVRef`.

### Maritime open data (C12a)

All maritime routes require a session and are read-only. SIPAM and EMODnet
ingestion is owned by the four `worker-runtime` sources; these endpoints never
write UKE `stations`/`network_sites`, C11 `broadcast_*`, or C8a `amateur_*`.
Every response repeats `source`, `dataset`, `external_id`, `license`,
`attribution`, `source_url`, `confidence`, and `fetched_at`, and exposes only a
compact factual `properties` object plus GeoJSON `geometry`/`bbox`. SIPAM
`description`, `comments`, `notes`, and `additional_description` are CC BY-NC-SA
free text and never appear in the API, MVT, or UI. A source that is disabled or
not licence-approved returns no rows; this is why EFIS and GFW remain absent.
All maritime routes are current-only and reject `as_of` with `400`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/maritime/zones` | SIPAM EEZ, territorial sea, contiguous zone, and baseline. Query: `type` (`eez`/`territorial_sea`/`contiguous_zone`/`baseline`), `bbox`, `limit`, `offset`. |
| `GET` | `/api/v1/maritime/ports` | SIPAM ports, roadsteads, and marinas. Query: `type` (`port`/`roadstead`/`marina`), `q`, `bbox`, `limit`, `offset`. |
| `GET` | `/api/v1/maritime/features` | SIPAM wrecks, restricted zones, traffic routes, cables/pipelines, safety zones, and wind farms. Query: `type` (`wreck`/`restricted_zone`/`traffic_route`/`cable_pipeline`/`safety_zone`/`wind_farm`/`investment_permit`), `status`, `q`, `bbox`, `limit`, `offset`. The `investment_permit` filter is accepted for contract stability, but C12a does not ingest `a_view_investment_permit`, so it returns no rows. |
| `GET` | `/api/v1/maritime/bathymetry` | EMODnet DTM 2024 contours. Query: `bbox`, `min_elevation_m`, `max_elevation_m`, `limit`, `offset`. The response includes `not_for_navigation=true` and the notice **EMODnet Bathymetry is not for navigation.** |
| `GET` | `/api/v1/maritime/habitats` | EUSeaMap 2025 EUNIS habitats. Query: `bbox`, `eunis2019`, `substrate`, `biozone`, `limit`, `offset`. The map is modelled, not a survey. |
| `GET` | `/api/v1/maritime/human-activities` | Selected EMODnet Human Activities layers. Query: `type` (`wind_farm`/`pipeline`/`port`), `status`, `q`, `bbox`, `limit`, `offset`. SIPAM features never appear here. |

Exact attributions carried by the API and UI:

- SIPAM: `Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)`
- Bathymetry: `EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.`
- Habitats: `Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the European Commission.`
- Human Activities: `This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer. CC BY 4.0.`

The `/open-data` **Morze** tab and the default-off **Morze** map group render
the same data. SIPAM is official; EMODnet Human Activities is supplementary, so
the two sources keep separate map sources and tile layers even where features
overlap. Bathymetry is a reference surface **not for navigation** and must never
be presented as a chart or used for route planning. EFIS (no reuse licence) and
GFW (CC BY-NC 4.0) are listed only as disabled/pending and have no app, worker,
API, or MVT layer in C12a.

### Network infrastructure (C13a)

Both infrastructure routes require a session and are read-only. RIPE Atlas
ingestion is owned by the `c13-atlas` worker; these endpoints never write UKE
`stations`/`network_sites`, C11 `broadcast_*`, C8a `amateur_*`, or C12a
`external_*` tables. They expose public probe metadata only: the reserved
owner-supplied `description` and address fields are never selected or returned.
Coordinates are the published approximate/obfuscated points; a probe without a
point keeps `lat`, `lon`, `geometry`, and `bbox` as `null` and is never mapped.
The exact attribution is `RIPE Atlas, RIPE NCC`, the licence is `RIPE Atlas
Service Terms v3.5`, and the terms URL is
`https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/`.
RIPE Atlas data are for research/non-commercial use; if the deployment becomes
commercial, obtain prior RIPE NCC permission. Only probes are ingested: no
measurements, measurement results, or probe results. Both routes are
current-only and reject `as_of` with `400`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/infra/v1/sources` | Lists `RIPE_ATLAS` (enabled/approved, record count, last success/attempt, stale flag, licence/attribution/terms). `PEERINGDB` is now approved/enabled on its AUP basis (`consent_required=false`) and appears in the network sources route below; C13a probe routes do not serve PeeringDB rows. |
| `GET` | `/api/infra/v1/probes` | Current probes ordered by `probe_id`. Query: `status` (`connected`/`disconnected`/`abandoned`/`never_connected`/`written_off`/`all`, default `connected`), `country` (two-letter code, default `PL`), `bbox`, `q` (probe ID, ASN v4/v6, prefix v4/v6, or tag name/slug), `limit` (1–200, default 50), `offset`. A disabled or pending source returns an empty page. |

Each probe row returns `id`, `status`/`status_id`, `country_code`, `asn` (IPv4
when present, otherwise IPv6), `asn_v4`/`asn_v6`, `is_anchor`, `is_public`,
public tag names (slug fallback), `prefix_v4`/`prefix_v6`, `first_connected`,
`last_connected`, `total_uptime`, optional `lat`/`lon`, `precision`, `source`,
`license`, `attribution`, the public `external_url`
(`https://atlas.ripe.net/probes/{id}/`), GeoJSON `geometry`, and `bbox`.
C13a adds no PeeringDB rows to these routes; PeeringDB and the Europe network
layer are served only by the Wave 6 network routes below.

### Warstwa sieciowa Europy (Wave 6)

All network read routes require a session, are read-only, current-only
(`as_of` returns `400 as_of is not supported for current data`), source-gated
on `enabled = true AND license_status = 'approved'`, and never return `raw`,
contacts, e-mails, phones, POC fields, notes, addresses, or IPs. They never
write `stations`/`network_sites`/`external_sites`/`broadcast_*`/`amateur_*`/
`external_*`. Disabled/pending sources return empty pages/counters (or `404`
for a gated city detail) and the sources route still lists catalogue metadata
including `consent_required` (never `consent_reference`/`consent_date`).

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/infra/v1/network/sources` | All `NETWORK_INFRA` sources plus `OSM`: name, category, licence, attribution, terms URL, enabled/approval status, `consent_required`, freshness, stale flag, record count, `data_available`; `record_count` IXP traffic samples uses shared admissibility (`PCH_IXP_DIRECTORY` `PUBLIC_STATS` only, `IXP_TRAFFIC_OPTIONAL` requires `consent_required=true` + written consent, non-consented generic sources excluded). |
| `GET` | `/api/infra/v1/network/cities` | Active gated cities with population, coordinates, facility/IXP/operator counts, declared IXP capacity and sources. Query: `country`, `q`, `bbox`, `has_facilities`, `has_ixps`, `operator`, `min_population`, `traffic_class`, `limit`, `offset`. |
| `GET` | `/api/infra/v1/network/cities/{id}` | City detail: summary, up to 20 boundaries, 50 facilities/IXPs/operators, sources, declared capacity aggregates; `404` for missing, inactive, or source-gated city. |
| `GET` | `/api/infra/v1/network/facilities` | Current facilities with nullable coordinates, operator, city, declared IXP capacity. Query: `country`, `city_id`, `operator`, `type`, `status`, `source`, `bbox`, `q`, `limit`, `offset`. |
| `GET` | `/api/infra/v1/network/ixps` | Current IXPs with `COALESCE(ix.location, gated city location)` and `location_precision` (`CITY` only when city location was used), member/port aggregates. Query: `country`, `city_id`, `operator`, `status`, `source`, `bbox`, `q`, `limit`, `offset`. |
| `GET` | `/api/infra/v1/network/operators` | Current operators with type, ASN, `info_traffic`/`info_scope`/`info_types`/`info_prefixes4`/`info_prefixes6`, facility/IXP counts. Query: `country`, `city_id`, `operator_type`, `traffic_class`, `scope`, `q`, `limit`, `offset`. |
| `GET` | `/api/v1/analytics/network` | Network aggregates: totals, traffic classes, `by_country` (top 30), top cities (top 20), `by_source`, and freshness. Query: `country`, `traffic_class`; `country` narrows all aggregates while `traffic_class` is additive-only and narrows only `traffic_classes`. Returns `gated=true` plus zeros/empty aggregates when no network source is active. |

JSON responses carry `Cache-Control: no-store`. MVT layers are
`network_cities`, `network_city_boundaries`, `network_facilities`, and
`network_ixps` at
`/api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt`: current-only, gated per source,
min zoom 4 (cities, IXPs) or 5 (boundaries, facilities), population thresholds
at higher zooms for cities, city-boundary polygon simplification, and nullable
locations never fabricated. The declared IXP capacity is self-reported
(PeeringDB `net.info_traffic`/`info_scope`/`info_types`/`info_prefixes4`/`6`
and `netixlan.speed`/`operational`/`is_rs_peer` aggregated in
`network_ixp_members`) and API/MVT expose only the numeric
`declared_*`/`operational_*` fields, never a note string. UI, map popups and
legends render the note **„Deklarowana pojemność portów IXP (PeeringDB,
samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras
backbone”**. It is never described as measured traffic or backbone capacity.
See [`docs/runbooks/network-data.md`](docs/runbooks/network-data.md) for
source gates, commands, attributions, and RODO details.

### Cell sites (C14a)

Both cell-site routes require a session and are read-only. The `opencellid`
worker owns ingestion; the routes never write UKE `stations`/`network_sites`,
C11 `broadcast_*`, C8a `amateur_*`, C12a `external_*`, or C13a
`infra_atlas_probe`. The list requires a `bbox` because the table can hold a
country-scale cell catalog; it returns at most 5,000 rows per page. Both
routes are current-only and reject `as_of` with `400`, and both are gated on
`OPENCELLID` being enabled and licence-approved: a disabled or pending source
returns an empty page or `404`. Every row carries `precision='estimated'`, the
published `range_m`/`samples`, the exact CC BY-SA 4.0 `license`/`attribution`,
and GeoJSON `geometry`/`bbox`. Coordinates are estimates, never exact tower
positions. A row without a usable coordinate is kept and returned by the
detail route with null `lat`/`lon`/`geometry`/`bbox`; the bbox list cannot
include it, and it is never mapped. The internal `raw` column is never
returned. The C14b canonical BTS layer combines these cells with UKE
`network_sites` permits: UKE members stay **CC BY 4.0**, OpenCelliD members stay
**CC BY-SA 4.0**, and the derived layer keeps both attribution entries with
ShareAlike because it contains OpenCelliD data.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/cell-sites` | Active cells inside a required `bbox=minLon,minLat,maxLon,maxLat`. Query: `radio` (`GSM`/`UMTS`/`LTE`/`NR`/`CDMA`, case-insensitive), `mcc`/`mnc` (integers 0–999), `limit` (default and maximum 5,000), `offset`. A full-latitude or oversized bbox is rejected rather than scanning the world. |
| `GET` | `/api/v1/cell-sites/{id}` | One active cell with all factual fields, `range_m`, `samples`, `precision='estimated'`, licence/attribution, and optional geometry. Unknown, inactive, or source-gated rows return `404`. |

### Air quality (GIOŚ)

All air-quality routes require a session and are read-only. The
`gios-air-quality` worker owns ingestion; these endpoints never write
`stations`/`network_sites`. The map layer and the `/open-data` **Jakość
powietrza** tab are current-only: `as_of` history is not available, and the map
layer is off by default. The active GIOŚ EKOINFONET network has about 288
stations; a station without an overall index remains visible with a null AQI and
a grey marker.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/environment/air-quality/summary` | Visible station count, stations with AQI, worst/mean AQI, `as_of`/`stale`, and the `GIOS` source licence/attribution metadata. |
| `GET` | `/api/v1/environment/air-quality/stations` | Current stations. Query: `q`, `bbox`, `aqi` (integer 0–5), `limit` (1–200), `offset`. |
| `GET` | `/api/v1/environment/air-quality/stations/{id}` | One station with every current variable and pollutant sub-index; `404` when hidden or unknown. |

The overall index is the GIOŚ 0–5 scale (0 best, 5 worst); pollutant
sub-indices are stored as `aqi_pm10`, `aqi_pm2_5`, `aqi_no2`, `aqi_o3`,
`aqi_so2`, `aqi_co`, and `aqi_c6h6` with unit `index`. Missing, null, or `-1`
values are missing, never zero. The hourly sweep fetches the station list and
each station index at most once per hour; the GIOŚ courtesy limit is no more
than twice per hour per resource. Data are CC BY 4.0 and must carry the exact
attribution **Źródło danych: GIOŚ - EKOINFONET** plus a note that values are
processed/aggregated. IMGW weather/hydrology is **not** enabled in this release;
it remains deferred pending its CC BY-NC-ND legal review.

### HF propagation (NOAA SWPC)

All propagation routes require a session and are read-only. The
`noaa-swpc-worker` owns ingestion; these endpoints never write
`stations`/`network_sites`. Missing products are a normal state: cards return
`null`/empty with `stale` and `as_of`, not a `500`.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/propagation/summary` | Current cards: estimated and 3-hour Kp, R/S/G scales, solar-wind speed/density/Bt/Bz, X-ray class/flux, ≥10 MeV proton, D-RAP Poland max/mean, F10.7, and the latest alerts. |
| `GET` | `/api/v1/propagation/observations` | One scalar product's time series. Required `product`; optional `component`, `hours` (default `168`, max `720`; `f107` and solar-cycle products max `8760`), and `limit` (default and max `5000`). |
| `GET` | `/api/v1/propagation/alerts` | Recent NOAA SWPC alerts, watches, and warnings. `limit` default `20`, max `200`. |
| `GET` | `/api/v1/propagation/drap` | Nearest D-RAP HAF cell for required `lat`/`lon` plus the Poland bbox `max`/`mean`. |
| `GET` | `/api/v1/propagation/drap/grid` | Clipped/downsampled D-RAP HAF GeoJSON for the map. Optional `bbox=min_lon,min_lat,max_lon,max_lat` and `step` (default `1`, max `10`); the effective stride rises until the collection has at most 2,000 features. |
| `GET` | `/api/v1/propagation/sources` | Source licence, attribution, and per-product freshness metadata. |

Accepted scalar products are `kp_3h`, `kp_1m`, `kp_forecast`,
`solar_wind_speed`, `solar_wind_density`, `imf_bt`, `imf_bz_gsm`, `xray_flux`,
`xray_flare`, `proton_flux`, `f107`, `solar_cycle_ssn`,
`solar_cycle_ssn_smoothed`, `solar_cycle_f107`, `dst`, `drap_haf_max`, and
`drap_haf_mean`. Multi-channel products default to `0.1-0.8nm` (X-ray),
`>=10 MeV` (proton), `2800MHz` (F10.7), `monthly` (solar cycle), and
`poland_bbox` (D-RAP summaries); an explicit `component` must match the
product's channel. Kp 1-minute estimated and 3-hour official rows stay separate
products and are labelled, never merged.

The D-RAP grid is the numeric **Highest Affected Frequency (HAF) for 1 dB
vertical absorption, in MHz**, not an absorption value in dB. It is a 90×90
grid (row 0 = 89°N, row 89 = 89°S; longitude −178..178 step 4) and is exposed
only as a clipped/downsampled overlay, never as 8,100 map features. The map
source is `drap_haf`, the fill layer is `drap_haf-fill`, and the layer is off
by default. Its colour scale is transparent below 3 MHz, yellow 3–5, orange
5–7, red 7–10, magenta 10–15, and purple at 15+; the legend reads
“HAF for 1 dB absorption (MHz)”.

Attribution is required wherever the data appears:
“Space weather data: NOAA Space Weather Prediction Center (SWPC), public
domain.” Do not imply NOAA/NWS endorsement, and do not present modified
products as official government material.

### Map tiles

`GET /api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt` returns Mapbox Vector Tiles
with `Content-Type: application/vnd.mapbox-vector-tile`. Layers are `stations`,
`links`, `network_sites`, `external_sites`, `broadband_sites`, `airports`,
`navaids`, `airspaces`, `live_repeaters`, `live_sondes`, `live_aprs`,
`lorawan_gateways`, `air_quality`, `broadcast_sites`, `broadcast_dvb_sites`,
`amateur_nodes`, `maritime_zones`, `maritime_ports`, `maritime_features`,
`bathymetry`, `seabed_habitats`, `human_activities`, `atlas_probes`,
`cell_sites`, `bts_sites`, `bts_clusters`, `satellite_positions`,
`network_cities`, `network_city_boundaries`, `network_facilities`,
`network_ixps`, and `web_sdrs`; `z` is
0–22 and `x`/`y` must fit the zoom. Add `as_of=YYYY-MM-DD` to render a
regulatory layer at that snapshot date. `external_sites` requires at least one of
`category=HOTSPOT|TOWER|ANTENNA|BTS|REPEATER|OTHER` or `source=...`; the
map's OSM layer sends `source=OSM` alone and colours every OSM category in one
circle layer, while the hotspot layer keeps `category=HOTSPOT`.
`broadband_sites` is the archival SIIS 2020 layer and rejects `category`. The airports, navaids, airspaces, external-site, broadband, LoRaWAN, air-quality,
broadcast, amateur, maritime, Atlas, cell-site, unified BTS, BTS-cluster,
satellite-position, and the four network layers are current-only and reject `as_of` with `400`.
`satellite_positions` is computed from active CelesTrak TLEs with SGP4, cached
for 10 seconds, empty below zoom 4, capped at 5,000 features, and carries only
`norad_cat_id`, `name`, `altitude_km`, `velocity_km_s`, and `tle_age_hours`;
TLE lines and raw catalog payloads are never returned.
`network_cities`, `network_city_boundaries`, `network_facilities`, and
`network_ixps` are current-only, source-gated, default off in the map, hidden
in historical mode, and carry only allowlisted public properties (no
`raw`/contact/IP). City labels render at zoom 7+; facilities/IXPs show city
precision when the location comes from a city, with the declared-capacity note
in popups and legends. Their attributions are GeoNames (CC BY 4.0), GHSL UCDB
(CC BY 4.0), OSM (ODbL), EuroGeographics/GISCO (`© EuroGeographics for the
administrative boundaries`, non-commercial), PeeringDB (AUP research/
non-commercial, no bulk pass-on), and Wikidata (CC0).
`amateur_nodes` is the PZK repeater layer, default off in the map; it returns
only PZK nodes with a point and never exposes `raw`, contact fields, or the
pending DVRef source.
`air_quality` returns only GIOŚ stations with a valid location while `GIOS` is
enabled and licence-approved, with numeric `aqi` (0–5), category, name, city,
and observation time; it is off by default in the map. `lorawan_gateways` is
empty while
`LORAWAN` is disabled/pending and returns one feature per physical gateway (EUI
when present, otherwise the registration key), with the most recently updated
registration as the representative. The C12a layers are `maritime_zones`,
`maritime_ports`, and `maritime_features` from SIPAM (hard-coded source gate, no
NC-SA free text), `bathymetry` from EMODNET_BATHY (`elevation_m`),
`seabed_habitats` from EMODNET_HABITATS (`eunis2019_code`/`eunis_level2`), and
`human_activities` from EMODNET_HA only. They are current-only, default off, and
return no feature for a disabled or pending source.
`atlas_probes` is the C13a RIPE Atlas layer: PL-only, current-only, source-gated
on `RIPE_ATLAS` enabled/approved, and default off. It intentionally renders
every active status (connected, disconnected, abandoned, never connected,
written off) so the map does not go blank when a probe drops; the JSON list
still defaults to connected. The tile omits probes without geometry and carries
exactly ten properties: `probe_id`, `status`, `asn_v4`, coalesced `asn`,
`is_anchor`, `country_code`, `first_connected`, `last_connected`,
`total_uptime`, and comma-joined `tags` (name, slug fallback).
Timestamps and uptime are text and are omitted when absent. `category` and
`source` are rejected with `400`, and the popup labels every point as an
approximate location with `RIPE Atlas, RIPE NCC` attribution.
`cell_sites` is the C14a OpenCelliD layer: current-only, source-gated on
`OPENCELLID` enabled/approved, default off, and deliberately empty below zoom
10 so a country view never loads every observed cell. At zoom 10 or higher a
tile is capped at 5,000 features and carries exactly `cell_id`, `external_id`,
`radio`, `mcc`, `mnc`, `lac`, `range_m`, and `samples`; missing optional values
are omitted, `raw` is never selected, and null-location rows never render.
`category` and `source` are rejected with `400`. The popup labels every point
as an **estimated position** and keeps the exact CC BY-SA 4.0 attribution.
`bts_sites` is the C14b canonical BTS layer: current-only, gated on `BTS_MATCH`
enabled and licence-approved, with OpenCelliD members/cells dropped while
`OPENCELLID` is gated (so matched sites degrade to UKE-only and OpenCelliD-only
sites disappear), visible from zoom 6 (OpenCelliD-only and ambiguous sites only
at zoom 10+), and capped at 5,000 features; it carries no raw rows or licence
text, and its React popover fetches detail separately.
`bts_clusters` is the Wave 5 low-zoom density layer over visible `bts_sites`:
it is current-only, gated on `BTS_MATCH` enabled/approved, and aggregates only
sites with a visible UKE `network_sites` member or an active OpenCelliD cell
while `OPENCELLID` is enabled/approved (when `OPENCELLID` is gated, cell-only
sites are dropped and matched sites degrade to UKE-only; the tile is empty only
when `BTS_MATCH` is gated or no visible site remains). It rejects
`as_of`, `category`, and
`source` with `400`, and renders only at zooms 5–9 (outside
that range the tile is empty). Points with a location are aggregated into
zoom-dependent degree cells — 0.5° at z5–6, 0.1° at z7–8, and 0.01° at z9 —
at their mean coordinate; each feature carries only `count` (an integer),
never operator or site identifiers. Output is ordered deterministically and
capped at 3,000 clusters; tiles use ETag/304 and the same current-data
`Cache-Control: private, max-age=60` as other current MVT layers. The map's
default-off **BTS — klastry (zoom < 10)** layer draws cluster circles with a
count label and a **Przybliż** popup action that flies to zoom 10, where the
unified individual-site layer takes over. The default-off **BTS — zagęszczenie
(heatmapa)** layer renders a zoom-weighted heatmap from the existing
`bts_sites` source features; both layers are hidden in `as_of` historical mode
and keep the BTS attribution in the legend/attribution panel. Clustering keeps
the low-zoom view bounded and both layers are off by default, so Lighthouse
`/map` does not pay for them unless enabled.
Tiles require the
same session cookie
as every other data route. Live tiles use `private, max-age=30` with ETag/304 and
reject `as_of` with `400`.

The map shows airports and navaids by default. The airspace layer is off by
default and stays empty until the OpenAIP source is approved; when it is
approved, keep “© OpenAIP (CC BY-NC 4.0)” visible in the map attribution.
Aviation popups show ICAO/name/type/elevation/frequency plus the source licence
and attribution, and label the data as reference only, not for navigation.

### Live data

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/live/repeaters` | Live repeaters. Query: `bbox`, `q`, `source_type`, `status`, `limit` (1–200), `offset`. |
| `GET` | `/api/v1/live/repeaters/{id}` | Repeater detail; never returns `raw`. |
| `GET` | `/api/v1/live/sondes` | Live sondes. Query: `bbox`, `q`, `status`, `limit`, `offset`. |
| `GET` | `/api/v1/live/sondes/{serial}` | Sonde detail plus its recent track. Query: `hours` (1–6, default 2; at most 720 points). |
| `GET` | `/api/v1/live/aprs` | Current APRS stations. Query: `bbox`, `q`, `packet_type`, `since` (integer 1–48 h, default 24; out-of-range or non-integer returns `400`), `limit`, `offset`; never returns `raw`. |
| `GET` | `/api/v1/live/aprs/{callsign}` | APRS station detail with weather/telemetry, provenance and confidence; 404 outside the 36 h retention window. |
| `GET` | `/api/v1/live/mesh-nodes` | Current Meshtastic/MeshCore nodes. Query: `source`, `role`, `bbox`, `q`, `limit` (default 500, max 1000), `offset`; never returns `raw`; rejects `as_of`. |
| `GET` | `/api/v1/live/mesh-nodes/{id}` | Mesh node detail with typed radio parameters and source timestamps; 404 for stale or opted-out rows. |
| `GET` | `/api/v1/admin/mesh-optouts` | Admin-only list of local mesh opt-outs, including revoked audit rows. |
| `POST` | `/api/v1/admin/mesh-optouts` | Admin-only create/re-activate an opt-out; deletes the live row and history in the same transaction. |
| `DELETE` | `/api/v1/admin/mesh-optouts/{id}` | Admin-only revoke; purged history is never restored. |
| `GET` | `/api/v1/live/web-sdrs` | Curated WebSDR receivers. Query: `bbox`, `status`, `sdr_type`, `limit`, `offset`; includes derived `stale`. |
| `GET` | `/api/v1/live/summary` | Counts by source/status and the last update timestamps. |

All live routes require a session and reject `as_of` with `400`. JSON is
`Cache-Control: no-store` except the mesh list, which uses
`private, max-age=30` with an ETag/304. The Live panel polls repeaters and
WebSDR every 60 s, sondes every 15 s, and live MVT tiles every 30 s; polling
stops when the tab is hidden.

### Watchdogs

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/watchdogs` | Own watchdogs; admins may pass `all=true`. Query: `limit`, `offset`. |
| `POST` | `/api/v1/watchdogs` | Create a watchdog owned by the current user. |
| `PATCH` | `/api/v1/watchdogs/{id}` | Update a watchdog; owner or admin. |
| `DELETE` | `/api/v1/watchdogs/{id}` | Delete a watchdog; owner or admin; `204`. |
| `POST` | `/api/v1/watchdogs/{id}/test` | Queue a `TEST` alert; `202`; at most once per minute. |
| `GET` | `/api/v1/watchdogs/{id}/events` | Recent alert events for one watchdog; owner or admin. |
| `GET` | `/api/v1/watchdogs/events` | Recent alert events across the caller's watchdogs. |
| `GET` | `/api/v1/watchdogs/feed-token` | Atom feed token status `{ enabled, created_at, last_used_at }`; never returns the token or hash. Requires session auth. |
| `POST` | `/api/v1/watchdogs/feed-token` | Create or rotate the caller's Atom feed token; `201` with `{ token, feed_path, created_at }`, where `token` is returned only in this response. Requires session auth and CSRF. |
| `DELETE` | `/api/v1/watchdogs/feed-token` | Revoke the caller's Atom feed token; `204`, idempotent. Requires session auth and CSRF. |
| `GET` | `/api/v1/feeds/watchdogs/{token}.atom` | Public Atom 1.0 feed of up to 50 recent alerts for the token owner; no session/CSRF; `404` JSON error envelope for invalid, unknown, rotated, or revoked tokens; always `Cache-Control: no-store`. |
| `GET` | `/api/v1/push/config` | `{ enabled, vapid_public_key }`; the public key is returned only when both VAPID keys are configured and valid. Requires session auth. |
| `GET` | `/api/v1/push/subscriptions` | `{"items":[...]}` summaries `{ id, endpoint_host, created_at, last_success_at, last_failure_at, failure_count }`; never the full endpoint, p256dh, or auth. Requires session auth. |
| `POST` | `/api/v1/push/subscriptions` | Register or refresh `{ endpoint, keys: { p256dh, auth }, user_agent? }`; `201` summary. `503 webpush_not_configured` when VAPID is disabled, `422 invalid_push_subscription` for a non-HTTPS/non-allowlisted endpoint or invalid keys, and `409 push_subscription_limit_reached` above 10 subscriptions per user. Requires session auth and CSRF. |
| `DELETE` | `/api/v1/push/subscriptions/{id}` | Delete an owned subscription; `204`; another user's id is `404`. Requires session auth and CSRF. |
| `POST` | `/api/v1/push/unsubscribe` | Delete the caller's subscription by `{ endpoint }` for logout; `204` idempotent. Requires session auth and CSRF. |
| `GET` | `/api/v1/events/stream` | Authenticated SSE stream (`text/event-stream`, `Cache-Control: no-cache`, `X-Accel-Buffering: no`, never compressed): first `event: ready` with `{"connected":true}`, then `event: alert` with the caller's own alerts `{ id, watchdog_id, event_type, entity_type, entity_id, status, title, created_at }` (no `user_id`, `body`, `payload`, `dedupe_key`, or endpoints); slow consumers receive `event: lagged` with `{}`; 15 s keep-alive comments. Requires session auth. |

Create/update accepts `name`, `channel_type` (`DISCORD_WEBHOOK`, `TELEGRAM`, or
`WEBPUSH`),
`target_endpoint`, `center`, `radius_meters`, `teryt_code`, `station_id`,
`bts_site_key`, `freq_min_hz`, `freq_max_hz`, `event_types`, `is_active`,
`quiet_hours_start_min`, `quiet_hours_end_min`, `quiet_hours_timezone`,
`digest_enabled`, and `digest_hour`. Quiet hours must be both set or both null,
0–1439 with distinct start and end; `quiet_hours_timezone` only accepts
`Europe/Warsaw` (the default); `digest_hour` is 0–23 (default 8) and
`digest_enabled` defaults to false. On PATCH both quiet bounds set to `null`
clear the window and omitted keys stay unchanged.
At least one target filter (`center`, `teryt_code`, `freq_min_hz`, `station_id`,
or `bts_site_key`) is required; radius is 100–500,000 m; TERYT is 2–7 digits;
frequency bounds are positive and ordered. `station_id` must exist in `stations`
otherwise `400 station_not_found`; `bts_site_key` is trimmed, must match
`^(uke:[0-9a-f]{16}|cell:[0-9]+)$` otherwise `422 invalid_bts_site_key`, and
must exist in the current `bts_sites` layer otherwise `400 bts_site_not_found`.
The targets compose with AND semantics; station and BTS targets may be combined
or used alongside area/TERYT/frequency filters. On PATCH an omitted target
stays unchanged and an explicit `null` clears it (clearing the last target is
rejected). `WEBPUSH` watchdogs have no `target_endpoint`: a supplied value is
ignored and normalized to `""`, omitting it is valid, and summaries always
return `target_endpoint: null` for `WEBPUSH`. Delivery goes to the owner's
registered push subscriptions. Summaries include `station_id`,
`station_name` (`COALESCE(station_name, callsign)` from the current station),
`bts_site_key`, `bts_operator_key` from the current derived site,
`quiet_hours_start_min`, `quiet_hours_end_min`, `quiet_hours_timezone`,
`digest_enabled`, `digest_hour`, and `last_digest_at`, resolved without
selecting raw source payloads. For Discord/Telegram `target_endpoint` is
returned only to the owner and is masked for other admins. Alert-event
responses never include endpoints, payloads, or dedupe keys.

### Real-time alert stream (SSE)

`GET /api/v1/events/stream` keeps an authenticated same-origin `EventSource`
open for the signed-in user. The API process runs one PostgreSQL `PgListener`
(`spawn_alert_listener`, started in `main` and never in test `app()`) that
subscribes to the `rf_alert_events` channel and reconnects with exponential
backoff from 1 s to 30 s on errors. The 0051 trigger emits only the small
public alert envelope on inserts and status changes; the listener parses it
into `AlertNotification` and publishes to an in-process broadcast hub
(capacity 256). On connect the stream sends `event: ready` with
`data: {"connected":true}`; matching alerts are filtered by `user_id` before
serialization into `AlertStreamEvent` (no `user_id`, `body`, `payload`,
`dedupe_key`, or endpoint), slow receivers get `event: lagged` with
`data: {}`, and keep-alive comments (`keep-alive`) are sent every 15 s.
Responses are
`text/event-stream` with `Cache-Control: no-cache` and
`X-Accel-Buffering: no`; the compression layer explicitly excludes
`text/event-stream` so streams are never gzipped or buffered. The frontend
Nginx location disables proxy buffering/cache and extends the read/send
timeouts to 1 h.

The SPA consumes the stream in `src/features/events/useAlertStream.ts`,
mounted once by `AlertStreamBridge` inside `RootLayout` under `AuthProvider`.
It opens the same-origin `EventSource('/api/v1/events/stream')` only while a
user is signed in, the browser supports `EventSource`, and
`VITE_FIXTURE_MODE` is unset; fixture builds skip the connection entirely and
the fixture server answers a stray `/api/v1/events/stream` with `204`. The
`alert` handler ignores malformed or incomplete frames, deduplicates repeated
ids across the latest 50 alerts, invalidates the `['watchdogs']`,
`['watchdog-events']`, `['admin-alert-events']`, and `['notifications']`
query caches (including the unread count), and reads the user's notification
preferences (`['me','preferences']`): a toast with the alert title, Polish
event-type label, and a **Pokaż** action is shown unless `toast_enabled` is
false, while `sound_enabled=true` independently plays a short Web Audio signal
(failures/unsupported audio are ignored and never block SSE). The toast action navigates
through `alertDeepLink`: BTS sites to `/bts?site=<encoded>`, stations and
channels (the station UUID before `:` for `{station_id}:{channel_key}`) to
`/map?station=<id>&layers=stations`, repeaters to
`/map?live=repeater%3A<id>`, and `TEST`/unknown entities to `/watchdogs`.
`error` marks the stream disconnected and leaves reconnection to the browser's
native `EventSource` retry (no manual reconnect loop); `lagged` refetches the
same query caches so missed events resync. Logout, a user change, or unmount
closes the source. Existing polling (admin alert events, live/map layers, and
propagation) remains unchanged as a fallback; SSE is additive.

### WebPush delivery and security

WebPush uses VAPID (`WEBPUSH_VAPID_PUBLIC_KEY`, `WEBPUSH_VAPID_PRIVATE_KEY`,
optional `WEBPUSH_SUBJECT`) with AES-128-GCM encrypted JSON payloads
`{ title, body, url, tag }` (truncated to at most 2 KB with an ellipsis) and a
300-second TTL. Generate one key pair for both the API and watchdog with
`npx web-push generate-vapid-keys` (or openssl; see
[`deploy/coolify.md`](deploy/coolify.md#webpush-vapid-keys)); never commit real
keys. The API serves the public key only to authenticated sessions and returns
`enabled: false` (with a warning, never a crash) when the keys are incomplete
or malformed; the private key is redacted from `Debug` and logs.

Push endpoints are accepted only when they are `https://` URLs with no
userinfo, no non-standard port, no IP literal, length 12–2048, and a host from
the exact allowlist `fcm.googleapis.com`,
`updates.push.services.mozilla.com`, `web.push.apple.com`, or
`*.notify.windows.com`. p256dh must be 16–256 and auth 8–128 unpadded base64url
characters. The watchdog re-validates the endpoint allowlist immediately before
every send (SSRF defense-in-depth), and never logs endpoints, keys, or VAPID
secrets. Each user may store at most 10 subscriptions; registration, password,
and endpoint material are never returned by list responses (only
`endpoint_host`). The browser and service worker require a secure context, so
the frontend must be served over HTTPS in production.

A `WEBPUSH` alert is sent to every subscription of the watchdog owner: any 2xx
marks the event `SENT` and updates `last_success_at` (resetting
`failure_count`); 404/410 deletes the stale subscription and continues; 5xx,
timeouts, and network failures retry on the shared schedule (60 s, 5 min,
15 min, 1 h, 6 h); 429 honors the provider `Retry-After`; other 4xx fail
permanently. If no subscription exists the event is `SKIPPED`
(`webpush_no_subscription`), if all subscriptions are gone it is `SKIPPED`
(`webpush_subscription_gone`), and missing VAPID configuration fails the event
with `webpush_not_configured`. A daily digest is delivered as one combined
notification per subscription with the same retry/failure rules; `TEST`
alerts bypass quiet hours and digests and exercise the same WebPush path.

### Saved map views and favorites

Both groups are authenticated personal data owned by the current user and
return JSON with `Cache-Control: no-store`. Rows are scoped by the session
user; another user's map-view id is a `404 map_view_not_found`, and favorites
are keyed by `(user_id, entity_type, entity_key)` so two users can favorite the
same entity independently. All mutations require the CSRF header.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/me/map-views` | List the current user's saved map views as `{"items":[...]}` ordered case-insensitively by name. |
| `POST` | `/api/v1/me/map-views` | Create a view from `{"name","query"}`; `201` with the saved view. |
| `PATCH` | `/api/v1/me/map-views/{id}` | Update `name` and/or `query`; `200` with the saved view. |
| `DELETE` | `/api/v1/me/map-views/{id}` | Delete an owned view; `204`. |
| `GET` | `/api/v1/me/favorites?entity_type=` | List the current user's favorites as `{"items":[...]}`; optional `entity_type` filter. |
| `PUT` | `/api/v1/me/favorites/{entity_type}/{entity_key}` | Add a favorite idempotently (`201` created, `200` already present). |
| `DELETE` | `/api/v1/me/favorites/{entity_type}/{entity_key}` | Remove a favorite idempotently (`204`, also when absent). |

A saved view is `{id, name, query, created_at, updated_at}`. `name` is trimmed
and must be 1–80 characters; duplicate names are rejected case-insensitively
with `409 map_view_name_taken`. `query` must be at most 2000 characters, must
not start with `?`, and may contain only the `MAP_SEARCH_PARAM_KEYS` allowlist
from `frontend/src/features/map/mapSearch.ts`: `as_of`, `panel`, `station`,
`live`, `bts`, `lat`, `lon`, `z`, `layers`, and `panel_closed` (the BTS `site`
detail selection is session-only and not accepted). Unknown or duplicate keys
return `422 invalid_view_query`; invalid names return `422 invalid_view_name`;
an empty PATCH returns `422 invalid_view_update`; invalid fields on PATCH use
the same codes as create. Each user may save at most 50 views; exceeding the
cap returns `409 map_view_limit_reached`.

A favorite is `{entity_type, entity_key, label, subtitle, available,
created_at}`. `entity_type` must be `STATION`, `BTS_SITE`, or `REPEATER`
(otherwise `422 invalid_entity_type`). Keys are validated and normalized at
write time: `STATION` and `REPEATER` use UUIDs (canonical lowercase), and
`BTS_SITE` uses `^(uke:[0-9a-f]{16}|cell:[0-9]+)$`; malformed keys return
`422 invalid_favorite_entity_key`. `PUT` requires the entity to currently exist
in `stations`, `bts_sites`, or `live_repeaters` respectively, otherwise it
returns `404 favorite_entity_not_found`. Repeating a `PUT` is idempotent
(`200`, original `created_at`); each user may hold at most 200 favorites, with
`409 favorite_limit_reached` for a new row past the cap. Labels are resolved at
read time without selecting raw payloads: `STATION` uses
`COALESCE(station_name, callsign, id)`, `BTS_SITE` uses `site_key` with
`operator_key` as `subtitle`, and `REPEATER` uses
`COALESCE(callsign, name, id)`; `subtitle` is `location_name` for stations and
repeaters (nullable). If the underlying entity disappears (for example an
expired/deleted live repeater or rebuilt BTS site), the favorite remains
listed with `available=false` and `label`/`subtitle` null until the owner
removes it. Favorites and views cascade when the owning user is deleted.

The frontend exposes these APIs through the map top-left **Widoki** menu
(save/rename/delete saved views plus BTS, Live, open-data, and amateur layer
presets), star toggles on station, BTS, and repeater detail surfaces, the
`/favorites` page under **Dane → Ulubione**, and a **Ulubione** card on the
dashboard. Logout and session expiry clear the `['me', 'map-views']` and
`['me', 'favorites']` query caches together with other non-auth data.

### Notification center and preferences (migration 0054)

`alert_events` gains nullable `read_at`/`dismissed_at` timestamps (migration
`0054`). Existing rows are backfilled as read using `sent_at`, falling back to
`created_at`; rows inserted later start unread. Indexes
`alert_events_user_unread_idx` (partial unread list/count) and
`alert_events_user_created_idx2` (ordered list) back the personal endpoints.
All notification routes are session-protected and owner-scoped; POST requires
CSRF; another user's id returns `404 notification_not_found`; JSON is
`no-store`. `NotificationSummary.status` is derived (`DISMISSED` when
`dismissed_at` is set, else `READ` when `read_at` is set, else `UNREAD`) and
responses never include `user_id`, internal payload, dedupe keys, delivery
attempts, or watchdog endpoints.

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/notifications?status=unread\|all\|dismissed&limit=&offset=` | Owner's notifications as `Page<NotificationSummary>` (`{id, watchdog_id, watchdog_name, event_type, entity_type, entity_id, title, body, status, read_at, dismissed_at, created_at}`), sorted `created_at DESC, id DESC`. Default `status=unread`; dismissed rows are hidden from `unread`/`all` and shown only with `status=dismissed`; invalid status is `400 invalid_notification_status`; pagination clamps `limit` to 1–200 (default 50). |
| `GET` | `/api/v1/notifications/unread-count` | `{ unread }` counting owned rows with `read_at IS NULL AND dismissed_at IS NULL`. |
| `POST` | `/api/v1/notifications/{id}/read` | Set `read_at = COALESCE(read_at, now())`; idempotent; `200` summary; foreign/missing id `404`. |
| `POST` | `/api/v1/notifications/read-all` | Mark all owned unread, non-dismissed rows read; `{ updated }`; idempotent. |
| `POST` | `/api/v1/notifications/{id}/dismiss` | Set `dismissed_at = COALESCE(dismissed_at, now())` and `read_at = COALESCE(read_at, now())`; idempotent; `200` summary; foreign/missing id `404`. |

`user_preferences` stores one row per user (`toast_enabled` default true,
`sound_enabled` default false, nullable `default_map_query` constrained to
≤ 2000 characters, `frequency_unit` in `auto|mhz|ghz`, `distance_unit` in
`km|mi`, `updated_at` maintained by the shared `set_updated_at()` trigger).

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/v1/me/preferences` | Full `UserPreferences { toast_enabled, sound_enabled, default_map_query, frequency_unit, distance_unit, updated_at }`. When no row exists, returns synthetic defaults (`true`, `false`, `null`, `auto`, `km`) with `updated_at=now()` and writes nothing. |
| `PATCH` | `/api/v1/me/preferences` | Accepts any subset of the fields; unknown fields and invalid types are `422`. `default_map_query` accepts `null` (clear) or a non-empty map query string ≤ 2000 characters validated with the shared saved-view allowlist (`MAP_SEARCH_PARAM_KEYS`; leading `?`, unknown keys, duplicate keys, empty keys, and explicit empty/whitespace strings are `422 invalid_default_map_query`). Explicit `null` is accepted only for `default_map_query`; non-nullable `toast_enabled`, `sound_enabled`, `frequency_unit`, and `distance_unit` reject `null` with `422 invalid_toast_enabled` (`toast_enabled must be a boolean`), `invalid_sound_enabled` (`sound_enabled must be a boolean`), `invalid_frequency_unit`, and `invalid_distance_unit` respectively. An empty object `{}` returns current preferences without writing. Successful PATCH upserts and returns the full preferences. |

Frontend: the app shell and map shell topbars include `NotificationBell`
(`['notifications','unread']`, badge capped at `99+`, aria-label
`Powiadomienia: N (N nieprzeczytanych)`, navigates to `/notifications`); the
user menu also links there. The lazy `/notifications` page renders the unread/all/
dismissed tabs synced to `?status=` (canonicalized by
`notificationsSearch.ts`), notification cards with Polish event labels
(`labelOf('eventType', …)`, including `SATELLITE_PASS`) and actions
**Otwórz** (marks read + `alertDeepLink`), **Oznacz jako przeczytane**,
**Ukryj**, **Oznacz wszystkie jako przeczytane** (unread tab only, disabled at
zero), pagination, and loading/error/retry/empty states. The
**Preferencje powiadomień** panel toggles toast and sound preferences through
`usePreferences`/`useUpdatePreferences` (`['me','preferences']`). SSE reads
those preferences: `toast_enabled=false` suppresses the toast while query
invalidation still runs; `sound_enabled=true` plays a short Web Audio beep
independently of the toast, lazily creating/resuming the context and ignoring
unsupported/blocked audio without blocking SSE. `/notifications`, `/changelog`
and `/settings` are present in `searchStatic`; `/admin/flags` is present for
admins as well.

### User settings, preferences provider and settings import/export

`PreferencesProvider` is mounted in `RootLayout` inside `AuthProvider` and
exposes `usePreferencesContext()` → `{ preferences, isLoading, isError, refetch,
updatePreferences }` backed by the TanStack Query key `['me','preferences']`.
Children render immediately with fallback defaults (`toast_enabled=true`,
`sound_enabled=false`, `default_map_query=null`, `frequency_unit=auto`,
`distance_unit=km`); the protected query is enabled only after the session user
exists, so `/login` and anonymous visits make no preferences request. The
provider wraps the shared `usePreferences`/`useUpdatePreferences` hooks, writes
the full PATCH response into the cache, and `AuthProvider` logout/401 session
cleanup removes `['me','preferences']` together with the other personal
`['me', …]` subtrees.

The lazy `/settings` AppShell route (title **Ustawienia**, linked from the user
menu and listed in `searchStatic`) has five sections:

- **Mapa** shows a readable Polish summary of `default_map_query` (or
  `Brak — otwiera mapę domyślną`) plus the raw allowlisted query, links to
  `/map`, lists saved views from `useSavedMapViews` with actions that PATCH
  `default_map_query` (an empty saved view clears it to `null`), and has a
  **Wyczyść** button. The map **Widoki** menu adds **Ustaw jako domyślny widok
  mapy**, which PATCHes the current canonical map query without BTS `site` or
  unknown params, updates/invalidates the preferences cache, and shows a Polish
  toast. When `/map` is opened with an empty query and a non-empty default query
  exists, `MapPage` performs a one-shot `replace` navigation to
  `/map?<query>` (guarded by a ref so canonicalization/clearing never loops);
  explicit deep links with map params are untouched and map rendering is never
  blocked while preferences load.
- **Jednostki i format** edits `frequency_unit`
  (`Automatycznie`/`MHz`/`GHz`) and `distance_unit` (`km`/`mi`) and previews
  both with `formatFrequencyHz(value, unitPreference)` and
  `formatDistanceKm(km, unit)` (`1 mi = 1.609344 km`, one Polish decimal
  place). The `useFormat()` hook binds those formatters to the signed-in user:
  applied to `/tools`, `MeasurePanel`, `StationDetailPanel` (channels,
  coverage, nearby distances), `ScanResults`, and satellite transponder
  frequencies; `auto` preserves the existing MHz formatting and `km` preserves
  the existing kilometre/metre formatting, while other surfaces remain auto.
- **Powiadomienia** toggles the same toast/sound preferences as
  `/notifications` (`Pokazuj powiadomienia toast`, `Dźwięk nowego alertu`)
  through the shared cache/hook and links to `/notifications`.
- **Dane lokalne** opens the lazy `CacheSettingsDialog` and links to the RODO
  explanation (`/about?sekcja=rodo`).
- **Kopia ustawień** exports
  `{ version: 1, preferences: { toast_enabled, sound_enabled,
  default_map_query, frequency_unit, distance_unit } }` as a Blob download
  `rf-settings-YYYYMMDD.json` and imports a JSON file (`input type=file`,
  ≤ 64 KB). Import validation is strict: version must be `1`, the top-level and
  preferences objects must contain exactly the known fields and no
  identifiers/secrets/extra data, booleans/enums must match, and
  `default_map_query` must be `null` or pass the shared
  `MAP_SEARCH_PARAM_KEYS` allowlist (`?`, unknown/duplicate/empty keys, empty
  strings and > 2000 characters rejected). Invalid files show a Polish
  `Nieprawidłowy plik ustawień: …` alert without echoing rejected keys/values or
  calling PATCH; valid files PATCH all five fields and show a success toast.

The RODO section (`/about?sekcja=rodo`) documents that account preferences are
stored per user in `user_preferences` and that settings export/import contains
only those five fields — never account identifiers, passwords, tokens, or
other sensitive data.

### Satellite pass reminders and ICS export (migration 0055)

Satellite pass watchdogs are stored on `watchdogs` with nullable
`satellite_norad_id` (foreign key to `satellites(norad_cat_id)` with `ON DELETE
RESTRICT`), `satellite_min_elevation_deg` (default 10, 0–90), and
`satellite_notify_before_min` (default 15, 0–180). A satellite target requires
observer `center_point`, is exclusive with `station_id`, `bts_site_key`,
`teryt_code`, and frequency targets (`422 satellite_target_conflict`), and must
reference an existing satellite (`400 satellite_not_found`); clearing the
satellite target resets the satellite fields to defaults. Target existence is
validated on create and, on PATCH, only for target fields supplied in the
payload, so an unchanged target that later disappeared does not block unrelated
edits. A satellite watchdog allows only `SATELLITE_PASS` in `event_types`
(other event types return `422 satellite_target_conflict`) and automatically
adds `SATELLITE_PASS` when the list is omitted/empty; `alert_events_entity_chk`
accepts `SATELLITE`, and `rf_watchdog` receives `SELECT` on `satellites` for
TLE predictions (the bot never returns or logs TLE lines). Partial index
`watchdogs_satellite_idx` covers non-null satellite targets.

The watchdog bot runs a shutdown-aware pass reminder loop every
`PASS_REMINDER_INTERVAL_SECS` (default 300, minimum 60). For each active owned
satellite watchdog it computes passes from `now` with the shared
`rf_engine::satellite_pass` SGP4 math over `max(24h, effective_lead + 2h)`,
where the effective reminder lead is `max(configured minutes, scheduler
interval)` so a configured 0-minute lead still alerts on the next scheduler
run; it selects passes with `aos_at > now` and `aos_at - now <= effective_lead`,
skips inactive watchdogs and satellites without usable TLE with a log, and
inserts `SATELLITE_PASS` alert events (entity type `SATELLITE`, entity id NORAD
id, Polish title `Przelot <name> za <N> min` or `za chwilę`, safe payload
without TLE) deduplicated by `sha256(watchdog_id|norad_id|aos_bucket)` with a
5-minute epoch-anchored `aos_bucket`. Existing dispatcher behavior applies:
quiet hours and daily digest group these non-TEST alerts, while WebPush, SSE,
and the notification center work unchanged.

The API exports the same pass query as RFC 5545 `.ics` at
`GET /api/v1/satellites/{norad_id}/passes.ics`: `text/calendar; charset=utf-8`,
`Content-Disposition: attachment; filename="rf-passes-<norad_id>-YYYYMMDD.ics"`,
`Cache-Control: no-store`, CRLF lines, 75-octet UTF-8-safe folding, escaped
TEXT values, UTC `DTSTAMP`/`DTSTART`/`DTEND`, `UID:rf-pass-<norad_id>-<aos_epoch>@rf-platform`,
`SUMMARY:Przelot <name>`, max-elevation/AOS/LOS azimuth `DESCRIPTION`, and
`CATEGORIES:SATELLITE`. Unknown satellites return `404`, missing/unusable TLE
`422 satellite_has_no_tle`, invalid queries `400`, and a valid TLE with zero
passes returns a valid empty calendar (never a success hiding missing TLE).
`api-server` and `watchdog-bot` share `rf_engine::satellite_pass`.

### Channel scanner

`GET /api/v1/scan` returns channels near a receiver with a free-space link
budget. Required: `lat`, `lon`. Optional: `radius_km` (default `50`, capped at
`500`), `freq_min_hz`, `freq_max_hz`, `modulation`, `status`, `source_type`,
`as_of`, `limit` (1–1000, default `100`), `offset`, and receiver parameters
`sensitivity_dbm` (default `-100`), `gain_dbi` (default `0`), `loss_db`
(default `0`). Each item includes the station, channel, distance, bearing,
EIRP, path loss, received power, and `audibility`
(`AUDIBLE`/`MARGINAL`/`OUT_OF_RANGE`). Channels with neither `eirp_dbm` nor
`erp_dbw` are not scan candidates because there is no transmit power to budget.

### Line of sight

`GET /api/v1/los` computes station-to-point line of sight. Required:
`station_id` (UUID), `channel_id` (the channel's database id), `lat`, `lon`,
and `target_height_m`. Optional: `sensitivity_dbm`, `gain_dbi`, `loss_db`, and
`as_of`. The response includes distance, bearing, EIRP, path loss, received
power, audibility, Earth-curvature drop, Fresnel radius, and `los_clear`.

### CHIRP export

`GET /api/v1/export/chirp` returns a CHIRP-compatible CSV attachment named
`rf-chirp-YYYYMMDD.csv`. Filters: `bbox`, `station_ids` (comma-separated
UUIDs), `freq_min_hz`, `freq_max_hz`, `as_of`, and `limit` (1–5000, default
`1000`).

### Universal dataset export (manifest and `/export/dataset`)

`GET /api/v1/export/manifest` is an authenticated, read-only JSON manifest
(`generated_at`, `resources`) describing the closed export allowlist:
`stations`, `live-repeaters`, `live-sondes`, `live-aprs`, `live-mesh`,
`web-sdrs`, `open-data/operators`, `open-data/equipment`,
`open-data/numbering`, `open-data/dab`, `open-data/dvb`,
`open-data/air-quality`, `open-data/amateur`, `open-data/maritime`,
`open-data/atlas`, `satellites`, `analytics/coverage`, plus `bts` with
`available=false`, `formats=[]`, and `unavailable_reason` citing the legal
BTS-D08 hold. Every resource advertises its Polish label, `formats`,
`max_rows` (5000), `default_rows` (1000), `geometry`, `license`,
`attribution`, and `params` (`name`, `kind` `string`/`number`/`date`/`enum`/
`bbox`, `required`, `values`). `json` and `csv` are available for every
available resource; `geojson`, `kml`, and `gpx` only for point-geometry
resources (`stations`, `live-*`, `web-sdrs`, `open-data/dab`,
`open-data/dvb`, `open-data/air-quality`, `open-data/amateur`,
`open-data/maritime`, `open-data/atlas`); `satellites` and
`analytics/coverage` are `json`/`csv` only.

`GET /api/v1/export/dataset?resource=<key>&format=<json|csv|geojson|kml|gpx>&limit=<1..5000>&…`
is an authenticated download. Unknown resources return `400` with code
`unknown_export_resource`; `resource=bts` returns `409` `export_unavailable`;
unsupported formats, unknown parameters, invalid filters (the same validators
as the existing list endpoints), or `limit` outside `1..5000` return `400`.
`as_of` is accepted only for historical `stations`; current-only resources
reject it with `400`. The APRS export `since` window is an integer 1–48 hours
(default 24); out-of-range or non-integer values return `400`. The query
enforces a hard `LIMIT limit` (default 1000)
and detects truncation with `limit + 1`. JSON returns
`{ resource, generated_at, row_count, limit, truncated, license, attribution,
gated, items }`; CSV uses explicit safe headers with RFC 4180 quoting and
`license,attribution` columns where they are not already in rows; GeoJSON is a
`FeatureCollection` with safe properties; KML/GPX use the shared `export.rs`
renderer. `analytics/coverage` exports flat aggregate rows with an explicit
`section` column (`totals`, `by_source`, `by_band`, `by_region`,
`by_operator`, `quality`, `freshness`) and remains ungated of `source_catalog`
mirroring `GET /api/v1/analytics/coverage` Task 6 semantics. Other
disabled/pending/rejected sources are gated like the list endpoints (empty
`200` with `gated: true` in JSON); `open-data/amateur` keeps per-network
licences/attribution and includes PZK rows only for authenticated private,
internal, non-commercial use with the PZK gate approved and opt-outs honored
(not a public export). No projection ever includes `raw`, source files/URLs,
APRS comments/weather/telemetry, repeater descriptions/websites, contact data,
or PII. Responses use the format `Content-Type`,
`Content-Disposition: attachment; filename="rf-<slug>-YYYYMMDD.<ext>"`,
`Cache-Control: no-store`, and `X-Content-Type-Options: nosniff`. The full
resource list, limits, attribution/RODO rules, PZK/RIPE notes, and BTS-D08 hold
are documented in the [data export policy](docs/runbooks/data-export-policy.md)
and summarized in the in-app `/export/policy` page.

### Station and repeater exports

`GET /api/v1/export/stations` and `GET /api/v1/export/repeaters` are
authenticated downloads in `geojson` (default), `csv`, `kml`, or `gpx` format.
Both accept `format`, `bbox`, `q`, `source_type`, `status`, and `limit`
(1–5000, default 1000; out-of-range returns `400`); stations additionally
accept `kind`, `freq_min_hz`/`freq_max_hz`, and `as_of`. Repeaters are
current-only and reject `as_of` with `400`.

Responses are attachments named `rf-stations-YYYYMMDD.<ext>` or
`rf-repeaters-YYYYMMDD.<ext>` (the station filename uses `as_of` when
present), with `Cache-Control: no-store` and `X-Content-Type-Options:
nosniff`. Station exports reuse the `/api/v1/stations` filters and historical
`as_of` snapshots (including historical channel states for the frequency
filter); repeater exports reuse the live repeater filters. Both respect
`source_catalog`: only enabled, approved sources are exported, so disabled or
pending sources return no rows. CSV/KML/GPX data is escaped, and only the
documented safe allowlists are selected — never `raw`, source files/URLs,
operator/contact data, or repeater descriptions/websites. Station exports
cover UKE stations only and repeater exports cover live BrandMeister/FM Poland
repeaters; external layers are excluded. There is deliberately **no BTS export**
pending legal sign-off (BTS-D08). Full rules, attribution, RODO, and the BTS
share-alike/raw-source-isolation rationale are in the
[data export policy](docs/runbooks/data-export-policy.md).

### API tests

```bash
# Unit tests for the API crate; no database required.
make api-test

# Ignored DB-backed tests. Needs a migrated PostGIS and Redis, selected by
# DATABASE_URL and REDIS_URL.
make api-test-db

# Full end-to-end smoke, including login, MVT tile, and scanner checks.
make smoke
```

The DB-backed tests create an isolated `#[sqlx::test]` database per test and
use Redis for the login limiter.

## Data sources and licenses

Every regulatory station dataset keeps its license and source URL in
`station_sources`; the Phase B open-data sources keep provenance in their own
tables and the shared `source_catalog`. Derived output must preserve
attribution. Before adding or enabling a source, complete the mandatory
[source onboarding runbook](docs/runbooks/source-onboarding.md). Wave 7
licences/attributions and the restored-source outreach matrix are in the
Wave 7 section above and
[`network-source-outreach.md`](docs/runbooks/network-source-outreach.md);
`OPENCELLID` remains the existing `approved+enabled` optional cellular context
(CC BY-SA 4.0, estimated/crowdsourced, not a regulator/5G source, not mixed
with UKE/coverage).

| Source | Use | License / attribution |
| --- | --- | --- |
| UKE | Licensed station and frequency data | UKE open data, **CC BY 4.0** — attribute UKE and link the dataset. |
| UKE hotspots JST | Hotspot map layer and open-data views | **CC0 1.0** — attribute UKE; February 2026 snapshot. |
| UKE telecom operators | Telecom-operator register (`/open-data`) | **CC0 1.0** — attribute UKE; removed entries remain with status `removed`. |
| UKE unlicensed equipment | Equipment register and station conditions | **CC BY 4.0** — attribute UKE; a base-station register, not a product catalogue. |
| UKE SIIS 2020 | Archival broadband map layer | **CC0 1.0** — attribute UKE; SIIS 2020 nodes, archival only, not current coverage. |
| UKE numbering plans | Numbering tab (`/open-data`) | **CC0 1.0** — attribute UKE; values are stored and shown verbatim. |
| GUGiK | Administrative boundaries and TERYT codes | GUGiK open data; attribute GUGiK and link the source. |
| OpenFreeMap / OpenStreetMap | Map tiles and basemap | © OpenStreetMap contributors, ODbL; attribution required on every map. |
| OSM Overpass | Communication towers, masts, antennas, BTS, repeaters, and telecom exchanges; Europe network boundaries and `building=data_center`/`building=data_centre` facilities via offline `network-ref-import` | **ODbL 1.0** — “© OpenStreetMap contributors (https://www.openstreetmap.org/copyright)”; rows stay isolated under `source = OSM` and never merge into UKE records. Network reference imports are local GeoJSON only (no scraping), restricted to Europe and allowlisted fields/operators; GeoPackage files convert to GeoJSON via `ogr2ogr` outside project dependencies. |
| OurAirports | Airports, runways, navaids, and airport voice frequencies | **Public Domain** — attribute OurAirports (https://ourairports.com); data is reference/context, not certified for navigation. |
| CelesTrak | Satellite catalog, OMM, group categories, frequency search, and SGP4 map positions | USSF GP public data under the **CelesTrak usage policy** — attribute “CelesTrak / Dr. T.S. Kelso”; fetch each group at most once per two-hour update and do not bulk-rehost without legal review. C4b propagates the stored TLEs in-process with SGP4, caches positions for 10 seconds, and serves a current-only `satellite_positions` MVT layer from zoom 4; positions are predictions, TLE lines are never exposed, and the popup carries the prediction caveat and attribution. |
| SatNOGS DB | Transponders, modes, and satellite metadata | **CC BY-SA 4.0** — attribute “SatNOGS DB contributors / Libre Space Foundation” and link https://db.satnogs.org/about/; share-alike applies to a redistributed derived database. |
| NOAA SWPC | Space weather, geomagnetic indices, and HF absorption (`https://services.swpc.noaa.gov/`) | **Public domain** (US NWS; terms https://www.weather.gov/disclaimer) — attribute “Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.” D-RAP is HAF for 1 dB vertical absorption in MHz, not absorption dB. Do not imply NOAA/NWS endorsement and do not present modified products as official government material. |
| GIOŚ EKOINFONET | Current air-quality stations (about 288), the 0–5 overall AQ index (0 best, 5 worst), and pollutant sub-indices (`https://api.gios.gov.pl/pjp-api/v1/rest/`) | **CC BY 4.0** (terms https://powietrze.gios.gov.pl/pjp/content/terms_of_service) — attribute “Źródło danych: GIOŚ - EKOINFONET”. Data are not fully verified and may change; show the observation/calculation time and note processed values. Do not exceed two requests per hour per resource; the hourly station-index sweep stays within that limit (one index request per station per hour, plus one station-list request per cycle). |
| UKE DAB+ permits | DAB+ radio permit register: networks, block layers, sites, transmitters, ERP/antenna parameters, and permit validity (`https://dane.gov.pl/pl/dataset/723`) | **CC BY 4.0** (terms https://dane.gov.pl/pl/dataset/723) — attribute “Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.” The permit register contains transmitter parameters only: do not infer EId/SId/ONID/NID/TSID/LCN, a MUXR3 block layer is not an ensemble, and a valid permit does not prove on-air status. Data stay in `broadcast_*` and never modify UKE `stations`/`network_sites`. C11a uses only dane.gov.pl dataset 723: EmiMaps coverage, RDS PI/PS, and automated KRRiT enrichment are not used (EmiMaps/RDS are rejected for licensing; KRRiT stays manual-only pending written permission). |
| UKE DVB-T/T2 permits | DVB-T/T2 television permit register: networks, multiplexes, sites, transmitters, ERP/antenna parameters, and permit validity (`https://dane.gov.pl/pl/dataset/994`) | **CC BY 4.0** (terms https://dane.gov.pl/pl/dataset/994) — attribute “Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.” The permit register contains transmitter parameters only: do not infer ONID/NID/TSID/SID/LCN/EId, and a valid permit does not prove on-air status. MUX8 is VHF 7 MHz, `MUX Litwa` is cross-border, `MUXL*` is local, and `DVB-T2 eksperyment` is experimental. The 5G Broadcast experiment is stored (`standard='5G_BROADCAST'`) but excluded from the DVB API/MVT/UI. Data stay in `broadcast_*` and never modify UKE `stations`/`network_sites`. C11b uses only dane.gov.pl dataset 994. |
| PZK repeater map | All-mode Poland repeater nodes (`https://przemienniki.net/export/rpts.json`) | **PZK database rights (private/non-commercial only)** — attribute `Dane: przemienniki.net / PZK`. PZK is enabled only because this deployment is private and non-commercial: do not expose a public bulk export, monetise the data, or merge it into UKE records. If the deployment becomes public or commercial, disable PZK and remove its map layer until written permission is recorded. Rows must pass the Poland bbox `48.9,14.0,55.0,24.3` and a Polish callsign prefix (`SP`/`SQ`/`SR`/`SN`/`SO`/`HF`/`3Z`); `mode`/`status` bitmasks are decoded, frequencies are integer Hz with a signed `rx - tx` offset, and `notes` (which can contain email addresses) are never stored. Opt-outs are honored. |
| BrandMeister talkgroups | DMR talkgroup directory (`https://api.brandmeister.network/v2/talkgroup`) | Public BrandMeister talkgroup data; attribute `Dane: BrandMeister`. The endpoint is an object map `{tgid: name}`, not an array. C8a stores talkgroups only: BrandMeister devices and hotspots remain in the existing live-worker layer and are never duplicated here. A truncated map below 1,000 unique talkgroups or half the stored catalog is rejected; about 1,851 talkgroups. Opt-outs are honored. |
| AllStarLink nodes | AllStarLink AllMon node directory (`https://allmondb.allstarlink.org/allmondb.php`) | **CC BY-SA 4.0** — attribute `Dane: AllStarLink (CC BY-SA 4.0)`. Use **AllMon only**; never fetch or parse `gennodes.php`, and store no IP addresses. The free-text location is kept as text and never geocoded, and no coordinates are invented. Filter to Polish callsign prefixes (`SP`/`SQ`/`SR`/`SN`/`SO`/`HF`/`3Z` plus a district digit); about 66 nodes. Opt-outs are honored. The AllStar content is CC BY-SA 4.0; share-alike applies to any bulk re-export of a derived database. |
| M17 reflectors | M17 Project host-file reflector directory (`https://raw.githubusercontent.com/M17-Project/hostfiles/main/M17Hosts.json`) | **CC BY 4.0** — attribute `M17 Project hostfiles (CC BY 4.0); data provided by DVRef`. Accept a snapshot only when `_metadata.license` is CC BY 4.0 and the attribution credits DVRef. About 234 reflectors (3 PL); public designator/name/modules/port/country/sponsor metadata only, with the public DNS hostname when present; raw IPv4 addresses are never stored or served, and there are no coordinates. Opt-outs are honored. |
| RIPE Atlas probes | Poland probe directory (`https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500`) | **RIPE Atlas Service Terms v3.5** (https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/) — anonymous read; **research/non-commercial use only**, and commercial use requires prior permission from the RIPE NCC. Attribute `RIPE Atlas, RIPE NCC` wherever probes appear. C13a stores probes only: no measurements, measurement results, or probe results. Probe coordinates are approximate/obfuscated and stored with `precision='obfuscated'`; a null geometry is kept but never mapped, and coordinates are never fabricated. The owner-supplied `description` and address fields are never stored, and the public `is_public` flag is shown in the probe table. The 2026-12-06 snapshot had 831 probes (285 connected, 45 disconnected, 398 abandoned, 80 written off, 23 never connected; 14 connected anchors). Daily cadence with a one-hour retry; data stay in `infra_atlas_probe` and never write UKE/C11/C8a/C12a tables. |
| PeeringDB | Network infrastructure catalog: Europe facilities, IXPs, operators, and declared IXP port/speed aggregates (`network_*` tables, `/network`, four network MVT layers) | **PeeringDB AUP** (https://www.peeringdb.com/aup) — research/non-commercial use; `approved`/`enabled` with `consent_required=false`; daily official snapshots `https://public.peeringdb.com/{fac,ix,org,net,carrier,netfac,netixlan,carrierfac,ixfac}-0.json` (no API key; offline fallback `PEERINGDB_SNAPSHOT_DIR`/`peeringdb-py`); no bulk pass-on; store allowlisted public business fields only (no contacts, emails, phones, POC, notes, addresses, IPs, router IDs, or `raw`). Declared IXP capacity from `netixlan.speed`/`operational`/`is_rs_peer` and `net.info_traffic`/`info_scope`/`info_types`/`info_prefixes4`/`6` is self-reported — not measured traffic or backbone capacity. |
| BTS_MATCH (derived) | **Derived source, not an external feed**: canonical BTS sites built from UKE `network_sites` (`site_category='BTS'`) and OpenCelliD `cell_sites`, with the API-owned `bts_operator_mnc_aliases` MNC override map read before the built-in constants, the active API-owned `bts_match_overrides` review decisions applied during scoring, `bts_sites`/`bts_site_members` rebuilt, and `bts_site_aliases` maintained hourly in one transaction | **Derived — licence and attribution come from the members, not from a stored per-site column.** The visible UKE members carry **UKE CC BY 4.0**; visible OpenCelliD members carry the exact **CC BY-SA 4.0** attribution below, and ShareAlike applies to the combined derived layer. `bts_sites` deliberately stores no licence/attribution and the API derives it from members. UKE permit coordinates are labelled `UKE_PERMIT` (published permit position, not a surveyed antenna centre); OpenCelliD positions are `ESTIMATED`; a site with no usable point is `UNKNOWN` and detail-only. The matcher is DB-only and never writes a raw `network_sites` or `cell_sites` row; `acquisition_mode='AUTO_BULK'` is nominal because it performs no fetch. |
| OpenCelliD | Poland cell/BTS observations (MCC 260), country export (`https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz`, token-gated) | **CC BY-SA 4.0** — exact attribution: `Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.` Cell positions are **estimated**, not exact tower coordinates; expose `range_m` and the estimated-position caveat, keep an unusable coordinate as `location=NULL`, and never map or derive a point from it. ShareAlike applies to the derived cell layer. The API token lives only in the Coolify runtime environment as `OPENCELLID_API_KEY`; never store it in the repository, database, `fetch_cache`, `raw`, logs, or CI. A run downloads the Poland export at most twice per day with a one-hour retry gate; a 304 still consumes one reservation. The 18-month export was observed at about 96,348 rows in 2024, while about 1.6M logical cells exist all-time; the 2026-12-07 export had 107,795 rows; 38,274 were 14-column and the 13-column remainder is recovered by padding the omitted trailing `averageSignal`. The snapshot guard requires at least 25,000 valid MCC-260 rows and 50% of the current active count, batch-upserts in one transaction, and marks absent rows `active=false` instead of deleting them. C14a stores data only in `cell_sites` and never writes UKE/C11/C8a/C12a/C13a tables. |
| SIPAM | Official Polish maritime zones (EEZ, territorial sea, contiguous zone, baseline, coastline), ports/roadsteads/marinas, wrecks, restricted/traffic/safety zones, cable/pipeline permits, and offshore wind farms (`https://ogc.sipam.gov.pl/geoserver/SIPAM/ows`, 14 layers) | **CC BY 3.0 PL** — attribute `Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)`. Store factual identifiers, names, codes, dates, legal status, dimensions, and geometry only. SIPAM `description`, `comments`, `notes`, and `additional_description` are **CC BY-NC-SA 3.0 PL** and must never be stored, served, or shown; the worker and API drop those keys and `raw`. About 1,944 features in the 2026-12-06 live probe (allow for source growth). The zones API/MVT expose the coastline layer together with the legal zones. Monthly cadence with a one-hour retry; data stay in `external_maritime_features` and never write UKE/C11/C8a tables. |
| EMODnet Bathymetry | DTM 2024 depth contours (`https://ows.emodnet-bathymetry.eu/wfs`, `emodnet:contours`, Baltic bbox `13.5,53.0,20.0,55.5`) | **CC BY 4.0** — attribute `EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.` The DTM is **not for navigation**: never use it for route planning, safety-of-life, chart replacement, or engineering. About 27 contours in the probe. Quarterly cadence with a one-hour retry; data stay in `external_bathymetry_contours`. |
| EMODnet Seabed Habitats | EUSeaMap 2025 EUNIS 2019 (800 m) modelled seabed habitats (`https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs`, `emodnet_view:eusm2025_eunis2019_800`, PL bbox `14.2,53.8,19.0,54.9`) | **CC BY 4.0** — attribute `Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the European Commission.` The product is **modelled, not surveyed**; keep that label visible. About 410 polygons in the probe. Ingest only the named EUSeaMap layer and never the HELCOM layer, whose sampled geometry was null. Quarterly cadence with a one-hour retry; data stay in `external_seabed_habitats`. |
| EMODnet Human Activities | Selected Polish layers: wind-farm points (26), wind-farm polygons (7), pipelines (17), and port points (6) (`https://ows.emodnet-humanactivities.eu/wfs`) | **CC BY 4.0** — attribute `This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer. CC BY 4.0.` EMODnet terms are CC BY 4.0 “unless indicated otherwise”, so before enabling each layer read its GeoNetwork metadata and record the metadata URL; a layer with a different originator licence must be disabled individually. Store factual attributes only (`name`, `status`, `power_mw`, `n_turbines`, `area_sqkm`, `length_m`, `year`, `dist_coast`, `operator`), never `notes` or place free text, and never merge into SIPAM rows. Weekly cadence with a one-hour retry; data stay in `external_maritime_features` with `source='EMODNET_HA'`. |
| EFIS | ECO Frequency Information System Polish allocations/applications (**disabled/pending**) | **No reuse licence stated**; public availability is not permission to redistribute. The source is seeded `enabled=false`, `license_status='pending'`, and the `efis-spectrum` worker is disabled. C12a implements no EFIS worker, app, API, MVT, or UI data; keep it absent until ECO gives written terms. |
| Global Fishing Watch | AIS-derived apparent fishing effort (**disabled/pending**) | **CC BY-NC 4.0**, non-commercial only, account/token required. The source is seeded `enabled=false`, `license_status='pending'`, and the `gfw-fishing` worker is disabled. C12a implements no GFW worker, app, API, MVT, or UI data; keep the token out of the browser and do not enable it without a non-commercial legal decision and an approved account. |
| DVRef YSF reflectors | DVRef YSF reflector directory (**disabled/pending**) | **CC BY 4.0** — attribute `Reflector data provided by DVRef`. The source is seeded `enabled=false`, `auth_mode='FREE_APPROVAL'`, and `api_key_env='DVREF_CALLSIGN'`; it requires a licensed callsign and a DVRef contact, and no DVRef worker is implemented or deployed in C8a. No DVRef data is requested, stored, or shown until that gate is satisfied. Never invent a callsign. |
| IMGW | Weather/hydrology (**deferred, not enabled**) | No IMGW data are ingested in this release. The source has no seed, worker, API, or map layer; its CC BY-NC-ND legal review is still pending. Do not enable or deploy an IMGW worker until that review is approved and a separate plan lands. |
| GeoNames | City centroids for city-only stations and **Europe city layer** (`network_cities`) | **CC BY 4.0** — attribute “GeoNames, CC BY 4.0”; pinned Poland dump (`PL.zip`, 2026-11-07, SHA-256 `3ce3f91f4779da6d3ea0c9c60e96d31ae1dd9c1dfbc0b359020c14050718c96b`), derived table `data/geonames-pl-cities.tsv`; Europe worker `geonames-cities-europe` consumes official `cities15000.zip`, filters `geo_countries.in_scope`, and stores allowlisted place fields in `network_cities` (no user names/contacts/raw). |
| GHSL UCDB | Europe urban centres/boundaries (`network_city_boundaries`/cities) | **CC BY 4.0** — `© European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0)`; offline `network-ref-import` from local GeoJSON, never scraped. |
| Eurostat/GISCO | Europe administrative statistical boundaries (`network_city_boundaries`) | **Eurostat/GISCO non-commercial use** (`approved`/`enabled`, accepted 2026-12-18, `consent_required=false`) — visible attribution `© EuroGeographics for the administrative boundaries; Eurostat/GISCO`; non-commercial/research only, commercial use excluded; offline `network-ref-import`. |
| Wikidata | Optional city metadata (no persons/contacts/notes) | **CC0 1.0** — attribute `Wikidata (https://www.wikidata.org/)`; offline CSV (`--kind cities --format csv`) or GeoJSON metadata import, not a geometry source. |
| OpenAIP | Airspace and aerodrome reference (**disabled/pending**) | **CC BY-NC 4.0** — non-commercial use only; attribute OpenAIP and keep “© OpenAIP” visible whenever an OpenAIP layer is shown. The source is seeded `enabled=false`, `license_status='pending'` until legal approval; no OpenAIP row is served while pending. |
| Packet Broker Mapper (LoRaWAN gateways) | LoRaWAN gateway registrations (**disabled/pending**) | No explicit data-reuse licence; the OpenAPI metadata is Apache-2.0 only. The source is seeded `enabled=false`, `license_status='pending'` until written permission is recorded; the permission contact is `ops@packetbroker.net`. No API/MVT row is served while pending. Attribute “Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.” Administrative and technical contacts are scrubbed before storage and are never exposed. The `EU_863_870` frequency plan is inferred for rows inside the Polish bbox (`frequency_plan_source='inferred_pl'`), not published by the API. |
| BrandMeister | Live DMR repeaters and hotspots | Public API; attribute BrandMeister and link to brandmeister.network. |
| FM Poland | Live FM/DMR nodes | Attribute FM Poland and link to fm-poland.pl. |
| SondeHub | Live radiosonde telemetry | **CC BY-SA 2.0** — attribute SondeHub and link to sondehub.org. |
| APRS-IS | Receive-only APRS station positions, weather and telemetry | No formal open-data licence; amateur-radio community data. Use a licensed sponsor callsign with `pass -1`, attribute `APRS-IS / T2POLAND` and the originating stations, keep only 24-48 h of current state, and complete a legal review before production use. |
| WebSDR operators | Admin-curated live receivers | Attribute the receiver operator and link to the receiver's own URL. Kiwi directory reuse requires permission; no directory scraping. |
| Community sources | Amateur and listener observations | Cached locally with attribution and a link to the origin; respect each source's terms. |

### Link-out only sources

These sources are deliberately **not ingested**. The `/open-data` tab
`Link-outy` only links to the original service and shows why the source is
pending, deferred, or rejected; there is no table, worker, API, or MVT layer
for any of them.

| Source | Scope | Status / licence position |
| --- | --- | --- |
| GPSJam | GNSS interference | Pending written permission; no data licence. Link-out only. |
| SOTA | Summits on the Air | Pending agreement with SOTA MT; private API, non-commercial/aggregation restrictions. |
| POTA | Parks on the Air | Pending agreement; no official data licence or stable API for third parties. |
| IOTA | Islands on the Air | Pending RSGB/IOTA permission; catalogue is personal, non-commercial use only. |
| HamQTH | Amateur callbook | Pending permission and data-minimisation review; registered-amateur audience only. |
| OpenAIP | Airspace/aerodrome reference | Pending legal review of CC BY-NC 4.0; no OpenAIP row is served while pending. |
| BeaconDB | Community Wi-Fi/Bluetooth/cell observations | Seeded `pending+disabled` in Wave 7 `0063` (`consent_required=false`) for licence/ToS and quality verification; no data, worker or import; Wi-Fi observations are not used. |
| IMGW | Weather/hydrology | Deferred pending the CC BY-NC-ND legal review; no seed, worker, or API. |
| WWFF | World Wide Flora & Fauna | Rejected; the rules forbid reproduction/storage/transmission without prior consent. |
| QRZ | Amateur callbook | Rejected; no free path, personal-use only, bots and redistribution prohibited. |

Do not strip attribution from cached raw records or from the map. If a source
changes its license, update this table and `station_sources` together.

**OpenCelliD attribution note.** The mandated CC BY-SA 4.0 string is
reproduced verbatim. In storage, an unusable coordinate becomes
`location=NULL` (it is never moved, rounded into range, or invented), and the
dedupe key is `radio:mcc:mnc:lac:cid[:unit]`, so PSC/PCI participates when
present.

## RODO

The platform follows RODO (GDPR) data minimisation:

- No personal names, home addresses, or other identifying details from amateur
  club records are stored or published.
- Amateur data is limited to **callsign, city, published club coordinates, and
  technical parameters** (frequency, band, mode, power, antenna data where
  already public). C8a stores public repeater/talkgroup/reflector metadata only:
  PZK `notes` are never stored, AllStar rows have no IPs and no coordinates,
  M17 stores only a public DNS hostname (never a raw IPv4), and every amateur
  worker checks `amateur_optouts` before writing.
- C13a stores public RIPE Atlas probe metadata only. The owner-supplied
  `description` and address fields are never parsed or stored, and coordinates
  are the published approximate/obfuscated points, never derived or refined.
- Wave 6 network data (`network_cities`, `network_city_boundaries`,
  `network_operators`, `network_facilities`, `network_ixps`, and relations)
  hold public business/object metadata only: names, types, statuses, public or
  city-precision locations, population, country codes, and declared parameters.
  Emails, phones, POC/contact persons, notes, addresses, IP addresses, router
  IDs, and raw payloads (`raw`) are never stored or served; disabled/pending
  sources never render data; PeeringDB IXP capacity is self-reported and not
  measured traffic/backbone capacity. See
  [`docs/runbooks/network-data.md`](docs/runbooks/network-data.md).
- Wave 7 network/connectivity data adds routes, landing points, country
  bandwidth/performance aggregates, logical ASN/BGP records, outage/quality
  metrics, aggregate coverage units, facility energy/context, history
  snapshots/trends and admin curation. Only allowlisted public business or
  aggregate fields are stored: **no IP addresses, peer IP/next-hop, UUIDs,
  raw measurements, probe/measurement IDs, URLs, test targets, addresses,
  postcodes, coordinates, tile geometry, contacts or PII**. Owner fields are
  company names only (max 20, no `@`); energy disclosures carry provenance and
  a safe `source_url`, never estimated values (`Brak danych — nie szacujemy.`);
  history stores only safe fields and no exact coordinates. Conditional and
  restored research sources remain seeded `pending+disabled`/`approved+disabled`
  with zero data, workers or imports; no scraping or ToS/registration bypass.
  Critical-infrastructure locations are reviewed with `SUPPRESS`/`APPROXIMATE`;
  `reason`/actor stay admin-only and never appear in public API/MVT/exports.
  See the Wave 7 section above and [`network-admin.md`](docs/runbooks/network-admin.md).
- Raw community submissions are cached for provenance only, are not exposed
  publicly, and are removed on request.
- Account data (`users`, `sessions`) is limited to what authentication needs
  and is never included in public responses.
- Account preferences (`user_preferences`) store only notification toggles,
  the optional default map query, and frequency/distance unit choices. Settings
  export/import (`rf-settings-YYYYMMDD.json`, strict version 1 schema) contains
  only those five preference fields and rejects extra fields, account
  identifiers, secrets, and tokens; it is never included in public responses.

## Roadmap

- **Step 2 — core-models:** typed domain models over the schema.
- **Step 3 — ingestor:** UKE dataset ingest with snapshot provenance.
- **Step 4 — API/RF:** station search, map queries, and RF calculations.
- **Step 5 — frontend:** map UI with license attribution.
- **Step 6 — live/watchdog:** live feeds (6a), then watchdogs and health
  notifications (6b).

## Troubleshooting

**Port already in use.** The stack binds 5432 (PostGIS), 6379 (Redis), and
8333 (SeaweedFS). Stop the conflicting local service or change the published
port in `docker-compose.yml`.

**A container is unhealthy.** `make up` uses `docker compose up -d --wait`, so
it fails when a healthcheck never passes. Inspect logs:

```bash
docker compose ps
docker compose logs postgis
docker compose logs redis
docker compose logs seaweedfs
```

**Migrations fail or look out of sync.** Check what `sqlx` thinks is applied,
then re-run from the correct directory:

```bash
# Export .env values into the current shell first.
set -a && . ./.env && set +a

(cd backend && sqlx migrate info)
(cd backend && sqlx migrate run)
```

**API starts but `/ready` returns 503.** PostgreSQL or Redis is unreachable, or
the schema is older than the deployed binary. Confirm `docker compose ps` shows
both healthy and that `DATABASE_URL` and `REDIS_URL` point at the running
containers, then run `(cd backend && sqlx migrate run)`. The API logs an
`expected`/`found` schema version at error level when the database is behind.
`/health` returning 200 with `/ready` returning 503 means the process is fine
but a dependency or the schema is not.

**S3 uploads fail locally.** Confirm SeaweedFS is healthy on port 8333 and that
`S3_ENDPOINT`, `S3_ACCESS_KEY`, and `S3_SECRET_KEY` in `.env` match the
Compose service. The bucket `rf-raw` must exist before ingestors write to it.

## License

MIT; see [`LICENSE`](LICENSE). The Rust workspace declares `license = "MIT"` in
`backend/Cargo.toml`.
