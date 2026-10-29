# Step 6 — Live feeds and watchdogs: design

**Status:** approved in conversation on 2026-10-29; pending builder check.
**Scope:** backend + frontend. Two implementation plans: **6a live feeds** and
**6b watchdogs**.

## Intent

The platform currently knows what the regulators published. Step 6 adds what is
happening now and tells the people who care when it changes:

- Four live sources: BrandMeister, FM Poland, SondeHub, and a curated WebSDR
  receiver list.
- A live map layer and a Live panel for repeaters, radiosondes, and receivers.
- Per-user watchdogs over an area, a TERYT code, or a frequency range, with
  Discord and Telegram delivery.
- Worker heartbeats and an admin status page, plus health notifications from the
  watchdog process.

The platform stays private, invite-only, one-origin, Polish, dark, and
desktop/tablet first. Live data is additive: it never rewrites the regulatory
`stations` / `station_channels` tables and never appears in `as_of` time travel.

## Goals

- Ingest each source at a cadence its operator permits and its data justifies.
- Keep current state plus the minimum history needed for change detection,
  sonde tracks, and watchdog alerts.
- Expose live data through authenticated JSON and MVT endpoints with the same
  auth, CSRF, cache, and error contracts as Step 4/5.
- Show live repeaters, sondes, and WebSDR receivers on the map and in a Live
  panel, with source/status filters and Polish detail popovers.
- Let each authenticated user create watchdogs and receive Discord/Telegram
  alerts for station, channel, and repeater changes that match their filters.
- Show worker health in admin, and send health notifications when the API or a
  worker stops reporting.
- Stay inside the Step 5 performance budgets and the existing deployment model:
  manual Coolify deploys only.

## Non-goals

- WebPush delivery. The schema keeps `WEBPUSH` as a future channel type, but
  6b rejects it with a clear 422 and the UI hides it.
- Alerting on sonde launches/landings or WebSDR availability. They are visible
  live but do not generate watchdog events in Step 6.
- APRS, community reports, DEM/terrain, reference-channel map layers, or any
  new public registration flow.
- Historical time travel for live data. Live layers and the Live panel are
  hidden while `as_of` is set.
- Backfilling live sources before deployment. Live history starts at first run.
- Scraping websdr.org or KiwiSDR directories. The WebSDR list is curated by an
  admin; the worker only checks the configured URLs.
- A general-purpose notification system. Alerts are platform events, not an
  outbound webhook API for arbitrary payloads.

## Anti-goals

- Mixing live repeaters into `stations` and `station_channels`. That would
  pollute regulatory provenance, search, scanner, and time travel.
- Showing a live layer while the map is on a historical date.
- Sending one alert per poll. Alerts are emitted only for meaningful changes,
  with a dedupe key and an outbox.
- Trusting user-supplied URLs blindly. WebSDR URLs and Discord webhooks are
  validated; the worker never fetches an arbitrary URL from an alert.
- Exposing `raw` JSON, webhook URLs, bot tokens, or file hashes in API
  responses or logs.

## Constraints and source facts (verified 2026-10-29)

| Source | Access | Cadence / limits | Data | Licence / attribution |
| --- | --- | --- | --- | --- |
| BrandMeister | `GET https://api.brandmeister.network/v2/device?repeater=true`, public | Cached; do not poll more than once per 15 min | Device list seen in last 30 days: id, callsign, tx/rx MHz, color code, status, lat/lng, city, last_seen, description | Public API; attribute BrandMeister and link |
| FM Poland | `GET http://reflector.fm-poland.pl/api/`, public | Map refreshes every 600 s | `nodes` object: LAT/LONG, TXFREQ/RXFREQ MHz, CTCSS, Mode, Type, Location, Website | Attribute FM Poland and link to fm-poland.pl |
| SondeHub | Presigned MQTT-over-WebSocket URL from `GET https://api.v2.sondehub.org/sondes/websocket` (reader host `ws-reader.v2.sondehub.org`); REST telemetry is rate-limited and must not be polled regularly | Stream; re-fetch the presigned URL on reconnect; backoff | Universal telemetry: serial, datetime, lat/lon/alt, frequency, type, velocities, temp/humidity/pressure | CC BY-SA 2.0; attribute SondeHub |
| WebSDR | No directory scraping. `websdr.org` explicitly forbids automated reuse without permission | Admin-curated list; health check every 5 min | Name, URL, location, bands, online/offline, users | Attribute the receiver operator; link to its URL |

- The existing stack is Rust 1.99.1 / edition 2024, Axum 0.8.9, SQLx 0.9.0,
  PostgreSQL 18 + PostGIS 3.6, Redis, Vite 8 + React 19 + MapLibre 6.
- `api-server` already has session auth, CSRF, `no-store` JSON, MVT ETag/cache
  handling, and admin guards. Step 6 reuses them.
- `station_history` records meaningful station inserts/modifications; the
  `station_state_history` and `station_channel_state_history` tables are
  append-only mirrors used for time travel.
- The frontend shell is lazy-loaded; the map chunk is 288.7 KB gzip and the
  entry is 109.0 KB gzip. Budgets: entry <180 KB, map <500 KB, CSS <60 KB,
  total JS <700 KB.

## Approaches considered

### A. Source-specific live tables + shared alert outbox (chosen)

`live_repeaters`, `live_sondes` + `sonde_positions`, `web_sdr_receivers` +
`web_sdr_checks`, `worker_heartbeats`, and `alert_events`. Each worker owns its
source and writes typed rows; the API exposes typed queries and MVT layers; the
watchdog process matches changes against watchdogs and delivers through an
outbox.

