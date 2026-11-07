-- Historical link-tile segment index (Phase 2 fix round 1).
--
-- Historical link tiles now prefilter station history by a tile-local segment
-- intersection before selecting the latest state per station. The expression
-- index keeps that prefilter bounded as `station_state_history` grows; the
-- partial predicate matches the candidate query's non-null endpoint filter.

CREATE INDEX station_state_history_link_geom_gist
    ON station_state_history USING gist (
        ST_MakeLine(location::geometry, point_b_location::geometry)
    )
    WHERE location IS NOT NULL AND point_b_location IS NOT NULL;
