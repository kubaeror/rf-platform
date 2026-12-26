# Coolify deployment guide

Production runs on a single Coolify instance with image-only deployments
driven by CI and, for production, a manual environment approval. This guide
covers the foundation stack and the map frontend:
PostGIS, Redis, SeaweedFS, the migration job, the API, the scheduled ingestor,
the live workers, the worker-runtime open-data apps, the watchdog, and the
frontend.

## Resources

| Resource | Coolify type | Image / source | Purpose |
| --- | --- | --- | --- |
| PostGIS | Database (PostgreSQL) | `postgis/postgis:18-3.7@sha256:7ef5be7f9886f2e5d47862ab9beb1f69e773e72d0148efaf77354784ed532142` | System of record for all station data. |
| Redis | Database (Redis) | `redis:8.12.2-alpine@sha256:7c001f908c1ff6b7cb87fabf75dce17abea4de0f4a4a1e26d94a43a7c2a4ddb2` | Cache and ephemeral coordination only. |
| SeaweedFS | One-click service | SeaweedFS | S3-compatible storage for raw snapshots and manual imports. |
| Migration job | Docker image application (one-off) | `ghcr.io/kubaeror/rf-platform/migrate:sha-<commit>` | Runs `sqlx migrate run` with the owner role. Rerun `scripts/bootstrap-db-roles.sh` separately after a migration that adds relations for the least-privilege service roles; the migration entrypoint does not run the bootstrap. |
| API | Docker image application | `ghcr.io/kubaeror/rf-platform/api:sha-<commit>` | Axum HTTP API on port 8080. |
| Ingestor image | Docker image application (image only) | `ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit>` | UKE/PLK ingestion; no public port. Run by a host systemd timer, not a Coolify scheduled task. |
| Backup image | Docker image application (image only) | `ghcr.io/kubaeror/rf-platform/backup:sha-<commit>` | PostGIS dump and SeaweedFS archive; run by host systemd timers. |
| Live workers | Docker image application | `ghcr.io/kubaeror/rf-platform/live-workers:sha-<commit>` | BrandMeister, FM Poland, SondeHub, WebSDR, Meshtastic (and MeshCore when enabled) ingestion; no public port. |
| Watchdog | Docker image application | `ghcr.io/kubaeror/rf-platform/watchdog:sha-<commit>` | Alert matching, Discord/Telegram delivery, and health notifications; no public port. |
| Frontend | Docker image application | `ghcr.io/kubaeror/rf-platform/frontend:sha-<commit>` | Nginx-served SPA; proxies `/api` to the API. |

