-- Historical link-tile Mercator segment index (Phase 2 fix round 2).
--
-- The historical link prefilter must test the same Web Mercator chord as the
-- exact feature predicate; a link can cross a tile in 3857 without crossing
-- that tile's 4326 envelope. This expression index backs the Mercator-space
-- candidate prefilter. The partial predicate matches the candidate query's
-- non-null endpoint filter.

CREATE INDEX station_state_history_link_geom_3857_gist
    ON station_state_history USING gist (
        ST_Transform(
            ST_MakeLine(location::geometry, point_b_location::geometry),
            3857
        )
    )
    WHERE location IS NOT NULL AND point_b_location IS NOT NULL;
