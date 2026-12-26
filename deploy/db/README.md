# Database roles

The schema is owned by the migration/owner role. Runtime processes connect with
one dedicated login role each, never with the owner or a superuser.
`scripts/bootstrap-db-roles.sh` creates and converges those roles; it is
idempotent and must run after every migration job so grants cover new tables.
The checker and bootstrap run as the owner; `check-db-roles.sh` also needs
`OWNER_DATABASE_URL`.

The current schema is migration `0069` (`EXPECTED_SCHEMA_VERSION` 69,
schema 69).
Migration `0069_itu_datahub_and_archive_bandwidth.sql` adds the approved
`ITU_DATAHUB_BANDWIDTH` source (ITU DataHub series 242/451, CC BY-NC-SA 3.0
IGO, offline CLI only), retires the legacy live `worldbank-bandwidth`
worker (`worker_catalog.enabled=false`), and keeps `WORLD_BANK_BANDWIDTH`
as an offline archival source (DataBank WDI Database Archives 2000–2008,
CC BY 4.0).
Migration `0068_api_partial_writes.sql` narrows the remaining partial API
writes: `source_catalog`/`worker_catalog` to `SELECT` + column-level
`UPDATE (enabled)`, `live_mesh_nodes`/`mesh_node_positions` to
`SELECT`/`DELETE`, `mesh_node_optouts` to `SELECT`/`INSERT`/`UPDATE` (no
`DELETE`), while `web_sdr_receivers` keeps full admin CRUD. Migration
`0067_api_worker_tables_read_only.sql` narrows `rf_api` to
`SELECT`-only on 52 worker-owned source/runtime tables the API reads but never
writes (legacy source tables, runtime bookkeeping/fetch tables, BTS derived
sites/members, and read-only live-worker tables). Migration
`0066_network_worker_spatial_ref.sql` grants `rf_network_worker`
`SELECT` on the PostGIS `spatial_ref_sys` SRID catalog for
`ST_DWithin`/`ST_Distance` on geography values; `rf_worker` stays denied.
Migration `0065_worker_roles.sql` adds the least-privilege worker roles
`rf_worker` (legacy `worker-runtime` sources) and `rf_network_worker`
(Wave 6/7 network sources) as NOLOGIN skeletons plus their exact table,
sequence, and function grants; `scripts/bootstrap-db-roles.sh` converges their
LOGIN/passwords. Workers no longer connect as `rf_api` or the cluster owner.
Migration `0064_worker_runtime_fixes.sql` adds the explicit `SKIPPED`
heartbeat/run status for intentional budget/gate skips and restores the
`rf_live` fetch-runtime grants (`SELECT` on `source_catalog`;
`SELECT/INSERT/UPDATE` on `fetch_budget`, `fetch_cache`, and `source_freshness`;
no `DELETE`).
Migration `0063_network_backbone.sql` (schema 63) adds the consolidated Wave 7
network backbone (22 tables, 21 bigserial sequences, source/worker seeds, and
grant convergence) with no new roles; full details are in the 0063 section below.
Migrations
`0060`–`0062` add the Wave 6 network layer with no new roles and six new
bigserial sequences (`network_cities_id_seq`, `network_city_boundaries_id_seq`,
`network_operators_id_seq`, `network_facilities_id_seq`,
`network_ixps_id_seq`, `network_import_runs_id_seq`):
`0060_network_source_gate.sql` adds `consent_required`/`consent_reference`/
`consent_date` to `source_catalog` (inheriting its existing grants; consent
evidence stays internal and is never returned by the API), enables
`NETWORK_INFRA`/`NETWORK_*` categories, and approves/enables `PEERINGDB` on
its AUP basis with `consent_required=false`; `0061_network_cities.sql` adds
`geo_countries`, `network_cities`, `network_city_external_refs`, and
`network_city_boundaries`; `0062_network_facilities.sql` adds
`network_operators`, `network_facilities`, `network_ixps`,
`network_facility_operators`, `network_ixp_members`,
`network_ixp_facilities`, and `network_import_runs`, plus the approved/enabled
`GEONAMES`/`GHSL_UCDB`/`EUROSTAT_GISCO`/`WIKIDATA` sources and
`geonames-cities-europe` worker seed. All eleven network/geography tables are
owner/CLI-written read-only reference/audit tables: only `rf_api` and
`rf_backup` receive `SELECT`; `rf_ingestor`, `rf_live`, `rf_watchdog`,
`rf_maint`, `rf_bts_matcher`, and `PUBLIC` are explicitly denied. The six
bigserial sequences are reserved for owner/CLI writes plus the deliberate
backup dump grant: `PUBLIC`, `rf_api`, `rf_ingestor`, `rf_live`,
`rf_watchdog`, `rf_maint`, and `rf_bts_matcher` have no sequence privileges;
only `rf_backup` keeps `USAGE, SELECT` for pg_dump sequence state (never
`UPDATE`, and it has no table write grant in those schemas). Full details are in the migration sections below;
`check-schema.sql`, `check-constraints.sql`, and `check-db-roles.sh` pin the
tables, constraints, seeds, sequences, and grants.

**`CREATEROLE` prerequisite:** the owner/migration role must be able to create
roles. Migration `0040` creates a NOLOGIN `rf_bts_matcher` skeleton and
migration `0065` creates NOLOGIN `rf_worker`/`rf_network_worker` skeletons so
fresh `#[sqlx::test]` databases have the real roles;
`bootstrap-db-roles.sh` then converges their LOGIN and passwords. Migration
`0041` adds the
`bts_site_aliases` stable-cluster table and its matcher/API grants; migration
`0042` adds the API-owned `bts_operator_mnc_aliases` admin map (API CRUD,
matcher SELECT only); migration `0043` adds the API-owned
`bts_match_overrides` review decisions (API CRUD, matcher SELECT only);
migration `0044` adds the append-only `bts_site_events` history stream, its
`alert_scan_state` cursor, and the `BTS_SITE` alert entity type (matcher
append/prune, watchdog and API SELECT only); migration `0046` adds the
API-owned personal `saved_map_views` and `user_favorites` tables (API DML,
backup SELECT, all other roles denied); migration `0047` adds the nullable
`watchdogs.station_id`/`bts_site_key` target columns and partial indexes;
migration `0048` adds the nullable quiet-hour pair, fixed `Europe/Warsaw`
timezone, `digest_enabled`, `digest_hour`, and `last_digest_at` columns with
their check constraints, also with no grant changes (existing `watchdogs`
privileges still apply); migration `0049` adds the API-owned
`watchdog_feed_tokens` table (one rotating Atom feed token per user, storing
only a SHA-256 token hash) with `rf_api` DML, `rf_backup` SELECT, and explicit
denials for all other service roles and PUBLIC; migration `0050` adds the
API-owned `push_subscriptions` table (per-user WebPush registrations and
delivery statistics) with `rf_api` DML, `rf_watchdog` SELECT/UPDATE/DELETE
without INSERT, `rf_backup` SELECT, and explicit denials for all other service
roles and PUBLIC; migration `0051` adds the SECURITY INVOKER
`notify_alert_event()` trigger function and its AFTER INSERT/AFTER UPDATE OF
status triggers on `alert_events`, publishing only the public alert envelope
on `rf_alert_events`, with PUBLIC EXECUTE revoked and EXECUTE granted only to
`rf_api` and `rf_watchdog` (no new tables, sequences, or roles); migration
`0052` adds the append-only `admin_audit_log` table (`rf_api` SELECT/INSERT
only plus `USAGE`/`SELECT` on `admin_audit_log_id_seq`, `rf_backup` SELECT,
explicit denials for every other service role and PUBLIC on table and
sequence; no new roles); migration `0053` adds the retention-prunable
`api_request_log` table (`rf_api` SELECT/INSERT/DELETE, deliberately no UPDATE
or TRUNCATE, `rf_backup` SELECT, explicit denials for every other service role
and PUBLIC on table and sequence; no new roles); migration `0054` adds
personal notification read/dismiss timestamps on `alert_events` with backfill
and indexes, the API-owned `user_preferences` table with checks and the shared
`updated_at` trigger, `rf_api` SELECT plus column-level
`UPDATE (read_at, dismissed_at)` only on `alert_events` (no table-level
UPDATE/INSERT/DELETE), `rf_watchdog` DML unchanged, `rf_backup` SELECT on both,
`rf_api` DML on `user_preferences`, and explicit denials for all other service
roles and PUBLIC; the migration-0059 SECURITY DEFINER
`queue_watchdog_test_alert(...)` helper keeps the API test-alert route working
without table-level `INSERT` on `alert_events` (EXECUTE only for `rf_api`,
PUBLIC and every other runtime role denied); migration `0055` adds the satellite pass-watchdog columns,
partial index, `SATELLITE` alert entity, and `rf_watchdog` SELECT on
`satellites`; migration `0056` adds the IMMUTABLE `rf_unaccent(text)` wrapper
and trigram GIN search indexes with EXECUTE restricted to `rf_api`,
`rf_ingestor`, and `rf_bts_matcher` (plus `similarity()` for `rf_api`; PUBLIC
EXECUTE on the extension `unaccent`/`similarity` functions and role grants
are converged by migration `0059` and the bootstrap);
migration `0057` adds the append-only `backup_runs` status history table
(`rf_backup` SELECT/INSERT plus `USAGE`/`SELECT` on `backup_runs_id_seq`,
`rf_api` SELECT only, explicit denials for every other service role and PUBLIC
on table and sequence; no new roles), and migration `0058` adds the
API-owned `feature_flags` operational flags table (`rf_api` DML, `rf_backup`
SELECT only, explicit denials for every other service role and PUBLIC; no new
roles or sequences). Migration `0059_alert_notify_bounds.sql` bounds the
`notify_alert_event()` `entity_id`/`title` payload (128/512 characters) and
converges PUBLIC EXECUTE on the extension functions `unaccent(regdictionary,
text)` and `similarity(text, text)` plus their runtime-role grants to the
bootstrap matrix (no new tables, roles, or sequences). The
Coolify
owner is the PostGIS superuser, so this works there; a managed owner without
`CREATEROLE` fails the migration.

## Roles

