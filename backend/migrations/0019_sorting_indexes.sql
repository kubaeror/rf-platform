-- Polish station-name ordering. The cluster default is en_US.utf8, whose
-- libc collation does not place Ł between L and M, so station names must be
-- ordered with an explicit Polish ICU collation.
--
-- The API orders station_name with COLLATE "pl-PL-x-icu". This full index
-- serves both the filtered and the unfiltered station list. Unnamed stations
-- are included and sort last, matching the query's ASC NULLS LAST ordering.

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_collation
        WHERE collname = 'pl-PL-x-icu'
    ) THEN
        RAISE EXCEPTION 'missing collation pl-PL-x-icu required by stations_name_pl_idx';
    END IF;
END
$$;

CREATE INDEX stations_name_pl_idx
    ON stations (station_name COLLATE "pl-PL-x-icu" ASC NULLS LAST);