**Why:** typed columns, GiST indexes, precise filters, clear provenance, and a
clean separation from regulatory data. It matches the existing schema style.

**Cost:** more tables and migrations than a generic store; each source needs
its own parser and tests.

### B. One generic `live_entities` table with JSONB

A single current-state table plus a history table, with `source_type`,
`entity_id`, `geom`, `payload`, and `status`.

**Why not:** weak typing, awkward filters (`payload->>'freq'`), harder MVT
properties, and a matcher that must know each source's JSON shape. It saves
tables but not code.

### C. Reuse `stations` / `station_channels` for repeaters

**Why not:** mixes regulatory snapshots with live data, breaks provenance and
time-travel semantics, and still needs separate tables for sondes and WebSDRs.

## Architecture

### Components

```
live-workers (binary)
  ├─ brandmeister task   (HTTP poll, 15 min)
  ├─ fm_poland task      (HTTP poll, 10 min)
  ├─ sondehub task       (MQTT/WebSocket stream, reconnect)
  ├─ web_sdr task        (HTTP health checks, 5 min)
  └─ maintenance task    (retention, daily)
        │
        ▼
PostgreSQL/PostGIS  ◄──── api-server ────► frontend (Live panel, map, watchdogs)
        ▲
        │
watchdog-bot (binary)
  ├─ matcher      (new history rows → matching watchdogs → alert_events)
  ├─ dispatcher   (alert_events → Discord/Telegram, retries)
  ├─ health       (API /health,/ready + worker heartbeats → admin channel)
  └─ maintenance  (retention, daily)
```

`live-workers` and `watchdog-bot` are separate Coolify resources with no public
domain. They share the database and the same Rust workspace. The API never
fetches live sources; the workers do.

### Data model

All new tables live in `backend/migrations/0008_live.sql` (6a) and
`backend/migrations/0009_watchdogs.sql` (6b). Use `set_updated_at()` for tables
with `updated_at`; add indexes explicitly.

#### `live_repeaters`

Current state of a BrandMeister or FM Poland repeater/hotspot.

| Column | Type | Notes |
| --- | --- | --- |
| `id` | uuid PK | `gen_random_uuid()` |
| `source_type` | varchar(20) | `BRANDMEISTER` or `FM_POLAND` |
| `source_id` | varchar(100) | BM device id or FM node key |
| `callsign` | varchar(30) | BM callsign; FM node key may be a name |
| `name` | varchar(255) | City/description |
| `repeater_kind` | varchar(20) | `REPEATER`, `HOTSPOT`, `NODE`, `VOIP`, `UNKNOWN` |
| `location` | geography(Point,4326) | nullable |
| `location_name` | varchar(255) | |
| `freq_tx_hz` | bigint | Repeater transmit / user receive |
| `freq_rx_hz` | bigint | Repeater receive / user transmit |
| `color_code` | smallint | DMR color code |
| `ctcss_tenths_hz` | int | FM CTCSS ×10 (100.0 Hz → 1000) |
| `mode` | varchar(30) | `DMR`, `FM`, `WIDE FM`, `VOIP`, … |
| `status` | varchar(20) | `ONLINE`, `OFFLINE`, `UNKNOWN` |
| `description` | text | BM description / FM notes |
| `website` | text | validated http/https on render |
| `last_seen_at` | timestamptz | source timestamp |
| `first_seen_at` | timestamptz | first ingest |
| `last_changed_at` | timestamptz | last meaningful change |
| `raw` | jsonb | internal only, never returned |
| `row_hash` | char(64) | SHA-256 of the normalized row |
| `created_at`, `updated_at` | timestamptz | |

Constraints: unique `(source_type, source_id)`; source/kind/status checks;
positive frequencies. Indexes: GiST `location`; btree `source_type`,
`status`, `freq_tx_hz`, `last_seen_at`.

#### `live_repeater_history`

Append-only change log. Insert only when `row_hash` or `status` changes.
`change_kind` is set by the worker (`NEW`, `CHANGED`, `STATUS`, `OFFLINE`) so
the matcher never has to infer "first row" after a scan-state seed.

`id bigserial`, `repeater_id uuid` (no FK; history survives deletion),
`source_type`, `source_id`, `observed_at`, `status`, `change_kind`,
`freq_tx_hz`, `freq_rx_hz`, `color_code`, `mode`, `row_hash`, `created_at`.
Indexes: `(repeater_id, observed_at DESC)`, `(observed_at)`. Retention:
90 days.

#### `live_sondes`

Current state per radiosonde.

`serial varchar(50) PK`, `sonde_type`, `manufacturer`, `frequency_hz`,
`status` (`ACTIVE`, `LANDED`, `UNKNOWN`), `first_seen_at`, `last_seen_at`,
`latest_position geography(Point,4326)`, `latest_alt_m`,
`latest_vel_v_mps`, `latest_vel_h_mps`, `latest_heading_deg`, `raw` (internal),
`created_at`, `updated_at`. Indexes: GiST `latest_position`; btree
`last_seen_at`, `frequency_hz`, `status`.

#### `sonde_positions`

`id bigserial`, `serial`, `observed_at`, `location geography(Point,4326)`,
`alt_m`, `vel_v_mps`, `vel_h_mps`, `heading_deg`, `temperature_c`,
`humidity_pct`, `pressure_hpa`, `snr_db`, `raw` (internal), `created_at`.
Unique `(serial, observed_at)`; index `(serial, observed_at DESC)`, GiST
`location`, btree `observed_at`. Retention: 7 days.

#### `web_sdr_receivers`