| Role | Used by | Access |
| --- | --- | --- |
| `rf_api` | API server | `CONNECT`; `USAGE` on `public`; `SELECT/INSERT/UPDATE/DELETE` on every public table, view, and materialized view except the bookkeeping tables, the SELECT-only `bts_site_aliases` alias table (migration 0041), the SELECT-only `bts_site_events` history stream (migration 0044), the append-only `admin_audit_log` table (migration 0052: only `SELECT`/`INSERT`, never `UPDATE`/`DELETE`/`TRUNCATE`), the retention-prunable `api_request_log` table (migration 0053: `SELECT`/`INSERT`/`DELETE`, never `UPDATE`/`TRUNCATE`), `alert_events` (migration 0054: only `SELECT` plus column-level `UPDATE (read_at, dismissed_at)`, never table-level `UPDATE`/`INSERT`/`DELETE` or other columns), and the append-only `backup_runs` status history (migration 0057: only `SELECT`, no `INSERT`/`UPDATE`/`DELETE`/`TRUNCATE`, no sequence access); the DML set includes the API-owned `bts_operator_mnc_aliases` admin map (migration 0042) and the API-owned `bts_match_overrides` review decisions (migration 0043), the API-owned personal `saved_map_views` and `user_favorites` tables (migration 0046), the API-owned `watchdog_feed_tokens` table (migration 0049), the API-owned `push_subscriptions` table (migration 0050), the API-owned `user_preferences` table (migration 0054), and the API-owned `feature_flags` table (migration 0058), and the API-owned `network_watchlist` and `network_curation_rules` tables (migration 0063); the 20 other 0063 network backbone tables are SELECT-only; 52 worker-owned source/runtime tables are SELECT-only (migration 0067: legacy `amateur_*`/`broadcast_*`/`external_*`/`env_*`/`space_weather_*`/satellite/maritime/`cell_sites`/`infra_atlas_probe`/`lorawan_gateways`/`numbering_plans`, runtime `fetch_budget`/`fetch_cache`/`source_freshness`/`worker_heartbeats`/`worker_runs`, `bts_sites`/`bts_site_members`, and read-only live tables `live_repeaters`/`live_repeater_history`/`live_sondes`/`sonde_positions`/`live_aprs`/`mesh_source_state`/`web_sdr_checks`); `EXECUTE` on the SECURITY INVOKER trigger function `notify_alert_event()` (migration 0051), the SECURITY DEFINER `queue_watchdog_test_alert(uuid, uuid, text, text, text, text)` helper for the watchdog test-alert route (migration 0059; `alert_events` itself stays without table-level `INSERT`), the search wrapper `rf_unaccent(text)` (migration 0056), and the ranking function `similarity(text, text)` (migration 0056); `SELECT` on `_sqlx_migrations` and `spatial_ref_sys`; `USAGE/SELECT` on sequences except `backup_runs_id_seq` (migration 0057), the **25 rf_backup-only 0061/0062/0063 network sequences** (the six Wave 6 `network_cities_id_seq`, `network_city_boundaries_id_seq`, `network_operators_id_seq`, `network_facilities_id_seq`, `network_ixps_id_seq`, `network_import_runs_id_seq` plus 19 non-API-owned 0063 bigserial sequences), and the **2 API-owned 0063 sequences** `network_watchlist_id_seq`/`network_curation_rules_id_seq`, where `rf_api` has only `USAGE` (never `SELECT`/`UPDATE`) while `rf_backup` keeps `USAGE, SELECT`. Together these are **27 restricted network sequences** (25 backup-only + 2 API-USAGE), not 21+25 double-counted. No `CREATE`, no `TRUNCATE`, no `TEMP`. |
| `rf_ingestor` | Scheduled ingest | `CONNECT`; `USAGE` on `public`; `TEMP`; DML on `stations`, `station_channels`, `station_sources`, `station_history`, `network_sites`, `operators`, `admin_boundaries`, `ingest_runs`, `registry_entries`, `reference_channels`, `reference_sectors`, `pkp_lines`, `pkp_gsm_r_segments`; `INSERT` on `station_state_history`, `station_channel_state_history`, `network_site_state_history`, `station_source_state_history`; `SELECT` on `city_centroids`, `city_centroid_unique`, and `spatial_ref_sys` (the PostGIS SRID catalog used to transform RADIOLINK permit coordinates); `USAGE/SELECT` on sequences except the API-only `admin_audit_log_id_seq` (migration 0052), `api_request_log_id_seq` (migration 0053), and rf_backup-only `backup_runs_id_seq` (migration 0057) plus the 27 restricted 0061/0062/0063 network sequences; `EXECUTE` on `rf_unaccent(text)` and `unaccent(regdictionary, text)` (migration 0056, needed when inserting/updating `stations` expression-index rows); no access to `admin_audit_log` (migration 0052), `api_request_log` (migration 0053), or `backup_runs` (migration 0057). No access to `users`, `sessions`, or `watchdogs`. |
| `rf_live` | Live workers | `CONNECT`; `USAGE` on `public`; `SELECT/INSERT/UPDATE/DELETE` on `live_repeaters`, `live_repeater_history`, `live_sondes`, `sonde_positions`, `live_aprs`, `live_mesh_nodes`, `mesh_node_positions`, `mesh_node_optouts`, `mesh_source_state`, `web_sdr_receivers`, `web_sdr_checks`, `worker_heartbeats`; `SELECT` on `worker_catalog` and `source_catalog`; `SELECT/INSERT/DELETE` on `worker_runs`; `SELECT/INSERT/UPDATE` (never `DELETE`) on `fetch_budget`, `fetch_cache`, and `source_freshness`; `USAGE/SELECT` on sequences except the API-only `admin_audit_log_id_seq` (migration 0052), `api_request_log_id_seq` (migration 0053), and rf_backup-only `backup_runs_id_seq` (migration 0057) plus the 27 restricted 0061/0062/0063 network sequences; no access to `admin_audit_log`, `api_request_log`, or `backup_runs`. No access to `users` or `sessions`; no station history writes. |
| `rf_watchdog` | Watchdog | `CONNECT`; `USAGE` on `public`; DML on `watchdogs`, `alert_events`, `alert_scan_state` (alert_events DML including INSERT unchanged by migration 0054); `EXECUTE` on the SECURITY INVOKER trigger function `notify_alert_event()` (migration 0051) and is denied `EXECUTE` on the `queue_watchdog_test_alert(uuid, uuid, text, text, text, text)` helper (migration 0059; `rf_api`-only) while keeping its `alert_events` DML; no access to `user_preferences` (migration 0054); `SELECT/UPDATE/DELETE` (never `INSERT`) on `push_subscriptions` (migration 0050: read subscriptions, update delivery stats, delete stale 404/410 rows); `SELECT` on `worker_heartbeats`, `station_history`, `station_channel_state_history`, `live_repeater_history`, `live_repeaters`, `ingest_runs`, `stations` (channel alerts read the current station row), `bts_site_events` (migration 0044), and `satellites` (migration 0055: TLE pass predictions; the bot never returns or logs TLE lines); no access to `admin_audit_log` or `admin_audit_log_id_seq` (migration 0052), `api_request_log` or `api_request_log_id_seq` (migration 0053), or `backup_runs` or `backup_runs_id_seq` (migration 0057); `USAGE/SELECT` on sequences except those excluded sequences (and the 27 restricted 0061/0062/0063 rf_backup-only network sequences). No writes to `users` or `sessions`; no access to `watchdog_feed_tokens` (migration 0049); no history, BTS-event, or heartbeat writes. |
| `rf_backup` | `pg_dump` + backup status | `CONNECT`; `USAGE` on `public`; `SELECT` on every public table, view, and materialized view, plus append-only `INSERT` on `backup_runs` (migration 0057: `SELECT`/`INSERT` only, never `UPDATE`/`DELETE`/`TRUNCATE`; it still writes no other table); `USAGE/SELECT` on sequences (including `backup_runs_id_seq` and the 27 restricted 0061/0062/0063 network bigserial sequences, which keep only `USAGE, SELECT` for this role). No other writes, no `TEMP`. |
| `rf_maint` | State-history backfill | `CONNECT`; `USAGE` on `public`; DML on `station_history`, `station_state_history`, `station_channel_state_history`, `network_site_state_history`, `alert_scan_state`; `TRUNCATE` on the three state-history tables; `SELECT` on `operators`, `station_history`, `network_sites`; `USAGE/SELECT` on sequences except the API-only `admin_audit_log_id_seq` (migration 0052), `api_request_log_id_seq` (migration 0053), and rf_backup-only `backup_runs_id_seq` (migration 0057) plus the 27 restricted 0061/0062/0063 network sequences; no access to `admin_audit_log`, `api_request_log`, or `backup_runs`. No `TEMP`. |
| `rf_bts_matcher` | DB-only derived `bts-matcher` worker | `CONNECT`; `USAGE` on `public`; `SELECT` on `network_sites`, `cell_sites`, `operators`, `spatial_ref_sys` (the PostGIS SRID catalog behind `ST_Transform`/`ST_ClusterDBSCAN`), `source_catalog`, `source_freshness`, `worker_catalog`, `worker_heartbeats` (the runtime upsert preserves `last_success_at`), `bts_operator_mnc_aliases` (SELECT only, migration 0042), `bts_match_overrides` (SELECT only, migration 0043), and `alert_scan_state` (SELECT only, migration 0044); `INSERT/UPDATE` on `worker_heartbeats`, `worker_runs`, `source_freshness`; `SELECT/INSERT/UPDATE/DELETE` on `bts_sites`, `bts_site_members`, `bts_site_aliases` (migration 0041); append-only `SELECT/INSERT/DELETE` on `bts_site_events` (migration 0044, never `UPDATE`); `USAGE` on `bts_site_members_id_seq`, `bts_site_events_id_seq`, and `worker_runs_id_seq` only; `EXECUTE` on `rf_unaccent(text)` and `unaccent(regdictionary, text)` (migration 0056, needed when rebuilding `bts_sites` expression-index rows). No DML on `network_sites`/`cell_sites`/`bts_operator_mnc_aliases`/`bts_match_overrides`/`alert_scan_state`/`spatial_ref_sys`, no `TEMP`, no other sequence privileges. |
| `rf_worker` | Legacy `worker-runtime` apps (RepeaterBook, RadioID, UKE, amateur, aviation, satellite, maritime, space-weather, environment, RIPE Atlas, OpenCelliD) | `CONNECT`; `USAGE` on `public`; `SELECT` on `source_catalog`, `worker_catalog`, `amateur_optouts`; `SELECT/INSERT/UPDATE` on `fetch_budget`, `source_freshness`, `worker_heartbeats`, plus `SELECT/INSERT/UPDATE/DELETE` on `fetch_cache`; `SELECT/UPDATE` on `manual_imports`; `INSERT` on `worker_runs` and `broadcast_transmitter_history`; `INSERT/DELETE` on `external_site_channels`; `SELECT/INSERT/UPDATE/DELETE` on `amateur_nodes`, `amateur_reflectors`, `amateur_talkgroups`, `broadband_sites`, `callsign_directory`, `external_airport_frequencies`, `external_airports`, `external_bathymetry_contours`, `external_equipment_stations`, `external_maritime_features`, `external_navaids`, `external_runways`, `external_seabed_habitats`, `external_sites`, `numbering_plans`; `SELECT/INSERT/UPDATE` on `amateur_networks`, `broadcast_multiplexes`, `broadcast_networks`, `broadcast_sites`, `broadcast_transmitters`, `cell_sites`, `env_current`, `env_stations`, `external_airspaces`, `external_equipment`, `external_operators`, `infra_atlas_probe`, `lorawan_gateways`, `satellite_transponders`, `satellites`, `space_weather_*`; `USAGE` only on the 22 sequences for those bigserial tables plus `worker_runs_id_seq`; `EXECUTE` on `rf_unaccent(text)` and `unaccent(regdictionary, text)`. No API/user/watchdog/BTS/network/regulatory tables, no `TEMP`, no `similarity()`/`notify_alert_event()`/`queue_watchdog_test_alert(...)`. |
| `rf_network_worker` | Wave 6/7 network workers (`geonames-cities-europe`, `c13-peeringdb`, `osm-network-routes`, `emodnet-ha-cables`, `cloudflare-radar`, `network-history-snapshot`; legacy `worldbank-bandwidth` retired/disabled in 0069) | `CONNECT`; `USAGE` on `public`; `SELECT` on `source_catalog`, `worker_catalog`, `geo_countries`, `network_asns`, `network_coverage_stats`, `network_coverage_units`, `network_performance_samples`, `network_watchlist`, `spatial_ref_sys` (migration 0066; geography distance functions), `watchdogs`; `SELECT/INSERT/UPDATE` on `fetch_budget`, `fetch_cache`, `source_freshness`, `worker_heartbeats`; `SELECT/INSERT` on `worker_runs` and `alert_events`; `INSERT` on `network_import_runs`; `SELECT/INSERT/UPDATE` on `network_cities`, `network_city_external_refs`, `network_country_bandwidth`, `network_facilities`, `network_facility_operators`, `network_ixp_facilities`, `network_ixp_members`, `network_ixps`, `network_landing_points`, `network_network_metrics`, `network_operators`, `network_outage_events`, `network_route_segments`, `network_routes`; `SELECT/INSERT/DELETE` on `network_change_events`; `SELECT/INSERT/UPDATE/DELETE` on `network_entity_snapshots`, `network_route_landings`, `network_trend_points`; `USAGE` only on the 15 sequences for those bigserial tables plus `worker_runs_id_seq`; `EXECUTE` on `rf_unaccent(text)`, `unaccent(regdictionary, text)`, and `notify_alert_event()`. No legacy/API/user/regulatory tables, no `TEMP`, no `similarity()`/`queue_watchdog_test_alert(...)`. |

