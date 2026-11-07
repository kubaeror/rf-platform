-- Scope station-source identity by station (Phase 5 fix round 1).
--
-- The original identity index was global by source type/record/row hash. A
-- city-centroid provenance row has no source record id and identical raw JSON
-- for every station in the same city, so the second station's insert collided
-- and was silently skipped. Include the station id in the identity.

DROP INDEX IF EXISTS station_sources_identity_uq;

CREATE UNIQUE INDEX station_sources_identity_uq
    ON station_sources (
        station_id,
        source_type,
        coalesce(source_record_id, ''),
        row_hash
    );