`id uuid PK`, `name`, `url` (unique, http/https), `location`,
`location_name`, `bands`, `status` (`ONLINE`, `OFFLINE`, `UNKNOWN`), `users`,
`last_checked_at`, `last_online_at`, `source` (`MANUAL`, `KIWISDR`), `notes`,
`is_active`, `created_by` (users FK, `ON DELETE SET NULL`), timestamps.
Indexes: GiST `location`; btree `status`, `is_active`.

#### `web_sdr_checks`

`id bigserial`, `receiver_id` FK cascade, `checked_at`, `status`,
`http_status`, `latency_ms`, `users`, `error`. Index
`(receiver_id, checked_at DESC)`, btree `checked_at`. Retention: 7 days.

#### `worker_heartbeats`

`worker varchar(50) PK`, `status` (`RUNNING`, `OK`, `DEGRADED`, `FAILED`,
`UNKNOWN`), `expected_interval_secs int`, `last_started_at`,
`last_finished_at`, `last_success_at`, `last_error`, `items_seen bigint`,
`items_changed bigint`, `updated_at`. Upserted by each worker; read by the
admin page and the watchdog health loop.

#### `watchdogs` extension (6b)

Add to the existing table:

- `user_id uuid REFERENCES users(id) ON DELETE CASCADE` (nullable for legacy
  rows; the API always sets it).
- `name varchar(100) NOT NULL DEFAULT 'Watchdog'`.
- `event_types text[] NOT NULL DEFAULT '{STATION_NEW,STATION_CHANGED,STATION_EXPIRED,CHANNEL_NEW,CHANNEL_CHANGED,CHANNEL_EXPIRED,REPEATER_NEW,REPEATER_CHANGED,REPEATER_STATUS}'`.
- `last_fired_at timestamptz`.
- Index `watchdogs_user_idx (user_id)`.

The existing `watchdogs_target_chk` stays: at least one of `center_point`,
`teryt_code`, or `freq_min_hz` is required. All specified filters are ANDed.

#### `alert_events` outbox (6b)

`id uuid PK`, `watchdog_id` FK cascade, `user_id` FK cascade, `event_type`,
`entity_type` (`STATION`, `CHANNEL`, `REPEATER`, `TEST`), `entity_id`, `title`,
`body`, `payload jsonb`, `dedupe_key char(64)`, `status` (`PENDING`, `SENT`,
`FAILED`, `SKIPPED`), `attempts int`, `next_attempt_at`, `sent_at`, `error`,
`created_at`. Unique `(watchdog_id, dedupe_key)`. Partial index
`(status, next_attempt_at) WHERE status = 'PENDING'`; index
`(user_id, created_at DESC)`, `(watchdog_id, created_at DESC)`.

#### `alert_scan_state` (6b)

`stream varchar(50) PK`, `last_id bigint`, `updated_at`. Seeded at migration
time with `COALESCE(MAX(id), 0)` for `station_history`,
`station_channel_state_history`, and `live_repeater_history`, so the first
matcher run does not replay history.

### Ingestion

`live-workers` uses `clap` for commands:

```
live-workers run [--source all|brandmeister|fm-poland|sondehub|web-sdr] [--once]
live-workers seed-websdr --file <csv>   # optional, admin-friendly bootstrap
```

`run` starts one tokio task per selected source; `--once` runs each selected
source once and exits (tests, smoke, manual backfill). Each task:

1. Takes a Postgres advisory lock (`pg_try_advisory_lock`) named after the
   source, so two replicas never ingest the same source concurrently.
2. Upserts `worker_heartbeats` (`RUNNING`, `expected_interval_secs`).
3. Fetches, validates, normalizes, and writes in one transaction.
4. Writes history only for meaningful changes; updates `last_changed_at`.
5. Upserts the heartbeat (`OK` with counts, or `FAILED` with a short error).
6. Sleeps for the configured interval, with exponential backoff on errors
   (cap 15 min for HTTP sources, 60 s for SondeHub reconnects).

Configuration (all optional unless noted):

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | required | Postgres |
| `LIVE_USER_AGENT` | `rf-platform-live-workers/0.1 (+https://<host>)` | Contactable UA for source APIs |
| `LIVE_HTTP_TIMEOUT_SECS` | `30` | HTTP timeout |
| `LIVE_BRANDMEISTER_INTERVAL_SECS` | `900` | BM poll |
| `LIVE_FM_POLAND_INTERVAL_SECS` | `600` | FM Poland poll |
| `LIVE_WEBSDR_INTERVAL_SECS` | `300` | WebSDR checks |
| `LIVE_WEBSDR_TIMEOUT_SECS` | `10` | Per-receiver timeout |
| `WEBSDR_ALLOW_PRIVATE` | `false` | Allow private/loopback receiver URLs (dev only) |
| `SONDEHUB_ENABLED` | `true` | Enable the stream |
| `SONDEHUB_BBOX` | `10,45,28,58` | min_lon,min_lat,max_lon,max_lat filter |
| `SONDEHUB_TOPIC` | `sondes/#` | MQTT topic |
| `SONDEHUB_MAX_RECONNECT_SECS` | `60` | Reconnect cap |

#### BrandMeister

- `GET https://api.brandmeister.network/v2/device?repeater=true` every 15 min.
- Keep devices whose `callsign` starts with `SP`, `SQ`, `SO`, `SN`, `HF`, or
  `3Z`, or whose `lat`/`lng` fall inside a Poland bounding box with a small
  margin (`14.0,48.9,24.3,55.0`). Dedupe by device id.
- Map `tx` (repeater output) → `freq_tx_hz`, `rx` (repeater input) →
  `freq_rx_hz`; parse MHz strings to integer Hz. `id` → `source_id`,
  `callsign`, `city`/`priorityDescription` → `name`, `lat`/`lng` → location,
  `colorcode` → `color_code`, `description` → `description`, `website` →
  `website`.
