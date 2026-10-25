\set ON_ERROR_STOP on

-- Core schema checks for Task 3 (migrations 0001_extensions.sql and 0002_core.sql).
-- Exits non-zero (ON_ERROR_STOP) as soon as an expected extension, table,
-- column, geography type, or named constraint is missing.

DO $$
DECLARE
    ext text;
    expected text[] := ARRAY['postgis', 'pg_trgm', 'unaccent'];
BEGIN
    FOREACH ext IN ARRAY expected LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_extension WHERE extname = ext) THEN
            RAISE EXCEPTION 'missing extension %', ext;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['operators', 'admin_boundaries', 'ingest_runs', 'stations', 'station_history'];
BEGIN
    FOREACH tbl IN ARRAY expected LOOP
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    col text;
    expected text[] := ARRAY['business_key', 'location', 'location_precision', 'station_kind', 'row_hash'];
BEGIN
    FOREACH col IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = 'stations'
              AND column_name = col
        ) THEN
            RAISE EXCEPTION 'missing column stations.%', col;
        END IF;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'stations'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column public.stations.location';
    END IF;
END
$$;

DO $$
DECLARE
    con text;
    expected text[] := ARRAY[
        'stations_business_key_uq',
        'stations_location_precision_chk',
        'stations_valid_window_chk',
        'stations_kind_chk',
        'stations_link_pair_chk'
    ];
BEGIN
    FOREACH con IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass('public.stations')
        ) THEN
            RAISE EXCEPTION 'missing constraint stations.%', con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'stations_business_key_uq'
          AND conrelid = to_regclass('public.stations')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint stations_business_key_uq is not a unique constraint';
    END IF;
END
$$;

DO $$
DECLARE
    col text;
    expected text[] := ARRAY['before', 'after', 'diff', 'action', 'snapshot_date'];
BEGIN
    FOREACH col IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = 'station_history'
              AND column_name = col
        ) THEN
            RAISE EXCEPTION 'missing column station_history.%', col;
        END IF;
    END LOOP;
END
$$;

\echo 'schema checks passed'
