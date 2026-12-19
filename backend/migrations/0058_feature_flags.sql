-- Wave 5 T10: operational feature flags (maintenance mode, read-only mode,
-- experimental map layers).
--
-- `feature_flags` is a small API-owned key/value table read on every protected
-- request (through a 5 s per-instance cache) and by the public
-- `GET /api/v1/config` endpoint. The three seeded keys default to disabled:
--   * `maintenance_mode` - regular users see a maintenance screen and their
--     protected API requests (except auth/me, logout, change-password) return
--     503 maintenance_mode; admins bypass the lockout.
--   * `read_only_mode` - regular users cannot perform unsafe mutations
--     (POST/PATCH/PUT/DELETE outside /api/v1/auth/*) and receive 503
--     read_only_mode; reads, SSE, and admins remain fully available.
--   * `experimental_map_layers` - the SPA exposes experimental map toggles
--     (BTS clusters/heatmap, Maidenhead grid) only when enabled.
--
-- `set_updated_at()` maintains `updated_at` on UPDATE. `updated_by` records the
-- admin who last toggled the flag and becomes NULL when that user is deleted
-- (`ON DELETE SET NULL`).
--
-- Grants: `rf_api` may SELECT/INSERT/UPDATE/DELETE for the admin flags API and
-- the flag middleware/config endpoint (local cache is invalidated after a
-- PATCH; other replicas observe the change within 5 seconds). `rf_backup` gets
-- SELECT for dumps; every other service role and PUBLIC are explicitly denied.
-- Role grants are guarded by `pg_roles` because runtime roles may not exist yet
-- on a migration-only database; `scripts/bootstrap-db-roles.sh` converges the
-- same matrix and `scripts/check-db-roles.sh` asserts it.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 58 in the same change.

CREATE TABLE feature_flags (
    key varchar(64) PRIMARY KEY,
    enabled boolean NOT NULL DEFAULT false,
    description text NOT NULL DEFAULT '',
    updated_by uuid REFERENCES users(id) ON DELETE SET NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT feature_flags_key_chk CHECK (key ~ '^[a-z][a-z0-9_]{1,63}$')
);

INSERT INTO feature_flags (key, enabled, description) VALUES
    ('maintenance_mode', false, 'Tryb konserwacji: zwykli użytkownicy widzą komunikat, API zwraca 503 (admini mają dostęp).'),
    ('read_only_mode', false, 'Tryb tylko do odczytu: mutacje zwykłych użytkowników zwracają 503 (admini mogą zapisywać).'),
    ('experimental_map_layers', false, 'Pokazuj eksperymentalne warstwy mapy (BTS klastry/heatmapa, siatka Maidenhead, offline pack).')
ON CONFLICT (key) DO NOTHING;

CREATE TRIGGER feature_flags_set_updated_at
    BEFORE UPDATE ON feature_flags
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

REVOKE ALL ON TABLE feature_flags FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON TABLE feature_flags FROM rf_api;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE feature_flags TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE feature_flags FROM rf_backup;
        GRANT SELECT ON TABLE feature_flags TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE feature_flags FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