`rf_ingestor` also reads the `city_centroid_unique` view used by geocoding.
`rf_watchdog` reads `stations` for channel alert titles and coordinates.
Everything else follows the platform grant matrix, including the denials; the
checker iterates every public relation (`r`, `p`, `v`, `f`, `m`), so a missing
or extra privilege fails CI. For search functions (migration 0056/0065),
`rf_api`, `rf_ingestor`, `rf_bts_matcher`, `rf_worker`, and
`rf_network_worker` have `EXECUTE` on `rf_unaccent(text)` and its underlying
`unaccent(regdictionary, text)`; `rf_api` also has `EXECUTE` on
`similarity(text, text)` for ranking. `rf_live`, `rf_watchdog`, `rf_backup`,
`rf_maint`, all other runtime roles for `similarity()`, and PUBLIC are denied
those functions. Migration 0059 revokes DEFAULT PUBLIC EXECUTE on `unaccent` and
`similarity` and converges the role grants with `bootstrap-db-roles.sh`, so a
freshly migrated database matches the bootstrap matrix even before it runs.
For backup status (migration
0057), `rf_backup` has append-only `SELECT`/`INSERT` on `backup_runs` and
`USAGE`/`SELECT` on `backup_runs_id_seq`; `rf_api` has `SELECT` on
`backup_runs` only; every other service role and PUBLIC are denied both. For
feature flags (migration 0058), `rf_api` has `SELECT/INSERT/UPDATE/DELETE` on
`feature_flags`, `rf_backup` has `SELECT`, and every other service role and
PUBLIC are denied the table. For alert notify bounds (migration 0059/0065),
`notify_alert_event()` keeps `EXECUTE` only for `rf_api`, `rf_watchdog`, and
`rf_network_worker` (which appends `NETWORK_CHANGE` alerts) with PUBLIC and
the other runtime roles denied. The migration's
`queue_watchdog_test_alert(uuid, uuid, text, text, text, text)` SECURITY
DEFINER helper is executable only by `rf_api`; PUBLIC and every other
runtime role (including `rf_watchdog`) are denied. It is the sole permitted
SECURITY DEFINER function in `public`; `check-db-roles.sh` asserts all
function grants and denials.

## BTS site events

`bts_site_events` (migration `0044`) is the matcher's append-only BTS
change stream: `BTS_NEW`, `BTS_CHANGED`, `BTS_MATCH_CHANGED`, and
`BTS_EXPIRED` rows keyed by `site_key`. It is history, not a derived snapshot:

- There is deliberately **no foreign key** to `bts_sites` or
  `bts_site_members`. The matcher deletes and rebuilds that derived layer on
  every run; an FK would either block the rebuild or cascade the history away.
  A `site_key` that no longer exists is simply an old event.
- Retention is **30 days by `created_at`**, and the pruning job may delete only
  rows with `id <= alert_scan_state.last_id` for the `bts_site_events` stream.
  The cursor is seeded at zero, so a fresh database starts at the beginning of
  the stream, and a lagging watchdog can never lose an unconsumed event to
  retention. If the cursor row is missing, the retention pass deletes nothing.
- `summary` is sanitized JSONB (a JSON object, checked by
  `bts_site_events_summary_object_chk`). Raw source payloads are never copied
  into it; the raw UKE/OpenCelliD rows remain in their source tables.
- The matcher gets `SELECT/INSERT/DELETE` on the table plus `USAGE` on
  `bts_site_events_id_seq`, and `SELECT` on `alert_scan_state`. It cannot
  `UPDATE` the table. `rf_watchdog` and `rf_api` get `SELECT` only; `rf_backup`
  gets the generic `SELECT`; `rf_ingestor`, `rf_live`, and `rf_maint` get
  nothing.
- `alert_events_entity_chk` accepts `BTS_SITE`; watchdog alerts for this stream
  use that entity type. Both the migration and `bootstrap-db-roles.sh` carry
  the grant matrix, and `check-db-roles.sh` asserts it.
- Migration `0045` adds read-path indexes only: `(snapshot_date, station_id)` on
  `station_state_history` and `station_channel_state_history`, `(snapshot_date)`
  on `station_history` (replacing the earlier descending key), and
  `(created_at DESC, id DESC)` / `(event_type, created_at DESC, id DESC)` on
  `bts_site_events` for the changes feed and station diff. No table, sequence,
  or privilege changes are introduced, so the role matrix above is unchanged.

## Saved map views and favorites (migration 0046)

`saved_map_views` and `user_favorites` are API-owned personal tables:

- `saved_map_views` stores up to 50 named map queries per user (case-insensitive
  unique name per user, `btrim(name) <> ''`, query length ≤ 2000). A
  `BEFORE UPDATE` trigger uses the shared `set_updated_at()` function.
- `user_favorites` stores up to 200 idempotent favorites per user keyed by
  `(user_id, entity_type, entity_key)` with `entity_type` in
  `STATION`/`BTS_SITE`/`REPEATER` and key length 1–128. It has no foreign key
  to the current entity tables; the API resolves labels and availability at
  read time and removes both tables' rows on user delete via cascade.
- `rf_api` gets `SELECT/INSERT/UPDATE/DELETE` on both tables (guarded by
  `pg_roles` in the migration because bootstrap may run later). `rf_backup`
  gets `SELECT` from the generic relation loop. `rf_ingestor`, `rf_live`,
  `rf_watchdog`, `rf_maint`, and `rf_bts_matcher` have no access; the bootstrap
  and `check-db-roles.sh` converge and assert the same matrix with no new roles
  or sequences.

## Watchdog station and BTS targets (migration 0047)

Migration `0047_watchdog_targets.sql` extends the existing `watchdogs` table:

- `station_id uuid REFERENCES stations(id) ON DELETE SET NULL` targets one
  licensed station; `bts_site_key text` targets one derived BTS site using the
  canonical `uke:<16 hex>` / `cell:<id>` shape. `bts_site_key` deliberately has
  no foreign key because `bts_sites` is a rebuildable derived layer; the API
  validates the target against the current layer at write time.
- `watchdogs_target_chk` is replaced so a watchdog still requires at least one
  of `center_point`, `teryt_code`, `freq_min_hz`, `station_id`, or
  `bts_site_key`. Partial indexes `watchdogs_station_idx` and
  `watchdogs_bts_site_idx` cover the nullable target columns.
- Grants are unchanged: `rf_api` and `rf_watchdog` keep DML on `watchdogs`,
  `rf_backup` keeps SELECT, and all other service roles keep their existing
  denials. No new tables, sequences, or roles are created, so
  `bootstrap-db-roles.sh` and `check-db-roles.sh` need no grant changes.

## Watchdog quiet hours and daily digest (migration 0048)

Migration `0048_watchdog_schedule_digest.sql` extends the existing `watchdogs`
table with scheduling and digest settings:

- `quiet_hours_start_min` and `quiet_hours_end_min` are paired nullable
  `smallint` minutes since local midnight (`Europe/Warsaw`): both null or both
  in 0–1439 and distinct. `quiet_hours_timezone` is `text NOT NULL DEFAULT
  'Europe/Warsaw'` and is pinned to that value by `watchdogs_quiet_tz_chk`.
- `digest_enabled` is `boolean NOT NULL DEFAULT false`, `digest_hour` is
  `smallint NOT NULL DEFAULT 8` with a 0–23 check, and `last_digest_at` is a
  nullable `timestamptz` written by the watchdog bot.
- Constraints `watchdogs_quiet_pair_chk`, `watchdogs_quiet_range_chk`,
  `watchdogs_quiet_diff_chk`, `watchdogs_quiet_tz_chk`, and
  `watchdogs_digest_hour_chk` enforce the invariants at the database boundary.
- Grants are unchanged: `rf_api` and `rf_watchdog` keep DML on `watchdogs`,
  `rf_backup` keeps SELECT, and all other service roles keep their existing
  denials. No new tables, sequences, or roles are created, so
  `bootstrap-db-roles.sh` and `check-db-roles.sh` need no grant changes.

## Watchdog Atom feed tokens (migration 0049)

Migration `0049_watchdog_feed_tokens.sql` adds the per-user rotating Atom alert
feed token table:

- `watchdog_feed_tokens` has `user_id uuid PRIMARY KEY REFERENCES users(id) ON
  DELETE CASCADE`, `token_hash char(64) NOT NULL UNIQUE`, `created_at
  timestamptz NOT NULL DEFAULT now()`, and nullable `last_used_at timestamptz`.
  At most one active token exists per user; rotation overwrites the row (the
  previous token stops working immediately) and revocation deletes it.
- Only the SHA-256 hex digest of the raw `rfwf_` token is stored; the raw token
  is returned once by `POST /api/v1/watchdogs/feed-token`. GET never returns
  the token or hash, and the public feed updates `last_used_at` on use.
- Grants: `rf_api` gets `SELECT/INSERT/UPDATE/DELETE` for management and the
  public feed lookup/update; `rf_backup` gets `SELECT`; `rf_ingestor`,
  `rf_live`, `rf_watchdog`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are
  explicitly denied. The migration guards the `rf_api`/`rf_backup` grants by
  `pg_roles`; `bootstrap-db-roles.sh` converges the same matrix and
  `check-db-roles.sh` asserts it. No new roles, sequences, or triggers are
  introduced.

