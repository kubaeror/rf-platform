-- Wave 5 T5: diacritic-insensitive global search indexes and ranking support.
--
-- `unaccent(regdictionary, text)` from the unaccent extension (created in
-- 0001_extensions.sql) is only STABLE because the default overload resolves
-- the dictionary through `search_path`. `rf_unaccent(text)` pins the
-- explicitly verified `public.unaccent` dictionary and is declared IMMUTABLE
-- PARALLEL SAFE STRICT so PostgreSQL can store and use it in expression
-- indexes. The function is SECURITY INVOKER; the search queries in
-- `backend/crates/api-server/src/db/` call `rf_unaccent(lower(...))` on both
-- the indexed columns and the bound query.
--
-- Each trigram GIN index below uses exactly the expression the matching query
-- compares with `LIKE '%' || rf_unaccent(lower($q)) || '%' ESCAPE '\'` and
-- rank with the prefix/similarity ordering. Six tables are part of the unified
-- search: the primary expression matches the brief, and broadcast_sites and
-- amateur_nodes also index the remaining legacy detail fields (address/
-- external_id/voivodeship and location_text/external_id) so their OR branches
-- can still use GIN indexes. Numbering plans and satellites are not part of
-- `/api/v1/search` and keep their existing indexes.
--
-- Locking/maintenance: migrations run in a SQLx transaction, so CONCURRENTLY
-- is not available here. These are plain `CREATE INDEX` builds that block
-- writes while building (reads continue). `stations` may be large in
-- production (~38k cell_sites today; small catalog tables otherwise), so
-- schedule the migration job in a maintenance window as documented in
-- `deploy/coolify.md`; the indexes are created once.
--
-- Grants: `rf_unaccent` is revoked from PUBLIC and granted EXECUTE only to the
-- API/search writer (`rf_api`), the stations ingestor (`rf_ingestor`), and the
-- derived BTS matcher (`rf_bts_matcher`). The ingestor and matcher must execute
-- it because PostgreSQL evaluates expression-index functions with the writing
-- role's privileges on INSERT/UPDATE into `stations` and `bts_sites`. The
-- other runtime roles are explicitly denied. `similarity(text, text)` is used
-- by the ranking order; `rf_api` gets an explicit EXECUTE grant (extension
-- functions are PUBLIC-executable by default, and `unaccent` is likewise
-- granted to the three expression-index writers). Role grants are guarded by
-- `pg_roles` because runtime roles may not exist on a migration-only
-- database; `scripts/bootstrap-db-roles.sh` converges the same matrix.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 56 in the same change.

CREATE OR REPLACE FUNCTION rf_unaccent(text) RETURNS text
LANGUAGE sql IMMUTABLE PARALLEL SAFE STRICT AS $$
    SELECT public.unaccent('public.unaccent'::regdictionary, $1)
$$;

REVOKE ALL ON FUNCTION rf_unaccent(text) FROM PUBLIC;

CREATE INDEX stations_search_trgm_idx ON stations USING gin (
    rf_unaccent(lower(coalesce(station_name,'') || ' ' || coalesce(callsign,'') || ' ' ||
                       coalesce(location_name,'') || ' ' || coalesce(permit_number,'')))
    gin_trgm_ops
);
CREATE INDEX bts_sites_search_trgm_idx ON bts_sites USING gin (
    rf_unaccent(lower(coalesce(site_key,'') || ' ' || coalesce(operator_key,''))) gin_trgm_ops
);
CREATE INDEX external_operators_search_trgm_idx ON external_operators USING gin (
    rf_unaccent(lower(coalesce(name,'') || ' ' || coalesce(nip,''))) gin_trgm_ops
);
CREATE INDEX external_equipment_search_trgm_idx ON external_equipment USING gin (
    rf_unaccent(lower(coalesce(entity_name,'') || ' ' || coalesce(external_id,''))) gin_trgm_ops
);
CREATE INDEX broadcast_sites_search_trgm_idx ON broadcast_sites USING gin (
    rf_unaccent(lower(coalesce(name,'') || ' ' || coalesce(city,''))) gin_trgm_ops
);
CREATE INDEX amateur_nodes_search_trgm_idx ON amateur_nodes USING gin (
    rf_unaccent(lower(coalesce(callsign,'') || ' ' || coalesce(name,''))) gin_trgm_ops
);
CREATE INDEX broadcast_sites_search_details_trgm_idx ON broadcast_sites USING gin (
    rf_unaccent(lower(coalesce(address,'') || ' ' || coalesce(external_id,'') || ' ' ||
                       coalesce(voivodeship,''))) gin_trgm_ops
);
CREATE INDEX amateur_nodes_search_details_trgm_idx ON amateur_nodes USING gin (
    rf_unaccent(lower(coalesce(location_text,'') || ' ' || coalesce(external_id,''))) gin_trgm_ops
);

DO $$
DECLARE
    role_name text;
BEGIN
    FOREACH role_name IN ARRAY ARRAY['rf_api', 'rf_ingestor', 'rf_bts_matcher'] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'GRANT EXECUTE ON FUNCTION public.rf_unaccent(text) TO %I',
                role_name
            );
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
                'REVOKE ALL ON FUNCTION public.rf_unaccent(text) FROM %I',
                role_name
            );
        END IF;
    END LOOP;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT EXECUTE ON FUNCTION public.similarity(text, text) TO rf_api;
    END IF;
END
$$;
