-- Time-analytics read-path indexes for the changes feed and station diff.
--
-- The expansion time-analytics API reads historical state across all stations
-- (`GET /api/v1/stations/diff`) and pages the append-only BTS change stream
-- (`GET /api/v1/bts/events`). The existing per-station history indexes are
-- ordered by `station_id` first, so a snapshot-wide lookup or global event
-- feed would otherwise scan and sort whole tables. These covering-order
-- indexes add:
--   * `(snapshot_date, station_id)` on both state-history mirrors for
--     date-bounded snapshot reads and deterministic station ordering;
--   * `(snapshot_date)` on `station_history` for date-window change queries;
--   * `(created_at DESC, id DESC)` on `bts_site_events` for the unfiltered
--     newest-first feed and stable keyset/offset pagination;
--   * `(event_type, created_at DESC, id DESC)` for the allowlisted
--     event-type-filtered feed in the same order.
--
-- Indexes only: no table, column, constraint, or grant changes. Existing
-- `rf_api` SELECT privileges on these tables are unchanged (and the bootstrap
-- role matrix in `scripts/bootstrap-db-roles.sh` needs no update). Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 45 in the same change.

CREATE INDEX station_state_history_snapshot_station_idx
    ON station_state_history (snapshot_date, station_id);
CREATE INDEX station_channel_state_history_snapshot_station_idx
    ON station_channel_state_history (snapshot_date, station_id);
-- 0006 created this name with a DESC key; replace it with the ascending
-- snapshot-date definition used by the date-window diff queries.
DROP INDEX IF EXISTS station_history_snapshot_date_idx;
CREATE INDEX station_history_snapshot_date_idx
    ON station_history (snapshot_date);
CREATE INDEX bts_site_events_created_id_idx
    ON bts_site_events (created_at DESC, id DESC);
CREATE INDEX bts_site_events_type_created_idx
    ON bts_site_events (event_type, created_at DESC, id DESC);
