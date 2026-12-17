-- Wave 3 T7: WebPush subscriptions and VAPID delivery.
--
-- `push_subscriptions` stores one browser PushSubscription per endpoint for a
-- user. The API owns registration/unregistration (rf_api DML) and never
-- returns the full endpoint, p256dh, or auth values: list responses expose
-- only the derived endpoint host and delivery statistics. The watchdog bot
-- reads subscriptions for alert delivery and records success/failure stats
-- and stale-subscription cleanup, so rf_watchdog gets SELECT/UPDATE/DELETE
-- without INSERT. rf_backup gets SELECT; rf_ingestor, rf_live, rf_maint, and
-- rf_bts_matcher are explicitly denied. Grants are guarded by `pg_roles`
-- because the runtime roles may not exist on a migration-only database;
-- `scripts/bootstrap-db-roles.sh` converges the same matrix and
-- `scripts/check-db-roles.sh` asserts it. No new roles, sequences, or
-- triggers are introduced.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 50 in the same change.

CREATE TABLE push_subscriptions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    endpoint text NOT NULL,
    p256dh text NOT NULL,
    auth text NOT NULL,
    user_agent text,
    created_at timestamptz NOT NULL DEFAULT now(),
    last_success_at timestamptz,
    last_failure_at timestamptz,
    failure_count int NOT NULL DEFAULT 0,
    CONSTRAINT push_subscriptions_user_endpoint_uq UNIQUE (user_id, endpoint),
    CONSTRAINT push_subscriptions_endpoint_chk CHECK (endpoint ~ '^https://' AND char_length(endpoint) BETWEEN 12 AND 2048),
    CONSTRAINT push_subscriptions_keys_chk CHECK (char_length(p256dh) BETWEEN 16 AND 256 AND char_length(auth) BETWEEN 8 AND 128),
    CONSTRAINT push_subscriptions_failure_chk CHECK (failure_count >= 0)
);

CREATE INDEX push_subscriptions_user_idx ON push_subscriptions (user_id);

REVOKE ALL ON TABLE push_subscriptions FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE
            ON TABLE push_subscriptions TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_watchdog') THEN
        GRANT SELECT, UPDATE, DELETE
            ON TABLE push_subscriptions TO rf_watchdog;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        GRANT SELECT ON TABLE push_subscriptions TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE push_subscriptions FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
