-- Wave 3 T5: watchdog quiet hours and daily digest schedule.
--
-- Watchdogs can now defer non-test notifications during a fixed nightly
-- window in `Europe/Warsaw` (`quiet_hours_start_min`/`quiet_hours_end_min`,
-- minutes since local midnight) and optionally collect non-test events into one
-- daily digest at `digest_hour` (0..23 local time). `TEST` alerts always bypass
-- both quiet hours and the digest so owners can verify a channel immediately.
--
-- The quiet window is either absent (both columns NULL) or complete with two
-- distinct minutes in 0..1439; a window where start > end wraps past midnight.
-- The timezone is pinned to `Europe/Warsaw` by a check constraint and the API
-- rejects any other value. `last_digest_at` is written by the watchdog bot so
-- each local calendar day produces at most one digest attempt when due.
--
-- Existing table grants on `watchdogs` are unchanged: no new tables, sequences,
-- or roles are introduced, so bootstrap-db-roles.sh and check-db-roles.sh need
-- no grant changes.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 48 in the same change.

ALTER TABLE watchdogs
    ADD COLUMN quiet_hours_start_min smallint,
    ADD COLUMN quiet_hours_end_min smallint,
    ADD COLUMN quiet_hours_timezone text NOT NULL DEFAULT 'Europe/Warsaw',
    ADD COLUMN digest_enabled boolean NOT NULL DEFAULT false,
    ADD COLUMN digest_hour smallint NOT NULL DEFAULT 8,
    ADD COLUMN last_digest_at timestamptz,
    ADD CONSTRAINT watchdogs_quiet_pair_chk
        CHECK ((quiet_hours_start_min IS NULL) = (quiet_hours_end_min IS NULL)),
    ADD CONSTRAINT watchdogs_quiet_range_chk
        CHECK ((quiet_hours_start_min IS NULL OR quiet_hours_start_min BETWEEN 0 AND 1439)
           AND (quiet_hours_end_min IS NULL OR quiet_hours_end_min BETWEEN 0 AND 1439)),
    ADD CONSTRAINT watchdogs_quiet_diff_chk
        CHECK (quiet_hours_start_min IS NULL OR quiet_hours_start_min <> quiet_hours_end_min),
    ADD CONSTRAINT watchdogs_quiet_tz_chk
        CHECK (quiet_hours_timezone = 'Europe/Warsaw'),
    ADD CONSTRAINT watchdogs_digest_hour_chk
        CHECK (digest_hour BETWEEN 0 AND 23);
