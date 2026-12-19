-- Wave 5 deferred cleanup: bound the real-time alert NOTIFY payload and
-- converge extension-function PUBLIC grants.
--
-- `notify_alert_event()` keeps the same SECURITY INVOKER trigger contract,
-- nine public alert keys, and `rf_alert_events` channel as migration 0051,
-- but bounds `entity_id` to 128 characters and `title` to 512 characters with
-- `left(...)`. Worst-case JSON escaping for those bounds stays below 8 KB,
-- so a large alert title/entity id can never exceed PostgreSQL's NOTIFY
-- payload limit (8000 bytes) and break the alert insert.
--
-- The function grant matrix converges the same least-privilege state as
-- `scripts/bootstrap-db-roles.sh`: PUBLIC is revoked and only `rf_api` and
-- `rf_watchdog` may execute `notify_alert_event()`, guarded by `pg_roles` for
-- migration-only databases.
--
-- `queue_watchdog_test_alert()` is a narrow SECURITY DEFINER helper used by
-- `POST /api/v1/watchdogs/{id}/test`. Migration 0054 leaves `rf_api` with only
-- SELECT plus column-level UPDATE on `alert_events`, so the API cannot insert
-- the fixed TEST alert directly. The function validates and bounds its
-- inputs, verifies the watchdog belongs to the supplied user, inserts one
-- `event_type='TEST'`, `entity_type='TEST'`, `status='PENDING'` row with the
-- generated title/body/dedupe key, and returns its id. It pins its
-- `search_path`, revokes PUBLIC and every runtime role except `rf_api`, and
-- lets `rf_watchdog` keep its table-level DML without executing the helper.
--
-- Migration 0056 revoked PUBLIC on `rf_unaccent(text)` and granted it to the
-- search writers, but the extension functions `public.unaccent(regdictionary,
-- text)` and `public.similarity(text, text)` are PUBLIC-executable by default
-- and 0056 did not revoke those defaults or deny unrelated runtime roles.
-- This migration converges them to the bootstrap matrix: `unaccent` is
-- executable by `rf_api`, `rf_ingestor`, and `rf_bts_matcher`; `similarity`
-- only by `rf_api`; all other runtime roles and PUBLIC are denied. No new
-- tables, sequences, or roles are introduced.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 59 in the same change.

CREATE OR REPLACE FUNCTION notify_alert_event() RETURNS trigger
LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
    PERFORM pg_notify(
        'rf_alert_events',
        json_build_object(
            'id', NEW.id,
            'user_id', NEW.user_id,
            'watchdog_id', NEW.watchdog_id,
            'event_type', NEW.event_type,
            'entity_type', NEW.entity_type,
            'entity_id', left(NEW.entity_id, 128),
            'status', NEW.status,
            'title', left(NEW.title, 512),
            'created_at', NEW.created_at
        )::text
    );
    RETURN NULL;
END;
$$;

REVOKE ALL ON FUNCTION notify_alert_event() FROM PUBLIC;
REVOKE ALL ON FUNCTION public.unaccent(regdictionary, text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.similarity(text, text) FROM PUBLIC;

CREATE OR REPLACE FUNCTION public.queue_watchdog_test_alert(
    p_watchdog_id uuid,
    p_user_id uuid,
    p_entity_id text,
    p_title text,
    p_body text,
    p_dedupe_key text
) RETURNS uuid
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    inserted_id uuid;
BEGIN
    IF p_watchdog_id IS NULL OR p_user_id IS NULL THEN
        RAISE EXCEPTION 'watchdog_id and user_id are required'
            USING ERRCODE = '22004';
    END IF;
    IF p_entity_id IS NULL OR btrim(p_entity_id) = ''
       OR char_length(p_entity_id) > 128 THEN
        RAISE EXCEPTION 'entity_id must be 1 to 128 characters'
            USING ERRCODE = '22023';
    END IF;
    IF p_title IS NULL OR btrim(p_title) = ''
       OR char_length(p_title) > 512 THEN
        RAISE EXCEPTION 'title must be 1 to 512 characters'
            USING ERRCODE = '22023';
    END IF;
    IF p_body IS NULL OR btrim(p_body) = ''
       OR char_length(p_body) > 4000 THEN
        RAISE EXCEPTION 'body must be 1 to 4000 characters'
            USING ERRCODE = '22023';
    END IF;
    IF p_dedupe_key IS NULL OR char_length(p_dedupe_key) <> 64 THEN
        RAISE EXCEPTION 'dedupe_key must be 64 characters'
            USING ERRCODE = '22023';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM public.watchdogs w
        WHERE w.id = p_watchdog_id
          AND w.user_id = p_user_id
    ) THEN
        RAISE EXCEPTION 'watchdog does not belong to user'
            USING ERRCODE = 'P0002';
    END IF;

    INSERT INTO public.alert_events (
        watchdog_id,
        user_id,
        event_type,
        entity_type,
        entity_id,
        title,
        body,
        dedupe_key,
        status
    ) VALUES (
        p_watchdog_id,
        p_user_id,
        'TEST',
        'TEST',
        p_entity_id,
        p_title,
        p_body,
        p_dedupe_key,
        'PENDING'
    )
    RETURNING id INTO inserted_id;

    RETURN inserted_id;
END;
$$;

REVOKE ALL ON FUNCTION public.queue_watchdog_test_alert(
    uuid, uuid, text, text, text, text
) FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT EXECUTE ON FUNCTION public.queue_watchdog_test_alert(
            uuid, uuid, text, text, text, text
        ) TO rf_api;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_backup',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON FUNCTION public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text) FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;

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

    FOREACH role_name IN ARRAY ARRAY['rf_api', 'rf_ingestor', 'rf_bts_matcher'] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'GRANT EXECUTE ON FUNCTION public.unaccent(regdictionary, text) TO %I',
                role_name
            );
        END IF;
    END LOOP;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_live',
        'rf_watchdog',
        'rf_backup',
        'rf_maint'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON FUNCTION public.unaccent(regdictionary, text) FROM %I',
                role_name
            );
        END IF;
    END LOOP;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT EXECUTE ON FUNCTION public.similarity(text, text) TO rf_api;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_backup',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON FUNCTION public.similarity(text, text) FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