## WebPush subscriptions (migration 0050)

Migration `0050_webpush_subscriptions.sql` adds `push_subscriptions`, the
per-user browser WebPush registration table:

- Columns: `id uuid PRIMARY KEY DEFAULT gen_random_uuid()`, `user_id uuid NOT
  NULL REFERENCES users(id) ON DELETE CASCADE`, `endpoint text NOT NULL`,
  `p256dh text NOT NULL`, `auth text NOT NULL`, nullable `user_agent text`,
  `created_at timestamptz NOT NULL DEFAULT now()`, nullable `last_success_at`
  and `last_failure_at`, and `failure_count int NOT NULL DEFAULT 0`.
- Constraints: `push_subscriptions_user_endpoint_uq UNIQUE (user_id, endpoint)`,
  `push_subscriptions_endpoint_chk` (`endpoint ~ '^https://'` and character
  length 12–2048), `push_subscriptions_keys_chk` (`p256dh` length 16–256 and
  `auth` length 8–128), and `push_subscriptions_failure_chk` (`failure_count >=
  0`). `push_subscriptions_user_idx` indexes `user_id`.
- Grants: `rf_api` gets `SELECT/INSERT/UPDATE/DELETE` for subscription
  management; `rf_watchdog` gets `SELECT/UPDATE/DELETE` without `INSERT` for
  delivery, stats, and stale-row cleanup; `rf_backup` gets `SELECT`;
  `rf_ingestor`, `rf_live`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are
  explicitly denied. The migration guards the role grants by `pg_roles`;
  `bootstrap-db-roles.sh` converges the same matrix and `check-db-roles.sh`
  asserts it. No new roles, sequences, or triggers are introduced.

## Real-time alert notifications (migration 0051)

Migration `0051_realtime_notify.sql` adds `notify_alert_event()` and two
triggers on `alert_events`:

- `alert_events_notify_insert` (`AFTER INSERT`) and
  `alert_events_notify_update` (`AFTER UPDATE OF status`) call
  `notify_alert_event()` for each row.
- The function calls `PERFORM pg_notify('rf_alert_events', json_build_object(
  'id', ..., 'user_id', ..., 'watchdog_id', ..., 'event_type', ...,
  'entity_type', ..., 'entity_id', ..., 'status', ..., 'title', ...,
  'created_at', ... )::text)` and returns `NULL`. The payload is deliberately
  small and safe: it excludes `body`, `payload`, `dedupe_key`, and watchdog
  endpoints.
- The function is `SECURITY INVOKER`. PUBLIC EXECUTE is revoked; only the
  trusted alert writers `rf_api` and `rf_watchdog` receive `EXECUTE`, while
  `rf_ingestor`, `rf_live`, `rf_backup`, `rf_maint`, and `rf_bts_matcher` are
  denied. Table grants on `alert_events` are unchanged and no new tables,
  sequences, or roles are introduced.
- Migration `0059_alert_notify_bounds.sql` keeps that contract but receives
  `left(NEW.entity_id, 128)` and `left(NEW.title, 512)` so worst-case JSON
  escaping stays below the 8 KB NOTIFY limit; oversized alert rows still
  insert and publish a bounded envelope.

## Admin audit log (migration 0052)

Migration `0052_admin_audit_log.sql` adds the append-only `admin_audit_log`
table for state-changing admin API requests:

- Columns: `id bigserial PRIMARY KEY`, nullable `actor_user_id uuid REFERENCES
  users(id) ON DELETE SET NULL`, `actor_username text NOT NULL` (1–128
  chars), `action text NOT NULL` (1–120 chars), `target_type text NOT NULL`,
  nullable `target_id text`, `outcome text NOT NULL` (`SUCCESS`, `DENIED`,
  `ERROR`), `detail jsonb NOT NULL DEFAULT '{}'` constrained to a JSON object,
  nullable `source_ip inet`, and `created_at timestamptz NOT NULL DEFAULT
  now()`. Indexes cover `(created_at DESC, id DESC)`, `(actor_user_id,
  created_at DESC)`, and `(action, created_at DESC)`.
- Grants: `rf_api` gets `SELECT` and `INSERT` on the table only (the generic
  DML loop is explicitly narrowed so `rf_api` never has `UPDATE`, `DELETE`, or
  `TRUNCATE`) plus `USAGE`/`SELECT` on `admin_audit_log_id_seq`. `rf_backup`
  gets `SELECT` on the table and keeps the generic `USAGE`/`SELECT` sequence
  grant used for dumps. `rf_ingestor`, `rf_live`, `rf_watchdog`, `rf_maint`,
  `rf_bts_matcher`, and `PUBLIC` are explicitly denied on the table and
  sequence. The migration guards role grants by `pg_roles`;
  `bootstrap-db-roles.sh` converges the same matrix (including revoking the
  generic sequence grant from PUBLIC and the five runtime roles) and
  `check-db-roles.sh` asserts the append-only table list, sequence privileges
  and denials, and table/sequence PUBLIC ACLs. No new roles are introduced.
- `detail` stores only `{"method": ..., "path": ...}`; request bodies, query
  strings, headers, cookies, passwords, and tokens are never recorded.
- Retention is 365 days and is a manual owner/migration operation (no runtime
  `DELETE` grant):

  ```sql
  DELETE FROM admin_audit_log WHERE created_at < now() - interval '365 days';
  ```

  Operations and verification steps are in the
  [admin audit runbook](../../docs/runbooks/admin-audit.md).

## API request log (migration 0053)

Migration `0053_api_request_log.sql` adds the retention-prunable
`api_request_log` table for operational API request metadata:

- Columns: `id bigserial PRIMARY KEY`, `created_at timestamptz NOT NULL
  DEFAULT now()`, nullable `user_id uuid REFERENCES users(id) ON DELETE SET
  NULL`, nullable `username text`, `method varchar(8) NOT NULL` (`GET`, `POST`,
  `PUT`, `PATCH`, `DELETE`, `HEAD`, `OPTIONS`), `route text NOT NULL` (1–300
  chars), nullable `query text` (≤ 1000 chars), `query_keys text[] NOT NULL
  DEFAULT '{}'`, `status smallint NOT NULL` (100–599), `duration_ms integer NOT
  NULL` (≥ 0), nullable `response_bytes bigint` (≥ 0), nullable `source_ip
  inet`, and nullable `user_agent text` (≤ 300 chars). Indexes cover
  `(created_at DESC, id DESC)`, `(user_id, created_at DESC)`,
  `(route, created_at DESC)`, and `(status, created_at DESC)`.
- Grants: `rf_api` gets `SELECT`, `INSERT`, and `DELETE` (retention pruning;
  explicitly no `UPDATE` or `TRUNCATE`) plus `USAGE`/`SELECT` on
  `api_request_log_id_seq`; `rf_backup` gets `SELECT`; `rf_watchdog`,
  `rf_ingestor`, `rf_live`, `rf_maint`, `rf_bts_matcher`, and `PUBLIC` are
  explicitly denied on the table and sequence. The migration guards role
  grants by `pg_roles`; `bootstrap-db-roles.sh` converges the same matrix
  (including revoking the generic sequence grant from the other five roles)
  and `check-db-roles.sh` asserts it. No new roles are introduced.
- Request bodies, cookies, auth/CSRF headers, raw feed tokens, and raw values
  of sensitive query keys are never stored; routes are normalized (UUID,
  numeric, `uke:`, and `cell:` segments become `:id`; the public feed token is
  masked as `[redacted]`) and sensitive query values become `[redacted]`.
- Retention defaults to 30 days (clamped 1–365 via
  `API_REQUEST_LOG_RETENTION_DAYS`); the API writer batches asynchronously
  (100 rows or 500 ms) over a bounded non-blocking queue and the pruner deletes
  rows older than the window in batches of 10,000 every 6 hours. Set
  `API_REQUEST_LOG_ENABLED=false` to disable all three.

Operations, env configuration, and RODO notes are in the
[API request log runbook](../../docs/runbooks/api-request-log.md).

## Notification center and preferences (migration 0054)

Migration `0054_notification_center.sql` adds the personal notification center
state and user preferences:

- `alert_events` gains nullable `read_at`/`dismissed_at` timestamps; existing
  rows are backfilled as read with `COALESCE(sent_at, created_at)`. Indexes
  `alert_events_user_unread_idx` (partial `(user_id, created_at DESC) WHERE
  read_at IS NULL AND dismissed_at IS NULL`) and
  `alert_events_user_created_idx2` (`(user_id, created_at DESC, id DESC)`)
  serve the unread count and filtered notification list.
- `user_preferences` is keyed by `user_id uuid PRIMARY KEY REFERENCES users(id)
  ON DELETE CASCADE`, with `toast_enabled` (default true), `sound_enabled`
  (default false), nullable `default_map_query` (≤ 2000 chars),
  `frequency_unit varchar(10)` in `auto|mhz|ghz` (default `auto`),
  `distance_unit varchar(5)` in `km|mi` (default `km`), and
  `updated_at timestamptz NOT NULL DEFAULT now()` maintained by the shared
  `set_updated_at()` trigger.
- Grants: `rf_api` on `alert_events` gets `SELECT` plus column-level
  `UPDATE (read_at, dismissed_at)` only (no table-level UPDATE, INSERT, or
  DELETE and no UPDATE on any other column); `rf_watchdog` keeps its existing
  `alert_events` DML including INSERT; `rf_backup` gets `SELECT`;
  `rf_ingestor`, `rf_live`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are
  denied. On `user_preferences`, `rf_api` gets
  `SELECT/INSERT/UPDATE/DELETE`, `rf_backup` gets `SELECT`, and
  `rf_ingestor`, `rf_live`, `rf_watchdog`, `rf_maint`, `rf_bts_matcher`, and
  PUBLIC are denied. The migration guards role grants by `pg_roles`;
  `bootstrap-db-roles.sh` converges the same matrix and `check-db-roles.sh`
  asserts the column-level allowlist, table-level denials, and PUBLIC ACLs. No
  new roles or sequences are introduced. Because this leaves `rf_api` without
  table-level `INSERT`, `POST /api/v1/watchdogs/{id}/test` queues its fixed
  `TEST` alert through the migration-0059 SECURITY DEFINER helper
  `queue_watchdog_test_alert(...)` described below.

Migration `0055_satellite_pass_watch.sql` adds nullable
`watchdogs.satellite_norad_id` with foreign key
`REFERENCES satellites(norad_cat_id) ON DELETE RESTRICT`,
`satellite_min_elevation_deg` (`smallint NOT NULL DEFAULT 10`, 0–90), and
`satellite_notify_before_min` (`smallint NOT NULL DEFAULT 15`, 0–180), widens
`watchdogs_target_chk` with the satellite target, adds
`watchdogs_satellite_chk` requiring `center_point` for a satellite target,
creates partial index `watchdogs_satellite_idx`, extends
`alert_events_entity_chk` with `SATELLITE`, and grants `rf_watchdog` `SELECT`
on `satellites` (guarded by `pg_roles`); `rf_api` keeps its existing DML on
`satellites` and `watchdogs`.