- Status: `ONLINE` when `last_seen` is within 24 h, `OFFLINE` when older,
  `UNKNOWN` when absent. Store the source status integer only in `raw`.
- `last_seen_at` from `last_seen` (interpreted as UTC).
- `row_hash` covers the normalized typed fields, not `last_seen`.
- Reconciliation: after a successful, non-empty response, rows of
  `source_type='BRANDMEISTER'` that are absent from the payload become
  `OFFLINE` (the row is kept; `last_seen_at` is not changed). Write a history
  row with `change_kind='OFFLINE'` only when the status actually changes. An
  empty or malformed response is an error and must not reconcile.
- First successful poll inserts all matched devices with `change_kind='NEW'`.

#### FM Poland

- `GET http://reflector.fm-poland.pl/api/` every 10 min.
- The response is `{ "nodes": { "<key>": { ... } } }`. Keep nodes with finite
  `LAT`/`LONG`; skip nodes without coordinates (they cannot be mapped).
- Map `TXFREQ` → `freq_tx_hz`, `RXFREQ` → `freq_rx_hz` (MHz strings),
  `CTCSS` ×10 → `ctcss_tenths_hz`, `Mode` → `mode`, `Location` →
  `location_name`, `Location`/`Website` → `description`/`website`.
- `Type` mapping: `1`/`2` → `HOTSPOT`, `3` → `REPEATER`, `4` → `NODE`,
  `5` → `VOIP`, otherwise `UNKNOWN`. The `Type` value stays in `raw`.
- Status: `ONLINE` while present in the API response; `OFFLINE` when absent
  after a successful poll; `UNKNOWN` before the first successful poll. Set
  `last_seen_at = now()` only for present nodes.
- Reconciliation: after a successful response with a `nodes` object (even an
  empty one), rows of `source_type='FM_POLAND'` that are absent become
  `OFFLINE` (the row is kept). Write a history row with `change_kind='OFFLINE'`
  only when the status actually changes. An HTTP error or malformed body is an
  error and must not reconcile.
- The node key is `source_id`; it may be a callsign or a network name.
- Include nodes outside Poland (the network is global); the map defaults to
  Poland and the source filter lets users hide them.

#### SondeHub

- Fetch a fresh presigned MQTT WebSocket URL from
  `GET https://api.v2.sondehub.org/sondes/websocket` on every connect and
  reconnect, then connect with an MQTT-over-WebSocket client (`rumqttc` with
  TLS/WebSocket transport) to the returned `wss://` URL. Do not poll the
  telemetry REST endpoints. Subscribe to `SONDEHUB_TOPIC` (`sondes/#`).
- Parse each message as Universal Sonde Telemetry. Extract `serial`,
  `datetime`, `lat`, `lon`, `alt`, `frequency`/`tx_frequency`, `type`,
  `manufacturer`, `vel_v`, `vel_h`, `heading`, `temp`, `humidity`, `pressure`,
  `snr`.
- Ignore messages without a finite position or with a timestamp older than
  24 h. Accept a sonde when its first position is inside `SONDEHUB_BBOX`;
  once accepted, keep accepting all positions for that serial for up to 6 h
  after the last seen position, even outside the bbox. Ignore unknown sondes
  outside the bbox.
- Upsert `live_sondes` and insert `sonde_positions` with
  `ON CONFLICT (serial, observed_at) DO NOTHING`.
- Mark `ACTIVE` on each message. A sweep every 60 s marks `LANDED` when no
  position arrived for 30 min; `UNKNOWN` if the sonde has no position. The
  sweep is separate from the daily retention task.
- Reconnect with exponential backoff (1 s → 60 s). Heartbeat `DEGRADED` while
  disconnected, `OK` on connect and every 60 s while the connection is alive
  (keepalive/ping, not only messages); store `expected_interval_secs=120`.

#### WebSDR

- The receiver list is admin-curated through the API/UI. The worker checks
  every active receiver every 5 min.
- `GET` the receiver URL with `LIVE_USER_AGENT`, a 10 s timeout, at most 3
  manually followed redirects, and a 512 KB body limit. Follow only http/https
  redirects.
- Re-validate every redirect hop and every DNS resolution against the SSRF
  guard; reject loopback/private/link-local/multicast addresses at creation
  time and at request time unless `WEBSDR_ALLOW_PRIVATE=true`. This is an SSRF
  guard, not a source feature. The admin-curated list is the primary control;
  DNS rebinding is a documented residual risk.
- `ONLINE` when the response is 2xx and the body contains a known receiver
  marker (`WebSDR`, `KiwiSDR`, `OpenWebRX`, `PhantomSDR`); `OFFLINE` otherwise.
  Record `http_status`, `latency_ms`, `users` (best-effort parse; null if not
  found), and `error`.
- `seed-websdr` accepts a CSV with `name,url,lat,lon,location_name,bands` and
  is idempotent by URL. It is a convenience for the first deploy, not a
  directory scraper.

### API

All routes are mounted under the existing protected router; admin routes use
`require_admin`. JSON responses are `no-store` via the existing middleware.
Live MVT tiles use `private, max-age=30` and ETag/304. `as_of` is rejected on
live endpoints with 400.

