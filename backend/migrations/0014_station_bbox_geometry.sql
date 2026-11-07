-- Planar station bbox predicate (Phase 4).
--
-- Viewport bboxes are visible planar rectangles, so the station list must use
-- a geometry envelope rather than a geography envelope whose geodesic edges
-- bulge north at high latitude. The generated columns expose the same point in
-- 4326 geometry space for a GiST-backed `ST_Intersects` predicate.
--
-- `ADD COLUMN ... GENERATED ... STORED` and the non-concurrent indexes rewrite
-- both tables and take write locks. Run this migration in a maintenance window
-- and verify `stations_location_geom_gist` and
-- `station_state_history_location_geom_gist` afterwards.

ALTER TABLE stations
    ADD COLUMN location_geom geometry(Point, 4326)
    GENERATED ALWAYS AS (location::geometry) STORED;
CREATE INDEX stations_location_geom_gist
    ON stations USING gist (location_geom);

ALTER TABLE station_state_history
    ADD COLUMN location_geom geometry(Point, 4326)
    GENERATED ALWAYS AS (location::geometry) STORED;
CREATE INDEX station_state_history_location_geom_gist
    ON station_state_history USING gist (location_geom);