## Role convergence

Every run creates a missing role with `\gexec` and converges an existing one
with:

```sql
ALTER ROLE <role> LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'<var>';
```

It also revokes every role membership involving a service role (in both
directions), including any membership in the owner/superuser role. This means a
pre-existing `rf_backup` with `SUPERUSER` or an owner membership is demoted by
the next bootstrap, not left privileged. `check-db-roles.sh` asserts the
attributes and the absence of memberships.

Only `rf_ingestor` keeps `TEMP`, because the ingestor creates temporary dedupe
tables. `PUBLIC` loses `TEMP` as well, so no other role can use a temporary
table trigger as an escalation path.

## History triggers

`stations`, `station_channels`, `network_sites`, and `station_sources` have
append-only `*_state_history` triggers. The trigger functions stay exactly as
migrations 0007 and 0011 define them: `SECURITY INVOKER`. The bootstrap does
not change function security and does not create a definer owner role.

Because the triggers run with the invoker's privileges, `rf_ingestor` receives
direct `INSERT` on the four derived history tables. That is the only extra
write the trusted station writer needs; it does not receive
`SELECT`/`UPDATE`/`DELETE`/`TRUNCATE` there. `rf_backup`, `rf_live`, and
`rf_watchdog` have no write privilege on those tables. Public `EXECUTE` on the
four trigger functions is revoked; only `rf_api` and `rf_ingestor` (the trusted
writers) may call them.

Migration 0051 also adds `notify_alert_event()`, the `alert_events` AFTER
INSERT and AFTER UPDATE OF status trigger that sends the small public alert
envelope on the `rf_alert_events` PostgreSQL channel for the API's SSE stream.
It is likewise `SECURITY INVOKER`, only calls `pg_notify`, and never copies
`body`, `payload`, `dedupe_key`, or watchdog endpoints into the payload.
`PUBLIC` has no `EXECUTE`; only `rf_api` and `rf_watchdog` (the trusted alert
writers) are granted `EXECUTE`, and every other service role is explicitly
denied. The migration itself revokes PUBLIC access and guards role grants with
`pg_roles`; `bootstrap-db-roles.sh` converges the same matrix. Migration 0052
adds the append-only `admin_audit_log` table with the `rf_api`
`SELECT`/`INSERT`-only grant and explicit denials described above; see the
[admin audit runbook](../../docs/runbooks/admin-audit.md). Migration 0053 adds
the retention-prunable `api_request_log` table with `rf_api`
`SELECT`/`INSERT`/`DELETE` (never `UPDATE`/`TRUNCATE`), `rf_backup` `SELECT`,
and explicit denials on the table and sequence; see the
[API request log runbook](../../docs/runbooks/api-request-log.md). Migration
0054 adds notification read/dismiss timestamps to `alert_events` (existing
rows backfilled as read from `sent_at`/`created_at`; unread partial and list
indexes), the per-user `user_preferences` table with its checks and
`set_updated_at()` trigger, `rf_api` column-level
`UPDATE (read_at, dismissed_at)` on `alert_events` (SELECT plus those two
columns only), `rf_watchdog` DML unchanged, `rf_backup` SELECT on both tables,
`rf_api` DML on `user_preferences`, and explicit denials for every other
service role and PUBLIC; no new roles or sequences.

`check-db-roles.sh` asserts that every trigger function is `SECURITY INVOKER`
(the only permitted `SECURITY DEFINER` function is the 0059
`queue_watchdog_test_alert(...)` helper), that `PUBLIC` has no `EXECUTE` on
them, that only `rf_api` and `rf_watchdog` can execute `notify_alert_event()`,
that only `rf_api` can execute `queue_watchdog_test_alert(...)` while PUBLIC
and every other service role are denied, and that `rf_ingestor` has `INSERT`
but no other privilege on the four history tables. If a database still carries
the old `SECURITY DEFINER` state from an unreleased test, reset it manually
with `ALTER FUNCTION ... SECURITY INVOKER RESET search_path`; the bootstrap
deliberately does not do that.

PostGIS gives `PUBLIC` `SELECT` on `geography_columns` and `geometry_columns`;
the bootstrap revokes it and lets `rf_api`/`rf_backup` receive their normal
relation grants instead.

## Bootstrap and checks

Required environment:

- `OWNER_DATABASE_URL` — owner/migration connection string. Never set it on a
  runtime resource. It is also used by `check-db-roles.sh`.
- `RF_API_PASSWORD`, `RF_INGESTOR_PASSWORD`, `RF_LIVE_PASSWORD`,
  `RF_WATCHDOG_PASSWORD`, `RF_BACKUP_PASSWORD`, `RF_MAINT_PASSWORD`,
  `RF_BTS_MATCHER_PASSWORD`, `RF_WORKER_PASSWORD`,
  `RF_NETWORK_WORKER_PASSWORD` — one generated password per role. A missing or
  empty value aborts the script.

```bash
set -a && . ./.env && set +a
./scripts/bootstrap-db-roles.sh
./scripts/check-db-roles.sh
```

**Prerequisites:** both `psql` and `python3` are required. The pinned
`postgis/postgis:18-3.7` image has `psql` but no `python3`, so a bare PostGIS
terminal is insufficient unless `python3` is installed there. The scripts fall
back to the Docker `psql` client when the host has no `psql`, but still need a
host `python3` (or the equivalent in the one-off container). They fail at
startup with `python3 is required to parse *_DATABASE_URL; install python3 or
run from a host that has it` when it is missing.

Connection URLs may carry `sslmode`, `connect_timeout`, `application_name`,
`sslrootcert`, `sslcert`, and `sslkey`. The scripts map the TLS/timeout values
to the matching `PG*` variables for `psql`/`pg_dump` and preserve the full
query string when rebuilding a URL for `sqlx` or the API. Unknown options fail
closed with `unsupported connection URL option: <name>`.
`scripts/check-db-url.sh` is the focused regression check for this parsing.

The script creates roles with `\gexec`, sets each password with
`ALTER ROLE ... PASSWORD :'var'`, resolves the database name with
`SELECT current_database() AS db_name \gset`, and applies all grants in one
transaction. Role passwords are read by psql with `\getenv`; the owner
connection and role connections use scoped `PG*`/`PGPASSWORD` variables, not a
URL in psql arguments. No secret is printed. The connection string and
`PGPASSWORD` necessarily exist in the child process environment (visible to
the same OS user through `/proc`); they are never command arguments.

`check-db-roles.sh` asserts the matrix, including the denials:

- `rf_ingestor` cannot `SELECT users` or `SELECT sessions`, and has `INSERT`
  but no other privilege on the four history tables.
- `rf_api` can `SELECT` but not `INSERT` `_sqlx_migrations`.
- `rf_maint` can `TRUNCATE station_state_history`.
- `rf_backup`, `rf_live`, and `rf_watchdog` cannot write history tables.
- `PUBLIC` cannot create objects in `public`, read the bookkeeping tables, use
  `TEMP`, or execute the trigger functions.
- Every service role is a non-superuser, non-createdb, non-createrole,
  non-replication, non-bypassrls login with no memberships.

When the host has no `psql`, both scripts run a throwaway
`postgis/postgis:18-3.7` client with `--network host`. The container receives
the `PG*` variable names, never their values on the command line.

## Runtime behavior smoke

`scripts/role-smoke.sh` starts `api-server` with `DATABASE_URL` set to
`RF_API_DATABASE_URL`, creates a temporary admin through the same role, logs
in, and asserts `200` from `/api/v1/auth/me`, the station MVT tile,
`/api/v1/scan`, and `/api/v1/live/summary`. It then extracts the `rf_csrf`
cookie and proves the authenticated write path as `rf_api`: creates a temporary
watchdog (`POST /api/v1/watchdogs`, 201), queues its test alert
(`POST /api/v1/watchdogs/{id}/test`, 202) with `x-csrf-token`, verifies the
resulting `TEST|TEST|PENDING` row in `alert_events` (through the SECURITY
DEFINER `queue_watchdog_test_alert` helper because `rf_api` has no table-level
INSERT there), and deletes the watchdog (204). It verifies `current_user` and a
`pg_stat_activity` row for `rf_api`/`application_name=rf_role_smoke`, so it is
testing the new process and the intended role. It removes the watchdog and
admin and stops the API on exit, including after a failure.

```bash
RF_API_DATABASE_URL="postgres://rf_api:<password>@localhost:5432/rf_platform" \
REDIS_URL="redis://localhost:6379" \
API_SERVER_BIN=backend/target/debug/api-server \
  ./scripts/role-smoke.sh
```

The default is a dynamic free loopback port. Set `ROLE_SMOKE_BIND` to a fixed
`host:port` to pin it; a pinned address must be free or the script fails.
Every curl call has `--max-time 10`. The
login JSON is written to a mode-0600 file and sent with
`curl --data-binary @file`; the connection string is only in the API/admin
child environment, and psql uses scoped `PGPASSWORD`.

`scripts/role-behavior-smoke.sh` performs the trigger-path test as
`rf_ingestor` (station, channel, source, and network site, then asserts four
history rows), proves `rf_backup`/`rf_live`/`rf_watchdog`/`rf_worker`/
`rf_network_worker` cannot insert/update/delete/truncate history, exercises the
new worker and `rf_api` partial-write/read-only paths, and runs
`pg_dump --schema=public` as `rf_backup`. It requires `OWNER_DATABASE_URL` and
the `RF_API/INGESTOR/LIVE/WATCHDOG/BACKUP/WORKER/NETWORK_WORKER_PASSWORD`
variables.

`scripts/backfill-role-smoke.sh` creates a scratch database, migrates it with
`sqlx migrate run`, bootstraps the roles there, runs
`api-server admin backfill-state` as `rf_maint`, and drops the scratch
database. It requires `sqlx-cli` on `PATH`, `OWNER_DATABASE_URL`, all nine role
passwords, and `API_SERVER_BIN`. It never truncates the main database.

## Rotation and new tables

- Rotate one role at a time by changing its password variable and re-running
  `bootstrap-db-roles.sh`, then restarting only the resource that uses it.
- Re-run the bootstrap after every migration job. Explicit per-service grants
  do not pick up new tables automatically; `rf_api` and `rf_backup` iterate
  over all current relations (including materialized views), while the other
  roles need a new line in the script.
- `admin backfill-state` truncates derived history and needs `rf_maint` (or the
  owner in a one-off job). Do not run it with `rf_api`, which has no
  `TRUNCATE`.
- Production passwords live only in Coolify. Never commit an `.env` or
  `.secrets` file, and never reuse the local development values.

## Source catalog network gate (migration 0060)