#### Live JSON

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/api/v1/live/repeaters` | `bbox`, `q`, `source_type`, `status`, `limit`, `offset`; `Page<LiveRepeaterSummary>` |
| GET | `/api/v1/live/repeaters/{id}` | detail; no `raw` |
| GET | `/api/v1/live/sondes` | `bbox`, `q`, `status`, `limit`, `offset`; `Page<LiveSondeSummary>` |
| GET | `/api/v1/live/sondes/{serial}` | detail + `positions` (last 2 h, max 720; `hours` 1–6) |
| GET | `/api/v1/live/web-sdrs` | `bbox`, `status`, `limit`, `offset`; `Page<WebSdrSummary>` |
| GET | `/api/v1/live/summary` | counts by source/status + last update timestamps |

`LiveRepeaterSummary` fields: `id`, `source_type`, `source_id`, `callsign`,
`name`, `repeater_kind`, `location`, `location_name`, `freq_tx_hz`,
`freq_rx_hz`, `color_code`, `ctcss_tenths_hz`, `mode`, `status`,
`last_seen_at`, `updated_at`. Detail adds `description`, `website`,
`first_seen_at`, `last_changed_at`.

`LiveSondeSummary`: `serial`, `sonde_type`, `manufacturer`, `frequency_hz`,
`status`, `latest_position`, `latest_alt_m`, `latest_vel_v_mps`,
`latest_vel_h_mps`, `latest_heading_deg`, `last_seen_at`. Detail adds
`positions: SondePosition[]`.

`WebSdrSummary`: `id`, `name`, `url`, `location`, `location_name`, `bands`,
`status`, `users`, `last_checked_at`, `last_online_at`.

#### Live MVT

Extend `TileLayer` with `live_repeaters`, `live_sondes`, `web_sdrs`. Tiles are
`/api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt` with the existing ETag handling.
Feature properties:

- `live_repeaters`: `id`, `source_type`, `status`, `callsign`, `name`,
  `repeater_kind`, `freq_tx_hz`.
- `live_sondes`: `serial`, `status`, `sonde_type`, `frequency_hz`,
  `latest_alt_m`.
- `web_sdrs`: `id`, `status`, `name`, `bands`.

#### Watchdogs (6b)

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/api/v1/watchdogs` | own watchdogs; admin sees all with `?all=true`; `Page<WatchdogSummary>` |
| POST | `/api/v1/watchdogs` | create; owner = current user |
| PATCH | `/api/v1/watchdogs/{id}` | owner or admin |
| DELETE | `/api/v1/watchdogs/{id}` | owner or admin; 204 |
| POST | `/api/v1/watchdogs/{id}/test` | queue a `TEST` alert; 202 |
| GET | `/api/v1/watchdogs/{id}/events` | recent alert events; owner or admin |
| GET | `/api/v1/watchdogs/events` | own recent events across watchdogs |

Create/update body: `name`, `channel_type` (`DISCORD_WEBHOOK` or `TELEGRAM`),
`target_endpoint`, `center` (`{lat, lon}` or null), `radius_meters`,
`teryt_code`, `freq_min_hz`, `freq_max_hz`, `event_types`, `is_active`.
Validation: at least one target filter; radius 100–500,000 m; TERYT 2–7 digits;
frequency positive and ordered; name 1–100 chars; event types a subset of the
known set; at most 20 watchdogs per user; test alert at most once per minute per
watchdog (Redis counter).

`target_endpoint` is returned only to the owner. Admin list responses mask it
as `https://…` / `***` unless the admin is the owner. It is never logged.

#### Admin (6a/6b)

| Method | Path | Notes |
| --- | --- | --- |
| GET | `/api/v1/admin/workers` | heartbeat rows + derived `healthy`, `age_seconds` |
| GET | `/api/v1/admin/web-sdrs` | all receivers, including inactive |
| POST/PATCH/DELETE | `/api/v1/admin/web-sdrs` | admin CRUD; URL validation |
| GET | `/api/v1/admin/alert-events` | 6b; filter by `status`, `limit`, `offset`; no endpoints |

### Alert matching and delivery (6b)

`watchdog-bot` runs three loops:

1. **Matcher** (every 60 s): reads new rows from `alert_scan_state` streams.
   `station_history.action` is `CREATED`, `MODIFIED`, `EXPIRED`, or
   `REACTIVATED` (not `INSERTED`). Event mapping:
   - `CREATED` → `STATION_NEW`; `MODIFIED`/`REACTIVATED` → `STATION_CHANGED`;
     `EXPIRED` → `STATION_EXPIRED`.
   - `station_channel_state_history`: first row for `(station_id, channel_key)`
     (no earlier row with a smaller `id`) → `CHANNEL_NEW`; later rows with a
     changed `freq_tx_hz`, `freq_rx_hz`, `status`, `erp_dbw`, `modulation`, or
     `channel_role` → `CHANNEL_CHANGED`; a row whose `status='EXPIRED'` →
     `CHANNEL_EXPIRED`, **except** when the parent station has a
     `station_history` row with `action='EXPIRED'` for the same
     `snapshot_date` (mass channel expiry must not flood the user). Identical
     rows are skipped.
   - `live_repeater_history`: use the worker-written `change_kind` — `NEW` →
     `REPEATER_NEW`, `STATUS`/`OFFLINE` → `REPEATER_STATUS`, `CHANGED` →
     `REPEATER_CHANGED`. Do not infer "first row" from the scan-state seed.

   Entity attributes for matching:

   | Event family | Location / TERYT | Frequency |
   | --- | --- | --- |
   | Station | `station_history.after->'location'`, `after->>'teryt_code'` (the snapshot at the event) | any channel in `after->'channels'` |
   | Channel | current parent `stations.location` / `stations.teryt_code` | `freq_tx_hz` and `freq_rx_hz` (match if either is in range) |
   | Repeater | current `live_repeaters.location`; no TERYT | `freq_tx_hz` (repeater output) |

   TERYT watchdogs therefore match UKE stations/channels only; live repeaters
   have no TERYT and never match a TERYT-only watchdog. The UI says this
   explicitly.

   For each event, load active watchdogs whose `event_types` contains the event
   type and match:
   - area: `ST_DWithin(center_point, entity_location, COALESCE(radius_meters, 50000))`
     when `center_point` is set;
   - TERYT: `entity_teryt LIKE teryt_code || '%'` when set;
   - frequency: any entity frequency within `[freq_min_hz, freq_max_hz]` when
     either bound is set (open-ended allowed).
   All specified filters are ANDed. If a watchdog specifies a filter and the
   entity lacks the value, it does not match.
   Build a Polish title/body and a deep link, compute
   `dedupe_key = sha256(watchdog_id:event_type:entity_type:entity_id:change_id)`,
   and insert `alert_events` `PENDING`. Advance `alert_scan_state.last_id` in the
   same transaction. A batch is processed in id order; one transaction per
   batch.
