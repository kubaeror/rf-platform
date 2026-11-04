-- Watchdog alert-history indexes (Step 6b follow-up).
--
-- Admin alert reads filter by status and order by creation time, while
-- retention prunes delivered events by status and delivery time. Both were
-- previously served by the broader user/watchdog date indexes.
--
-- These are plain, non-concurrent CREATE INDEX statements: each takes a write
-- lock on alert_events for the duration of its build. Plan a maintenance window
-- before applying this migration to a large table; the current dataset is small,
-- so the blocking time is negligible today. CREATE INDEX
-- CONCURRENTLY cannot run inside the SQLx migration transaction; if the table
-- grows large, a future migration would need to be a no-transaction migration
-- (and CONCURRENTLY retried after any invalid index is dropped).

CREATE INDEX alert_events_status_date_idx
    ON alert_events (status, created_at DESC);
CREATE INDEX alert_events_status_sent_idx
    ON alert_events (status, sent_at);
