-- Watchdog alert-history indexes (Step 6b follow-up).
--
-- Admin alert reads filter by status and order by creation time, while
-- retention prunes delivered events by status and delivery time. Both were
-- previously served by the broader user/watchdog date indexes.

CREATE INDEX alert_events_status_date_idx
    ON alert_events (status, created_at DESC);
CREATE INDEX alert_events_status_sent_idx
    ON alert_events (status, sent_at);