2. **Dispatcher** (every 10 s): selects up to 50 `PENDING` rows with
   `next_attempt_at <= now()` `FOR UPDATE SKIP LOCKED`.
   - Discord: POST `{"content": "...", "allowed_mentions": {"parse": []}}` to
     the validated webhook; 2xx = sent; 429 honors `retry_after`; 4xx permanent
     failure; 5xx retry.
   - Telegram: POST to
     `https://api.telegram.org/bot{TELEGRAM_BOT_TOKEN}/sendMessage` with
     `chat_id`, `text`, `disable_web_page_preview: true`; missing token is a
     permanent failure with a clear error.
   - Retry schedule: 1 min, 5 min, 15 min, 1 h, 6 h; after 5 attempts mark
     `FAILED`. Truncate bodies to Discord 2000 / Telegram 4096 characters.
3. **Health** (every 60 s): checks `API_BASE_URL/health` and `/ready`, and every
   `worker_heartbeats` row. A worker is stale when `last_success_at` is older
   than `expected_interval_secs * 2 + 60`. Send a transition alert to
   `WATCHDOG_ADMIN_DISCORD_WEBHOOK` (and optionally
   `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID`) on failure and on recovery; do not repeat
   the same state every minute. If no admin channel is configured, log a warning
   and continue.

`watchdog-bot` env: `DATABASE_URL`, `API_BASE_URL` (default
`http://api:8080`), `PUBLIC_BASE_URL`, `TELEGRAM_BOT_TOKEN`,
`WATCHDOG_ADMIN_DISCORD_WEBHOOK`, `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID`,
`WATCHDOG_POLL_SECS` (60), `WATCHDOG_DISPATCH_SECS` (10),
`WATCHDOG_HEALTH_SECS` (60), `WATCHDOG_MAX_ATTEMPTS` (5).

#### Retention and maintenance

| Data | Retention | Owner |
| --- | --- | --- |
| `sonde_positions` | 7 days | live-workers daily maintenance |
| `live_sondes` | delete 7 days after `last_seen_at` | live-workers daily maintenance |
| `web_sdr_checks` | 7 days | live-workers daily maintenance |
| `live_repeater_history` | 90 days | live-workers daily maintenance |
| `alert_events` | `SENT` older than 30 days; `FAILED`/`SKIPPED` older than 90 days; `PENDING` never pruned | watchdog-bot daily maintenance |
| `worker_heartbeats` | latest row per worker only | upserts |
| `station_history`, `station_channel_state_history` | never pruned (time travel) | ingestor |

The 60-second `LANDED` sweep is not part of daily maintenance. Pruning
`live_repeater_history` does not break `REPEATER_NEW` detection because the
worker writes `change_kind` at insert time.

### Frontend

#### Routes and navigation

- Add `/watchdogs` (all authenticated users), `/admin/workers`, and
  `/admin/web-sdrs` (admin only), lazy-loaded like the existing admin pages.
- Add links in `UserMenu`: "Watchdogi" for everyone; "Workery" and "WebSDR" in
  the admin section.
- Add a `live` tab to `PanelTab` and `PANEL_TABS`: `stations`, `live`,
  `scanner`, `los`; title "Live". Keep the existing force-mount behavior for
  scanner/LOS; the Live tab can remount.
- Add `showLiveRepeaters`, `showSondes`, `showWebSdrs` to `MapFilters`, and
  toggles to the existing `LayerToggles`.

#### Live panel

`LivePanel` has three segmented sections:

- **Przemienniki:** search, source filter (all / BrandMeister / FM Poland),
  status filter, list of callsign/name, frequency, mode, status badge, last
  seen; click flies to the point and opens the map popover. Empty state:
  "Brak przemienników w tym obszarze."
- **Sondy:** active/landed filter, list of serial/type, altitude, frequency,
  last seen; click flies to the latest position and loads the track. Empty
  state: "Brak aktywnych sond."
- **WebSDR:** list of name, bands, status, users, "Otwórz" link; click flies to
  the receiver. Empty state: "Brak skonfigurowanych odbiorników WebSDR."

The panel uses the current map bbox from the store (`mapView.bbox`) for list
queries, and refetches every 30 s (repeaters/WebSDR 60 s, sondes 15 s). The
list is paginated (50/page) like the station list.

#### Map layers

Add three vector sources and layers, plus a GeoJSON track overlay:

- Repeaters: circles colored by source (`BRANDMEISTER` violet `#a78bfa`,
  `FM_POLAND` cyan `#22d3ee`); offline/unknown use reduced opacity and a gray
  stroke; labels show callsign at zoom ≥ 10.
