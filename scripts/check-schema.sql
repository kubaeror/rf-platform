\set ON_ERROR_STOP on

-- Schema checks for migrations 0001_extensions.sql through
-- 0005_auth_community.sql.
-- Exits non-zero (ON_ERROR_STOP) as soon as an expected extension, table,
-- column, geography/geometry type, named constraint, or unique index is
-- missing.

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

-- Reference and PKP tables (Task 5).
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'network_sites', 'registry_entries', 'reference_channels',
        'reference_sectors', 'pkp_lines', 'pkp_gsm_r_segments'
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
    spec text;
    specs text[] := ARRAY[
        'network_sites:business_key,source_type,network_type,band_min_hz,band_max_hz,center_hz,site_ref,location,status,row_hash',
        'registry_entries:business_key,registry_type,permit_number,name,callsign,mmsi,atis,aircraft_type,frequency_min_hz,frequency_max_hz,status,row_hash',
        'reference_channels:channel_group,channel_name,freq_hz,bandwidth_hz,mode,geometry,line_ids,confidence',
        'reference_sectors:sector_type,name,airport_icao,freq_hz,geometry,airac,confidence',
        'pkp_lines:line_number,name,start_point,start_km,end_point,end_km',
        'pkp_gsm_r_segments:line_number,region,gsm_r_baseline,start_km,end_km'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        cols := string_to_array(split_part(spec, ':', 2), ',');
        FOREACH col IN ARRAY cols LOOP
            IF NOT EXISTS (
                SELECT 1
                FROM information_schema.columns
                WHERE table_schema = 'public'
                  AND table_name = tbl
                  AND column_name = col
            ) THEN
                RAISE EXCEPTION 'missing column %.%', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM geometry_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'reference_channels'
          AND f_geometry_column = 'geometry'
          AND srid = 4326
          AND upper(type) = 'MULTILINESTRING'
    ) THEN
        RAISE EXCEPTION 'missing geometry(MultiLineString,4326) column public.reference_channels.geometry';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM geometry_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'reference_sectors'
          AND f_geometry_column = 'geometry'
          AND srid = 4326
          AND upper(type) = 'MULTIPOLYGON'
    ) THEN
        RAISE EXCEPTION 'missing geometry(MultiPolygon,4326) column public.reference_sectors.geometry';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_sites:network_sites_band_chk',
        'registry_entries:registry_entries_type_chk',
        'reference_channels:reference_channels_group_chk',
        'reference_sectors:reference_sectors_type_chk',
        'pkp_lines:pkp_lines_line_number_uq',
        'pkp_gsm_r_segments:pkp_gsm_r_segments_identity_uq'
    ];
    tbl text;
    con text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'pkp_lines_line_number_uq'
          AND conrelid = to_regclass('public.pkp_lines')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint pkp_lines_line_number_uq is not a unique constraint';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'pkp_gsm_r_segments_identity_uq'
          AND conrelid = to_regclass('public.pkp_gsm_r_segments')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint pkp_gsm_r_segments_identity_uq is not a unique constraint';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = to_regclass('public.pkp_gsm_r_segments')
          AND contype = 'f'
          AND confrelid = to_regclass('public.pkp_lines')
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (line_number) REFERENCES pkp_lines(line_number)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key pkp_gsm_r_segments.line_number -> pkp_lines.line_number';
    END IF;
END
$$;

-- Auth, community, and watchdog tables (Task 6).
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'users', 'sessions', 'community_reports', 'report_votes', 'watchdogs'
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
    spec text;
    specs text[] := ARRAY[
        'users:username,password_hash,role',
        'sessions:token_hash,expires_at',
        'community_reports:moderation_status,reporter_hash',
        'report_votes:value',
        'watchdogs:is_active'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        cols := string_to_array(split_part(spec, ':', 2), ',');
        FOREACH col IN ARRAY cols LOOP
            IF NOT EXISTS (
                SELECT 1
                FROM information_schema.columns
                WHERE table_schema = 'public'
                  AND table_name = tbl
                  AND column_name = col
            ) THEN
                RAISE EXCEPTION 'missing column %.%', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'users:users_username_uq',
        'users:users_role_chk',
        'sessions:sessions_token_hash_uq',
        'community_reports:community_reports_type_chk',
        'community_reports:community_reports_moderation_chk',
        'community_reports:community_reports_target_chk',
        'report_votes:report_votes_value_chk',
        'watchdogs:watchdogs_channel_type_chk',
        'watchdogs:watchdogs_target_chk'
    ];
    tbl text;
    con text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'users_username_uq'
          AND conrelid = to_regclass('public.users')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint users_username_uq is not a unique constraint';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'sessions_token_hash_uq'
          AND conrelid = to_regclass('public.sessions')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint sessions_token_hash_uq is not a unique constraint';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'report_votes_pkey'
          AND conrelid = to_regclass('public.report_votes')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (report_id, user_id)'
    ) THEN
        RAISE EXCEPTION 'missing primary key report_votes_pkey on (report_id, user_id)';
    END IF;
END
$$;

\echo 'schema checks passed'
