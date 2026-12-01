-- Polish station-name ordering. The cluster default is en_US.utf8, whose
-- libc collation does not place Ł between L and M, so station names must be
-- ordered with an explicit Polish ICU collation.
--
-- The API orders station_name with COLLATE "pl-PL-x-icu". This partial index
-- supports ordered access only when the query filters to named stations
-- (station_name IS NOT NULL). It cannot serve the unfiltered list, which
-- includes unnamed stations (NULL sorts last) and therefore needs the full
-- table.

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
    ON stations (station_name COLLATE "pl-PL-x-icu" ASC NULLS LAST)
    WHERE station_name IS NOT NULL;