- Sondes: amber `#fbbf24` circles, labels show serial at zoom ≥ 8; selected
  sonde gets a 2 h track polyline (`sonde-track-line`) and a halo.
- WebSDR: green `#34d399` circles, labels at zoom ≥ 9.
- Live layers are hidden when `asOf !== null`; the Live tab shows
  "Dane live są dostępne tylko dla teraz." with a "Wróć do teraz" button.
- Live MVT source URLs include a `v=<30s bucket>` query param so MapLibre
  refetches on the polling cadence; the API still returns 304 when unchanged.
- Click handlers open a popover with typed fields, source attribution, and
  (for WebSDR) an external link validated to http/https.
- Selection is written to the URL as `?live=repeater:<id>`,
  `?live=sonde:<serial>`, or `?live=websdr:<id>`; the page reads it on load,
  opens the Live tab, flies to the item, and selects it. Clearing the selection
  removes the param. `?station=<uuid>` is added for station alerts in 6b, with
  the same read/write hook.

#### Watchdogs page (6b)

- Table/cards: name, channel, target (masked as "Discord"/"Telegram"), area or
  frequency summary, event types, active badge, last fired, actions.
- Create/edit dialog: name, channel type, target endpoint, target mode
  (area/TERYT/frequency; at least one), radius, TERYT, frequency range, event
  type checkboxes, active toggle. Inline validation with Polish messages.
- Test button: queues a test alert and shows "Testowy alert zakolejkowany."
- Delete confirmation.
- Recent alerts table: time, event, title, status, attempts; no endpoint.
- Empty state: "Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty."

#### Admin pages

- `/admin/workers`: cards/table with worker, status badge, last success
  (relative + absolute), expected interval, items seen/changed, last error;
  refresh every 15 s. Read-only.
- `/admin/web-sdrs`: table with name, URL, location, bands, status, last check,
  active toggle, edit/delete; create dialog with URL validation. Admin-only.
- `/admin/alert-events` (6b): delivery outbox table with status filter,
  attempts, error; read-only. Useful for ops; no endpoints/tokens.

#### Copy and accessibility

All new UI is Polish. Use the existing formatters (`formatFrequencyHz`,
`formatDateTime`, `formatKm`) and add `formatHz` if a raw Hz value is needed.
Status labels: `ONLINE` → "Online", `OFFLINE` → "Offline", `UNKNOWN` →
"Nieznany". Every icon-only button has an `aria-label`; dialogs have titles and
descriptions; tables have captions or `aria-label`s; focus moves into dialogs
and returns to the trigger.

### Security

- All live and watchdog routes are under `require_auth`; admin routes under
  `require_admin`; unsafe methods under `require_csrf`.
- JSON is `no-store`; live MVT is `private, max-age=30`; no public caching.
- `raw` JSON columns are never selected by API queries. The live detail
  responses expose only typed fields.
- `target_endpoint` is sensitive: returned only to the owner; masked for other
  admins; never logged. Discord webhooks are restricted to
  `https://discord.com/api/webhooks/...` / `https://discordapp.com/api/webhooks/...`.
  Telegram targets are a numeric chat id or `@channel`.
- WebSDR URLs are http/https only; loopback/private/link-local/multicast hosts
  are rejected unless `WEBSDR_ALLOW_PRIVATE=true`; redirects are capped; the
  body is capped; the worker uses a fixed User-Agent.
- `website` and `source_url` values are rendered as links only after
  http/https validation.
- Per-user limits: 20 watchdogs; test alerts at most once per minute per
  watchdog; watchdog creation at most 10 per hour per user (Redis counter).
- No secrets in `.env.example`; `TELEGRAM_BOT_TOKEN` and admin webhooks are
  documented as Coolify secrets only.

### Performance

- Live panel and layers add code to the existing map/shell chunks. Target:
  map chunk <500 KB, entry <180 KB, total JS <700 KB gzip. No new heavy
  frontend dependencies.
- Polling stops when the tab is hidden (React Query default) and when the user
  is on a non-live route.
- MVT live tiles are cached for 30 s and ETag-validated; the frontend
  cache-busts on the same cadence.
- Sonde track points are capped at 720; the detail endpoint defaults to 2 h.
- The live list endpoints use the same pagination caps as stations (limit ≤200).

### Deployment and operations

- Add `backend/Dockerfile.live-workers` and `backend/Dockerfile.watchdog`
  (Rust builder → `debian:trixie-slim`, `ca-certificates`, non-root `rf`,
  entrypoint the binary; default command `run`).
- Coolify: two new Git applications, no public domain, restart always, manual
  deploys only. Env vars from the tables above; secrets in Coolify only.
- Add Makefile targets: `live-test`, `live-once`, `watchdog-test`,
  `watchdog-once`; keep `test`/`lint` covering the workspace.
- CI: workspace tests already include the new crates; add DB-backed tests to
  the migrations job following the existing `#[sqlx::test]` pattern. Frontend
  tests/build/size already run.
- `scripts/check-schema.sql`: assert the new tables, constraints, and indexes.
- `scripts/smoke.sh`: keep the existing API/frontend smoke; add an optional
  `live-workers run --source web-sdr --once`? No — smoke must not depend on
  external sources. Add a DB-only check that the live tables exist, or a
  `live-smoke` target with fixtures. The design leaves the exact smoke hook to
  the plan; it must not require network access.
- `README.md`: live sources, cadences, env, attribution, local commands,
  watchdog behavior, admin pages.
- `deploy/coolify.md`: worker/watchdog resources, env, no public ports, manual
  deploy, post-deploy checks (`/admin/workers`, Live tab, watchdog test).
