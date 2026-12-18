-- Wave 3 T9: real-time alert event notifications over PostgreSQL NOTIFY.
--
-- The API's SSE endpoint (`GET /api/v1/events/stream`) listens on the
-- `rf_alert_events` channel and filters events per authenticated user in
-- memory. The triggers publish only the small public alert envelope (id,
-- owner, watchdog, event type/entity, status, title, created_at): the internal
-- `body`, `payload`, `dedupe_key`, and any watchdog endpoint or secret are
-- never copied into the NOTIFY payload. `entity_id`/`title` are included so
-- the UI can open the alert deep link without a second fetch.
--
-- `notify_alert_event()` is a SECURITY INVOKER trigger function. PUBLIC
-- EXECUTE is revoked; only the trusted alert writers (`rf_api`, `rf_watchdog`)
-- are granted EXECUTE (guarded by `pg_roles` for migration-only databases).
-- `scripts/bootstrap-db-roles.sh` converges the same grant and
-- `scripts/check-db-roles.sh` asserts it. Grants on `alert_events` itself are
-- unchanged and no new tables, sequences, or roles are introduced.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 51 in the same change.

CREATE OR REPLACE FUNCTION notify_alert_event() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify(
        'rf_alert_events',
        json_build_object(
            'id', NEW.id,
            'user_id', NEW.user_id,
            'watchdog_id', NEW.watchdog_id,
            'event_type', NEW.event_type,
            'entity_type', NEW.entity_type,
            'entity_id', NEW.entity_id,
            'status', NEW.status,
            'title', NEW.title,
            'created_at', NEW.created_at
        )::text
    );
    RETURN NULL;
END;
$$;

REVOKE ALL ON FUNCTION notify_alert_event() FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    FOREACH role_name IN ARRAY ARRAY['rf_api', 'rf_watchdog'] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'GRANT EXECUTE ON FUNCTION notify_alert_event() TO %I',
                role_name
            );
        END IF;
    END LOOP;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_backup',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON FUNCTION notify_alert_event() FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;

CREATE TRIGGER alert_events_notify_insert
    AFTER INSERT ON alert_events
    FOR EACH ROW EXECUTE FUNCTION notify_alert_event();

CREATE TRIGGER alert_events_notify_update
    AFTER UPDATE OF status ON alert_events
    FOR EACH ROW EXECUTE FUNCTION notify_alert_event();
