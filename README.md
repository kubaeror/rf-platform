# RF Platform

## Overview

RF Platform is a self-hosted, private platform for Polish RF and spectrum
intelligence. It collects licensed station data, radio-link records, reference
geometry, and (later) community observations into one queryable PostGIS
database, then serves them through a Rust API and map frontend.

The platform is operated privately: there is no public sign-up, no public
data dump, and no third-party analytics.

## Architecture

- **Rust workspace** (`backend/`) — Axum HTTP API, ingestors, RF engine, live
  workers, and watchdog, split into small crates.
- **PostgreSQL 18 + PostGIS 3.6** — system of record. Stations, channels,
  provenance, reference geometry, and change history all live here.
- **Redis 8.10.2** — cache and ephemeral coordination only. Losing Redis never
  loses data.
- **S3-compatible storage** — raw source snapshots (SeaweedFS locally, any
  S3-compatible provider in production) in the `rf-raw` bucket.

Local infrastructure runs through Docker Compose. Production runs on Coolify;
see [`deploy/coolify.md`](deploy/coolify.md).

## Repository layout

```text
rf-platform/
├── .env.example
├── .github/
│   └── workflows/
│       └── ci.yml
├── .gitignore
├── Makefile
├── README.md
├── docker-compose.yml
├── deploy/
│   └── coolify.md
├── scripts/
│   ├── check-schema.sql
│   ├── check-constraints.sql
│   ├── check-docs.sh
│   ├── ingest-smoke.sh     # ingestor fixture smoke test
│   └── smoke.sh            # foundation smoke test
└── backend/
    ├── .dockerignore
    ├── Cargo.toml
    ├── Cargo.lock
    ├── Dockerfile
    ├── Dockerfile.ingestor  # scheduled UKE/PLK ingestion job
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
    │   └── 0006_indexes_triggers.sql
    └── crates/
        ├── api-server/     # Axum HTTP process
        ├── core-models/    # shared domain types
        ├── live-workers/   # live feed workers
        ├── rf-engine/      # propagation and RF calculations
        ├── uke-ingestor/   # UKE dataset ingest
        └── watchdog-bot/   # health notifications
```

`docker-compose.yml` is local infrastructure only; the API is not part of the
Compose stack. Migrations live in `backend/migrations/`, one concern per file.

## Prerequisites

- Docker Engine with Docker Compose v2
- Rust 1.99.1 (pinned by `backend/rust-toolchain.toml`)
- `sqlx-cli` 0.9.0 with the `postgres` and `rustls` features
- `psql` (PostgreSQL 18 client) for manual database inspection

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

# 5. Run the API.
(cd backend && cargo run -p api-server)

