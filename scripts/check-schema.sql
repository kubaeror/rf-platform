\set ON_ERROR_STOP on

-- Core schema checks for migrations 0001_extensions.sql through
-- 0003_channels_sources.sql.
-- Exits non-zero (ON_ERROR_STOP) as soon as an expected extension, table,
-- column, geography type, named constraint, or unique index is missing.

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
    expected text[] := ARRAY[
        'operators', 'admin_boundaries', 'ingest_runs', 'stations', 'station_history',
        'station_channels', 'station_sources'
    ];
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
        'stations_link_pair_chk',
        'stations_occurrence_count_chk'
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

DO $$
DECLARE
    col text;
    expected text[] := ARRAY['freq_tx_hz', 'freq_rx_hz', 'channel_key', 'modulation'];
BEGIN
    FOREACH col IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = 'station_channels'
              AND column_name = col
        ) THEN
            RAISE EXCEPTION 'missing column station_channels.%', col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    col text;
    expected text[] := ARRAY['source_type', 'row_hash'];
BEGIN
    FOREACH col IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = 'station_sources'
              AND column_name = col
        ) THEN
            RAISE EXCEPTION 'missing column station_sources.%', col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    con text;
    expected text[] := ARRAY[
        'station_channels_station_channel_uq',
        'station_channels_freq_tx_chk',
        'station_channels_freq_rx_chk',
        'station_channels_valid_window_chk'
    ];
BEGIN
    FOREACH con IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass('public.station_channels')
        ) THEN
            RAISE EXCEPTION 'missing constraint station_channels.%', con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'station_channels_station_channel_uq'
          AND conrelid = to_regclass('public.station_channels')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint station_channels_station_channel_uq is not a unique constraint';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'station_sources_occurrence_count_chk'
          AND conrelid = to_regclass('public.station_sources')
    ) THEN
        RAISE EXCEPTION 'missing constraint station_sources.station_sources_occurrence_count_chk';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class idx ON idx.oid = i.indexrelid
        WHERE idx.relname = 'station_sources_identity_uq'
          AND i.indrelid = to_regclass('public.station_sources')
          AND i.indisunique
          AND pg_get_indexdef(i.indexrelid) ILIKE '%coalesce(source_record_id%'
    ) THEN
        RAISE EXCEPTION 'missing unique index station_sources_identity_uq on station_sources (source_type, coalesce(source_record_id, ''''), row_hash)';
    END IF;
END
$$;

\echo 'schema checks passed'