- `scripts/check-docs.sh`: add required strings for the new resources and
  licences.

### Attribution

- BrandMeister: link to brandmeister.network in the Live panel and map popover.
- FM Poland: link to fm-poland.pl.
- SondeHub: "Dane: SondeHub (CC BY-SA 2.0)" with a link.
- WebSDR: the receiver's own URL and operator name/notes.
- Keep the existing OpenFreeMap/OSM attribution.

### Testing strategy

- **Unit:** parsers (BM MHz→Hz, callsign/bbox filter, status; FM Poland node
  mapping and type; SondeHub message/bbox/dedupe; WebSDR marker detection and
  URL guard), matcher combinations, dispatcher payloads/retries.
- **DB (`#[sqlx::test]`):** upsert/history only on change; heartbeat upsert;
  bbox/status/source queries; MVT non-empty; watchdog CRUD/ownership; alert
  outbox/dedupe; scan-state seeding.
- **API:** auth required; admin-only; CSRF; `as_of` rejected; no `raw`/endpoint
  leakage; pagination/validation.
- **Frontend:** MSW handlers; live hooks/polling; Live panel; map sources and
  visibility; historical-mode hiding; watchdog form validation; admin pages;
  URL deep links.
- **E2E:** extend the Playwright harness to seed a live repeater, a sonde, a
  WebSDR receiver, and a watchdog; open the Live tab, assert the items and map
  layer; create/test/delete a watchdog and assert the queued alert in the recent
  events list. No external network. A Rust integration test covers actual
  Discord/Telegram delivery with a local mock server.

### Rollout

1. **6a live feeds:** migration, workers, API/MVT, Live UI, admin workers/WebSDR,
   docs/deploy. Verify with fixtures and the E2E seed.
2. **6b watchdogs:** migration, matcher/outbox/delivery, watchdog UI, deep links,
   admin alert events, health notifications, docs/deploy.

6b depends on 6a's `live_repeater_history` and worker heartbeats. The design is
one document so the shared contracts stay consistent; the plans are separate.

## Decisions made in conversation

- Include UI, not backend only.
- Approach A (source-specific tables + outbox), not a generic JSONB store.
- Discord + Telegram now; WebPush later.
- Per-user watchdogs; admin sees all.
- Alerts on station/channel/repeater changes only; sondes and WebSDR are
  display-only in Step 6.
- Live data is live-only and hidden in historical mode.
- WebSDR is admin-curated; no directory scraping.
- Polling UI every 30 s; no SSE.

## Calls made after the builder check

These close the gaps the builder check found; they are design decisions, not
open questions.

- **Matching attributes.** Station events use the event snapshot
  (`station_history.after`); channel events use the current parent station;
  repeater events use the current `live_repeaters` row. TERYT watchdogs match
  UKE stations/channels only; live repeaters have no TERYT. Frequency matching
  uses any station channel, channel TX/RX, or repeater TX as documented above.
- **Expiry events.** `STATION_EXPIRED` and `CHANNEL_EXPIRED` are first-class
  event types. Channel expiry caused by a station expiry (same `snapshot_date`)
  is suppressed to avoid a per-channel flood; an independent channel expiry
  still alerts.
- **NEW vs CHANGED.** `station_history.action` distinguishes station events;
  channel history checks for an earlier row with a smaller `id`;
  `live_repeater_history.change_kind` is written by the worker. The matcher
  never infers NEW from the scan-state seed.
- **Absent repeaters.** A successful, non-empty BrandMeister response and a
  successful FM Poland response (even with an empty `nodes` object) reconcile
  absent rows to `OFFLINE`, keep the row, and write an `OFFLINE` history row
  only on a real status change. Errors never reconcile.
- **Sondes.** Accept a sonde when its first position is inside the bbox; keep
  tracking it outside the bbox for up to 6 h after the last position. The
  `LANDED` sweep runs every 60 s; retention runs daily. Connection liveness
  (keepalive/ping) updates `last_success_at`, not only messages.
- **SondeHub connection.** Fetch a fresh presigned URL on every connect and
  reconnect; do not poll telemetry REST.
- **WebSDR SSRF.** Re-validate every redirect hop and DNS resolution, not just
  the initial URL. `WEBSDR_ALLOW_PRIVATE=true` is dev-only.
- **Retention.** The table in “Retention and maintenance” is authoritative.

## Left to the builder

- Exact Rust HTTP/MQTT crate choices and versions (prefer crates already in the
  workspace; `rumqttc` is acceptable for SondeHub).
- Exact SQL query shapes and whether to reuse the existing bbox/pagination
  helpers or extract shared modules.
- Exact component decomposition of `LivePanel`, `WatchdogsPage`, and the admin
  pages, following the existing feature-folder style.
- Exact E2E seed SQL and whether the watchdog delivery integration test uses a
  tiny local HTTP server or a mock transport.
- Whether `seed-websdr` ships in 6a or is deferred until there is a curated CSV.

## Acceptance criteria

- `cargo test --workspace`, `cargo fmt --check`, `cargo clippy -- -D warnings`
  green; frontend lint/typecheck/test/build/size green.
- `live-workers run --once` writes each source from fixtures/mocks; no network
  in tests.
- Live JSON/MVT endpoints require auth, reject `as_of`, and never return `raw`.
- Live layers/panel render, poll, and hide in historical mode.
- Watchdog CRUD, matching, dedupe, Discord/Telegram delivery, test alerts, and
  retries work; health alerts fire on API/worker failure.
- Admin workers/WebSDR/alert pages work and are admin-only.
- Coolify/README/check-docs updated; manual deploys only; no public worker
  ports; secrets only in Coolify.
