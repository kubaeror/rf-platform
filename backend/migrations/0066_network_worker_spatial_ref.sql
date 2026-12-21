-- Grant the PostGIS SRID reference catalog to the least-privilege network
-- worker role. Network workers run ST_DWithin/ST_Distance on geography values
-- (PeeringDB city matching, OSM route endpoints and EMODnet cable landings);
-- PostGIS resolves the spheroid definition from spatial_ref_sys as the calling
-- role. The legacy rf_worker role does not run those functions and stays
-- denied.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 66 in the same change.

REVOKE ALL ON TABLE spatial_ref_sys FROM rf_network_worker;
GRANT SELECT ON TABLE spatial_ref_sys TO rf_network_worker;
