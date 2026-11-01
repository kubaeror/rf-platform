-- Watchdog ownership and alert outbox (Step 6b).
--
--   watchdogs          gains owner, display name, event filter, last fired
--   alert_events       outbox consumed by the watchdog-bot dispatcher
--   alert_scan_state   per-stream cursor for the history matcher
--
-- The scan-state rows are seeded to the current max id of each history
-- stream so the first matcher run only sees changes after this migration.
-- `payload` is internal and must never be returned by API queries.

ALTER TABLE watchdogs
    ADD COLUMN user_id uuid REFERENCES users (id) ON DELETE CASCADE,
    ADD COLUMN name varchar(100) NOT NULL DEFAULT 'Watchdog',
    ADD COLUMN event_types text[] NOT NULL DEFAULT ARRAY[
        'STATION_NEW','STATION_CHANGED','STATION_EXPIRED',
        'CHANNEL_NEW','CHANNEL_CHANGED','CHANNEL_EXPIRED',
        'REPEATER_NEW','REPEATER_CHANGED','REPEATER_STATUS'
    ],
    ADD COLUMN last_fired_at timestamptz;

CREATE INDEX watchdogs_user_idx ON watchdogs (user_id);

CREATE TABLE alert_events (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    watchdog_id uuid NOT NULL REFERENCES watchdogs (id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    event_type varchar(30) NOT NULL,
    entity_type varchar(20) NOT NULL,
    entity_id text NOT NULL,
    title text NOT NULL,
    body text NOT NULL,
    payload jsonb NOT NULL DEFAULT '{}'::jsonb,
    dedupe_key char(64) NOT NULL,
    status varchar(20) NOT NULL DEFAULT 'PENDING',
    attempts int NOT NULL DEFAULT 0,
    next_attempt_at timestamptz NOT NULL DEFAULT now(),
    sent_at timestamptz,
    error text,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT alert_events_status_chk
        CHECK (status IN ('PENDING', 'SENT', 'FAILED', 'SKIPPED')),
    CONSTRAINT alert_events_entity_chk
        CHECK (entity_type IN ('STATION', 'CHANNEL', 'REPEATER', 'TEST')),
    CONSTRAINT alert_events_dedupe_uq UNIQUE (watchdog_id, dedupe_key)
);

-- Dispatcher queue: only pending rows are scanned, in retry order.
CREATE INDEX alert_events_pending_idx
    ON alert_events (status, next_attempt_at) WHERE status = 'PENDING';
CREATE INDEX alert_events_user_date_idx
    ON alert_events (user_id, created_at DESC);
CREATE INDEX alert_events_watchdog_date_idx
    ON alert_events (watchdog_id, created_at DESC);

CREATE TABLE alert_scan_state (
    stream varchar(50) PRIMARY KEY,
    last_id bigint NOT NULL DEFAULT 0,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TRIGGER alert_scan_state_set_updated_at
    BEFORE UPDATE ON alert_scan_state
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

INSERT INTO alert_scan_state (stream, last_id)
SELECT 'station_history', COALESCE(MAX(id), 0) FROM station_history
UNION ALL
SELECT 'station_channel_state_history', COALESCE(MAX(id), 0) FROM station_channel_state_history
UNION ALL
SELECT 'live_repeater_history', COALESCE(MAX(id), 0) FROM live_repeater_history;
