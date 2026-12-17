-- Wave 3 T1: personal saved map views and user favorites.
--
-- `saved_map_views` stores a user's named map queries (without a leading
-- `?`). The API validates the query against the frontend's
-- `MAP_SEARCH_PARAM_KEYS` allowlist, rejects duplicate or unknown keys, and
-- enforces a per-user cap of 50 rows. A case-insensitive unique index on
-- `(user_id, lower(name))` prevents duplicate names for one user while allowing
-- different users to reuse a name. `set_updated_at()` keeps `updated_at`
-- current on PATCH; `created_at` and `updated_at` are returned to the owner.
--
-- `user_favorites` stores an idempotent reference to a current map entity
-- (`STATION`, `BTS_SITE`, or `REPEATER`). It deliberately has NO foreign key to
-- `stations`, `bts_sites`, or `live_repeaters`: the derived BTS tables are
-- rebuilt by the matcher and live rows can expire/disappear, while the favorite
-- stays visible as `available=false` until the owner removes it. The entity key
-- is validated and normalized by the API at write time (canonical UUID for
-- stations/repeaters; `^(uke:[0-9a-f]{16}|cell:[0-9]+)$` for BTS sites), and
-- the list query resolves labels and availability at read time without
-- selecting any raw source payload. Both tables cascade when the owning user
-- is deleted and enforce a per-user cap of 200 favorites in the API.
--
-- Grants: `rf_api` needs SELECT/INSERT/UPDATE/DELETE on both tables for the
-- owner-scoped CRUD routes. `rf_backup` receives SELECT from the generic
-- relation loop in `scripts/bootstrap-db-roles.sh`. `rf_ingestor`, `rf_live`,
-- `rf_watchdog`, `rf_maint`, and `rf_bts_matcher` have no access; the bootstrap
-- and `scripts/check-db-roles.sh` converge and assert the same matrix.
-- `rf_api` is created by the bootstrap script, which may run after migrations,
-- so its grant is guarded by pg_roles; no new roles or sequences are created.
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 46 in the same change.

CREATE TABLE saved_map_views (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name varchar(80) NOT NULL,
    query text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT saved_map_views_name_chk CHECK (btrim(name) <> ''),
    CONSTRAINT saved_map_views_query_len_chk CHECK (char_length(query) <= 2000)
);

CREATE UNIQUE INDEX saved_map_views_user_name_lower_uq
    ON saved_map_views (user_id, lower(name));
CREATE INDEX saved_map_views_user_idx ON saved_map_views (user_id, created_at DESC);

CREATE TRIGGER saved_map_views_set_updated_at
    BEFORE UPDATE ON saved_map_views
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE user_favorites (
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    entity_type varchar(20) NOT NULL,
    entity_key text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, entity_type, entity_key),
    CONSTRAINT user_favorites_type_chk
        CHECK (entity_type IN ('STATION', 'BTS_SITE', 'REPEATER')),
    CONSTRAINT user_favorites_key_chk
        CHECK (char_length(entity_key) BETWEEN 1 AND 128)
);
CREATE INDEX user_favorites_user_created_idx ON user_favorites (user_id, created_at DESC);

REVOKE ALL ON TABLE saved_map_views, user_favorites FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE
            ON TABLE saved_map_views, user_favorites TO rf_api;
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
                'REVOKE ALL ON TABLE saved_map_views, user_favorites FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