Migration `0060_network_source_gate.sql` adds the additive consent columns
`consent_required`, `consent_reference`, and `consent_date` to
`source_catalog`, extends the source/worker category allowlists with
`NETWORK_INFRA`, and adds the `NETWORK_*`/`SUBMARINE_CABLES` worker data
categories. The new columns inherit the existing table-level privileges on
`source_catalog`; there are no new tables, sequences, or roles and no changes
to `scripts/bootstrap-db-roles.sh` or `scripts/check-db-roles.sh`.
`consent_reference`/`consent_date` stay internal and are never returned by the
API. The migration updates `PEERINGDB` to approved/enabled on its AUP basis
with `consent_required = false` and moves `c13-peeringdb` to
`NETWORK_INFRA`/`NETWORK_FACILITIES`; `check-schema.sql` and
`check-constraints.sql` pin the columns, constraints, seed, and consent gate.

## Satellite pass reminders and ICS export (migration 0055)

Migration `0055_satellite_pass_watch.sql` extends the existing `watchdogs`
table with satellite pass reminder configuration and grants the watchdog
read-only access to satellite TLE rows:

- `satellite_norad_id bigint` references `satellites(norad_cat_id)` (which is
  UNIQUE) with `ON DELETE RESTRICT`, so deleting a catalog row cannot silently
  turn a satellite watchdog into a different target. `satellite_min_elevation_deg`
  is `smallint NOT NULL DEFAULT 10` (0–90), and `satellite_notify_before_min`
  is `smallint NOT NULL DEFAULT 15` (0–180).
- `watchdogs_target_chk` accepts a non-null satellite target;
  `watchdogs_satellite_chk` requires `center_point` (the observer coordinates)
  and bounded settings. The API rejects mixing a satellite target with
  `station_id`, `bts_site_key`, `teryt_code`, or frequency targets
  (`422 satellite_target_conflict`), validates the satellite exists
  (`400 satellite_not_found`), and resets the satellite fields to defaults when
  clearing the target.
- Partial index `watchdogs_satellite_idx` covers `satellite_norad_id WHERE
  satellite_norad_id IS NOT NULL` for the reminder scheduler.
- `alert_events_entity_chk` accepts `SATELLITE` for `SATELLITE_PASS` alerts.
- Grants: `rf_watchdog` gets `SELECT` on `satellites` for TLE pass predictions
  and remains denied any write there (the bot never returns or logs TLE lines).
  `rf_api` keeps its existing DML on `satellites` and `watchdogs`;
  `rf_backup` keeps its generic `SELECT`; all other service roles and PUBLIC
  keep their existing denials. `bootstrap-db-roles.sh` converges the grant and
  `check-db-roles.sh` asserts the SELECT-only watchdog matrix, including an
  explicit `satellites` assertion.
- `check-schema.sql` verifies the new columns, defaults, FK, target/satellite
  checks, partial index, and `SATELLITE` alert entity; `check-constraints.sql`
  exercises defaults, observer requirement, range violations, SATELLITE entity
  acceptance, and the restrictive FK behavior.

The watchdog bot's reminder loop (`PASS_REMINDER_INTERVAL_SECS`, default 300,
minimum 60) and the API's RFC 5545 `GET /api/v1/satellites/{norad_id}/passes.ics`
endpoint use the shared `rf_engine::satellite_pass` implementation; see the
root `README.md` for the full behavior.

## Search indexes and unaccent (migration 0056)

Migration `0056_search_indexes.sql` adds diacritic-insensitive global search
support without new tables, sequences, or roles:

- `rf_unaccent(text)` is a `LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT`
  SECURITY INVOKER wrapper around
  `public.unaccent('public.unaccent'::regdictionary, $1)`. The extension's
  `unaccent(regdictionary, text)` is only `STABLE`; pinning the explicitly
  verified `public.unaccent` dictionary makes the wrapper usable in expression
  indexes.
- `gin_trgm_ops` expression indexes cover the unified search groups:
  `stations_search_trgm_idx` (`station_name`, `callsign`, `location_name`,
  `permit_number`), `bts_sites_search_trgm_idx` (`site_key`, `operator_key`),
  `external_operators_search_trgm_idx` (`name`, `nip`),
  `external_equipment_search_trgm_idx` (`entity_name`, `external_id`),
  `broadcast_sites_search_trgm_idx` (`name`, `city`), and
  `amateur_nodes_search_trgm_idx` (`callsign`, `name`); two additional
  detail-field indexes (`broadcast_sites_search_details_trgm_idx` on
  address/external_id/voivodeship and `amateur_nodes_search_details_trgm_idx`
  on location_text/external_id) keep the legacy OR branches indexable.
  Expressions use the same `rf_unaccent(lower(coalesce(...)))` text as the
  query predicates so the planner can use the GIN indexes for
  `LIKE '%' || rf_unaccent(lower($q)) || '%'`.
- Grants: `rf_unaccent` is revoked from PUBLIC and granted only to `rf_api`,
  `rf_ingestor` (inserts/updates `stations`), and `rf_bts_matcher` (rebuilds
  `bts_sites`), because PostgreSQL evaluates expression-index functions with
  the writing role's privileges. `rf_live`, `rf_watchdog`, `rf_backup`, and
  `rf_maint` are explicitly denied. `rf_api` also has `EXECUTE` on
  `public.similarity(text, text)` for ranking (and `unaccent(regdictionary,
  text)` is granted to the three expression-index writers). The migration
  guards role grants with `pg_roles`; `bootstrap-db-roles.sh` converges the
  same matrix and `check-db-roles.sh` asserts it. `check-schema.sql` asserts
  the function volatility/body and each index's exact expression, table, and
  `gin_trgm_ops` opclass; `check-constraints.sql` checks diacritic folding and
  strict NULL behavior of `rf_unaccent`.
- The indexes use plain `CREATE INDEX` (not `CONCURRENTLY`) because SQLx runs
  migrations in a transaction; building them blocks writes while reads
  continue. Schedule the migration in a maintenance window on populated
  databases, especially for `stations`. After migration, run
  `./scripts/bench-search.sh` for approximate per-expression
  `EXPLAIN (ANALYZE, BUFFERS)` timings against a local migrated database (it is
  not the full `/api/v1/search` endpoint SQL).

## Backup runs (migration 0057)

Migration `0057_backup_runs.sql` adds the append-only `backup_runs` history
used by backup status, `/api/v1/admin/slo`, and `/metrics`:

- Columns: `id bigserial PRIMARY KEY`, `backup_kind varchar(20) NOT NULL`,
  `status varchar(20) NOT NULL`, `started_at timestamptz NOT NULL DEFAULT
  now()`, nullable `finished_at timestamptz`, nullable `size_bytes bigint`,
  nullable `error text`, and `created_at timestamptz NOT NULL DEFAULT now()`.
  Checks allow only `POSTGIS`/`SEAWEEDFS`, only `RUNNING`/`SUCCESS`/`FAILED`,
  require `finished_at` unless `RUNNING`, require nonnegative `size_bytes`,
  and cap `error` at 1000 characters. `backup_runs_kind_finished_idx` indexes
  `(backup_kind, finished_at DESC)`.
- The backup scripts insert one finalized row after the run completes
  (`started_at` from script start, `finished_at` at completion, `SUCCESS` only
  after upload/write+verification with measured size, or `FAILED` with a
  bounded URL/password-redacted error). The status helper for normal/error
  rows is `deploy/backup/lib-status.sh`; recording failures warn and preserve
  the backup exit status (fail-open), and no connection URL/password is logged.
  `RUNNING` remains allowed for a future in-progress writer, but the shipped
  scripts never update rows, keeping the table append-only.
- Grants: `rf_backup` may `SELECT` and `INSERT` on `backup_runs` (never
  `UPDATE`, `DELETE`, or `TRUNCATE`) plus `USAGE` and `SELECT` on
  `backup_runs_id_seq` (`USAGE` for the bigserial default, `SELECT` for
  `pg_dump` sequence state); it writes no other table. `rf_api` may `SELECT`
  only for SLO/metrics and has no sequence privilege. `rf_ingestor`,
  `rf_live`, `rf_watchdog`, `rf_maint`, `rf_bts_matcher`, and `PUBLIC` are
  explicitly denied on the table and sequence. The migration guards grants
  with `pg_roles`; `bootstrap-db-roles.sh` converges the same matrix and
  `check-db-roles.sh` asserts it, including explicit no-UPDATE/DELETE
  assertions. `check-schema.sql` and `check-constraints.sql` cover the table,
  checks, index, and valid/invalid rows.
- The SLO snapshot exposes the latest SUCCESS per kind, a 24 h RPO, a 26 h
  stale tolerance (`93600` s), and the ten newest runs; `postgis`/`seaweedfs`
  is `null` per kind when no SUCCESS row exists yet (even if FAILED runs are
  present in `recent_runs`). The `rf_backup_last_success_timestamp_seconds{kind}`
  gauge reports the latest SUCCESS timestamp per kind and `0` when a kind has
  no successful run, so the >26 h alert also catches a never-succeeded backup.

## Feature flags (migration 0058)

Migration `0058_feature_flags.sql` adds the API-owned `feature_flags` table
used by `GET /api/v1/config`, the protected `feature_flag_middleware`, and the
admin `/api/v1/admin/flags` endpoints:

- Columns: `key varchar(64) PRIMARY KEY`, `enabled boolean NOT NULL DEFAULT
  false`, `description text NOT NULL DEFAULT ''`, nullable `updated_by uuid
  REFERENCES users(id) ON DELETE SET NULL`, and `updated_at timestamptz NOT
  NULL DEFAULT now()` maintained by the shared `set_updated_at()` trigger.
  `feature_flags_key_chk` enforces `key ~ '^[a-z][a-z0-9_]{1,63}$'`.
- Seed (`ON CONFLICT (key) DO NOTHING`, all disabled): `maintenance_mode`
  (`Tryb konserwacji: zwykli użytkownicy widzą komunikat, API zwraca 503
  (admini mają dostęp).`), `read_only_mode` (`Tryb tylko do odczytu: mutacje
  zwykłych użytkowników zwracają 503 (admini mogą zapisywać).`), and
  `experimental_map_layers` (`Pokazuj eksperymentalne warstwy mapy (BTS
  klastry/heatmapa, siatka Maidenhead, offline pack).`). Rust accepts only
  these three keys in `PATCH /api/v1/admin/flags/{key}`; unknown keys return
  `404 feature_flag_not_found`.
- Grants: `rf_api` has `SELECT/INSERT/UPDATE/DELETE` (never `TRUNCATE`,
  `REFERENCES`, or `TRIGGER`); `rf_backup` has `SELECT` for dumps; `rf_ingestor`,
  `rf_live`, `rf_watchdog`, `rf_maint`, `rf_bts_matcher`, and `PUBLIC` are
  explicitly denied. The migration guards grants with `pg_roles`;
  `bootstrap-db-roles.sh` converges the same matrix, `check-db-roles.sh`
  asserts it (including explicit denials), `role-behavior-smoke.sh` proves
  `rf_backup` can read but not mutate flags, and `check-schema.sql` /
  `check-constraints.sql` cover the table, seed, trigger, foreign key, and key
  regex. The API caches flags for 5 s per replica (`PATCH` invalidates the
  local replica immediately, other replicas converge within 5 s) and fails
  open to all-disabled defaults on database errors.

## Alert notify bounds and extension grant convergence (migration 0059)