# 6. Verify liveness.
curl http://localhost:8080/health
```

`make up` waits for all three containers to report healthy. If it exits
non-zero, inspect the failing service with `docker compose logs <service>`.

The local Compose stack publishes 5432 (PostGIS), 6379 (Redis), and 8333
(SeaweedFS S3 API) on `127.0.0.1` only, so they are not reachable from other
hosts. The API listens on 8080.

## Smoke test

`make smoke` (equivalent to `./scripts/smoke.sh`) runs the foundation check
end to end: it sources `.env`, starts the Compose stack, asserts that PostGIS,
Redis, and SeaweedFS are healthy, verifies authenticated S3 access and that the
`S3_BUCKET` bucket exists, applies migrations twice (idempotency), validates
the schema and constraints, runs the Rust tests, and probes `/health` and
`/ready` on a locally started API.

It needs Docker Compose v2, `sqlx-cli` 0.9.0, `ss` (from `iproute2`), and a
`curl` built with `--aws-sigv4` support (curl 7.75 or newer; confirm with
`curl --version`). The script refuses to run if port 8080 is already in use.

## Environment variables

Copy `.env.example` to `.env` and adjust values. Secrets in `.env.example` are
throwaway local development values and must never be reused in production.

| Key | Purpose |
| --- | --- |
| `DATABASE_URL` | PostgreSQL connection string used by the API, `sqlx`, and scripts. |
| `REDIS_URL` | Redis connection string for caching and readiness checks. |
| `S3_ENDPOINT` | S3-compatible endpoint for raw snapshot storage. |
| `S3_REGION` | S3 region; SeaweedFS accepts `us-east-1`. |
| `S3_ACCESS_KEY` | S3 access key ID. |
| `S3_SECRET_KEY` | S3 secret access key; generate a unique production value. |
| `S3_BUCKET` | Bucket for raw source files (`rf-raw`). |
| `API_BIND` | API listen address, default `0.0.0.0:8080`. |
| `RUST_LOG` | `tracing` filter, for example `info` or `debug`. |
| `SESSION_SECRET` | Signing secret for authenticated sessions. Generate a unique production value. |
| `MAP_STYLE_URL` | Map style URL for the frontend (OpenFreeMap dark style by default). |
| `APRS_ENABLED` | Enables the APRS live feed once live workers exist; off by default. |

Production values belong in Coolify environment variables, not in the
repository. See [`deploy/coolify.md`](deploy/coolify.md).

## Database

The schema is applied by the numbered migrations in `backend/migrations/` and
asserted by `scripts/check-schema.sql` and `scripts/check-constraints.sql`.

- **`stations`** — one row per licensed station, site, or point-to-point link.
  `business_key` is the stable identity, `station_kind` distinguishes kinds
  such as `FB`, `LINK`, or `AIRPORT`, and `location` is a PostGIS
  `geography(Point, 4326)`. A null `location` is allowed only when
  `location_precision = 'UNKNOWN'`, enforced by the
  `stations_location_precision_chk` constraint; coordinates are never guessed
  to fill a missing location. `station_history` records every observed change.
- **`station_channels`** — one row per frequency or channel of a station.
  Frequencies are stored as integer hertz (`freq_tx_hz`, `freq_rx_hz`) with
  bandwidth, emission code, modulation, ERP/EIRP, antenna height, azimuth, and
  polarization. `station_id` plus `channel_key` is unique.
- **`station_sources`** — per-source provenance for each station: dataset,
  file, URL, license, retrieval time, and the raw JSON record. Multiple sources
  can describe the same station, and `raw` keeps the original row for audit.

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
```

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
cd backend
cargo run -p uke-ingestor -- run --source rrl --snapshot 2026-09-30 --dry-run
cargo run -p uke-ingestor -- run --source radiolink --snapshot 2026-09-30 --dry-run
cargo run -p uke-ingestor -- run --source gsm --snapshot 2026-09-30 --dry-run
```

The live dry-run reports row counts, not channel counts; channel counts are
verified by the acceptance database test.

PDF sources (Airport and Registries) require `pdftotext` from
`poppler-utils`; the `Dockerfile.ingestor` runtime image installs it. Amateur
data follows RODO minimisation: the parser reads only an allowlist of technical
fields (callsign, city, frequencies, power, emission), and applicant/end-user
names, street/house addresses, and station numbers are never parsed or kept in
`station_sources.raw`. Since the source ZIP contains personal data, it is the
RODO exception to the general raw-archive rule and is never persisted to S3;
only sanitized parsed records and provenance remain. UKE datasets are **CC BY
4.0** and must be attributed to UKE with a link to the dataset; PKP/PLK rows
keep their own attribution.

For `make ingest-smoke`, `DATABASE_URL` must point to local Compose PostGIS
(`localhost` or `127.0.0.1`, port `5432`, user `rf`) and must not contain a
query string. The script rejects query parameters so they cannot override its
validated throwaway database target.

There is no scheduler inside the binary. Run it from an external scheduler —
for example the monthly Coolify scheduled task described in
[`deploy/coolify.md`](deploy/coolify.md) — and inspect `ingest_runs` plus the
container logs for failures. Out of scope: APRS, Signal Wiki, Uniden exports,
and device registry 53.

Ingestion-specific environment variables:

| Key | Purpose |
| --- | --- |
| `INGEST_USER_AGENT` | User agent sent to publishers; set a contactable value in production. |
| `INGEST_CUTOFF` | Earliest snapshot date to ingest, default `2026-01-01`. |
| `INGEST_TEMP_DIR` | Scratch directory for downloads and extraction, default under the system temp directory. |
| `INGEST_HTTP_TIMEOUT_SECS` | Per-request HTTP timeout, default `60`. |
| `INGEST_MAX_RETRIES` | Retries for transient HTTP failures, default `3`. |

## API

- `GET /health` — liveness. Always returns `200` with `{"status":"ok"}` while
  the process is running; it does not touch dependencies.
- `GET /ready` — readiness. Checks PostgreSQL (`SELECT 1`) and Redis (`PING`)
  with a 2 second timeout. Returns `200` with
  `{"status":"ready","db":"ok","redis":"ok"}`, or `503` with
  `{"status":"not_ready"}` when a dependency is unavailable.

Both endpoints are unauthenticated so Coolify and uptime checks can reach them.

## Data sources and licenses

Every dataset keeps its license and source URL in `station_sources`. Derived
output must preserve attribution.

| Source | Use | License / attribution |
| --- | --- | --- |
| UKE | Licensed station and frequency data | UKE open data, **CC BY 4.0** — attribute UKE and link the dataset. |
| GUGiK | Administrative boundaries and TERYT codes | GUGiK open data; attribute GUGiK and link the source. |
| OpenFreeMap / OpenStreetMap | Map tiles and basemap | © OpenStreetMap contributors, ODbL; attribution required on every map. |
| OpenAIP | Airspace and aerodrome reference (later step) | **CC BY-NC 4.0** — non-commercial use only; attribute OpenAIP. |
| Community sources | Amateur and listener observations | Cached locally with attribution and a link to the origin; respect each source's terms. |

Do not strip attribution from cached raw records or from the map. If a source
changes its license, update this table and `station_sources` together.

## RODO

The platform follows RODO (GDPR) data minimisation:

- No personal names, home addresses, or other identifying details from amateur
  club records are stored or published.
- Amateur data is limited to **callsign, city, and technical parameters**
  (frequency, band, mode, power, antenna data where already public).
- Raw community submissions are cached for provenance only, are not exposed
  publicly, and are removed on request.
- Account data (`users`, `sessions`) is limited to what authentication needs
  and is never included in public responses.

## Roadmap

- **Step 2 — core-models:** typed domain models over the schema.
- **Step 3 — ingestor:** UKE dataset ingest with snapshot provenance.
- **Step 4 — API/RF:** station search, map queries, and RF calculations.
- **Step 5 — frontend:** map UI with license attribution.
- **Step 6 — live/watchdog:** live feeds, alerting, and health notifications.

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

**API starts but `/ready` returns 503.** PostgreSQL or Redis is unreachable.
Confirm `docker compose ps` shows both healthy and that `DATABASE_URL` and
`REDIS_URL` point at the running containers. `/health` returning 200 with
`/ready` returning 503 means the process is fine but a dependency is not.

**S3 uploads fail locally.** Confirm SeaweedFS is healthy on port 8333 and that
`S3_ENDPOINT`, `S3_ACCESS_KEY`, and `S3_SECRET_KEY` in `.env` match the
Compose service. The bucket `rf-raw` must exist before ingestors write to it.
