-- Tighten the remaining partial API writes to the exact operations audited in
-- `api-server`:
--   * `source_catalog` / `worker_catalog`: admin enable/disable only updates
--     `enabled`; no INSERT/DELETE/other-column UPDATE.
--   * `live_mesh_nodes` / `mesh_node_positions`: API admin only purges live
--     rows for a new opt-out (SELECT/DELETE, no INSERT/UPDATE).
--   * `mesh_node_optouts`: API inserts/reactivates and revokes opt-outs
--     (SELECT/INSERT/UPDATE, no DELETE).
--   * `web_sdr_receivers`: API has full admin CRUD (SELECT/INSERT/UPDATE/DELETE),
--     already covered by the generic grant; no TRUNCATE.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 68 in the same change.

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON TABLE source_catalog, worker_catalog FROM rf_api;
        GRANT SELECT ON TABLE source_catalog, worker_catalog TO rf_api;
        GRANT UPDATE (enabled) ON TABLE source_catalog, worker_catalog TO rf_api;

        REVOKE ALL ON TABLE live_mesh_nodes, mesh_node_positions FROM rf_api;
        GRANT SELECT, DELETE ON TABLE live_mesh_nodes, mesh_node_positions TO rf_api;

        REVOKE ALL ON TABLE mesh_node_optouts FROM rf_api;
        GRANT SELECT, INSERT, UPDATE ON TABLE mesh_node_optouts TO rf_api;
    END IF;
END
$$;
