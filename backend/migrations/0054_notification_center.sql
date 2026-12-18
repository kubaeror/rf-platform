-- Wave 5 T1: notification center (read/dismiss state) and user preferences.
--
-- `alert_events` already stores every watchdog alert for its owner. The
-- notification center tracks per-row read/dismiss timestamps on those same
-- rows: `read_at` marks an alert as read, and `dismissed_at` hides it from the
-- unread/all views (dismissed alerts are only visible through the dismissed
-- filter). Existing alerts are backfilled as read using `sent_at`, falling
-- back to `created_at`, so deploying the migration does not flood existing
-- users with historical unread notifications; alerts inserted after the
-- migration start unread (`read_at`/`dismissed_at` NULL).
--
-- Indexes:
--   * `alert_events_user_unread_idx` serves the unread list/count:
--     `(user_id, created_at DESC) WHERE read_at IS NULL AND dismissed_at IS NULL`.
--   * `alert_events_user_created_idx2` serves the filtered notification list
--     sorted by `created_at DESC, id DESC` without scanning the whole outbox.
--
-- `user_preferences` stores one row per user with notification delivery
-- preferences (`toast_enabled`, `sound_enabled`), an optional default map
-- query (without leading `?`), and map/measurement unit preferences for the
-- settings UI. The table has no row until the first PATCH; GET returns
-- synthetic defaults without writing. `set_updated_at()` keeps `updated_at`
-- current on UPDATE.
--
-- Grants:
--   * `rf_api` on `alert_events`: `SELECT` plus **column-level** `UPDATE` on
--     `(read_at, dismissed_at)` only. It has no table-level UPDATE, INSERT, or
--     DELETE and can never rewrite alert content, payloads, dedupe keys, or
--     send state. `rf_watchdog` keeps its existing DML (including INSERT) on
--     `alert_events` unchanged; `rf_backup` gets SELECT for dumps; all other
--     service roles and PUBLIC are explicitly denied on the table.
--   * `rf_api` on `user_preferences`: SELECT/INSERT/UPDATE/DELETE.
--     `rf_backup` gets SELECT; every other service role and PUBLIC is denied.
--   * Role grants are guarded by `pg_roles` because runtime roles may not
--     exist yet on a migration-only database; `scripts/bootstrap-db-roles.sh`
--     converges the same matrix and `scripts/check-db-roles.sh` asserts it.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 54 in the same change.

ALTER TABLE alert_events
    ADD COLUMN read_at timestamptz,
    ADD COLUMN dismissed_at timestamptz;

UPDATE alert_events SET read_at = COALESCE(sent_at, created_at) WHERE read_at IS NULL;

CREATE INDEX alert_events_user_unread_idx
    ON alert_events (user_id, created_at DESC)
    WHERE read_at IS NULL AND dismissed_at IS NULL;
CREATE INDEX alert_events_user_created_idx2
    ON alert_events (user_id, created_at DESC, id DESC);

CREATE TABLE user_preferences (
    user_id uuid PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    toast_enabled boolean NOT NULL DEFAULT true,
    sound_enabled boolean NOT NULL DEFAULT false,
    default_map_query text,
    frequency_unit varchar(10) NOT NULL DEFAULT 'auto',
    distance_unit varchar(5) NOT NULL DEFAULT 'km',
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT user_preferences_map_query_len_chk
        CHECK (default_map_query IS NULL OR char_length(default_map_query) <= 2000),
    CONSTRAINT user_preferences_freq_unit_chk
        CHECK (frequency_unit IN ('auto', 'mhz', 'ghz')),
    CONSTRAINT user_preferences_distance_unit_chk
        CHECK (distance_unit IN ('km', 'mi'))
);

CREATE TRIGGER user_preferences_set_updated_at
    BEFORE UPDATE ON user_preferences
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

REVOKE ALL ON TABLE alert_events FROM PUBLIC;
REVOKE ALL ON TABLE user_preferences FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        -- Notification center: the API reads alerts and updates only the
        -- per-user read/dismiss timestamps (never other columns or send state).
        REVOKE ALL ON TABLE alert_events FROM rf_api;
        GRANT SELECT ON TABLE alert_events TO rf_api;
        GRANT UPDATE (read_at, dismissed_at) ON TABLE alert_events TO rf_api;

        REVOKE ALL ON TABLE user_preferences FROM rf_api;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE user_preferences TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE alert_events FROM rf_backup;
        GRANT SELECT ON TABLE alert_events TO rf_backup;

        REVOKE ALL ON TABLE user_preferences FROM rf_backup;
        GRANT SELECT ON TABLE user_preferences TO rf_backup;
    END IF;

    -- rf_watchdog keeps its existing alert_events DML (including INSERT) and
    -- is deliberately not touched here; it must never read or write preferences.
    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE alert_events FROM %I',
                role_name
            );
        END IF;
    END LOOP;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE user_preferences FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