Migration `0059_alert_notify_bounds.sql` replaces `notify_alert_event()` with
the same `SECURITY INVOKER` trigger, `rf_alert_events` channel, `RETURN NULL`,
and nine public alert keys as migration 0051, but bounds `entity_id` with
`left(NEW.entity_id, 128)` and `title` with `left(NEW.title, 512)`:

- Worst-case JSON escaping for 128 + 512 characters stays below PostgreSQL's
  8000-byte NOTIFY payload limit (even control characters that expand to
  six-byte `\uXXXX` escapes), so an oversized alert row cannot fail the insert
  in the trigger. The existing `alert_events_notify_insert` and
  `alert_events_notify_update` triggers are unchanged.
- `PUBLIC` EXECUTE is revoked on `notify_alert_event()` and guarded role
  grants match migration 0051: `rf_api` and `rf_watchdog` receive `EXECUTE`;
  `rf_ingestor`, `rf_live`, `rf_backup`, `rf_maint`, and `rf_bts_matcher` are
  denied.
- Watchdog test alerts: migration 0054 removed table-level `INSERT` on
  `alert_events` from `rf_api`, so migration 0059 adds
  `public.queue_watchdog_test_alert(p_watchdog_id uuid, p_user_id uuid,
  p_entity_id text, p_title text, p_body text, p_dedupe_key text) RETURNS
  uuid`, a narrow `SECURITY DEFINER` function with
  `SET search_path = public, pg_temp`. It requires non-null ids, verifies the
  watchdog belongs to the supplied user, bounds `entity_id` to 128, `title` to
  512, and `body` to 4000 characters, requires a 64-character dedupe key
  (the table's `(watchdog_id, dedupe_key)` unique constraint still enforces
  uniqueness), and inserts only `event_type='TEST'`,
  `entity_type='TEST'`, `status='PENDING'` with the given fields, returning
  the new alert id. `PUBLIC` and every runtime role except `rf_api` are
  revoked; `rf_watchdog` keeps its table DML but is denied the helper. The
  bootstrap converges the same grant/deny matrix, `check-db-roles.sh` asserts
  it (including that this is the sole permitted SECURITY DEFINER function),
  `check-schema.sql` asserts the signature, SECURITY DEFINER, pinned
  search_path, fixed TEST/TEST/PENDING literals, and PUBLIC revoke, and
  `scripts/role-smoke.sh` exercises the real `rf_api` HTTP create/test flow.
- Extension-function convergence: PostgreSQL extensions grant `EXECUTE` to
  `PUBLIC` by default. The migration revokes `PUBLIC` on
  `public.unaccent(regdictionary, text)` and `public.similarity(text, text)`
  and converges role grants to the `scripts/bootstrap-db-roles.sh` matrix:
  `unaccent` is granted to `rf_api`, `rf_ingestor`, and `rf_bts_matcher` and
  revoked from `rf_live`, `rf_watchdog`, `rf_backup`, and `rf_maint`;
  `similarity` is granted to `rf_api` only and revoked from `rf_ingestor`,
  `rf_live`, `rf_watchdog`, `rf_backup`, `rf_maint`, and `rf_bts_matcher`.
  Every role operation is guarded with `pg_roles`, so migration-only
  databases without runtime roles apply cleanly. `rf_unaccent(text)` was
  already revoked from PUBLIC and role-scoped by migration 0056.
- `check-schema.sql` asserts the two `left(...)` bounds in the function body;
  `check-db-roles.sh` asserts PUBLIC and role privileges; the ignored API
  integration test inserts an oversized title/entity id and verifies the
  NOTIFY payload is truncated and under 8 KB. No tables, sequences, or roles
  are added.

## Network cities and boundaries (migration 0061)

Migration `0061_network_cities.sql` adds the Europe-wide geography reference
schema:

- `geo_countries` is the closed seed of exactly 50 countries (`code char(2)`
  primary key, `iso3 char(3)` unique, Polish/English names, `region` allowlist
  `EU`/`EEA`/`OTHER_EUROPE`, `eu_member`, `in_scope` defaulting to true).
  `iso3` and `code` must be uppercase two-/three-letter codes; adding a country
  requires a migration.
- `network_cities` stores canonical city rows with country FK, unique
  `city_key`, name/normalized name checks, `location geography(Point,4326)`,
  optional population (`>= 0`), population year (`1800..2100`), timezone,
  unique `(source_key, external_id)`, source provenance, active flag, and
  `updated_at` via `set_updated_at()`. `network_city_external_refs` maps
  upstream refs (`CITY`/`BOUNDARY`/`URBAN_AREA`) with matched-by and confidence
  allowlists and cascades when the city is deleted. `network_city_boundaries`
  stores `MultiPolygon(4326)` boundaries (`ADMIN`/`URBAN_AREA`/`METRO`/
  `MUNICIPALITY`) with optional admin/NUTS/LAU/TERYT codes, population/area
  checks, unique `(source_key, external_id, boundary_type)`, nullable city FK
  (`ON DELETE SET NULL`), and its own `updated_at` trigger.
- Indexes: GiST on `network_cities.location` and
  `network_city_boundaries.geom`; plus `network_cities_country_idx`
  (`country_code, active`), `network_cities_normalized_idx`,
  `network_cities_source_idx`, `network_city_external_refs_city_idx`,
  `network_city_boundaries_city_idx`, and
  `network_city_boundaries_country_idx` (`country_code, boundary_type`).
- Grants: all four tables are owner/CLI-written read-only reference tables.
  The migration uses guarded `pg_roles` blocks to revoke PUBLIC and revoke
  every service role, then grants `SELECT` only to `rf_api` and `rf_backup`;
  `rf_ingestor`, `rf_live`, `rf_watchdog`, `rf_maint`, and `rf_bts_matcher`
  have no privileges on the tables. The two new bigserial sequences
  `network_cities_id_seq` and `network_city_boundaries_id_seq` are reserved
  for owner/CLI writes plus the backup dump grant: the migration revokes
  PUBLIC and every service role (including `rf_api`) and grants only
  `USAGE, SELECT` to `rf_backup` for pg_dump sequence state (never `UPDATE`
  and no table write grant). No new roles are
  created. `scripts/bootstrap-db-roles.sh` narrows the generic `rf_api` DML
  loop to `SELECT` on these tables, overrides the generic sequence grant so
  only `rf_backup` keeps `USAGE, SELECT`, and `scripts/check-db-roles.sh` pins
  the tables in `api_read_only_tables` and `worker_runtime_tables` (explicit
  `rf_live` denial) and the sequence matrix. `check-schema.sql` and
  `check-constraints.sql` pin the tables, columns, constraints, indexes,
  triggers, geometry types, sequence existence/ownership, country seed, and
  rejection of blank city keys, unknown boundary types/countries, and country
  deletes referenced by cities.

## Network operators, facilities, IXP and import audit (migration 0062)

Migration `0062_network_facilities.sql` adds the network-infrastructure
catalog and audit schema:

- `network_operators` stores allowlisted public operator metadata
  (`operator_type` allowlist, optional ASN in `1..4294967295`, optional
  country, and PeeringDB `info_traffic`/`info_scope`/`info_types`/
  `info_prefixes4`/`info_prefixes6` with exact label allowlists and nonnegative
  prefix counts; no `info_ratio` or contact columns). Indexes cover
  `normalized_name`, partial `asn WHERE asn IS NOT NULL`, `country_code`,
  `operator_type`, GIN `info_types`, and `info_traffic`.
- `network_facilities` and `network_ixps` store public facility/IXP rows with
  `facility_type` / `location_precision` / `status` allowlists, optional
  `geography(Point,4326)` location, source/city/operator links, nullable
  nonnegative counters, and unique `(source_key, external_id)`. They contain
  no email, phone, `raw`, `ipaddr4`, `ipaddr6`, address, or contact columns;
  GiST indexes cover locations and btree indexes cover country/active, source,
  city, and status. `network_ixp_members` stores PeeringDB self-reported
  port/speed aggregates (no IP/UUID/raw columns) with checks enforcing
  nonnegative values, `operational_port_count`/`rs_peer_port_count <=
  port_count`, and `operational_speed_mbps <= declared_speed_mbps`.
  `network_facility_operators` and `network_ixp_facilities` record
  source-scoped presence relations with `(facility_id, operator_id, role,
  source_key)` and `(ixp_id, facility_id, source_key)` primary keys.
- `network_import_runs` is the import audit trail with `import_kind` allowlist
  (`CITIES`, `BOUNDARIES`, `FACILITIES`, `ROUTES`, `LANDINGS`, `PERFORMANCE`),
  `status` allowlist (`RUNNING`, `SUCCEEDED`, `FAILED`), jsonb object-only
  `record_counts` defaulting to `{}`, and the `(source_key, started_at DESC)`
  index. `network_operators`, `network_facilities`, and `network_ixps` use the
  shared `set_updated_at()` BEFORE UPDATE trigger.
- Seeds: `GEONAMES`, `GHSL_UCDB`, `EUROSTAT_GISCO`, and `WIKIDATA` are
  `NETWORK_INFRA` sources with `enabled = true`, `license_status = 'approved'`,
  `consent_required = false`, exact licence/attribution/terms/privacy-review
  metadata, and their freshness/refresh/budget/staleness/confidence values
  (GISCO records its accepted 2026-12-18 non-commercial terms and
  EuroGeographics attribution; `WIKIDATA` intentionally keeps its 0062
  `privacy_review` text unchanged in 0063 because both migrations are deployed
  and sqlx checksums forbid edits — the full value is pinned verbatim by
  `scripts/check-schema.sql` and the disposition is documented in
  `docs/runbooks/network-data.md`). `worker_catalog` gains
  `geonames-cities-europe` (`GEONAMES`, `NETWORK_INFRA`/`NETWORK_CITIES`,
  `FETCH_SYNC`/`HTTP_ZIP`, service/interval, the GeoNames `cities15000.zip`
  endpoint, schedule `604800s`, priority 60, retention 3650 days, no secrets),
  and `source_freshness` gets the four matching rows idempotently. Restored
  research-source seeds remain absent until Wave 7 migration 0063.
- Grants: all seven and the four 0061 tables are owner/CLI-written read-only
  reference/audit tables. The guarded migration grants `SELECT` only to
  `rf_api` and `rf_backup`; PUBLIC and `rf_ingestor`, `rf_live`, `rf_watchdog`,
  `rf_maint`, and `rf_bts_matcher` are explicitly denied. The four new
  bigserial sequences `network_operators_id_seq`,
  `network_facilities_id_seq`, `network_ixps_id_seq`, and
  `network_import_runs_id_seq` are reserved for owner/CLI writes plus the
  backup dump grant: the migration revokes PUBLIC and every service role
  (including `rf_api`) and grants only `USAGE, SELECT` to `rf_backup` for
  pg_dump sequence state (never `UPDATE` and no table write grant).
  The bootstrap narrows the generic `rf_api` DML loop to `SELECT` on all of
  the tables, overrides the generic sequence grant so only `rf_backup` keeps
  `USAGE, SELECT` on the six 0061/0062 sequences, and `check-db-roles.sh` pins
  them in `api_read_only_tables` and `worker_runtime_tables` and asserts the
  exact sequence privilege matrix. `check-schema.sql` and
  `check-constraints.sql` pin the tables, columns, constraints, indexes,
  triggers, geometry, seed metadata, sequence existence/ownership, absence of
  forbidden columns, and all allowlist/invariant rejections.