Create the resources in that order so the API can reach its dependencies on
first boot. The ingestor and backup resources exist only to supply images for
host-started jobs; their jobs are started by the host scheduler described in
[`deploy/scheduler/`](../deploy/scheduler/README.md) and
[Backups](#backups).

The PostGIS and Redis images are digest-pinned above. The multi-arch index
digests were confirmed on 2026-11-29 with `docker buildx imagetools inspect`;
configure the production Coolify resources with the same digest-qualified
references, not the floating tags. The tag stays in front of the digest only
for readability, and the digest is what Docker resolves. SeaweedFS is a
Coolify one-click service, not a locally pinned database image; record the
resolved SeaweedFS image digest in the release ticket when it changes.

## Source onboarding

Adding or enabling a data source requires the mandatory checklist in
[`docs/runbooks/source-onboarding.md`](../docs/runbooks/source-onboarding.md):
legal gate (`license_status` stays `pending` until written consent or verified
terms are recorded), RODO minimization, isolated tables/worker/grant updates,
API/MVT/UI gating on `enabled = true` and `license_status = 'approved'`, tests,
and deployment review. New sources start with `enabled = false` and
`license_status = 'pending'`; never enable a pending source.

The `migrations-schema` CI job runs `./scripts/check-source-catalog.sh` in
the `Check source catalog gates` step after migrations and role bootstrap,
using `OWNER_DATABASE_URL` (the script prefers `OWNER_DATABASE_URL` and falls
back to `DATABASE_URL`); the required `migrations` gate depends on it and all
`db-tests` matrix legs. Run it locally with `make check-source-catalog`. Store
`api_key_env` secrets only in the Coolify application environment, use a
contactable user agent, and keep refresh intervals and daily budgets within
the source's terms.

## CI-built images (deploy-only)

The `images` job in [`.github/workflows/ci.yml`](../.github/workflows/ci.yml)
builds every first-party image in GitHub Actions and pushes it to GitHub
Container Registry. Coolify pulls these images; it does not build from Git.

| Image | GHCR repository |
| --- | --- |
| API | `ghcr.io/kubaeror/rf-platform/api` |
| Migration job | `ghcr.io/kubaeror/rf-platform/migrate` |
| Frontend | `ghcr.io/kubaeror/rf-platform/frontend` |
| Ingestor | `ghcr.io/kubaeror/rf-platform/ingestor` |
| Live workers | `ghcr.io/kubaeror/rf-platform/live-workers` |
| Watchdog | `ghcr.io/kubaeror/rf-platform/watchdog` |
| Worker runtime | `ghcr.io/kubaeror/rf-platform/worker-runtime` |
| Backup | `ghcr.io/kubaeror/rf-platform/backup` |

GHCR packages are private by default. Coolify needs registry credentials to
pull them: use a GitHub personal access token with `read:packages` (or an
equivalent scoped credential), stored only in Coolify's registry settings. Do
not reuse the CI `GITHUB_TOKEN`; it expires with the workflow run.

The workflow publishes `sha-<full-commit>` from a `Master` push or a branch
`workflow_dispatch`. The SHA tag identifies the commit, but Docker tags are
mutable: a re-run for the same commit can overwrite the tag. Only the recorded
image digest guarantees byte identity. A push to `Master` also moves the
human-readable `master` tag. A `v*` tag push does not rebuild anything: the
`promote` job re-runs the same Trivy gate, finds the latest successful `Master`
push run for the commit, downloads its `image-digest-<image>` artifact, and
requires the current SHA tag digest to equal that recorded digest before it
retags the manifest as the release tag (for example `v1.4.0`) with
`docker buildx imagetools create`. The promoted tag resolves to the same digest
as the SHA tag, so staging and production run the same bytes. There is no
`latest` tag; do not add one, and do not deploy a moving tag. `master` exists
for inspection only.

The `images` job runs only for a `workflow_dispatch` on a branch or a push to
`Master`. It never runs for a tag push, `pull_request`, or the weekly
`schedule`. The `promote` job runs only for a `v*` tag ref. Both jobs start
only after the same release gates pass: `test`, `frontend`, `migrations`,
`backup-restore`, `docker`, and `e2e`.

Each image is built for `linux/amd64`, gets BuildKit provenance and an SBOM,
and is scanned with Trivy after the push. The scan fails the job on any
`CRITICAL` or `HIGH` OS or library vulnerability that has a fix; unfixed
vulnerabilities are ignored. The `images` job writes the image name and digest
to the run summary and uploads an `image-digest-<image>` artifact with 30-day
retention.

The `promote` job does not rebuild. It re-runs the same Trivy gate against the
existing SHA image and fails on the same `CRITICAL`/`HIGH` findings. It also
finds the latest successful `Master` push run for the commit; a successful run
means the `images` job and its Trivy scan passed. If no such run exists,
promotion fails. It downloads that run's `image-digest-<image>` artifact and
fails if the artifact is missing or if the current SHA tag digest differs from
the digest staging used. Only after those
checks does it create the release tag and upload the same digest artifact for
the production deploy. Production therefore deploys the digest from the
successful `Master` build that staging deployed; the same-bytes guarantee is
enforced, not assumed. Tag a commit only after its `Master` `images` run has
published the SHA tags. Record the digest in the release ticket and verify it
at deploy time: the matching `sha-<commit>` tag identifies the commit, but only
the digest proves staging and production run the same bytes.

These resources are **Docker image** applications, not Git applications. Keep
Git auto-deploy, Git webhooks, and compile/build settings disabled in Coolify.
Application UUIDs are deployment configuration: store staging and production
values in GitHub repository or environment variables, never in the workflow or
this guide. The one-off migration job uses the dedicated `migrate` image, whose
entrypoint is `sqlx migrate run --source /app/migrations`; Coolify Docker-image
applications do not reliably apply a custom start command, so the entrypoint is
part of the image. The `ingestor` and `backup` images stay image-only resources for the host
systemd timers described in [6. Scheduled ingestion](#6-scheduled-ingestion) and
[Backups](#backups).

### Converting a Git application to a Docker image

Coolify must never clone or build this repository for a first-party resource.
Convert each of `rf-migrate`, `rf-api`, `rf-frontend`, `rf-live-workers`,
`rf-watchdog`, `rf-ingestor`, and `rf-backup` once:

1. Open the application in Coolify and set the source/build pack to **Docker
   image**. Do not leave a Git repository, Dockerfile, Nixpacks, or static-site
   build selected.
2. Set **Image name** to the GHCR repository from the table above, for example
   `ghcr.io/kubaeror/rf-platform/api`.
3. Set **Image tag** to an immutable `sha-<full-commit>` for the release. Never
   use `latest`, `master`, a branch name, or another moving tag.
4. Remove the Git repository URL, branch, base directory, Dockerfile path,
   build command, and any "build and store" setting.
5. Turn off **Auto deploy**, Git webhooks, preview deployments, and any
   "deploy on push" setting. Deploy through the workflow or press **Deploy**
   manually; Coolify never builds.
6. Keep the existing start command, ports, domains, healthcheck, environment
   variables, volumes, restart policy, and resource limits. Changing the image
   source must not change runtime wiring.
7. Add the GHCR credential from [GHCR registry credentials](#ghcr-registry-credentials)
   so the Coolify server can pull the private image.
8. Deploy once and confirm the deployment log shows a
   `Pulling ghcr.io/...:sha-...` step and no `git clone` or image build.

| Coolify app | Image repository | Runtime settings |
| --- | --- | --- |
| `rf-migrate` | `ghcr.io/kubaeror/rf-platform/migrate` | One-off; image entrypoint runs `sqlx migrate run --source /app/migrations`; no custom start command, port or domain. |
| `rf-api` | `ghcr.io/kubaeror/rf-platform/api` | Default entrypoint; port `8080`; healthcheck `/ready`. |
| `rf-frontend` | `ghcr.io/kubaeror/rf-platform/frontend` | Default entrypoint; port `80`; healthcheck `/`. |
| `rf-live-workers` | `ghcr.io/kubaeror/rf-platform/live-workers` | Default `run`; no port or domain. |
| `rf-watchdog` | `ghcr.io/kubaeror/rf-platform/watchdog` | Default `run`; no port or domain. |
| `worker-runtime` | `ghcr.io/kubaeror/rf-platform/worker-runtime` | Shared image; one app per source with `WORKER_SOURCE=repeaterbook`, `radioid`, `uke-hotspots`, `uke-telecom-operators`, `uke-unlicensed-equipment`, `uke-siib-broadband`, `uke-numbering`, `uke-dab`, `uke-dvb`, `pzk-repeaters`, `brandmeister-talkgroups`, `allstar-nodes`, `m17-reflectors`, `osm-overpass`, `ourairports`, `celestrak`, `satnogs`, `noaa-swpc`, `gios-air-quality`, `sipam-maritime`, `emodnet-bathymetry`, `emodnet-seabed-habitats`, `emodnet-human-activities`, `c13-atlas`, `opencellid`, `bts-matcher`, `lorawan-gateways`, `geonames-cities-europe`, `c13-peeringdb`, `osm-network-routes`, `emodnet-ha-cables`, `cloudflare-radar`, and `network-history-snapshot`. Do not deploy an OpenAIP app while its licence is pending, a LoRaWAN app while `LORAWAN` is disabled/pending, an EFIS/GFW app at all (both C12a spectrum/fishing sources are disabled/pending and have no worker code), any restored Wave 7 research source (seeded disabled in migration `0063`), any `pending`/`approved+disabled` source (including `OPEN_FIBRE_DATA`, `IODA` and other research candidates), any offline-CLI-only source with no worker app (`MLAB_NDT`/`OOKLA_OPEN` are `approved+enabled` in `0063` but have no Coolify app, only `network-performance-import`), or a DVRef app while its licence is pending. `rf-opencellid-worker` and `rf-cloudflare-radar-worker` are the Phase C/Wave 7 workers with source API secrets: each reads its token (`OPENCELLID_API_KEY`, `CLOUDFLARE_RADAR_API_TOKEN`) from its own app environment and never from CI, the repository, an image layer, or a log line. The legacy workers use the least-privilege `rf_worker` role; the network workers `geonames-cities-europe`, `c13-peeringdb`, `osm-network-routes`, `emodnet-ha-cables`, `cloudflare-radar`, and `network-history-snapshot` use `rf_network_worker` (the `rf_worker`/`rf_network_worker` matrix is migration 0065). The network workers need **no source API key or secret**; `rf-bts-matcher` keeps `rf_bts_matcher`, and `rf-bts-matcher`/`rf-network-history-snapshot-worker` are DB-only: no network key and no `OPENCELLID_API_KEY`. Set `ports_exposes=8080` (unused) because Coolify rejects an empty compose port range; no domain, healthcheck, or extra replica. |
| `rf-ingestor` | `ghcr.io/kubaeror/rf-platform/ingestor` | Image only; no port; run by the host timer. |
| `rf-backup` | `ghcr.io/kubaeror/rf-platform/backup` | Image only; no port; run by the host timers. |

Worker examples: `rf-repeaterbook-worker` (`WORKER_SOURCE=repeaterbook`),
`rf-radioid-worker` (`WORKER_SOURCE=radioid`), and one Phase B/C app per UKE,
OSM, OurAirports, CelesTrak, SatNOGS, NOAA SWPC, GIOŚ, UKE DAB+, UKE DVB-T/T2,
an approved amateur source (PZK, BrandMeister talkgroups, AllStar, M17), an
approved maritime source (SIPAM, EMODnet Bathymetry/Seabed Habitats/Human
Activities), the approved RIPE Atlas probe source, the approved OpenCelliD cell
source, the approved Packet Broker LoRaWAN source, or the approved Wave 6
network sources (`geonames-cities-europe`, `c13-peeringdb`). Do not create a
DVRef, EFIS, GFW, or OpenAIP app while its licence is pending, and do not deploy
any restored Wave 7 research source (seeds only, disabled in `0063`).
`AMATEUR` is both a pre-existing source key (the UKE Amateur service) and the
new C8a source category. The admin category filter returns the five C8a
sources, not the UKE source key; keep the two namespaces distinct in runbooks.

All share the worker image and the shared `S3_*` environment, but each app
uses the role-appropriate `DATABASE_URL` (`rf_worker` for legacy sources,
`rf_network_worker` for network sources, `rf_bts_matcher` for the derived BTS
matcher). Intentional fetch-budget/gate skips record `SKIPPED` in
`worker_heartbeats`/`worker_runs` with no `last_error` and leave
`last_success_at` unchanged; they are neither failures nor degraded runs.
The RadioID worker fetches the public CSV daily; the RepeaterBook worker polls
the manual inbox every five minutes. The public UKE, OurAirports, CelesTrak,
SatNOGS, NOAA SWPC, GIOŚ, RIPE Atlas, GeoNames, PeeringDB (official snapshot
host, AUP), and Packet Broker endpoints are key-free,
so no source API key is needed. OpenCelliD is the exception: its country export
is token-gated, and only `rf-opencellid-worker` reads `OPENCELLID_API_KEY`.
The worker endpoint comes from its `worker_catalog` row; the source-catalog
`bulk_source_url` is only a test/ops override. The network workers
`geonames-cities-europe`, `c13-peeringdb`, `osm-network-routes`,
`emodnet-ha-cables`, `cloudflare-radar`, and
`network-history-snapshot` use the least-privilege `rf_network_worker`
`DATABASE_URL` (same PostGIS service); legacy workers use `rf_worker`; the
owner URL is reserved for offline import CLIs and migrations. They still need
the shared `S3_*` values because the image builds the manual-import store.
Never put secrets or raw/contact data in the repository, CI, or a shared
environment.
`S3_*` is a runtime
secret: the worker apps use the API's manual-import bucket/credentials unless a
dedicated worker credential is provisioned, and it must never be baked into the
image or CI.

| Worker app | `WORKER_SOURCE` | Cadence | Download / scope |
| --- | --- | --- | --- |
| `rf-uke-hotspots-worker` | `uke-hotspots` | 30 days | UKE JST hotspot list, February 2026 snapshot. |
| `rf-uke-telecom-operators-worker` | `uke-telecom-operators` | 7 days | UKE telecom-operator register; removed entries stay with status `removed`. |
| `rf-uke-unlicensed-equipment-worker` | `uke-unlicensed-equipment` | 30 days | About 273 MB ZIP; base-station register, not a product catalogue. |
| `rf-uke-siib-broadband-worker` | `uke-siib-broadband` | 365 days | First non-304 run downloads the 1.15 GB archive; SIIS 2020 nodes only, archival, not current coverage. Failures and budget skips retry hourly (up to 4 attempts/day); normal cadence is yearly. |
| `rf-uke-numbering-worker` | `uke-numbering` | 7 days | 14 DataTables JSON numbering tables; each run is all-or-nothing. |
| `rf-uke-dab-worker` | `uke-dab` | 30 days (24-hour fetch retry) | UKE DAB+ permit snapshot from dane.gov.pl dataset 723 (`pozwolenia_dab_{r,h}`) into `broadcast_*` networks, block layers, sites, current transmitters, and append-only history. Merges `_r` and `_h` by validity, keeps regular and experimental decisions, and never infers EId/SId/ONID/NID/TSID/LCN. CC BY 4.0, key-free with no source API secret; the worker runs monthly, downloads only a changed ZIP (`daily_budget=4`), and retries a failed fetch after 24 hours. Never writes UKE `stations`/`network_sites`. |
| `rf-uke-dvb-worker` | `uke-dvb` | 30 days (24-hour fetch retry) | UKE DVB-T/T2 permit snapshot from dane.gov.pl dataset 994 (`pozwolenia_ntc_{r,h}`) into `broadcast_*` networks, multiplexes, sites, current transmitters, and append-only history. Merges `_r` and `_h` by validity, keeps regular/local/cross-border/experimental decisions, stores MUX8 as VHF 7 MHz `DVB-T/T2`, and never infers ONID/NID/TSID/SID/LCN/EId. CC BY 4.0, key-free with no source API secret; the worker runs monthly, downloads only a changed ZIP (`daily_budget=4`), and retries a failed fetch after 24 hours. The 5G Broadcast experiment is stored but excluded from the DVB API/MVT/UI. Never writes UKE `stations`/`network_sites`. |
| `rf-pzk-repeaters-worker` | `pzk-repeaters` | Daily (1 h retry) | PZK all-mode Poland repeater snapshot into `amateur_nodes`/`amateur_networks`. Keeps only visible, non-deleted rows with a Polish callsign prefix (`SP`/`SQ`/`SR`/`SN`/`SO`/`HF`/`3Z`) inside the Poland bbox `48.9,14.0,55.0,24.3`; decodes the `mode`/`status` bitmasks, stores integer Hz and signed `rx - tx`, uses a locator fallback, and keeps a no-point row as `LOW`. `notes` (which may contain emails) are never copied into `raw`; opt-outs are checked. **Private/non-commercial only**: do not deploy while the deployment is public or commercial, and do not expose a bulk export. Never writes UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `rf-brandmeister-talkgroups-worker` | `brandmeister-talkgroups` | 7 days | BrandMeister `/v2/talkgroup` object map into `amateur_talkgroups`; talkgroups only, never devices, hotspots, coordinates, or the live layer. Rejects a map below 1,000 unique talkgroups or half the stored catalog; about 1,851 talkgroups. Opt-outs are checked. Never writes UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `rf-allstar-nodes-worker` | `allstar-nodes` | 6 hours (1 h retry) | AllStarLink **AllMon only** (`allmondb.php`) into `amateur_nodes`, filtered to Polish callsign prefixes. About 66 nodes; free-text location is text, never geocoded. **Never fetch `gennodes.php`; no IPs are stored** and no coordinates are invented. Rejects a snapshot below 30 Polish nodes or half the stored catalog; opt-outs are checked. Never writes UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `rf-m17-reflectors-worker` | `m17-reflectors` | Daily (1 h retry) | M17 Project `M17Hosts.json` into `amateur_reflectors`, accepted only when `_metadata.license` is CC BY 4.0 and the attribution credits DVRef. About 234 reflectors (3 PL); public designator/name/modules/host/port/country/sponsor metadata only, no coordinates. Rejects a snapshot below 100 reflectors or half the stored catalog; opt-outs are checked. Never writes UKE `stations`/`network_sites` or C11 `broadcast_*`. |
| `rf-osm-overpass-worker` | `osm-overpass` | 7 days (1 h retry) | 16 sequential voivodeship Overpass requests, clipped to Poland; `external_sites` source `OSM`, ODbL 1.0 attribution. Tries the primary endpoint, then dresel Europe, VK Maps, and Private.coffee on 429/502/503/504 or network errors; `overpass.kumi.systems` is deliberately not used because it aliases the Private.coffee backend. A failed or partial request keeps the previous snapshot; failures retry hourly. |
| `rf-ourairports-worker` | `ourairports` | Daily | Four public-domain CSVs (airports, runways, navaids, airport frequencies) filtered to Poland. One budget reservation per run, conditional GET per file, feet/metres and kHz/MHz normalized to metres/hertz, prune only complete snapshots. **Do not deploy an OpenAIP app**: its CC BY-NC 4.0 licence is pending legal review and the source is seeded disabled. |
| `rf-celestrak-worker` | `celestrak` | 6 hours | Four CelesTrak GP CSV/OMM groups (`active`, `amateur`, `weather`, `stations`), one budget reservation per run. Send the `rf-platform-celestrak/0.1` User-Agent; a repeat-download 403 “has not updated” is a skip, and a 5xx pauses requests for at least 15 minutes. Six-digit NORAD objects keep OMM but have no TLE. |
| `rf-satnogs-worker` | `satnogs` | Daily | Full SatNOGS satellite and transmitter snapshots (about 1.6 MB + 4.0 MB), joined by NORAD ID then `sat_id`. CC BY-SA 4.0 attribution is stored on every row. Transponders are soft-pruned only on complete snapshots of at least 4,000 rows and 50% of the current catalog; one budget reservation covers both requests. |
| `rf-noaa-swpc-worker` | `noaa-swpc` | 5 min | NOAA SWPC space weather: Kp, solar wind/IMF, X-ray, proton flux, R/S/G scales, alerts, F10.7/solar cycle, Dst, and the numeric D-RAP HAF grid. Public domain and key-free; no secrets. Rows stay in `space_weather_*` and never write UKE `stations`/`network_sites`. |
| `rf-gios-air-quality-worker` | `gios-air-quality` | 1 hour | GIOŚ EKOINFONET active air-quality stations (about 288) and the current AQ index on the 0–5 scale plus per-pollutant sub-indices. CC BY 4.0, key-free; no secrets. Rows stay in `env_stations`/`env_current` and never write UKE `stations`/`network_sites`. |
| `rf-sipam-maritime-worker` | `sipam-maritime` | 30 days (1 h retry) | Official SIPAM Polish maritime zones, ports/roadsteads/marinas, wrecks, restricted/traffic/safety zones, cable/pipeline permits, and offshore wind farms from 14 WFS layers (about 1,944 features in the 2026-12-06 probe) into `external_maritime_features`. CC BY 3.0 PL, key-free; requests EPSG:4326, rejects the `sipam.gov.pl` HTML host trap, and never stores the CC BY-NC-SA `description`/`comments`/`notes`/`additional_description` free text. Per-layer complete-snapshot 50% prune; a failed layer keeps its rows. Never writes UKE `stations`/`network_sites`, C11 `broadcast_*`, or C8a `amateur_*`. |
| `rf-emodnet-bathymetry-worker` | `emodnet-bathymetry` | 90 days (1 h retry) | EMODnet DTM 2024 depth contours (`emodnet:contours`, Baltic bbox `13.5,53.0,20.0,55.5`) into `external_bathymetry_contours`; about 27 `LineString`s with integer `elevation_m`. CC BY 4.0, key-free. The exact attribution includes **“Not for navigation.”**; never present the layer as a chart or use it for route planning. Needs at least 20 contours; soft-prunes only a complete snapshot above 50% of current. Never writes UKE/C11/C8a tables. |
| `rf-emodnet-seabed-habitats-worker` | `emodnet-seabed-habitats` | 90 days (1 h retry) | EMODnet EUSeaMap 2025 EUNIS 2019 (800 m) modelled seabed habitats (`emodnet_view:eusm2025_eunis2019_800`, PL bbox `14.2,53.8,19.0,54.9`) into `external_seabed_habitats`; about 410 `MultiPolygon`s. CC BY 4.0, key-free, `MEDIUM` confidence. The HELCOM layer is never requested because its sampled geometry was null. Needs at least 300 polygons; soft-prunes only a complete snapshot above 50% of current. Never writes UKE/C11/C8a tables. |
| `rf-emodnet-human-activities-worker` | `emodnet-human-activities` | 7 days (1 h retry) | Four selected EMODnet Human Activities layers into `external_maritime_features` (`source='EMODNET_HA'`): wind-farm points 26, wind-farm polygons 7, pipelines 17, and ports 6. CC BY 4.0, key-free, `MEDIUM` confidence. **Check each layer's GeoNetwork metadata before enabling it**: the general CC BY 4.0 applies “unless indicated otherwise”, and a layer with a different originator licence must be disabled individually. Only factual attributes are stored; `notes` and place free text are dropped. Per-layer minimums and 50% guards; a failed layer keeps its rows. Never writes UKE/C11/C8a tables and never merges into SIPAM rows. |
| `rf-c13-atlas-worker` | `c13-atlas` | Daily (1 h retry) | RIPE Atlas Poland probe directory (`/api/v2/probes/?country_code=PL&page_size=500`) fetched as two 500-row pages into `infra_atlas_probe`; 831 probes in the 2026-12-06 snapshot (285 connected, 45 disconnected, 398 abandoned, 80 written off, 23 never connected; 14 connected anchors). Validates `count`/`results` and every positive `id`, rejects more than 1,000 rows, requires at least 500 rows and half of the current catalog, aborts without partial writes on a short/empty/schema-drift response, and retries 429/5xx three times. Coordinates are approximate/obfuscated (`precision='obfuscated'`); null geometry stays NULL and is never mapped. Absent probes are marked `active=false`, never deleted. Owner `description`/address text is never stored. RIPE Atlas Service Terms v3.5: research/non-commercial use, attribution `RIPE Atlas, RIPE NCC`; commercial use requires prior RIPE NCC permission. Probes only, never measurements/results. Never writes UKE/C11/C8a/C12a tables. PeeringDB has its own Wave 6 `c13-peeringdb` worker and `/network` surface (see the Wave 6 network layer runbook above). |
| `rf-osm-network-routes-worker` | `osm-network-routes` | 7 days (1 h retry) | Wave 7 OSM/Overpass Europe routes and cable landing stations into `network_routes*`/`network_landing_points` (ODbL 1.0, key-free, `rf_network_worker`, shared `S3_*`, no public port/domain). Cache key `osm-network-routes:overpass:europe:{endpoint_alias}`, one `reserve_budget`/run, `RequestCap` 3, POST no conditional headers + content hash; allowlisted tags only, no contacts/people/raw. |
| `rf-emodnet-ha-cables-worker` | `emodnet-ha-cables` | 7 days (1 h retry) | Wave 7 six EMODnet Human Activities WFS cable layers (CC BY 4.0, originator per layer, key-free, `rf_network_worker`). `RequestCap` 360, keys `emodnet_ha_cables:{layer}:page:{start_index}`; all six layers fetched before one atomic commit; partial failure preserves prior rows/no prune/audit. |
| `rf-worldbank-bandwidth-worker` | `worldbank-bandwidth` | retired (migration 0069) | **Do not run/deploy a live poll.** API v2 returns only stale Africa Development Indicators with empty `countryiso3code`; the worker catalog row is disabled and historical 2000–2008 data (DataBank WDI Database Archives, CC BY 4.0) is imported only by offline `network-bandwidth-import`. Remove/stop any existing app. The separate offline-only `ITU_DATAHUB_BANDWIDTH` source (CC BY-NC-SA 3.0 IGO, official DataHub CSV, no worker app) is imported with `network-bandwidth-import --source ITU_DATAHUB_BANDWIDTH --format itu-csv`. |
| `rf-cloudflare-radar-worker` | `cloudflare-radar` | Daily (1 h retry) | Wave 7 Cloudflare Radar outages/quality/timeseries (CC BY-NC 4.0, sample of Cloudflare network). **Secret `CLOUDFLARE_RADAR_API_TOKEN` set only in this Coolify app**; missing token ⇒ zero HTTP/writes and a `SKIPPED` heartbeat/run (not a success). Keys `cloudflare_radar:{outages,quality_iqi,http_timeseries}`, `RequestCap` 9, bearer via shared helper, never cached. |
| `rf-network-history-snapshot-worker` | `network-history-snapshot` | Daily | Wave 7 DB-only snapshots/diffs/trends/watchlist alerts (`source_key=NULL`, no HTTP/fetch_cache/budget, no `source_freshness`/`network_import_runs` writes). Retention `HISTORY_RETENTION_DAYS` default 730; alerts `NETWORK_CHANGE` via existing dispatcher; key-free. |
| `rf-opencellid-worker` | `opencellid` | Daily (1 h retry) | OpenCelliD Poland MCC 260 country export (`/ocid/downloads?type=mcc&file=260.csv.gz`, token-gated with `OPENCELLID_API_KEY`) into `cell_sites`; at most two downloads per day. The production gzip is headerless; the worker accepts an optional exact header, pads the 2026 13-column variant (omitted trailing `averageSignal`) only when its coordinates are usable, filters MCC 260, and stores radio/MCC/MNC/LAC/CID, PSC/PCI, estimated coordinates, `range_m`/`samples`, and upstream first/updated times. The worker reads the endpoint from its `worker_catalog` row; `source_catalog.bulk_source_url` is only a test/ops override. Coordinates outside the Poland envelope keep `location=NULL`; they are detail-only and never mapped or derived. Requires at least 25,000 valid rows and 50% of current active, upserts in one transaction, marks absent rows `active=false`, and retries 401/429 only on the next day; the local two-download budget resets at UTC midnight; 5xx is attempted up to three times (two retries). A 304 skips writes but still consumes one of the two daily budget reservations. CC BY-SA 4.0 exact attribution on every row. Never writes UKE/C11/C8a/C12a/C13a tables, stores the token, or logs the token URL. |
| `rf-lorawan-worker` | `lorawan-gateways` | 3 hours (gated) | **Do not deploy while the source is disabled/pending.** Packet Broker Mapper gateways within 500 km of central Poland, clipped to the national bbox; contacts are scrubbed and `EU_863_870` is inferred for rows in the bbox. The worker exits before any network request until `LORAWAN` is enabled and licence-approved after written permission from `ops@packetbroker.net`. Then deploy this app; the API/MVT return one feature per physical gateway (EUI when present, otherwise the registration key), never `raw` or contact fields. |

The `DVREF` source and `dvref-ysf` worker row are seeded `enabled=false`; no
DVRef `WORKER_SOURCE` or app exists in C8a. Do not create one until a licensed
`DVREF_CALLSIGN` and a DVRef contact are configured and the source is flipped to
enabled. Never invent a callsign; DVRef rows and the `Reflector data provided by
DVRef` attribution stay absent until then.

### Worker runtime runbook

Each app is a separate Docker-image application with one replica, restart
always, `ports_exposes=8080`, and no domain. Deploy migration `0063`
(schema 63) first, then the API/frontend release, then the deployable apps
(plus the gated LoRaWAN row); the Wave 6 runbook below records the historical
`0062`/schema 62 order. The derived matcher is `rf-bts-matcher`
(`WORKER_SOURCE=bts-matcher`), DB-only and key-free; deploy it with the same
`DATABASE_URL` (least-privilege `rf_bts_matcher` role) and S3 environment as
the other `worker-runtime` apps, with no `OPENCELLID_API_KEY`. Deploy
`rf-noaa-swpc-worker` (`WORKER_SOURCE=noaa-swpc`),
`rf-gios-air-quality-worker` (`WORKER_SOURCE=gios-air-quality`),
`rf-uke-dab-worker` (`WORKER_SOURCE=uke-dab`), and
`rf-uke-dvb-worker` (`WORKER_SOURCE=uke-dvb`) after the API and frontend so the
propagation, air-quality, and broadcast data can render. Deploy
`rf-pzk-repeaters-worker` (`WORKER_SOURCE=pzk-repeaters`),
`rf-brandmeister-talkgroups-worker`
(`WORKER_SOURCE=brandmeister-talkgroups`),
`rf-allstar-nodes-worker` (`WORKER_SOURCE=allstar-nodes`), and
`rf-m17-reflectors-worker` (`WORKER_SOURCE=m17-reflectors`) after the
API/frontend release; none needs a source API secret. Deploy PZK only while the
deployment remains private/non-commercial, and do not deploy a DVRef app.
Deploy the four C12a apps
(`rf-sipam-maritime-worker`, `rf-emodnet-bathymetry-worker`,
`rf-emodnet-seabed-habitats-worker`, and
`rf-emodnet-human-activities-worker`) after the API/frontend release; all are
key-free and need no source API secret. **Do not create EFIS or GFW apps**:
`EFIS` and `GFW` stay `enabled=false, license_status='pending'`, and C12a has no
worker code for them. Deploy `rf-c13-atlas-worker` (`WORKER_SOURCE=c13-atlas`)
after the API/frontend release; it is key-free and needs no source API secret.
Deploy the Wave 6 network workers after migration `0062` and the API/frontend
release: `rf-geonames-cities-europe-worker`
(`WORKER_SOURCE=geonames-cities-europe`) and `rf-c13-peeringdb-worker`
(`WORKER_SOURCE=c13-peeringdb`). Both are key-free with no source API secret
and use the least-privilege `rf_network_worker` `DATABASE_URL` plus the shared
`S3_*` manual-import store, one replica, restart always, `ports_exposes=8080`,
no domain. PeeringDB runs
under the AUP (research/non-commercial, attribution `PeeringDB`, **no bulk
pass-on**); it fetches only the nine official daily snapshots
`https://public.peeringdb.com/{fac,ix,org,net,carrier,netfac,netixlan,carrierfac,ixfac}-0.json`
with no API key, or reads local `{object}-0.json` files from
`PEERINGDB_SNAPSHOT_DIR` (offline fallback after a `peeringdb-py` export).
Never pass on bulk dumps; never store contacts/e-mails/phones/POC/notes/
addresses/IP/raw. See the Wave 6 network runbook below. Create
`rf-opencellid-worker` (`WORKER_SOURCE=opencellid`) only after
this branch is merged and the API/frontend release is live; it reads
`OPENCELLID_API_KEY` from its own app environment. Do not add the token to CI,
the repository, the image, a shared environment, the worker catalog,
`fetch_cache`, `raw`, or logs. The image deploy workflow does not
patch their UUIDs, so
deploy them manually
and confirm each writes
`worker_heartbeats`, `worker_runs`, and `source_freshness`. The
`rf-lorawan-worker` row in the table stays undeployed while `LORAWAN` is
disabled/pending. The SIIS worker reads only
`2020/infrastructure_node_view.csv`; its data is the 2020 SIIS archive, not
current broadband coverage. The OSM worker sends a truthful
`rf-platform-osm/0.1` User-Agent and spaces its 16 requests 3 seconds apart.

### Wave 6 network layer runbook (migrations 0060–0062)

Deploy in this order: `rf-migrate` with `0060`–`0062` (schema 62) →
`scripts/bootstrap-db-roles.sh` → `scripts/check-db-roles.sh` →
`scripts/check-source-catalog.sh` → `rf-api` with `/ready` reporting schema 62
→ `rf-frontend` (lazy `/network` and four current-only network MVT layers) →
the two network workers (`rf-geonames-cities-europe-worker`,
`rf-c13-peeringdb-worker`). Network tables grant only `SELECT` to `rf_api`/
`rf_backup`; all other runtime roles and PUBLIC are denied, except the
dedicated `rf_network_worker` role for the network workers. Use
`rf_network_worker` `DATABASE_URL` for the network workers and the owner URL
only for one-off CLI; the API never receives the owner URL.

**Workers** (one Docker-image app per `WORKER_SOURCE`, one replica, restart
always, `ports_exposes=8080` unused, no domain/healthcheck, shared `S3_*`;
no secrets or API keys):

- `rf-geonames-cities-europe-worker` with `WORKER_SOURCE=geonames-cities-europe`
  — official GeoNames `cities15000.zip` (CC BY 4.0, key-free; endpoint from
  `source_catalog.bulk_source_url` test/ops override or default), filtered to
  `geo_countries.in_scope`, ≥500 valid cities per complete snapshot; cache key
  `geonames:cities15000`, one `reserve_budget`/run, `RequestCap` 4. Soft-delete
  only absent `GEONAMES` rows on successful snapshots.
- `rf-c13-peeringdb-worker` with `WORKER_SOURCE=c13-peeringdb` — nine official
  daily snapshots from `https://public.peeringdb.com/{fac,ix,org,net,carrier,netfac,netixlan,carrierfac,ixfac}-0.json`;
  optional `PEERINGDB_SNAPSHOT_DIR=/path` (files `{object}-0.json` from
  `peeringdb-py`) for offline fallback with no automatic API fallback. PeeringDB
  AUP: research/non-commercial, attribution `PeeringDB`, **no bulk pass-on**;
  cache keys `peeringdb:{object}:0`, one `reserve_budget`/run, `RequestCap` 27;
  one atomic transaction with `verify_snapshot_fail_atomic`; allowlisted public
  business fields only (no e-mails/phones/POC/notes/addresses/IP/router IDs/raw).
  Declared IXP port capacity (`netixlan.speed`/`operational`/`is_rs_peer` and
  `net.info_traffic`/`info_scope`/`info_types`/`info_prefixes4`/`6`) is
  self-reported, not measured traffic or backbone capacity. API/MVT responses
  carry only numeric `declared_*`/`operational_*` fields (no note text); the
  UI, map popups and legends must keep the note
  „Deklarowana pojemność portów IXP (PeeringDB, samodzielnie zgłaszana) — nie
  jest zmierzonym ruchem ani pojemnością tras backbone” visible.
- Do not deploy restored research sources (Wave 7 `0063` seeds, disabled) or
  any pending/disabled source; `OPENCELLID` remains the existing optional
  cellular context (not mixed with UKE/coverage).

**One-off offline CLI** (`network-ref-import`, no scraper, no secrets in repo/
CI; `DATABASE_URL` must be the owner connection, e.g.
`DATABASE_URL="$OWNER_DATABASE_URL"`):

```bash
# Boundaries from GHSL UCDB (CC BY 4.0); analogous for EUROSTAT_GISCO
# (non-commercial, visible © EuroGeographics for the administrative boundaries)
network-ref-import --kind boundaries --source GHSL_UCDB --format geojson \
  --file <ghsl.geojson> --dataset-name ghsl-ucdb-r2024a --dataset-version R2024A

# OSM facilities: building=data_center / building=data_centre, operator allowlist
network-ref-import --kind facilities --source OSM --format geojson \
  --file <osm-facilities.geojson> --dataset-name osm-datacenters-europe

# Wikidata optional city metadata CSV (allowlisted fields only, CC0)
network-ref-import --kind cities --source WIKIDATA --format csv \
  --file <wikidata-cities.csv> --dataset-name wikidata-city-metadata

# Validate without writes (also allowed for pending/disabled sources)
network-ref-import --kind boundaries --source GHSL_UCDB --format geojson \
  --file <ghsl.geojson> --dataset-name ghsl-ucdb-r2024a --dry-run
```

The `network-ref-import` binary is **not** included in the `worker-runtime`
Docker image (`backend/Dockerfile.worker-runtime` copies only `/app/worker-runtime`).
Run it on an operator host from the repository checkout with the owner
`DATABASE_URL` (`(cd backend && cargo run -p worker-runtime --bin network-ref-import -- …)`),
or build the binary explicitly with
`(cd backend && cargo build --release -p worker-runtime --bin network-ref-import)` and copy
`backend/target/release/network-ref-import` into a one-off owner-connected
container/job. No S3 or API secret is needed. GeoPackage
files must be converted to GeoJSON with `ogr2ogr` outside project dependencies.
Imports are Europe-scoped (`geo_countries.in_scope`), ignore unknown/contact/
PII properties (`raw` never stored), soft-delete only absent rows of their own
source, and never modify `network_sites`/`stations`/`external_sites`. Without
`--dry-run` the source must be `approved`+`enabled`, otherwise exit 1 with
`source gate blocked: <KEY>` and zero writes.

After the first runs confirm: `/api/infra/v1/network/sources` lists all active
network sources with `consent_required` (never `consent_reference`/`consent_date`);
`/network` tabs/detail/compare/analytics render with attribution and the
declared-capacity note; the four MVT layers (`network_cities`,
`network_city_boundaries`, `network_facilities`, `network_ixps`) are current-only
and reject `as_of`; pending/disabled sources render „Oczekuje na zgodę”/„Brak
danych”; tables contain no `raw`/contact/IP columns; `stations`, `network_sites`,
`external_sites`, `broadcast_*`, `amateur_*`, and `external_*` counts are
unchanged. Full commands, gates, attributions, RODO, soft-delete and
troubleshooting: [`docs/runbooks/network-data.md`](../docs/runbooks/network-data.md);
HTTP/cache policy: [`docs/runbooks/worker-http-cache.md`](../docs/runbooks/worker-http-cache.md).

### Wave 7 network backbone runbook (migration 0063, schema 63)

Deploy in this order: `rf-migrate` with `0063_network_backbone.sql` (schema
63) → `scripts/bootstrap-db-roles.sh` → `scripts/check-db-roles.sh` →
`scripts/check-source-catalog.sh` → `rf-api` with `/ready` reporting schema 63
→ `rf-frontend` (lazy `/network` 14 tabs, lazy `/admin/network`, new map
layers, saved views/PNG export) → the five Wave 7 workers below. All network
tables grant `rf_api`/`rf_backup` `SELECT`-only except API-owned
`network_watchlist`/`network_curation_rules` (`rf_api` DML); all other runtime
roles and PUBLIC are denied except the dedicated `rf_network_worker` role.
Use `rf_network_worker` `DATABASE_URL` for network workers and the owner URL
only for one-off CLI; the API never receives the owner URL. Full runbooks:
[`docs/runbooks/network-data.md`](../docs/runbooks/network-data.md),
[`network-routes.md`](../docs/runbooks/network-routes.md),
[`network-bandwidth.md`](../docs/runbooks/network-bandwidth.md),
[`network-routing.md`](../docs/runbooks/network-routing.md),
[`network-outages.md`](../docs/runbooks/network-outages.md),
[`network-coverage.md`](../docs/runbooks/network-coverage.md),
[`network-facility-energy.md`](../docs/runbooks/network-facility-energy.md),
[`network-history.md`](../docs/runbooks/network-history.md),
[`network-admin.md`](../docs/runbooks/network-admin.md),
[`network-source-outreach.md`](../docs/runbooks/network-source-outreach.md).

**Worker apps Wave 7** (one Docker-image app per `WORKER_SOURCE`, one
replica, restart always, `ports_exposes=8080` unused, no domain/healthcheck,
shared `S3_*` manual-import store as other `worker-runtime` apps, owner
`DATABASE_URL`; never put secrets in Git/CI/image/logs/`fetch_cache`):

- `rf-osm-network-routes-worker` with `WORKER_SOURCE=osm-network-routes` —
  OSM/Overpass Europe routes + `telecom=cable_landing_station` (ODbL 1.0,
  key-free). Cache key `osm-network-routes:overpass:europe:{endpoint_alias}`,
  `RequestCap` 3, one `reserve_budget`/run (`daily_budget=50`), POST
  conditional-cache exception with content-hash skip, allowlisted tags only
  (no contacts/people/raw); catch-up retry after 1 h.
- `rf-emodnet-ha-cables-worker` with `WORKER_SOURCE=emodnet-ha-cables` — six
  EMODnet Human Activities WFS cable layers (CC BY 4.0, originator per
  layer; key-free). `RequestCap` 360, keys
  `emodnet_ha_cables:{layer}:page:{start_index}`, all six layers before one
  atomic commit; partial failure preserves prior rows/no prune/audit.
- `rf-worldbank-bandwidth-worker` (`WORKER_SOURCE=worldbank-bandwidth`) is
  retired by migration 0069: do not run/deploy it. Historical 2000–2008
  archive rows (CC BY 4.0, DataBank WDI Database Archives) are offline-only
  via `network-bandwidth-import --source WORLD_BANK_BANDWIDTH --format csv`;
  the current ITU series are imported through the separate
  `ITU_DATAHUB_BANDWIDTH` source (CC BY-NC-SA 3.0 IGO, `--format itu-csv`,
  no Coolify worker app).
- `rf-cloudflare-radar-worker` with `WORKER_SOURCE=cloudflare-radar` — three
  Cloudflare Radar endpoints (7d, CC BY-NC 4.0, non-commercial). **Requires
  the secret env `CLOUDFLARE_RADAR_API_TOKEN` set only in this Coolify app**
  (never in CI/repo/image/shared env/DB/`fetch_cache`/logs). Missing/blank
  token ⇒ zero HTTP/zero writes; `RequestCap` 9, keys
  `cloudflare_radar:{outages,quality_iqi,http_timeseries}`; token passed via
  shared bearer helper, never cached.
- `rf-network-history-snapshot-worker` with
  `WORKER_SOURCE=network-history-snapshot` — DB-only daily snapshot/diff/
  trend/watchlist worker (`source_key=NULL`, `needs_network=false`, no HTTP,
  no `fetch_cache`/`fetch_budget`, no `source_freshness`/`network_import_runs`
  writes; reports via `worker_heartbeats`/`worker_runs`); retention env
  `HISTORY_RETENTION_DAYS` default `730`; alerts `NETWORK_CHANGE` via existing
  dispatcher. Key-free.

**No apps for pending/approved+disabled/offline sources:** do **not** create
Coolify apps for `OPEN_FIBRE_DATA`, `RIPE_RIS`/`RIPESTAT`, `RPKI_RIPE`,
`CAIDA_*`, `BGP_TOOLS`, `IX_F_IXPDB`, `TELEGEOGRAPHY`/`INFRAPEDIA`/
`DATACENTER_MAP`/other restored research sources, `EU_EED_DC_REPORTING`,
`IODA`, `IXP_TRAFFIC_OPTIONAL`, `ISOC_PULSE`, `MLAB_NDT`/`OOKLA_OPEN`, or any
other `pending+disabled`/`approved+disabled` seed. They remain catalog-only
with zero data, workers, imports or dependencies until a future PR verifies
the licence/ToS/agreement, records `consent_reference`/`consent_date` where
`consent_required=true`, and adds an adapter/CLI. Do not deploy an app for
PCH directory/OONI/coverage/energy/facility/routing imports: those are offline
CLI only.

**One-off offline CLI Wave 7** (no HTTP/cache, no secrets in repo/CI, owner
`DATABASE_URL="$OWNER_DATABASE_URL"`; binaries not baked into
`worker-runtime` image — run from checkout with `(cd backend && cargo run -p worker-runtime
--bin <name> -- …)` or copy a release build to a one-off owner job):

```bash
network-route-import --source OSM --format json --file test-routes.json --dataset-name test --dry-run
network-route-import --source HELCOM_CABLES --format geojson --file helcom_cables.geojson --dataset-name helcom-holas3 --dry-run
network-bandwidth-import --source WORLD_BANK_BANDWIDTH --format csv --file worldbank_offline.csv --dry-run
network-bandwidth-import --source ITU_DATAHUB_BANDWIDTH --format itu-csv --file itu_datahub_codesid_242.csv --dry-run
network-performance-import --source MLAB_NDT --format csv --file mlab.csv --dataset-name mlab-ndt --dry-run
network-routing-import --source ROUTEVIEWS --format csv --file routeviews_observations.csv --edges-file routeviews_edges.csv --dataset-name routeviews-2026-12-18 --dry-run
network-ixp-traffic-import --source PCH_IXP_DIRECTORY --format directory-csv --file pch_directory.csv --dataset-name pch-test --dry-run
network-ooni-import --source OONI --format csv --file ooni_metrics.csv --dataset-name ooni-test --dry-run
network-coverage-import --source ARCEP_COVERAGE --format csv --file test-fr.csv --areas test-areas.geojson --dataset-name arcep-test --dry-run
network-facility-context-import --kind power-plant --source WRI_POWER_PLANTS --format csv --file test-power-plant.csv --dataset-name wri-gppd-2021 --dry-run
```

Run offline CLI only after the source is approved+enabled (dry-run may
validate existing pending/disabled inputs without writes). HELCOM/PCH/OONI/
coverage/facility imports use only synthetic fixtures in tests; never commit
real source data. After deployment confirm `/network` tabs (routes, landings,
connectivity, bandwidth, routing, outages, coverage, facilities/sources,
history, graph), `/admin/network` admin-only console, new MVT layers, `/about`
Wave 7 attributions/RODO, `/ready` schema 63, `source_freshness`, gating,
attribution and no `raw`/PII; UKE `stations`/`network_sites`, C11/C8a/C12a and
Wave 6 tables remain unchanged. Smoke:
`/api/infra/v1/network/routes?limit=5`, `/api/v1/analytics/network/backbone`,
`/api/v1/analytics/network/bandwidth`, `/api/v1/analytics/network/routing`,
`/api/v1/analytics/network/outages`, `/api/infra/v1/network/coverage/packs`,
`/api/infra/v1/network/graph/paths?...`, `/api/infra/v1/network/changes`,
`/api/v1/analytics/network/trends`, `/api/admin/network/overview` (admin);
disabled/pending sources return empty or `404`, and `as_of` returns `400`.

**HTTP cache/budget policy (T13–T16):** all HTTP workers/CLI use
`fetch-runtime`/`fetch_cache` with stable redacted per-request keys,
conditional GET/304/hash skip, one `reserve_budget` per run plus explicit hard
per-run `RequestCap` constants for multi-request `worker-runtime` sources
(or documented per-request budgets for `uke-ingestor`), per-request
`fetch_cache.next_allowed_at` backoff and transactional `record_request_error`
(`Error` preserves the source budget gate; `RateLimited` moves
`fetch_budget.next_allowed_at`). No body/secrets in `fetch_cache`, `expires_at`
unused, no new migration (reuse `0021_fetch_runtime.sql`). Explicit exceptions:
offline CLI, DB-only `bts-matcher`/`network-history-snapshot`, `repeaterbook`
manual blob, APRS TCP, SondeHub MQTT/WSS + presigned no-cache (redaction +
limiter), `watchdog-bot`; OSM Overpass POST has no headers but hash/key/budget;
UKE broadcast has per-run cap 2. New HTTP sources must pass
`scripts/tests/check-worker-cache-policy.sh --self-test` and the full scan in
CI and be documented in `worker-http-cache.md`.

**NOAA SWPC moved endpoint or schema change.** SWPC reorganizes product paths
from time to time (during C9 research, `solar-wind/plasma-7-day.json` returned
404). The pinned paths are the `PRODUCTS` table in
`backend/crates/worker-runtime/src/sources/noaa_swpc.rs`. Treat a 404 or an
unexpected JSON/text shape or unit as a failed product, not an empty feed: the
worker records the error in `space_weather_feed_state`, keeps the last good
observations/grid, and the API marks the card stale. Find the current path
under `https://services.swpc.noaa.gov/products/` or `/json/`, update the pinned
path and parser, add a static fixture or range test, deploy the worker image,
and confirm `last_success_at`/`as_of` recover for that product. For D-RAP,
re-check the 90×90 grid, row order (row 0 = 89°N), longitude −178..178 step 4,
the 0–100 MHz range, and the Poland bbox summary before deploying. Never relax
validation or insert empty rows to make a moved endpoint look healthy. If the
change also needs a migration, bump `EXPECTED_SCHEMA_VERSION`; `/ready` must
report schema 62 for this release.

**GIOŚ station count or AQI shape changed.** The worker reads the active station
list once per hourly cycle and one index request per station with bounded
concurrency. A failed station keeps its previous `env_current` row; a partial
sweep must not blank or delete stations. If the station count collapses, inspect
the upstream JSON-LD envelope/pagination and `error_code` bodies rather than
lowering validation. Overall `-1`/null indices and missing pollutant sub-indices
stay `MISSING`, never 0, and the worker must respect the GIOŚ courtesy limit
(no more than two requests per hour per resource; one station-index sweep per
hour). Do not add retry storms or a second sweep.

After migration `0043`, confirm `GET /api/v1/lorawan/gateways` returns an empty
page and `GET /api/v1/lorawan/gateways/{external_id}` returns `404`, and that
the LoRaWAN map toggle stays off. For GIOŚ, confirm the `GIOS` source row is
enabled/approved and, after the worker's first run:

- `SELECT count(*) FROM env_stations WHERE source_key = 'GIOS'` is about 288
  (the active station list changes; record the actual count).
- `env_current` has current `aqi` rows with recent `observed_at` and
  `quality = 'OK'`, plus `aqi_<pollutant>` sub-indices where the station
  publishes them; missing sub-indices stay `MISSING`, never zero.
- Authenticated `GET /api/v1/environment/air-quality/summary` returns a
  non-zero station count and the `GIOS` licence/attribution metadata; the
  stations list and the `air_quality` MVT layer return data for a Polish bbox.
- The `/open-data` **Jakość powietrza** tab and the default-off air-quality map
  layer render station AQI/category and sub-indices.
- `stations`, `station_channels`, and `network_sites` counts are unchanged from
  before the first run.

For UKE DAB+, confirm the `UKE_DAB` source row is enabled/approved and, after
the worker's first run:

- `SELECT count(*) FROM broadcast_sites WHERE source_key = 'UKE_DAB'` is about
  99 and `SELECT count(*) FROM broadcast_networks WHERE source_key =
  'UKE_DAB'` about 17 (record the actual monthly snapshot counts).
- `broadcast_multiplexes` contains the MUXR3 block layers, the seven local
  MUXRL layers, and the experimental layers; `broadcast_transmitters` marks
  current regular and experimental rows, and `broadcast_transmitter_history`
  grows only when a canonical `row_hash` changes.
- The first DAB run after the C11b shared-engine update may report about 105
  changed and append a one-time history backfill as the canonical `row_hash`
  becomes content-complete. This is a hash migration, not a source data change.
- `official_ensemble_id`, `official_network_id`, and
  `official_transport_stream_id` remain `NULL`; do not backfill them from
  labels or frequencies.
- `stations`, `station_channels`, `station_sources`, `station_history`, and
  `network_sites` counts are unchanged from before the first run.

UKE DAB+ uses only dane.gov.pl dataset 723 and needs no source API secret. Do
not add EmiMaps coverage polygons, RDS PI/PS, or an automated KRRiT fetch to
this release: EmiMaps and RDS have no acceptable reuse licence for this
deployment, and KRRiT remains manual-only pending written permission. Keep the
DAB+ worker pointed at dataset 723; DVB-T/T2 is a separate source and worker.

For UKE DVB-T/T2, confirm the `UKE_DVB` source row is enabled/approved and,
after the worker's first run:

- `SELECT count(*) FROM broadcast_networks WHERE source_key = 'UKE_DVB'` is 14
  stored and the DVB API summary lists 13 visible networks; the extra network
  is the stored-only 5G Broadcast experiment.
- `SELECT count(*) FROM broadcast_sites WHERE source_key = 'UKE_DVB'` is about
  632 stored (about 629 DVB-visible after the 5G exclusion) and `SELECT
  count(*) FROM broadcast_transmitters WHERE source_key = 'UKE_DVB' AND
  is_current` is about 650 stored (about 647 DVB-visible). Confirm the
  `GET /api/v1/broadcast/dvb/summary` counts are 13/93/629/647 and record the
  actual monthly snapshot counts.
- `broadcast_multiplexes` contains MUX1–4, MUX6, and MUX8 (MUX5/7 are absent
  from this snapshot), plus the local MUXL layers, `MUX Litwa`, and
  `DVB-T2 eksperyment`; MUX8 is VHF 7 MHz `DVB-T/T2`, not UHF 8 MHz;
  `MUX Litwa` is `scope='cross_border'`, `MUXL*` is local, and
  `DVB-T2 eksperyment` is experimental.
- `standard='5G_BROADCAST'`/`system='5G Broadcast'` rows exist in the database
  but are absent from the DVB API, MVT layer, list, and map.
- The DVB list, map popup, and attribution control show the exact CC BY 4.0
  attribution `Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy
  pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie
  radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.`
- The `UKE_DAB` counts, `broadcast_sites` DAB MVT layer, and the
  Radiofonia DAB+ list are unchanged by the C11b deploy.
- `official_ensemble_id`, `official_network_id`,
  `official_transport_stream_id`, and any ONID/NID/TSID/SID/LCN columns remain
  `NULL`; do not infer them from labels or frequencies.
- `stations`, `station_channels`, `station_sources`, `station_history`, and
  `network_sites` counts are unchanged from before the first run.

No API or frontend deploy is required for the source data; the UI ships with the
release, gated by the source row. IMGW weather/hydrology is not enabled: do not
deploy an IMGW app, and treat it as deferred pending its CC BY-NC-ND legal
review. For NOAA SWPC, confirm after the worker's first run:

- `space_weather_feed_state` fills for the enabled products with fresh
  `last_success_at` values.
- An authenticated `GET /api/v1/propagation/summary` returns current cards with
  `as_of` and `stale` fields populated.
- `GET /api/v1/propagation/drap?lat=52&lon=21` returns the nearest HAF cell plus
  the Poland bbox `max`/`mean`, and
  `GET /api/v1/propagation/drap/grid?bbox=14,49,24,55&step=1` returns a
  non-empty collection of at most 2,000 features.
- The worker wrote only `space_weather_*`: compare `stations`,
  `station_channels`, and `network_sites` counts before and after the first
  run, and confirm they are unchanged.

### Phase C8a amateur-network runbook

Deploy migration `0043` and the API/frontend release first. Then create the
four amateur worker apps (`rf-pzk-repeaters-worker`,
`rf-brandmeister-talkgroups-worker`, `rf-allstar-nodes-worker`, and
`rf-m17-reflectors-worker`) with the shared `DATABASE_URL`/`S3_*` environment,
one replica, restart always, `ports_exposes=8080`, and no domain. They need no
source API secret. **Deploy PZK only while this deployment is private and
non-commercial**, with no public bulk export and no monetisation; if the
deployment becomes public or commercial, disable the `PZK` source and remove
its map layer until written permission is recorded. **Do not deploy a DVRef
app**: `DVREF` is seeded `enabled=false` and requires a licensed
`DVREF_CALLSIGN` plus a DVRef contact; never invent a callsign.

The PZK worker filters to the Poland bbox `48.9,14.0,55.0,24.3` and Polish
callsign prefixes (`SP`/`SQ`/`SR`/`SN`/`SO`/`HF`/`3Z`), decodes the `mode` and
`status` bitmasks, stores integer Hz with a signed `rx - tx`, falls back to a
locator, keeps a no-point row as `LOW`, scrubs `notes` emails from `raw`, and
honors `amateur_optouts`. The AllStar worker uses AllMon only, never
`gennodes.php`, and stores no IPs or coordinates. The BrandMeister worker
stores talkgroups only and never devices/hotspots. The M17 worker accepts a
snapshot only when `_metadata.license` is CC BY 4.0 and the attribution credits
DVRef.

After the first successful runs, confirm:

```sql
SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'; -- about 647
SELECT count(*) FROM amateur_nodes WHERE network_id = 'PZK'
  AND location IS NOT NULL; -- about 646 (608 HIGH + 38 MEDIUM)
SELECT count(*) FROM amateur_nodes WHERE network_id = 'ALLSTAR'; -- about 66
SELECT count(*) FROM amateur_talkgroups WHERE network_id = 'BRANDMEISTER'; -- about 1851
SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'; -- about 234
SELECT count(*) FROM amateur_reflectors WHERE network_id = 'M17'
  AND country_code = 'PL'; -- about 3
```

- The one PZK row without a point stays in the API (`LOW`) and absent from the
  `amateur_nodes` MVT layer; do not drop it or fabricate coordinates.
- Authenticated `GET /api/v1/amateur/summary` defaults to Poland and reports
  the four enabled networks and per-mode counts; `country=all` includes the
  global catalogue. `GET /api/v1/amateur/nodes?country=all` and the PZK node
  detail route return provenance but never `raw`.
- The `amateur_nodes` MVT layer returns PZK points for a Polish bbox, rejects
  `as_of`, and stays off by default in the map. The `/open-data` **Sieci
  amatorskie** tab renders `Talkgrupy` / `Węzły` / `Reflektory` with the exact
  attributions `Dane: przemienniki.net / PZK`, `Dane: BrandMeister`,
  `Dane: AllStarLink (CC BY-SA 4.0)`, and
  `M17 Project hostfiles (CC BY 4.0); data provided by DVRef`.
- `DVREF` remains `enabled=false`; `amateur_reflectors` has no DVRef rows, and
  no DVRef app or `Reflector data provided by DVRef` attribution appears.
- `stations`, `station_channels`, `station_sources`, `station_history`,
  `network_sites`, and every C11 `broadcast_*` count are unchanged from before
  the first run.

### Phase C12a maritime open-data runbook

Deploy migration `0043` and the API/frontend release first. Then create the four
maritime worker apps with the shared `DATABASE_URL`/`S3_*` environment, one
replica, restart always, `ports_exposes=8080`, and no domain:

| App | `WORKER_SOURCE` | Cadence | Scope |
| --- | --- | --- | --- |
| `rf-sipam-maritime-worker` | `sipam-maritime` | 30 days (1 h retry) | 14 SIPAM WFS layers into `external_maritime_features`; about 1,944 features in the 2026-12-06 probe. |
| `rf-emodnet-bathymetry-worker` | `emodnet-bathymetry` | 90 days (1 h retry) | `emodnet:contours` DTM 2024 into `external_bathymetry_contours`; about 27 contours. |
| `rf-emodnet-seabed-habitats-worker` | `emodnet-seabed-habitats` | 90 days (1 h retry) | EUSeaMap 2025 EUNIS 2019 into `external_seabed_habitats`; about 410 modelled polygons. |
| `rf-emodnet-human-activities-worker` | `emodnet-human-activities` | 7 days (1 h retry) | Four selected layers into `external_maritime_features`; 26+7+17+6 = 56 features. |

All four sources are key-free; no source API secret is required. **Do not create
`rf-efis-spectrum-worker` or `rf-gfw-fishing-worker`.** EFIS has no reuse
licence and GFW is CC BY-NC 4.0, so both sources stay
`enabled=false, license_status='pending'`, the `efis-spectrum`/`gfw-fishing`
catalog workers stay disabled, and no C12a API/MVT/UI row may appear for them.
They are listed only as pending notes.

After the first successful runs, confirm:

```sql
SELECT count(*) FROM external_maritime_features WHERE source = 'SIPAM'; -- about 1944
SELECT count(DISTINCT dataset) FROM external_maritime_features WHERE source = 'SIPAM'; -- 14
SELECT count(*) FROM external_bathymetry_contours; -- about 27
SELECT count(*) FROM external_seabed_habitats; -- about 410
SELECT count(*) FROM external_maritime_features WHERE source = 'EMODNET_HA'
  AND feature_type = 'WIND_FARM_POINT'; -- about 26
SELECT count(*) FROM external_maritime_features WHERE source = 'EMODNET_HA'
  AND feature_type = 'WIND_FARM_AREA'; -- about 7
SELECT count(*) FROM external_maritime_features WHERE source = 'EMODNET_HA'
  AND feature_type = 'PIPELINE'; -- about 17
SELECT count(*) FROM external_maritime_features WHERE source = 'EMODNET_HA'
  AND feature_type = 'PORT_POINT'; -- about 6
```

The SIPAM total may grow with the official register; the 2026-12-06 live probe
was 1,944 across 14 layers. Record the actual first-run counts rather than
forcing the numbers above.

- SIPAM rows store factual identifiers, names, codes, dates, status, dimensions,
  and geometry only. Confirm none of `description`, `comments`, `notes`, or
  `additional_description` appears in `attributes` or the API/MVT/UI:
  `SELECT count(*) FROM external_maritime_features WHERE attributes ?| array['description','comments','notes','additional_description'];`
  must be `0`.
- EMODnet Bathymetry is **not for navigation**. The stored attribution contains
  `Not for navigation.`, `GET /api/v1/maritime/bathymetry` returns
  `not_for_navigation=true` and the notice `EMODnet Bathymetry is not for
  navigation.`, and the Morze tab, map popup, and legend show **nie do
  nawigacji**.
- EMODnet Seabed Habitats is a modelled EUSeaMap product, not a survey. Confirm
  the `MEDIUM` confidence and the modelled note stay visible, and that only
  `emodnet_view:eusm2025_eunis2019_800` is requested (never the HELCOM layer).
- EMODnet Human Activities is supplementary. Its rows keep `source='EMODNET_HA'`
  and never merge into SIPAM. Before enabling any layer, read its GeoNetwork
  metadata and record the metadata URL: EMODnet's general CC BY 4.0 applies
  “unless indicated otherwise”, and a layer with a different originator licence
  must be disabled individually. Only factual attributes are stored; `notes`
  and place free text are absent.
- Authenticated `GET /api/v1/maritime/{zones,ports,features,bathymetry,habitats,human-activities}`
  return current data with `license`, `attribution`, `source_url`, `confidence`,
  and `fetched_at`; `as_of` returns `400`. A disabled or pending source returns
  no rows.
- The six MVT layers `maritime_zones`, `maritime_ports`, `maritime_features`,
  `bathymetry`, `seabed_habitats`, and `human_activities` return data for a
  Polish Baltic bbox while their sources are enabled/approved. The **Morze**
  map group is off by default. SIPAM and EMODNET_HA keep separate tile layers
  even where features overlap.
- The `/open-data` **Morze** tab renders **Strefy i porty**, **Bezpieczeństwo**,
  **Infrastruktura**, **Dno morskie**, and **Aktywność człowieka** with the exact
  SIPAM/EMODnet attributions and the EFIS/GFW pending note. Bathymetry shows
  **nie do nawigacji**; habitats show the modelled label.
- `stations`, `station_channels`, `station_sources`, `station_history`,
  `network_sites`, every C11 `broadcast_*`, and every C8a `amateur_*` count are
  unchanged from before the first run.

### Phase C13a RIPE Atlas probe runbook

Deploy migration `0043` and the API/frontend release first. If the deployment
uses the least-privilege database roles, rerun `scripts/bootstrap-db-roles.sh`
after the migration so `rf_api` receives DML on `infra_atlas_probe`; the
current production connection uses `rf_owner`, which already has access. Then
create one worker app, `rf-c13-atlas-worker`, with `WORKER_SOURCE=c13-atlas`,
the shared
`DATABASE_URL`/`S3_*` environment, one replica, restart always,
`ports_exposes=8080`, and no domain. It is key-free and needs no source API
secret. PeeringDB has its own Wave 6 worker (`rf-c13-peeringdb-worker`) after
migration `0062`; deploy it per the Wave 6 network layer runbook above, not as
part of C13a.

After the first successful run, confirm the snapshot:

```sql
SELECT count(*) FROM infra_atlas_probe; -- about 831
SELECT count(*) FROM infra_atlas_probe WHERE active; -- about 831
SELECT count(*) FROM infra_atlas_probe WHERE status_name = 'Connected'; -- about 285
SELECT count(*) FROM infra_atlas_probe WHERE status_name = 'Disconnected'; -- about 45
SELECT count(*) FROM infra_atlas_probe WHERE status_name = 'Abandoned'; -- about 398
SELECT count(*) FROM infra_atlas_probe
  WHERE status_name = 'Connected' AND is_anchor; -- about 14
SELECT count(*) FROM infra_atlas_probe WHERE description IS NOT NULL; -- must be 0
SELECT count(*) FROM infra_atlas_probe
  WHERE precision <> 'obfuscated'; -- must be 0
SELECT count(*) FROM infra_atlas_probe WHERE geom IS NULL; -- 0 in the 2026-12-06 probe; may be > 0
```

The 2026-12-06 live snapshot had 831 probes: 285 connected, 45 disconnected,
398 abandoned, 80 written off, and 23 never connected, with 14 connected
anchors. The directory can gain or lose probes; record the actual first-run
counts rather than forcing the numbers above. A probe with null geometry is a
valid row and must stay unmapped; never fabricate coordinates.

- `GET /api/infra/v1/sources` lists `RIPE_ATLAS` enabled/approved with
  `RIPE Atlas, RIPE NCC`, the `RIPE Atlas Service Terms v3.5` licence, and the
  terms URL. `PEERINGDB` is approved/enabled (`consent_required=false`) and its
  network rows are served by the Wave 6 `/api/infra/v1/network/*` routes and
  `/network`, not by C13a.
- The exact attribution `RIPE Atlas, RIPE NCC` and the research/non-commercial
  notice stay visible in the `/open-data` **Infrastruktura sieci** tab, map
  legend, and popup. Commercial use requires prior RIPE NCC permission; if the
  deployment becomes commercial, obtain it before keeping the source enabled.
- Probes only: C13a stores no measurements, measurement results, probe
  results, or PeeringDB IX/facility rows. The reserved `description` and address
  fields stay absent from the API and UI because the worker never stores them.
- `GET /api/infra/v1/probes` defaults to `status=connected&country=PL`, accepts
  `status`, `country`, `bbox`, `q`, `limit`, `offset`, and rejects `as_of` with
  `400`. A probe with null geometry returns null `lat`/`lon`/`geometry`/`bbox`.
- The MVT layer `atlas_probes` returns active PL probes with non-null geometry
  for a Polish bbox while `RIPE_ATLAS` is enabled/approved, rejects `category`
  and `source`, renders every status (connected/disconnected/abandoned), and
  carries `probe_id`, `status`, `asn_v4`, `is_anchor`, `country_code`,
  `first_connected`, `last_connected`, `total_uptime`, and `tags`.
- The map group **Infrastruktura sieci** / **RIPE Atlas probes** is off by
  default and hidden in historical mode. Its popup labels every point as an
  approximate/obfuscated location and links the public Atlas profile.
- `stations`, `station_channels`, `station_sources`, `station_history`,
  `network_sites`, every C11 `broadcast_*`, every C8a `amateur_*`, and every
  C12a maritime table count are unchanged from before the first run.

### Phase C14a OpenCelliD cell-site runbook

Deploy migration `0043` and the API/frontend release first. If the deployment
uses the least-privilege database roles, rerun `scripts/bootstrap-db-roles.sh`
after the migration so `rf_api` receives DML on `cell_sites`; the current
production connection uses `rf_owner`, which already has access. Create one
worker app, `rf-opencellid-worker`, with `WORKER_SOURCE=opencellid`, the shared
`DATABASE_URL`/`S3_*` environment, one replica, restart always,
`ports_exposes=8080`, and no domain. It also needs `OPENCELLID_API_KEY` in its
app environment; do not create it again in a committed file, CI, a shared
environment, or the worker catalog. The token-gated URL must never
appear in logs, errors, `fetch_cache.request_key` (the worker uses the redacted
key `opencellid:mcc:260`), or `raw`.

After the first successful run, record the live snapshot rather than forcing a
number:

```sql
SELECT count(*) FROM cell_sites; -- actual first-run count; record it
SELECT count(*) FROM cell_sites WHERE active; -- about the same after a good run
SELECT radio, count(*) FROM cell_sites
  WHERE active GROUP BY radio ORDER BY radio;
SELECT count(*) FROM cell_sites WHERE location IS NULL; -- valid; detail-only
SELECT count(*) FROM cell_sites WHERE mcc <> 260; -- must be 0
SELECT count(*) FROM cell_sites
  WHERE license <> 'CC BY-SA 4.0'; -- must be 0
SELECT count(*) FROM source_catalog
  WHERE key = 'OPENCELLID' AND enabled AND license_status = 'approved';
  -- must be 1
SELECT last_success_at, last_attempt_at, stale FROM source_freshness
  WHERE source_key = 'OPENCELLID';
SELECT request_key, etag, last_modified, status, fetched_at, next_allowed_at
  FROM fetch_cache WHERE source_key = 'OPENCELLID'; -- request_key is redacted
```

The export covers only 18 months: about 1.6M logical cells exist all-time, the
observed 2024 Poland export was about 96,348 rows, and the 2026 first run
records its own count. A run below 25,000 valid MCC-260 rows, or below half of
the current active count, is rejected and keeps the previous snapshot. Absent
cells are marked `active=false`, never deleted. A 304 skips writes but still
consumes one of the two daily budget reservations; 401/429 gate the next
attempt until the next day; the local two-download budget resets at UTC
midnight; 5xx is attempted up to three times (two retries). The worker may download
the file at most twice per day, with a one-hour retry gate between attempts.

- The exact attribution
  `Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.`
  and the **estimated position** caveat stay visible on `/bts` for the
  canonical layer and in the raw OpenCelliD map legend and popup. ShareAlike
  applies to the derived cell layer. The string is reproduced verbatim;
  operationally, an unusable coordinate becomes `location=NULL` (never moved or
  invented), and the dedupe key is `radio:mcc:mnc:lac:cid[:unit]`, so PSC/PCI
  participates when present; the export's `-1` unit sentinel is treated as
  absent, not malformed.
- `GET /api/v1/cell-sites` requires `bbox`, accepts `radio`, `mcc`, `mnc`,
  `limit` (max 5,000), and `offset`, and rejects `as_of` with `400`. A disabled
  or pending source returns an empty page. Rows without a coordinate are
  returned only by `GET /api/v1/cell-sites/{id}`, with null
  `lat`/`lon`/`geometry`/`bbox`; they are never mapped or derived.
- The MVT layer `cell_sites` is default off, source-gated on `OPENCELLID`
  enabled/approved, and deliberately returns an empty tile below zoom 10. At
  zoom 10+ it is capped at 5,000 features and carries `cell_id`, `external_id`,
  `radio`, `mcc`, `mnc`, `lac`, `range_m`, and `samples`; it rejects `as_of`,
  `category`, and `source` with `400`, never selects `raw`, and omits null
  optional fields.
- The raw **Stacje bazowe (OpenCelliD)** map layer is default off and renders
  above zoom 10 with the estimated-position caveat and the exact CC BY-SA 4.0
  attribution. `/bts` is the single cellular-site list for the canonical layer;
  `/open-data` links to it instead of rendering a second OpenCelliD tab.
- `stations`, `station_channels`, `station_sources`, `station_history`,
  `network_sites`, every C11 `broadcast_*`, every C8a `amateur_*`, every C12a
  maritime table, and `infra_atlas_probe` count are unchanged from before the
  first run.

### Phase C14b derived BTS matcher runbook

Deploy migration `0043` first, then the API/frontend release: the BTS page,
map layer, and popover all need the frontend, so the runbook verification
below cannot pass with an API-only deploy. Rerun
`scripts/bootstrap-db-roles.sh` after the migration so `rf_bts_matcher` is
converged with `LOGIN` and its exact grant matrix. The matcher is an image-only
application using the shared `worker-runtime` image:

| Setting | Value |
| --- | --- |
| App | `rf-bts-matcher` |
| Image | `ghcr.io/kubaeror/rf-platform/worker-runtime` |
| `WORKER_SOURCE` | `bts-matcher` |
| `DATABASE_URL` | `postgres://rf_bts_matcher:<password>@<postgis-service>:5432/rf_platform` |
| S3 environment | Same five `S3_*` variables as every other `worker-runtime` app |
| Secrets | None: no `OPENCELLID_API_KEY`, no API token, no network key |
| Replicas / port / domain | One replica, `restart always`, `ports_exposes=8080`, no domain |

The worker is DB-only (`fetch_mode='DATABASE'`, `needs_network=false`,
`needs_secrets=false`). It reads `network_sites`, `cell_sites`, `operators`,
the catalogs, the active admin `bts_operator_mnc_aliases` map, and the active
`bts_match_overrides` review decisions, and writes only
`bts_sites`/`bts_site_members`/`bts_site_aliases` plus its own
`worker_heartbeats`, `worker_runs`, and `source_freshness`. It must never write
a raw `network_sites` or `cell_sites` row or the operator alias map; the role
has no DML privilege there. An active alias wins over the built-in verified MNC
constants on the same run; an inactive/deleted alias falls back to them.
It runs on the catalog `3600s` schedule, and its run rebuilds the current-only
derived layer in one transaction. The matcher is idempotent: every run rebuilds
the whole derived snapshot, so repeated runs and a rerun after a failed run are
safe. OpenCelliD and GSM may ingest before the first matcher pass; after that
the hourly matcher cadence is independent of both source schedules and does not
need to be chained to an individual ingest job.

After the first successful run, record the live snapshot:

```sql
SELECT count(*) FROM bts_sites;
SELECT match_state, count(*) FROM bts_sites GROUP BY match_state ORDER BY match_state;
SELECT count(*) FROM bts_site_members;
SELECT last_success_at, last_attempt_at, stale FROM source_freshness
  WHERE source_key = 'BTS_MATCH'; -- must be recent; stale=false
SELECT key, category, license, enabled, license_status FROM source_catalog
  WHERE key = 'BTS_MATCH'; -- DERIVED, CC BY-SA 4.0, enabled, approved
SELECT worker, source_key, fetch_mode, enabled FROM worker_catalog
  WHERE worker = 'bts-matcher'; -- BTS_MATCH, DATABASE, true
SELECT count(*) FROM bts_sites WHERE site_key !~ '^(uke:[0-9a-f]{16}|cell:[0-9]+)$';
  -- must be 0: site_key stays a single URL-safe path segment
```

`bts_sites` stores no licence/attribution. The API derives the visible UKE
CC BY 4.0 and OpenCelliD CC BY-SA 4.0 entries from the members; keep the exact
OpenCelliD attribution and the estimated-position caveat visible wherever the
derived layer is served. A site with no usable point is detail-only, never
mapped. The raw `network_sites`/`cell_sites` counts must be unchanged by a
matcher run.

Verify the release after the first matcher run:

- authenticated `GET /api/v1/bts?bbox=14.1,49.0,24.2,54.9&limit=5` returns
  `source_enabled=true`, grouped UKE sites, and matched OpenCelliD cells;
- `/bts` lists, filters, searches, and opens the same sites; a detail shows the
  UKE and/or OpenCelliD provenance sections with the exact licence/attribution;
- the default-off `bts_sites` MVT returns current, gated points for a Poland
  tile and carries no licence property; licence and attribution come from the
  detail response and the UI legend; OpenCelliD members/cells are dropped while
  `OPENCELLID` is gated (matched sites degrade to `UKE_ONLY`, OpenCelliD-only
  sites disappear), while the default-off `bts_clusters` MVT and
  `/api/v1/analytics/bts` are gated on `BTS_MATCH` enabled/approved and also
  drop OpenCelliD members/cells while `OPENCELLID` is gated (UKE-only clusters
  and a `gated: false` UKE snapshot remain; they are empty/`gated: true` only
  when `BTS_MATCH` is gated or no visible site/data remains);
- the raw `network_sites` BTS subtotal and active `cell_sites` count are the
  same before and after the matcher run;
- `/admin/bts` shows the read-only BTS overview (the `BTS_MATCH` source and
  its licence status, the `bts-matcher` worker and its recent runs, the
  derived-layer counts, and the active admin overrides/aliases) and links to
  the operator-alias and review-queue pages below.
- `/admin/bts/operator-aliases` lists, creates, edits, deactivates, and deletes
  MNC overrides; `unknown` is rejected, and the next matcher run applies an
  active override or falls back to the built-in map after a deactivation.
- `/admin/bts/review-queue` lists visible AMBIGUOUS cells with compatible UKE
  candidates, records a reasoned `MATCH`/`LEAVE_CELL_ONLY` decision, and
  revokes active overrides; the next matcher run applies a `MATCH` as
  `match_method='manual_override'` and keeps a `LEAVE_CELL_ONLY` cell
  OpenCelliD-only.

To roll back, disable `BTS_MATCH` and stop this app; `/api/v1/bts` then returns
an empty list and the BTS map layer disappears. Revert the API/frontend images
and the `/bts` route first, then drop only
`bts_match_overrides`/`bts_operator_mnc_aliases`/`bts_site_aliases`/`bts_site_members`/`bts_sites`;
never drop or modify `network_sites`, `cell_sites`, their rows, or the
`source_catalog` rows for UKE/OPENCELLID. Remove `rf-bts-matcher` only after
`BTS_MATCH` is disabled and the BTS route is gone.

### Phase C14c BTS quality + watchdogs runbook

This phase ships the read-only BTS quality dashboard (D15) and the four BTS
watchdog event types (D07). It adds **no Coolify application, worker, image, or
secret**: it reuses `rf-api`, `rf-frontend`, `rf-watchdog`, and the existing
`rf-bts-matcher` `worker-runtime` app. Do not create a second BTS app, do not
start the ingestor, and do not change the UKE/OpenCelliD ingest cadence.

Deploy in this order: migration `0062` → `scripts/bootstrap-db-roles.sh` →
`scripts/check-db-roles.sh` → API (`/ready` schema 62) → frontend → watchdog →
`rf-bts-matcher` (update the existing worker-fleet app only).

### Ops 2: maintenance mode, read-only mode and feature flags (migration 0058)

Migration `0058_feature_flags.sql` adds the API-owned `feature_flags` table
(`key varchar(64) PRIMARY KEY` checked by `^[a-z][a-z0-9_]{1,63}$`, `enabled
boolean NOT NULL DEFAULT false`, `description text NOT NULL DEFAULT ''`,
`updated_by uuid REFERENCES users(id) ON DELETE SET NULL`, `updated_at
timestamptz NOT NULL DEFAULT now()` with the shared `set_updated_at()` trigger)
and seeds three default-off flags with Polish descriptions:
`maintenance_mode`, `read_only_mode`, and `experimental_map_layers`. `rf_api`
gets `SELECT/INSERT/UPDATE/DELETE` (admin flags API, protected middleware,
public config); `rf_backup` gets `SELECT`; `rf_watchdog`, `rf_ingestor`,
`rf_live`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are explicitly denied. Run
`scripts/bootstrap-db-roles.sh` after the migration and verify with
`scripts/check-db-roles.sh`. Deploy the migration before the API so `/ready`
reports schema 62.

No new application, worker, image, secret, or environment variable is needed:
the feature uses `rf-api` and `rf-frontend`. Each API replica caches flags in
memory for 5 s; `PATCH /api/v1/admin/flags/{key}` invalidates the replica that
served the request immediately, and other replicas converge within 5 s. Flag
load failures fail open to all-disabled defaults (logged, public config stays
200) so a database blip never locks users out or hides the login/maintenance
screen.

`GET /api/v1/config` is public (outside auth/CSRF) and returns
`{ maintenance_mode, read_only_mode, features: { experimental_map_layers },
version }` with no sensitive fields. Admin endpoints are `GET
/api/v1/admin/flags` and `PATCH /api/v1/admin/flags/{key}` with
`{"enabled": bool}`; mutations are recorded in `admin_audit_log` by the Wave 4
middleware. Unknown keys return `404 feature_flag_not_found`. The protected
middleware runs after `require_auth` and `require_csrf`; admins bypass both
modes. For regular users, `maintenance_mode` returns `503 maintenance_mode`
except `/api/v1/auth/me`, `/api/v1/auth/logout`, and
`/api/v1/auth/change-password`; `read_only_mode` returns `503 read_only_mode`
for unsafe methods (`POST`/`PATCH`/`PUT`/`DELETE`) outside `/api/v1/auth/*`
while reads and SSE stay available. Public `/api/v1/config`, `/health`,
`/ready`, `/metrics`, and `/api/v1/auth/login` are unaffected.

Operations UI and emergency procedure:

- Open `/admin/flags` (**Flagi systemu**, admin navigation **System**). Each
  flag shows its description, switch, last editor, and timestamp. Enabling
  `maintenance_mode` or `read_only_mode` requires confirmation
  („Użytkownicy stracą dostęp do…”); disabling has no confirmation. Every
  toggle is audited and linked to `/admin/audit`.
- **Maintenance mode:** non-admin users (including `/login` visitors without a
  session) see the Polish full-screen maintenance message with **Odśwież**;
  signed-in users also get **Wyloguj się**. Admin sessions keep full access and
  see the yellow **„Tryb konserwacji włączony”** banner linking to
  `/admin/flags`. Users can still call `/api/v1/auth/me`, logout, and change
  their password.
- **Read-only mode:** non-admin users see **„Tryb tylko do odczytu — zmiany są chwilowo wyłączone”** and their unsafe mutations return 503
  `read_only_mode` (forms map this code to Polish); admin mutations still work
  and admins see the banner with the flags link.
- **Experimental map layers:** `experimental_map_layers` (default false)
  hides the BTS clusters, BTS heatmap, and Maidenhead grid toggles in the map
  layer manager and prevents those layers from rendering; enable it on
  `/admin/flags` to expose them. The offline map pack is not implemented per
  the ToS gate in `docs/runbooks/offline-map-pack.md`.
- **Emergency SQL fallback:** if the UI or API is unavailable, run as the owner
  role (never as `rf_api` from a shell):
  `UPDATE feature_flags SET enabled = false WHERE key = 'maintenance_mode';`
  (and `read_only_mode` as needed), then wait up to 5 seconds per API replica
  for the cache TTL to expire (or restart the API replicas to apply
  immediately). Confirm with `curl -fsS https://<host>/api/v1/config` that the
  flag is false. `scripts/role-behavior-smoke.sh` proves `rf_backup`
  can only SELECT the flags; `scripts/check-db-roles.sh` enforces the matrix.

Migration `0057_backup_runs.sql` adds the append-only `backup_runs` status
history used by `/api/v1/admin/slo` and `/metrics`: `rf_backup` may `SELECT`
and `INSERT` only (never `UPDATE`/`DELETE`/`TRUNCATE`) plus `USAGE`/`SELECT`
on `backup_runs_id_seq`; `rf_api` may `SELECT` only; `rf_watchdog`,
`rf_ingestor`, `rf_live`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are denied
on the table and sequence. Run `scripts/bootstrap-db-roles.sh` after the
migration and verify with `scripts/check-db-roles.sh`. The backup scripts
append one terminal SUCCESS/FAILED row per run through
`deploy/backup/lib-status.sh` (fail-open, URL/password-redacted error ≤ 1000
chars); the SLO page shows “Backup PostGIS” / “Backup SeaweedFS” cards (24 h
RPO, stale after 26 h = `93600` s), ten recent runs, and “Brak zapisu backupu”
when a kind has no successful row. Deploy the migration before the API so
`/ready` reports schema 62.

Migration `0052_admin_audit_log.sql` adds the append-only `admin_audit_log`
table for state-changing admin API requests (actor, normalized action and
target, outcome, method/path-only JSON detail, source IP, timestamp). `rf_api`
gets `SELECT`/`INSERT` only (never `UPDATE`/`DELETE`/`TRUNCATE`), `rf_backup`
gets `SELECT`, and `rf_watchdog`, `rf_ingestor`, `rf_live`, `rf_maint`,
`rf_bts_matcher`, and PUBLIC are explicitly denied. Run
`scripts/bootstrap-db-roles.sh` after the migration to converge the grants;
the admin API exposes `GET /api/v1/admin/audit`. Retention is 365 days with
owner-only manual cleanup documented in the
[admin audit runbook](../docs/runbooks/admin-audit.md). Deploy the migration
before the API so `/ready` reports schema 62.

Migration `0053_api_request_log.sql` adds the retention-prunable
`api_request_log` table for operational API request metadata (`rf_api`
SELECT/INSERT/DELETE without UPDATE/TRUNCATE, `rf_backup` SELECT, explicit
denials for all other roles and PUBLIC on table and sequence, four read-path
indexes; no new roles). Request bodies, cookies, auth/CSRF headers, raw feed
tokens, and raw sensitive query values are never stored; routes are normalized
and sensitive query values redacted. Query key names are truncated to 100
characters before deduplication and pair rendering, the joined query is capped
at 1000 characters, and `query_keys` holds at most 30 sorted unique names. The
server writes batches of 100 rows or
500 ms over a bounded non-blocking queue and prunes entries older than
`API_REQUEST_LOG_RETENTION_DAYS` (default 30, clamp 1–365) every 6 hours in
batches of 10,000; `API_REQUEST_LOG_QUEUE_CAPACITY` defaults to 1024 (clamp
64–16384), and `API_REQUEST_LOG_ENABLED=false` disables the middleware, writer,
and pruner. Run `scripts/bootstrap-db-roles.sh` after the migration. Deploy the
migration before the API so `/ready` reports schema 62. See the
[API request log runbook](../docs/runbooks/api-request-log.md).

Migration `0055_satellite_pass_watch.sql` adds nullable
`watchdogs.satellite_norad_id` (foreign key to `satellites(norad_cat_id)` with
`ON DELETE RESTRICT`), `satellite_min_elevation_deg` (default 10, 0–90), and
`satellite_notify_before_min` (default 15, 0–180), widens
`watchdogs_target_chk` and adds `watchdogs_satellite_chk` requiring observer
`center_point`, adds the partial `watchdogs_satellite_idx`, extends
`alert_events_entity_chk` with `SATELLITE`, and grants `rf_watchdog` `SELECT`
on `satellites` for TLE pass predictions. Run `scripts/bootstrap-db-roles.sh`
after the migration and verify with `scripts/check-db-roles.sh`. The API adds
`GET /api/v1/satellites/{norad_id}/passes.ics` (RFC 5545, CRLF, 75-octet
folding, no-store) and the watchdog bot runs the pass reminder loop configured
by `PASS_REMINDER_INTERVAL_SECS`. Satellite watchdogs allow only
`SATELLITE_PASS` in `event_types` (auto-added when omitted/empty; any other
type returns `422 satellite_target_conflict`), and PATCH revalidates only the
target fields supplied in the payload. The effective reminder lead is
`max(satellite_notify_before_min minutes, PASS_REMINDER_INTERVAL_SECS seconds)`
so a configured 0-minute lead still alerts on the next scheduler run. Deploy
the migration before the API so `/ready` reports schema 62.

Migration `0054_notification_center.sql` adds the notification center
read/dismiss timestamps on `alert_events` (existing rows backfilled as read
from `sent_at`/`created_at`, new rows unread; partial unread and ordered list
indexes) and the API-owned `user_preferences` table with check constraints and
the shared `updated_at` trigger. `rf_api` gets `SELECT` plus column-level
`UPDATE (read_at, dismissed_at)` only on `alert_events` (never table-level
UPDATE/INSERT/DELETE or other columns), `rf_watchdog` keeps its existing DML
including INSERT, `rf_backup` gets `SELECT` on both tables, and `rf_api` gets
`SELECT/INSERT/UPDATE/DELETE` on `user_preferences`; every other service role
and PUBLIC is explicitly denied. Run `scripts/bootstrap-db-roles.sh` after the
migration and verify with `scripts/check-db-roles.sh`. Deploy the migration
before the API so `/ready` reports schema 62. The authenticated API exposes
`/api/v1/notifications`, `/api/v1/notifications/unread-count`,
`/api/v1/notifications/{id}/read`, `/api/v1/notifications/read-all`,
`/api/v1/notifications/{id}/dismiss`, and `/api/v1/me/preferences`; the SPA
shows the bell in the app/map shell topbars (`Powiadomienia: N (N
nieprzeczytanych)`) and the lazy `/notifications` page with notification
preferences. Preferences PATCH accepts explicit `null` only for
`default_map_query` (clear); non-nullable fields reject `null` with `422`
`invalid_toast_enabled`, `invalid_sound_enabled`, `invalid_frequency_unit`, or
`invalid_distance_unit`, and `{}` is a no-op.

Migration `0051_realtime_notify.sql` adds the SECURITY INVOKER
`notify_alert_event()` trigger function and AFTER INSERT / AFTER UPDATE OF
status triggers on `alert_events` for the realtime alert SSE stream. The
trigger publishes only the small public alert envelope on `rf_alert_events`
(no body, payload, dedupe key, or endpoint); PUBLIC EXECUTE is revoked and
only `rf_api` and `rf_watchdog` receive EXECUTE, with table grants and roles
unchanged. Run `scripts/bootstrap-db-roles.sh` after the migration to converge
the function grant. Migration `0059_alert_notify_bounds.sql` keeps that
SECURITY INVOKER trigger contract and bounds `entity_id`/`title` with
`left(..., 128)`/`left(..., 512)`, and adds the narrow `SECURITY DEFINER`
`queue_watchdog_test_alert(...)` used by `POST /api/v1/watchdogs/{id}/test`
to validate inputs and ownership and queue one pending `TEST` alert event
because `rf_api` has no direct `INSERT` on `alert_events`; it pins
`search_path = public, pg_temp`, PUBLIC and every other runtime role (including
`rf_watchdog`) are denied, and EXECUTE is granted only to `rf_api`. Migration
0059 also converges PUBLIC/runtime-role
EXECUTE grants on the extension `unaccent`/`similarity` functions to the
bootstrap matrix. Deploy the migration before the API so `/ready` reports
schema 62.

Migration `0050_webpush_subscriptions.sql` adds the API-owned
`push_subscriptions` table for browser WebPush registrations and delivery
statistics (`rf_api` DML, `rf_watchdog` SELECT/UPDATE/DELETE without INSERT,
`rf_backup` SELECT, all other roles and PUBLIC denied; no new roles or
sequences). Configure the same `WEBPUSH_VAPID_PUBLIC_KEY` /
`WEBPUSH_VAPID_PRIVATE_KEY` pair (and optional `WEBPUSH_SUBJECT`) on both
`rf-api` and `rf-watchdog`; the frontend must be served over HTTPS for the
browser Push API. Deploy the migration before the API so `/ready` reports
schema 62.

Migration `0049_watchdog_feed_tokens.sql` adds the API-owned
`watchdog_feed_tokens` table for rotating per-user Atom alert feed tokens
(`rf_api` DML, `rf_backup` SELECT, all other roles and PUBLIC denied; no new
roles or sequences). The raw `rfwf_` token is returned only once by
`POST /api/v1/watchdogs/feed-token`; only its SHA-256 hash is stored, and the
public Atom feed at `/api/v1/feeds/watchdogs/{token}.atom` is outside
auth/CSRF. Deploy the migration before the API so `/ready` reports schema 62.

Migration `0048_watchdog_schedule_digest.sql` adds paired nullable quiet-hour
minutes (`quiet_hours_start_min`/`quiet_hours_end_min`), fixed
`quiet_hours_timezone` (`Europe/Warsaw`), `digest_enabled`, `digest_hour`, and
`last_digest_at` to `watchdogs` with their check constraints. Grants on
`watchdogs` are unchanged (no new tables, sequences, or roles).

Migration `0047_watchdog_targets.sql` adds the nullable `watchdogs.station_id`
(foreign key to `stations(id)` with `ON DELETE SET NULL`) and
`watchdogs.bts_site_key` columns, widens `watchdogs_target_chk`, and adds their
partial indexes. Grants on `watchdogs` are unchanged (no new tables, sequences,
or roles).

Migration `0046_saved_views_favorites.sql` adds the API-owned personal
`saved_map_views` and `user_favorites` tables with their per-user indexes, the
saved-view `updated_at` trigger, and `rf_api` DML grants (no new roles or
sequences).

Migration `0045_expansion_time_analytics.sql` adds read-path indexes only
(`(snapshot_date, station_id)` on the state-history mirrors and
`(created_at DESC, id DESC)` / `(event_type, created_at DESC, id DESC)` on
`bts_site_events`) for the changes feed and station diff; it changes no grants.

Migration `0044_bts_site_events.sql` adds the append-only `bts_site_events`
history stream (`BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`, `BTS_EXPIRED`),
its `alert_scan_state` cursor seeded at `0`, the `BTS_SITE` value in
`alert_events_entity_chk`, and the matcher/watchdog/API grants. The table has
no foreign key to the rebuilt `bts_sites`/`bts_site_members` layer, so events
survive every rebuild. Retention is 30 days by `created_at`, and a row is
deleted only while `id <= alert_scan_state.last_id` for the `bts_site_events`
stream; a missing cursor deletes nothing. `summary` is sanitized JSONB and never
contains raw source payloads. The very first successful matcher snapshot is
baselined and writes zero events; only sites that change after that snapshot
produce an alert.

After the migration, rerun the role bootstrap and checker with
`OWNER_DATABASE_URL`: expected `database roles bootstrapped` and `database role
checks passed`. The matrix is `rf_bts_matcher` `SELECT/INSERT/DELETE` on
`bts_site_events` (never `UPDATE`), `USAGE` on its id sequence, and `SELECT` on
`alert_scan_state`; `rf_watchdog` and `rf_api` are SELECT-only; `rf_backup`
keeps the generic SELECT; `rf_ingestor`, `rf_live`, and `rf_maint` get nothing.

Verify the migration before deploying the API:

```sql
SELECT max(version) FROM _sqlx_migrations WHERE success; -- 59
SELECT count(*) FROM alert_scan_state WHERE stream = 'bts_site_events'; -- 1
SELECT last_id FROM alert_scan_state WHERE stream = 'bts_site_events'; -- 0 before the first run
```

The API must be released before the frontend: `/ready` returns `503` until
schema 62 is applied. Then check the dashboard and the API:

- `GET /api/v1/admin/bts/quality` (admin only) returns one current snapshot:
  `totals`, `ratios`, fixed `confidence` and `location_delta` buckets,
  `freshness`, and the newest ten `bts-matcher` runs. It is aggregates only;
  it never returns `cell_sites.raw`, raw UKE rows, tokens, or source URLs. An
  empty derived layer returns zeros and every bucket instead of `404`/`500`.
- `/admin/bts/quality` renders the Polish read-only dashboard (totals, ratios,
  confidence, location deltas, freshness, recent runs). It is admin-only and
  links from `/admin/bts` and the admin user menu.

The watchdog API now accepts **14 event types**: `STATION_NEW`,
`STATION_CHANGED`, `STATION_EXPIRED`, `CHANNEL_NEW`, `CHANNEL_CHANGED`,
`CHANNEL_EXPIRED`, `REPEATER_NEW`, `REPEATER_CHANGED`, `REPEATER_STATUS`,
`BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`, `BTS_EXPIRED`, and
`SATELLITE_PASS`. `TEST` remains a trigger-only type and is not selectable. `/watchdogs` groups the four BTS
types under **BTS (warstwa pochodna)**. The watchdog scans `bts_site_events` as
a fourth history stream with its own cursor and builds `BTS_SITE` alerts whose
deep link is `/bts?site=<site_key>` (for example
`https://<host>/bts?site=uke%3A0123456789abcdef`). Both the matcher and the
watchdog guard on `to_regclass`, so an early start before the migration is
harmless and the stream is skipped until the table exists.

**BTS alerts are area-only.** A derived BTS site has no TERYT code and no
channel frequency, so a watchdog with only a TERYT or frequency filter never
matches a BTS event. Use an area filter; a nationwide BTS watchdog needs a very
large radius until a future no-area mode exists. The watchdog dialog states
this in its BTS hint.

After the first matcher run on the new image, verify:

```sql
SELECT count(*) FROM bts_sites;
SELECT match_state, count(*) FROM bts_sites GROUP BY match_state ORDER BY match_state;
SELECT count(*) FROM bts_site_events;
SELECT id, event_type, site_key, created_at FROM bts_site_events ORDER BY id DESC LIMIT 5;
SELECT event_type, entity_type, entity_id, status FROM alert_events
 WHERE entity_type = 'BTS_SITE' ORDER BY created_at DESC LIMIT 5;
```

On a populated production layer the first post-migration run should emit
**zero** events when the snapshot is unchanged. To prove one event and one
delivered alert, use staging (or a production admin-approved temporary
`LEAVE_CELL_ONLY` override on one `AMBIGUOUS` cell, then revoke it): the next
matcher run writes at least one BTS event (typically `BTS_MATCH_CHANGED`; a
cluster-key change may also produce `BTS_EXPIRED`/`BTS_NEW`), the watchdog
queues at least one `BTS_SITE` alert, and the deep link opens
`/bts?site=<site_key>`. Never insert synthetic event rows in production.

To roll back, revert the API/frontend/watchdog/`rf-bts-matcher` images to the
previous SHA. Do **not** drop `bts_site_events` or the `alert_scan_state` row:
the old binaries ignore both, and keeping them preserves event history. A full
schema rollback is not required for a code rollback. If BTS alerts must stop
immediately while the new watchdog is still running, deactivate the BTS event
types on the affected watchdogs or stop `rf-watchdog`. If you roll back only
the watchdog and leave the new matcher running, retention stops advancing past
the frozen cursor and the table grows; either roll back the matcher too or
accept the growth until the watchdog is restored.

### Phase C4b satellite-position runbook

The position layer needs no migration and no new worker: it reads the
`satellites` rows produced by `rf-celestrak-worker`. Deploy the API/frontend
release, then confirm:

- `GET /api/v1/map/tiles/satellite_positions/4/8/5.mvt` is authenticated,
  returns `application/vnd.mapbox-vector-tile`, is empty below zoom 4, and
  rejects `as_of`, `category`, and `source` with `400`.
- The tile carries only `norad_cat_id`, `name`, `altitude_km`,
  `velocity_km_s`, and `tle_age_hours`; TLE lines and raw catalog payloads are
  never returned.
- The tile is source-gated on `CELESTRAK` enabled/approved and skips TLEs older
  than 30 days. Positions are cached for 10 seconds and recomputed on the next
  tile request; the frontend refreshes the source every 10 seconds only while
  the **Pozycje satelitów (SGP4)** layer is on.
- The layer is default off, visible from zoom 4, and its popup carries
  `CelesTrak / Dr. T.S. Kelso` plus the prediction caveat. Positions are not
  exact ephemerides; do not use them for pointing, collision, or safety work.

`rf-migrate` uses the dedicated `migrate` image, derived in CI from the tested
`api` image. The per-resource sections below keep the ports, healthchecks,
environment variables, volumes, and start commands that must survive the
conversion.

The deploy script enforces this source type before the first PATCH: it GETs
every application and fails if it still has a Git repository/build pack instead
of a Docker-image source. The manual checklist remains defense in depth.

### GHCR registry credentials

GHCR packages are private by default. Create a GitHub token with
`read:packages` for the `kubaeror` owner (a fine-grained token limited to
`rf-platform`, or a classic token with `read:packages`), and store it in
Coolify's **Registry** settings for `ghcr.io`; do not put it in an application
environment. The CI `GITHUB_TOKEN` cannot be reused because it expires with the
workflow run. Test the pull from the Coolify host with `docker login ghcr.io`
and `docker pull ghcr.io/kubaeror/rf-platform/api:sha-<commit>` before the first
image deploy.

### GitHub Environment secrets and variables

Both deploy jobs use a GitHub Environment, so values can be scoped without
hardcoding UUIDs in the workflow. Create `staging` and `production` under
**Settings > Environments**, then add the gates as repository variables under
**Settings > Secrets and variables > Actions > Variables**:

| Repository variable | Purpose |
| --- | --- |
| `COOLIFY_BASE_URL` | Staging Coolify origin. When empty, `deploy-staging` is skipped. |
| `COOLIFY_PROD_BASE_URL` | Production Coolify origin. When empty, `deploy-production` is skipped. |

The `staging` environment supplies:

| Name | Kind | Purpose |
| --- | --- | --- |
| `COOLIFY_API_TOKEN` | secret | Staging API token with deploy/update permission. |
| `COOLIFY_APP_MIGRATE_UUID` | variable | `rf-migrate` application UUID. |
| `COOLIFY_APP_API_UUID` | variable | `rf-api` application UUID. |
| `COOLIFY_APP_FRONTEND_UUID` | variable | `rf-frontend` application UUID. |
| `COOLIFY_APP_LIVE_WORKERS_UUID` | variable | `rf-live-workers` application UUID. |
| `COOLIFY_APP_WATCHDOG_UUID` | variable | `rf-watchdog` application UUID. |
| `COOLIFY_APP_INGESTOR_UUID` | optional variable | `rf-ingestor`; patch-only, never deployed. |
| `COOLIFY_APP_BACKUP_UUID` | optional variable | `rf-backup`; patch-only, never deployed. |
| `API_PUBLIC_URL` | variable | Origin checked at `/ready`; must be reachable from GitHub Actions. |
| `FRONTEND_PUBLIC_URL` | variable | Public frontend origin checked at `/`. |

The `production` environment supplies the same inputs under deliberately
different names, so a missing production value fails closed instead of falling
back to a staging value:

| Name | Kind | Purpose |
| --- | --- | --- |
| `COOLIFY_PROD_API_TOKEN` | secret | Production API token; never reuse the staging token. |
| `COOLIFY_PROD_APP_MIGRATE_UUID` | variable | Production `rf-migrate` UUID. |
| `COOLIFY_PROD_APP_API_UUID` | variable | Production `rf-api` UUID. |
| `COOLIFY_PROD_APP_FRONTEND_UUID` | variable | Production `rf-frontend` UUID. |
| `COOLIFY_PROD_APP_LIVE_WORKERS_UUID` | variable | Production `rf-live-workers` UUID. |
| `COOLIFY_PROD_APP_WATCHDOG_UUID` | variable | Production `rf-watchdog` UUID. |
| `COOLIFY_PROD_APP_INGESTOR_UUID` | optional variable | Production `rf-ingestor`; patch-only. |
| `COOLIFY_PROD_APP_BACKUP_UUID` | optional variable | Production `rf-backup`; patch-only. |
| `COOLIFY_PROD_API_PUBLIC_URL` | variable | Production API or frontend origin checked at `/ready`. |
| `COOLIFY_PROD_FRONTEND_PUBLIC_URL` | variable | Production frontend origin checked at `/`. |

`COOLIFY_BASE_URL` and `COOLIFY_PROD_BASE_URL` are also the values passed to the
script. The API health check needs an origin reachable from the GitHub runner.
If the API has no public domain, set `API_PUBLIC_URL` (or
`COOLIFY_PROD_API_PUBLIC_URL`) to the frontend origin, which proxies `/ready`.
On the first API-only deploy, use the temporary API domain from
[Domains](#domains); when that domain is removed, switch the variable to the
frontend origin. Use a Coolify token limited to the deploy/update ability for
the relevant team/project, not a team-admin or root token. Rotate it after
exposure.

Configure **required reviewers** on the `production` environment. That approval
is the production gate; the workflow does not contain an approval step. Do not
add repository-level `COOLIFY_PROD_*` values that point at staging.

### Deploy order and health checks

`scripts/coolify-deploy.sh` is the only deploy path. The staging job runs after
`images` succeeds on `Master`; the production job runs after `promote` succeeds
on a `v*` tag and the production environment is approved. Both download the
`image-digest-*` artifacts, log in to GHCR for digest verification, and pass the
environment values above to the script. The deploy jobs use separate
`concurrency` groups with `cancel-in-progress: false`, so overlapping runs
cannot PATCH the same Coolify applications at the same time. The script needs
only `bash`, `curl`, `jq`, and `docker buildx`; the `ubuntu-24.04` deploy jobs
provide them and install no extra packages.

The script verifies every recorded digest with
`docker buildx imagetools inspect` before the first PATCH. A missing artifact,
missing buildx, or digest mismatch stops the deploy. `--skip-digest-verify`
exists for an explicitly documented manual check; the workflow never passes it.
The script then PATCHes only `docker_registry_image_name` and
`docker_registry_image_tag=sha-<commit>`; it sends no Git ref, source URL, or
build command. Run `./scripts/coolify-deploy.sh --dry-run` locally to print the
exact sequence without contacting Coolify or the registry. The dry run still
requires every required environment variable and the `image-digests/<image>.txt`
files; add `--skip-digest-verify` to omit the digest-file preflight. The same
flag skips registry verification in a real deploy and is intended only for a
documented manual digest check. `scripts/tests/test-coolify-deploy.sh` covers
the dry run and the fake-server failure paths in CI.

`scripts/coolify-worker-fleet.sh` updates the separate per-source worker apps
without changing the one-app-per-source rule. It discovers applications whose
Docker image ends with `/worker-runtime`, then PATCHes the immutable tag and
deploys them sequentially. Use `--status` for a table of current tags and
states, `--dry-run` to print the actions, and `--only name1,name2` for a
staged rollout. A failed deployment is reported after every selected worker
has been attempted; the process exits non-zero. It never merges workers into
one process and never uses Docker-in-Docker.

Order and gates (the script stops at the first failure):

| Step | App | Gate before the next step |
| --- | --- | --- |
| 0 | all apps | Each application is a Docker-image source; no PATCH happens until this passes. |
| 1 | `rf-migrate` | The deploy trigger returns a deployment UUID; that deployment reaches `finished`. |
| 2 | `rf-api` | Deployment reaches `finished`; `GET {API_PUBLIC_URL}/ready` returns 200. |
| 3 | `rf-frontend` | Deployment reaches `finished`; `GET {FRONTEND_PUBLIC_URL}/` returns 200. |
| 4 | `rf-live-workers` | Deployment reaches `finished`. |
| 5 | `rf-watchdog` | Deployment reaches `finished`. |

Every deploy trigger must return a deployment UUID. If Coolify returns no
UUID, the script fails immediately and does not continue; it never treats
application status alone as success. Each deployment is polled through
`GET /api/v1/deployments/{uuid}` for up to 15 minutes.

Before the first PATCH, the script reads each application and requires a
Docker-image source: a non-empty `docker_registry_image_name` with no
`git_repository`, or a `build_pack` of `dockerimage`/`docker_image`. A
Git-sourced application fails with a message pointing to
[Converting a Git application to a Docker image](#converting-a-git-application-to-a-docker-image),
so the manual checklist is defense in depth. The same API GET records the
current `docker_registry_image_tag` and `docker_registry_image_name` (when
present) for rollback.

The migration deployment reaching `finished` is not proof that the migration
ran or succeeded. The API `/ready` check is the schema gate: the API returns
`503` when the database schema is below its `EXPECTED_SCHEMA_VERSION`, and the
deploy stops before frontend, live-workers, and watchdog. A one-off app without
a healthcheck can report `exited:unhealthy` after a successful migration, so
the script never uses application status as the migration success signal.

If the API deployment or the `/ready` gate fails, the script PATCHes the
previous API tag from the source preflight, triggers an API deployment, logs
the rollback, and stops the deploy. If no previous tag was recorded, it logs
that a manual rollback is required and stops. This is a best-effort code
rollback; it cannot undo a forward migration.

After step 5, `rf-ingestor` and `rf-backup` image tags are patched when their
optional UUIDs are set, but those applications are not deployed. If an
optional UUID is set, its digest artifact must also exist; verification
happens before the first PATCH.

The script does not manage `worker-runtime` apps. Deploy migration, API, and
frontend first, then deploy each worker app manually. For C9a, deploy
`rf-noaa-swpc-worker` (`WORKER_SOURCE=noaa-swpc`) only after the API/frontend
release; it needs no source API key or other new secret. For C8a, deploy the
four amateur workers after the API/frontend release (PZK only while
private/non-commercial) and do not deploy a DVRef app. For C12a, deploy the
four SIPAM/EMODnet workers after the API/frontend release and do not create
EFIS or GFW apps.

### Digest verification and recording

The `images` and `promote` jobs record each digest in an
`image-digest-<image>` artifact. The deploy job verifies the recorded digest
against the registry before patching. Record the five required `sha256:` digests
(and the optional ingestor/backup digests when those UUIDs are set) and the
`sha-<commit>` tag in the release ticket. The default deploy verifies the four
required images it patches (`api`, `frontend`, `live-workers`, `watchdog`);
the `ingestor` and `backup` digests are verified only when their optional UUIDs
are set. The tag identifies the commit, but Docker tags are mutable; the digest
proves the bytes. A `v*` tag promotes the same SHA manifest without rebuilding;
`promote` records a digest only after it matches the successful `Master` build
artifact, so staging and production must run the same digest for a promoted
release. Inspect any image by hand with:

```bash
docker buildx imagetools inspect \
  ghcr.io/kubaeror/rf-platform/api:sha-<commit>
```

### Current staging application UUIDs (examples only)

These values are examples from the staging project while the conversion is
tested. They are not defaults and must never be copied to production.

| App | Staging UUID |
| --- | --- |
| `rf-migrate` | `hyiu8ygmeudxu9ahjrfzo22r` |
| `rf-api` | `vxjksfs9g17tjzkpogh2zjkc` |
| `rf-frontend` | `k1utec6ltdzikqez0lk1z6rl` |
| `rf-live-workers` | `h9cteqvcwfw5goekkxtu0asy` |
| `rf-watchdog` | `7vtnns2n4khxkmvk7bdm1xqo` |
| `rf-ingestor` | `bak1fsrvyukrbyvs1jzc1oxy` |
| `rf-backup` | `ykcjt3zchro11ganwp3nmpal` |

Production must use its own `COOLIFY_PROD_APP_*` variables. Never reuse a
staging UUID, token, database, bucket, or domain in production.

## Resource limits, log rotation, and disk alerts

Do not copy CPU/RAM limits from another deployment, a blog post, or this guide.
A memory ceiling below real peak is an OOM kill; a CPU ceiling below real peak
is latency and failed healthchecks. Set limits only after collecting **seven
days** of metrics from staging and production, including at least one monthly
`uke-ingestor run --all`, one PostGIS backup, one SeaweedFS archive, and one
normal traffic peak. Until then, leave the limit unset and rely on the host
memory and disk alerts below: an unlimited container is visible; a wrong limit
looks like an application bug.

The only numeric starting points in this section are the log-rotation floor
(10 MiB × 5 files per container) and the 80%/90% disk thresholds. CPU and RAM
ceilings deliberately have no numeric default: measure first.

### Measure first

Sample every container regularly and keep the peak, not just the average:

```bash
# Run from cron every 15 minutes for seven days; keep the CSV.
docker stats --no-stream --format \
  '{{.Name}},{{.CPUPerc}},{{.MemUsage}},{{.MemPerc}}' \
  >> /var/log/rf-resource-samples.csv

# Per-container cgroup peak in bytes (cgroup v2 path; use docker inspect to
# find the exact scope on older hosts). On cgroup v1 use
# memory.max_usage_in_bytes; if the peak file is absent, use the docker stats
# samples instead.
cat /sys/fs/cgroup/system.slice/docker-<container-id>.scope/memory.peak
cat /sys/fs/cgroup/system.slice/docker-<container-id>.scope/cpu.stat

# PostGIS needs its own view: the container limit must cover backends and
# maintenance memory, not only shared buffers.
psql "$DATABASE_URL" -c \
  'SELECT * FROM pg_stat_database WHERE datname = current_database();'
psql "$DATABASE_URL" -c \
  'SHOW shared_buffers; SHOW work_mem; SHOW maintenance_work_mem; SHOW max_connections;'
```

Coolify's resource graphs are acceptable instead of `docker stats` when they
cover the same seven-day window. Record the p95 and the maximum; the maximum is
what drives the memory limit.

Set the values as follows:

- **Memory:** `limit = ceil(peak RSS × 1.5)`, rounded up to the next 128 MiB.
  Never set a limit below the observed peak. Keep at least the same headroom
  for a monthly ingest and a restore/backup run.
- **CPU:** `limit = ceil(p95 CPU × 2)`, never below the CPU needed at peak. If
  p95 is very small and latency is healthy, prefer no CPU limit; CPU throttling
  is harder to diagnose than an unbounded batch job.
- **Swap:** set `--memory-swap` equal to `--memory` so the container cannot
  swap. Swapping a database or the API turns an OOM into minutes of latency
  and host-wide I/O. If swap is deliberately enabled, document the size and
  why; never set `--memory-swap` smaller than `--memory`.
- **Recheck after changes:** a new migration, a larger dataset, a new ingest
  limit, or a SeaweedFS volume growth invalidates the measurement. Re-measure
  and raise the limit before deploying the change.

Do not set a CPU or memory limit that is lower than the measured need to
"reserve capacity". Reserve capacity with host sizing and alerts, not by
starving a running service.

| Resource | What drives the peak | Sizing note |
| --- | --- | --- |
| API | Concurrent tile/scan requests, response buffers, connection pool | Measure under a tile/scan burst and during login traffic. Leave enough memory for the pool and in-flight responses; the API keeps no on-disk state and uses `/tmp` only for scratch. |
| Ingestor | ZIP/PDF decompression and `pdftotext` children | The `INGEST_MAX_*` limits bound inputs, not peak RSS. Measure the largest source and the parent-plus-child peak; a CPU limit only lengthens the batch, so keep the scheduled window large enough. |
| Live workers | Steady TLS/MQTT/WebSocket buffers and reconnect bursts | Measure a full 24 h, including a SondeHub reconnect. One replica only; no CPU limit may be preferable if reconnect latency matters. |
| Watchdog | Matcher query plans and Discord/Telegram delivery bursts | Measure a full 24 h and one alert backlog drain. It is small but must not be OOM-killed while holding `alert_scan_state` progress. |
| Frontend | Static Nginx workers and per-connection buffers | Measure an asset burst; the peak is small and mostly connection-count driven. Do not confuse the frontend limit with the API limit. |
| PostGIS | `shared_buffers`, `maintenance_work_mem`, `max_connections × work_mem`, autovacuum, index builds | Size the container above `shared_buffers + maintenance_work_mem + (max_connections × work_mem) + measured backend RSS + OS overhead`, then add headroom. Never set the container limit at or below `shared_buffers` alone. Do not CPU-throttle a migration window or an index build. |
| Redis | `used_memory_peak`; login-limiter and cache keys | Measure `INFO memory`. Redis is cache only, but do not enable eviction blindly: losing rate-limit keys weakens login throttling. Size above peak and keep persistence disabled. |
| SeaweedFS | Volume-server index memory and open volumes | Measure the volume server's RSS after a full volume scan. The real constraint is disk, not RAM; size the volume with growth headroom and alert on disk before it fills. |

Apply both the memory and CPU rules to every resource in the table; a row note
calls out only the exception (for example, no CPU limit when batch duration or
reconnect latency matters more than throttling).

Apply the limits in Coolify's resource configuration fields, or with the
equivalent Docker flags on a one-off/one-click service:

```bash
# Use the measured values, not these placeholders. --memory-swap equal to
# --memory disables swap for this container.
docker update \
  --memory "<measured-memory-limit>" \
  --memory-swap "<same-as-memory>" \
  --cpus "<measured-cpu-limit>" \
  <container>

docker inspect -f \
  'memory={{.HostConfig.Memory}} swap={{.HostConfig.MemorySwap}} nano_cpus={{.HostConfig.NanoCpus}}' \
  <container>
```

Coolify recreates containers on deploy, so a `docker update` on a Coolify
application is temporary. Set the values in the Coolify UI or in the
application's custom Docker options so they survive the next deploy. For
one-click services that do not expose resource fields, use the service's
compose/override or re-apply the `docker update` after every upgrade and
record that in the maintenance calendar.

### Log rotation

Docker's default `json-file` driver has **no size limit**. A chatty ingestor or
an API in a retry loop can fill the host disk. Configure rotation at the Docker
daemon so every new container inherits it. Merge these keys into the existing
`/etc/docker/daemon.json`; do not overwrite a file that already sets
`data-root`, DNS, storage options, or other log settings:

```json
{
  "log-driver": "json-file",
  "log-opts": {
    "max-size": "10m",
    "max-file": "5"
  }
}
```

```bash
# Merge, do not replace, the existing file. Keep a copy before editing.
[ -f /etc/docker/daemon.json ] && sudo cp /etc/docker/daemon.json /etc/docker/daemon.json.bak
sudoedit /etc/docker/daemon.json

# Restart Docker in a maintenance window. Without live-restore this stops
# every running container, including the Coolify-managed stack.
sudo systemctl restart docker
```

This is a conservative starting point: 5 × 10 MiB = 50 MiB per container,
about 400 MiB for the eight application/data resources, and short-lived backup
jobs add little. It is a floor, not a seven-day guarantee. If 50 MiB covers less
than the incident-response window (at least seven days of normal logs, including
the monthly ingest), raise `max-size`/`max-file`; do not disable rotation.
Existing containers keep their old logging configuration until they are
recreated by the next Coolify deploy.

If Coolify exposes per-application Docker options, the equivalent is:

```text
--log-opt max-size=10m --log-opt max-file=5
```

Verify the effective configuration and the on-disk files:

```bash
docker inspect -f '{{.HostConfig.LogConfig}}' <container>
ls -lh /var/lib/docker/containers/<container-id>/*-json.log
```

Coolify's log viewer reads the same Docker logs; it is not a separate archive.
If logs are shipped off-host, set a documented retention there as well. Do not
rely on `docker logs` retaining months of history.

### Disk alerts

Monitor the filesystem that holds `/var/lib/docker`, the PostGIS volume, and
the SeaweedFS data volume. Alert at **80% used** (warning) and **90%**
(critical), and also alert on inode exhaustion; a full disk stops PostgreSQL
writes, migrations, backups, and log delivery at the same time.

```bash
df -h / /var/lib/docker
df -i / /var/lib/docker
du -xsh /var/lib/docker/containers /var/lib/docker/volumes
docker system df -v
```

Use a monitor that is independent of the Coolify host (the same principle as
the watchdog dead-man switch): a host agent such as node_exporter/Netdata, an
Uptime Kuma push check that only pings while usage is below 80%, or an external
HTTP check backed by a small host script. A cron job that only writes a local
file cannot alert when the host is down.

At 80%, inspect log growth, old images, the backup staging directory, PostGIS
WAL/archives, and SeaweedFS volume growth. Prune unused images and rotated logs
only after confirming what they are; **never** delete the current backups, the
`rf-raw` volumes, or PostGIS data to make space. At 90%, page the on-call, stop
non-essential jobs (not the backup jobs), and add disk before the next ingest
or migration. Keep at least 20% free for PostgreSQL maintenance, index builds,
and SeaweedFS compaction.

## 1. PostGIS

- **Image:** `postgis/postgis:18-3.7@sha256:7ef5be7f9886f2e5d47862ab9beb1f69e773e72d0148efaf77354784ed532142`
- **Environment:**
  - `POSTGRES_USER` — owner and migration role, for example `rf_owner`. The
    official image creates this role as a cluster superuser, which the
    migrations need for `CREATE EXTENSION`. It is not a runtime application
    role; the services get their own roles below.
  - `POSTGRES_PASSWORD` — generated long random value; store it in Coolify only.
  - `POSTGRES_DB` — `rf_platform`.
- **Persistent volume:** mount at `/var/lib/postgresql`. PostgreSQL 18 keeps
  its cluster under this path; using an older `/var/lib/postgresql/data`
  mount would bypass the 18 layout.
- **Public port:** do not publish 5432. The API connects over the internal
  Coolify network.
- **Healthcheck:** `pg_isready -U "$POSTGRES_USER" -d "$POSTGRES_DB"`.
- **Backups:** add a scheduled backup to S3 (see [Backups](#backups)).

After the first start, confirm PostGIS is available:

```sql
SELECT postgis_full_version();
```

The migration job (see [Migrations](#migrations)) creates the extensions, so
an empty database is expected before the first deploy.

### Database roles

Do not let any runtime resource connect as the owner/superuser role. The
migration job creates the schema; immediately afterwards run
`scripts/bootstrap-db-roles.sh` as the owner to create and converge nine login
roles. The complete grant matrix is in
[`deploy/db/README.md`](db/README.md).

| Resource | Role |
| --- | --- |
| API | `rf_api` |
| Ingestor | `rf_ingestor` |
| Live workers | `rf_live` |
| Watchdog | `rf_watchdog` |
| Backup job | `rf_backup` |
| State-history backfill | `rf_maint` |
| Derived BTS matcher | `rf_bts_matcher` |
| Legacy worker-runtime apps | `rf_worker` |
| Wave 6/7 network workers | `rf_network_worker` |

Generate nine long random passwords and set them only in Coolify's secret store
as `RF_API_PASSWORD`, `RF_INGESTOR_PASSWORD`, `RF_LIVE_PASSWORD`,
`RF_WATCHDOG_PASSWORD`, `RF_BACKUP_PASSWORD`, `RF_MAINT_PASSWORD`,
`RF_BTS_MATCHER_PASSWORD`, `RF_WORKER_PASSWORD`, and
`RF_NETWORK_WORKER_PASSWORD`. The
one-off bootstrap job needs `OWNER_DATABASE_URL` plus those nine variables in
its own environment. Run it from a psql-capable one-off container (the
migration image contains `sqlx` but not `psql`) or from a Coolify terminal on
the PostGIS service. Both `psql` and `python3` are required: the pinned PostGIS
image has `psql` but no `python3`, so a bare PostGIS terminal is insufficient
unless `python3` is installed there. Use a host with `python3` (the scripts
fall back to a Docker `psql` client when the host has no `psql`) or install
`python3` in the one-off container:

```bash
# The repository checkout and env file are mounted or copied into the job.
export OWNER_DATABASE_URL='postgres://rf_owner:<password>@<postgis-service>:5432/rf_platform'
# RF_API_PASSWORD, RF_INGESTOR_PASSWORD, ... come from the job environment.
./scripts/bootstrap-db-roles.sh
./scripts/check-db-roles.sh
```

The script is idempotent and runs in one transaction. It creates roles with
`\gexec`, converges `NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION
NOBYPASSRLS` attributes, revokes role memberships (including owner
memberships), sets passwords through psql variables read from the environment,
and applies the least-privilege grants. Only `rf_ingestor` keeps `TEMP`;
`PUBLIC` loses it.

The four `*_state_history` triggers stay `SECURITY INVOKER` exactly as the
migrations define them. `rf_ingestor` receives direct `INSERT` on the four
derived history tables so the triggers can write; it has no
`SELECT`/`UPDATE`/`DELETE`/`TRUNCATE` there. `rf_backup`, `rf_live`, and
`rf_watchdog` cannot write those tables.

The owner URL belongs to the migration job, the one-off bootstrap, and
`check-db-roles.sh`. It must never be added to a runtime resource: Coolify
exposes runtime environment variables to the running container, so the
process could otherwise connect as the cluster superuser. `rf_api` has DML
access only, no `CREATE`, no `TRUNCATE`, and no superuser rights. It can read
`spatial_ref_sys` for PostGIS functions but cannot modify spatial reference
data or the migration history.

Re-run `bootstrap-db-roles.sh` after **every** migration job, because new
tables need grants. The explicit per-service grants do not apply to future
tables automatically.

Connection URLs may carry `sslmode`, `connect_timeout`, `application_name`,
`sslrootcert`, `sslcert`, and `sslkey`. The scripts map the TLS/timeout values
to `PGSSLMODE`/`PGCONNECT_TIMEOUT`/`PGSSLROOTCERT`/`PGSSLCERT`/`PGSSLKEY` so
`psql` and `pg_dump` keep those semantics without a password-bearing URL in
argv. Any other query option fails closed with
`unsupported connection URL option: <name>` rather than being silently dropped.

To verify the runtime role without deploying it, run `scripts/role-smoke.sh`
from a host that can reach PostGIS and Redis with `RF_API_DATABASE_URL`,
`REDIS_URL`, and `API_SERVER_BIN`. It uses a dynamic free loopback port by
default; set `ROLE_SMOKE_BIND` (for example `127.0.0.1:18080`) to pin one, in
which case a busy port fails the smoke. The smoke also exercises the
CSRF-protected write path (`rf_csrf` cookie / `x-csrf-token` header): create a
watchdog (`201`), queue its test alert (`202`, verified `TEST|TEST|PENDING` via
the `rf_api`-only `queue_watchdog_test_alert` helper), and delete the watchdog
(`204`). `scripts/role-behavior-smoke.sh` and `scripts/backfill-role-smoke.sh`
add the trigger-path, negative-write, `pg_dump`, and scratch-database backfill
checks.

## 2. Redis

- **Image:** `redis:8.12.2-alpine@sha256:7c001f908c1ff6b7cb87fabf75dce17abea4de0f4a4a1e26d94a43a7c2a4ddb2`
- **Purpose:** cache only. No station data, sessions of record, or queues that
  must survive a restart.
- **Persistence:** no volume is required.
- **Backups:** none. Redis is disposable; if it is lost, the API and workers
  repopulate caches on demand.
- **Public port:** do not publish 6379.
- **Healthcheck:** `redis-cli ping`.

## 3. SeaweedFS

- **Type:** Coolify one-click SeaweedFS service.
- **Persistent volume:** mount the data directory (for example `/data`) so raw
  snapshots survive redeploys.
- **S3 credentials:** create the access key(s) and secret(s) in the SeaweedFS
  configuration for `rf-raw`. The scheduled ingestor, the API manual-import
  store, and every `worker-runtime` process require the five `S3_*` variables;
  the worker apps share the API's manual-import bucket/credentials unless a
  dedicated worker credential is provisioned. Do not give these credentials to
  live workers, the watchdog, the migration job, or the backup jobs, and do not
  reuse the local development credentials.
- **Bucket:** create `rf-raw` after the service is running.
- **Internal endpoint:** `http://<seaweedfs-service>:8333` is the S3 API used
  by the ingestor for raw snapshots and by the API/worker-runtime for
  manual-import objects in `rf-raw`. The backup SeaweedFS job reads the mounted
  `SEAWEEDFS_DATA_DIR` locally and uploads the archive to the off-host
  `BACKUP_S3_*` bucket, so it does not use this endpoint. Do not expose the S3
  API publicly unless a specific source requires it.
- **Backups:** snapshot or copy the data volume (see [Backups](#backups)).

Archived raw files are immutable source snapshots. Losing them means
re-downloading from the original publisher, which may no longer be possible, so
treat the volume as durable data. **RODO exception to the raw-archive rule:**
Amateur source ZIPs contain personal data and are never archived; only
sanitized parsed records and provenance are stored for Amateur.

## 4. API

- **Type:** Docker image application (`rf-api`).
- **Image:** `ghcr.io/kubaeror/rf-platform/api:sha-<commit>` (CI-built; see
  [Converting a Git application to a Docker image](#converting-a-git-application-to-a-docker-image)).
- **CI Dockerfile:** `backend/Dockerfile`; Coolify does not build it.
- **Port:** `8080`
- **Healthcheck path:** `/ready`
- **Restart policy:** unless stopped.

`/health` is the liveness probe: it only proves the process is running and
never touches dependencies. `/ready` is the readiness probe: it checks that
PostgreSQL answers `SELECT 1`, that the database schema is at the migration
version the binary expects (`EXPECTED_SCHEMA_VERSION`, currently 69), and that
Redis answers `PING`, all within a 2 second timeout. `EXPECTED_SCHEMA_VERSION`
must be bumped in the same change that adds a migration under
`backend/migrations/`; if it is not bumped, `/ready` can report ready while the
database is missing the newest migration. Coolify should gate
traffic on `/ready`; a `503` means the API is up but must not receive requests.

### Prometheus metrics

`GET /metrics` is served by the API on port `8080` for internal Prometheus
scraping over the Coolify/Docker network; keep it off the public internet. It
requires `METRICS_BEARER_TOKEN` and header `Authorization: Bearer <token>`
(constant-time compare); a missing/wrong token returns `401`, while
`METRICS_ENABLED=false` or a missing/empty token returns `404` without failing
startup. A valid scrape returns `200` with `Content-Type:
text/plain; version=0.0.4; charset=utf-8` and `Cache-Control: no-store`;
non-GET methods (including `HEAD`) return `405` with `Allow: GET`. Store
the token as a Coolify secret and in a Prometheus `credentials_file` (mode
`0600`); never commit it. The endpoint is public-router (no session/CSRF) and
excluded from its own HTTP metrics; route labels are normalized and capped
(overflow → `other`). Database gauges refresh every 60 s and on demand with a
15 s cache; query errors are logged and never turn a scrape into `500`.
Database gauges include `rf_backup_last_success_timestamp_seconds{kind}` from
the latest `SUCCESS` row per kind in `backup_runs` (migration 0057); a kind
with no successful run emits `0` so the 26 h (`93600` s) stale-backup alert
also fires for a never-succeeded backup. If the series is absent entirely,
pair that alert with target-down rules and the external Healthchecks monitor.

Add the token rotation and scrape config to Prometheus using the
[metrics runbook](../docs/runbooks/metrics.md); example alert rules live in
`deploy/prometheus/alerts.yml`.

The CI build of `backend/Dockerfile` produces `api-server` in release mode,
installs the pinned `sqlx` binary, and copies migrations to `/app/migrations`.
The runtime image contains no Rust toolchain. It runs as the unprivileged `rf`
user (uid 10001); `/app` holds only the migrations, and the API keeps no on-disk
state, using `/tmp` (`TMPDIR=/tmp`) for any scratch files.

### Environment variables

| Key | Value |
| --- | --- |
| `DATABASE_URL` | `postgres://rf_api:<password>@<postgis-service>:5432/rf_platform` |
| `REDIS_URL` | `redis://<redis-service>:6379` |
| `S3_ENDPOINT` | `http://<seaweedfs-service>:8333` — manual-import store |
| `S3_REGION` | `us-east-1` |
| `S3_ACCESS_KEY` | SeaweedFS access key for `rf-raw`; required in production, never in CI |
| `S3_SECRET_KEY` | SeaweedFS secret for `rf-raw`; required in production, never in CI |
| `S3_BUCKET` | `rf-raw` |
| `API_BIND` | `0.0.0.0:8080` |
| `PUBLIC_BASE_URL` | Optional public origin (`https://<host>`) for absolute self and deep links in the Atom alert feed; leave unset to keep feed links relative. The watchdog uses its own validated `PUBLIC_BASE_URL` for alert deep links. |
| `WEBPUSH_VAPID_PUBLIC_KEY` | Base64url VAPID public key (at least 80 characters); the same pair must also be set on `rf-watchdog`. Empty locally; Coolify only. |
| `WEBPUSH_VAPID_PRIVATE_KEY` | Base64url VAPID private key; the same pair must also be set on `rf-watchdog`. Secret, Coolify only, redacted from logs and `Debug`; never commit a real value. |
| `WEBPUSH_SUBJECT` | Optional VAPID contact URI (`mailto:admin@<host>`); not a secret. |
| `RUST_LOG` | `info` (use `debug` only while diagnosing; API request spans redact the Atom feed token) |
| `RF_ENV` | `production` — **required** in production; when set, the API validates the guards below at startup. An explicitly empty `RF_ENV=` is rejected rather than treated as unset. |
| `COOKIE_SECURE` | `true` — required when `RF_ENV=production`; auth cookies must be `Secure` behind the HTTPS proxy |
| `SESSION_TTL_DAYS` | `30` (must be 1–365) |
| `LOGIN_MAX_ATTEMPTS` | `5` (must be 1–100) |
| `LOGIN_WINDOW_SECS` | `900` (must be 60–86400) |
| `API_REQUEST_LOG_ENABLED` | `true` — operational request log middleware, batch writer, and 6 h pruner; set `false` to disable all three |
| `API_REQUEST_LOG_RETENTION_DAYS` | `30` (clamped 1–365) |
| `API_REQUEST_LOG_QUEUE_CAPACITY` | `1024` (clamped 64–16384; full queue drops entries without blocking requests) |
| `METRICS_ENABLED` | `true` — enables `GET /metrics`, HTTP metrics middleware, and the 60 s gauge updater; set `false` to disable all three (`/metrics` returns `404`) |
| `METRICS_BEARER_TOKEN` | Long random bearer token required by `GET /metrics` (`Authorization: Bearer <token>`); empty/unset → `404`, wrong/missing header → `401`. Secret, Coolify only, redacted from logs/`Debug`; never commit a real value |
| `WEBSDR_ALLOW_PRIVATE` | `false` — required when `RF_ENV=production`; never enable in production |
| `APRS_ENABLED` | `false` until a licensed sponsor callsign and legal review are confirmed; see the live-workers resource below |

Set every secret in Coolify's environment UI. Never commit production values,
and never reuse the throwaway credentials from `.env.example`.

Feed-token log hygiene: the API's HTTP request tracing span and the frontend
Nginx access log both replace a public Atom feed URL with
`/api/v1/feeds/watchdogs/<redacted>.atom` (the Nginx `rf_main` format logs
`$rf_loggable_uri` and omits the raw request line and `Referer`). The frontend
feed location also disables Nginx error logging (`error_log /dev/null crit;`)
because Nginx error messages echo the request and upstream URL on proxy
failures, while the access log still records status and upstream status.
Coolify's Traefik proxy access logs and any log shipper or reverse proxy in
front of the frontend container are not masked by the template and can still
record the raw request path. Restrict access to those
logs, mask `/api/v1/feeds/watchdogs/` in any shared log pipeline, and rotate a
feed token if its URL appears in shared logs.

`OPENCELLID_API_KEY` is a worker-only runtime secret. It belongs in the
`rf-opencellid-worker` app environment; only that app
(`WORKER_SOURCE=opencellid`) needs it. Do not add it to the API, frontend,
migration job, a shared environment, CI variables/secrets, the repository, an
image layer, the worker catalog, `fetch_cache`, or logs. The worker redacts the
token-bearing download URL and stores no token in `raw`.

The API uses S3 only for manual imports: in production it requires the five
`S3_*` variables for the `rf-raw` bucket, and the manual-import store falls back
to memory only outside production. The scheduled ingestor reads and writes raw
snapshots in the same bucket, and every `worker-runtime` process constructs the
manual-import store, so all worker apps also need the five `S3_*` variables.
The worker apps share the API's manual-import bucket/credentials unless a
dedicated worker credential is provisioned. Live workers, the watchdog, and the
migration job receive no S3 credentials. The host-run backup jobs use only the
separate off-host `BACKUP_S3_*` / `AWS_*` credentials.

Set `RF_ENV=production` on the API resource. This is required: with that value
the API validates its configuration at startup and exits with an error when
`COOKIE_SECURE` is not `true`, `WEBSDR_ALLOW_PRIVATE` is not `false`, or a
session/login limit is out of range. The default is `development`, which keeps
the local insecure values allowed, so omitting `RF_ENV` in production skips
these guards.

For database access, the API runtime environment contains only the limited
`rf_api` `DATABASE_URL`. Never add the `rf_owner` URL or any migration
credential here: Coolify exposes runtime environment variables to the running
API container, so the API process could otherwise connect as the cluster
superuser. Migrations use a separate job with its own environment (see
[Migrations](#migrations)).

### WebPush VAPID keys

WebPush requires one VAPID key pair. Generate it once in a trusted local shell
and keep the values only in Coolify; never commit a real key, bake it into an
image, or put it in CI logs:

```bash
npx web-push generate-vapid-keys
```

The command prints `Public Key` and `Private Key` values that are already
unpadded base64url (the public key is about 87 characters). An openssl
alternative that produces the same raw key format:

```bash
openssl ecparam -name prime256v1 -genkey -noout -out vapid_private.pem
# Private key: 32-byte scalar, base64url without padding
openssl ec -in vapid_private.pem -text -noout | awk '/priv:/{flag=1;next}/pub:/{flag=0}flag' \
  | tr -d ' :\n' | xxd -r -p | base64 | tr '+/' '-_' | tr -d '=\n'
# Public key: uncompressed point (65 bytes), base64url without padding
openssl ec -in vapid_private.pem -pubout -outform DER | tail -c 65 \
  | base64 | tr '+/' '-_' | tr -d '=\n'
```

(The openssl example is illustrative; `npx web-push generate-vapid-keys` is the
supported path.) Set `WEBPUSH_VAPID_PUBLIC_KEY` and `WEBPUSH_VAPID_PRIVATE_KEY`
to the same pair on both `rf-api` and `rf-watchdog`, and set
`WEBPUSH_SUBJECT=mailto:admin@<host>` (optional, but recommended). If the keys
are incomplete or malformed the API logs a warning without printing values and
reports `{"enabled":false}` from `/api/v1/push/config`; the watchdog fails
WebPush events with `webpush_not_configured` instead of crashing. The public
key is safe to serve to authenticated clients; the private key is secret and
is redacted from `Debug` and logs.

Push subscriptions require a secure browser context and HTTPS endpoints. The
frontend must be served over HTTPS in production; the API and watchdog accept
only `https://` endpoints on `fcm.googleapis.com`,
`updates.push.services.mozilla.com`, `web.push.apple.com`, or
`*.notify.windows.com`, and re-validate the allowlist before every send. The
`/api/v1/push/config`, `/api/v1/push/subscriptions`, and
`/api/v1/push/unsubscribe` routes are session-authenticated and mutations
require CSRF.

The frontend image also ships the installable PWA shell
(`/manifest.webmanifest`, generated 192/512/maskable icons,
`/offline.html`) and `/sw.js`. Keep the frontend behind HTTPS: browsers only
allow service worker registration and the Push API in a secure context
(`http://127.0.0.1` is exempt for local development). Nginx marks `/sw.js`
`no-cache, no-store, must-revalidate` and the manifest `no-cache`, while the
CSP allows `worker-src 'self' blob:` and `manifest-src 'self'`. The service
worker is registered only for production builds (never fixture builds) and
caches only `/offline.html` for navigation failures; it never caches API
responses or assets. The `/watchdogs` **Powiadomienia przeglądarki** card lets
signed-in users enable/disable this device, inspect subscription statistics,
and queue a test alert through an active `WEBPUSH` watchdog; logout removes
the browser subscription and server row while the session is valid.

### Migrations

Coolify has no "pre-deployment only" environment scope: every variable set on
the API resource is available to the running API container. Do not configure a
pre-deployment command on the API resource and do not put the owner connection
string in its environment.

Run migrations in a separate Coolify Docker image application (`rf-migrate`)
that uses the same CI-built `api` image as `rf-api`. Coolify does not build it:

- **Type:** Docker image application (`rf-migrate`); image-only one-off.
- **Image:** `ghcr.io/kubaeror/rf-platform/migrate:sha-<commit>`.
- **CI Dockerfile:** `backend/Dockerfile.migrate`; Coolify does not build it.
- **Custom start command:** none; the image entrypoint runs the command below
- **Ports/domains:** none
- **Restart policy:** no restart; the job exits after migrating
- **Environment:** `DATABASE_URL` set to the `rf_owner` connection string, and
  no API runtime variables

```bash
sqlx migrate run --source /app/migrations
```

The image already contains the pinned `sqlx` binary and `/app/migrations`
(migrations `0001`–`0069`, including `0017_ingest_progress.sql` for run phase
and row progress, `0018_ingest_quality_and_site_category.sql` for quality
counters and BTS site categories, `0019_sorting_indexes.sql` for Polish station
ordering, `0020_source_worker_catalog.sql` for the source/worker catalogs
and worker run history, `0025_phase_b_uke_open_data.sql` for the Phase B
UKE open-data tables and seeds, `0026_phase_c1_osm.sql` for the OSM source
and worker seeds, `0027_phase_c3_aviation.sql` for the OurAirports and
disabled OpenAIP aviation tables and seeds, `0028_phase_c4_satellites.sql`
for the satellite/transponder catalog and CelesTrak/SatNOGS workers,
`0029_phase_c5_aprs.sql` for APRS current state and the WebSDR/Kiwi
provenance columns, and `0030_phase_c6_mesh.sql` for Meshtastic/MeshCore live
nodes, position history and local opt-outs, and `0031_phase_c7_ttn.sql` for the
disabled/pending Packet Broker Mapper LoRaWAN gateway source, and
`0032_phase_c9_space_weather.sql` for the NOAA SWPC space-weather tables and
worker seed, and `0033_phase_c10_gios_air_quality.sql` for the GIOŚ
air-quality tables, source seed, and worker seed, and
`0034_phase_c11_uke_dab.sql` for the UKE DAB+ broadcast network/multiplex/
site/transmitter tables, source seed, and worker seed, and
`0035_phase_c11b_uke_dvb.sql` for the UKE DVB-T/T2 source and worker seeds
plus the relaxed `broadcast_networks.standard` and
`broadcast_transmitters.system` allowlists, and
`0036_phase_c8a_amateur_networks.sql` for the PZK, BrandMeister talkgroup,
AllStarLink, M17, and DVRef amateur tables, catalog category, and
source/worker/freshness seeds, and
`0037_phase_c12a_maritime.sql` for the SIPAM/EMODnet maritime external tables,
the `MARITIME` and `SPECTRUM` catalog categories, and the six C12a
source/worker/freshness seeds, and `0038_phase_c13a_atlas_probes.sql` for the
RIPE Atlas `infra_atlas_probe` table and the RIPE Atlas/PeeringDB
source/worker/freshness seeds, and `0039_phase_c14a_opencellid.sql` for the
`cell_sites` table, the `CELLULAR`/`CELL_SITES` catalog categories, and the
OpenCelliD source/worker/freshness seeds, `0040_bts_category.sql` for the
derived `bts_sites`/`bts_site_members` tables, the `BTS_MATCH` source,
the `bts-matcher` worker, and the `rf_bts_matcher` role, and
`0041_bts_site_aliases.sql` for the `bts_site_aliases` stable-cluster table
and its matcher/API grants, `0042_bts_operator_aliases.sql` for the
API-owned `bts_operator_mnc_aliases` admin map and its matcher/API grants, and
`0043_bts_match_overrides.sql` for the API-owned `bts_match_overrides` review
decisions (API CRUD, matcher SELECT only) and its grants, and
`0044_bts_site_events.sql` for the append-only `bts_site_events` history
stream, its `alert_scan_state` cursor, the `BTS_SITE` alert entity type, and the
matcher/watchdog/API grants, and `0045_expansion_time_analytics.sql` for the
time-analytics read-path indexes on the state-history tables and
`bts_site_events` with no grant changes, `0046_saved_views_favorites.sql`
for the personal `saved_map_views` and `user_favorites` tables with their
API-owned DML grants and no new roles, `0047_watchdog_targets.sql` for the
watchdog station/BTS target columns, widened target check, and partial indexes
with no grant changes, and `0048_watchdog_schedule_digest.sql` for the watchdog
quiet-hours and daily-digest columns, defaults, and check constraints with no
grant changes, `0049_watchdog_feed_tokens.sql` for the API-owned rotating
Atom feed token table with API DML, backup SELECT, and explicit denials for all
other roles, `0050_webpush_subscriptions.sql` for the API-owned
`push_subscriptions` table with API DML, watchdog SELECT/UPDATE/DELETE (no
INSERT), backup SELECT, and explicit denials for all other roles, and
`0051_realtime_notify.sql` for the `notify_alert_event()` SECURITY INVOKER
trigger and its AFTER INSERT / AFTER UPDATE OF status triggers on
`alert_events`, publishing only the small public alert envelope on
`rf_alert_events` with PUBLIC EXECUTE revoked and EXECUTE granted only to
`rf_api` and `rf_watchdog` (no table-grant, role, or sequence changes), and
`0052_admin_audit_log.sql` for the append-only `admin_audit_log` table with
`rf_api` SELECT/INSERT only, `rf_backup` SELECT, explicit denials for every
other service role and PUBLIC, and no new roles, and
`0053_api_request_log.sql` for the retention-prunable `api_request_log` table
with `rf_api` SELECT/INSERT/DELETE (never UPDATE/TRUNCATE), `rf_backup` SELECT,
explicit denials for every other service role and PUBLIC on the table and
sequence, and four read-path indexes (no new roles), and
`0054_notification_center.sql` for notification read/dismiss timestamps on
`alert_events` (existing rows backfilled as read, unread partial/list indexes),
the API-owned `user_preferences` table with check constraints and updated_at
trigger, `rf_api` SELECT + column-level `UPDATE (read_at, dismissed_at)` only
on `alert_events` (no table-level UPDATE/INSERT/DELETE), `rf_watchdog` DML
unchanged, `rf_backup` SELECT on both, `rf_api` DML on `user_preferences`, and
explicit denials for every other service role and PUBLIC (no new roles),
`0055_satellite_pass_watch.sql` for the satellite pass-watchdog columns,
partial index, `SATELLITE` entity type, and `rf_watchdog` SELECT on
`satellites`, and `0056_search_indexes.sql` for the `rf_unaccent(text)` IMMUTABLE wrapper and
the trigram GIN expression indexes for unified search (the six search
tables plus broadcast/amateur detail-field expressions), with EXECUTE on `rf_unaccent` restricted to `rf_api`, `rf_ingestor`,
and `rf_bts_matcher` and `similarity()` granted to `rf_api` (no new tables,
roles, or sequences), `0057_backup_runs.sql` for the append-only `backup_runs`
status history (`rf_backup` SELECT/INSERT + `USAGE`/`SELECT` on
`backup_runs_id_seq`, `rf_api` SELECT only, explicit denials for every other
service role and PUBLIC, and no new roles), and `0058_feature_flags.sql` for
the API-owned `feature_flags` table (`rf_api` DML, `rf_backup` SELECT,
explicit denials for every other service role and PUBLIC, three default-off
seeded flags, and no new roles or sequences), and `0059_alert_notify_bounds.sql`
bounds `notify_alert_event()` `entity_id`/`title` to keep every JSON-escaped
NOTIFY payload under 8 KB, converges PUBLIC/runtime-role EXECUTE grants on the
extension `unaccent`/`similarity` functions to the bootstrap matrix, and adds
the `queue_watchdog_test_alert(...)` SECURITY DEFINER helper for the watchdog
`/test` endpoint granted only to `rf_api` (PUBLIC and other runtime roles
denied; no new tables, roles, or sequences). The
deploy script
requires every deploy trigger to return a deployment UUID and waits for each deployment to finish; it never uses
application status as a success signal. The migration deployment finishing is
not proof of the schema: the API `/ready` gate returns `503` when the database
is below `EXPECTED_SCHEMA_VERSION`, so a failed or skipped migration stops the
deploy before the frontend and workers. If the API deploy or `/ready` gate
fails, the script attempts to restore the previous API image tag and stops.
When running the migration job by hand, confirm it exits `0` before deploying
the API. If a migration fails, fix it and re-run the job.

`EXPECTED_SCHEMA_VERSION` in
`backend/crates/api-server/src/lib.rs` must be bumped in the same change that
adds a migration under `backend/migrations/`. Deploy the migration job before
the API image that expects the new version. If the constant is not bumped,
`/ready` can report ready while the database is missing the newest migration;
if the migration job is skipped, `/ready` stays `503` until it runs.

The API also serves `GET /api/v1/admin/data-status`, the read-only freshness
view that reports each source's newest run with its phase and row progress, and
`GET /api/v1/admin/ingest-runs`, the run list with phase and write progress.
See the [ingest operations
runbook](../docs/runbooks/ingest-operations.md#panel) for how to read the
`/admin/ingest-runs` and `/admin/data-status` pages.

After every successful migration run, run `scripts/bootstrap-db-roles.sh` as
the owner from a psql-capable one-off job (see
[Database roles](#database-roles)). It is idempotent and refreshes the grants so
new tables are covered before any service starts. Confirm the result with
`scripts/check-db-roles.sh`.

Schedule the migration job in a maintenance window on a large database:

- `0010_watchdog_indexes.sql` adds two plain, non-concurrent `CREATE INDEX`
  statements on `alert_events`. They block writes (reads continue) while
  building.
- `0012_historical_link_geometry.sql` and
  `0013_historical_link_geometry_3857.sql` add expression GiST indexes on
  `station_state_history`; both are non-concurrent and block writes while
  building.
- `0014_station_bbox_geometry.sql` adds generated geometry columns to
  `stations` and `station_state_history` (a table rewrite) and builds GiST
  indexes non-concurrently, so both tables take write locks.
- `0016_station_source_identity.sql` drops and recreates
  `station_sources_identity_uq` non-concurrently; it takes a short write lock
  on `station_sources`.
- `0056_search_indexes.sql` builds eight plain, non-concurrent trigram GIN
  expression indexes (`stations_search_trgm_idx`, `bts_sites_search_trgm_idx`,
  `external_operators_search_trgm_idx`, `external_equipment_search_trgm_idx`,
  `broadcast_sites_search_trgm_idx`, `amateur_nodes_search_trgm_idx`, plus
  `broadcast_sites_search_details_trgm_idx` and
  `amateur_nodes_search_details_trgm_idx` for the legacy detail fields). They
  block writes on those tables while building (reads continue); `stations`
  may be large, so schedule the migration job in a maintenance window and
  avoid starting it alongside an ingest or matcher run. Plan a manual
  `./scripts/bench-search.sh` check after the migration on populated data.
- `0015_city_centroids.sql` creates an empty reference table. City geocoding
  remains inert until the dataset import in
  [City centroid reference data](#city-centroid-reference-data) runs.

`CREATE INDEX CONCURRENTLY` cannot run inside the SQLx migration transaction; a
future change would need a no-transaction migration and a retry after dropping
any invalid index. The current dataset is expected to be small, so the blocking
time is negligible today, but plan the first migration of a populated database
in a maintenance window.

The API resource then runs with only its `rf_api` `DATABASE_URL` and has no
path to the owner credentials. Do not merge the two resources or copy the
migration job's environment into the API.

### Admin bootstrap

The API has no public sign-up, so create the first admin once after the
migration job succeeds. Run this in the API container console (or a one-off
command with the same `rf_api` `DATABASE_URL`):

```bash
# The password is read from stdin. Keep it in the secret manager and never put
# it in a command argument, the repository, or Coolify's deployment logs.
api-server admin create --username <admin-username> --password-stdin
```

`admin create` requires a unique username and exits non-zero if the account
already exists. Passwords must be **12–128 characters**, must not be blank, and
must not equal the username (Unicode-aware, case-insensitive); the same policy is enforced by
the admin user API, admin password resets, and self-service password changes.
Create additional accounts through `/api/v1/admin/users`
(admin role required). For a database that already held station data before
migrations `0007_state_history.sql` and `0009_watchdogs.sql`, rebuild the
derived history once. Run this one-off command with `RF_MAINT_DATABASE_URL`
(role `rf_maint`) or the owner role, **not** with the API's `rf_api` URL: the
backfill truncates the three state-history tables and `rf_api` has no
`TRUNCATE` privilege.

```bash
DATABASE_URL="$RF_MAINT_DATABASE_URL" api-server admin backfill-state
```

The backfill prints the number of station, channel, and network-site state rows
written. It requires migration `0009_watchdogs.sql` for the `alert_scan_state`
row it locks and advances, so run the migration job before invoking it.

### City centroid reference data

`0015_city_centroids.sql` intentionally creates an empty table. Until the
pinned TSV is imported, city-only records stay `UNKNOWN` and city geocoding is
inert. The import truncates and replaces the table inside one transaction, so
it is repeatable.

Run the import in a psql-capable one-off container, not the migration image
(which contains `sqlx` and the migrations but no `psql`). Copy the committed
TSV into that container, or mount the repository checkout; the example uses
`/tmp/geonames-pl-cities.tsv`. Use the owner connection exposed by the
migration job as `$DATABASE_URL` because the runtime roles have no `TRUNCATE`
privilege on `city_centroids`:

```bash
docker cp data/geonames-pl-cities.tsv <one-off-container>:/tmp/geonames-pl-cities.tsv
docker exec -i <one-off-container> psql "$DATABASE_URL" -v ON_ERROR_STOP=1 <<'SQL'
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
```

Then run the backfill in the API container console (or a one-off command with
the runtime `rf_api` `DATABASE_URL`). Preview first:

```bash
api-server admin backfill-city-centroids --dry-run
api-server admin backfill-city-centroids
```

The backfill is idempotent and only touches rows with no coordinate,
`location_precision = 'UNKNOWN'`, and a non-empty `location_name`. See
[`data/geonames-pl-cities.README.md`](../data/geonames-pl-cities.README.md) for
the dataset, license, checksum, and derivation policy.

### Deployment settings

In **Advanced > Deployment > Auto deploy**, select **Manual deployments only**.
This is required:

- No auto-deploy on push.
- No Git webhooks.
- No preview deployments (leave Preview Deployments disabled).
- Deploy through the image deploy workflow, or by pressing **Deploy** in
  Coolify after reviewing the commit.

Coolify may still show a webhook URL; leave it unconfigured in the Git
provider.

### Domains

The API's own public domain is temporary and optional. It exists only so the
API can be checked directly before the frontend is deployed. Once the frontend
is live, attach the public domain to the frontend (see
[5. Frontend](#5-frontend)) and remove the API domain; keep the API internal so
the only browser path to it is through the frontend origin.

For that temporary API-only phase, use the domain Coolify generates or an
`sslip.io` hostname pointing at the server IP, for example
`https://rf-api.203-0-113-10.sslip.io` (replace the dashed IP with the actual
server address). Point the API resource at port `8080` and enable HTTPS.
Remove this temporary domain when the frontend goes live; no code changes are
needed.

### Client IP and login rate limiting

Coolify's Traefik proxy and the frontend Nginx are the trusted hops in front
of the API. Traefik appends the client address to `X-Forwarded-For`; the
frontend takes the **last** entry (recursive lookup is off) and forwards it as
a single hop. The login limiter keys on the last non-empty hop, so that is the
real client address. Earlier hops are client-controlled and are ignored.
Turning recursion off matters for private/VPN clients: with recursion on, a
private client address would be treated as another trusted proxy and skipped,
letting a client-supplied earlier hop win.

This policy depends on the proxy assumption, so preserve it:

- Keep the trusted-proxy chain limited to Traefik and the frontend Nginx. The
  frontend trusts the private Docker network as its immediate peer, overwrites
  `X-Forwarded-For` with the client address it derived, and must not be
  reachable directly. Do not add another proxy that passes a client-supplied
  `X-Forwarded-For` through unchanged after Traefik.
- The login limiter is not an internal control. It assumes only Traefik can
  reach the frontend container. Any client that can connect to the frontend
  directly (or otherwise control the last hop) can rotate that value and
  bypass the per-IP limit.
- Do not reconfigure Traefik to forward a client-supplied header without
  appending or overwriting it. If a client can control the last hop, it can
  rotate that value and bypass the per-IP login limiter.
- Do not publish the API container port outside the Coolify network. Requests
  without `X-Forwarded-For` fall back to the socket address, which is only
  meaningful for direct connections.

## 5. Frontend

- **Type:** Docker image application (`rf-frontend`).
- **Image:** `ghcr.io/kubaeror/rf-platform/frontend:sha-<commit>` (CI-built; see
  [Converting a Git application to a Docker image](#converting-a-git-application-to-a-docker-image)).
- **CI Dockerfile:** `frontend/Dockerfile`; Coolify does not build it.
- **Port:** `80`
- **Healthcheck path:** `/` (static shell)
- **Restart policy:** unless stopped.

Keep the frontend healthcheck on `/`: it only needs the static shell, and a
transient API or database problem must not restart or remove the Nginx
container. Add an **external monitor** for the API readiness endpoint instead,
pointed at `https://<host>/ready` (the frontend proxies it to the API). The
monitor alerts on any non-`200` response, so it catches a stopped API, an
unreachable PostGIS or Redis, and a database whose schema is behind the
deployed binary. The same `/ready` path is the API resource's internal
healthcheck.

The CI build of `frontend/Dockerfile` produces the static bundle with Node 24
(`npm ci` and `npm run build`) and copies `dist/` into Nginx. Both base images
are digest-pinned:
`node:24-bookworm-slim@sha256:873f586f3794f52281bd039bf02c048a0be08fde619338f9941bad1eb6b34530`
for the build stage and
`nginx:alpine@sha256:7fc0fb4af7bf006aeb31aea88069976060f8f0a0a86b667126742cc17f4e31ae`
for the runtime (digests confirmed on 2026-11-29). Coolify has no build command:
the CI image already contains the built bundle.

Do not use Coolify's static-site build or a Git build for the frontend. The
CI-built image contains the built `dist/` and the Nginx proxy; a static-site
build would lose the same-origin `/api`, `/health`, and `/ready` routing and
would reintroduce a Git build path.

Compression is gzip-only: brotli is an accepted risk. The deployed
`nginx:alpine` base (digest-pinned in `frontend/Dockerfile`) is Nginx 1.31.8.
The attempted `nginx:1.30.6-alpine` pin
(Alpine 3.24.4) ships Nginx `1.30.6-r1`, while Alpine's
`nginx-mod-http-brotli-1.30.6-r0` requires exactly `nginx=1.30.6-r0`; see the
deferred register.

### Environment variables

| Key | Value |
| --- | --- |
| `API_UPSTREAM` | `http://<api-service>:8080` |

At container start, `docker-entrypoint.sh` renders `nginx.conf.template` with
`envsubst` and starts Nginx. The default is `http://api:8080`; set it to the
API resource's internal service name and port. Use the internal Docker name,
not the public API domain.

The template overrides the inherited default access log at the `server` level
with `rf_main`, which logs `$request_method $rf_loggable_uri $server_protocol`
and masks `/api/v1/feeds/watchdogs/<token>.atom` as
`/api/v1/feeds/watchdogs/<redacted>.atom`; `Referer` is omitted so a feed URL
cannot be echoed there. The feed prefix location also sets
`error_log /dev/null crit;` so upstream failures cannot echo the token to
stderr while status and `$upstream_status` remain in the access log. Coolify's
Traefik proxy access logs and any log shipper outside the frontend container
are outside this mask; see [4. API](#4-api) for the residual-log handling.

The template resolves the upstream through Docker's embedded DNS
(`127.0.0.11`), so the container must run on a user-defined Coolify network
(the default for Coolify applications). Keep `API_UPSTREAM` as an `http://`
URL; TLS terminates at Coolify's Traefik proxy.

### One-origin routing

Attach the public domain to the frontend resource, not the API:

- `https://<host>/` serves the SPA with history fallback.
- `https://<host>/api/...` proxies to `API_UPSTREAM`.
- `https://<host>/api/v1/events/stream` proxies the authenticated SSE alert
  stream with `proxy_buffering off`, `proxy_cache off`, HTTP/1.1 `Connection ""`,
  and `proxy_read_timeout`/`proxy_send_timeout` set to 1 h. The API sends
  `X-Accel-Buffering: no` and keeps `text/event-stream` uncompressed (the
  compression predicate excludes SSE) while emitting a 15 s keep-alive comment.
  The SSE location defines no `add_header` directives of its own, so it
  inherits the single server-level security/cache header set (including the
  `X-Accel-Buffering: no` map) without duplicating them.
- `https://<host>/health` and `https://<host>/ready` proxy to the API.

The frontend sends `Strict-Transport-Security: max-age=31536000;
includeSubDomains` when Coolify's proxy forwards `X-Forwarded-Proto: https`,
and omits the header for plain HTTP so local and direct checks are not pinned
to HTTPS. Keep the TLS-terminating proxy in front of the frontend; it supplies
that header.

Because the browser only talks to the frontend origin, the `SameSite=Lax`
session cookie and the CSRF cookie work without CORS. The API resource does not
need a public domain; keep it internal so the only path to it is through the
frontend (and Coolify's Traefik).

The frontend Nginx trusts the private Docker network in front of it, takes the
last `X-Forwarded-For` entry without recursion, and forwards it in
`X-Forwarded-For`. Do not publish the frontend container port directly and do
not put another untrusted proxy in front of it: the API's login limiter keys on
the last hop. See
[Client IP and login rate limiting](#client-ip-and-login-rate-limiting).

### Deployment settings

In **Advanced > Deployment > Auto deploy**, select **Manual deployments only**:

- No auto-deploy on push.
- No Git webhooks.
- No preview deployments (leave Preview Deployments disabled).
- Deploy through the image deploy workflow, or by pressing **Deploy** in
  Coolify after reviewing the commit.

CI rebuilds the static frontend image on every published commit; deploy it
through the workflow when frontend code or the API contract changes.

### Frontend post-deploy checks

```bash
# The SPA shell is served.
curl -fsS https://<host>/ | grep -F '<div id="root">'

# Hashed assets are immutable; the shell, service worker, and manifest are not cached.
asset=$(curl -fsS https://<host>/ | grep -o '/assets/[^"]*\.js' | head -n1)
curl -sSI "https://<host>${asset}" | grep -i 'cache-control: public, max-age=31536000, immutable'
curl -sSI https://<host>/index.html | grep -i 'cache-control: no-cache'
curl -sSI https://<host>/sw.js | grep -i 'cache-control: no-cache, no-store, must-revalidate'
curl -sSI https://<host>/manifest.webmanifest | grep -i 'cache-control: no-cache'
curl -fsS https://<host>/manifest.webmanifest | grep -F '"RF Platform"'

# HSTS is present on HTTPS responses.
curl -sSI https://<host>/ | grep -i 'strict-transport-security: max-age=31536000; includeSubDomains'
```

The API health, login, tile, and scan checks are in
[Post-deploy checks](#post-deploy-checks); run them against the same `<host>`.

Then open `https://<host>/login`, log in with an admin account, and confirm the
map loads OpenFreeMap tiles and station tiles. Check the browser console for CSP
violations: the policy allows MapLibre blob workers (`worker-src 'self' blob:`)
and OpenFreeMap in `connect-src`, `img-src`, and `style-src`.

## 6. Scheduled ingestion

The ingestor is a batch job, not a service: it runs, processes every eligible
snapshot for each source, and exits. There is no in-binary scheduler. Start it
from a **host systemd timer** that runs a fresh one-shot container; do **not**
use a Coolify scheduled task for this image. Coolify scheduled tasks
`docker exec` into a running container, and a one-shot container has already
exited, so the task fails with `No containers running` and monthly ingestion
silently stops. The exact unit and timer are in
[`deploy/scheduler/`](../deploy/scheduler/README.md).

- **Type:** Docker image application (`rf-ingestor`); image only, stays stopped.
- **Image:** `ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit>` (CI-built; see
  [Converting a Git application to a Docker image](#converting-a-git-application-to-a-docker-image)).
- **CI Dockerfile:** `backend/Dockerfile.ingestor`; Coolify does not build it.
- **Ports/domains:** none. Do not publish a port or attach a domain.
- **Restart policy:** no restart. The job is started with `docker run --rm` by
  `rf-ingest-monthly.service`.
- **Deployment:** manual deployments only.

The CI build of `backend/Dockerfile.ingestor` produces `uke-ingestor` in
release mode, installs `poppler-utils` for the PDF sources, and runs as the
unprivileged `rf` user (uid 10001). Debian's coreutils supply the `timeout` and
`head` commands used to bound `pdftotext`; PDF input/output scratch files live
under `INGEST_TEMP_DIR`. The bundled reference CSV is copied to
`/app/data/reference/pkp_channels.csv`.

### Environment variables

| Key | Value |
| --- | --- |
| `DATABASE_URL` | `postgres://rf_ingestor:<password>@<postgis-service>:5432/rf_platform` |
| `S3_ENDPOINT` | `http://<seaweedfs-service>:8333` |
| `S3_REGION` | `us-east-1` |
| `S3_ACCESS_KEY` | SeaweedFS access key generated for production |
| `S3_SECRET_KEY` | SeaweedFS secret generated for production |
| `S3_BUCKET` | `rf-raw` |
| `RUST_LOG` | `info` |
| `INGEST_USER_AGENT` | Contactable value, for example `rf-platform-uke-ingestor/0.1 (+https://<host>)` |
| `INGEST_TEMP_DIR` | Scratch directory for downloads, extraction, and PDF input/output files; default under the system temp directory. |
| `INGEST_MAX_DOWNLOAD_BYTES` | `268435456` (256 MiB); largest accepted download. |
| `INGEST_MAX_UNCOMPRESSED_BYTES` | `536870912` (512 MiB); combined uncompressed ZIP limit. |
| `INGEST_MAX_PDF_BYTES` | `67108864` (64 MiB); largest accepted PDF input. |
| `INGEST_MAX_PDF_OUTPUT_BYTES` | `33554432` (32 MiB); largest accepted `pdftotext` output. |
| `INGEST_PDF_TIMEOUT_SECS` | `60`; per-document `pdftotext` timeout. |
| `INGEST_DANE_API_BASE`, `INGEST_UKE_BIP_PAGE_URL`, `INGEST_PLK_PAGE_URL` | Optional test/proxy endpoint overrides for cache/HTTP tests; leave unset in production (defaults to official endpoints). |

The ingestor HTTP client uses `fetch-runtime`/`fetch_cache` conditional GET,
redacted per-request keys (`dane:...`, `bip:UKE_BIP:page:1`, `plk:...`,
`uke:...`), per-attempt budget reservations, and content-hash/S3 dedup; see
[`docs/runbooks/worker-http-cache.md`](../docs/runbooks/worker-http-cache.md).
No bodies or secrets are stored in `fetch_cache`.

The five input limits protect the container from OOM or disk exhaustion if a
publisher serves an unexpectedly large or malformed file. A snapshot that
exceeds a limit fails with an error before derived rows are written; no partial
snapshot is kept.

Use the limited `rf_ingestor` URL, never the `rf_owner` migration credentials.
The ingestor only needs DML rights on the data tables plus the ability to write
`ingest_runs`; it does not create schema objects. It has no access to `users`,
`sessions`, or `watchdogs`. The four history triggers stay `SECURITY INVOKER`,
so `rf_ingestor` has direct `INSERT` on the four `*_state_history` tables and
no `SELECT`/`UPDATE`/`DELETE`/`TRUNCATE` there. The ingestor uses the `rf-raw`
bucket, which is also the API/worker manual-import bucket. Use a dedicated
ingestor key when one is provisioned; otherwise the same `S3_*` values can
serve all `rf-raw` consumers. Never reuse the off-host backup credentials.

### Host timer and manual runs

The host does not build the ingestor image. Pull the CI-built tag and give it
the local name the unit uses:

```bash
docker pull ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit>
docker tag ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit> rf-ingestor
```

The optional `COOLIFY_APP_INGESTOR_UUID` deploy variable only patches the
image-only Coolify application; it does not update the host tag, so run these
two commands after each ingestor release on every host that runs the timer.

The monthly job is `rf-ingest-monthly.timer`, installed on the Coolify host as
described in [`deploy/scheduler/README.md`](../deploy/scheduler/README.md). It
runs on the first day of the month at 04:00 UTC:

```bash
docker run --rm --network coolify --env-file /etc/rf/ingest.env \
  rf-ingestor run --all
```

The command processes RRL, Radiolink, PWP, Radio, TV, Amateur, GSM, Airport,
Registries, and PKP in that order. The bundled PKP reference CSV is seeded
automatically only after PKP completes without an error; a failed PKP run, a
dry run, or a `--fail-fast` stop before PKP leaves the reference data untouched.
Snapshots that already succeeded are skipped, so a rerun after a partial
failure is safe.

Validate changes manually before relying on the schedule. Run these from the
host with the same env file (or from a temporary container):

```bash
# Parse and validate without writing to PostGIS or S3.
docker run --rm --network coolify --env-file /etc/rf/ingest.env \
  rf-ingestor run --all --dry-run

# Ingest a single source only; this never seeds the reference CSV.
docker run --rm --network coolify --env-file /etc/rf/ingest.env \
  rf-ingestor run --source pkp
```

Before enabling the monthly timer, run the live `--dry-run` after publisher
updates and review the Airport, Registry, and PKP summaries for parse issues.
The dry run fetches and validates current snapshots without writing to PostGIS
or S3.

For the first deployment (or to repair the reference table), seed the bundled
PKP reference channels once:

```bash
docker run --rm --network coolify --env-file /etc/rf/ingest.env \
  rf-ingestor seed-reference --file /app/data/reference/pkp_channels.csv
```

After installing or changing the timer, prove the run path works rather than
only checking that the timer is `active`:

```bash
sudo systemctl start rf-ingest-monthly.service
journalctl -u rf-ingest-monthly.service -n 200 --no-pager
psql "$OWNER_DATABASE_URL" -c \
  "SELECT source_type, status, started_at, finished_at
   FROM ingest_runs
   WHERE started_at > now() - interval '6 hours'
   ORDER BY started_at DESC;"
```

The release check passes only when the run shows every source and the query
shows a fresh row for each source. A `FAILED` row must be understood and fixed
before the release. See
[`deploy/scheduler/README.md`](../deploy/scheduler/README.md#6-release-check-prove-a-manual-run-produced-data)
for the failure-alert and log details.

### Deployment settings

In **Advanced > Deployment > Auto deploy**, select **Manual deployments only**:

- No auto-deploy on push.
- No Git webhooks.
- No preview deployments (leave Preview Deployments disabled).
- Deploy through the image deploy workflow, or by pressing **Deploy** in
  Coolify after reviewing the commit.

A code change does not need to be deployed on the ingestion schedule. The
workflow patches the image-only `rf-ingestor` application when
`COOLIFY_APP_INGESTOR_UUID` is set; pull and retag the new image for the host
timer as described in [Host timer and manual runs](#host-timer-and-manual-runs).

### Schema-18 rollout order

Deploy in this order: migration `0018` → API 18 → new ingestor image →
`run --source rrl --limit 100` → targeted Phase 0 sources → full `run --all
--skip-invalid` → review the admin panel and
`scripts/verify-ingest-phase0.sql`. Do not start a full source or the monthly
timer until the limited run reaches `DONE`. The full procedure, benchmark
criteria, and rollback are in the
[ingest operations runbook](../docs/runbooks/ingest-operations.md#rollout).

### Logs and failure handling

- Watch the ingestor container logs for the per-source summary. A source that
  fails is printed with `FAILED` and a reason; the remaining sources still run
  unless `--fail-fast` is set.
- Inspect `ingest_runs` in PostGIS for status, counts, and error text:

  ```sql
  SELECT source_type, dataset_id, snapshot_date, status, phase,
         rows_read, rows_total, rows_processed, rows_inserted, rows_updated,
         rows_expired, started_at, finished_at, last_progress_at, error
  FROM ingest_runs
  ORDER BY started_at DESC
  LIMIT 20;
  ```

  A `RUNNING` run in `WRITE` is stalled when `last_progress_at` is more than
  2 minutes old; only `WRITE` can be stalled. A source is stale when its newest
  successful run is older than 35 days. See the [ingest operations
  runbook](../docs/runbooks/ingest-operations.md#fazy) for phase and row-count
  semantics.

- A failed run leaves an archived raw snapshot in S3, so the failure can be
  diagnosed and the run repeated without re-downloading. Amateur snapshots are
  not archived under the RODO exception. Rerun the timer (or the command
  manually) after fixing the cause; successful snapshots are skipped.
- Missing `S3_*` or `DATABASE_URL` settings fail fast at startup with a clear
  configuration error. Confirm the resource environment before rerunning.
- If remaining PDF page chrome or other malformed rows produce parse issues,
  rerun with `--skip-invalid` (for example,
  `/app/uke-ingestor run --source registry --skip-invalid`). This is the
  sanctioned remediation for noisy PDFs: ingestion continues past invalid
  rows, and the issues are recorded in the run report/logs for review instead
  of failing the entire strict run.

## 7. Live workers

`live-workers` is a long-running service that polls BrandMeister, FM Poland and
Meshtastic, streams SondeHub over MQTT/WebSocket, checks the curated WebSDR
receivers, optionally polls MeshCore when explicitly enabled, and runs daily
retention. It writes the live tables and `worker_heartbeats`; it never touches
the regulatory `stations`/`station_channels` rows.

- **Type:** Docker image application (`rf-live-workers`).
- **Image:** `ghcr.io/kubaeror/rf-platform/live-workers:sha-<commit>` (CI-built;
  see [Converting a Git application to a Docker image](#converting-a-git-application-to-a-docker-image)).
- **CI Dockerfile:** `backend/Dockerfile.live-workers`; Coolify does not build
  it.
- **Ports/domains:** none. This resource has **no public port** and no domain;
  it only makes outbound HTTPS/WSS connections.
- **Restart policy:** always.
- **Deployment:** manual deployments only.
- **Replicas:** one. Each source takes a Postgres advisory lock, so a second
  replica skips a source instead of double-ingesting; one replica also keeps
  heartbeats and retention simple.

The CI build of `live-workers` runs in release mode. The runtime is
`debian:trixie-slim` with `ca-certificates` and runs as the unprivileged `rf`
user (uid 10001). The entrypoint is `/app/live-workers` and the default command
is `run`, which starts every enabled source and the maintenance loop.

### Environment variables

| Key | Value |
| --- | --- |
| `DATABASE_URL` | `postgres://rf_live:<password>@<postgis-service>:5432/rf_platform` |
| `LIVE_USER_AGENT` | Contactable value, for example `"rf-platform-live-workers/0.1 (+https://example.org/contact)"`; quote it in the environment UI because it contains spaces |
| `LIVE_HTTP_TIMEOUT_SECS` | `30` |
| `LIVE_BRANDMEISTER_INTERVAL_SECS` | `900`; do not poll faster than 15 minutes |
| `LIVE_FM_POLAND_INTERVAL_SECS` | `600` |
| `LIVE_WEBSDR_INTERVAL_SECS` | `300` |
| `LIVE_WEBSDR_TIMEOUT_SECS` | `10` |
| `RF_ENV` | `production` — **required** on this resource; when set, the worker rejects `WEBSDR_ALLOW_PRIVATE=true` at startup. An explicitly empty `RF_ENV=` is rejected rather than treated as unset; omit the variable only in development. |
| `WEBSDR_ALLOW_PRIVATE` | `false` — required when `RF_ENV=production`; never enable in production |
| `WEBSDR_IMPORT_BBOX` | `14.0,49.0,24.5,55.0`; bbox for the approved Kiwi import |
| `APRS_ENABLED` | `false` until a licensed sponsor callsign and legal review are confirmed. Set `true` only with `APRS_CALLSIGN`. |
| `APRS_SERVER` | `poland.aprs2.net` (fallback `APRS_FALLBACK_SERVER=euro.aprs2.net`) |
| `APRS_PORT` | `14580`; the full feed port `10152` is rejected |
| `APRS_CALLSIGN` | Licensed sponsor callsign for the receive-only login. Keep it in the Coolify environment, never in git or CI. |
| `APRS_PASSCODE` | `-1`; receive-only |
| `APRS_FILTER` | `a/55.2/13.8/48.8/24.8` |
| `APRS_BBOX` | `13.8,48.8,24.8,55.2` |
| `APRS_RETENTION_HOURS` | `36` (clamped 24-48) |
| `LIVE_MESHTASTIC_ENABLED` | `true`; the MeshMap.net source is pending a written data-reuse review |
| `LIVE_MESHTASTIC_INTERVAL_SECS` | `120` (minimum 60) |
| `LIVE_MESHTASTIC_MAX_BYTES` | `16777216` |
| `LIVE_MESHCORE_ENABLED` | `false`; keep it off until written permission and the 15-minute poll budget are accepted |
| `LIVE_MESHCORE_INTERVAL_SECS` | `900` (minimum 300; never poll the 13 MiB gzip snapshot faster) |
| `LIVE_MESHCORE_MAX_BYTES` | `67108864` |
| `LIVE_MESH_POSITION_RETENTION_DAYS` | `30` |
| `SONDEHUB_ENABLED` | `true`; set `false` only to disable the stream |
| `SONDEHUB_BBOX` | `10,45,28,58` |
| `SONDEHUB_TOPIC` | `sondes/#`; set it in the process environment when it contains `#` |
| `SONDEHUB_MAX_RECONNECT_SECS` | `60` |
| `LIVE_BRANDMEISTER_URL` | Optional override for the BrandMeister repeater API (default public endpoint); test/proxy only, never put tokens in the URL |
| `LIVE_FM_POLAND_URL` | Optional override for the FM Poland API; default is HTTPS `https://reflector.fm-poland.pl/api/` |
| `SONDEHUB_PRESIGNED_URL` | Optional override for the SondeHub presigned stream URL endpoint; never logged or cached |
| `FM_POLAND_ALLOW_INSECURE_HTTP` | `false`; FM Poland rejects plain `http://` unless this explicit opt-in is `true` (logs a warning; credentials still rejected) |
| `RUST_LOG` | `info` |

Use the limited `rf_live` URL, never the `rf_owner` migration credentials. The
live workers need DML access to the live tables and `worker_heartbeats`, plus
`SELECT/INSERT/UPDATE` on `fetch_budget`/`fetch_cache`/`source_freshness` and
`SELECT` on `source_catalog`, but no schema ownership. Apart from `DATABASE_URL`, none of these variables is a
secret; keep `DATABASE_URL` in Coolify's secret store. The WebSDR receiver list
is curated in the admin UI, not through environment variables.

APRS-IS stays disabled (`APRS_ENABLED=false`, source `pending`) until a licensed
sponsor callsign and a legal review of amateur data use are confirmed. The
worker only connects when `APRS_ENABLED=true` and a non-`N0CALL` `APRS_CALLSIGN`
is present; it logs in receive-only with `pass -1`, never transmits, and never
generates a passcode. Do not put the sponsor callsign in git, CI, or the image.

Meshtastic is enabled (`LIVE_MESHTASTIC_ENABLED=true`, source `pending`) while
its data-reuse review is pending; MeshCore stays disabled
(`LIVE_MESHCORE_ENABLED=false`, source `pending`) until written permission is
accepted. Both workers store public node metadata only, load the active local
opt-outs before every write, and fail closed if that query fails. The admin
opt-out endpoints purge the live row and history in one transaction; revocation
keeps the actor/timestamp on the row and never restores history. MeshCore rows
are hidden from the public API and tiles unless its `source_catalog` row is
enabled and licence-approved.

`WEBSDR_ALLOW_PRIVATE` must stay `false`. Set `RF_ENV=production` on the
live-workers resource: startup then refuses to run with
`WEBSDR_ALLOW_PRIVATE=true`, using the same semantics as the API. This is the
service that actually fetches WebSDR URLs, so the production guard belongs on
the worker as well as on the API. The worker validates receiver URLs and
every redirect/DNS hop against loopback, private, link-local, and multicast
addresses; enabling the flag would let a compromised admin entry reach the
internal network. For every hop the worker resolves the hostname once, validates every
answer, and pins the validated address with `resolve_to_addrs`; `Host` and TLS
SNI stay on the receiver hostname. Pinned checks force direct egress with
`.no_proxy()`, and network egress controls remain defense in depth. This closes
DNS rebinding for the pinned path. See the
[deferred register](../docs/superpowers/plans/2026-11-03-deferred-register.md).

### Deployment and first run

1. Run the migration job and confirm it exits `0`.
2. Deploy the live workers resource through the workflow and watch the
   container logs.
3. Confirm `worker_heartbeats` rows appear and the source tasks log their first
   successful poll. The SondeHub stream may take a few minutes to receive its
   first in-bbox sonde; that is normal.
4. Optionally seed the curated WebSDR list once from a CSV. The file is not
   baked into the image: mount it as a read-only volume (for example at
   `/app/receivers.csv`) or copy it into the running container with
   `docker cp <file> <container>:/app/receivers.csv`, then run from the container
   console:

   ```bash
   /app/live-workers seed-websdr --file /app/receivers.csv
   ```

   The CSV columns are `name,url,lat,lon,location_name,bands`; seeding is
   idempotent by URL and duplicate URLs collapse to the first row. Remove the
   mount or copied file after the one-off run. Manage later changes through
   `/admin/web-sdrs`.

There is no in-binary scheduler for the live sources: `run` is the service and
loops on its configured intervals. Deploy a new image through the workflow after
reviewing the commit; do not enable Coolify auto-deploy or preview deployments.

### Live worker post-deploy checks

`psql` is not installed in the API or live-workers runtime images. Run these
statements from a Coolify terminal on the PostGIS service, from a local client
with `DATABASE_URL` set, or with a one-off `postgis/postgis:18-3.7` container on
the same network.

```bash
# Heartbeats exist for every configured source.
psql "$DATABASE_URL" -c \
  "SELECT worker, status, expected_interval_secs, last_success_at, items_seen, items_changed FROM worker_heartbeats ORDER BY worker;"

# Live rows arrive (counts depend on the sources and time of day).
psql "$DATABASE_URL" -c \
  "SELECT source_type, status, count(*) FROM live_repeaters GROUP BY 1, 2 ORDER BY 1, 2;"
psql "$DATABASE_URL" -c \
  "SELECT status, count(*) FROM live_sondes GROUP BY 1;"
psql "$DATABASE_URL" -c \
  "SELECT status, count(*) FROM web_sdr_receivers WHERE is_active GROUP BY 1;"
```

In the UI, open `/admin/workers` and confirm every worker shows a recent
success, then open `/map` → **Live** and check the repeater, sonde, and WebSDR
sections. A stale worker shows its last error on `/admin/workers`; check the
container logs and the source's availability before restarting it.

## 8. Watchdog

`watchdog-bot` is a long-running service that matches new station, channel, and
repeater history rows against user watchdogs, delivers Discord/Telegram alerts
from the `alert_events` outbox, sends admin health notifications, and prunes old
alerts daily.

- **Type:** Docker image application (`rf-watchdog`).
- **Image:** `ghcr.io/kubaeror/rf-platform/watchdog:sha-<commit>` (CI-built; see
  [Converting a Git application to a Docker image](#converting-a-git-application-to-a-docker-image)).
- **CI Dockerfile:** `backend/Dockerfile.watchdog`; Coolify does not build it.
- **Ports/domains:** none. This resource has **no public port** and no domain;
  it only makes outbound HTTPS requests to Discord, Telegram, WebPush push
  services, and the API.
- **Restart policy:** always.
- **Deployment:** manual deployments only.
- **Replicas:** one. The matcher advances `alert_scan_state`, the dispatcher
  claims rows with `FOR UPDATE SKIP LOCKED`, and one replica keeps health
  transitions and maintenance simple.

The CI build of `watchdog-bot` runs in release mode. The runtime is
`debian:trixie-slim` with `ca-certificates` and runs as the unprivileged `rf`
user (uid 10001). The entrypoint is `/app/watchdog-bot` and the default command
is `run`, which starts the matcher, dispatcher, pass reminder, health, and
maintenance loops. The matcher runs every 60 s, the dispatcher every 10 s, the
pass reminder loop every 300 s, and the health loop every 60 s; these are
configurable below.

### Environment variables

| Key | Value |
| --- | --- |
| `DATABASE_URL` | `postgres://rf_watchdog:<password>@<postgis-service>:5432/rf_platform` |
| `API_BASE_URL` | `http://<api-service>:8080`; internal API service name, not the public domain |
| `PUBLIC_BASE_URL` | `https://<host>`; public frontend origin used in alert deep links. Production rejects empty, localhost, loopback, private, and plain-HTTP origins. |
| `RF_ENV` | `production`; an explicitly empty `RF_ENV=` is rejected, and the watchdog refuses to start unless `PUBLIC_BASE_URL` is a public `https://` origin |
| `WEBPUSH_VAPID_PUBLIC_KEY` | Same base64url VAPID public key as `rf-api`; Coolify only |
| `WEBPUSH_VAPID_PRIVATE_KEY` | Same base64url VAPID private key as `rf-api` (secret, Coolify only, redacted from `Debug`) |
| `WEBPUSH_SUBJECT` | Optional VAPID contact URI (`mailto:...`) used for the `sub` claim |
| `WATCHDOG_HEALTHCHECK_URL` | External dead-man switch ping URL; one healthcheck per watchdog, separate from the backup jobs |
| `TELEGRAM_BOT_TOKEN` | Bot token from BotFather; secret, Coolify only |
| `WATCHDOG_ADMIN_DISCORD_WEBHOOK` | Admin health-alert Discord webhook; secret, Coolify only |
| `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID` | Optional numeric chat id or `@channel` for admin health alerts |
| `WATCHDOG_POLL_SECS` | `60` |
| `WATCHDOG_DISPATCH_SECS` | `10` |
| `WATCHDOG_HEALTH_SECS` | `60` |
| `PASS_REMINDER_INTERVAL_SECS` | Satellite pass reminder loop interval, default `300`; values below `60` fail startup; also sets the minimum effective reminder lead (`max(configured minutes, interval seconds)`), so `0` alerts on the next run |
| `WATCHDOG_MAX_ATTEMPTS` | `5` |
| `WATCHDOG_INGEST_STALE_SECS` | `3024000` (35 days) |
| `WATCHDOG_INGEST_RUNNING_MAX_SECS` | `86400` (24 hours); longer `RUNNING` ingests alert as stuck |
| `WATCHDOG_INGEST_SOURCES` | `RRL,RADIOLINK,PWP,BROADCAST_RADIO,BROADCAST_TV,AMATEUR,GSM,AIRPORT,REGISTRY,PKP`; set `WATCHDOG_INGEST_SOURCES=none` to disable ingest monitoring |
| `RUST_LOG` | `info` |

Use the limited `rf_watchdog` URL, never the `rf_owner` migration credentials.
The watchdog has DML access only to `watchdogs`, `alert_events`, and
`alert_scan_state`. It reads `worker_heartbeats`, `station_history`,
`station_channel_state_history`, `live_repeater_history`, `live_repeaters`,
`ingest_runs`, `stations`, and `satellites` (SELECT only for pass reminders;
TLE lines are never returned or logged); it can read/update/delete
`push_subscriptions` (delivery stats and stale-endpoint cleanup) but never
`INSERT`. It has no write access to those tables, to the `*_state_history`
tables, to `users`, `sessions`, or `watchdog_feed_tokens`.
`TELEGRAM_BOT_TOKEN`, `WATCHDOG_ADMIN_DISCORD_WEBHOOK`, and
`WEBPUSH_VAPID_PRIVATE_KEY` are secrets; keep them in Coolify and never in the
repository or build logs. If no admin channel is configured, the health loop
logs a warning and continues. Telegram delivery needs both
`TELEGRAM_BOT_TOKEN` and a numeric/`@channel` target on the watchdog. WebPush
watchdogs have no endpoint; the bot loads the owner's subscriptions, re-checks
the push-service allowlist, encrypts the JSON payload, signs with VAPID, and
deletes 404/410 subscriptions. Each user may register at most 10 subscriptions,
and the frontend must be served over HTTPS for the browser Push API.

The health loop checks the newest `ingest_runs` row for every source in
`WATCHDOG_INGEST_SOURCES`. It alerts the admin channel when a source has no run,
its newest run is `FAILED`, its newest successful run is older than
`WATCHDOG_INGEST_STALE_SECS` (35 days by default), or a `RUNNING` run has been
in progress longer than `WATCHDOG_INGEST_RUNNING_MAX_SECS` (24 hours by
default). A `RUNNING` run within that limit is treated as healthy, so a normal
long ingest does not alert. Ingest alerts use the same transition semantics as
API and worker alerts, so a source that stays failed, stale, or stuck is
reported once, and recovery is reported once. Set
`WATCHDOG_INGEST_SOURCES=none` to disable ingest staleness monitoring; the
health pass then skips the `ingest_runs` query. Health state is in memory, so a
watchdog restart re-alerts once for every source that is still unhealthy when
the new process starts.

Set `RF_ENV=production` on this resource. Startup then rejects an empty
`PUBLIC_BASE_URL`, the `http://localhost:5173` default, any non-`https://`
origin, and any localhost, loopback, or private host, so alert deep links
always point at the public HTTPS frontend. An explicitly empty `RF_ENV=` is
rejected instead of silently selecting development defaults.

#### Dead-man switch and external monitoring

The watchdog **cannot alert anyone about its own death**. If the process
crashes or the whole Coolify host disappears, no health transition or dead-man
ping is sent, so the external dead-man switch is the only signal that the
watchdog itself stopped. A database outage inside a still-running watchdog is
different: the health pass returns an error and admin delivery may fail while
the database is unreachable, but the process still pings the dead-man switch
because it is alive. Do not describe a database outage as a dead-man failure;
the two need different operator responses. Use an external
monitor that is independent of the watchdog process and the host:

1. Create one check per watchdog, for example in hosted
   [Healthchecks.io](https://healthchecks.io/) or a self-hosted
   [Uptime Kuma](https://github.com/louislam/uptime-kuma) push monitor.
2. Set its period to `WATCHDOG_HEALTH_SECS` (60 s by default) and its grace to
   at least two intervals plus a minute.
3. Put the ping URL in the watchdog's `WATCHDOG_HEALTHCHECK_URL` (a Coolify
   secret if the URL embeds a token). The watchdog sends a `GET` with a 5 s
   timeout after every completed health pass, including a pass that hit a
   handled database error; ping failures only log a warning.
4. Point the monitor's alert channel at a human who is not the watchdog's own
   Discord/Telegram channel. Verify the runbook by stopping the watchdog
   briefly during a maintenance window and confirming the monitor alerts.
5. Pause or silence the monitor during a planned shutdown or deploy, then
   re-enable it when the new process is running; otherwise the monitor alerts
   on the expected gap. Health transition state is in memory, so after a
   restart the first unhealthy observation (and the later recovery) alerts
   again even if the previous process already reported it.
6. The watchdog never logs the healthcheck URL, so a token in that URL stays
   out of logs.

Do not reuse the watchdog healthcheck for backups: each backup job has its own
ping URL (see [Backups](#backups)), so one monitor alerts when the watchdog
stops and another when a backup stops running.

The dispatcher retries transient delivery failures on the **1 min, 5 min,
15 min, 1 h, 6 h** schedule, makes up to 5 retries, and marks an alert `FAILED`
on the next failed delivery. Discord 429 responses honor `retry_after`; 4xx
responses are permanent failures. `SENT` alerts older than 30 days and
`FAILED`/`SKIPPED` alerts older than 90 days are pruned daily; `PENDING`
alerts are never pruned.

### Deployment and first run

1. Run the migration job and confirm it exits `0`.
2. Deploy the watchdog resource through the workflow and watch the container
   logs for the first matcher, dispatcher, health, and maintenance passes.
3. Confirm the scan-state cursors exist:

   ```bash
   psql "$DATABASE_URL" -c \
     "SELECT stream, last_id, updated_at FROM alert_scan_state ORDER BY stream;"
   ```

4. Open `/watchdogs`, create a watchdog pointing at a **test** Discord channel or
   Telegram chat, press **Testuj**, and confirm
   **Testowy alert zakolejkowany.** The event appears in the page's recent
   alerts table and in `/admin/alerts`.
5. Confirm the test message actually arrives, then delete the test watchdog or
   keep it as an operations canary.

There is no in-binary scheduler: `run` is the service and loops on its
configured intervals. Deploy a new image through the workflow after reviewing
the commit; do not enable Coolify auto-deploy or preview deployments.

### Watchdog post-deploy checks

```bash
# Alert counts by delivery state; PENDING should normally drain within seconds.
psql "$DATABASE_URL" -c \
  "SELECT status, count(*) FROM alert_events GROUP BY 1 ORDER BY 1;"

# Matcher cursors advance as history rows arrive.
psql "$DATABASE_URL" -c \
  "SELECT stream, last_id, updated_at FROM alert_scan_state ORDER BY stream;"

# Watchdog list for the authenticated admin (200, never exposes other users'
# endpoints).
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/watchdogs
```

Use the cookie jar created in [Post-deploy checks](#post-deploy-checks).
In the UI, open `/watchdogs` and confirm the seeded/test watchdog and recent
alerts render, then open `/admin/alerts` and confirm the outbox status filter
works. If alerts stay `PENDING`, check the dispatcher logs for the endpoint
status; if they are `FAILED`, fix the webhook or bot token and queue a new test
alert. A watchdog whose target is masked belongs to another user; only the
owner sees the full endpoint.

## Backups

Three different durability rules apply:

- **PostGIS — back up automatically.** `deploy/backup/backup-postgis.sh` runs
  `pg_dump --format=custom --no-owner --schema=public --no-tablespaces
  --lock-wait-timeout` as `rf_backup`, verifies the object, appends one
  terminal `backup_runs` SUCCESS/FAILED status row, and optionally pings a
  healthcheck. Uploads request a full-object `--checksum-algorithm CRC32`;
  the object is read back with `head-object --checksum-mode ENABLED` and
  compared with the local dump by `ContentLength` and, when present, a
  comparable full-object CRC32 or SHA-256 checksum. Composite multipart
  (`...-N`) checksums are skipped. An endpoint that rejects the checksum header
  falls back to a plain upload with
  `AWS_REQUEST_CHECKSUM_CALCULATION=when_required` and
  `AWS_RESPONSE_CHECKSUM_VALIDATION=when_required`, so AWS CLI v2 sends no
  default checksum headers. An endpoint that rejects `--checksum-mode` gets one
  plain-HEAD fallback and a size-only warning. Local targets are written
  through a temporary file and renamed atomically. It is packaged in
  `deploy/backup/Dockerfile`, based on the pinned
  `postgres:18.7@sha256:64c8b0d31e4ab6ea665e8426ea406a94bf52de3c05b3a4a8bf713704eefa9328`
  client, so `pg_dump`/`pg_restore` match the production server. A host without
  that client falls back to the digest-pinned `postgis/postgis:18-3.7` image
  used by production (the same digest recorded above and in
  `docker-compose.yml`). Do not run an older client against PostgreSQL 18.
- **SeaweedFS — back up automatically.** `deploy/backup/backup-seaweedfs.sh`
  archives the data volume and appends one terminal `backup_runs`
  SUCCESS/FAILED status row. Raw snapshots cannot always be re-downloaded from
  the publisher, so keep them for as long as the derived data is retained.
- **Redis — do not back up.** It is cache only; a restart is a cold cache, not
  data loss.

### Host scheduler (required)

Do not create a Coolify scheduled task for the backup image. Coolify scheduled
tasks run inside a container that is already running; a one-shot backup
container exits after the upload and the next task fails with
`No containers running`, silently stopping backups. Run the image from **host
systemd timers** that start a fresh `docker run --rm` container on every run.
Exact units, timers, env-file templates, log/alert behavior, and release checks
are in [`deploy/scheduler/`](../deploy/scheduler/README.md).

Create a dedicated Coolify **Docker image application** (`rf-backup`) for the
CI-built backup image, separately from the API and migration jobs. It is
image-only and stays stopped; Coolify does not build it:

- **Type:** Docker image application (`rf-backup`); image only, stays stopped.
- **Image:** `ghcr.io/kubaeror/rf-platform/backup:sha-<commit>` (CI-built; see
  [Converting a Git application to a Docker image](#converting-a-git-application-to-a-docker-image)).
- **CI Dockerfile:** `deploy/backup/Dockerfile`; Coolify does not build it.
- **Ports/domains:** none
- **Restart policy:** no restart; the resource only supplies the image
- **Deployment:** manual deployments only
- **Backup database role:** `BACKUP_DATABASE_URL` must use `rf_backup`; the
  script refuses any other role. Never give the backup resource the owner URL
  or a runtime role.

On the host, pull the CI-built images, give them the local tags the units use,
and install the units. Log in to GHCR once with a `read:packages` token if the
host does not already have credentials:

```bash
docker pull ghcr.io/kubaeror/rf-platform/backup:sha-<commit>
docker tag ghcr.io/kubaeror/rf-platform/backup:sha-<commit> rf-backup
docker pull ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit>
docker tag ghcr.io/kubaeror/rf-platform/ingestor:sha-<commit> rf-ingestor
docker network ls | grep -i coolify   # use the real name in the units
sudo ./deploy/scheduler/install.sh
sudo systemctl enable --now \
  rf-backup-postgis.timer rf-backup-seaweedfs.timer rf-ingest-monthly.timer
```

The optional `COOLIFY_APP_BACKUP_UUID` deploy variable only patches the
image-only Coolify application; it does not update the host tag. Repeat the
pull and tag after each backup release on every host that runs the timers.

PostGIS and SeaweedFS run daily at **02:00 UTC** and **02:30 UTC**; ingestion
runs on the **first day of the month at 04:00 UTC**. The timers are
`Persistent=true`, so a job missed during host downtime runs once after boot.
Each job logs to the journal under its own `SyslogIdentifier`
(`rf-backup-postgis`, `rf-backup-seaweedfs`, `rf-ingest-monthly`):

```bash
journalctl -u rf-backup-postgis.service -n 200 --no-pager
journalctl -u rf-backup-seaweedfs.service -n 200 --no-pager
```

`OnFailure=rf-job-failure@%N.service` posts a failure to the operator webhook
configured in `/etc/rf/alert.env`. Healthcheck pings are the separate
missed-run alert: each backup job has its own `BACKUP_HEALTHCHECK_URL`, and the
script pings only after a verified upload. A failed ping is warning-only
because the backup itself already succeeded; the external monitor decides
whether a missing ping is an alert.

Environment files live at `/etc/rf/backup-postgis.env`,
`/etc/rf/backup-seaweedfs.env`, and `/etc/rf/ingest.env`, are mode 0600, and
are passed to Docker with `--env-file`. Secrets are never written into a unit
`ExecStart` line. **Both** backup env files must contain
`BACKUP_DATABASE_URL` with the same `rf_backup` URL: PostGIS uses it for
`pg_dump` and its status row, and SeaweedFS uses it only to append its
`backup_runs` status row (omitting it leaves “Backup SeaweedFS” at “Brak
zapisu backupu” and its gauge at `0`). Copy the templates from
[`deploy/scheduler/env/`](../deploy/scheduler/env/):

| Key | Value |
| --- | --- |
| `BACKUP_DATABASE_URL` | `postgres://rf_backup:<password>@<postgis-service>:5432/rf_platform` in both `/etc/rf/backup-postgis.env` and `/etc/rf/backup-seaweedfs.env` |
| `BACKUP_S3_ENDPOINT` | `https://<off-host-s3-endpoint>` |
| `BACKUP_S3_REGION` | Region for the backup bucket; `AWS_DEFAULT_REGION` also works |
| `BACKUP_S3_BUCKET` | `rf-backups` (a bucket separate from `rf-raw`) |
| `BACKUP_S3_PREFIX` | `postgis` for the PostGIS job, `seaweedfs` for the archive job |
| `BACKUP_LOCK_WAIT_TIMEOUT` | `pg_dump` lock wait before failing, default `60s` |
| `BACKUP_HEALTHCHECK_URL` | One URL per backup job for the external monitor; never reuse the PostGIS URL for SeaweedFS |
| `AWS_ACCESS_KEY_ID` | Dedicated access key limited to the backup bucket |
| `AWS_SECRET_ACCESS_KEY` | Dedicated secret for the backup bucket; never committed |
| `BACKUP_LOCAL_DIR` | Leave unset in production; local/CI only |

The backup bucket must live off the Coolify host, under separate credentials
from `rf-raw`, so losing the server does not lose both copies and the raw and
backup retention policies remain independent. `BACKUP_DATABASE_URL` is split
into scoped `PG*` variables by `deploy/backup/lib-db.sh` (a synced copy of
`scripts/lib-db.sh`); `python3` parses the URL and the password is never placed
in `pg_dump` argv or a log line. The scripts require the password in the URL
and export it as `PGPASSWORD`; a mode-0600 `PGPASSFILE` cannot replace the URL
because the role password is part of `BACKUP_DATABASE_URL`. The same `rf_backup`
connection also appends the one terminal `backup_runs` row per run via
`deploy/backup/lib-status.sh` (the image includes `psql` and the helper):
`SUCCESS` only after the local write or S3 upload+verification with the
measured archive size, or `FAILED` with a bounded URL/password-redacted error
(≤ 1000 chars) while still exiting non-zero. Recording errors warn and never
change the backup exit status (fail-open), and `BACKUP_DATABASE_URL`/passwords
are never logged. `/admin/slo` shows the latest SUCCESS per kind (24 h RPO,
stale after 26 h = `93600` s), ten recent runs, and “Brak zapisu backupu” when
no successful row exists; `rf_backup_last_success_timestamp_seconds{kind}`
feeds the `RfBackupLastSuccessStale` alert (`0` when a kind has never
succeeded).

The SeaweedFS unit runs the same image with
`--entrypoint /usr/local/bin/backup-seaweedfs.sh` and bind-mounts a **quiesced
snapshot** at `/data` read-only. `backup-seaweedfs.sh` uses
`tar -C "$SEAWEEDFS_DATA_DIR" -czf ... .` and uploads
`seaweedfs-YYYY-MM-DD.tgz`. Before the 02:30 UTC run, refresh
`/srv/seaweedfs-snapshot` from an atomic volume/filesystem snapshot, or stop
SeaweedFS and copy the data directory. A tar of a live volume is **not** a
consistent snapshot; do not point the unit at live `/data`. The script refuses
an empty or mis-mounted directory before creating the archive or pinging the
healthcheck, so a missing snapshot is a visible failure, not a silent empty
backup. Its upload also requests CRC32 and is read back with
`head-object --checksum-mode ENABLED`; it is compared with the local archive by
`ContentLength` and any comparable full-object SHA-256/CRC32 checksum
(composite multipart checksums are skipped). The checksum-header and
checksum-mode fallbacks are the same as the PostGIS job; a local target is
written through a temporary file and renamed atomically.

After installing or changing the timers, prove a manual run produces data:

```bash
sudo systemctl start rf-backup-postgis.service
sudo systemctl start rf-backup-seaweedfs.service
journalctl -u rf-backup-postgis.service -n 50 --no-pager
journalctl -u rf-backup-seaweedfs.service -n 50 --no-pager

aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$BACKUP_S3_REGION" \
  s3api head-object --bucket rf-backups --checksum-mode ENABLED --output json \
  --key "postgis/rf-postgis-$(date -u +%F).dump"
aws --endpoint-url "$BACKUP_S3_ENDPOINT" --region "$BACKUP_S3_REGION" \
  s3api head-object --bucket rf-backups --checksum-mode ENABLED --output json \
  --key "seaweedfs/seaweedfs-$(date -u +%F).tgz"
```

The release check passes only when both objects exist with today's UTC date. A
timer that only shows `active` has not proved that the job writes anything.
After a manual run, confirm the append-only status rows too (for example
`SELECT backup_kind, status, finished_at, size_bytes, error FROM backup_runs
ORDER BY id DESC LIMIT 4;` as the owner), and check `/admin/slo` renders the
backup cards and recent-runs table without stale badges after a fresh run.
See [`deploy/scheduler/README.md`](../deploy/scheduler/README.md) for the full
log, alert, snapshot, and ingestion release-check procedure.

### Retention and monitoring

Keep **14 daily copies plus one monthly copy** per data set:

- Daily PostGIS objects are `postgis/rf-postgis-YYYY-MM-DD.dump`; daily
  SeaweedFS objects are `seaweedfs/seaweedfs-YYYY-MM-DD.tgz`.
- Copy the first-of-month object to `postgis-monthly/` and
  `seaweedfs-monthly/` with a monthly scheduled command, for example:

  ```bash
  aws --endpoint-url "$BACKUP_S3_ENDPOINT" s3 cp \
    "s3://$BACKUP_S3_BUCKET/postgis/rf-postgis-$(date -u +%Y-%m-01).dump" \
    "s3://$BACKUP_S3_BUCKET/postgis-monthly/rf-postgis-$(date -u +%Y-%m-01).dump"
  aws --endpoint-url "$BACKUP_S3_ENDPOINT" s3 cp \
    "s3://$BACKUP_S3_BUCKET/seaweedfs/seaweedfs-$(date -u +%Y-%m-01).tgz" \
    "s3://$BACKUP_S3_BUCKET/seaweedfs-monthly/seaweedfs-$(date -u +%Y-%m-01).tgz"
  ```

- Apply an S3 lifecycle policy (if the provider supports lifecycle rules) or
  an equivalent scheduled prune. Example configuration:

  ```json
  {
    "Rules": [
      {"ID": "expire-daily-postgis", "Filter": {"Prefix": "postgis/"}, "Status": "Enabled", "Expiration": {"Days": 14}},
      {"ID": "expire-monthly-postgis", "Filter": {"Prefix": "postgis-monthly/"}, "Status": "Enabled", "Expiration": {"Days": 400}},
      {"ID": "expire-daily-seaweedfs", "Filter": {"Prefix": "seaweedfs/"}, "Status": "Enabled", "Expiration": {"Days": 14}},
      {"ID": "expire-monthly-seaweedfs", "Filter": {"Prefix": "seaweedfs-monthly/"}, "Status": "Enabled", "Expiration": {"Days": 400}}
    ]
  }
  ```

  ```bash
  aws --endpoint-url "$BACKUP_S3_ENDPOINT" s3api \
    put-bucket-lifecycle-configuration --bucket "$BACKUP_S3_BUCKET" \
    --lifecycle-configuration file:///tmp/rf-backups-lifecycle.json
  ```

- Alert on missed backups through the **separate** `BACKUP_HEALTHCHECK_URL` on
  each resource: the scripts ping only after a verified upload, and each
  external monitor alerts when its own ping stops. Also spot-check object
  timestamps after deploy or schedule changes.

### Restore drill

Run this **quarterly** and after any backup tooling change. Do it in the
[staging project](#staging) or another isolated PostgreSQL 18 cluster, never
on the production cluster: `bootstrap-db-roles.sh` sets role passwords
cluster-wide (grants are scoped to the current database), so drill passwords
would overwrite the production role passwords. Restore into an empty scratch
database, never over production, and
keep `rf_owner` (or another DDL/owner role) out of runtime resources. The full
checklist, roles, evidence, SeaweedFS procedure, and failure handling are in
[`docs/runbooks/restore-drill.md`](../docs/runbooks/restore-drill.md); the
short version is below.

```bash
# Create an empty scratch database with the owner role on the staging cluster.
# Supply the password through the environment or a mode-0600 PGPASSFILE, not a
# URL argument.
export PGHOST='<staging-postgis-service>'
export PGPORT=5432
export PGUSER=rf_owner
export PGDATABASE=postgres
export PGPASSFILE=/run/secrets/rf-owner.pgpass
# Parameterize the name; the date-stamped default keeps drills from colliding.
export DRILL_DB="${DRILL_DB:-rf_restore_drill_$(date -u +%Y%m%d)}"
psql -v ON_ERROR_STOP=1 -c "CREATE DATABASE \"$DRILL_DB\""

# Run the restore from the repository checkout so the checks are available.
# Read the password from the secret store; do not type it into the shell.
export RESTORE_DATABASE_URL="postgres://rf_owner:$(cat /run/secrets/rf-owner-password)@<staging-postgis-service>:5432/$DRILL_DB"
export OWNER_DATABASE_URL="$RESTORE_DATABASE_URL"
export RESTORE_SOURCE='s3://rf-backups/postgis/rf-postgis-<date>.dump'
export RESTORE_CONFIRM=restore
export RESTORE_CHECK_DIR="$PWD/scripts"
export BACKUP_S3_ENDPOINT='https://<off-host-s3-endpoint>'
export BACKUP_S3_REGION='<region>'
./deploy/backup/restore-postgis.sh

# The restore target is now the only database these role operations touch.
./scripts/bootstrap-db-roles.sh
./scripts/check-db-roles.sh

# Clean up the scratch database when the drill is recorded.
PGDATABASE=postgres psql -v ON_ERROR_STOP=1 \
  -c "DROP DATABASE \"$DRILL_DB\" WITH (FORCE)"
```

`/run/secrets/rf-owner-password` and `/run/secrets/rf-owner.pgpass` are the same
staging-only `rf_owner` secret in two formats: the raw password is read only to
build `RESTORE_DATABASE_URL`, and the pgpass file lets `psql` authenticate
without a password in argv. Create both, mode 0600, from the staging secret
manager. Never use the production owner password for a drill.

For a restore drill, both `RESTORE_DATABASE_URL` and `OWNER_DATABASE_URL`
name the drill database. When seeding staging from a sanitized dump, both must
name the **staging target** instead; see
[Sanitizing the staging seed](#sanitizing-the-staging-seed). Never leave
`OWNER_DATABASE_URL` on a scratch or sanitization database while running the
bootstrap: role passwords are cluster-wide.

`restore-postgis.sh` requires `RESTORE_CONFIRM=restore`, refuses a target that
already contains user tables unless `RESTORE_ALLOW_NONEMPTY=1` is set, creates
the `postgis`, `pg_trgm`, and `unaccent` extensions, restores with
`pg_restore --clean --if-exists --no-owner --no-acl --exit-on-error`, then runs
`scripts/check-schema.sql` and `scripts/check-constraints.sql`. Both must pass;
record the dump date, restore duration, and any manual steps in the drill log.
The restore deliberately skips ACLs; run `scripts/bootstrap-db-roles.sh` to
create the roles and converge the runtime grants as shown above.

The same drill can run from the backup image. Mount the repository scripts and
set `RESTORE_CHECK_DIR=/app/scripts`; the image already contains `pg_restore`,
`psql`, `python3`, and the AWS CLI:

```bash
docker run --rm --network host --entrypoint /usr/local/bin/restore-postgis.sh \
  -e RESTORE_DATABASE_URL -e RESTORE_SOURCE -e RESTORE_CONFIRM -e RESTORE_CHECK_DIR \
  -e BACKUP_S3_ENDPOINT -e BACKUP_S3_REGION -e AWS_ACCESS_KEY_ID -e AWS_SECRET_ACCESS_KEY \
  -v "$PWD/scripts:/app/scripts:ro" rf-backup
```

Restore SeaweedFS by stopping the service (or taking an atomic volume
snapshot), unpacking the archive into an empty scratch data directory
(`tar -C "$SEAWEEDFS_DATA_DIR" -xzf seaweedfs-YYYY-MM-DD.tgz`), starting a
disposable SeaweedFS instance from that directory, and comparing one raw
object's SHA-256 through its S3 API with the source. Run the scratch container
with `--user "$(id -u):$(id -g)"` so the extracted files stay owned by the
drill user, and publish it only on loopback. On success, remove the scratch
container, the extracted `SEAWEEDFS_DATA_DIR`, and the downloaded archive; the
data directory holds production raw snapshots and must not survive the drill.
Never unpack over a live data directory, never start the scratch instance on
the production network, and never tar a live volume. The full procedure is in
the [restore drill runbook](../docs/runbooks/restore-drill.md).

**RPO/RTO:** the daily schedule gives a 24 h RPO for both PostGIS and
SeaweedFS. The RTO target is under 4 h for each, including the schema and
constraint checks; verify the measured time in the quarterly drill. A quarterly
drill that has not run is a finding, not a pass.

Store backup credentials in the host scheduler's mode-0600
`/etc/rf/backup-*.env` files (or an injected secret manager), never in the
repository. Do not reuse the ingestor's S3 credentials, the owner database URL,
or the local development values from `.env.example`.

## Staging

Staging is the rehearsal for production. It is a **separate Coolify project**
(preferably on a separate host) and never shares production resources,
secrets, volumes, or data. It is not public and it receives no production
traffic.

- **Separate project and resources:** create `rf-platform-staging` as its own
  Coolify project with its own PostGIS, Redis, SeaweedFS, backup bucket/prefix,
  domains, and environment variables. If staging must share a host, give it
  separate volumes, networks, database names, and credentials; still keep it a
  separate project. Never point staging at the production database, Redis,
  `rf-raw` bucket, or production backup prefix.
- **Same image digests and migrations:** deploy the exact `sha-<commit>` tags
  that CI published from the commit that passed on `Master`. A `v*` tag push
  promotes the same SHA manifest to the release tag without rebuilding it, and
  production uses the digest recorded by the successful `Master` run that
  staging deployed, so staging and production resolve to the same digest. The
  staging and production Coolify applications pull the same GHCR images; do not
  rebuild on a host or in Coolify. Use the same migration job (`sqlx migrate run
  --source /app/migrations`) and `scripts/bootstrap-db-roles.sh` +
  `scripts/check-db-roles.sh` sequence as production. Record the commit SHA and
  all seven image digests for the release. Do not build a staging-only image,
  hand-edit schema, use `:latest`, or skip the migration job. Staging may be
  ahead of production only by the one commit being promoted.
- **Deployment path:** staging is deployed by the `deploy-staging` job after
  `images` succeeds on `Master`; production is deployed by
  `deploy-production` after `promote` succeeds on the tag. Both can also be run
  by hand with `scripts/coolify-deploy.sh` and the matching environment values.
  Coolify's own **Manual deployments only** setting stays selected, and
  auto-deploy, Git webhooks, and preview deployments stay disabled. Never point
  a deploy at a branch head that moved after review.
- **Sanitized recent backup:** never restore a raw production dump directly
  into staging. Restore it into a restricted, owner-only scratch database,
  sanitize it there, dump that sanitized database, and restore only the
  sanitized dump into staging. The scratch restore still contains production
  data until it is sanitized and must be destroyed before staging receives
  traffic; see
  [Sanitizing the staging seed](#sanitizing-the-staging-seed). Do not copy
  `rf-raw`; use an empty staging bucket or synthetic fixtures. Rotate every
  staging credential and never reuse production passwords, Discord webhooks,
  Telegram bot tokens, or S3 keys.
- **Staging admin credentials:** create the first staging admin with
  `STAGING_ADMIN_PASSWORD`, sourced from the staging secret manager or the
  mode-0600 file `/run/secrets/staging-admin-password`, and fed through
  `api-server admin create --password-stdin`. It is a staging-only value and
  must never be reused from production. See
  [Sanitizing the staging seed](#sanitizing-the-staging-seed).
- **Non-public access:** do not attach a public production domain. Reach
  staging through a VPN/Tailscale/allowlist, or put Traefik Basic Auth in front
  of the whole staging host. Basic Auth must sit behind TLS: use
  `COOKIE_SECURE=true`, `RF_ENV=production`, `WEBSDR_ALLOW_PRIVATE=false`, and
  an `https://` `PUBLIC_BASE_URL` so the staging deployment exercises the same
  fail-closed guards as production. Do not use the production hostname or
  certificate, and do not publish the API port.
  The deploy health checks require `API_PUBLIC_URL` and `FRONTEND_PUBLIC_URL`
  to be reachable from the GitHub-hosted runner and to return `200`. If Basic
  Auth or a VPN-only allowlist blocks the runner, provide an unauthenticated
  health-check route for `/` and `/ready` (or run the deploy job on a runner
  inside the network) and point the variables at it; otherwise `deploy-staging`
  fails its health gate even when the containers are healthy.
- **Promotion gate before production:** run every item below on staging and
  record the result in the release ticket; deploy only the same SHA to
  production:
  1. The migration job exits `0`; `bootstrap-db-roles.sh` and
     `check-db-roles.sh` pass.
  2. `/health` returns `200` and `/ready` returns
     `{"status":"ready","db":"ok","redis":"ok"}`.
  3. `scripts/role-smoke.sh` passes with the staging `RF_API_DATABASE_URL`,
     `REDIS_URL`, and `API_SERVER_BIN`.
  4. The authenticated post-deploy checks in
     [Post-deploy checks](#post-deploy-checks) pass: login, station tile,
     scan, live summary, watchdog list, and a staging test alert delivered to a
     staging-only channel.
  5. `make frontend-e2e` passes for the same commit. This is a **local**
     end-to-end run, not an end-to-end run against the remote staging
     deployment: the harness deliberately refuses non-local databases, so run
     it on a workstation or in CI against a local restore of the sanitized
     dump. Do not weaken that guard or point it at production. If the harness
     is later extended to accept a staging origin, run the Playwright suite
     there as well.
  6. The staging frontend loads, logs in, and shows the map and live sections
     over HTTPS.
- **Reset:** staging data is disposable. Re-seed from a newer sanitized dump
  before each release or at least monthly; never treat staging as a backup or
  as a source for production recovery.

### Sanitizing the staging seed

The raw production dump contains users, password hashes, sessions, watchdog
targets, community reports, alert bodies, and IP/audit data. Treat it as
production data until it has been sanitized. Never restore it directly into
the staging database.

1. **Restore into a restricted scratch database.** Create a separate database
   such as `rf_sanitize_src` on the staging cluster (or an isolated host). Do
   not deploy an API, live worker, watchdog, or backup resource against it; do
   not grant runtime roles; do not publish a port. Only the drill operator
   connects, over the staging network/VPN. Create an empty scratch target and
   restore the production dump with `deploy/backup/restore-postgis.sh` exactly
   as in the restore drill:

   ```bash
   export PGHOST='<staging-postgis-service>'
   export PGPORT=5432
   export PGUSER=rf_owner
   export PGDATABASE=postgres
   export PGPASSFILE=/run/secrets/rf-owner.pgpass

   # Staging cluster only. Recreate the scratch database so it is empty.
   psql -v ON_ERROR_STOP=1 \
     -c 'DROP DATABASE IF EXISTS rf_sanitize_src WITH (FORCE)'
   psql -v ON_ERROR_STOP=1 -c 'CREATE DATABASE rf_sanitize_src'

   export RESTORE_DATABASE_URL="postgres://rf_owner:$(cat /run/secrets/rf-owner-password)@<staging-postgis-service>:5432/rf_sanitize_src"
   export RESTORE_SOURCE='s3://rf-backups/postgis/rf-postgis-<date>.dump'
   export RESTORE_CONFIRM=restore
   export RESTORE_CHECK_DIR="$PWD/scripts"
   ./deploy/backup/restore-postgis.sh
   ```

   `RESTORE_DATABASE_URL` points at the scratch database, not staging. The
   restore script refuses a non-empty target unless `RESTORE_ALLOW_NONEMPTY=1`
   is set, so always recreate the scratch database before restoring.
   `/run/secrets/rf-owner-password` and `/run/secrets/rf-owner.pgpass` are the
   same staging-only `rf_owner` secret in two formats: the raw password builds
   `RESTORE_DATABASE_URL`, and the pgpass file authenticates direct `psql`.
   Create both, mode 0600, from the staging secret manager; never use the
   production owner password for sanitization.
2. **Sanitize in the scratch database.** Use the owner role, `PG*` variables,
   and a mode-0600 `PGPASSFILE`; do not put the owner password in `psql` argv:

   ```sql
   BEGIN;
   TRUNCATE sessions, alert_events, watchdogs, report_votes,
            community_reports, users
     RESTART IDENTITY CASCADE;
   UPDATE ingest_runs SET error = NULL WHERE error IS NOT NULL;
   COMMIT;
   ```

   `TRUNCATE users ... CASCADE` follows every foreign key that references
   `users`. That reaches `sessions`, `watchdogs`, `alert_events`,
   `report_votes`, `community_reports`, and `web_sdr_receivers.created_by`;
   `web_sdr_checks` is then emptied through its reference to
   `web_sdr_receivers`. The `web_sdr_receivers.notes` field therefore ceases to
   exist as a separate review item. This is intentional: receiver notes and
   ownership, user accounts, sessions, watchdog endpoints, community reports,
   and alert bodies are operator data. Re-seed synthetic or staging-only WebSDR
   rows if the staging test needs a non-empty receiver list. The only remaining
   operational free-text field was `ingest_runs.error`; it is nulled above.
3. **Dump only the sanitized database.** Use the pinned PostgreSQL 18 client
   (`postgres:18.7`, as in `deploy/backup`) and `PG*` variables:

   ```bash
   PGHOST='<staging-postgis-service>' PGPORT=5432 \
   PGDATABASE=rf_sanitize_src PGUSER=rf_owner \
   PGPASSFILE=/run/secrets/rf-owner.pgpass \
     pg_dump --format=custom --no-owner --schema=public \
       --file=/tmp/rf-staging-sanitized.dump
   ```

   Do not use an older `pg_dump` against PostgreSQL 18. The sanitized dump has
   no users, sessions, watchdog targets, reports, alert bodies, or WebSDR
   ownership.
4. **Restore only the sanitized dump into staging.** Create or verify an empty
   staging target database, then point **both** `RESTORE_DATABASE_URL` and
   `OWNER_DATABASE_URL` at that staging target. Do not leave
   `OWNER_DATABASE_URL` on the scratch database: bootstrap would set the
   staging role passwords on the wrong database.

   ```bash
   export PGHOST='<staging-postgis-service>'
   export PGPORT=5432
   export PGUSER=rf_owner
   export PGDATABASE=postgres
   export PGPASSFILE=/run/secrets/rf-owner.pgpass

   # Staging target only. Recreate it empty for this seed.
   psql -v ON_ERROR_STOP=1 \
     -c 'DROP DATABASE IF EXISTS rf_staging WITH (FORCE)'
   psql -v ON_ERROR_STOP=1 -c 'CREATE DATABASE rf_staging'

   export STAGING_DB=rf_staging
   export STAGING_OWNER_URL="postgres://rf_owner:$(cat /run/secrets/rf-owner-password)@<staging-postgis-service>:5432/$STAGING_DB"
   export RESTORE_DATABASE_URL="$STAGING_OWNER_URL"
   export OWNER_DATABASE_URL="$STAGING_OWNER_URL"
   export RESTORE_SOURCE=/tmp/rf-staging-sanitized.dump
   export RESTORE_CONFIRM=restore
   export RESTORE_CHECK_DIR="$PWD/scripts"

   # bootstrap-db-roles.sh and check-db-roles.sh read the nine role passwords
   # from the environment. These must be the staging-only secrets, never the
   # production values.
   export RF_API_PASSWORD='<staging-rf_api-password>'
   export RF_INGESTOR_PASSWORD='<staging-rf_ingestor-password>'
   export RF_LIVE_PASSWORD='<staging-rf_live-password>'
   export RF_WATCHDOG_PASSWORD='<staging-rf_watchdog-password>'
   export RF_BACKUP_PASSWORD='<staging-rf_backup-password>'
   export RF_MAINT_PASSWORD='<staging-rf_maint-password>'
   export RF_BTS_MATCHER_PASSWORD='<staging-rf_bts_matcher-password>'
   export RF_WORKER_PASSWORD='<staging-rf_worker-password>'
   export RF_NETWORK_WORKER_PASSWORD='<staging-rf_network_worker-password>'

   ./deploy/backup/restore-postgis.sh
   ./scripts/bootstrap-db-roles.sh
   ./scripts/check-db-roles.sh
   ```

   Both URLs now name `rf_staging`, not `rf_sanitize_src`. Point the staging
   API, live-workers, ingestor, and watchdog `DATABASE_URL` values at the same
   staging database (each with its own runtime role). Create the staging-only
   admin with the staging `rf_api` URL. `api-server admin create` reads
   `DATABASE_URL`, not `RF_API_DATABASE_URL`, so export both to the same
   staging `rf_api` URL:

   ```bash
   export RF_API_DATABASE_URL="postgres://rf_api:$(cat /run/secrets/rf-api-staging-password)@<staging-postgis-service>:5432/$STAGING_DB"
   # The CLI reads DATABASE_URL; keep it identical to the staging rf_api URL.
   export DATABASE_URL="$RF_API_DATABASE_URL"

   # STAGING_ADMIN_PASSWORD comes from the staging secret manager, or from the
   # mode-0600 file /run/secrets/staging-admin-password. It is a staging-only
   # value: never reuse the production admin password, and never commit it.
   : "${STAGING_ADMIN_PASSWORD:=$(cat /run/secrets/staging-admin-password)}"
   printf '%s\n' "$STAGING_ADMIN_PASSWORD" | \
     api-server admin create --username <staging-admin> --password-stdin
   unset STAGING_ADMIN_PASSWORD
   ```

   `<staging-admin>` is a staging-only account. The password in
   `/run/secrets/rf-api-staging-password` must be the same staging secret
   exported as `RF_API_PASSWORD` for `bootstrap-db-roles.sh`;
   `RF_API_DATABASE_URL` and `DATABASE_URL` must therefore be the same staging
   `rf_api` URL. Never reuse the production `rf_api` password or production
   admin account. The staging admin password is separate from every database
   role password and must not be copied from production.
5. **Destroy the raw copy.** Drop `rf_sanitize_src` with `WITH (FORCE)`,
   delete `/tmp/rf-staging-sanitized.dump` after the staging restore succeeds,
   and confirm no raw dump was copied to object storage or a shared drive.
   Record the sanitization timestamp and the counts of users, sessions,
   watchdogs, reports, alert events, WebSDR receivers, and WebSDR checks
   before and after (the expected counts after are zero).

There is **no fallback that restores a raw production dump directly into
staging**. If a separate restricted scratch database or isolated host cannot be
provided, do not seed staging from production at all: use synthetic fixtures
and an empty staging `rf-raw` bucket until the scratch environment exists. The
sanitized-only rule is mandatory for every staging refresh.

The scratch restore still contains production data until step 2 sanitizes it.
Treat the scratch database, the owner password, and any local raw dump as
production data for that whole window: restrict access to the drill operator
over the staging network/VPN, write no dump to object storage or a shared
drive, and destroy the scratch database and every raw copy in step 5. A
sanitization that is interrupted before step 5 is an incident, not a staging
seed: drop the scratch database, delete the raw dump, and start again.

## Release gates

Do not deploy a commit that has not passed the six required CI checks on an
up-to-date `Master`: `test`, `frontend`, `migrations`, `docker`, `e2e`, and
`audit`. The `backup-restore` job also runs on every push but is not part of the
required branch-protection set.

Deliberately deferred production hardening is tracked, with the reason it is
not a launch blocker and a rough priority, in the
[post-launch backlog](../docs/runbooks/post-launch-backlog.md). Do not silently
implement those items as part of a release fix; promote them into a planned
change with their own review and tests.

`audit` fails on any new Rust vulnerability or production frontend
vulnerability.
The only ignored Rust advisories are the five documented `rustls-webpki 0.102.8`
ones; that crate is pulled in only by an unused `rumqttc` TLS error variant,
while the TLS stack that actually runs is `rustls 0.23` with
`rustls-webpki 0.103.16`.

Apply or refresh the protection from the repository root with an
admin-authenticated `gh`:

```bash
# Print the JSON payload without calling the API.
./scripts/setup-branch-protection.sh --dry-run

# PUT the protection settings to GitHub.
./scripts/setup-branch-protection.sh --apply
```

Then merge only after every required check is green and the branch is current.
CI deploys staging only after the release gates and the `images` job pass;
production waits for the `production` environment approval and never builds
from Git.

## Upgrades and rollback

### Normal upgrade

1. Merge the reviewed commit to `Master` and wait for `test`, `frontend`,
   `migrations`, `backup-restore`, `docker`, `e2e`, and `images` to pass.
2. `deploy-staging` downloads all `image-digest-*` artifacts and verifies the
   five required images it patches (seven when the optional ingestor/backup UUIDs
   are set), then runs `scripts/coolify-deploy.sh` in the order migrate → api
   (with `/ready`) → frontend (with `/`) → live-workers → watchdog. It stops at
   the first failed deployment or health check.
3. Run the [Post-deploy checks](#post-deploy-checks), then tag the commit
   `v<version>`.
4. The tag push runs `promote`, which rescans the SHA image with Trivy,
   requires its digest to match the successful `Master` artifact staging used,
   and then retags those exact manifests with the release tag. It does not
   rebuild. After `promote` succeeds, approve the `production` environment;
   `deploy-production` runs the same script with the `COOLIFY_PROD_*` values
   and `IMAGE_TAG=sha-<commit>`.
5. Record all seven image digests and the `sha-<commit>` tag in the release
   ticket. The release tag and the SHA tag resolve to the same digest.

### Rollback

- Roll back code by deploying the previous `sha-<commit>` tag through the same
  script. With the environment values loaded in the shell (never echo
  `COOLIFY_API_TOKEN`):

  ```bash
  IMAGE_TAG="sha-<previous-commit>" ./scripts/coolify-deploy.sh
  ```

  The script patches and redeploys in the same order; it never builds. The
  previous image is usually still cached in Coolify; otherwise it pulls the
  retained SHA tag from GHCR. Verify the digest before rolling back. The
  rollback still checks `image-digests/<image>.txt`; download the previous
  run's artifacts first, or pass `--skip-digest-verify` only after a manual
  `docker buildx imagetools inspect` of every image.
- A `v*` release tag is a manifest retag of the SHA image, not a separate
  build. Roll back by deploying the previous `sha-<commit>` tag; do not retag a
  release tag onto a different digest.
- The deploy script attempts an automatic API rollback when the API deploy or
  `/ready` gate fails. That is best-effort: confirm the API is back on the
  previous tag and `/ready` recovers before treating the release as rolled
  back.
- Migrations are forward-only. The rollback restores the previous **image**,
  not the previous schema. An older image runs only if it is compatible with
  the schema already applied. If a migration is incompatible, fix forward with
  a new migration and image, or restore the pre-migration PostGIS backup; do
  not edit `_sqlx_migrations` or run a reverse migration.
- Take a PostGIS backup before deploying any commit that adds a migration.
- A failed deploy stops at the first app. Earlier apps keep the new image and
  later apps keep their previous image; fix the cause and re-run from the
  failed step, or roll the earlier apps back.
- The host-run `rf-ingestor` and `rf-backup` tags are not moved by the deploy
  script. Retag them to the previous SHA image if the rollback includes those
  images.

## Post-deploy checks

Run these against the frontend origin (`<host>`). If the frontend is not
deployed yet, substitute the temporary API domain (`<api-host>`) from
[Domains](#domains) and remove that domain once the frontend is live.

```bash
curl -fsS https://<host>/health
curl -fsS https://<host>/ready
```

`/health` returning `{"status":"ok"}` proves the process is up. `/ready`
returning `{"status":"ready","db":"ok","redis":"ok"}` proves PostGIS and Redis
are reachable and that the database has applied at least the migration version
the API binary expects (`EXPECTED_SCHEMA_VERSION`, currently 69). A `503` means
a dependency or its credentials are wrong, or the schema is behind: check the
API logs in Coolify first (an old schema logs the expected and found versions),
then the PostGIS and Redis resources, then confirm the migration job ran
`0041_bts_site_aliases.sql`, `0042_bts_operator_aliases.sql`,
`0043_bts_match_overrides.sql`, `0044_bts_site_events.sql`,
`0045_expansion_time_analytics.sql`, `0046_saved_views_favorites.sql`,
`0047_watchdog_targets.sql`, `0048_watchdog_schedule_digest.sql`,
`0049_watchdog_feed_tokens.sql`, `0050_webpush_subscriptions.sql`,
`0051_realtime_notify.sql`, `0052_admin_audit_log.sql`,
`0053_api_request_log.sql`, `0054_notification_center.sql`, `0055_satellite_pass_watch.sql`, `0056_search_indexes.sql`, `0057_backup_runs.sql`, `0058_feature_flags.sql`, `0059_alert_notify_bounds.sql`, `0060_network_source_gate.sql`, `0061_network_cities.sql`, `0062_network_facilities.sql`, `0063_network_backbone.sql` (schema 63), `0064_worker_runtime_fixes.sql` (schema 64), `0065_worker_roles.sql` (schema 65), `0066_network_worker_spatial_ref.sql` (schema 66), `0067_api_worker_tables_read_only.sql` (schema 67), `0068_api_partial_writes.sql` (schema 68), and `0069_itu_datahub_and_archive_bandwidth.sql` (schema 69).

Then verify the authenticated API with an admin account created above. Export
the credentials from the secret manager rather than typing them into shell
history. Phase D adds no migration and no worker: deploy only `rf-api` and
`rf-frontend` and do not rerun the migration job or restart the worker fleet for
these endpoints.

```bash
COOKIE_JAR=$(mktemp)
trap 'rm -f "$COOKIE_JAR"' EXIT

# 200 + rf_session/rf_csrf cookies.
curl -fsS -c "$COOKIE_JAR" -H 'content-type: application/json' \
  -d "{\"username\":\"$RF_API_USER\",\"password\":\"$RF_API_PASSWORD\"}" \
  https://<host>/api/v1/auth/login

# 200 with the same username.
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/auth/me

# 200 and a non-empty vector tile.
curl -fsS -b "$COOKIE_JAR" -o /tmp/rf-tile.mvt -w '%{http_code}\n' \
  https://<host>/api/v1/map/tiles/stations/0/0/0.mvt
test -s /tmp/rf-tile.mvt

# 200 with a paginated scan result.
curl -fsS -b "$COOKIE_JAR" \
  'https://<host>/api/v1/scan?lat=52.2297&lon=21.0122&radius_km=10'

# 200 with the amateur catalogue; DVRef stays pending with zero rows.
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/amateur/summary

# 200 with PZK points; may be empty before the first PZK run.
curl -fsS -b "$COOKIE_JAR" -o /tmp/rf-amateur-tile.mvt -w '%{http_code}\n' \
  https://<host>/api/v1/map/tiles/amateur_nodes/0/0/0.mvt

# 200 with current maritime data; bathymetry carries the navigation warning.
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/maritime/zones?limit=5
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/maritime/bathymetry?limit=5
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/maritime/habitats?limit=5
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/maritime/human-activities?limit=5

# 200 with a maritime vector tile; may be an empty tile before ingestion.
curl -fsS -b "$COOKIE_JAR" -o /tmp/rf-maritime-tile.mvt -w '%{http_code}\n' \
  https://<host>/api/v1/map/tiles/maritime_zones/0/0/0.mvt

# 200 with the Atlas source catalogue and connected PL probe page; PeeringDB is
# listed on the Wave 6 network catalogs too (no secret consent fields).
curl -fsS -b "$COOKIE_JAR" https://<host>/api/infra/v1/sources
curl -fsS -b "$COOKIE_JAR" 'https://<host>/api/infra/v1/probes?limit=5'
curl -fsS -b "$COOKIE_JAR" https://<host>/api/infra/v1/network/sources
curl -fsS -b "$COOKIE_JAR" 'https://<host>/api/infra/v1/network/cities?limit=5'
curl -fsS -b "$COOKIE_JAR" 'https://<host>/api/v1/analytics/network?limit=5'

# 200 with an Atlas vector tile; may be an empty tile before ingestion.
curl -fsS -b "$COOKIE_JAR" -o /tmp/rf-atlas-tile.mvt -w '%{http_code}\n' \
  https://<host>/api/v1/map/tiles/atlas_probes/0/0/0.mvt

# 200 with the OpenCelliD page for a Poland bbox (empty before ingestion).
curl -fsS -b "$COOKIE_JAR" \
  'https://<host>/api/v1/cell-sites?bbox=14.1,49.0,24.2,54.9&limit=5'

# 200 with an empty cell_sites tile below zoom 10 (zoom-gated by design).
curl -fsS -b "$COOKIE_JAR" -o /tmp/rf-cells-novtile.mvt -w '%{http_code}\n' \
  https://<host>/api/v1/map/tiles/cell_sites/0/0/0.mvt

# 200 with current UKE coverage aggregates (active stations/channels only;
# source-gated worker freshness, no external layers).
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/analytics/coverage

# 200 with the nearby cross-reference for one real station id. Replace
# <station-id> with an active station UUID from /api/v1/stations or the UI.
curl -fsS -b "$COOKIE_JAR" \
  'https://<host>/api/v1/stations/<station-id>/nearby?radius_m=5000&limit=50'

# 200 with live counts by source/status.
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/live/summary

# 200 for a live vector tile (may be an empty tile before ingestion).
curl -fsS -b "$COOKIE_JAR" -o /tmp/rf-live-tile.mvt -w '%{http_code}\n' \
  https://<host>/api/v1/map/tiles/live_repeaters/0/0/0.mvt

# 200 with the caller's watchdogs; target endpoints are masked unless the
# caller owns the row.
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/watchdogs

# 200 with recent alert outbox rows for the caller.
curl -fsS -b "$COOKIE_JAR" https://<host>/api/v1/watchdogs/events
```

Finally open `/admin/workers` and confirm the live worker heartbeats are
recent, then `/map` → **Live** and confirm the four sections render. Open
`/analytics` and confirm the six cards, band/operator/region/freshness tables,
and the empty state when the dataset has no active stations. Open a current
station detail and confirm **W pobliżu** groups/counts, then switch to a
historical snapshot and confirm **Dane bieżące niedostępne dla migawki**.
Open `/open-data` → **Morze**, confirm the five sections and the default-off map
layers render, and check the bathymetry **nie do nawigacji** warning. Open
`/open-data` → **Infrastruktura sieci**, confirm the Atlas table, the `RIPE
Atlas, RIPE NCC` attribution, the terms/non-commercial and approximate-location
notes, and the PeeringDB pointer to `/network`; turn on **RIPE Atlas probes**
and confirm the status-coloured points and popup. Open `/network`, confirm the
tabs/filters/city detail/compare/sources/analytics, attributions, and the
declared self-reported IXP capacity note, and turn on the four default-off
network map layers; confirm `/api/infra/v1/network/*` rejects `as_of` with
`400` and no `raw`/contact/IP fields appear. Open `/bts`, confirm the canonical list,
filters, detail provenance, the estimated-position caveat, and the CC BY-SA
4.0 attribution; above zoom 10 turn on **Stacje bazowe (OpenCelliD)** and
confirm the raw radio-coloured points and popup. Open
`/watchdogs`, confirm the watchdog list and recent alerts render, and queue a
test alert to a test channel; open `/admin/alerts` and confirm the outbox row
appears. A `401` means the login failed or the cookie jar is stale; a `403` on a
state-changing request means the `x-csrf-token` header is missing or does not
match the `rf_csrf` cookie.
