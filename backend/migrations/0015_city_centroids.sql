-- City centroid reference data (Phase 5).
--
-- GeoNames Poland dump rows are imported explicitly with `\copy` (see
-- data/geonames-pl-cities.README.md); the migration seeds no rows. The unique
-- view exposes only names that resolve to one coordinate, so ambiguous names
-- are never geocoded.

CREATE TABLE city_centroids (
    id bigserial PRIMARY KEY,
    name text NOT NULL,
    normalized_name text NOT NULL,
    lat double precision NOT NULL CHECK (lat BETWEEN -90 AND 90),
    lon double precision NOT NULL CHECK (lon BETWEEN -180 AND 180),
    source_version text NOT NULL,
    attribution text NOT NULL,
    UNIQUE (normalized_name, lat, lon)
);

CREATE INDEX city_centroids_normalized_idx ON city_centroids (normalized_name);

CREATE VIEW city_centroid_unique AS
SELECT normalized_name, min(name) AS name, min(lat) AS lat, min(lon) AS lon
FROM city_centroids
GROUP BY normalized_name
HAVING count(DISTINCT (lat, lon)) = 1;