## Network backbone: routes, routing, outages, coverage, context, history and curation (migration 0063)

Migration `0063_network_backbone.sql` is the single consolidated Wave 7 schema
migration (downstream tasks verify it; they do not add another migration):

- Routes and bandwidth/performance: `network_landing_points` (EUROPE/EXTERNAL
  scope, `geography(Point,4326)` location with precision/geometry pairing),
  `network_routes` (owners array without `@`/empty entries, bounded
  length/capacity/fiber/rfs), `network_route_segments`
  (`geometry(LineString,4326)`, endpoint requirement, approximate pairing, and
  `UNIQUE NULLS NOT DISTINCT (route_id, source_key, external_id)`),
  `network_route_landings`, `network_country_bandwidth` (indicator/unit
  pairing, year 2000–2100), and `network_performance_samples` (sample_count
  >= 100, non-inverted period, at least one metric, safe operator fields).
- Routing, outages, coverage, context, history, curation: `network_asns`,
  `network_prefixes` (family/CIDR match, RPKI status), `network_peering_edges`
  (non-self), `network_routing_observations` (allowlisted AS_PATH length <= 64,
  no peer IP/next-hop/raw columns), `network_outage_events`,
  `network_network_metrics`, `network_ixp_traffic_samples`,
  `network_coverage_units` (`geometry(MultiPolygon,4326)`),
  `network_coverage_stats`, `network_facility_energy` (PUE >= 1, public
  http(s) `source_url` without `@`), `network_facility_context`,
  `network_entity_snapshots`/`network_change_events`/`network_trend_points`
  (object-only safe JSON and allowlisted metrics), `network_watchlist`, and
  `network_curation_rules` (action/target invariant and active partial unique
  index). `network_import_runs.import_kind` gains `ROUTING`, `METRICS`,
  `COVERAGE`, `ENERGY`, `HISTORY`, and `CURATION`; `alert_events.entity_type`
  gains `NETWORK` while preserving every existing value; and
  `user_favorites.entity_type` gains `NETWORK_CITY`, `NETWORK_ROUTE`,
  `NETWORK_IXP`, `NETWORK_ASN`, `NETWORK_LANDING`, and `NETWORK_FACILITY`
  while preserving existing types. No new table stores contact, raw, IP,
  address, or postcode columns.
- Seeds: approved/enabled `NETWORK_INFRA` sources (`WORLD_BANK_BANDWIDTH`, `ITU_DATAHUB_BANDWIDTH`,
  `MLAB_NDT`, `OOKLA_OPEN`, `HELCOM_CABLES`, `PCH_IXP_DIRECTORY`, `OONI`,
  `RTR_BROADBAND_ATLAS`, `ANACOM_COVERAGE`, `WRI_POWER_PLANTS`,
  `CLOUDFLARE_RADAR`, `ROUTEVIEWS`, `ARCEP_COVERAGE`,
  `OFCOM_CONNECTED_NATIONS`, `WRI_AQUEDUCT`, `GLOBAL_SOLAR_ATLAS`,
  `GLOBAL_WIND_ATLAS`) with full licence/attribution/terms/privacy metadata;
  `OSM` and `EMODNET_HA` keep their category/status and receive appended
  privacy reviews plus `refresh_interval_secs=3600`/`daily_budget=50`;
  `OPEN_FIBRE_DATA`, `RIPE_RIS`, `RIPESTAT`, `EU_EED_DC_REPORTING` are
  pending+disabled without consent, while `IODA` and `IXP_TRAFFIC_OPTIONAL`
  are pending+disabled with `consent_required=true`. The 39 restored research
  sources are seeded disabled with full metadata and no data/workers/imports
  (12 approved+disabled, 10 pending+disabled, 17 pending+disabled with
  `consent_required=true`); `OPENCELLID` stays the single 0039
  approved+enabled row and `WIKIDATA` stays approved+enabled. `source_freshness`
  gets matching rows for every Wave 7 source and the 39 restored sources
  (`IT_AGCOM_COVERAGE` QUARTERLY, `FCC_FSS` MONTHLY, `GLOBAL_ENERGY_MONITOR`/
  `GREENCALCULUS_PUE_WUE`/`EDF_DC_BENCHMARKS`/`ENTSOE_TRANSPARENCY` YEARLY,
  remaining 33 UNKNOWN). `worker_catalog` gains only `osm-network-routes`,
  `emodnet-ha-cables`, `cloudflare-radar`, and
  `network-history-snapshot` (no workers for offline CLI or gated/restored
  sources).
- Grants and sequences: all 22 new tables are owner/CLI-written read-only
  tables with `rf_api`/`rf_backup` `SELECT` only, except API-owned
  `network_watchlist` (per-user watchlist CRUD) and `network_curation_rules`
  (admin-audited curation rules CRUD) which grant `rf_api`
  `SELECT/INSERT/UPDATE/DELETE` (plus `admin_audit_log` stays append-only);
  `PUBLIC` and `rf_ingestor`, `rf_live`, `rf_watchdog`, `rf_maint`, and
  `rf_bts_matcher` are explicitly revoked. The 21 new bigserial sequences are
  restricted like Wave 6: **19 are backup-only** (`rf_backup` keeps only
  deliberate `USAGE, SELECT` for pg_dump sequence state, never `UPDATE`; all
  other roles and PUBLIC revoked), while **2 are API-owned**:
  `network_watchlist_id_seq` and `network_curation_rules_id_seq` additionally
  keep `USAGE` (never `SELECT`/`UPDATE`) for `rf_api` so API inserts can
  allocate ids. With the six Wave 6 sequences, that is **27 restricted network
  sequences = 25 backup-only + 2 API-USAGE**. The bootstrap converges the same
  matrix, `check-db-roles.sh` pins the tables/sequences in
  `api_read_only_tables`, `worker_runtime_tables`, and the sequence loop, and
  `check-schema.sql`/`check-constraints.sql` pin the tables, columns, geometry,
  constraints, indexes, triggers, seeds, enum extensions, forbidden columns,
  sequence ownership, and behavior checks.

## Worker runtime fixes (migration 0064)

Migration `0064_worker_runtime_fixes.sql` extends
`worker_heartbeats_status_chk` with `SKIPPED` (both `worker_heartbeats` and
`worker_runs`) so intentional budget/gate skips are recorded separately from
`DEGRADED`/`FAILED` with no `last_error` and without advancing
`last_success_at`. It also converges the `rf_live` fetch-runtime grants that
the live repeater/mesh/WebSDR pollers need: `SELECT` on `source_catalog`;
`SELECT/INSERT/UPDATE` (no `DELETE`/`TRUNCATE`) on `fetch_budget`,
`fetch_cache`, and `source_freshness`. `scripts/bootstrap-db-roles.sh`,
`scripts/check-db-roles.sh`, and `scripts/role-behavior-smoke.sh` assert the
same matrix.

## Least-privilege worker roles (migration 0065)

Migration `0065_worker_roles.sql` creates NOLOGIN skeletons for `rf_worker` and
`rf_network_worker` and converges their grant matrix; `bootstrap-db-roles.sh`
sets LOGIN and passwords. Neither role inherits other roles or gets `TEMP`,
`CREATE`, `TRUNCATE`, extra sequences, or access to API/user/watchdog/BTS/
regulatory tables. `rf_worker` is the shared role for every legacy
`worker-runtime` source (including gated LoRaWAN/OpenAIP code tables); it has
`SELECT/INSERT/UPDATE` on fetch/heartbeat/freshness bookkeeping, `DELETE` only
on `fetch_cache` for cache invalidation, `SELECT/UPDATE` on `manual_imports`,
and exact DML on legacy source tables. `rf_network_worker` is the shared role
for the Wave 6/7 network workers; it writes only their network tables, may
append `alert_events` (trigger `notify_alert_event()`), and may prune/update
the history tables. `check-db-roles.sh` asserts every table and sequence
allow/deny for both roles, and `role-behavior-smoke.sh` exercises real
positive/negative statements.

## Network worker SRID catalog (migration 0066)

Migration `0066_network_worker_spatial_ref.sql` grants `rf_network_worker`
`SELECT` on `spatial_ref_sys` (and no other privilege). PostGIS resolves the
geography spheroid from that catalog as the calling role when the network
workers run `ST_DWithin`/`ST_Distance` (PeeringDB city matching, OSM route
endpoints, EMODnet cable landings). `rf_worker` does not run those functions
and remains denied. `scripts/bootstrap-db-roles.sh`,
`scripts/check-db-roles.sh`, and `scripts/role-behavior-smoke.sh` assert the
same matrix.

## API read-only access to worker tables (migration 0067)

Migration `0067_api_worker_tables_read_only.sql` revokes `INSERT`/`UPDATE`/
`DELETE`/`TRUNCATE` and keeps `SELECT` for `rf_api` on worker-owned source and
runtime tables that the API reads but never writes. This covers the legacy
worker-runtime source tables (`amateur_*`, `broadcast_*`, `external_*`,
`env_*`, `space_weather_*`, `satellites`/`satellite_transponders`,
`cell_sites`, `infra_atlas_probe`, `lorawan_gateways`, `numbering_plans`,
`broadband_sites`, `callsign_directory`), worker runtime bookkeeping
(`fetch_budget`, `fetch_cache`, `source_freshness`, `worker_heartbeats`,
`worker_runs`), derived BTS `bts_sites`/`bts_site_members`, and read-only live
worker tables (`live_repeaters`, `live_repeater_history`, `live_sondes`,
`sonde_positions`, `live_aprs`, `mesh_source_state`, `web_sdr_checks`).
`rf_api` keeps DML only where the API genuinely writes: `manual_imports`,
`source_catalog`/`worker_catalog` admin enable flags, admin BTS maps, network
watchlist/curation rules, `web_sdr_receivers`, mesh opt-outs/deletes,
watchdogs/alerts, personal tables, operational logs and feature flags.
Migration `0068_api_partial_writes.sql` narrows those remaining partial writes:
`source_catalog`/`worker_catalog` allow only `SELECT` + column-level
`UPDATE (enabled)` (no `INSERT`, `DELETE`, or other-column `UPDATE`);
`live_mesh_nodes`/`mesh_node_positions` allow only `SELECT`/`DELETE`;
`mesh_node_optouts` allows `SELECT`/`INSERT`/`UPDATE` without `DELETE`;
`web_sdr_receivers` keeps `SELECT`/`INSERT`/`UPDATE`/`DELETE` (no `TRUNCATE`).
`scripts/bootstrap-db-roles.sh`, `scripts/check-db-roles.sh`,
`scripts/role-behavior-smoke.sh`, and `check-schema.sql` assert the matrix.
