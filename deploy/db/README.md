# Database roles

The schema is owned by the migration/owner role. Runtime processes connect with
one dedicated login role each, never with the owner or a superuser.
`scripts/bootstrap-db-roles.sh` creates and converges those roles; it is
idempotent and must run after every migration job so grants cover new tables.

## Roles

| Role | Used by | Access |
| --- | --- | --- |
| `rf_api` | API server | `CONNECT`; `USAGE` on `public`; `SELECT/INSERT/UPDATE/DELETE` on every application table; `SELECT` on `_sqlx_migrations` and `spatial_ref_sys`; `USAGE/SELECT` on sequences. No `CREATE`, no `TRUNCATE`. |
| `rf_ingestor` | Scheduled ingest | `CONNECT`; `USAGE` on `public`; DML on `stations`, `station_channels`, `station_sources`, `station_history`, `network_sites`, `operators`, `admin_boundaries`, `ingest_runs`, `registry_entries`, `reference_channels`, `reference_sectors`, `pkp_lines`, `pkp_gsm_r_segments`; `SELECT` on `city_centroids` and `city_centroid_unique`; `USAGE/SELECT` on sequences. No access to `users`, `sessions`, or `watchdogs`; no direct DML on `*_state_history`. |
| `rf_live` | Live workers | `CONNECT`; `USAGE` on `public`; DML on `live_repeaters`, `live_repeater_history`, `live_sondes`, `sonde_positions`, `web_sdr_receivers`, `web_sdr_checks`, `worker_heartbeats`; `USAGE/SELECT` on sequences. No access to `users` or `sessions`. |
| `rf_watchdog` | Watchdog | `CONNECT`; `USAGE` on `public`; DML on `watchdogs`, `alert_events`, `alert_scan_state`; `SELECT` on `worker_heartbeats`, `station_history`, `station_channel_state_history`, `live_repeater_history`, `live_repeaters`, `ingest_runs`, and `stations` (channel alerts read the current station row); `USAGE/SELECT` on sequences. No writes to `users` or `sessions`. |
| `rf_backup` | `pg_dump` | `CONNECT`; `USAGE` on `public`; `SELECT` on all tables and views; `USAGE/SELECT` on sequences. No writes. |
| `rf_maint` | State-history backfill | `CONNECT`; `USAGE` on `public`; DML on `station_history`, `station_state_history`, `station_channel_state_history`, `network_site_state_history`, `alert_scan_state`; `TRUNCATE` on the three state-history tables; `SELECT` on `operators`, `station_history`, `network_sites`; `USAGE/SELECT` on sequences. |

`rf_watchdog` and `rf_ingestor` read the extra relations their runtime SQL
uses (`stations` for channel alert titles and coordinates, and the
`city_centroid_unique` view for geocoding). Everything else follows the
platform grant matrix exactly.

## History triggers

`stations`, `station_channels`, `network_sites`, and `station_sources` have
append-only `*_state_history` triggers. Trigger functions run with the invoker's
privileges by default, so a least-privilege ingestor could not insert a station
without direct DML on the history table. The bootstrap therefore makes the four
trigger functions `SECURITY DEFINER` with `search_path = pg_catalog, public`.
They are trigger functions, not callable SQL endpoints, and the service roles
still cannot write the history tables directly.

## Bootstrap

Required environment:

- `OWNER_DATABASE_URL` — owner/migration connection string. Never set it on a
  runtime resource.
- `RF_API_PASSWORD`, `RF_INGESTOR_PASSWORD`, `RF_LIVE_PASSWORD`,
  `RF_WATCHDOG_PASSWORD`, `RF_BACKUP_PASSWORD`, `RF_MAINT_PASSWORD` — one
  generated password per role. A missing or empty value aborts the script.

```bash
set -a && . ./.env && set +a
./scripts/bootstrap-db-roles.sh
./scripts/check-db-roles.sh
```

The script creates roles with `\gexec`, sets each password with
`ALTER ROLE ... PASSWORD :'var'`, resolves the database name with
`SELECT current_database() AS db_name \gset`, and applies all grants in one
transaction. Passwords are read by psql with `\getenv`, so they do not appear
in process arguments, shell history, or the script's output.

`check-db-roles.sh` asserts the matrix, including the denials:

- `rf_ingestor` cannot `INSERT users` or `SELECT sessions`.
- `rf_api` can `SELECT` but not `INSERT` `_sqlx_migrations`.
- `rf_maint` can `TRUNCATE station_state_history`.
- `PUBLIC` cannot create objects in `public` or read the bookkeeping tables.

When the host has no `psql`, both scripts run a throwaway
`postgis/postgis:18-3.6` client with `--network host`. The container inherits
only the password environment variables.

## Runtime smoke

`scripts/role-smoke.sh` starts `api-server` with `DATABASE_URL` set to
`RF_API_DATABASE_URL`, creates a temporary admin through the same role, logs
in, and asserts `200` from `/api/v1/auth/me`, the station MVT tile,
`/api/v1/scan`, and `/api/v1/live/summary`. It removes the admin and stops the
API on exit, including after a failure.

```bash
RF_API_DATABASE_URL="postgres://rf_api:<password>@localhost:5432/rf_platform" \
REDIS_URL="redis://localhost:6379" \
API_SERVER_BIN=backend/target/debug/api-server \
  ./scripts/role-smoke.sh
```

The default bind is `127.0.0.1:18080`; override it with `ROLE_SMOKE_BIND`.

## Rotation and new tables

- Rotate one role at a time by changing its password variable and re-running
  `bootstrap-db-roles.sh`, then restarting only the resource that uses it.
- Re-run the bootstrap after every migration job. Explicit per-service grants
  do not pick up new tables automatically; `rf_api` and `rf_backup` iterate
  over all current tables, while the other roles need a new line in the script.
- `admin backfill-state` truncates derived history and needs `rf_maint` (or the
  owner in a one-off job). Do not run it with `rf_api`, which has no
  `TRUNCATE`.
- Production passwords live only in Coolify. Never commit an `.env` or
  `.secrets` file, and never reuse the local development values.
