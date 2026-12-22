\set ON_ERROR_STOP on

-- Schema checks for migrations 0001_extensions.sql through
-- 0069_itu_datahub_and_archive_bandwidth.sql.
-- Exits non-zero (ON_ERROR_STOP) as soon as an expected extension, table,
-- column, geography/geometry type, named constraint, index, trigger, or
-- function is missing.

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

-- The application is pinned to the PostGIS 3.7 image. Fail the schema check
-- if an environment still has the 3.6 extension after an image change.
DO $$
DECLARE
    version text;
BEGIN
    SELECT extversion INTO version
    FROM pg_extension
    WHERE extname = 'postgis';

    IF version IS NULL
       OR split_part(version, '.', 1) <> '3'
       OR split_part(version, '.', 2)::int < 7 THEN
        RAISE EXCEPTION 'postgis extension must be 3.7 or newer, found %',
            COALESCE(version, '<missing>');
    END IF;
END
$$;

-- Migration 0065 creates NOLOGIN skeletons for the least-privilege worker
-- roles so fresh migration-only databases and `#[sqlx::test]` databases have
-- the same role identities as a bootstrapped database. LOGIN/passwords are
-- converged by scripts/bootstrap-db-roles.sh.
DO $$
DECLARE
    role_name text;
BEGIN
    FOREACH role_name IN ARRAY ARRAY['rf_worker', 'rf_network_worker'] LOOP
        IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            RAISE EXCEPTION 'migration 0065 worker role % is missing', role_name;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'operators', 'admin_boundaries', 'ingest_runs', 'stations', 'station_history',
        'station_channels', 'station_sources', 'station_state_history',
        'station_channel_state_history', 'network_site_state_history'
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

-- State-history mirrors (0007). Each mirror keys on the live row id plus the
-- snapshot date, and carries the state needed by historical reads.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'station_state_history:station_id,snapshot_date,business_key,location,point_b_location,status',
        'station_channel_state_history:station_id,snapshot_date,channel_key,freq_tx_hz,status',
        'network_site_state_history:site_id,snapshot_date,business_key,location,status'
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
    con text;
    expected text[] := ARRAY[
        'station_channels_station_channel_uq',
        'station_channels_freq_tx_chk',
        'station_channels_freq_rx_chk',
        'station_channels_bandwidth_chk',
        'station_channels_valid_window_chk',
        'station_channels_modulation_source_chk',
        'station_channels_role_chk',
        'station_channels_polarization_chk'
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

-- The identity index uses an expression, so compare each key definition
-- rather than just the index name. PostgreSQL renders the varchar cast as
-- ''::character varying; this project pins PostgreSQL 18.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class idx ON idx.oid = i.indexrelid
        WHERE idx.relname = 'station_sources_identity_uq'
          AND i.indrelid = to_regclass('public.station_sources')
          AND i.indisunique
          AND i.indnkeyatts = 4
          AND i.indnatts = 4
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'station_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'source_type'
          AND pg_get_indexdef(i.indexrelid, 3, true) =
              $idxdef$COALESCE(source_record_id, ''::character varying)$idxdef$
          AND pg_get_indexdef(i.indexrelid, 4, true) = 'row_hash'
    ) THEN
        RAISE EXCEPTION 'station_sources_identity_uq must be a unique index on station_sources (station_id, source_type, coalesce(source_record_id, ''''), row_hash)';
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
        'network_sites:business_key,source_type,network_type,operator_id,band_min_hz,band_max_hz,center_hz,site_ref,location,site_category,status,row_hash',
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
        'network_sites:network_sites_business_key_uq',
        'network_sites:network_sites_band_chk',
        'network_sites:network_sites_site_category_chk',
        'registry_entries:registry_entries_business_key_uq',
        'registry_entries:registry_entries_type_chk',
        'registry_entries:registry_entries_freq_chk',
        'reference_channels:reference_channels_group_chk',
        'reference_channels:reference_channels_identity_uq',
        'reference_channels:reference_channels_confidence_chk',
        'reference_channels:reference_channels_freq_chk',
        'reference_sectors:reference_sectors_type_chk',
        'reference_sectors:reference_sectors_confidence_chk',
        'reference_sectors:reference_sectors_freq_chk',
        'pkp_lines:pkp_lines_line_number_uq',
        'pkp_gsm_r_segments:pkp_gsm_r_segments_identity_uq',
        'pkp_gsm_r_segments:pkp_gsm_r_segments_km_chk'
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

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'network_sites_business_key_uq'
          AND conrelid = to_regclass('public.network_sites')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint network_sites_business_key_uq is not a unique constraint';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'registry_entries_business_key_uq'
          AND conrelid = to_regclass('public.registry_entries')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint registry_entries_business_key_uq is not a unique constraint';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'reference_channels_identity_uq'
          AND conrelid = to_regclass('public.reference_channels')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint reference_channels_identity_uq is not a unique constraint';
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
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (line_number) REFERENCES pkp_lines(line_number)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key pkp_gsm_r_segments.line_number -> pkp_lines.line_number with ON DELETE CASCADE';
    END IF;
END
$$;

-- Migration 0018 site category: text, NOT NULL, defaulted, and limited to the
-- two supported values.
DO $$
DECLARE
    data_type text;
    is_nullable text;
    column_default text;
    definition text;
    normalized text;
    expected constant text :=
        'CHECK((site_category=ANY(ARRAY[''BTS''::text,''OTHER''::text])))';
BEGIN
    SELECT c.data_type, c.is_nullable, c.column_default
    INTO data_type, is_nullable, column_default
    FROM information_schema.columns c
    WHERE c.table_schema = 'public'
      AND c.table_name = 'network_sites'
      AND c.column_name = 'site_category';

    IF data_type IS DISTINCT FROM 'text' THEN
        RAISE EXCEPTION 'network_sites.site_category must be text, found %', data_type;
    END IF;
    IF is_nullable IS DISTINCT FROM 'NO' THEN
        RAISE EXCEPTION 'network_sites.site_category must be NOT NULL, found nullable %', is_nullable;
    END IF;
    IF column_default IS DISTINCT FROM '''BTS''::text' THEN
        RAISE EXCEPTION 'network_sites.site_category must default to ''BTS''::text, found %', column_default;
    END IF;

    SELECT pg_get_constraintdef(oid)
    INTO definition
    FROM pg_constraint
    WHERE conname = 'network_sites_site_category_chk'
      AND conrelid = to_regclass('public.network_sites')
      AND contype = 'c';

    IF definition IS NULL THEN
        RAISE EXCEPTION 'missing check constraint network_sites.network_sites_site_category_chk';
    END IF;

    normalized := regexp_replace(definition, '\s+', '', 'g');
    IF normalized IS DISTINCT FROM expected THEN
        RAISE EXCEPTION 'network_sites_site_category_chk must allow exactly BTS and OTHER, found %', definition;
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
        'community_reports:community_reports_freq_chk',
        'community_reports:community_reports_votes_chk',
        'report_votes:report_votes_value_chk',
        'watchdogs:watchdogs_channel_type_chk',
        'watchdogs:watchdogs_target_chk',
        'watchdogs:watchdogs_freq_chk',
        'watchdogs:watchdogs_radius_chk',
        'watchdogs:watchdogs_quiet_pair_chk',
        'watchdogs:watchdogs_quiet_range_chk',
        'watchdogs:watchdogs_quiet_diff_chk',
        'watchdogs:watchdogs_quiet_tz_chk',
        'watchdogs:watchdogs_digest_hour_chk',
        'watchdogs:watchdogs_satellite_chk'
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

-- Indexes, updated_at function, and triggers (Task 7).
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'operators_normalized_name_trgm:operators:gin',
        'admin_boundaries_geom_gist:admin_boundaries:gist',
        'stations_location_gist:stations:gist',
        'stations_point_b_gist:stations:gist',
        'stations_name_trgm:stations:gin',
        'stations_location_name_trgm:stations:gin',
        'stations_status_idx:stations:btree',
        'stations_source_type_idx:stations:btree',
        'stations_station_kind_idx:stations:btree',
        'stations_callsign_idx:stations:btree',
        'stations_permit_number_idx:stations:btree',
        'stations_last_seen_idx:stations:btree',
        'stations_link_group_key_idx:stations:btree',
        'station_channels_station_idx:station_channels:btree',
        'station_channels_freq_tx_idx:station_channels:btree',
        'station_channels_freq_rx_idx:station_channels:btree',
        'station_channels_modulation_idx:station_channels:btree',
        'station_channels_status_idx:station_channels:btree',
        'station_sources_station_idx:station_sources:btree',
        'station_sources_source_type_idx:station_sources:btree',
        'station_history_station_date_idx:station_history:btree',
        'station_history_snapshot_date_idx:station_history:btree',
        'network_sites_location_gist:network_sites:gist',
        'network_sites_teryt_idx:network_sites:btree',
        'network_sites_network_type_idx:network_sites:btree',
        'network_sites_site_ref_idx:network_sites:btree',
        'network_sites_site_category_idx:network_sites:btree',
        'registry_entries_type_idx:registry_entries:btree',
        'registry_entries_callsign_idx:registry_entries:btree',
        'registry_entries_mmsi_idx:registry_entries:btree',
        'registry_entries_permit_idx:registry_entries:btree',
        'reference_channels_geom_gist:reference_channels:gist',
        'reference_channels_freq_idx:reference_channels:btree',
        'reference_channels_group_idx:reference_channels:btree',
        'reference_sectors_geom_gist:reference_sectors:gist',
        'reference_sectors_type_idx:reference_sectors:btree',
        'pkp_gsm_r_segments_line_idx:pkp_gsm_r_segments:btree',
        'community_reports_location_gist:community_reports:gist',
        'community_reports_station_idx:community_reports:btree',
        'community_reports_user_idx:community_reports:btree',
        'community_reports_moderation_idx:community_reports:btree',
        'sessions_user_idx:sessions:btree',
        'sessions_expires_idx:sessions:btree',
        'watchdogs_center_gist:watchdogs:gist',
        'watchdogs_active_idx:watchdogs:btree',
        'station_state_history_station_date_idx:station_state_history:btree',
        'station_state_history_date_idx:station_state_history:btree',
        'station_state_history_snapshot_station_idx:station_state_history:btree',
        'station_state_history_location_gist:station_state_history:gist',
        'station_state_history_point_b_gist:station_state_history:gist',
        'station_channel_state_history_station_date_idx:station_channel_state_history:btree',
        'station_channel_state_history_date_idx:station_channel_state_history:btree',
        'station_channel_state_history_snapshot_station_idx:station_channel_state_history:btree',
        'station_channel_state_history_freq_idx:station_channel_state_history:btree',
        'network_site_state_history_site_date_idx:network_site_state_history:btree',
        'network_site_state_history_date_idx:network_site_state_history:btree',
        'network_site_state_history_location_gist:network_site_state_history:gist',
        'bts_site_events_created_id_idx:bts_site_events:btree',
        'bts_site_events_type_created_idx:bts_site_events:btree'
    ];
    idx text;
    tbl text;
    method text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using %', idx, tbl, method;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'operators_normalized_name_trgm:operators:normalized_name',
        'stations_name_trgm:stations:station_name',
        'stations_location_name_trgm:stations:location_name'
    ];
    idx text;
    tbl text;
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        col := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_opclass oc ON oc.oid = i.indclass[0]
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND pg_get_indexdef(i.indexrelid, 1, true) = col
              AND oc.opcname = 'gin_trgm_ops'
        ) THEN
            RAISE EXCEPTION 'index % on public.% is not a gin_trgm_ops index on %', idx, tbl, col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'operators:operators_set_updated_at',
        'stations:stations_set_updated_at',
        'station_channels:station_channels_set_updated_at',
        'station_sources:station_sources_set_updated_at',
        'network_sites:network_sites_set_updated_at',
        'registry_entries:registry_entries_set_updated_at',
        'reference_channels:reference_channels_set_updated_at',
        'reference_sectors:reference_sectors_set_updated_at',
        'pkp_lines:pkp_lines_set_updated_at',
        'pkp_gsm_r_segments:pkp_gsm_r_segments_set_updated_at',
        'users:users_set_updated_at',
        'community_reports:community_reports_set_updated_at',
        'watchdogs:watchdogs_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public'
          AND p.proname = 'set_updated_at'
          AND p.prorettype = 'trigger'::regtype
    ) THEN
        RAISE EXCEPTION 'missing function set_updated_at()';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1   -- FOR EACH ROW
              AND (t.tgtype & 2) = 2   -- BEFORE
              AND (t.tgtype & 16) = 16 -- UPDATE
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

-- State-history functions and triggers (0007).
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'stations:stations_record_state:record_station_state',
        'station_channels:station_channels_record_state:record_station_channel_state',
        'network_sites:network_sites_record_state:record_network_site_state'
    ];
    tbl text;
    trg text;
    fn text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        fn := split_part(spec, ':', 3);

        IF NOT EXISTS (
            SELECT 1
            FROM pg_proc p
            JOIN pg_namespace n ON n.oid = p.pronamespace
            WHERE n.nspname = 'public'
              AND p.proname = fn
              AND p.prorettype = 'trigger'::regtype
        ) THEN
            RAISE EXCEPTION 'missing function %()', fn;
        END IF;

        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = format('public.%I()', fn)::regprocedure
              AND (t.tgtype & 1) = 1   -- FOR EACH ROW
              AND (t.tgtype & 2) = 0   -- AFTER
              AND (t.tgtype & 4) = 4   -- INSERT
              AND (t.tgtype & 16) = 16 -- UPDATE
        ) THEN
            RAISE EXCEPTION 'missing AFTER INSERT OR UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

-- Live feed tables (0008).
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'live_repeaters', 'live_repeater_history', 'live_sondes',
        'sonde_positions', 'web_sdr_receivers', 'web_sdr_checks',
        'worker_heartbeats'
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
        'live_repeaters:source_type,location',
        'live_sondes:serial',
        'sonde_positions:observed_at',
        'web_sdr_receivers:url',
        'worker_heartbeats:worker'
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
        'live_repeaters:location',
        'live_sondes:latest_position',
        'sonde_positions:location',
        'web_sdr_receivers:location'
    ];
    tbl text;
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM geography_columns
            WHERE f_table_schema = 'public'
              AND f_table_name = tbl
              AND f_geography_column = col
              AND srid = 4326
              AND type = 'Point'
        ) THEN
            RAISE EXCEPTION 'missing geography(Point,4326) column public.%.%', tbl, col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'live_repeaters:live_repeaters_source_type_chk',
        'live_repeaters:live_repeaters_kind_chk',
        'live_repeaters:live_repeaters_status_chk',
        'live_repeaters:live_repeaters_source_uq',
        'live_repeaters:live_repeaters_freq_chk',
        'live_sondes:live_sondes_status_chk',
        'sonde_positions:sonde_positions_serial_time_uq',
        'web_sdr_receivers:web_sdr_receivers_status_chk',
        'web_sdr_receivers:web_sdr_receivers_source_chk',
        'web_sdr_receivers:web_sdr_receivers_url_uq',
        'web_sdr_receivers:web_sdr_receivers_url_chk',
        'worker_heartbeats:worker_heartbeats_status_chk'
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
        WHERE conname = 'live_repeaters_source_uq'
          AND conrelid = to_regclass('public.live_repeaters')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint live_repeaters_source_uq is not a unique constraint';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'sonde_positions_serial_time_uq'
          AND conrelid = to_regclass('public.sonde_positions')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint sonde_positions_serial_time_uq is not a unique constraint';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'web_sdr_receivers_url_uq'
          AND conrelid = to_regclass('public.web_sdr_receivers')
          AND contype = 'u'
    ) THEN
        RAISE EXCEPTION 'constraint web_sdr_receivers_url_uq is not a unique constraint';
    END IF;
END
$$;

-- 6a constraints: assert the check-vs-unique kind, unique columns, and index
-- columns rather than only the constraint/index names.
DO $$
DECLARE
    con text;
    checks text[] := ARRAY[
        'live_repeaters_source_type_chk',
        'live_repeaters_kind_chk',
        'live_repeaters_status_chk',
        'live_repeaters_freq_chk',
        'live_sondes_status_chk',
        'web_sdr_receivers_status_chk',
        'web_sdr_receivers_source_chk',
        'web_sdr_receivers_url_chk',
        'worker_heartbeats_status_chk'
    ];
    spec text;
    specs text[] := ARRAY[
        'live_repeaters_source_uq:live_repeaters:UNIQUE (source_type, source_id)',
        'sonde_positions_serial_time_uq:sonde_positions:UNIQUE (serial, observed_at)',
        'web_sdr_receivers_url_uq:web_sdr_receivers:UNIQUE (url)'
    ];
    tbl text;
    def text;
BEGIN
    FOREACH con IN ARRAY checks LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND contype = 'c'
        ) THEN
            RAISE EXCEPTION 'constraint % must be a CHECK constraint', con;
        END IF;
    END LOOP;

    FOREACH spec IN ARRAY specs LOOP
        con := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        def := substr(spec, length(con) + length(tbl) + 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = 'u'
              AND pg_get_constraintdef(oid) = def
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %', tbl, con, def;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'worker_heartbeats_status_chk'
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%UNKNOWN%'
          AND pg_get_constraintdef(oid) LIKE '%SKIPPED%'
    ) THEN
        RAISE EXCEPTION 'worker_heartbeats_status_chk must allow SKIPPED and UNKNOWN';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'live_repeaters_location_gist:live_repeaters:location',
        'live_repeaters_source_type_idx:live_repeaters:source_type',
        'live_repeaters_status_idx:live_repeaters:status',
        'live_repeaters_freq_tx_idx:live_repeaters:freq_tx_hz',
        'live_repeaters_last_seen_idx:live_repeaters:last_seen_at',
        'live_repeater_history_repeater_date_idx:live_repeater_history:repeater_id',
        'live_repeater_history_observed_idx:live_repeater_history:observed_at',
        'live_sondes_latest_position_gist:live_sondes:latest_position',
        'live_sondes_last_seen_idx:live_sondes:last_seen_at',
        'live_sondes_frequency_idx:live_sondes:frequency_hz',
        'live_sondes_status_idx:live_sondes:status',
        'sonde_positions_serial_date_idx:sonde_positions:serial',
        'sonde_positions_location_gist:sonde_positions:location',
        'sonde_positions_observed_idx:sonde_positions:observed_at',
        'web_sdr_receivers_location_gist:web_sdr_receivers:location',
        'web_sdr_receivers_status_idx:web_sdr_receivers:status',
        'web_sdr_receivers_active_idx:web_sdr_receivers:is_active',
        'web_sdr_checks_receiver_date_idx:web_sdr_checks:receiver_id',
        'web_sdr_checks_checked_idx:web_sdr_checks:checked_at'
    ];
    idx text;
    tbl text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        first_col := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'index % on public.% must start with column %', idx, tbl, first_col;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'live_repeater_history_repeater_date_idx'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'observed_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%observed_at DESC%'
    ) THEN
        RAISE EXCEPTION 'live_repeater_history_repeater_date_idx must be (repeater_id, observed_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'sonde_positions_serial_date_idx'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'observed_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%observed_at DESC%'
    ) THEN
        RAISE EXCEPTION 'sonde_positions_serial_date_idx must be (serial, observed_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'web_sdr_checks_receiver_date_idx'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'checked_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%checked_at DESC%'
    ) THEN
        RAISE EXCEPTION 'web_sdr_checks_receiver_date_idx must be (receiver_id, checked_at DESC)';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'live_repeaters_location_gist:live_repeaters:gist',
        'live_repeaters_source_type_idx:live_repeaters:btree',
        'live_repeaters_status_idx:live_repeaters:btree',
        'live_repeaters_freq_tx_idx:live_repeaters:btree',
        'live_repeaters_last_seen_idx:live_repeaters:btree',
        'live_repeater_history_repeater_date_idx:live_repeater_history:btree',
        'live_repeater_history_observed_idx:live_repeater_history:btree',
        'live_sondes_latest_position_gist:live_sondes:gist',
        'live_sondes_last_seen_idx:live_sondes:btree',
        'live_sondes_frequency_idx:live_sondes:btree',
        'live_sondes_status_idx:live_sondes:btree',
        'sonde_positions_serial_date_idx:sonde_positions:btree',
        'sonde_positions_location_gist:sonde_positions:gist',
        'sonde_positions_observed_idx:sonde_positions:btree',
        'web_sdr_receivers_location_gist:web_sdr_receivers:gist',
        'web_sdr_receivers_status_idx:web_sdr_receivers:btree',
        'web_sdr_receivers_active_idx:web_sdr_receivers:btree',
        'web_sdr_checks_receiver_date_idx:web_sdr_checks:btree',
        'web_sdr_checks_checked_idx:web_sdr_checks:btree'
    ];
    idx text;
    tbl text;
    method text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using %', idx, tbl, method;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'live_repeaters:live_repeaters_set_updated_at',
        'live_sondes:live_sondes_set_updated_at',
        'web_sdr_receivers:web_sdr_receivers_set_updated_at',
        'worker_heartbeats:worker_heartbeats_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1   -- FOR EACH ROW
              AND (t.tgtype & 2) = 2   -- BEFORE
              AND (t.tgtype & 16) = 16 -- UPDATE
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

-- Watchdog alert schema (0009).
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['alert_events', 'alert_scan_state'];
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
        'watchdogs:user_id,name,event_types,last_fired_at',
        'alert_events:id,watchdog_id,user_id,event_type,entity_type,entity_id,title,body,payload,dedupe_key,status,attempts,next_attempt_at,sent_at,error,created_at',
        'alert_scan_state:stream,last_id,updated_at'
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

-- Legacy watchdog rows must remain valid: user_id is nullable and the new
-- name/event_types columns are NOT NULL with defaults. Alert outbox owner
-- columns are required.
DO $$
DECLARE
    def text;
    event_name text;
    expected text[] := ARRAY[
        'STATION_NEW', 'STATION_CHANGED', 'STATION_EXPIRED',
        'CHANNEL_NEW', 'CHANNEL_CHANGED', 'CHANNEL_EXPIRED',
        'REPEATER_NEW', 'REPEATER_CHANGED', 'REPEATER_STATUS'
    ];
BEGIN
    IF EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'user_id'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'watchdogs.user_id must be nullable for legacy rows';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'name'
          AND data_type = 'character varying'
          AND character_maximum_length = 100
          AND is_nullable = 'NO'
          AND column_default = '''Watchdog''::character varying'
    ) THEN
        RAISE EXCEPTION 'watchdogs.name must be varchar(100) NOT NULL DEFAULT ''Watchdog''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'event_types'
          AND data_type = 'ARRAY'
          AND udt_name = '_text'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'watchdogs.event_types must be text[] NOT NULL';
    END IF;

    SELECT pg_get_expr(d.adbin, d.adrelid) INTO def
    FROM pg_attrdef d
    JOIN pg_attribute a ON a.attrelid = d.adrelid AND a.attnum = d.adnum
    WHERE d.adrelid = to_regclass('public.watchdogs')
      AND a.attname = 'event_types';
    IF def IS NULL THEN
        RAISE EXCEPTION 'watchdogs.event_types must have a default';
    END IF;
    FOREACH event_name IN ARRAY expected LOOP
        IF position(event_name IN def) = 0 THEN
            RAISE EXCEPTION 'watchdogs.event_types default is missing %', event_name;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'last_fired_at'
          AND data_type = 'timestamp with time zone'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'watchdogs.last_fired_at must be a nullable timestamptz';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'alert_events'
          AND column_name = 'watchdog_id'
          AND data_type = 'uuid'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'alert_events.watchdog_id must be uuid NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'alert_events'
          AND column_name = 'user_id'
          AND data_type = 'uuid'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'alert_events.user_id must be uuid NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'alert_events'
          AND column_name = 'payload'
          AND data_type = 'jsonb'
    ) THEN
        RAISE EXCEPTION 'alert_events.payload must be jsonb';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'alert_events'
          AND column_name = 'dedupe_key'
          AND data_type = 'character'
          AND character_maximum_length = 64
    ) THEN
        RAISE EXCEPTION 'alert_events.dedupe_key must be char(64)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'alert_events'
          AND column_name = 'status'
          AND data_type = 'character varying'
          AND character_maximum_length = 20
          AND is_nullable = 'NO'
          AND column_default LIKE '''PENDING''%'
    ) THEN
        RAISE EXCEPTION 'alert_events.status must be varchar(20) NOT NULL DEFAULT ''PENDING''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'alert_events'
          AND column_name = 'sent_at'
          AND data_type = 'timestamp with time zone'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'alert_events.sent_at must be a nullable timestamptz';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'alert_events'
          AND column_name = 'attempts'
          AND column_default = '0'
    ) THEN
        RAISE EXCEPTION 'alert_events.attempts must default to 0';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'watchdogs:watchdogs_user_id_fkey',
        'alert_events:alert_events_status_chk',
        'alert_events:alert_events_entity_chk',
        'alert_events:alert_events_dedupe_uq',
        'alert_events:alert_events_watchdog_id_fkey',
        'alert_events:alert_events_user_id_fkey'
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
        WHERE conname = 'alert_events_dedupe_uq'
          AND conrelid = to_regclass('public.alert_events')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (watchdog_id, dedupe_key)'
    ) THEN
        RAISE EXCEPTION 'alert_events_dedupe_uq must be UNIQUE (watchdog_id, dedupe_key)';
    END IF;

    -- Compare the allowed label set instead of the deparsed expression text:
    -- a pg_dump/pg_restore round trip of a varchar IN (...) check re-renders
    -- the array-element casts, and the text differs even though the constraint
    -- is semantically identical. The set of quoted uppercase labels is stable.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'alert_events_status_chk'
          AND c.conrelid = to_regclass('public.alert_events')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) LIKE '%(status)::text%'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z_]+)''', 'g') AS m
          ) = ARRAY['FAILED', 'PENDING', 'SENT', 'SKIPPED']
    ) THEN
        RAISE EXCEPTION 'alert_events_status_chk must allow PENDING, SENT, FAILED, and SKIPPED only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'alert_events_entity_chk'
          AND c.conrelid = to_regclass('public.alert_events')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) LIKE '%(entity_type)::text%'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z_]+)''', 'g') AS m
          ) = ARRAY['BTS_SITE', 'CHANNEL', 'NETWORK', 'REPEATER', 'SATELLITE', 'STATION', 'TEST']
    ) THEN
        RAISE EXCEPTION 'alert_events_entity_chk must allow STATION, CHANNEL, REPEATER, TEST, BTS_SITE, SATELLITE, and NETWORK only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_user_id_fkey'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (user_id) REFERENCES users(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key watchdogs.user_id -> users.id with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'alert_events_watchdog_id_fkey'
          AND conrelid = to_regclass('public.alert_events')
          AND contype = 'f'
          AND confrelid = to_regclass('public.watchdogs')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (watchdog_id) REFERENCES watchdogs(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key alert_events.watchdog_id -> watchdogs.id with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'alert_events_user_id_fkey'
          AND conrelid = to_regclass('public.alert_events')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (user_id) REFERENCES users(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key alert_events.user_id -> users.id with ON DELETE CASCADE';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'watchdogs_user_idx:watchdogs:btree',
        'alert_events_pending_idx:alert_events:btree',
        'alert_events_user_date_idx:alert_events:btree',
        'alert_events_watchdog_date_idx:alert_events:btree',
        'alert_events_status_date_idx:alert_events:btree',
        'alert_events_status_sent_idx:alert_events:btree'
    ];
    idx text;
    tbl text;
    method text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using %', idx, tbl, method;
        END IF;
    END LOOP;

    -- Only pending rows are scanned by the dispatcher.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'alert_events_pending_idx'
          AND tc.relname = 'alert_events'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indpred IS NOT NULL
          AND pg_get_expr(i.indpred, i.indrelid) ILIKE '%PENDING%'
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'status'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'next_attempt_at'
    ) THEN
        RAISE EXCEPTION 'alert_events_pending_idx must be a partial index on (status, next_attempt_at) WHERE status = ''PENDING''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'alert_events_user_date_idx'
          AND i.indrelid = to_regclass('public.alert_events')
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'user_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'alert_events_user_date_idx must be (user_id, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'alert_events_watchdog_date_idx'
          AND i.indrelid = to_regclass('public.alert_events')
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'watchdog_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'alert_events_watchdog_date_idx must be (watchdog_id, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'alert_events_status_date_idx'
          AND i.indrelid = to_regclass('public.alert_events')
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'status'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'alert_events_status_date_idx must be (status, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'alert_events_status_sent_idx'
          AND i.indrelid = to_regclass('public.alert_events')
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'status'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'sent_at'
    ) THEN
        RAISE EXCEPTION 'alert_events_status_sent_idx must be (status, sent_at)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'watchdogs_user_idx'
          AND i.indrelid = to_regclass('public.watchdogs')
          AND i.indnkeyatts = 1
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'user_id'
    ) THEN
        RAISE EXCEPTION 'watchdogs_user_idx must be (user_id)';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgname = 'alert_scan_state_set_updated_at'
          AND t.tgrelid = to_regclass('public.alert_scan_state')
          AND NOT t.tgisinternal
          AND t.tgfoid = 'public.set_updated_at()'::regprocedure
          AND (t.tgtype & 1) = 1   -- FOR EACH ROW
          AND (t.tgtype & 2) = 2   -- BEFORE
          AND (t.tgtype & 16) = 16 -- UPDATE
    ) THEN
        RAISE EXCEPTION 'missing BEFORE UPDATE trigger alert_scan_state_set_updated_at on public.alert_scan_state';
    END IF;
END
$$;

-- The 0009 migration seeds one cursor per history stream to the max id that
-- existed at migration time. Assert that seed where it is still observable:
-- the cursor must be at least the pre-migration max, may only advance up to the
-- newest id ever written, and must equal the pre-migration max exactly when no
-- rows were appended since.
--
-- `live_repeater_history` is pruned after 90 days. Pruning can remove rows at or
-- below the cursor, so `MAX(id)` is not a valid upper bound: after a partial
-- prune a valid cursor may be greater than the retained max. The identity
-- sequence watermark never decreases when rows are deleted, so it remains a
-- sound upper bound. An unused sequence (`is_called = false`) has not allocated
-- its `last_value` yet, so its effective watermark is `last_value - 1`.
-- Fall back to the row max only if the table somehow has no owned sequence.
--
-- Accepted risk (test gap): this script uses psql meta-commands and a seeded
-- `_sqlx_migrations`, so the Rust DB suite cannot execute it end to end.
-- Reproduce the watermark edges manually against a throwaway database:
--
--   BEGIN;
--   -- Partial prune: three rows existed, the cursor advanced to 3, then the
--   -- rows aged out. `MAX(id)` is 0 but the sequence watermark is 3.
--   INSERT INTO live_repeater_history
--       (repeater_id, source_type, source_id, observed_at, status, change_kind)
--     SELECT gen_random_uuid(), 'BRANDMEISTER', 'manual-' || g, now(),
--            'ONLINE', 'ADDED'
--     FROM generate_series(1, 3) g;
--   UPDATE alert_scan_state SET last_id = 3
--   WHERE stream = 'live_repeater_history';
--   DELETE FROM live_repeater_history;
--   \i scripts/check-schema.sql   -- must print: schema checks passed
--   ROLLBACK;
--
--   BEGIN;
--   -- Unused sequence: after RESTART WITH 5, only ids through 4 are
--   -- allocated (`is_called = false`), so a cursor of 5 must fail.
--   ALTER SEQUENCE live_repeater_history_id_seq RESTART WITH 5;
--   UPDATE alert_scan_state SET last_id = 5
--   WHERE stream = 'live_repeater_history';
--   \i scripts/check-schema.sql   -- must fail: beyond the retained watermark 4
--   ROLLBACK;
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'station_history:station_history:false',
        'station_channel_state_history:station_channel_state_history:false',
        'live_repeater_history:live_repeater_history:true',
        'bts_site_events:bts_site_events:true'
    ];
    stream_name text;
    tbl text;
    prunable boolean;
    migration_time timestamptz;
    pre_migration_max bigint;
    current_max bigint;
    sequence_name text;
    sequence_watermark bigint;
    sequence_called boolean;
    retained_max bigint;
    uses_sequence boolean;
    last_id bigint;
BEGIN
    SELECT installed_on INTO migration_time
    FROM _sqlx_migrations
    WHERE version = 9;
    IF migration_time IS NULL THEN
        RAISE EXCEPTION 'missing _sqlx_migrations row for version 9';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        stream_name := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        prunable := split_part(spec, ':', 3) = 'true';

        SELECT a.last_id INTO last_id
        FROM alert_scan_state a
        WHERE a.stream = stream_name;
        IF last_id IS NULL OR last_id < 0 THEN
            RAISE EXCEPTION 'missing seeded alert_scan_state row for %', stream_name;
        END IF;

        EXECUTE format(
            'SELECT COALESCE(MAX(id), 0) FROM public.%I WHERE created_at <= $1',
            tbl
        )
        INTO pre_migration_max
        USING migration_time;

        EXECUTE format('SELECT COALESCE(MAX(id), 0) FROM public.%I', tbl)
        INTO current_max;

        IF last_id < pre_migration_max THEN
            RAISE EXCEPTION
                'alert_scan_state.% cursor % is behind the pre-migration max %',
                stream_name, last_id, pre_migration_max;
        END IF;

        -- Compute one upper bound so the prunable and non-prunable branches
        -- cannot drift: the sequence watermark when a sequence exists, else
        -- the retained row max.
        retained_max := current_max;
        uses_sequence := false;

        IF prunable THEN
            sequence_name := pg_get_serial_sequence('public.' || tbl, 'id');
            IF sequence_name IS NOT NULL THEN
                -- `pg_get_serial_sequence` returns a schema-qualified name;
                -- quote both parts with `%I` instead of interpolating raw text.
                EXECUTE format(
                    'SELECT last_value, is_called FROM %I.%I',
                    split_part(sequence_name, '.', 1),
                    split_part(sequence_name, '.', 2)
                )
                INTO sequence_watermark, sequence_called;

                -- Before the first `nextval`, `last_value` has not been
                -- allocated; the highest allocated id is one less.
                retained_max := CASE
                    WHEN sequence_called THEN sequence_watermark
                    ELSE sequence_watermark - 1
                END;
                uses_sequence := true;
            END IF;
        END IF;

        IF last_id > retained_max THEN
            IF uses_sequence THEN
                RAISE EXCEPTION
                    'alert_scan_state.% cursor % is beyond the retained watermark %',
                    stream_name, last_id, retained_max;
            ELSE
                RAISE EXCEPTION
                    'alert_scan_state.% cursor % is beyond the current max %',
                    stream_name, last_id, retained_max;
            END IF;
        END IF;

        IF retained_max = pre_migration_max AND last_id <> pre_migration_max THEN
            RAISE EXCEPTION
                'alert_scan_state.% cursor % must equal the seeded pre-migration max % when no rows were appended',
                stream_name, last_id, pre_migration_max;
        END IF;
    END LOOP;
END
$$;

-- Provenance state history (0011). The history mirror copies every metadata
-- column the migration's trigger writes, except the deliberately omitted raw
-- payload.
DO $$
BEGIN
    IF to_regclass('public.station_source_state_history') IS NULL THEN
        RAISE EXCEPTION 'missing table station_source_state_history';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'station_id:uuid:NO:NULL',
        'snapshot_date:date:NO:NULL',
        'source_type:character varying:NO:30',
        'source_record_id:character varying:YES:100',
        'source_dataset:character varying:YES:100',
        'source_file:character varying:YES:255',
        'source_url:text:YES:NULL',
        'source_license:character varying:YES:50',
        'retrieved_at:timestamp with time zone:YES:NULL',
        'row_hash:character:NO:64',
        'occurrence_count:integer:NO:NULL',
        'created_at:timestamp with time zone:NO:NULL'
    ];
    col text;
    typ text;
    nullable text;
    max_len text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        typ := split_part(spec, ':', 2);
        nullable := split_part(spec, ':', 3);
        max_len := split_part(spec, ':', 4);

        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = 'station_source_state_history'
              AND column_name = col
              AND data_type = typ
              AND is_nullable = nullable
              AND (
                  max_len = 'NULL'
                  OR character_maximum_length = max_len::integer
              )
        ) THEN
            RAISE EXCEPTION 'station_source_state_history.% must be % % (length %)', col, typ, nullable, max_len;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'station_source_state_history_pkey'
          AND conrelid = to_regclass('public.station_source_state_history')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (id)'
    ) THEN
        RAISE EXCEPTION 'missing primary key station_source_state_history_pkey on (id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'station_source_state_history_occurrence_count_chk'
          AND conrelid = to_regclass('public.station_source_state_history')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) = 'CHECK ((occurrence_count > 0))'
    ) THEN
        RAISE EXCEPTION 'station_source_state_history_occurrence_count_chk must CHECK (occurrence_count > 0)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'station_source_state_history'
          AND column_name = 'occurrence_count'
          AND column_default = '1'
    ) THEN
        RAISE EXCEPTION 'station_source_state_history.occurrence_count must default to 1';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        JOIN pg_am am ON am.oid = ic.relam
        WHERE ic.relname = 'station_source_state_history_station_date_idx'
          AND tc.relname = 'station_source_state_history'
          AND tc.relnamespace = 'public'::regnamespace
          AND am.amname = 'btree'
          AND i.indisvalid
          AND i.indnkeyatts = 3
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'station_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'snapshot_date'
          AND pg_get_indexdef(i.indexrelid, 3, true) = 'id'
          AND pg_get_indexdef(i.indexrelid) LIKE '%snapshot_date DESC%'
          AND pg_get_indexdef(i.indexrelid) LIKE '%id DESC%'
    ) THEN
        RAISE EXCEPTION 'station_source_state_history_station_date_idx must be (station_id, snapshot_date DESC, id DESC)';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        JOIN pg_am am ON am.oid = ic.relam
        WHERE ic.relname = 'station_source_state_history_identity_idx'
          AND tc.relname = 'station_source_state_history'
          AND tc.relnamespace = 'public'::regnamespace
          AND am.amname = 'btree'
          AND i.indisvalid
          AND i.indnkeyatts = 5
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'station_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'source_type'
          AND pg_get_indexdef(i.indexrelid, 3, true) =
              $idxdef$COALESCE(source_record_id, ''::character varying)$idxdef$
          AND pg_get_indexdef(i.indexrelid, 4, true) = 'row_hash'
          AND pg_get_indexdef(i.indexrelid, 5, true) = 'snapshot_date'
          AND pg_get_indexdef(i.indexrelid) LIKE '%snapshot_date DESC%'
    ) THEN
        RAISE EXCEPTION 'station_source_state_history_identity_idx must be (station_id, source_type, coalesce(source_record_id, ''''), row_hash, snapshot_date DESC)';
    END IF;
END
$$;

-- 0011: the AFTER INSERT OR UPDATE mirror trigger on station_sources.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public'
          AND p.proname = 'record_station_source_state'
          AND p.prorettype = 'trigger'::regtype
    ) THEN
        RAISE EXCEPTION 'missing function record_station_source_state()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgname = 'station_sources_record_state'
          AND t.tgrelid = to_regclass('public.station_sources')
          AND NOT t.tgisinternal
          AND t.tgfoid = 'public.record_station_source_state()'::regprocedure
          AND (t.tgtype & 1) = 1   -- FOR EACH ROW
          AND (t.tgtype & 2) = 0   -- AFTER
          AND (t.tgtype & 4) = 4   -- INSERT
          AND (t.tgtype & 16) = 16 -- UPDATE
    ) THEN
        RAISE EXCEPTION 'missing AFTER INSERT OR UPDATE trigger station_sources_record_state on public.station_sources';
    END IF;

    IF pg_get_functiondef('public.record_station_source_state()'::regprocedure)
           NOT LIKE '%station_source_state_history%'
       OR pg_get_functiondef('public.record_station_source_state()'::regprocedure)
           NOT LIKE '%snapshot_date%'
       OR pg_get_functiondef('public.record_station_source_state()'::regprocedure)
           NOT LIKE '%occurrence_count%'
    THEN
        RAISE EXCEPTION 'record_station_source_state() must insert snapshot_date and occurrence_count into station_source_state_history';
    END IF;
END
$$;

-- City centroids (0015). The unique key prevents duplicate coordinate rows and
-- the view only exposes names that resolve to one coordinate.
DO $$
BEGIN
    IF to_regclass('public.city_centroids') IS NULL THEN
        RAISE EXCEPTION 'missing table city_centroids';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'id:bigint:NO',
        'name:text:NO',
        'normalized_name:text:NO',
        'lat:double precision:NO',
        'lon:double precision:NO',
        'source_version:text:NO',
        'attribution:text:NO'
    ];
    col text;
    typ text;
    nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        typ := split_part(spec, ':', 2);
        nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = 'city_centroids'
              AND column_name = col
              AND data_type = typ
              AND is_nullable = nullable
        ) THEN
            RAISE EXCEPTION 'city_centroids.% must be % %', col, typ, nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conrelid = to_regclass('public.city_centroids')
          AND c.contype = 'u'
          AND (
              SELECT array_agg(a.attname::text ORDER BY k.ord)
              FROM unnest(c.conkey) WITH ORDINALITY AS k(attnum, ord)
              JOIN pg_attribute a
                ON a.attrelid = c.conrelid AND a.attnum = k.attnum
          ) = ARRAY['normalized_name', 'lat', 'lon']
    ) THEN
        RAISE EXCEPTION 'city_centroids must have a unique constraint on (normalized_name, lat, lon)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'city_centroids_pkey'
          AND conrelid = to_regclass('public.city_centroids')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (id)'
    ) THEN
        RAISE EXCEPTION 'missing primary key city_centroids_pkey on (id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'city_centroids_lat_check'
          AND conrelid = to_regclass('public.city_centroids')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) =
              $def$CHECK (((lat >= ('-90'::integer)::double precision) AND (lat <= (90)::double precision)))$def$
    ) THEN
        RAISE EXCEPTION 'city_centroids_lat_check must bound lat to [-90, 90]';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'city_centroids_lon_check'
          AND conrelid = to_regclass('public.city_centroids')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) =
              $def$CHECK (((lon >= ('-180'::integer)::double precision) AND (lon <= (180)::double precision)))$def$
    ) THEN
        RAISE EXCEPTION 'city_centroids_lon_check must bound lon to [-180, 180]';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        JOIN pg_am am ON am.oid = ic.relam
        WHERE ic.relname = 'city_centroids_normalized_idx'
          AND tc.relname = 'city_centroids'
          AND tc.relnamespace = 'public'::regnamespace
          AND am.amname = 'btree'
          AND i.indisvalid
          AND i.indnkeyatts = 1
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'normalized_name'
    ) THEN
        RAISE EXCEPTION 'city_centroids_normalized_idx must be a btree index on (normalized_name)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relname = 'city_centroid_unique'
          AND c.relkind = 'v'
    ) THEN
        RAISE EXCEPTION 'missing view city_centroid_unique';
    END IF;

    -- Compare the complete deparsed definition (whitespace-collapsed) so the
    -- view cannot drift to a different select list or to `= 10`.
    IF btrim(regexp_replace(
           pg_get_viewdef('public.city_centroid_unique'::regclass, true),
           '\s+', ' ', 'g'
       )) <> $def$SELECT normalized_name, min(name) AS name, min(lat) AS lat, min(lon) AS lon FROM city_centroids GROUP BY normalized_name HAVING count(DISTINCT ROW(lat, lon)) = 1;$def$ THEN
        RAISE EXCEPTION 'city_centroid_unique must select normalized_name/name/lat/lon from city_centroids and keep only single-coordinate names';
    END IF;
END
$$;

-- 0014: generated planar Point columns and their GiST indexes.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'stations:stations_location_geom_gist',
        'station_state_history:station_state_history_location_geom_gist'
    ];
    tbl text;
    idx text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        idx := split_part(spec, ':', 2);

        IF NOT EXISTS (
            SELECT 1
            FROM pg_attribute a
            JOIN pg_attrdef d
              ON d.adrelid = a.attrelid AND d.adnum = a.attnum
            WHERE a.attrelid = to_regclass(format('public.%I', tbl))
              AND a.attname = 'location_geom'
              AND a.attgenerated = 's'
              AND format_type(a.atttypid, a.atttypmod) = 'geometry(Point,4326)'
              AND regexp_replace(
                      pg_get_expr(d.adbin, d.adrelid), '\s+', ' ', 'g'
                  ) = '(location)::geometry'
        ) THEN
            RAISE EXCEPTION 'public.%.location_geom must be a stored generated geometry(Point,4326) column derived from location', tbl;
        END IF;

        IF NOT EXISTS (
            SELECT 1
            FROM geometry_columns
            WHERE f_table_schema = 'public'
              AND f_table_name = tbl
              AND f_geometry_column = 'location_geom'
              AND srid = 4326
              AND upper(type) = 'POINT'
        ) THEN
            RAISE EXCEPTION 'missing geometry(Point,4326) column public.%.location_geom', tbl;
        END IF;

        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = 'gist'
              AND i.indisvalid
              AND i.indnkeyatts = 1
              AND pg_get_indexdef(i.indexrelid, 1, true) = 'location_geom'
        ) THEN
            RAISE EXCEPTION 'missing GiST index % on public.% (location_geom)', idx, tbl;
        END IF;
    END LOOP;
END
$$;

-- 0012/0013: expression GiST indexes for the historical link prefilter. Both
-- must build the segment in geometry space (not geography) and keep the
-- partial predicate that matches the candidate query.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        JOIN pg_am am ON am.oid = ic.relam
        WHERE ic.relname = 'station_state_history_link_geom_gist'
          AND tc.relname = 'station_state_history'
          AND tc.relnamespace = 'public'::regnamespace
          AND am.amname = 'gist'
          AND i.indisvalid
          AND i.indnkeyatts = 1
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) =
              'st_makeline(location::geometry, point_b_location::geometry)'
          AND regexp_replace(
                  pg_get_expr(i.indpred, i.indrelid), '\s+', ' ', 'g'
              ) = '((location IS NOT NULL) AND (point_b_location IS NOT NULL))'
    ) THEN
        RAISE EXCEPTION 'station_state_history_link_geom_gist must be a partial GiST index on ST_MakeLine(location::geometry, point_b_location::geometry) WHERE both endpoints are non-null';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        JOIN pg_am am ON am.oid = ic.relam
        WHERE ic.relname = 'station_state_history_link_geom_3857_gist'
          AND tc.relname = 'station_state_history'
          AND tc.relnamespace = 'public'::regnamespace
          AND am.amname = 'gist'
          AND i.indisvalid
          AND i.indnkeyatts = 1
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) =
              'st_transform(st_makeline(location::geometry, point_b_location::geometry), 3857)'
          AND regexp_replace(
                  pg_get_expr(i.indpred, i.indrelid), '\s+', ' ', 'g'
              ) = '((location IS NOT NULL) AND (point_b_location IS NOT NULL))'
    ) THEN
        RAISE EXCEPTION 'station_state_history_link_geom_3857_gist must be a partial GiST index on ST_Transform(ST_MakeLine(...), 3857) WHERE both endpoints are non-null';
    END IF;
END
$$;

-- Ingest progress (0017) and quality counters (0018): the run carries its
-- current phase, the prepared row total, write progress that can be polled
-- from another connection while the snapshot transaction is still open, and
-- optional counts of skipped and deduplicated rows.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'phase:text:NO',
        'rows_total:bigint:YES',
        'rows_processed:bigint:NO',
        'last_progress_at:timestamp with time zone:NO',
        'rows_skipped:bigint:YES',
        'rows_deduplicated:bigint:YES'
    ];
    col text;
    typ text;
    nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        typ := split_part(spec, ':', 2);
        nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = 'ingest_runs'
              AND column_name = col
              AND data_type = typ
              AND is_nullable = nullable
        ) THEN
            RAISE EXCEPTION 'missing column ingest_runs.% as % (nullable %)',
                col, typ, nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'ingest_runs'
          AND column_name = 'phase'
          AND column_default LIKE '''DOWNLOAD''%'
    ) THEN
        RAISE EXCEPTION 'ingest_runs.phase must default to ''DOWNLOAD''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'ingest_runs'
          AND column_name = 'rows_processed'
          AND column_default = '0'
    ) THEN
        RAISE EXCEPTION 'ingest_runs.rows_processed must default to 0';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'ingest_runs'
          AND column_name = 'last_progress_at'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'ingest_runs.last_progress_at must default to now()';
    END IF;
END
$$;

DO $$
DECLARE
    con text;
    expected text[] := ARRAY[
        'ingest_runs_phase_chk',
        'ingest_runs_progress_bounds_chk',
        'ingest_runs_rows_skipped_chk',
        'ingest_runs_rows_deduplicated_chk'
    ];
BEGIN
    FOREACH con IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass('public.ingest_runs')
              AND contype = 'c'
        ) THEN
            RAISE EXCEPTION 'missing CHECK constraint ingest_runs.%', con;
        END IF;
    END LOOP;

    -- Compare the allowed label set instead of the deparsed expression text,
    -- for the same reason as alert_events_status_chk above.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'ingest_runs_phase_chk'
          AND c.conrelid = to_regclass('public.ingest_runs')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z_]+)''', 'g') AS m
          ) = ARRAY['DONE', 'DOWNLOAD', 'PARSE', 'WRITE']
    ) THEN
        RAISE EXCEPTION 'ingest_runs_phase_chk must allow DOWNLOAD, PARSE, WRITE, and DONE only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'ingest_runs_progress_bounds_chk'
          AND conrelid = to_regclass('public.ingest_runs')
          AND contype = 'c'
          AND regexp_replace(pg_get_constraintdef(oid), '\s+', ' ', 'g') LIKE
              '%rows_total IS NULL%'
          AND regexp_replace(pg_get_constraintdef(oid), '\s+', ' ', 'g') LIKE
              '%rows_processed <= rows_total%'
    ) THEN
        RAISE EXCEPTION 'ingest_runs_progress_bounds_chk must allow null totals but keep rows_processed <= rows_total';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'ingest_runs_source_started_idx'
          AND tc.relname = 'ingest_runs'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 3
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'source_type'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'started_at'
          AND pg_get_indexdef(i.indexrelid, 3, true) = 'id'
          AND pg_get_indexdef(i.indexrelid) LIKE '%started_at DESC%'
          AND pg_get_indexdef(i.indexrelid) LIKE '%id DESC%'
    ) THEN
        RAISE EXCEPTION 'ingest_runs_source_started_idx must be (source_type, started_at DESC, id DESC)';
    END IF;
END
$$;

-- 0019: the default station list order sorts station_name with the ICU
-- pl-PL collation. The index must carry that collation, cover every station
-- (NULL names sort last), and be usable by both filtered and unfiltered lists.
--
-- PostgreSQL omits the default ASC NULLS LAST from pg_get_indexdef, so the
-- explicit rendering is accepted when present and the equivalent ASC +
-- NULLS-LAST indoption bits otherwise. NULLS FIRST (bit 2) and DESC (bit 1)
-- must both be unset.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        JOIN pg_am am ON am.oid = ic.relam
        JOIN pg_collation coll ON coll.oid = i.indcollation[0]
        WHERE ic.relname = 'stations_name_pl_idx'
          AND tc.relname = 'stations'
          AND tc.relnamespace = 'public'::regnamespace
          AND am.amname = 'btree'
          AND i.indisvalid
          AND i.indnkeyatts = 1
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'station_name'
          AND coll.collname = 'pl-PL-x-icu'
          AND i.indpred IS NULL
          AND (i.indoption[0] & 1) = 0
          AND (
              pg_get_indexdef(i.indexrelid) LIKE '%NULLS LAST%'
              OR (i.indoption[0] & 2) = 0
          )
    ) THEN
        RAISE EXCEPTION 'stations_name_pl_idx must be a full btree index on (station_name COLLATE "pl-PL-x-icu" ASC NULLS LAST)';
    END IF;
END
$$;

-- 0020: source catalog, worker catalog/run history, manual imports, and the
-- Phase B1 external-data tables. External tables stay empty in Phase A; the
-- catalog seeds are asserted by presence so local operator rows can be added.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'source_catalog', 'worker_catalog', 'worker_runs', 'manual_imports',
        'external_sites', 'external_site_channels', 'external_operators',
        'callsign_directory', 'external_equipment',
        'external_equipment_stations', 'numbering_plans', 'broadband_sites'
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
        'source_catalog:key,name,category,license,attribution,enabled,auth_mode,key_free,api_key_env,terms_url,license_status,privacy_review,data_freshness,refresh_interval_secs,daily_budget,bulk_source_url,stale_after_secs,confidence,updated_at,acquisition_mode,manual_file_types,manual_max_bytes,consent_required,consent_reference,consent_date',
        'worker_catalog:worker,source_key,category,data_category,worker_kind,fetch_mode,deployment_kind,health_mode,endpoint,schedule,priority,enabled,needs_network,needs_secrets,secret_env_prefix,retention_days,updated_at',
        'worker_runs:id,worker,started_at,finished_at,status,items_seen,items_changed,error',
        'manual_imports:id,source_key,filename,content_sha256,bytes,content_type,storage_key,uploaded_by,uploaded_at,status,error,processed_at,license_confirmed,attempts,claimed_at',
        'external_sites:id,source,external_id,category,name,operator,location,tags,license,attribution,confidence,fetched_at,updated_at',
        'external_site_channels:id,site_id,freq_tx_hz,freq_rx_hz,bandwidth_hz,mode,ctcss_hz,offset_hz,status,valid_from,valid_to,updated_at',
        'external_operators:id,source,external_id,name,nip,status,services,raw,updated_at,legal_form,region,networks,website,entry_date,removal_date,entry_mode,license,attribution,confidence,fetched_at',
        'callsign_directory:id,source,dmr_id,callsign,name,country,updated_at',
        'external_equipment:id,source,external_id,entity_name,entity_address,legal_form,status,decision_text,application_no,entry_date,planned_use_start_date,station_count,license,attribution,confidence,raw,fetched_at,updated_at',
        'external_equipment_stations:id,equipment_id,source,external_id,operator_no,station_id,station_name,city,street,house_no,gus_code,system_type,cell_type,antenna_height_m,polarization,erp,azimuth_deg,elevation_deg,area_radius_km,latitude,longitude,location,equipment,frequency_specs,raw,fetched_at,updated_at',
        'numbering_plans:id,source,external_id,category,number_raw,number_prefix,number_pattern,number_kind,provider_id,provider_name,zone_ab,zone_name,zone_symbol,numbering_area,number_type,service_code,service_description,service_entity,network,location,date_added,date_deleted,modified_at,license,attribution,confidence,raw,fetched_at,updated_at',
        'broadband_sites:id,source,external_id,operator_id,operator_name,name,node_type,voivodeship,county,municipality,city,street,house_no,postal_code,latitude,longitude,location,snapshot_date,license,attribution,confidence,raw,fetched_at,updated_at'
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
        'external_sites:location',
        'external_equipment_stations:location',
        'broadband_sites:location'
    ];
    tbl text;
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM geography_columns
            WHERE f_table_schema = 'public'
              AND f_table_name = tbl
              AND f_geography_column = col
              AND srid = 4326
              AND type = 'Point'
        ) THEN
            RAISE EXCEPTION 'missing geography(Point,4326) column public.%.%', tbl, col;
        END IF;
    END LOOP;
END
$$;

-- 0020: catalog and external tables carry bounds and cross-column checks that
-- the admin gate and future workers rely on.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'worker_catalog:worker_catalog_priority_chk',
        'worker_catalog:worker_catalog_retention_chk',
        'worker_runs:worker_runs_finished_chk',
        'worker_runs:worker_runs_items_chk',
        'manual_imports:manual_imports_bytes_chk',
        'manual_imports:manual_imports_attempts_chk',
        'external_site_channels:external_site_channels_freq_tx_chk',
        'external_site_channels:external_site_channels_freq_rx_chk',
        'external_site_channels:external_site_channels_valid_window_chk',
        'source_catalog:source_catalog_manual_file_types_chk',
        'source_catalog:source_catalog_manual_max_bytes_chk',
        'source_catalog:source_catalog_consent_chk',
        'source_catalog:source_catalog_consent_ref_len_chk',
        'source_catalog:source_catalog_network_meta_chk',
        'callsign_directory:callsign_directory_dmr_id_chk',
        'external_equipment:external_equipment_station_count_chk',
        'numbering_plans:numbering_plans_category_chk'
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
              AND contype = 'c'
        ) THEN
            RAISE EXCEPTION 'missing CHECK constraint %.%', tbl, con;
        END IF;
    END LOOP;
END
$$;

-- Every catalog label list is a closed allowlist. Compare the sorted label set
-- rather than the deparsed expression text so a pg_dump round trip cannot fail
-- the check spuriously.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'source_catalog:source_catalog_category_chk:UKE_PL,UKE_OPEN_DATA,EXTERNAL_STATIC,LIVE_RF,MESH_LORA,DMR_NETWORKS,ENVIRONMENT,GEOSPATIAL,DERIVED,AMATEUR,MARITIME,SPECTRUM,CELLULAR,NETWORK_INFRA',
        'source_catalog:source_catalog_auth_mode_chk:FREE_NO_KEY,FREE_KEY,FREE_ACCOUNT,FREE_APPROVAL,RECIPROCITY,RESTRICTED,NO_API,PAID',
        'source_catalog:source_catalog_license_status_chk:pending,approved,rejected',
        'worker_catalog:worker_catalog_category_chk:UKE_PL,UKE_OPEN_DATA,EXTERNAL_STATIC,LIVE_RF,MESH_LORA,DMR_NETWORKS,ENVIRONMENT,GEOSPATIAL,DERIVED,BROADCAST,AMATEUR,MARITIME,SPECTRUM,CELLULAR,NETWORK_INFRA',
        'worker_catalog:worker_catalog_data_category_chk:STATIONS,NETWORK_SITES,REGISTRY,EXTERNAL_SITES,CALLSIGNS,LIVE_NODES,LIVE_AIRCRAFT,LIVE_VESSELS,HF_SPOTS,WEATHER,GEOSPATIAL,BROADCAST,SATELLITES,ANALYTICS,OPERATORS,EQUIPMENT,BROADBAND,NUMBERING,AMATEUR,MARITIME,SPECTRUM,CELL_SITES,NETWORK_CITIES,NETWORK_FACILITIES,NETWORK_ROUTES,SUBMARINE_CABLES',
        'worker_catalog:worker_catalog_kind_chk:BATCH_INGEST,FETCH_SYNC,LIVE_STREAM,LIVE_POLL,DERIVED,EXPORT',
        'worker_catalog:worker_catalog_fetch_mode_chk:HTTP_JSON,HTTP_CSV,HTTP_XLSX,HTTP_ZIP,HTTP_POST,FILE,S3,MQTT,WEBSOCKET,TCP,SCRAPE,DATABASE,COMPUTE,MANUAL',
        'worker_catalog:worker_catalog_deployment_kind_chk:scheduled_task,service',
        'worker_catalog:worker_catalog_health_mode_chk:interval,stream',
        'worker_runs:worker_runs_status_chk:RUNNING,OK,SKIPPED,DEGRADED,FAILED',
        'manual_imports:manual_imports_status_chk:UPLOADED,PARSING,SUCCEEDED,FAILED',
        'source_catalog:source_catalog_acquisition_mode_chk:AUTO_BULK,AUTO_KEY,SEMI_MANUAL,MANUAL_ONLY,DROP',
        'numbering_plans:numbering_plans_category_chk:PSTN,PLMN,MNC,NDSI,AUS,HESC,NDIN,NDS,ISPC,NSPC,VOIP,NRNP,M2M,ORVC'
    ];
    tbl text;
    con text;
    expected_labels text[];
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        expected_labels := string_to_array(split_part(spec, ':', 3), ',');

        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint c
            WHERE c.conname = con
              AND c.conrelid = to_regclass(format('public.%I', tbl))
              AND c.contype = 'c'
              AND (
                  SELECT array_agg(m[1] ORDER BY m[1])
                  FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Za-z0-9_]+)''', 'g') AS m
              ) = (
                  SELECT array_agg(label ORDER BY label)
                  FROM unnest(expected_labels) AS label
              )
        ) THEN
            RAISE EXCEPTION 'constraint %.% must allow exactly %', tbl, con, expected_labels;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'source_catalog:source_catalog_pkey:PRIMARY KEY (key)',
        'worker_catalog:worker_catalog_pkey:PRIMARY KEY (worker)',
        'worker_runs:worker_runs_pkey:PRIMARY KEY (id)',
        'manual_imports:manual_imports_pkey:PRIMARY KEY (id)',
        'external_sites:external_sites_source_external_id_uq:UNIQUE (source, external_id)',
        'external_operators:external_operators_source_external_id_uq:UNIQUE (source, external_id)',
        'callsign_directory:callsign_directory_source_dmr_id_uq:UNIQUE (source, dmr_id)',
        'external_equipment:external_equipment_pkey:PRIMARY KEY (id)',
        'external_equipment:external_equipment_source_external_id_uq:UNIQUE (source, external_id)',
        'external_equipment_stations:external_equipment_stations_pkey:PRIMARY KEY (id)',
        'external_equipment_stations:external_equipment_stations_source_external_id_uq:UNIQUE (source, external_id)',
        'numbering_plans:numbering_plans_pkey:PRIMARY KEY (id)',
        'numbering_plans:numbering_plans_source_external_id_uq:UNIQUE (source, external_id)',
        'broadband_sites:broadband_sites_pkey:PRIMARY KEY (id)',
        'broadband_sites:broadband_sites_source_external_id_uq:UNIQUE (source, external_id)'
    ];
    tbl text;
    con text;
    def text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        def := substr(spec, length(tbl) + length(con) + 3);

        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND pg_get_constraintdef(oid) = def
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %', tbl, con, def;
        END IF;
    END LOOP;

    -- Foreign keys and their delete action.
    specs := ARRAY[
        'worker_catalog:worker_catalog_source_key_fkey:source_catalog:n',
        'worker_runs:worker_runs_worker_fkey:worker_catalog:c',
        'manual_imports:manual_imports_source_key_fkey:source_catalog:a',
        'manual_imports:manual_imports_uploaded_by_fkey:users:a',
        'external_site_channels:external_site_channels_site_id_fkey:external_sites:c',
        'external_equipment_stations:external_equipment_stations_equipment_id_fkey:external_equipment:c'
    ];

    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);

        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = 'f'
              AND confrelid = to_regclass(format('public.%I', split_part(spec, ':', 3)))
              AND confdeltype = split_part(spec, ':', 4)
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be a foreign key to % with delete action %',
                tbl, con, split_part(spec, ':', 3), split_part(spec, ':', 4);
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'source_catalog_category_idx:source_catalog:btree:category',
        'worker_catalog_source_key_idx:worker_catalog:btree:source_key',
        'worker_catalog_category_idx:worker_catalog:btree:category',
        'worker_runs_finished_idx:worker_runs:btree:finished_at',
        'manual_imports_source_idx:manual_imports:btree:source_key',
        'manual_imports_claim_idx:manual_imports:btree:source_key',
        'external_sites_location_gist:external_sites:gist:location',
        'external_sites_source_idx:external_sites:btree:source',
        'external_sites_category_idx:external_sites:btree:category',
        'external_site_channels_site_idx:external_site_channels:btree:site_id',
        'external_operators_source_idx:external_operators:btree:source',
        'external_operators_nip_idx:external_operators:btree:nip',
        'external_operators_name_lower_idx:external_operators:btree:lower(name)',
        'external_operators_source_status_idx:external_operators:btree:source',
        'external_equipment_source_idx:external_equipment:btree:source',
        'external_equipment_name_lower_idx:external_equipment:btree:lower(entity_name)',
        'external_equipment_stations_equipment_idx:external_equipment_stations:btree:equipment_id',
        'external_equipment_stations_location_gist:external_equipment_stations:gist:location',
        'external_equipment_stations_system_idx:external_equipment_stations:btree:system_type',
        'numbering_plans_category_idx:numbering_plans:btree:category',
        'numbering_plans_number_prefix_idx:numbering_plans:btree:number_prefix',
        'numbering_plans_provider_idx:numbering_plans:btree:provider_id',
        'numbering_plans_number_raw_idx:numbering_plans:btree:number_raw',
        'broadband_sites_location_gist:broadband_sites:gist:location',
        'broadband_sites_source_idx:broadband_sites:btree:source',
        'broadband_sites_operator_idx:broadband_sites:btree:operator_name',
        'callsign_directory_callsign_idx:callsign_directory:btree:callsign',
        'callsign_directory_source_idx:callsign_directory:btree:source'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);

        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using % (first column %)',
                idx, tbl, method, first_col;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'worker_runs_worker_started_idx'
          AND tc.relname = 'worker_runs'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 3
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'worker'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'started_at'
          AND pg_get_indexdef(i.indexrelid, 3, true) = 'id'
          AND pg_get_indexdef(i.indexrelid) LIKE '%started_at DESC%'
          AND pg_get_indexdef(i.indexrelid) LIKE '%id DESC%'
    ) THEN
        RAISE EXCEPTION 'worker_runs_worker_started_idx must be (worker, started_at DESC, id DESC)';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'source_catalog:source_catalog_set_updated_at',
        'worker_catalog:worker_catalog_set_updated_at',
        'external_sites:external_sites_set_updated_at',
        'external_site_channels:external_site_channels_set_updated_at',
        'external_operators:external_operators_set_updated_at',
        'callsign_directory:callsign_directory_set_updated_at',
        'external_equipment:external_equipment_set_updated_at',
        'external_equipment_stations:external_equipment_stations_set_updated_at',
        'numbering_plans:numbering_plans_set_updated_at',
        'broadband_sites:broadband_sites_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1   -- FOR EACH ROW
              AND (t.tgtype & 2) = 2   -- BEFORE
              AND (t.tgtype & 16) = 16 -- UPDATE
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    source_key text;
    worker_name text;
BEGIN
    FOREACH source_key IN ARRAY ARRAY[
        'RRL', 'RADIOLINK', 'PWP', 'BROADCAST_RADIO', 'BROADCAST_TV',
        'AMATEUR', 'AIRPORT', 'GSM', 'PKP', 'REGISTRY',
        'BRANDMEISTER', 'FM_POLAND', 'SONDEHUB', 'WEBSDR',
        'REPEATERBOOK', 'KRRIT', 'RADIOID',
        'UKE_HOTSPOTS', 'UKE_TELECOM_OPERATORS', 'UKE_UNLICENSED_EQUIPMENT',
        'UKE_SIIB_BROADBAND', 'UKE_NUMBERING', 'OSM', 'OURAIRPORTS', 'OPENAIP',
        'CELESTRAK', 'SATNOGS', 'NOAA_SWPC'
    ] LOOP
        IF NOT EXISTS (SELECT 1 FROM source_catalog WHERE key = source_key) THEN
            RAISE EXCEPTION 'missing seeded source_catalog row %', source_key;
        END IF;
    END LOOP;

    FOREACH worker_name IN ARRAY ARRAY[
        'brandmeister', 'fm-poland', 'sondehub', 'web-sdr', 'repeaterbook', 'radioid',
        'uke-hotspots-worker', 'uke-telecom-operators-worker',
        'uke-unlicensed-equipment-worker', 'uke-siib-broadband-worker',
        'uke-numbering-worker', 'osm-overpass-worker', 'ourairports-worker',
        'openaip-worker', 'celestrak-worker', 'satnogs-worker',
        'noaa-swpc-worker'
    ] LOOP
        IF NOT EXISTS (SELECT 1 FROM worker_catalog WHERE worker = worker_name) THEN
            RAISE EXCEPTION 'missing seeded worker_catalog row %', worker_name;
        END IF;
    END LOOP;
END
$$;

-- 0021: per-source fetch cache, budget, and freshness state.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['fetch_cache', 'fetch_budget', 'source_freshness'];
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
        'fetch_cache:source_key,request_key,etag,last_modified,content_sha256,fetched_at,expires_at,next_allowed_at,status',
        'fetch_budget:source_key,daily_limit,used_today,window_started_at,min_interval_secs,last_request_at,next_allowed_at,updated_at',
        'source_freshness:source_key,last_success_at,last_attempt_at,last_error,data_freshness,stale_after_secs,stale,last_snapshot_key,updated_at'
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
        'fetch_cache:source_key,request_key',
        'fetch_budget:source_key',
        'source_freshness:source_key',
        'manual_imports:license_confirmed'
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
                  AND is_nullable = 'NO'
            ) THEN
                RAISE EXCEPTION 'column %.% must be NOT NULL', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'manual_imports_claim_idx'
          AND tc.relname = 'manual_imports'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 4
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'source_key'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'status'
          AND pg_get_indexdef(i.indexrelid, 3, true) = 'uploaded_at'
          AND pg_get_indexdef(i.indexrelid, 4, true) = 'id'
    ) THEN
        RAISE EXCEPTION 'manual_imports_claim_idx must be (source_key, status, uploaded_at, id)';
    END IF;
END
$$;

-- 0027: aviation reference tables, provenance, and licence-gated source seeds.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'external_airports', 'external_runways', 'external_navaids',
        'external_airport_frequencies', 'external_airspaces'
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
        'external_airports:id,source,external_id,ident,icao,iata,name,airport_type,municipality,iso_region,country,scheduled_service,elevation_m,latitude,longitude,location,license,attribution,confidence,raw,fetched_at,updated_at,missing_since',
        'external_runways:id,source,external_id,airport_external_id,airport_ident,length_m,width_m,surface,lighted,closed,le_ident,le_lat,le_lon,le_elevation_m,le_heading,he_ident,he_lat,he_lon,he_elevation_m,he_heading,raw,fetched_at,updated_at,missing_since',
        'external_navaids:id,source,external_id,ident,name,navaid_type,frequency_hz,latitude,longitude,location,elevation_m,iso_country,associated_airport,usage_type,power,license,attribution,confidence,raw,fetched_at,updated_at,missing_since',
        'external_airport_frequencies:id,source,external_id,airport_external_id,airport_ident,frequency_type,description,frequency_hz,raw,fetched_at,updated_at,missing_since',
        'external_airspaces:id,source,external_id,name,airspace_class,airspace_type,icao,country,lower_limit_m,upper_limit_m,lower_raw,upper_raw,geometry,license,attribution,confidence,raw,fetched_at,updated_at,missing_since'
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
        'external_airports:location',
        'external_navaids:location'
    ];
    tbl text;
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM geography_columns
            WHERE f_table_schema = 'public'
              AND f_table_name = tbl
              AND f_geography_column = col
              AND srid = 4326
              AND type = 'Point'
        ) THEN
            RAISE EXCEPTION 'missing geography(Point,4326) column public.%.%', tbl, col;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM geometry_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'external_airspaces'
          AND f_geometry_column = 'geometry'
          AND srid = 4326
          AND type = 'MULTIPOLYGON'
    ) THEN
        RAISE EXCEPTION 'missing geometry(MultiPolygon,4326) column external_airspaces.geometry';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'external_airports:external_airports_source_external_id_uq',
        'external_airports:external_airports_icao_chk',
        'external_airports:external_airports_iata_chk',
        'external_airports:external_airports_coord_pair_chk',
        'external_airports:external_airports_confidence_chk',
        'external_runways:external_runways_source_external_id_uq',
        'external_runways:external_runways_length_chk',
        'external_runways:external_runways_width_chk',
        'external_navaids:external_navaids_source_external_id_uq',
        'external_navaids:external_navaids_frequency_chk',
        'external_navaids:external_navaids_coord_pair_chk',
        'external_airport_frequencies:external_airport_frequencies_source_external_id_uq',
        'external_airport_frequencies:external_airport_frequencies_hz_chk',
        'external_airspaces:external_airspaces_source_external_id_uq',
        'external_airspaces:external_airspaces_confidence_chk'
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
              AND contype IN ('c', 'u')
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'external_airports_location_gist:external_airports:gist:location',
        'external_airports_source_idx:external_airports:btree:source',
        'external_airports_icao_idx:external_airports:btree:icao',
        'external_airports_iata_idx:external_airports:btree:iata',
        'external_airports_name_lower_idx:external_airports:btree:lower(name)',
        'external_runways_source_idx:external_runways:btree:source',
        'external_runways_airport_idx:external_runways:btree:airport_external_id',
        'external_navaids_location_gist:external_navaids:gist:location',
        'external_navaids_source_idx:external_navaids:btree:source',
        'external_navaids_ident_idx:external_navaids:btree:ident',
        'external_navaids_frequency_idx:external_navaids:btree:frequency_hz',
        'external_airport_frequencies_source_idx:external_airport_frequencies:btree:source',
        'external_airport_frequencies_airport_idx:external_airport_frequencies:btree:airport_external_id',
        'external_airport_frequencies_hz_idx:external_airport_frequencies:btree:frequency_hz',
        'external_airspaces_geometry_gist:external_airspaces:gist:geometry',
        'external_airspaces_source_idx:external_airspaces:btree:source',
        'external_airspaces_type_idx:external_airspaces:btree:airspace_type',
        'external_airspaces_class_idx:external_airspaces:btree:airspace_class',
        'external_airspaces_name_lower_idx:external_airspaces:btree:lower(name)'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);

        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using % (first column %)',
                idx, tbl, method, first_col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'external_runways:external_runways_airport_fkey:external_airports:c',
        'external_airport_frequencies:external_airport_frequencies_airport_fkey:external_airports:c'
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
              AND contype = 'f'
              AND confrelid = to_regclass(format('public.%I', split_part(spec, ':', 3)))
              AND confdeltype = split_part(spec, ':', 4)
              AND conkey = ARRAY[
                  (SELECT attnum FROM pg_attribute
                   WHERE attrelid = to_regclass(format('public.%I', tbl))
                     AND attname = 'source'),
                  (SELECT attnum FROM pg_attribute
                   WHERE attrelid = to_regclass(format('public.%I', tbl))
                     AND attname = 'airport_external_id')
              ]
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be a composite FK to % with delete action %',
                tbl, con, split_part(spec, ':', 3), split_part(spec, ':', 4);
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'external_airports_set_updated_at',
        'external_runways_set_updated_at',
        'external_navaids_set_updated_at',
        'external_airport_frequencies_set_updated_at',
        'external_airspaces_set_updated_at'
    ];
BEGIN
    FOREACH tbl IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger t
            WHERE t.tgname = tbl
              AND t.tgrelid IN (
                  'public.external_airports'::regclass,
                  'public.external_runways'::regclass,
                  'public.external_navaids'::regclass,
                  'public.external_airport_frequencies'::regclass,
                  'public.external_airspaces'::regclass
              )
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1
              AND (t.tgtype & 2) = 2
              AND (t.tgtype & 16) = 16
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger %', tbl;
        END IF;
    END LOOP;
END
$$;

-- 0028: satellite catalog, SatNOGS transponders, and source seeds.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['satellites', 'satellite_transponders'];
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
        'satellites:id,norad_cat_id,norad_follow_id,satnogs_sat_id,name,alt_names,status,categories,launched,decayed,operator,countries,website,tle_line1,tle_line2,tle_epoch,tle_source,tle_license,tle_attribution,tle_fetched_at,omm,metadata_source,metadata_license,metadata_attribution,raw,fetched_at,created_at,updated_at',
        'satellite_transponders:id,satellite_id,source,source_uuid,description,transmitter_type,mode,mode_id,uplink_mode,uplink_low_hz,uplink_high_hz,downlink_low_hz,downlink_high_hz,uplink_drift_ppb,downlink_drift_ppb,uplink_drifted_hz,downlink_drifted_hz,baud,invert,status,service,iaru_coordination,iaru_coordination_url,frequency_violation,unconfirmed,citation,license,attribution,source_updated_at,fetched_at,last_seen_at,withdrawn_at,raw,created_at,updated_at,downlink_range,uplink_range'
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
        'satellites:norad_cat_id,name,status,categories,raw,fetched_at,created_at,updated_at',
        'satellite_transponders:satellite_id,source,source_uuid,description,transmitter_type,invert,status,license,attribution,fetched_at,last_seen_at,raw,created_at,updated_at'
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
                  AND is_nullable = 'NO'
            ) THEN
                RAISE EXCEPTION 'column %.% must be NOT NULL', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'satellite_transponders:downlink_range:int8range',
        'satellite_transponders:uplink_range:int8range'
    ];
    tbl text;
    col text;
    expected_type text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_attribute a
            JOIN pg_class c ON c.oid = a.attrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'public'
              AND c.relname = tbl
              AND a.attname = col
              AND a.attgenerated = 's'
              AND format_type(a.atttypid, a.atttypmod) = expected_type
        ) THEN
            RAISE EXCEPTION 'column %.% must be a stored generated %', tbl, col, expected_type;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'satellites:satellites_norad_cat_id_chk',
        'satellites:satellites_status_chk',
        'satellites:satellites_tle_pair_chk',
        'satellites:satellites_tle_epoch_chk',
        'satellites:satellites_tle_length_chk',
        'satellites:satellites_norad_cat_id_uq',
        'satellite_transponders:satellite_transponders_source_uuid_uq',
        'satellite_transponders:satellite_transponders_source_uuid_chk',
        'satellite_transponders:satellite_transponders_type_chk',
        'satellite_transponders:satellite_transponders_status_chk',
        'satellite_transponders:satellite_transponders_uplink_chk',
        'satellite_transponders:satellite_transponders_downlink_chk',
        'satellite_transponders:satellite_transponders_uplink_order_chk',
        'satellite_transponders:satellite_transponders_downlink_order_chk',
        'satellite_transponders:satellite_transponders_mode_id_chk',
        'satellite_transponders:satellite_transponders_baud_chk',
        'satellite_transponders:satellite_transponders_withdrawn_chk'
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
              AND contype IN ('c', 'u')
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'satellite_transponders_satellite_id_fkey'
          AND conrelid = 'public.satellite_transponders'::regclass
          AND contype = 'f'
          AND confrelid = 'public.satellites'::regclass
          AND confdeltype = 'c'
    ) THEN
        RAISE EXCEPTION 'satellite_transponders.satellite_id must cascade from satellites';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'satellites_norad_cat_id_uq:satellites:btree:norad_cat_id',
        'satellites_satnogs_sat_id_uq:satellites:btree:satnogs_sat_id',
        'satellites_norad_follow_idx:satellites:btree:norad_follow_id',
        'satellites_name_trgm:satellites:gin:name',
        'satellites_alt_names_trgm:satellites:gin:alt_names',
        'satellites_categories_gin:satellites:gin:categories',
        'satellites_status_idx:satellites:btree:status',
        'satellites_tle_epoch_idx:satellites:btree:tle_epoch',
        'satellite_transponders_source_uuid_uq:satellite_transponders:btree:source',
        'satellite_transponders_satellite_idx:satellite_transponders:btree:satellite_id',
        'satellite_transponders_active_satellite_idx:satellite_transponders:btree:satellite_id',
        'satellite_transponders_downlink_gist:satellite_transponders:gist:downlink_range',
        'satellite_transponders_uplink_gist:satellite_transponders:gist:uplink_range',
        'satellite_transponders_mode_idx:satellite_transponders:btree:lower(mode)',
        'satellite_transponders_status_idx:satellite_transponders:btree:status'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);

        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using % (first column %)',
                idx, tbl, method, first_col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'satellites:satellites_set_updated_at',
        'satellite_transponders:satellite_transponders_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1
              AND (t.tgtype & 2) = 2
              AND (t.tgtype & 16) = 16
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    satellite_source record;
    satellite_worker record;
BEGIN
    SELECT enabled, license_status, refresh_interval_secs, daily_budget,
           stale_after_secs, confidence
      INTO satellite_source
      FROM source_catalog WHERE key = 'CELESTRAK';
    IF NOT FOUND
       OR NOT satellite_source.enabled
       OR satellite_source.license_status <> 'approved'
       OR satellite_source.refresh_interval_secs <> 21600
       OR satellite_source.daily_budget <> 4
       OR satellite_source.stale_after_secs <> 43200
       OR satellite_source.confidence <> 'HIGH' THEN
        RAISE EXCEPTION 'CELESTRAK source seed is incomplete';
    END IF;

    SELECT enabled, license_status, refresh_interval_secs, daily_budget,
           stale_after_secs, confidence
      INTO satellite_source
      FROM source_catalog WHERE key = 'SATNOGS';
    IF NOT FOUND
       OR NOT satellite_source.enabled
       OR satellite_source.license_status <> 'approved'
       OR satellite_source.refresh_interval_secs <> 86400
       OR satellite_source.daily_budget <> 4
       OR satellite_source.stale_after_secs <> 129600
       OR satellite_source.confidence <> 'MEDIUM' THEN
        RAISE EXCEPTION 'SATNOGS source seed is incomplete';
    END IF;

    SELECT data_category, fetch_mode, schedule, enabled, needs_network
      INTO satellite_worker
      FROM worker_catalog WHERE worker = 'celestrak-worker';
    IF NOT FOUND
       OR satellite_worker.data_category <> 'SATELLITES'
       OR satellite_worker.fetch_mode <> 'HTTP_CSV'
       OR satellite_worker.schedule <> '21600s'
       OR NOT satellite_worker.enabled
       OR NOT satellite_worker.needs_network THEN
        RAISE EXCEPTION 'celestrak-worker seed is incomplete';
    END IF;

    SELECT data_category, fetch_mode, schedule, enabled, needs_network
      INTO satellite_worker
      FROM worker_catalog WHERE worker = 'satnogs-worker';
    IF NOT FOUND
       OR satellite_worker.data_category <> 'SATELLITES'
       OR satellite_worker.fetch_mode <> 'HTTP_JSON'
       OR satellite_worker.schedule <> '86400s'
       OR NOT satellite_worker.enabled
       OR NOT satellite_worker.needs_network THEN
        RAISE EXCEPTION 'satnogs-worker seed is incomplete';
    END IF;
END
$$;

-- 0029: APRS current state and the WebSDR/KiwiSDR source policy.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['live_aprs'];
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
        'live_aprs:id,source,callsign,base_callsign,ssid,packet_type,lat,lon,location,altitude_m,speed_kmh,course_deg,symbol_table,symbol_code,comment,weather,telemetry,observed_at,last_seen_at,first_seen_at,packet_count,raw,license,attribution,confidence,created_at,updated_at'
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
        'live_aprs:id,source,callsign,base_callsign,packet_type,last_seen_at,first_seen_at,packet_count,raw,license,attribution,confidence,created_at,updated_at'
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
                  AND is_nullable = 'NO'
            ) THEN
                RAISE EXCEPTION 'column %.% must be NOT NULL', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;

DO $$
DECLARE
    con text;
    expected text[] := ARRAY[
        'live_aprs_source_callsign_uq',
        'live_aprs_source_chk',
        'live_aprs_packet_type_chk',
        'live_aprs_ssid_chk',
        'live_aprs_lat_chk',
        'live_aprs_lon_chk',
        'live_aprs_location_chk',
        'live_aprs_alt_chk',
        'live_aprs_speed_chk',
        'live_aprs_course_chk',
        'live_aprs_packet_count_chk',
        'live_aprs_confidence_chk'
    ];
BEGIN
    FOREACH con IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass('public.live_aprs')
        ) THEN
            RAISE EXCEPTION 'missing constraint live_aprs.%', con;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    idx text;
    expected text[] := ARRAY[
        'live_aprs_location_gist:gist',
        'live_aprs_last_seen_idx:btree',
        'live_aprs_callsign_idx:btree',
        'live_aprs_packet_type_idx:btree',
        'live_aprs_base_callsign_idx:btree'
    ];
    spec text;
    tbl text;
    method text;
BEGIN
    FOREACH spec IN ARRAY expected LOOP
        idx := split_part(spec, ':', 1);
        method := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = 'live_aprs'
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
        ) THEN
            RAISE EXCEPTION 'missing index % on live_aprs using %', idx, method;
        END IF;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgname = 'live_aprs_set_updated_at'
          AND t.tgrelid = to_regclass('public.live_aprs')
          AND NOT t.tgisinternal
          AND t.tgfoid = 'public.set_updated_at()'::regprocedure
    ) THEN
        RAISE EXCEPTION 'missing BEFORE UPDATE trigger live_aprs_set_updated_at';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'web_sdr_receivers:external_id,sdr_type,users_max,bands_hz,grid_locator,source_url,license,attribution,confidence,ext_api,is_flagged,last_imported_at,health_fail_count,last_error',
        'web_sdr_checks:users_max,sdr_type'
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
    con text;
    expected text[] := ARRAY[
        'web_sdr_receivers_sdr_type_chk',
        'web_sdr_receivers_users_max_chk',
        'web_sdr_receivers_ext_api_chk',
        'web_sdr_receivers_confidence_chk',
        'web_sdr_receivers_health_fail_chk'
    ];
BEGIN
    FOREACH con IN ARRAY expected LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass('public.web_sdr_receivers')
              AND contype = 'c'
        ) THEN
            RAISE EXCEPTION 'missing CHECK constraint web_sdr_receivers.%', con;
        END IF;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'web_sdr_receivers_source_external_uq'
          AND tc.relname = 'web_sdr_receivers'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisunique
          AND i.indpred IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'missing partial unique index web_sdr_receivers_source_external_uq';
    END IF;
END
$$;

DO $$
DECLARE
    aprs_source record;
    aprs_worker record;
BEGIN
    SELECT enabled, license_status, category, auth_mode, key_free,
           refresh_interval_secs, stale_after_secs, confidence
      INTO aprs_source
      FROM source_catalog WHERE key = 'APRS_IS';
    IF NOT FOUND
       OR aprs_source.enabled
       OR aprs_source.license_status <> 'pending'
       OR aprs_source.category <> 'LIVE_RF'
       OR aprs_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT aprs_source.key_free
       OR aprs_source.refresh_interval_secs <> 60
       OR aprs_source.stale_after_secs <> 180
       OR aprs_source.confidence <> 'MEDIUM' THEN
        RAISE EXCEPTION 'APRS_IS source seed is incomplete';
    END IF;

    SELECT data_category, category, worker_kind, fetch_mode, health_mode,
           schedule, enabled, needs_network
      INTO aprs_worker
      FROM worker_catalog WHERE worker = 'aprs';
    IF NOT FOUND
       OR aprs_worker.data_category <> 'LIVE_NODES'
       OR aprs_worker.category <> 'LIVE_RF'
       OR aprs_worker.worker_kind <> 'LIVE_STREAM'
       OR aprs_worker.fetch_mode <> 'TCP'
       OR aprs_worker.health_mode <> 'stream'
       OR aprs_worker.schedule <> '60s'
       OR aprs_worker.enabled
       OR NOT aprs_worker.needs_network THEN
        RAISE EXCEPTION 'aprs worker seed is incomplete';
    END IF;
END
$$;

-- 0030: Meshtastic/MeshCore live mesh nodes, history, opt-outs, worker state.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'live_mesh_nodes', 'mesh_node_positions', 'mesh_node_optouts',
        'mesh_source_state'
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
        'live_mesh_nodes:id,source,node_id,node_id_native,long_name,short_name,role,hardware,firmware,region,modem_preset,radio_params,location,altitude_m,precision_m,battery_level,voltage,snr,rssi,hops,last_seen_at,last_position_at,source_updated_at,first_seen_at,raw,license,attribution,confidence,row_hash,created_at,updated_at',
        'mesh_node_positions:id,source,node_id,observed_at,location,altitude_m,precision_m,snr,rssi,hops,raw,created_at',
        'mesh_node_optouts:id,source,node_id,reason,requested_by_hash,requested_at,status,revoked_at,revoked_by,evidence_url,notes,created_by,created_at',
        'mesh_source_state:source,etag,last_modified,body_sha256,last_poll_at,last_success_at,last_item_count,last_error,updated_at'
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
        'live_mesh_nodes:id,source,node_id,last_seen_at,first_seen_at,raw,license,attribution,confidence,row_hash,created_at,updated_at',
        'mesh_node_positions:id,source,node_id,observed_at,location,raw,created_at',
        'mesh_node_optouts:id,source,node_id,requested_at,status,created_at',
        'mesh_source_state:source,updated_at'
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
                  AND is_nullable = 'NO'
            ) THEN
                RAISE EXCEPTION 'column %.% must be NOT NULL', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'live_mesh_nodes:live_mesh_nodes_source_node_uq',
        'live_mesh_nodes:live_mesh_nodes_source_chk',
        'live_mesh_nodes:live_mesh_nodes_node_id_chk',
        'live_mesh_nodes:live_mesh_nodes_lat_chk',
        'live_mesh_nodes:live_mesh_nodes_lon_chk',
        'live_mesh_nodes:live_mesh_nodes_altitude_chk',
        'live_mesh_nodes:live_mesh_nodes_precision_chk',
        'live_mesh_nodes:live_mesh_nodes_battery_chk',
        'live_mesh_nodes:live_mesh_nodes_voltage_chk',
        'live_mesh_nodes:live_mesh_nodes_confidence_chk',
        'live_mesh_nodes:live_mesh_nodes_hops_chk',
        'mesh_node_positions:mesh_node_positions_source_chk',
        'mesh_node_positions:mesh_node_positions_uq',
        'mesh_node_optouts:mesh_node_optouts_source_node_uq',
        'mesh_node_optouts:mesh_node_optouts_source_chk',
        'mesh_node_optouts:mesh_node_optouts_status_chk',
        'mesh_node_optouts:mesh_node_optouts_revoked_chk',
        'mesh_source_state:mesh_source_state_source_chk'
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
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'live_mesh_nodes'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column live_mesh_nodes.location';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'mesh_node_positions'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column mesh_node_positions.location';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'live_mesh_nodes_location_gist:live_mesh_nodes:gist',
        'live_mesh_nodes_source_last_seen_idx:live_mesh_nodes:btree',
        'live_mesh_nodes_last_seen_idx:live_mesh_nodes:btree',
        'live_mesh_nodes_role_idx:live_mesh_nodes:btree',
        'live_mesh_nodes_long_name_trgm_idx:live_mesh_nodes:gin',
        'live_mesh_nodes_short_name_trgm_idx:live_mesh_nodes:gin',
        'mesh_node_positions_node_date_idx:mesh_node_positions:btree',
        'mesh_node_positions_location_gist:mesh_node_positions:gist',
        'mesh_node_positions_observed_idx:mesh_node_positions:btree',
        'mesh_node_optouts_active_idx:mesh_node_optouts:btree'
    ];
    idx text;
    tbl text;
    method text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using %', idx, tbl, method;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'live_mesh_nodes:live_mesh_nodes_set_updated_at',
        'mesh_source_state:mesh_source_state_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    mesh_source record;
    mesh_worker record;
BEGIN
    SELECT enabled, license_status, category, auth_mode, key_free,
           refresh_interval_secs, daily_budget, stale_after_secs, confidence
      INTO mesh_source
      FROM source_catalog WHERE key = 'MESHTASTIC';
    IF NOT FOUND
       OR NOT mesh_source.enabled
       OR mesh_source.license_status <> 'pending'
       OR mesh_source.category <> 'MESH_LORA'
       OR mesh_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT mesh_source.key_free
       OR mesh_source.refresh_interval_secs <> 120
       OR mesh_source.daily_budget <> 720
       OR mesh_source.stale_after_secs <> 28800
       OR mesh_source.confidence <> 'MEDIUM' THEN
        RAISE EXCEPTION 'MESHTASTIC source seed is incomplete';
    END IF;

    SELECT enabled, license_status, category, auth_mode, key_free,
           refresh_interval_secs, daily_budget, stale_after_secs, confidence
      INTO mesh_source
      FROM source_catalog WHERE key = 'MESHCORE';
    IF NOT FOUND
       OR mesh_source.enabled
       OR mesh_source.license_status <> 'pending'
       OR mesh_source.category <> 'MESH_LORA'
       OR mesh_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT mesh_source.key_free
       OR mesh_source.refresh_interval_secs <> 900
       OR mesh_source.daily_budget <> 96
       OR mesh_source.stale_after_secs <> 2592000
       OR mesh_source.confidence <> 'LOW' THEN
        RAISE EXCEPTION 'MESHCORE source seed is incomplete';
    END IF;

    SELECT category, data_category, worker_kind, fetch_mode, health_mode,
           schedule, enabled, needs_network
      INTO mesh_worker
      FROM worker_catalog WHERE worker = 'meshtastic';
    IF NOT FOUND
       OR mesh_worker.category <> 'MESH_LORA'
       OR mesh_worker.data_category <> 'LIVE_NODES'
       OR mesh_worker.worker_kind <> 'LIVE_POLL'
       OR mesh_worker.fetch_mode <> 'HTTP_JSON'
       OR mesh_worker.health_mode <> 'interval'
       OR mesh_worker.schedule <> '120s'
       OR NOT mesh_worker.enabled
       OR NOT mesh_worker.needs_network THEN
        RAISE EXCEPTION 'meshtastic worker seed is incomplete';
    END IF;

    SELECT category, data_category, worker_kind, fetch_mode, health_mode,
           schedule, enabled, needs_network
      INTO mesh_worker
      FROM worker_catalog WHERE worker = 'meshcore';
    IF NOT FOUND
       OR mesh_worker.category <> 'MESH_LORA'
       OR mesh_worker.data_category <> 'LIVE_NODES'
       OR mesh_worker.worker_kind <> 'LIVE_POLL'
       OR mesh_worker.fetch_mode <> 'HTTP_JSON'
       OR mesh_worker.health_mode <> 'interval'
       OR mesh_worker.schedule <> '900s'
       OR mesh_worker.enabled
       OR NOT mesh_worker.needs_network THEN
        RAISE EXCEPTION 'meshcore worker seed is incomplete';
    END IF;
END
$$;

-- 0031: Packet Broker Mapper LoRaWAN gateways.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['lorawan_gateways'];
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
        'lorawan_gateways:id,external_id,net_id,tenant_id,gateway_id,eui,cluster_id,latitude,longitude,geom,altitude_m,altitude_known,accuracy_m,online,antenna_placement,antenna_count,fine_timestamps,frequency_plan,frequency_plan_source,source_updated_at,first_seen_at,last_synced_at,hidden_at,retired_at,missing_count,raw,raw_hash,attribution'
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
        'lorawan_gateways:id,external_id,net_id,tenant_id,gateway_id,latitude,longitude,geom,frequency_plan_source,source_updated_at,first_seen_at,last_synced_at,missing_count,raw,raw_hash,attribution'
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
                  AND is_nullable = 'NO'
            ) THEN
                RAISE EXCEPTION 'column %.% must be NOT NULL', tbl, col;
            END IF;
        END LOOP;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'lorawan_gateways'
          AND column_name = 'net_id'
          AND data_type = 'character'
          AND character_maximum_length = 6
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways.net_id must be char(6)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'lorawan_gateways'
          AND column_name = 'eui'
          AND data_type = 'character'
          AND character_maximum_length = 16
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways.eui must be a nullable char(16)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'lorawan_gateways'
          AND column_name = 'frequency_plan_source'
          AND is_nullable = 'NO'
          AND column_default = '''unknown''::text'
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways.frequency_plan_source must default to ''unknown''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'lorawan_gateways'
          AND column_name = 'missing_count'
          AND is_nullable = 'NO'
          AND column_default = '0'
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways.missing_count must default to 0';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_attribute a
        JOIN pg_attrdef d
          ON d.adrelid = a.attrelid AND d.adnum = a.attnum
        WHERE a.attrelid = to_regclass('public.lorawan_gateways')
          AND a.attname = 'altitude_known'
          AND a.attgenerated = 's'
          AND format_type(a.atttypid, a.atttypmod) = 'boolean'
          AND regexp_replace(
                  pg_get_expr(d.adbin, d.adrelid), '\s+', ' ', 'g'
              ) LIKE '%altitude_m IS NOT NULL%'
          AND regexp_replace(
                  pg_get_expr(d.adbin, d.adrelid), '\s+', ' ', 'g'
              ) LIKE '%altitude_m <>%'
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways.altitude_known must be a stored generated boolean derived from altitude_m';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'lorawan_gateways'
          AND f_geography_column = 'geom'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column lorawan_gateways.geom';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'lorawan_gateways:lorawan_gateways_external_id_uq',
        'lorawan_gateways:lorawan_gateways_identity_uq',
        'lorawan_gateways:lorawan_gateways_external_id_chk',
        'lorawan_gateways:lorawan_gateways_net_id_chk',
        'lorawan_gateways:lorawan_gateways_eui_chk',
        'lorawan_gateways:lorawan_gateways_lat_chk',
        'lorawan_gateways:lorawan_gateways_lon_chk',
        'lorawan_gateways:lorawan_gateways_antenna_count_chk'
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
              AND contype IN ('c', 'u')
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'lorawan_gateways_external_id_uq'
          AND conrelid = to_regclass('public.lorawan_gateways')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (external_id)'
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways_external_id_uq must be UNIQUE (external_id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'lorawan_gateways_identity_uq'
          AND conrelid = to_regclass('public.lorawan_gateways')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (net_id, tenant_id, gateway_id)'
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways_identity_uq must be UNIQUE (net_id, tenant_id, gateway_id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'lorawan_gateways_external_id_chk'
          AND conrelid = to_regclass('public.lorawan_gateways')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) =
              'CHECK ((external_id ~~ ''pb:%''::text))'
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways_external_id_chk must require the pb: prefix';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'lorawan_gateways_eui_idx:btree:eui',
        'lorawan_gateways_tenant_id_idx:btree:tenant_id',
        'lorawan_gateways_online_idx:btree:online',
        'lorawan_gateways_source_updated_idx:btree:source_updated_at',
        'lorawan_gateways_hidden_at_idx:btree:hidden_at',
        'lorawan_gateways_retired_at_idx:btree:retired_at',
        'lorawan_gateways_geom_gist:gist:geom'
    ];
    idx text;
    method text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        method := split_part(spec, ':', 2);
        first_col := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = 'lorawan_gateways'
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'missing index % on public.lorawan_gateways using % (first column %)',
                idx, method, first_col;
        END IF;
    END LOOP;

    -- EUI is deliberately not unique: several physical gateways can share one
    -- EUI, and the row key is (net_id, tenant_id, gateway_id).
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'lorawan_gateways_eui_idx'
          AND tc.relname = 'lorawan_gateways'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND NOT i.indisunique
    ) THEN
        RAISE EXCEPTION 'lorawan_gateways_eui_idx must be a non-unique index on (eui)';
    END IF;
END
$$;

DO $$
DECLARE
    lorawan_source record;
    lorawan_worker record;
BEGIN
    SELECT name, category, license, attribution, enabled, auth_mode, key_free,
           terms_url, license_status, data_freshness, refresh_interval_secs,
           daily_budget, stale_after_secs, confidence
      INTO lorawan_source
      FROM source_catalog WHERE key = 'LORAWAN';
    IF NOT FOUND
       OR lorawan_source.name <> 'Packet Broker Mapper (LoRaWAN gateways)'
       OR lorawan_source.category <> 'MESH_LORA'
       OR lorawan_source.license IS DISTINCT FROM
           'No explicit data-reuse licence; OpenAPI metadata Apache-2.0 only'
       OR lorawan_source.attribution IS DISTINCT FROM
           'Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.'
       OR lorawan_source.enabled
       OR lorawan_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT lorawan_source.key_free
       OR lorawan_source.terms_url IS DISTINCT FROM
           'https://www.thethingsindustries.com/docs/concepts/packet-broker/api/'
       OR lorawan_source.license_status <> 'pending'
       OR lorawan_source.data_freshness <> 'LIVE'
       OR lorawan_source.refresh_interval_secs IS DISTINCT FROM 10800
       OR lorawan_source.daily_budget IS DISTINCT FROM 60
       OR lorawan_source.stale_after_secs IS DISTINCT FROM 86400
       OR lorawan_source.confidence <> 'MEDIUM' THEN
        RAISE EXCEPTION 'LORAWAN source seed is incomplete';
    END IF;

    SELECT source_key, category, data_category, worker_kind, fetch_mode,
           deployment_kind, health_mode, endpoint, schedule, priority, enabled,
           needs_network, needs_secrets, retention_days
      INTO lorawan_worker
      FROM worker_catalog WHERE worker = 'lorawan-gateways';
    IF NOT FOUND
       OR lorawan_worker.source_key IS DISTINCT FROM 'LORAWAN'
       OR lorawan_worker.category <> 'MESH_LORA'
       OR lorawan_worker.data_category <> 'LIVE_NODES'
       OR lorawan_worker.worker_kind <> 'LIVE_POLL'
       OR lorawan_worker.fetch_mode <> 'HTTP_JSON'
       OR lorawan_worker.deployment_kind <> 'service'
       OR lorawan_worker.health_mode <> 'interval'
       OR lorawan_worker.endpoint IS DISTINCT FROM
           'https://mapper.packetbroker.net/api/v2/gateways'
       OR lorawan_worker.schedule IS DISTINCT FROM '10800s'
       OR lorawan_worker.priority <> 80
       OR lorawan_worker.enabled
       OR NOT lorawan_worker.needs_network
       OR lorawan_worker.needs_secrets
       OR lorawan_worker.retention_days IS DISTINCT FROM 30 THEN
        RAISE EXCEPTION 'lorawan-gateways worker seed is incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM source_freshness
        WHERE source_key = 'LORAWAN'
          AND data_freshness = 'LIVE'
    ) THEN
        RAISE EXCEPTION 'missing LORAWAN source_freshness seed';
    END IF;
END
$$;

-- 0032: NOAA SWPC space-weather observations, snapshots, grids, and feed state.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'space_weather_observations', 'space_weather_scales',
        'space_weather_alerts', 'space_weather_grids',
        'space_weather_feed_state'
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
        'space_weather_observations:id,source_key,product,component,valid_at,value,unit,quality,issued_at,fetched_at,raw',
        'space_weather_scales:id,source_key,valid_on,issued_at,lead_day,r_scale,r_text,r_minor_prob,r_major_prob,s_scale,s_text,s_prob,g_scale,g_text,fetched_at',
        'space_weather_alerts:id,source_key,product_id,issue_datetime,message_code,serial_number,message,fetched_at',
        'space_weather_grids:id,source_key,product,valid_at,issued_at,lat_min,lat_max,lon_min,lon_max,lat_step,lon_step,rows,cols,grid_order,values,unit,quality,bbox_max,bbox_mean,fetched_at,raw_sha256',
        'space_weather_feed_state:source_key,product,last_success_at,last_attempt_at,last_valid_at,last_error,expected_interval_secs,stale_after_secs'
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
        'space_weather_observations:source_key,product,component,valid_at,unit,quality,fetched_at,raw',
        'space_weather_scales:source_key,valid_on,lead_day,fetched_at',
        'space_weather_alerts:source_key,product_id,issue_datetime,message,fetched_at',
        'space_weather_grids:source_key,product,valid_at,lat_min,lat_max,lon_min,lon_max,lat_step,lon_step,rows,cols,grid_order,values,unit,quality,fetched_at',
        'space_weather_feed_state:source_key,product,expected_interval_secs,stale_after_secs'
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
                  AND is_nullable = 'NO'
            ) THEN
                RAISE EXCEPTION 'column %.% must be NOT NULL', tbl, col;
            END IF;
        END LOOP;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'space_weather_observations'
          AND column_name = 'component'
          AND is_nullable = 'NO'
          AND column_default = '''''::text'
    ) THEN
        RAISE EXCEPTION 'space_weather_observations.component must default to an empty string';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'space_weather_observations'
          AND column_name = 'quality'
          AND is_nullable = 'NO'
          AND column_default = '''observed''::text'
    ) THEN
        RAISE EXCEPTION 'space_weather_observations.quality must default to ''observed''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'space_weather_grids'
          AND column_name = 'values'
          AND data_type = 'ARRAY'
          AND udt_name = '_float4'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'space_weather_grids.values must be a NOT NULL real[]';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'space_weather_grids'
          AND column_name = 'raw_sha256'
          AND data_type = 'character'
          AND character_maximum_length = 64
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'space_weather_grids.raw_sha256 must be a nullable char(64)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'space_weather_feed_state'
          AND column_name = 'expected_interval_secs'
          AND data_type = 'integer'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'space_weather_feed_state.expected_interval_secs must be integer NOT NULL';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'space_weather_observations:space_weather_observations_identity_uq',
        'space_weather_observations:space_weather_observations_product_chk',
        'space_weather_observations:space_weather_observations_unit_chk',
        'space_weather_observations:space_weather_observations_quality_chk',
        'space_weather_scales:space_weather_scales_identity_uq',
        'space_weather_scales:space_weather_scales_lead_day_chk',
        'space_weather_scales:space_weather_scales_r_scale_chk',
        'space_weather_scales:space_weather_scales_s_scale_chk',
        'space_weather_scales:space_weather_scales_g_scale_chk',
        'space_weather_scales:space_weather_scales_r_minor_prob_chk',
        'space_weather_scales:space_weather_scales_r_major_prob_chk',
        'space_weather_scales:space_weather_scales_s_prob_chk',
        'space_weather_alerts:space_weather_alerts_identity_uq',
        'space_weather_alerts:space_weather_alerts_product_id_chk',
        'space_weather_alerts:space_weather_alerts_message_chk',
        'space_weather_grids:space_weather_grids_identity_uq',
        'space_weather_grids:space_weather_grids_lat_chk',
        'space_weather_grids:space_weather_grids_lon_chk',
        'space_weather_grids:space_weather_grids_step_chk',
        'space_weather_grids:space_weather_grids_shape_chk',
        'space_weather_grids:space_weather_grids_order_chk',
        'space_weather_grids:space_weather_grids_unit_chk',
        'space_weather_grids:space_weather_grids_quality_chk',
        'space_weather_grids:space_weather_grids_length_chk',
        'space_weather_grids:space_weather_grids_bbox_chk',
        'space_weather_grids:space_weather_grids_sha256_chk',
        'space_weather_feed_state:space_weather_feed_state_product_chk',
        'space_weather_feed_state:space_weather_feed_state_interval_chk',
        'space_weather_feed_state:space_weather_feed_state_stale_chk'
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
              AND contype IN ('c', 'u', 'p')
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'space_weather_observations_identity_uq'
          AND conrelid = to_regclass('public.space_weather_observations')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) =
              'UNIQUE (source_key, product, component, valid_at)'
    ) THEN
        RAISE EXCEPTION 'space_weather_observations_identity_uq must be UNIQUE (source_key, product, component, valid_at)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'space_weather_scales_identity_uq'
          AND conrelid = to_regclass('public.space_weather_scales')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (source_key, valid_on, lead_day)'
    ) THEN
        RAISE EXCEPTION 'space_weather_scales_identity_uq must be UNIQUE (source_key, valid_on, lead_day)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'space_weather_alerts_identity_uq'
          AND conrelid = to_regclass('public.space_weather_alerts')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) =
              'UNIQUE (source_key, product_id, issue_datetime)'
    ) THEN
        RAISE EXCEPTION 'space_weather_alerts_identity_uq must be UNIQUE (source_key, product_id, issue_datetime)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'space_weather_grids_identity_uq'
          AND conrelid = to_regclass('public.space_weather_grids')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (source_key, product, valid_at)'
    ) THEN
        RAISE EXCEPTION 'space_weather_grids_identity_uq must be UNIQUE (source_key, product, valid_at)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'space_weather_feed_state_pkey'
          AND conrelid = to_regclass('public.space_weather_feed_state')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (source_key, product)'
    ) THEN
        RAISE EXCEPTION 'space_weather_feed_state_pkey must be PRIMARY KEY (source_key, product)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'space_weather_grids_length_chk'
          AND conrelid = to_regclass('public.space_weather_grids')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%array_length("values", 1)%'
          AND pg_get_constraintdef(oid) LIKE '%rows * cols%'
    ) THEN
        RAISE EXCEPTION 'space_weather_grids_length_chk must compare array_length(values, 1) with rows * cols';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'space_weather_observations_product_valid_idx:space_weather_observations:btree:product:valid_at',
        'space_weather_observations_source_valid_idx:space_weather_observations:btree:source_key:valid_at',
        'space_weather_scales_valid_on_idx:space_weather_scales:btree:valid_on:',
        'space_weather_alerts_issue_idx:space_weather_alerts:btree:issue_datetime:',
        'space_weather_grids_product_valid_idx:space_weather_grids:btree:product:valid_at',
        'space_weather_grids_source_valid_idx:space_weather_grids:btree:source_key:valid_at'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
    second_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);
        second_col := split_part(spec, ':', 5);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
              AND (
                  second_col = ''
                  OR (
                      pg_get_indexdef(i.indexrelid, 2, true) = second_col
                      AND pg_get_indexdef(i.indexrelid) LIKE '%' || second_col || ' DESC%'
                  )
              )
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using % (first column %, second column %)',
                idx, tbl, method, first_col, second_col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    noaa_source record;
    noaa_worker record;
BEGIN
    SELECT name, category, license, attribution, enabled, auth_mode, key_free,
           terms_url, license_status, data_freshness, refresh_interval_secs,
           daily_budget, stale_after_secs, confidence
      INTO noaa_source
      FROM source_catalog WHERE key = 'NOAA_SWPC';
    IF NOT FOUND
       OR noaa_source.name <> 'NOAA Space Weather Prediction Center (SWPC)'
       OR noaa_source.category <> 'ENVIRONMENT'
       OR noaa_source.license IS DISTINCT FROM
           'Public domain (US NWS); no endorsement or implied affiliation'
       OR noaa_source.attribution IS DISTINCT FROM
           'Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.'
       OR NOT noaa_source.enabled
       OR noaa_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT noaa_source.key_free
       OR noaa_source.terms_url IS DISTINCT FROM
           'https://www.weather.gov/disclaimer'
       OR noaa_source.license_status <> 'approved'
       OR noaa_source.data_freshness <> 'LIVE'
       OR noaa_source.refresh_interval_secs IS DISTINCT FROM 300
       OR noaa_source.daily_budget IS DISTINCT FROM 350
       OR noaa_source.stale_after_secs IS DISTINCT FROM 1800
       OR noaa_source.confidence <> 'HIGH' THEN
        RAISE EXCEPTION 'NOAA_SWPC source seed is incomplete';
    END IF;

    SELECT source_key, category, data_category, worker_kind, fetch_mode,
           deployment_kind, health_mode, endpoint, schedule, priority, enabled,
           needs_network, needs_secrets, retention_days
      INTO noaa_worker
      FROM worker_catalog WHERE worker = 'noaa-swpc-worker';
    IF NOT FOUND
       OR noaa_worker.source_key IS DISTINCT FROM 'NOAA_SWPC'
       OR noaa_worker.category <> 'ENVIRONMENT'
       OR noaa_worker.data_category <> 'WEATHER'
       OR noaa_worker.worker_kind <> 'LIVE_POLL'
       OR noaa_worker.fetch_mode <> 'HTTP_JSON'
       OR noaa_worker.deployment_kind <> 'service'
       OR noaa_worker.health_mode <> 'interval'
       OR noaa_worker.endpoint IS DISTINCT FROM
           'https://services.swpc.noaa.gov/'
       OR noaa_worker.schedule IS DISTINCT FROM '300s'
       OR noaa_worker.priority <> 70
       OR NOT noaa_worker.enabled
       OR NOT noaa_worker.needs_network
       OR noaa_worker.needs_secrets
       OR noaa_worker.retention_days IS DISTINCT FROM 365 THEN
        RAISE EXCEPTION 'noaa-swpc-worker worker seed is incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM source_freshness
        WHERE source_key = 'NOAA_SWPC'
          AND data_freshness = 'LIVE'
    ) THEN
        RAISE EXCEPTION 'missing NOAA_SWPC source_freshness seed';
    END IF;
END
$$;

-- 0033: GIOŚ EKOINFONET station registry and current air-quality values.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['env_stations', 'env_current'];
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
        'env_stations:id,source_key,external_id,station_kind,name,city,voivodeship,location,location_precision,metadata,first_seen_at,last_seen_at,license,attribution,raw',
        'env_current:station_id,variable,value,unit,observed_at,fetched_at,quality,detail,raw'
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
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'env_stations'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column public.env_stations.location';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'env_stations:id:uuid:NO:NULL',
        'env_stations:source_key:text:NO:NULL',
        'env_stations:external_id:text:NO:NULL',
        'env_stations:station_kind:text:NO:NULL',
        'env_stations:name:text:NO:NULL',
        'env_stations:city:text:YES:NULL',
        'env_stations:voivodeship:text:YES:NULL',
        'env_stations:location:USER-DEFINED:YES:NULL',
        'env_stations:location_precision:text:NO:NULL',
        'env_stations:metadata:jsonb:NO:NULL',
        'env_stations:first_seen_at:timestamp with time zone:NO:NULL',
        'env_stations:last_seen_at:timestamp with time zone:NO:NULL',
        'env_stations:license:text:YES:NULL',
        'env_stations:attribution:text:YES:NULL',
        'env_stations:raw:jsonb:NO:NULL',
        'env_current:station_id:uuid:NO:NULL',
        'env_current:variable:text:NO:NULL',
        'env_current:value:double precision:YES:NULL',
        'env_current:unit:text:NO:NULL',
        'env_current:observed_at:timestamp with time zone:YES:NULL',
        'env_current:fetched_at:timestamp with time zone:NO:NULL',
        'env_current:quality:text:NO:NULL',
        'env_current:detail:jsonb:NO:NULL',
        'env_current:raw:jsonb:NO:NULL'
    ];
    tbl text;
    col text;
    typ text;
    nullable text;
    max_len text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        typ := split_part(spec, ':', 3);
        nullable := split_part(spec, ':', 4);
        max_len := split_part(spec, ':', 5);

        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = tbl
              AND column_name = col
              AND data_type = typ
              AND is_nullable = nullable
              AND (
                  max_len = 'NULL'
                  OR character_maximum_length = max_len::integer
              )
        ) THEN
            RAISE EXCEPTION '%.% must be % %', tbl, col, typ, nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_attribute
        WHERE attrelid = to_regclass('public.env_stations')
          AND attname = 'location'
          AND NOT attisdropped
          AND NOT attnotnull
    ) THEN
        RAISE EXCEPTION 'env_stations.location must be nullable (attnotnull = false)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'env_stations'
          AND column_name = 'id'
          AND column_default = 'gen_random_uuid()'
    ) THEN
        RAISE EXCEPTION 'env_stations.id must default to gen_random_uuid()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'env_stations'
          AND column_name = 'location_precision'
          AND column_default = '''UNKNOWN''::text'
    ) THEN
        RAISE EXCEPTION 'env_stations.location_precision must default to ''UNKNOWN''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'env_stations'
          AND column_name = 'metadata'
          AND column_default = '''{}''::jsonb'
    ) THEN
        RAISE EXCEPTION 'env_stations.metadata must default to an empty jsonb object';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'env_current'
          AND column_name = 'quality'
          AND column_default = '''OK''::text'
    ) THEN
        RAISE EXCEPTION 'env_current.quality must default to ''OK''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'env_current'
          AND column_name = 'detail'
          AND column_default = '''{}''::jsonb'
    ) THEN
        RAISE EXCEPTION 'env_current.detail must default to an empty jsonb object';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'env_stations:env_stations_source_external_id_uq',
        'env_stations:env_stations_external_id_chk',
        'env_stations:env_stations_kind_chk',
        'env_stations:env_stations_location_precision_chk',
        'env_stations:env_stations_location_match_chk',
        'env_stations:env_stations_seen_window_chk',
        'env_current:env_current_station_variable_uq',
        'env_current:env_current_variable_chk',
        'env_current:env_current_unit_chk',
        'env_current:env_current_quality_chk'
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
              AND contype IN ('c', 'u', 'p')
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_stations_source_external_id_uq'
          AND conrelid = to_regclass('public.env_stations')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (source_key, external_id)'
    ) THEN
        RAISE EXCEPTION 'env_stations_source_external_id_uq must be UNIQUE (source_key, external_id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_stations_pkey'
          AND conrelid = to_regclass('public.env_stations')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (id)'
    ) THEN
        RAISE EXCEPTION 'env_stations_pkey must be PRIMARY KEY (id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_stations_location_match_chk'
          AND conrelid = to_regclass('public.env_stations')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) = $chk$CHECK ((((location IS NULL) AND (location_precision = 'UNKNOWN'::text)) OR ((location IS NOT NULL) AND (location_precision = 'EXACT'::text))))$chk$
    ) THEN
        RAISE EXCEPTION 'env_stations_location_match_chk must pair a null location with UNKNOWN and a non-null location with EXACT';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_current_station_variable_uq'
          AND conrelid = to_regclass('public.env_current')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (station_id, variable)'
    ) THEN
        RAISE EXCEPTION 'env_current_station_variable_uq must be UNIQUE (station_id, variable)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_stations_source_key_fkey'
          AND conrelid = to_regclass('public.env_stations')
          AND contype = 'f'
          AND confrelid = to_regclass('public.source_catalog')
          AND pg_get_constraintdef(oid) ILIKE 'FOREIGN KEY (source_key) REFERENCES source_catalog(key)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key env_stations.source_key -> source_catalog.key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_current_station_id_fkey'
          AND conrelid = to_regclass('public.env_current')
          AND contype = 'f'
          AND confrelid = to_regclass('public.env_stations')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (station_id) REFERENCES env_stations(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key env_current.station_id -> env_stations.id with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_stations_kind_chk'
          AND conrelid = to_regclass('public.env_stations')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%AIR_QUALITY%'
    ) THEN
        RAISE EXCEPTION 'env_stations_kind_chk must allow AIR_QUALITY';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_stations_location_precision_chk'
          AND conrelid = to_regclass('public.env_stations')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%EXACT%'
          AND pg_get_constraintdef(oid) LIKE '%UNKNOWN%'
    ) THEN
        RAISE EXCEPTION 'env_stations_location_precision_chk must allow EXACT and UNKNOWN';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'env_current_quality_chk'
          AND conrelid = to_regclass('public.env_current')
          AND contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(oid), '''([A-Z_]+)''', 'g') AS m
          ) = ARRAY['MISSING', 'OK', 'SUSPECT']
    ) THEN
        RAISE EXCEPTION 'env_current_quality_chk must allow OK, SUSPECT, and MISSING only';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'env_stations_location_gist:env_stations:gist:location:',
        'env_stations_source_kind_idx:env_stations:btree:source_key:station_kind',
        'env_current_variable_observed_idx:env_current:btree:variable:observed_at'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
    second_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);
        second_col := split_part(spec, ':', 5);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
              AND (
                  second_col = ''
                  OR pg_get_indexdef(i.indexrelid, 2, true) = second_col
              )
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using % (first column %, second column %)',
                idx, tbl, method, first_col, second_col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    gios_source record;
    gios_worker record;
BEGIN
    SELECT name, category, license, attribution, enabled, auth_mode, key_free,
           terms_url, license_status, data_freshness, refresh_interval_secs,
           daily_budget, stale_after_secs, confidence
      INTO gios_source
      FROM source_catalog WHERE key = 'GIOS';
    IF NOT FOUND
       OR gios_source.name <> 'GIOŚ air quality (EKOINFONET)'
       OR gios_source.category <> 'ENVIRONMENT'
       OR gios_source.license IS DISTINCT FROM 'CC BY 4.0'
       OR gios_source.attribution IS DISTINCT FROM
           'Źródło danych: GIOŚ - EKOINFONET'
       OR NOT gios_source.enabled
       OR gios_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT gios_source.key_free
       OR gios_source.terms_url IS DISTINCT FROM
           'https://powietrze.gios.gov.pl/pjp/content/terms_of_service'
       OR gios_source.license_status <> 'approved'
       OR gios_source.data_freshness <> 'LIVE'
       OR gios_source.refresh_interval_secs IS DISTINCT FROM 3600
       OR gios_source.daily_budget IS DISTINCT FROM 24
       OR gios_source.stale_after_secs IS DISTINCT FROM 10800
       OR gios_source.confidence <> 'HIGH' THEN
        RAISE EXCEPTION 'GIOS source seed is incomplete';
    END IF;

    SELECT source_key, category, data_category, worker_kind, fetch_mode,
           deployment_kind, health_mode, endpoint, schedule, priority, enabled,
           needs_network, needs_secrets, retention_days
      INTO gios_worker
      FROM worker_catalog WHERE worker = 'gios-air-quality';
    IF NOT FOUND
       OR gios_worker.source_key IS DISTINCT FROM 'GIOS'
       OR gios_worker.category <> 'ENVIRONMENT'
       OR gios_worker.data_category <> 'WEATHER'
       OR gios_worker.worker_kind <> 'LIVE_POLL'
       OR gios_worker.fetch_mode <> 'HTTP_JSON'
       OR gios_worker.deployment_kind <> 'service'
       OR gios_worker.health_mode <> 'interval'
       OR gios_worker.endpoint IS DISTINCT FROM
           'https://api.gios.gov.pl/pjp-api/v1/rest/station/findAll?page=0&size=1000'
       OR gios_worker.schedule IS DISTINCT FROM '3600s'
       OR gios_worker.priority <> 60
       OR NOT gios_worker.enabled
       OR NOT gios_worker.needs_network
       OR gios_worker.needs_secrets
       OR gios_worker.retention_days IS DISTINCT FROM 30 THEN
        RAISE EXCEPTION 'gios-air-quality worker seed is incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM source_freshness
        WHERE source_key = 'GIOS'
          AND data_freshness = 'LIVE'
    ) THEN
        RAISE EXCEPTION 'missing GIOS source_freshness seed';
    END IF;
END
$$;

-- 0034: UKE DAB+ broadcast networks, multiplexes, sites, transmitters, and
-- append-only transmitter history.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'broadcast_networks', 'broadcast_multiplexes', 'broadcast_sites',
        'broadcast_transmitters', 'broadcast_transmitter_history'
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
        'broadcast_networks:id,source_key,network_key,label,standard,operator,scope,is_experimental,first_seen,last_seen,raw',
        'broadcast_multiplexes:id,network_id,source_key,mux_key,block_or_channel,frequency_hz,bandwidth_hz,region_label,official_ensemble_id,official_network_id,official_transport_stream_id,valid_from,valid_to,status,first_seen,last_seen,raw',
        'broadcast_sites:id,source_key,external_id,name,location,voivodeship,city,address,site_type,height_amsl_m,first_seen,last_seen,raw',
        'broadcast_transmitters:id,multiplex_id,site_id,source_key,decision_number,decision_date,permit_status,is_experimental,is_current,erp_watts,erp_dbw,antenna_height_agl_m,site_height_amsl_m,polarization,antenna_type,antenna_configuration,radiation_pattern,system,valid_from,valid_to,row_hash,first_seen,last_seen,raw',
        'broadcast_transmitter_history:id,transmitter_id,observed_at,decision_number,decision_date,valid_from,valid_to,permit_status,erp_watts,antenna_height_agl_m,polarization,radiation_pattern,row_hash,raw'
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
        'broadcast_networks:id:bigint:NO:NULL',
        'broadcast_networks:source_key:text:NO:NULL',
        'broadcast_networks:network_key:text:NO:NULL',
        'broadcast_networks:label:text:NO:NULL',
        'broadcast_networks:standard:text:NO:NULL',
        'broadcast_networks:operator:text:YES:NULL',
        'broadcast_networks:scope:text:NO:NULL',
        'broadcast_networks:is_experimental:boolean:NO:NULL',
        'broadcast_networks:first_seen:timestamp with time zone:NO:NULL',
        'broadcast_networks:last_seen:timestamp with time zone:NO:NULL',
        'broadcast_networks:raw:jsonb:NO:NULL',
        'broadcast_multiplexes:id:bigint:NO:NULL',
        'broadcast_multiplexes:network_id:bigint:NO:NULL',
        'broadcast_multiplexes:source_key:text:NO:NULL',
        'broadcast_multiplexes:mux_key:text:NO:NULL',
        'broadcast_multiplexes:block_or_channel:text:NO:NULL',
        'broadcast_multiplexes:frequency_hz:bigint:NO:NULL',
        'broadcast_multiplexes:bandwidth_hz:integer:NO:NULL',
        'broadcast_multiplexes:region_label:text:YES:NULL',
        'broadcast_multiplexes:official_ensemble_id:integer:YES:NULL',
        'broadcast_multiplexes:official_network_id:integer:YES:NULL',
        'broadcast_multiplexes:official_transport_stream_id:integer:YES:NULL',
        'broadcast_multiplexes:valid_from:date:YES:NULL',
        'broadcast_multiplexes:valid_to:date:YES:NULL',
        'broadcast_multiplexes:status:text:NO:NULL',
        'broadcast_multiplexes:first_seen:timestamp with time zone:NO:NULL',
        'broadcast_multiplexes:last_seen:timestamp with time zone:NO:NULL',
        'broadcast_multiplexes:raw:jsonb:NO:NULL',
        'broadcast_sites:id:bigint:NO:NULL',
        'broadcast_sites:source_key:text:NO:NULL',
        'broadcast_sites:external_id:text:NO:NULL',
        'broadcast_sites:name:text:NO:NULL',
        'broadcast_sites:location:USER-DEFINED:YES:NULL',
        'broadcast_sites:voivodeship:text:YES:NULL',
        'broadcast_sites:city:text:YES:NULL',
        'broadcast_sites:address:text:YES:NULL',
        'broadcast_sites:site_type:text:YES:NULL',
        'broadcast_sites:height_amsl_m:numeric:YES:NULL',
        'broadcast_sites:first_seen:timestamp with time zone:NO:NULL',
        'broadcast_sites:last_seen:timestamp with time zone:NO:NULL',
        'broadcast_sites:raw:jsonb:NO:NULL',
        'broadcast_transmitters:id:bigint:NO:NULL',
        'broadcast_transmitters:multiplex_id:bigint:NO:NULL',
        'broadcast_transmitters:site_id:bigint:NO:NULL',
        'broadcast_transmitters:source_key:text:NO:NULL',
        'broadcast_transmitters:decision_number:text:NO:NULL',
        'broadcast_transmitters:decision_date:date:YES:NULL',
        'broadcast_transmitters:permit_status:text:NO:NULL',
        'broadcast_transmitters:is_experimental:boolean:NO:NULL',
        'broadcast_transmitters:is_current:boolean:NO:NULL',
        'broadcast_transmitters:erp_watts:numeric:YES:NULL',
        'broadcast_transmitters:erp_dbw:numeric:YES:NULL',
        'broadcast_transmitters:antenna_height_agl_m:numeric:YES:NULL',
        'broadcast_transmitters:site_height_amsl_m:numeric:YES:NULL',
        'broadcast_transmitters:polarization:text:YES:NULL',
        'broadcast_transmitters:antenna_type:text:YES:NULL',
        'broadcast_transmitters:antenna_configuration:text:YES:NULL',
        'broadcast_transmitters:radiation_pattern:jsonb:YES:NULL',
        'broadcast_transmitters:system:text:NO:NULL',
        'broadcast_transmitters:valid_from:date:YES:NULL',
        'broadcast_transmitters:valid_to:date:YES:NULL',
        'broadcast_transmitters:row_hash:character:NO:64',
        'broadcast_transmitters:first_seen:timestamp with time zone:NO:NULL',
        'broadcast_transmitters:last_seen:timestamp with time zone:NO:NULL',
        'broadcast_transmitters:raw:jsonb:NO:NULL',
        'broadcast_transmitter_history:id:bigint:NO:NULL',
        'broadcast_transmitter_history:transmitter_id:bigint:NO:NULL',
        'broadcast_transmitter_history:observed_at:timestamp with time zone:NO:NULL',
        'broadcast_transmitter_history:decision_number:text:YES:NULL',
        'broadcast_transmitter_history:decision_date:date:YES:NULL',
        'broadcast_transmitter_history:valid_from:date:YES:NULL',
        'broadcast_transmitter_history:valid_to:date:YES:NULL',
        'broadcast_transmitter_history:permit_status:text:YES:NULL',
        'broadcast_transmitter_history:erp_watts:numeric:YES:NULL',
        'broadcast_transmitter_history:antenna_height_agl_m:numeric:YES:NULL',
        'broadcast_transmitter_history:polarization:text:YES:NULL',
        'broadcast_transmitter_history:radiation_pattern:jsonb:YES:NULL',
        'broadcast_transmitter_history:row_hash:character:NO:64',
        'broadcast_transmitter_history:raw:jsonb:NO:NULL'
    ];
    tbl text;
    col text;
    typ text;
    nullable text;
    max_len text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        typ := split_part(spec, ':', 3);
        nullable := split_part(spec, ':', 4);
        max_len := split_part(spec, ':', 5);

        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns
            WHERE table_schema = 'public'
              AND table_name = tbl
              AND column_name = col
              AND data_type = typ
              AND is_nullable = nullable
              AND (
                  max_len = 'NULL'
                  OR character_maximum_length = max_len::integer
              )
        ) THEN
            RAISE EXCEPTION '%.% must be % %', tbl, col, typ, nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'broadcast_networks'
          AND column_name = 'standard'
          AND column_default = '''DAB''::text'
    ) THEN
        RAISE EXCEPTION 'broadcast_networks.standard must default to ''DAB''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'broadcast_multiplexes'
          AND column_name = 'bandwidth_hz'
          AND column_default = '1536000'
    ) THEN
        RAISE EXCEPTION 'broadcast_multiplexes.bandwidth_hz must default to 1536000';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'broadcast_networks'
          AND column_name = 'raw'
          AND column_default = '''{}''::jsonb'
    ) THEN
        RAISE EXCEPTION 'broadcast_networks.raw must default to an empty jsonb object';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'broadcast_sites'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column public.broadcast_sites.location';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'broadcast_networks:broadcast_networks_source_network_key_uq',
        'broadcast_networks:broadcast_networks_network_key_chk',
        'broadcast_networks:broadcast_networks_label_chk',
        'broadcast_networks:broadcast_networks_standard_chk',
        'broadcast_networks:broadcast_networks_scope_chk',
        'broadcast_networks:broadcast_networks_seen_window_chk',
        'broadcast_multiplexes:broadcast_multiplexes_source_mux_key_uq',
        'broadcast_multiplexes:broadcast_multiplexes_mux_key_chk',
        'broadcast_multiplexes:broadcast_multiplexes_block_chk',
        'broadcast_multiplexes:broadcast_multiplexes_frequency_chk',
        'broadcast_multiplexes:broadcast_multiplexes_bandwidth_chk',
        'broadcast_multiplexes:broadcast_multiplexes_official_ids_chk',
        'broadcast_multiplexes:broadcast_multiplexes_valid_window_chk',
        'broadcast_multiplexes:broadcast_multiplexes_status_chk',
        'broadcast_multiplexes:broadcast_multiplexes_seen_window_chk',
        'broadcast_sites:broadcast_sites_source_external_id_uq',
        'broadcast_sites:broadcast_sites_external_id_chk',
        'broadcast_sites:broadcast_sites_name_chk',
        'broadcast_sites:broadcast_sites_site_type_chk',
        'broadcast_sites:broadcast_sites_height_chk',
        'broadcast_sites:broadcast_sites_lat_chk',
        'broadcast_sites:broadcast_sites_lon_chk',
        'broadcast_sites:broadcast_sites_seen_window_chk',
        'broadcast_transmitters:broadcast_transmitters_source_row_hash_uq',
        'broadcast_transmitters:broadcast_transmitters_decision_chk',
        'broadcast_transmitters:broadcast_transmitters_permit_status_chk',
        'broadcast_transmitters:broadcast_transmitters_erp_chk',
        'broadcast_transmitters:broadcast_transmitters_antenna_height_chk',
        'broadcast_transmitters:broadcast_transmitters_site_height_chk',
        'broadcast_transmitters:broadcast_transmitters_polarization_chk',
        'broadcast_transmitters:broadcast_transmitters_pattern_chk',
        'broadcast_transmitters:broadcast_transmitters_system_chk',
        'broadcast_transmitters:broadcast_transmitters_valid_window_chk',
        'broadcast_transmitters:broadcast_transmitters_seen_window_chk',
        'broadcast_transmitter_history:broadcast_transmitter_history_transmitter_row_hash_uq',
        'broadcast_transmitter_history:broadcast_transmitter_history_erp_chk',
        'broadcast_transmitter_history:broadcast_transmitter_history_antenna_height_chk',
        'broadcast_transmitter_history:broadcast_transmitter_history_polarization_chk',
        'broadcast_transmitter_history:broadcast_transmitter_history_pattern_chk',
        'broadcast_transmitter_history:broadcast_transmitter_history_valid_window_chk'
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
              AND contype IN ('c', 'u', 'p')
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_networks_source_network_key_uq'
          AND conrelid = to_regclass('public.broadcast_networks')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (source_key, network_key)'
    ) THEN
        RAISE EXCEPTION 'broadcast_networks_source_network_key_uq must be UNIQUE (source_key, network_key)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_multiplexes_source_mux_key_uq'
          AND conrelid = to_regclass('public.broadcast_multiplexes')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (source_key, mux_key)'
    ) THEN
        RAISE EXCEPTION 'broadcast_multiplexes_source_mux_key_uq must be UNIQUE (source_key, mux_key)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_sites_source_external_id_uq'
          AND conrelid = to_regclass('public.broadcast_sites')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (source_key, external_id)'
    ) THEN
        RAISE EXCEPTION 'broadcast_sites_source_external_id_uq must be UNIQUE (source_key, external_id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitters_source_row_hash_uq'
          AND conrelid = to_regclass('public.broadcast_transmitters')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) = 'UNIQUE (source_key, row_hash)'
    ) THEN
        RAISE EXCEPTION 'broadcast_transmitters_source_row_hash_uq must be UNIQUE (source_key, row_hash)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitter_history_transmitter_row_hash_uq'
          AND conrelid = to_regclass('public.broadcast_transmitter_history')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) =
              'UNIQUE (transmitter_id, row_hash)'
    ) THEN
        RAISE EXCEPTION 'broadcast_transmitter_history_transmitter_row_hash_uq must be UNIQUE (transmitter_id, row_hash)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_networks_source_key_fkey'
          AND conrelid = to_regclass('public.broadcast_networks')
          AND contype = 'f'
          AND confrelid = to_regclass('public.source_catalog')
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (source_key) REFERENCES source_catalog(key)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_networks.source_key -> source_catalog.key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_multiplexes_source_key_fkey'
          AND conrelid = to_regclass('public.broadcast_multiplexes')
          AND contype = 'f'
          AND confrelid = to_regclass('public.source_catalog')
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (source_key) REFERENCES source_catalog(key)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_multiplexes.source_key -> source_catalog.key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_sites_source_key_fkey'
          AND conrelid = to_regclass('public.broadcast_sites')
          AND contype = 'f'
          AND confrelid = to_regclass('public.source_catalog')
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (source_key) REFERENCES source_catalog(key)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_sites.source_key -> source_catalog.key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitters_source_key_fkey'
          AND conrelid = to_regclass('public.broadcast_transmitters')
          AND contype = 'f'
          AND confrelid = to_regclass('public.source_catalog')
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (source_key) REFERENCES source_catalog(key)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_transmitters.source_key -> source_catalog.key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_multiplexes_network_id_fkey'
          AND conrelid = to_regclass('public.broadcast_multiplexes')
          AND contype = 'f'
          AND confrelid = to_regclass('public.broadcast_networks')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (network_id) REFERENCES broadcast_networks(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_multiplexes.network_id -> broadcast_networks.id with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitters_multiplex_id_fkey'
          AND conrelid = to_regclass('public.broadcast_transmitters')
          AND contype = 'f'
          AND confrelid = to_regclass('public.broadcast_multiplexes')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (multiplex_id) REFERENCES broadcast_multiplexes(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_transmitters.multiplex_id -> broadcast_multiplexes.id with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitters_site_id_fkey'
          AND conrelid = to_regclass('public.broadcast_transmitters')
          AND contype = 'f'
          AND confrelid = to_regclass('public.broadcast_sites')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (site_id) REFERENCES broadcast_sites(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_transmitters.site_id -> broadcast_sites.id with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitter_history_transmitter_id_fkey'
          AND conrelid = to_regclass('public.broadcast_transmitter_history')
          AND contype = 'f'
          AND confrelid = to_regclass('public.broadcast_transmitters')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (transmitter_id) REFERENCES broadcast_transmitters(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key broadcast_transmitter_history.transmitter_id -> broadcast_transmitters.id with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_networks_scope_chk'
          AND conrelid = to_regclass('public.broadcast_networks')
          AND contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(oid), '''([A-Za-z0-9_]+)''', 'g') AS m
          ) = ARRAY['cross_border', 'experimental', 'local', 'national', 'regional']
    ) THEN
        RAISE EXCEPTION 'broadcast_networks_scope_chk must allow national, regional, local, experimental, and cross_border only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_multiplexes_status_chk'
          AND conrelid = to_regclass('public.broadcast_multiplexes')
          AND contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(oid), '''([A-Za-z0-9_]+)''', 'g') AS m
          ) = ARRAY['active', 'experimental', 'expired', 'pending', 'revoked']
    ) THEN
        RAISE EXCEPTION 'broadcast_multiplexes_status_chk must allow active, pending, expired, revoked, and experimental only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_sites_site_type_chk'
          AND conrelid = to_regclass('public.broadcast_sites')
          AND contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(oid), '''([A-Za-z0-9_]+)''', 'g') AS m
          ) = (
              -- Mixed-case labels sort differently under the database
              -- collation; compare against the same ordered set.
              SELECT array_agg(label ORDER BY label)
              FROM unnest(ARRAY['SLR', 'RTCN', 'RTON', 'TSR', 'other']) AS label
          )
    ) THEN
        RAISE EXCEPTION 'broadcast_sites_site_type_chk must allow SLR, RTCN, RTON, TSR, and other only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitters_polarization_chk'
          AND conrelid = to_regclass('public.broadcast_transmitters')
          AND contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(oid), '''([A-Za-z0-9_]+)''', 'g') AS m
          ) = ARRAY['H', 'V']
    ) THEN
        RAISE EXCEPTION 'broadcast_transmitters_polarization_chk must allow H and V only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitters_pattern_chk'
          AND conrelid = to_regclass('public.broadcast_transmitters')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%jsonb_array_length(radiation_pattern) = 36%'
    ) THEN
        RAISE EXCEPTION 'broadcast_transmitters_pattern_chk must require a 36-value radiation pattern';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_networks_standard_chk'
          AND conrelid = to_regclass('public.broadcast_networks')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) = $chk$CHECK ((standard = ANY (ARRAY['DAB'::text, 'DVB-T2'::text, 'DVB-T'::text, 'DVB-T/T2'::text, '5G_BROADCAST'::text])))$chk$
    ) THEN
        RAISE EXCEPTION 'broadcast_networks_standard_chk must allow DAB, DVB-T2, DVB-T, DVB-T/T2, and 5G_BROADCAST only';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'broadcast_transmitters_system_chk'
          AND conrelid = to_regclass('public.broadcast_transmitters')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) = $chk$CHECK ((system = ANY (ARRAY['T-DAB'::text, 'DVB-T2'::text, 'DVB-T'::text, 'DVB-T/T2'::text, '5G Broadcast'::text])))$chk$
    ) THEN
        RAISE EXCEPTION 'broadcast_transmitters_system_chk must allow T-DAB, DVB-T2, DVB-T, DVB-T/T2, and 5G Broadcast only';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'broadcast_networks_source_scope_idx:broadcast_networks:btree:source_key:scope',
        'broadcast_multiplexes_network_idx:broadcast_multiplexes:btree:network_id:',
        'broadcast_multiplexes_source_status_idx:broadcast_multiplexes:btree:source_key:status',
        'broadcast_sites_location_gist:broadcast_sites:gist:location:',
        'broadcast_sites_source_voivodeship_idx:broadcast_sites:btree:source_key:voivodeship',
        'broadcast_transmitters_site_multiplex_idx:broadcast_transmitters:btree:site_id:multiplex_id',
        'broadcast_transmitters_multiplex_current_idx:broadcast_transmitters:btree:multiplex_id:is_current',
        'broadcast_transmitter_history_transmitter_observed_idx:broadcast_transmitter_history:btree:transmitter_id:observed_at'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
    second_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);
        second_col := split_part(spec, ':', 5);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
              AND (
                  second_col = ''
                  OR pg_get_indexdef(i.indexrelid, 2, true) = second_col
              )
        ) THEN
            RAISE EXCEPTION 'missing index % on public.% using % (first column %, second column %)',
                idx, tbl, method, first_col, second_col;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        WHERE ic.relname = 'broadcast_transmitter_history_transmitter_observed_idx'
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'transmitter_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'observed_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%observed_at DESC%'
    ) THEN
        RAISE EXCEPTION 'broadcast_transmitter_history_transmitter_observed_idx must be (transmitter_id, observed_at DESC)';
    END IF;
END
$$;

DO $$
DECLARE
    uke_source record;
    uke_worker record;
BEGIN
    SELECT name, category, license, attribution, enabled, auth_mode, key_free,
           terms_url, license_status, data_freshness, refresh_interval_secs,
           daily_budget, stale_after_secs, confidence
      INTO uke_source
      FROM source_catalog WHERE key = 'UKE_DAB';
    IF NOT FOUND
       OR uke_source.name <> 'UKE DAB+ permits'
       OR uke_source.category <> 'EXTERNAL_STATIC'
       OR uke_source.license IS DISTINCT FROM 'CC BY 4.0'
       OR uke_source.attribution IS DISTINCT FROM
           'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.'
       OR NOT uke_source.enabled
       OR uke_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT uke_source.key_free
       OR uke_source.terms_url IS DISTINCT FROM
           'https://dane.gov.pl/pl/dataset/723'
       OR uke_source.license_status <> 'approved'
       OR uke_source.data_freshness <> 'MONTHLY'
       OR uke_source.refresh_interval_secs IS DISTINCT FROM 86400
       OR uke_source.daily_budget IS DISTINCT FROM 4
       OR uke_source.stale_after_secs IS DISTINCT FROM 5184000
       OR uke_source.confidence <> 'HIGH' THEN
        RAISE EXCEPTION 'UKE_DAB source seed is incomplete';
    END IF;

    SELECT source_key, category, data_category, worker_kind, fetch_mode,
           deployment_kind, health_mode, endpoint, schedule, priority, enabled,
           needs_network, needs_secrets, retention_days
      INTO uke_worker
      FROM worker_catalog WHERE worker = 'uke-dab-worker';
    IF NOT FOUND
       OR uke_worker.source_key IS DISTINCT FROM 'UKE_DAB'
       OR uke_worker.category <> 'BROADCAST'
       OR uke_worker.data_category <> 'BROADCAST'
       OR uke_worker.worker_kind <> 'FETCH_SYNC'
       OR uke_worker.fetch_mode <> 'HTTP_ZIP'
       OR uke_worker.deployment_kind <> 'service'
       OR uke_worker.health_mode <> 'interval'
       OR uke_worker.endpoint IS DISTINCT FROM
           'https://api.dane.gov.pl/1.4/datasets/723/resources?per_page=100'
       OR uke_worker.schedule IS DISTINCT FROM '2592000s'
       OR uke_worker.priority <> 50
       OR NOT uke_worker.enabled
       OR NOT uke_worker.needs_network
       OR uke_worker.needs_secrets
       OR uke_worker.retention_days IS DISTINCT FROM 3650 THEN
        RAISE EXCEPTION 'uke-dab-worker worker seed is incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM source_freshness
        WHERE source_key = 'UKE_DAB'
          AND data_freshness = 'MONTHLY'
    ) THEN
        RAISE EXCEPTION 'missing UKE_DAB source_freshness seed';
    END IF;
END
$$;

-- 0035: UKE DVB-T/T2 source, worker, and freshness seeds.
DO $$
DECLARE
    dvb_source record;
    dvb_worker record;
BEGIN
    SELECT name, category, license, attribution, enabled, auth_mode, key_free,
           terms_url, license_status, data_freshness, refresh_interval_secs,
           daily_budget, stale_after_secs, confidence
      INTO dvb_source
      FROM source_catalog WHERE key = 'UKE_DVB';
    IF NOT FOUND
       OR dvb_source.name <> 'UKE DVB-T/T2 permits'
       OR dvb_source.category <> 'EXTERNAL_STATIC'
       OR dvb_source.license IS DISTINCT FROM 'CC BY 4.0'
       OR dvb_source.attribution IS DISTINCT FROM
           'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.'
       OR NOT dvb_source.enabled
       OR dvb_source.auth_mode <> 'FREE_NO_KEY'
       OR NOT dvb_source.key_free
       OR dvb_source.terms_url IS DISTINCT FROM
           'https://dane.gov.pl/pl/dataset/994'
       OR dvb_source.license_status <> 'approved'
       OR dvb_source.data_freshness <> 'MONTHLY'
       OR dvb_source.refresh_interval_secs IS DISTINCT FROM 86400
       OR dvb_source.daily_budget IS DISTINCT FROM 4
       OR dvb_source.stale_after_secs IS DISTINCT FROM 5184000
       OR dvb_source.confidence <> 'HIGH' THEN
        RAISE EXCEPTION 'UKE_DVB source seed is incomplete';
    END IF;

    SELECT source_key, category, data_category, worker_kind, fetch_mode,
           deployment_kind, health_mode, endpoint, schedule, priority, enabled,
           needs_network, needs_secrets, retention_days
      INTO dvb_worker
      FROM worker_catalog WHERE worker = 'uke-dvb-worker';
    IF NOT FOUND
       OR dvb_worker.source_key IS DISTINCT FROM 'UKE_DVB'
       OR dvb_worker.category <> 'BROADCAST'
       OR dvb_worker.data_category <> 'BROADCAST'
       OR dvb_worker.worker_kind <> 'FETCH_SYNC'
       OR dvb_worker.fetch_mode <> 'HTTP_ZIP'
       OR dvb_worker.deployment_kind <> 'service'
       OR dvb_worker.health_mode <> 'interval'
       OR dvb_worker.endpoint IS DISTINCT FROM
           'https://api.dane.gov.pl/1.4/datasets/994/resources?per_page=100'
       OR dvb_worker.schedule IS DISTINCT FROM '2592000s'
       OR dvb_worker.priority <> 50
       OR NOT dvb_worker.enabled
       OR NOT dvb_worker.needs_network
       OR dvb_worker.needs_secrets
       OR dvb_worker.retention_days IS DISTINCT FROM 3650 THEN
        RAISE EXCEPTION 'uke-dvb-worker worker seed is incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM source_freshness
        WHERE source_key = 'UKE_DVB'
          AND data_freshness = 'MONTHLY'
    ) THEN
        RAISE EXCEPTION 'missing UKE_DVB source_freshness seed';
    END IF;
END
$$;

-- 0036: amateur-network catalog tables, indexes, constraints, and seeds.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'amateur_networks:network_id,name,mode,operator,homepage,source_key,license,attribution,auth_mode,enabled,metadata,first_seen,last_seen,fetched_at',
        'amateur_talkgroups:id,network_id,tgid,name,description,country_code,language,timeslot,bridge,source_key,external_id,fetched_at,raw',
        'amateur_nodes:id,network_id,external_id,callsign,name,modes,freq_hz,offset_hz,color_code,ran,nac,location,location_text,country_code,status,last_seen_at,source_key,license,attribution,confidence,fetched_at,raw',
        'amateur_reflectors:id,network_id,external_id,designator,name,modules,host,port,country_code,sponsor,last_verified_at,source_key,license,attribution,fetched_at,raw',
        'amateur_optouts:network_id,external_id,reason,created_at'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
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
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'amateur_nodes'
          AND f_geography_column = 'location'
          AND type = 'Point'
          AND srid = 4326
    ) THEN
        RAISE EXCEPTION 'amateur_nodes.location must be geography(Point,4326)';
    END IF;
END
$$;

DO $$
DECLARE
    table_name text;
    tables text[] := ARRAY[
        'amateur_networks', 'amateur_talkgroups', 'amateur_nodes',
        'amateur_reflectors', 'amateur_optouts'
    ];
BEGIN
    FOREACH table_name IN ARRAY tables LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint c
            JOIN pg_class t ON t.oid = c.conrelid
            JOIN pg_namespace n ON n.oid = t.relnamespace
            WHERE n.nspname = 'public'
              AND t.relname = table_name
              AND c.contype = 'p'
        ) THEN
            RAISE EXCEPTION 'missing primary key on %', table_name;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'amateur_nodes:amateur_nodes_location_gist'
    ];
    idx text;
    tbl text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        idx := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = 'gist'
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = 'location'
        ) THEN
            RAISE EXCEPTION 'missing GiST index % on public.%', idx, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'amateur_networks:amateur_networks_name_chk',
        'amateur_networks:amateur_networks_auth_mode_chk',
        'amateur_talkgroups:amateur_talkgroups_tgid_chk',
        'amateur_talkgroups:amateur_talkgroups_timeslot_chk',
        'amateur_nodes:amateur_nodes_freq_chk',
        'amateur_nodes:amateur_nodes_color_code_chk',
        'amateur_nodes:amateur_nodes_ran_chk',
        'amateur_nodes:amateur_nodes_nac_chk',
        'amateur_nodes:amateur_nodes_status_chk',
        'amateur_nodes:amateur_nodes_confidence_chk',
        'amateur_reflectors:amateur_reflectors_port_chk'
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
              AND contype = 'c'
        ) THEN
            RAISE EXCEPTION 'missing CHECK constraint %.%', tbl, con;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'amateur_talkgroups:amateur_talkgroups_network_tgid_uq:UNIQUE (network_id, tgid)',
        'amateur_nodes:amateur_nodes_network_external_uq:UNIQUE (network_id, external_id)',
        'amateur_reflectors:amateur_reflectors_network_external_uq:UNIQUE (network_id, external_id)',
        'amateur_optouts:amateur_optouts_pkey:PRIMARY KEY (network_id, external_id)'
    ];
    tbl text;
    con text;
    def text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        def := substr(spec, length(tbl) + length(con) + 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND pg_get_constraintdef(oid) = def
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %', tbl, con, def;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'amateur_networks:amateur_networks_source_key_fkey:source_catalog:a',
        'amateur_talkgroups:amateur_talkgroups_network_id_fkey:amateur_networks:c',
        'amateur_talkgroups:amateur_talkgroups_source_key_fkey:source_catalog:a',
        'amateur_nodes:amateur_nodes_network_id_fkey:amateur_networks:c',
        'amateur_nodes:amateur_nodes_source_key_fkey:source_catalog:a',
        'amateur_reflectors:amateur_reflectors_network_id_fkey:amateur_networks:c',
        'amateur_reflectors:amateur_reflectors_source_key_fkey:source_catalog:a',
        'amateur_optouts:amateur_optouts_network_id_fkey:amateur_networks:c'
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
              AND contype = 'f'
              AND confrelid = to_regclass(format('public.%I', split_part(spec, ':', 3)))
              AND confdeltype = split_part(spec, ':', 4)
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be a foreign key to % with delete action %',
                tbl, con, split_part(spec, ':', 3), split_part(spec, ':', 4);
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    seed record;
BEGIN
    FOR seed IN
        SELECT *
        FROM (VALUES
            (
                'PZK', 'PZK repeater map', 'AMATEUR',
                'PZK database rights (private/non-commercial only)',
                'Dane: przemienniki.net / PZK', true, 'FREE_NO_KEY', true,
                NULL::text, 'https://przemienniki.net/regulamin/', 'approved',
                'DAILY', 3600, 2, 604800, 'HIGH'
            ),
            (
                'BRANDMEISTER_TALKGROUPS', 'BrandMeister talkgroups', 'AMATEUR',
                NULL::text, 'Dane: BrandMeister', true, 'FREE_NO_KEY', true,
                NULL::text, 'https://api.brandmeister.network/docs', 'approved',
                'WEEKLY', 3600, 2, 2592000, 'HIGH'
            ),
            (
                'ALLSTAR', 'AllStarLink nodes', 'AMATEUR', 'CC BY-SA 4.0',
                'Dane: AllStarLink (CC BY-SA 4.0)', true, 'FREE_NO_KEY', true,
                NULL::text, 'https://www.allstarlink.org/terms', 'approved',
                'HOURLY', 3600, 4, 86400, 'HIGH'
            ),
            (
                'M17', 'M17 reflectors', 'AMATEUR', 'CC BY 4.0',
                'M17 Project hostfiles (CC BY 4.0); data provided by DVRef',
                true, 'FREE_NO_KEY', true, NULL::text,
                'https://github.com/M17-Project/hostfiles', 'approved',
                'DAILY', 3600, 2, 172800, 'HIGH'
            ),
            (
                'DVREF', 'DVRef YSF reflectors', 'AMATEUR', 'CC BY 4.0',
                'Reflector data provided by DVRef', false, 'FREE_APPROVAL',
                false, 'DVREF_CALLSIGN', 'https://dvref.com/aup', 'approved',
                'HOURLY', 3600, 4, 86400, 'HIGH'
            )
        ) AS e (
            key, name, category, license, attribution, enabled, auth_mode,
            key_free, api_key_env, terms_url, license_status, data_freshness,
            refresh_interval_secs, daily_budget, stale_after_secs, confidence
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM source_catalog s
            WHERE s.key = seed.key
              AND s.name = seed.name
              AND s.category = seed.category
              AND s.license IS NOT DISTINCT FROM seed.license
              AND s.attribution IS NOT DISTINCT FROM seed.attribution
              AND s.enabled = seed.enabled
              AND s.auth_mode = seed.auth_mode
              AND s.key_free = seed.key_free
              AND s.api_key_env IS NOT DISTINCT FROM seed.api_key_env
              AND s.terms_url IS NOT DISTINCT FROM seed.terms_url
              AND s.license_status = seed.license_status
              AND s.data_freshness = seed.data_freshness
              AND s.refresh_interval_secs = seed.refresh_interval_secs
              AND s.daily_budget = seed.daily_budget
              AND s.stale_after_secs = seed.stale_after_secs
              AND s.confidence = seed.confidence
        ) THEN
            RAISE EXCEPTION 'amateur source seed % is incomplete', seed.key;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key = 'PZK'
          AND privacy_review ILIKE '%private%'
          AND privacy_review ILIKE '%non-commercial%'
    ) THEN
        RAISE EXCEPTION 'PZK privacy review must state private/non-commercial only';
    END IF;

    IF (SELECT count(*) FROM source_catalog WHERE key IN (
        'PZK', 'BRANDMEISTER_TALKGROUPS', 'ALLSTAR', 'M17', 'DVREF'
    )) <> 5 THEN
        RAISE EXCEPTION 'one or more amateur source seeds are missing';
    END IF;

    FOR seed IN
        SELECT *
        FROM (VALUES
            ('PZK', 'PZK repeater map', 'MULTI',
             'Polski Związek Krótkofalowców', 'https://przemienniki.net/',
             'PZK', 'PZK database rights (private/non-commercial only)',
             'Dane: przemienniki.net / PZK', 'FREE_NO_KEY', true),
            ('BRANDMEISTER', 'BrandMeister', 'DMR', 'BrandMeister',
             'https://brandmeister.network/', 'BRANDMEISTER_TALKGROUPS',
             NULL::text, 'Dane: BrandMeister', 'FREE_NO_KEY', true),
            ('ALLSTAR', 'AllStarLink', 'AllStar', 'AllStarLink',
             'https://allstarlink.org/', 'ALLSTAR', 'CC BY-SA 4.0',
             'Dane: AllStarLink (CC BY-SA 4.0)', 'FREE_NO_KEY', true),
            ('M17', 'M17 Project', 'M17', 'M17 Project',
             'https://m17project.org/', 'M17', 'CC BY 4.0',
             'M17 Project hostfiles (CC BY 4.0); data provided by DVRef',
             'FREE_NO_KEY', true),
            ('DVREF', 'DVRef YSF reflectors', 'YSF', 'DVRef',
             'https://dvref.com/', 'DVREF', 'CC BY 4.0',
             'Reflector data provided by DVRef', 'FREE_APPROVAL', false)
        ) AS e (
            network_id, name, mode, operator, homepage, source_key, license,
            attribution, auth_mode, enabled
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM amateur_networks n
            WHERE n.network_id = seed.network_id
              AND n.name = seed.name
              AND n.mode = seed.mode
              AND n.operator IS NOT DISTINCT FROM seed.operator
              AND n.homepage IS NOT DISTINCT FROM seed.homepage
              AND n.source_key = seed.source_key
              AND n.license IS NOT DISTINCT FROM seed.license
              AND n.attribution IS NOT DISTINCT FROM seed.attribution
              AND n.auth_mode = seed.auth_mode
              AND n.enabled = seed.enabled
        ) THEN
            RAISE EXCEPTION 'amateur network seed % is incomplete', seed.network_id;
        END IF;
    END LOOP;

    IF (SELECT count(*) FROM amateur_networks WHERE network_id IN (
        'PZK', 'BRANDMEISTER', 'ALLSTAR', 'M17', 'DVREF'
    )) <> 5 THEN
        RAISE EXCEPTION 'one or more amateur network seeds are missing';
    END IF;

    FOR seed IN
        SELECT *
        FROM (VALUES
            ('pzk-repeaters', 'PZK', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
             'HTTP_JSON', 'service', 'interval',
             'https://przemienniki.net/export/rpts.json', '86400s', 90,
             true, true, false, NULL::text),
            ('brandmeister-talkgroups', 'BRANDMEISTER_TALKGROUPS', 'AMATEUR',
             'AMATEUR', 'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
             'https://api.brandmeister.network/v2/talkgroup', '604800s', 90,
             true, true, false, NULL::text),
            ('allstar-nodes', 'ALLSTAR', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
             'HTTP_CSV', 'service', 'interval',
             'https://allmondb.allstarlink.org/allmondb.php', '21600s', 90,
             true, true, false, NULL::text),
            ('m17-reflectors', 'M17', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
             'HTTP_JSON', 'service', 'interval',
             'https://raw.githubusercontent.com/M17-Project/hostfiles/main/M17Hosts.json',
             '86400s', 90, true, true, false, NULL::text),
            ('dvref-ysf', 'DVREF', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
             'HTTP_JSON', 'service', 'interval',
             'https://dvref.com/api/v2/ysf/reflectors/', '21600s', 90,
             false, true, true, 'DVREF_')
        ) AS e (
            worker, source_key, category, data_category, worker_kind,
            fetch_mode, deployment_kind, health_mode, endpoint, schedule,
            priority, enabled, needs_network, needs_secrets, secret_env_prefix
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM worker_catalog w
            WHERE w.worker = seed.worker
              AND w.source_key = seed.source_key
              AND w.category = seed.category
              AND w.data_category = seed.data_category
              AND w.worker_kind = seed.worker_kind
              AND w.fetch_mode = seed.fetch_mode
              AND w.deployment_kind = seed.deployment_kind
              AND w.health_mode = seed.health_mode
              AND w.endpoint IS NOT DISTINCT FROM seed.endpoint
              AND w.schedule IS NOT DISTINCT FROM seed.schedule
              AND w.priority = seed.priority
              AND w.enabled = seed.enabled
              AND w.needs_network = seed.needs_network
              AND w.needs_secrets = seed.needs_secrets
              AND w.secret_env_prefix IS NOT DISTINCT FROM seed.secret_env_prefix
              AND w.retention_days IS NULL
        ) THEN
            RAISE EXCEPTION 'amateur worker seed % is incomplete', seed.worker;
        END IF;
    END LOOP;

    IF (SELECT count(*) FROM worker_catalog WHERE worker IN (
        'pzk-repeaters', 'brandmeister-talkgroups', 'allstar-nodes',
        'm17-reflectors', 'dvref-ysf'
    )) <> 5 THEN
        RAISE EXCEPTION 'one or more amateur worker seeds are missing';
    END IF;

    IF (SELECT count(*) FROM source_freshness WHERE
        (source_key, data_freshness) IN (
            ('PZK', 'DAILY'),
            ('BRANDMEISTER_TALKGROUPS', 'WEEKLY'),
            ('ALLSTAR', 'HOURLY'),
            ('M17', 'DAILY'),
            ('DVREF', 'HOURLY')
        )) <> 5 THEN
        RAISE EXCEPTION 'one or more amateur source_freshness seeds are missing';
    END IF;
END
$$;

-- 0037: maritime open-data catalog tables, indexes, constraints, and seeds.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'external_maritime_features:id,source,dataset,external_id,feature_type,name,name_short,status,country,valid_from,valid_to,geom,attributes,license,attribution,source_url,confidence,fetched_at,updated_at,retired_at',
        'external_bathymetry_contours:id,source,dataset_version,external_id,elevation_m,geom,license,attribution,source_url,fetched_at,retired_at',
        'external_seabed_habitats:id,source,dataset_version,external_id,eunis2019_code,eunis2019_description,eunis_level2,substrate,biozone,energy_class,salinity,oxygen,msfd_bbht,geom,license,attribution,source_url,confidence,fetched_at,retired_at'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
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
        'external_maritime_features:GEOMETRY',
        'external_bathymetry_contours:LINESTRING',
        'external_seabed_habitats:MULTIPOLYGON'
    ];
    tbl text;
    expected_type text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM geometry_columns
            WHERE f_table_schema = 'public'
              AND f_table_name = tbl
              AND f_geometry_column = 'geom'
              AND srid = 4326
              AND upper(type) = expected_type
        ) THEN
            RAISE EXCEPTION 'missing geometry(%,4326) column public.%.geom',
                expected_type, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'external_maritime_features:external_maritime_features_geom_idx:gist:geom',
        'external_maritime_features:external_maritime_features_type_idx:btree:source, feature_type',
        'external_bathymetry_contours:external_bathymetry_contours_geom_idx:gist:geom',
        'external_seabed_habitats:external_seabed_habitats_geom_idx:gist:geom',
        'external_seabed_habitats:external_seabed_habitats_eunis_idx:btree:eunis2019_code'
    ];
    tbl text;
    idx text;
    method text;
    expected_cols text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        idx := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        expected_cols := substr(spec, length(tbl) + length(idx) + length(method) + 4);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 0, true)
                  LIKE '% USING ' || method || ' (' || expected_cols || ')'
        ) THEN
            RAISE EXCEPTION 'missing % index % on public.% (%)',
                method, idx, tbl, expected_cols;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'external_maritime_features:external_maritime_features_uq:UNIQUE (source, dataset, external_id)',
        'external_bathymetry_contours:external_bathymetry_contours_uq:UNIQUE (source, dataset_version, external_id)',
        'external_seabed_habitats:external_seabed_habitats_uq:UNIQUE (source, dataset_version, external_id)'
    ];
    tbl text;
    con text;
    def text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        def := substr(spec, length(tbl) + length(con) + 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND pg_get_constraintdef(oid) = def
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %', tbl, con, def;
        END IF;
    END LOOP;

    FOREACH spec IN ARRAY ARRAY[
        'external_maritime_features:external_maritime_features_confidence_chk',
        'external_seabed_habitats:external_seabed_habitats_confidence_chk'
    ] LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = 'c'
        ) THEN
            RAISE EXCEPTION 'missing CHECK constraint %.%', tbl, con;
        END IF;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        JOIN pg_class c ON c.oid = t.tgrelid
        WHERE t.tgname = 'external_maritime_features_set_updated_at'
          AND c.relname = 'external_maritime_features'
          AND c.relnamespace = 'public'::regnamespace
          AND NOT t.tgisinternal
    ) THEN
        RAISE EXCEPTION 'missing updated_at trigger on external_maritime_features';
    END IF;
END
$$;

-- The enabled maritime sources use refresh_interval_secs = 3600 because the
-- shared fetch-budget engine treats it as the minimum retry interval. The
-- worker_catalog.schedule values below keep the real monthly/quarterly/weekly
-- cadence.
DO $$
DECLARE
    seed record;
BEGIN
    FOR seed IN
        SELECT *
        FROM (VALUES
            (
                'SIPAM', 'SIPAM maritime spatial data', 'MARITIME',
                'CC BY 3.0 PL',
                'Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)',
                true, 'FREE_NO_KEY', true,
                'https://sipam.gov.pl/informacje-prawne/zasady-udostepniania-danych/',
                'approved', 'MONTHLY', 3600, 30, 3888000, 'HIGH'
            ),
            (
                'EMODNET_BATHY', 'EMODnet Bathymetry (DTM 2024 contours)',
                'MARITIME', 'CC BY 4.0',
                'EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.',
                true, 'FREE_NO_KEY', true,
                'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
                'approved', 'QUARTERLY', 3600, 4, 15552000, 'HIGH'
            ),
            (
                'EMODNET_HABITATS', 'EMODnet Seabed Habitats (EUSeaMap 2025)',
                'MARITIME', 'CC BY 4.0',
                'Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the European Commission.',
                true, 'FREE_NO_KEY', true,
                'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
                'approved', 'QUARTERLY', 3600, 4, 31536000, 'MEDIUM'
            ),
            (
                'EMODNET_HA', 'EMODnet Human Activities (selected layers)',
                'MARITIME', 'CC BY 4.0',
                'This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer. CC BY 4.0.',
                true, 'FREE_NO_KEY', true,
                'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
                'approved', 'WEEKLY', 3600, 50, 5184000, 'MEDIUM'
            ),
            (
                'EFIS', 'ECO Frequency Information System (Poland)',
                'SPECTRUM', 'Public EFIS API; reuse terms not stated',
                'Source: ECO Frequency Information System (EFIS), https://efis.cept.org',
                false, 'FREE_NO_KEY', true,
                'https://efis.cept.org/sitecontent.jsp?sitecontent=background',
                'pending', 'MONTHLY', 2592000, 4, 7776000, 'HIGH'
            ),
            (
                'GFW', 'Global Fishing Watch apparent fishing effort',
                'MARITIME', 'CC BY-NC 4.0',
                'Powered by Global Fishing Watch; CC BY-NC 4.0',
                false, 'FREE_ACCOUNT', false,
                'https://globalfishingwatch.org/our-apis/documentation/docs/license-rate-limits',
                'pending', 'DAILY', 86400, 10, 172800, 'MEDIUM'
            )
        ) AS e (
            key, name, category, license, attribution, enabled, auth_mode,
            key_free, terms_url, license_status, data_freshness,
            refresh_interval_secs, daily_budget, stale_after_secs, confidence
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM source_catalog s
            WHERE s.key = seed.key
              AND s.name = seed.name
              AND s.category = seed.category
              AND s.license IS NOT DISTINCT FROM seed.license
              AND s.attribution IS NOT DISTINCT FROM seed.attribution
              AND s.enabled = seed.enabled
              AND s.auth_mode = seed.auth_mode
              AND s.key_free = seed.key_free
              AND s.terms_url IS NOT DISTINCT FROM seed.terms_url
              AND s.license_status = seed.license_status
              AND s.data_freshness = seed.data_freshness
              AND s.refresh_interval_secs = seed.refresh_interval_secs
              AND s.daily_budget = seed.daily_budget
              AND s.stale_after_secs = seed.stale_after_secs
              AND s.confidence = seed.confidence
        ) THEN
            RAISE EXCEPTION 'maritime source seed % is incomplete', seed.key;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key = 'SIPAM'
          AND privacy_review ILIKE '%NC-SA%'
          AND privacy_review ILIKE '%free-text%'
    ) THEN
        RAISE EXCEPTION 'SIPAM privacy review must exclude NC-SA free text';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key = 'EMODNET_BATHY'
          AND privacy_review ILIKE '%not for navigation%'
    ) THEN
        RAISE EXCEPTION 'bathymetry privacy review must say not for navigation';
    END IF;

    IF (SELECT count(*) FROM source_catalog WHERE key IN (
        'SIPAM', 'EMODNET_BATHY', 'EMODNET_HABITATS', 'EMODNET_HA',
        'EFIS', 'GFW'
    )) <> 6 THEN
        RAISE EXCEPTION 'one or more maritime source seeds are missing';
    END IF;

    FOR seed IN
        SELECT *
        FROM (VALUES
            ('sipam-maritime', 'SIPAM', 'MARITIME', 'MARITIME', 'FETCH_SYNC',
             'HTTP_JSON', 'service', 'interval',
             'https://ogc.sipam.gov.pl/geoserver/SIPAM/ows', '2592000s', 240,
             true, true, false, NULL::text),
            ('emodnet-bathymetry', 'EMODNET_BATHY', 'MARITIME', 'MARITIME',
             'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
             'https://ows.emodnet-bathymetry.eu/wfs', '7776000s', 241,
             true, true, false, NULL::text),
            ('emodnet-seabed-habitats', 'EMODNET_HABITATS', 'MARITIME',
             'MARITIME', 'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
             'https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs',
             '7776000s', 242, true, true, false, NULL::text),
            ('emodnet-human-activities', 'EMODNET_HA', 'MARITIME', 'MARITIME',
             'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
             'https://ows.emodnet-humanactivities.eu/wfs', '604800s', 243,
             true, true, false, NULL::text),
            ('efis-spectrum', 'EFIS', 'SPECTRUM', 'SPECTRUM', 'FETCH_SYNC',
             'HTTP_JSON', 'service', 'interval', 'https://efisapi.cept.org',
             '2592000s', 244, false, true, false, NULL::text),
            ('gfw-fishing', 'GFW', 'MARITIME', 'MARITIME', 'FETCH_SYNC',
             'HTTP_POST', 'service', 'interval',
             'https://gateway.api.globalfishingwatch.org/v3/4wings/report',
             '86400s', 245, false, true, true, 'GFW_')
        ) AS e (
            worker, source_key, category, data_category, worker_kind,
            fetch_mode, deployment_kind, health_mode, endpoint, schedule,
            priority, enabled, needs_network, needs_secrets, secret_env_prefix
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM worker_catalog w
            WHERE w.worker = seed.worker
              AND w.source_key = seed.source_key
              AND w.category = seed.category
              AND w.data_category = seed.data_category
              AND w.worker_kind = seed.worker_kind
              AND w.fetch_mode = seed.fetch_mode
              AND w.deployment_kind = seed.deployment_kind
              AND w.health_mode = seed.health_mode
              AND w.endpoint IS NOT DISTINCT FROM seed.endpoint
              AND w.schedule IS NOT DISTINCT FROM seed.schedule
              AND w.priority = seed.priority
              AND w.enabled = seed.enabled
              AND w.needs_network = seed.needs_network
              AND w.needs_secrets = seed.needs_secrets
              AND w.secret_env_prefix IS NOT DISTINCT FROM seed.secret_env_prefix
              AND w.retention_days IS NULL
        ) THEN
            RAISE EXCEPTION 'maritime worker seed % is incomplete', seed.worker;
        END IF;
    END LOOP;

    IF (SELECT count(*) FROM worker_catalog WHERE worker IN (
        'sipam-maritime', 'emodnet-bathymetry', 'emodnet-seabed-habitats',
        'emodnet-human-activities', 'efis-spectrum', 'gfw-fishing'
    )) <> 6 THEN
        RAISE EXCEPTION 'one or more maritime worker seeds are missing';
    END IF;

    IF (SELECT count(*) FROM source_freshness WHERE
        (source_key, data_freshness) IN (
            ('SIPAM', 'MONTHLY'),
            ('EMODNET_BATHY', 'QUARTERLY'),
            ('EMODNET_HABITATS', 'QUARTERLY'),
            ('EMODNET_HA', 'WEEKLY'),
            ('EFIS', 'MONTHLY'),
            ('GFW', 'DAILY')
        )) <> 6 THEN
        RAISE EXCEPTION 'one or more maritime source_freshness seeds are missing';
    END IF;
END
$$;

-- 0038: RIPE Atlas probe catalog and pending PeeringDB seed.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'infra_atlas_probe:probe_id,status_id,status_name,country_code,asn_v4,asn_v6,is_anchor,is_public,description,tags_json,prefix_v4,prefix_v6,first_connected,last_connected,total_uptime,geom,precision,fetched_at,last_seen_at,active'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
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
          AND f_table_name = 'infra_atlas_probe'
          AND f_geometry_column = 'geom'
          AND srid = 4326
          AND upper(type) = 'POINT'
    ) THEN
        RAISE EXCEPTION 'missing geometry(Point,4326) column public.infra_atlas_probe.geom';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'infra_atlas_probe'
          AND column_name = 'precision'
          AND is_nullable = 'NO'
          AND column_default = '''obfuscated''::text'
    ) THEN
        RAISE EXCEPTION 'infra_atlas_probe.precision must default to obfuscated';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'infra_atlas_probe'
          AND column_name = 'active'
          AND is_nullable = 'NO'
          AND column_default = 'true'
    ) THEN
        RAISE EXCEPTION 'infra_atlas_probe.active must default to true';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'infra_atlas_probe:infra_atlas_probe_geom_idx:gist:geom',
        'infra_atlas_probe:infra_atlas_probe_status_name_idx:btree:status_name',
        'infra_atlas_probe:infra_atlas_probe_active_idx:btree:active',
        'infra_atlas_probe:infra_atlas_probe_asn_v4_idx:btree:asn_v4'
    ];
    tbl text;
    idx text;
    method text;
    expected_cols text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        idx := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        expected_cols := substr(spec, length(tbl) + length(idx) + length(method) + 4);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 0, true)
                  LIKE '% USING ' || method || ' (' || expected_cols || ')'
        ) THEN
            RAISE EXCEPTION 'missing % index % on public.% (%)',
                method, idx, tbl, expected_cols;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'infra_atlas_probe:infra_atlas_probe_pkey:PRIMARY KEY (probe_id)'
    ];
    tbl text;
    con text;
    def text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        def := substr(spec, length(tbl) + length(con) + 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND pg_get_constraintdef(oid) = def
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %', tbl, con, def;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'infra_atlas_probe_precision_chk'
          AND conrelid = 'public.infra_atlas_probe'::regclass
          AND contype = 'c'
    ) THEN
        RAISE EXCEPTION 'missing CHECK constraint infra_atlas_probe.infra_atlas_probe_precision_chk';
    END IF;
END
$$;

DO $$
DECLARE
    seed record;
BEGIN
    FOR seed IN
        SELECT *
        FROM (VALUES
            (
                'RIPE_ATLAS', 'RIPE Atlas probes', 'GEOSPATIAL',
                'RIPE Atlas Service Terms v3.5', 'RIPE Atlas, RIPE NCC',
                true, 'FREE_NO_KEY', true,
                'https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/',
                'approved', 'DAILY', 3600, 4, 259200, 'HIGH'
            ),
            (
                'PEERINGDB', 'PeeringDB', 'NETWORK_INFRA',
                'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)',
                'PeeringDB', true, 'FREE_NO_KEY', true,
                'https://www.peeringdb.com/aup',
                'approved', 'DAILY', 3600, 20, 172800, 'HIGH'
            )
        ) AS e (
            key, name, category, license, attribution, enabled, auth_mode,
            key_free, terms_url, license_status, data_freshness,
            refresh_interval_secs, daily_budget, stale_after_secs, confidence
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM source_catalog s
            WHERE s.key = seed.key
              AND s.name = seed.name
              AND s.category = seed.category
              AND s.license IS NOT DISTINCT FROM seed.license
              AND s.attribution IS NOT DISTINCT FROM seed.attribution
              AND s.enabled = seed.enabled
              AND s.auth_mode = seed.auth_mode
              AND s.key_free = seed.key_free
              AND s.terms_url IS NOT DISTINCT FROM seed.terms_url
              AND s.license_status = seed.license_status
              AND s.data_freshness = seed.data_freshness
              AND s.refresh_interval_secs = seed.refresh_interval_secs
              AND s.daily_budget = seed.daily_budget
              AND s.stale_after_secs = seed.stale_after_secs
              AND s.confidence = seed.confidence
        ) THEN
            RAISE EXCEPTION 'C13a source seed % is incomplete', seed.key;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key = 'RIPE_ATLAS'
          AND privacy_review ILIKE '%non-commercial%'
          AND privacy_review ILIKE '%approximate%'
    ) THEN
        RAISE EXCEPTION 'RIPE Atlas privacy review must cover non-commercial use and approximate coordinates';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key = 'PEERINGDB'
          AND NOT consent_required
          AND privacy_review ILIKE '%niekomercyjny%'
          AND privacy_review ILIKE '%public.peeringdb.com%'
          AND privacy_review ILIKE '%Atrybucja PeeringDB%'
    ) THEN
        RAISE EXCEPTION 'PeeringDB privacy review must record the non-commercial AUP basis and allowlist';
    END IF;

    IF (SELECT count(*) FROM source_catalog WHERE key IN (
        'RIPE_ATLAS', 'PEERINGDB'
    )) <> 2 THEN
        RAISE EXCEPTION 'one or more C13a source seeds are missing';
    END IF;

    FOR seed IN
        SELECT *
        FROM (VALUES
            ('c13-atlas', 'RIPE_ATLAS', 'GEOSPATIAL', 'GEOSPATIAL',
             'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
             'https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500',
             '86400s', 50, true, true, false, NULL::text, 3650),
            ('c13-peeringdb', 'PEERINGDB', 'NETWORK_INFRA',
             'NETWORK_FACILITIES', 'FETCH_SYNC', 'HTTP_JSON', 'service',
             'interval', 'https://public.peeringdb.com/', '86400s', 51,
             true, true, false, NULL::text, NULL::int)
        ) AS e (
            worker, source_key, category, data_category, worker_kind,
            fetch_mode, deployment_kind, health_mode, endpoint, schedule,
            priority, enabled, needs_network, needs_secrets, secret_env_prefix,
            retention_days
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM worker_catalog w
            WHERE w.worker = seed.worker
              AND w.source_key = seed.source_key
              AND w.category = seed.category
              AND w.data_category = seed.data_category
              AND w.worker_kind = seed.worker_kind
              AND w.fetch_mode = seed.fetch_mode
              AND w.deployment_kind = seed.deployment_kind
              AND w.health_mode = seed.health_mode
              AND w.endpoint IS NOT DISTINCT FROM seed.endpoint
              AND w.schedule IS NOT DISTINCT FROM seed.schedule
              AND w.priority = seed.priority
              AND w.enabled = seed.enabled
              AND w.needs_network = seed.needs_network
              AND w.needs_secrets = seed.needs_secrets
              AND w.secret_env_prefix IS NOT DISTINCT FROM seed.secret_env_prefix
              AND w.retention_days IS NOT DISTINCT FROM seed.retention_days
        ) THEN
            RAISE EXCEPTION 'C13a worker seed % is incomplete', seed.worker;
        END IF;
    END LOOP;

    IF (SELECT count(*) FROM worker_catalog WHERE worker IN (
        'c13-atlas', 'c13-peeringdb'
    )) <> 2 THEN
        RAISE EXCEPTION 'one or more C13a worker seeds are missing';
    END IF;

    IF (SELECT count(*) FROM source_freshness WHERE
        (source_key, data_freshness) IN (
            ('RIPE_ATLAS', 'DAILY'),
            ('PEERINGDB', 'DAILY')
        )) <> 2 THEN
        RAISE EXCEPTION 'one or more C13a source_freshness seeds are missing';
    END IF;
END
$$;

-- 0039: OpenCelliD cell-site catalog and source/worker seeds.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'cell_sites:id,source_key,external_id,radio,mcc,mnc,lac,cid,pci_psc,location,range_m,samples,first_seen_at,updated_at,fetched_at,active,license,attribution,raw'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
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
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'cell_sites'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column public.cell_sites.location';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'cell_sites'
          AND column_name = 'active'
          AND is_nullable = 'NO'
          AND column_default = 'true'
    ) THEN
        RAISE EXCEPTION 'cell_sites.active must default to true';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'cell_sites'
          AND column_name = 'raw'
          AND is_nullable = 'NO'
          AND column_default = '''{}''::jsonb'
    ) THEN
        RAISE EXCEPTION 'cell_sites.raw must default to an empty jsonb object';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'cell_sites'
          AND column_name = 'fetched_at'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'cell_sites.fetched_at must be NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'cell_sites'
          AND column_name = 'license'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'cell_sites.license must be NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'cell_sites'
          AND column_name = 'attribution'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'cell_sites.attribution must be NOT NULL';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'cell_sites:cell_sites_location_gist:gist:location',
        'cell_sites:cell_sites_radio_mcc_mnc_idx:btree:radio, mcc, mnc',
        'cell_sites:cell_sites_active_idx:btree:active'
    ];
    tbl text;
    idx text;
    method text;
    expected_cols text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        idx := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        expected_cols := substr(spec, length(tbl) + length(idx) + length(method) + 4);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 0, true)
                  LIKE '% USING ' || method || ' (' || expected_cols || ')'
        ) THEN
            RAISE EXCEPTION 'missing % index % on public.% (%)',
                method, idx, tbl, expected_cols;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'cell_sites:cell_sites_pkey:PRIMARY KEY (id)',
        'cell_sites:cell_sites_source_external_uq:UNIQUE (source_key, external_id)',
        'cell_sites:cell_sites_source_key_fkey:FOREIGN KEY (source_key) REFERENCES source_catalog(key)'
    ];
    tbl text;
    con text;
    def text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        def := substr(spec, length(tbl) + length(con) + 3);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND pg_get_constraintdef(oid) = def
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %', tbl, con, def;
        END IF;
    END LOOP;
END
$$;

-- 0046: personal saved map views and user favorites.
DO $$
DECLARE
    tbl text;
    con text;
    specs text[] := ARRAY[
        'saved_map_views:saved_map_views_pkey:p',
        'saved_map_views:saved_map_views_name_chk:c',
        'saved_map_views:saved_map_views_query_len_chk:c',
        'saved_map_views:saved_map_views_user_id_fkey:f',
        'user_favorites:user_favorites_pkey:p',
        'user_favorites:user_favorites_type_chk:c',
        'user_favorites:user_favorites_key_chk:c',
        'user_favorites:user_favorites_user_id_fkey:f'
    ];
    spec text;
BEGIN
    FOREACH tbl IN ARRAY ARRAY['saved_map_views', 'user_favorites'] LOOP
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
    END LOOP;

    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = split_part(spec, ':', 3)::"char"
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'saved_map_views_user_id_fkey'
          AND conrelid = to_regclass('public.saved_map_views')
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'c'
    ) OR NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'user_favorites_user_id_fkey'
          AND conrelid = to_regclass('public.user_favorites')
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'c'
    ) THEN
        RAISE EXCEPTION 'saved view and favorite user foreign keys must cascade on delete';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'saved_map_views_user_name_lower_uq'
          AND tc.relname = 'saved_map_views'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisunique
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'user_id'
          AND pg_get_indexdef(i.indexrelid) LIKE '%lower%'
    ) THEN
        RAISE EXCEPTION 'missing unique index saved_map_views_user_name_lower_uq on (user_id, lower(name))';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'saved_map_views_user_idx'
          AND tc.relname = 'saved_map_views'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid) LIKE '%(user_id, created_at DESC)%'
    ) THEN
        RAISE EXCEPTION 'missing index saved_map_views_user_idx on (user_id, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'user_favorites_user_created_idx'
          AND tc.relname = 'user_favorites'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid) LIKE '%(user_id, created_at DESC)%'
    ) THEN
        RAISE EXCEPTION 'missing index user_favorites_user_created_idx on (user_id, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgname = 'saved_map_views_set_updated_at'
          AND t.tgrelid = to_regclass('public.saved_map_views')
          AND NOT t.tgisinternal
          AND t.tgfoid = 'public.set_updated_at()'::regprocedure
          AND (t.tgtype & 1) = 1
          AND (t.tgtype & 2) = 2
          AND (t.tgtype & 16) = 16
    ) THEN
        RAISE EXCEPTION 'missing BEFORE UPDATE trigger saved_map_views_set_updated_at on saved_map_views';
    END IF;
END
$$;

-- 0047: watchdog station and derived BTS site targets. Both columns are
-- nullable; station_id clears on station delete, bts_site_key has no foreign
-- key because bts_sites is rebuilt by the matcher, and the target check still
-- requires at least one filter alongside the new columns.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'watchdogs:station_id:uuid:YES',
        'watchdogs:bts_site_key:text:YES'
    ];
    tbl text;
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        expected_nullable := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = tbl
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'watchdogs.% must be % nullable=%', col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_station_id_fkey'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'f'
          AND confrelid = to_regclass('public.stations')
          AND confdeltype = 'n'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (station_id) REFERENCES stations(id)%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key watchdogs.station_id -> stations.id with ON DELETE SET NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_target_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%center_point IS NOT NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%teryt_code IS NOT NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%freq_min_hz IS NOT NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%station_id IS NOT NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%bts_site_key IS NOT NULL%'
    ) THEN
        RAISE EXCEPTION 'watchdogs_target_chk must accept center, TERYT, frequency, station, or BTS site targets';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'watchdogs_station_idx'
          AND tc.relname = 'watchdogs'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'station_id'
          AND pg_get_expr(i.indpred, i.indrelid) ILIKE '%station_id IS NOT NULL%'
    ) THEN
        RAISE EXCEPTION 'watchdogs_station_idx must be a partial index on (station_id) WHERE station_id IS NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'watchdogs_bts_site_idx'
          AND tc.relname = 'watchdogs'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'bts_site_key'
          AND pg_get_expr(i.indpred, i.indrelid) ILIKE '%bts_site_key IS NOT NULL%'
    ) THEN
        RAISE EXCEPTION 'watchdogs_bts_site_idx must be a partial index on (bts_site_key) WHERE bts_site_key IS NOT NULL';
    END IF;
END
$$;

-- 0048: watchdog quiet hours and daily digest schedule. Quiet start/end are a
-- paired nullable window of local minutes in Europe/Warsaw; digest settings
-- default to disabled / 08:00 and last_digest_at is nullable until the bot's
-- first due digest pass.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'watchdogs:quiet_hours_start_min:smallint:YES',
        'watchdogs:quiet_hours_end_min:smallint:YES',
        'watchdogs:quiet_hours_timezone:text:NO',
        'watchdogs:digest_enabled:boolean:NO',
        'watchdogs:digest_hour:smallint:NO',
        'watchdogs:last_digest_at:timestamp with time zone:YES'
    ];
    tbl text;
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        expected_nullable := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = tbl
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'watchdogs.% must be % nullable=%', col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'quiet_hours_timezone'
          AND column_default = '''Europe/Warsaw''::text'
    ) THEN
        RAISE EXCEPTION 'watchdogs.quiet_hours_timezone must default to Europe/Warsaw';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'digest_enabled'
          AND column_default = 'false'
    ) THEN
        RAISE EXCEPTION 'watchdogs.digest_enabled must default to false';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'digest_hour'
          AND column_default = '8'
    ) THEN
        RAISE EXCEPTION 'watchdogs.digest_hour must default to 8';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_quiet_pair_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%quiet_hours_start_min IS NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%quiet_hours_end_min IS NULL%'
    ) THEN
        RAISE EXCEPTION 'missing check constraint watchdogs_quiet_pair_chk';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_quiet_range_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%quiet_hours_start_min >= 0%'
          AND pg_get_constraintdef(oid) ILIKE '%quiet_hours_start_min <= 1439%'
          AND pg_get_constraintdef(oid) ILIKE '%quiet_hours_end_min >= 0%'
          AND pg_get_constraintdef(oid) ILIKE '%quiet_hours_end_min <= 1439%'
    ) THEN
        RAISE EXCEPTION 'missing check constraint watchdogs_quiet_range_chk';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_quiet_diff_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%quiet_hours_start_min <> quiet_hours_end_min%'
    ) THEN
        RAISE EXCEPTION 'missing check constraint watchdogs_quiet_diff_chk';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_quiet_tz_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%Europe/Warsaw%'
    ) THEN
        RAISE EXCEPTION 'missing check constraint watchdogs_quiet_tz_chk';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_digest_hour_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%digest_hour >= 0%'
          AND pg_get_constraintdef(oid) ILIKE '%digest_hour <= 23%'
    ) THEN
        RAISE EXCEPTION 'missing check constraint watchdogs_digest_hour_chk';
    END IF;
END
$$;

-- 0049: one rotating Atom feed token per user. Only the SHA-256 hex digest is
-- stored; the primary key is user_id, token_hash is a unique char(64), and
-- deleting a user cascades away the token.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'user_id:uuid:NO',
        'token_hash:character:NO',
        'created_at:timestamp with time zone:NO',
        'last_used_at:timestamp with time zone:YES'
    ];
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    IF to_regclass('public.watchdog_feed_tokens') IS NULL THEN
        RAISE EXCEPTION 'missing table watchdog_feed_tokens';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        expected_nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = 'watchdog_feed_tokens'
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'watchdog_feed_tokens.% must be % nullable=%',
                col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdog_feed_tokens'
          AND column_name = 'token_hash'
          AND character_maximum_length = 64
    ) THEN
        RAISE EXCEPTION 'watchdog_feed_tokens.token_hash must be char(64)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdog_feed_tokens_pkey'
          AND conrelid = to_regclass('public.watchdog_feed_tokens')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) ILIKE 'PRIMARY KEY (user_id)%'
    ) THEN
        RAISE EXCEPTION 'watchdog_feed_tokens must use user_id as its primary key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = to_regclass('public.watchdog_feed_tokens')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) ILIKE 'UNIQUE (token_hash)%'
    ) THEN
        RAISE EXCEPTION 'watchdog_feed_tokens.token_hash must be unique';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = to_regclass('public.watchdog_feed_tokens')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE%'
    ) THEN
        RAISE EXCEPTION 'watchdog_feed_tokens.user_id must reference users(id) with ON DELETE CASCADE';
    END IF;
END
$$;

-- 0050: WebPush subscriptions. One endpoint per user with browser keys and
-- delivery statistics; endpoint must be https, key lengths are bounded, and
-- deleting a user cascades away subscriptions.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'id:uuid:NO',
        'user_id:uuid:NO',
        'endpoint:text:NO',
        'p256dh:text:NO',
        'auth:text:NO',
        'user_agent:text:YES',
        'created_at:timestamp with time zone:NO',
        'last_success_at:timestamp with time zone:YES',
        'last_failure_at:timestamp with time zone:YES',
        'failure_count:integer:NO'
    ];
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    IF to_regclass('public.push_subscriptions') IS NULL THEN
        RAISE EXCEPTION 'missing table push_subscriptions';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        expected_nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = 'push_subscriptions'
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'push_subscriptions.% must be % nullable=%',
                col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'push_subscriptions'
          AND column_name = 'failure_count'
          AND column_default = '0'
    ) THEN
        RAISE EXCEPTION 'push_subscriptions.failure_count must default to 0';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'push_subscriptions_pkey'
          AND conrelid = to_regclass('public.push_subscriptions')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) ILIKE
              'PRIMARY KEY (id)%'
    ) THEN
        RAISE EXCEPTION 'push_subscriptions must use id as its primary key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'push_subscriptions_user_endpoint_uq'
          AND conrelid = to_regclass('public.push_subscriptions')
          AND contype = 'u'
          AND pg_get_constraintdef(oid) ILIKE 'UNIQUE (user_id, endpoint)%'
    ) THEN
        RAISE EXCEPTION 'push_subscriptions must be unique per (user_id, endpoint)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'push_subscriptions_endpoint_chk'
          AND conrelid = to_regclass('public.push_subscriptions')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%https://%'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(endpoint)%'
          AND pg_get_constraintdef(oid) ILIKE '%12%'
          AND pg_get_constraintdef(oid) ILIKE '%2048%'
    ) THEN
        RAISE EXCEPTION 'missing constraint push_subscriptions.push_subscriptions_endpoint_chk';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'push_subscriptions_keys_chk'
          AND conrelid = to_regclass('public.push_subscriptions')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(p256dh)%'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(auth)%'
    ) THEN
        RAISE EXCEPTION 'missing constraint push_subscriptions.push_subscriptions_keys_chk';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'push_subscriptions_failure_chk'
          AND conrelid = to_regclass('public.push_subscriptions')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%failure_count >= 0%'
    ) THEN
        RAISE EXCEPTION 'missing constraint push_subscriptions.push_subscriptions_failure_chk';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = to_regclass('public.push_subscriptions')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE%'
    ) THEN
        RAISE EXCEPTION 'push_subscriptions.user_id must reference users(id) with ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'push_subscriptions_user_idx'
          AND tc.relname = 'push_subscriptions'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'user_id'
    ) THEN
        RAISE EXCEPTION 'push_subscriptions_user_idx must be an index on (user_id)';
    END IF;
END
$$;

DO $$
DECLARE
    seed record;
    expected_attribution text := 'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.';
BEGIN
    FOR seed IN
        SELECT *
        FROM (VALUES
            (
                'OPENCELLID', 'OpenCelliD cell sites', 'CELLULAR',
                'CC BY-SA 4.0', expected_attribution,
                true, 'FREE_ACCOUNT', false, 'OPENCELLID_API_KEY',
                'https://opencellid.org/downloads.php',
                'approved', 'DAILY', 3600, 2, 172800, 'MEDIUM'
            )
        ) AS e (
            key, name, category, license, attribution, enabled, auth_mode,
            key_free, api_key_env, terms_url, license_status, data_freshness,
            refresh_interval_secs, daily_budget, stale_after_secs, confidence
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM source_catalog s
            WHERE s.key = seed.key
              AND s.name = seed.name
              AND s.category = seed.category
              AND s.license IS NOT DISTINCT FROM seed.license
              AND s.attribution IS NOT DISTINCT FROM seed.attribution
              AND s.enabled = seed.enabled
              AND s.auth_mode = seed.auth_mode
              AND s.key_free = seed.key_free
              AND s.api_key_env IS NOT DISTINCT FROM seed.api_key_env
              AND s.terms_url IS NOT DISTINCT FROM seed.terms_url
              AND s.license_status = seed.license_status
              AND s.data_freshness = seed.data_freshness
              AND s.refresh_interval_secs = seed.refresh_interval_secs
              AND s.daily_budget = seed.daily_budget
              AND s.stale_after_secs = seed.stale_after_secs
              AND s.confidence = seed.confidence
        ) THEN
            RAISE EXCEPTION 'C14a source seed % is incomplete', seed.key;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM source_catalog
        WHERE key = 'OPENCELLID'
          AND privacy_review ILIKE '%personal data%'
          AND privacy_review ILIKE '%estimated%'
          AND privacy_review ILIKE '%ShareAlike%'
    ) THEN
        RAISE EXCEPTION 'OpenCelliD privacy review must cover estimated positions, personal data, and ShareAlike';
    END IF;

    IF (SELECT count(*) FROM source_catalog WHERE category = 'CELLULAR') <> 1 THEN
        RAISE EXCEPTION 'exactly one CELLULAR source must be seeded';
    END IF;

    FOR seed IN
        SELECT *
        FROM (VALUES
            ('opencellid', 'OPENCELLID', 'CELLULAR', 'CELL_SITES',
             'BATCH_INGEST', 'HTTP_ZIP', 'service', 'interval',
             'https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz',
             '86400s', 50, true, true, true, 'OPENCELLID_', 730)
        ) AS e (
            worker, source_key, category, data_category, worker_kind,
            fetch_mode, deployment_kind, health_mode, endpoint, schedule,
            priority, enabled, needs_network, needs_secrets, secret_env_prefix,
            retention_days
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM worker_catalog w
            WHERE w.worker = seed.worker
              AND w.source_key = seed.source_key
              AND w.category = seed.category
              AND w.data_category = seed.data_category
              AND w.worker_kind = seed.worker_kind
              AND w.fetch_mode = seed.fetch_mode
              AND w.deployment_kind = seed.deployment_kind
              AND w.health_mode = seed.health_mode
              AND w.endpoint IS NOT DISTINCT FROM seed.endpoint
              AND w.schedule IS NOT DISTINCT FROM seed.schedule
              AND w.priority = seed.priority
              AND w.enabled = seed.enabled
              AND w.needs_network = seed.needs_network
              AND w.needs_secrets = seed.needs_secrets
              AND w.secret_env_prefix IS NOT DISTINCT FROM seed.secret_env_prefix
              AND w.retention_days IS NOT DISTINCT FROM seed.retention_days
        ) THEN
            RAISE EXCEPTION 'C14a worker seed % is incomplete', seed.worker;
        END IF;
    END LOOP;

    IF (SELECT count(*) FROM worker_catalog WHERE data_category = 'CELL_SITES') <> 1 THEN
        RAISE EXCEPTION 'exactly one CELL_SITES worker must be seeded';
    END IF;

    IF (SELECT count(*) FROM source_freshness WHERE
        (source_key, data_freshness) IN (('OPENCELLID', 'DAILY'))) <> 1 THEN
        RAISE EXCEPTION 'the C14a source_freshness seed is missing';
    END IF;
END
$$;

-- 0040-0045: derived BTS canonical tables, admin operator aliases, admin match
-- overrides, the append-only site-event log, matcher role, and seeds. The
-- 0045 time-analytics indexes are asserted with their key order below.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'bts_sites:site_key,operator_key,location,location_precision,match_state,confidence,match_method,refreshed_at,first_seen_at,last_seen_at,created_at,updated_at',
        'bts_site_members:id,site_key,source_key,network_site_id,cell_site_id,confidence,match_method,created_at',
        'bts_site_aliases:alias_key,site_key,reason,created_at',
        'bts_operator_mnc_aliases:mcc,mnc,operator_key,operator_name,source_key,is_active,created_by,created_at,updated_at',
        'bts_match_overrides:id,cell_site_id,action,target_site_key,reason,created_by,created_at,revoked_at,revoked_by',
        'bts_site_events:id,event_type,site_key,operator_key,match_state,confidence,location,match_method,summary,created_at'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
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
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'bts_sites'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column public.bts_sites.location';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM geography_columns
        WHERE f_table_schema = 'public'
          AND f_table_name = 'bts_site_events'
          AND f_geography_column = 'location'
          AND srid = 4326
          AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column public.bts_site_events.location';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_sites'
          AND column_name = 'created_at'
          AND is_nullable = 'NO'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'bts_sites.created_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_sites'
          AND column_name = 'updated_at'
          AND is_nullable = 'NO'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'bts_sites.updated_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_sites'
          AND column_name = 'match_method'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_sites.match_method must be nullable';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_site_aliases'
          AND column_name = 'created_at'
          AND is_nullable = 'NO'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'bts_site_aliases.created_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_operator_mnc_aliases'
          AND column_name = 'mcc'
          AND data_type = 'smallint'
          AND is_nullable = 'NO'
          AND column_default = '260'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases.mcc must be smallint NOT NULL DEFAULT 260';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_operator_mnc_aliases'
          AND column_name = 'source_key'
          AND data_type = 'text'
          AND is_nullable = 'NO'
          AND column_default = '''ADMIN''::text'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases.source_key must be text NOT NULL DEFAULT ''ADMIN''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_operator_mnc_aliases'
          AND column_name = 'is_active'
          AND data_type = 'boolean'
          AND is_nullable = 'NO'
          AND column_default = 'true'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases.is_active must be boolean NOT NULL DEFAULT true';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_operator_mnc_aliases'
          AND column_name = 'created_by'
          AND data_type = 'uuid'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases.created_by must be a nullable uuid';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_operator_mnc_aliases'
          AND column_name = 'created_at'
          AND is_nullable = 'NO'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases.created_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_operator_mnc_aliases'
          AND column_name = 'updated_at'
          AND is_nullable = 'NO'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases.updated_at must default to now()';
    END IF;
END
$$;

-- 0043: the match override table keeps one active decision per cell, a
-- NOT NULL reason, audit identities for create and revoke, and a
-- revoke-as-soft-delete shape.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'cell_site_id'
          AND data_type = 'bigint'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.cell_site_id must be bigint NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'action'
          AND data_type = 'text'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.action must be text NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'target_site_key'
          AND data_type = 'text'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.target_site_key must be nullable text';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'reason'
          AND data_type = 'text'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.reason must be text NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'created_by'
          AND data_type = 'uuid'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.created_by must be a nullable uuid';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'created_at'
          AND is_nullable = 'NO'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.created_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'revoked_at'
          AND data_type = 'timestamp with time zone'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.revoked_at must be a nullable timestamptz';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_match_overrides'
          AND column_name = 'revoked_by'
          AND data_type = 'uuid'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.revoked_by must be a nullable uuid';
    END IF;
END
$$;

-- 0044: the BTS site-event log. `summary` is a sanitized JSONB object, not a
-- raw source payload, and the event log carries no FK to the rebuilt layer.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_site_events'
          AND column_name = 'confidence'
          AND data_type = 'smallint'
          AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'bts_site_events.confidence must be smallint NOT NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_site_events'
          AND column_name = 'location'
          AND udt_name = 'geography'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_site_events.location must be a nullable geography';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_site_events'
          AND column_name = 'match_method'
          AND data_type = 'text'
          AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'bts_site_events.match_method must be nullable text';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_site_events'
          AND column_name = 'summary'
          AND data_type = 'jsonb'
          AND is_nullable = 'NO'
          AND column_default = '''{}''::jsonb'
    ) THEN
        RAISE EXCEPTION 'bts_site_events.summary must be jsonb NOT NULL DEFAULT ''{}''::jsonb';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'bts_site_events'
          AND column_name = 'created_at'
          AND data_type = 'timestamp with time zone'
          AND is_nullable = 'NO'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'bts_site_events.created_at must default to now()';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'bts_sites:bts_sites_location_gist:gist:location',
        'bts_site_events:bts_site_events_created_at_idx:btree:created_at',
        'bts_site_events:bts_site_events_site_key_idx:btree:site_key, id DESC',
        'bts_sites:bts_sites_match_state_idx:btree:match_state',
        'bts_sites:bts_sites_operator_key_idx:btree:operator_key',
        'bts_site_members:bts_site_members_site_key_idx:btree:site_key',
        'bts_site_aliases:bts_site_aliases_site_key_idx:btree:site_key'
    ];
    tbl text;
    idx text;
    method text;
    expected_cols text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        idx := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        expected_cols := substr(spec, length(tbl) + length(idx) + length(method) + 4);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 0, true)
                  LIKE '% USING ' || method || ' (' || expected_cols || ')'
        ) THEN
            RAISE EXCEPTION 'missing % index % on public.% (%)',
                method, idx, tbl, expected_cols;
        END IF;
    END LOOP;

    -- The change stream is read in id order per site; pin the descending
    -- second key explicitly because pg_get_indexdef omits ASC but not DESC.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        JOIN pg_am am ON am.oid = ic.relam
        WHERE ic.relname = 'bts_site_events_site_key_idx'
          AND tc.relname = 'bts_site_events'
          AND tc.relnamespace = 'public'::regnamespace
          AND am.amname = 'btree'
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'site_key'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'id'
          AND pg_get_indexdef(i.indexrelid) LIKE '%id DESC%'
    ) THEN
        RAISE EXCEPTION 'bts_site_events_site_key_idx must be (site_key, id DESC)';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'bts_site_members_network_uq'
          AND tc.relname = 'bts_site_members'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisunique
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'network_site_id'
          AND regexp_replace(
                  pg_get_expr(i.indpred, i.indrelid), '\s+', ' ', 'g'
              ) = '(source_key = ''UKE''::text)'
    ) THEN
        RAISE EXCEPTION 'bts_site_members_network_uq must be a partial unique index on (network_site_id) WHERE source_key = ''UKE''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'bts_site_members_cell_uq'
          AND tc.relname = 'bts_site_members'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisunique
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'cell_site_id'
          AND regexp_replace(
                  pg_get_expr(i.indpred, i.indrelid), '\s+', ' ', 'g'
              ) = '(source_key = ''OPENCELLID''::text)'
    ) THEN
        RAISE EXCEPTION 'bts_site_members_cell_uq must be a partial unique index on (cell_site_id) WHERE source_key = ''OPENCELLID''';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'bts_sites:bts_sites_pkey:p',
        'bts_sites:bts_sites_match_state_chk:c',
        'bts_sites:bts_sites_location_precision_chk:c',
        'bts_sites:bts_sites_confidence_chk:c',
        'bts_site_members:bts_site_members_pkey:p',
        'bts_site_members:bts_site_members_identity_chk:c',
        'bts_site_members:bts_site_members_source_chk:c',
        'bts_site_members:bts_site_members_confidence_chk:c',
        'bts_site_members:bts_site_members_site_key_fkey:f',
        'bts_site_members:bts_site_members_network_site_id_fkey:f',
        'bts_site_members:bts_site_members_cell_site_id_fkey:f',
        'bts_site_aliases:bts_site_aliases_pkey:p',
        'bts_site_aliases:bts_site_aliases_not_self_chk:c',
        'bts_operator_mnc_aliases:bts_operator_mnc_aliases_pkey:p',
        'bts_operator_mnc_aliases:bts_operator_mnc_aliases_operator_chk:c',
        'bts_operator_mnc_aliases:bts_operator_mnc_aliases_created_by_fkey:f',
        'bts_match_overrides:bts_match_overrides_pkey:p',
        'bts_match_overrides:bts_match_overrides_action_chk:c',
        'bts_match_overrides:bts_match_overrides_target_chk:c',
        'bts_match_overrides:bts_match_overrides_cell_site_id_fkey:f',
        'bts_match_overrides:bts_match_overrides_created_by_fkey:f',
        'bts_match_overrides:bts_match_overrides_revoked_by_fkey:f',
        'bts_site_events:bts_site_events_pkey:p',
        'bts_site_events:bts_site_events_event_type_chk:c',
        'bts_site_events:bts_site_events_match_state_chk:c',
        'bts_site_events:bts_site_events_confidence_chk:c',
        'bts_site_events:bts_site_events_site_key_chk:c',
        'bts_site_events:bts_site_events_summary_object_chk:c'
    ];
    tbl text;
    con text;
    con_type "char";
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        con_type := split_part(spec, ':', 3)::"char";
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = con_type
        ) THEN
            RAISE EXCEPTION 'missing constraint %.% of type %', tbl, con, con_type;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_site_members_site_key_fkey'
          AND confdeltype = 'c'
    ) OR NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_site_members_network_site_id_fkey'
          AND confdeltype = 'c'
    ) OR NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_site_members_cell_site_id_fkey'
          AND confdeltype = 'c'
    ) THEN
        RAISE EXCEPTION 'bts_site_members foreign keys must all cascade on delete';
    END IF;

    -- `bts_site_aliases` is a logical reference only. A foreign key (even
    -- without cascade) would block the matcher's full `bts_sites` rebuild.
    IF EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = to_regclass('public.bts_site_aliases')
          AND contype = 'f'
    ) THEN
        RAISE EXCEPTION 'bts_site_aliases must not have a foreign key to bts_sites';
    END IF;

    -- D12: one alias per (mcc, mnc), exactly the four verified operator keys,
    -- and a user delete must only null the audit identity.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_operator_mnc_aliases_pkey'
          AND conrelid = to_regclass('public.bts_operator_mnc_aliases')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (mcc, mnc)'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases_pkey must be PRIMARY KEY (mcc, mnc)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'bts_operator_mnc_aliases_operator_chk'
          AND c.conrelid = to_regclass('public.bts_operator_mnc_aliases')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(
                  pg_get_constraintdef(c.oid), '''([a-z-]+)''', 'g'
              ) AS m
          ) = ARRAY['orange', 'play', 'plus', 't-mobile']
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases_operator_chk must allow exactly orange, play, plus, and t-mobile';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_operator_mnc_aliases_created_by_fkey'
          AND conrelid = to_regclass('public.bts_operator_mnc_aliases')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'n'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (created_by) REFERENCES users(id)%'
    ) THEN
        RAISE EXCEPTION 'bts_operator_mnc_aliases.created_by must reference users(id) ON DELETE SET NULL';
    END IF;

    -- D01: MATCH requires a target, LEAVE_CELL_ONLY forbids one, the cell FK
    -- cascades, the audit FKs null out, and `target_site_key` has no FK to
    -- the rebuilt `bts_sites` layer.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_match_overrides_action_chk'
          AND conrelid = to_regclass('public.bts_match_overrides')
          AND contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(
                  pg_get_constraintdef(oid), '''([A-Z_]+)''', 'g'
              ) AS m
          ) = ARRAY['LEAVE_CELL_ONLY', 'MATCH']
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides_action_chk must allow exactly MATCH and LEAVE_CELL_ONLY';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_match_overrides_target_chk'
          AND conrelid = to_regclass('public.bts_match_overrides')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%target_site_key IS NOT NULL%'
          AND pg_get_constraintdef(oid) LIKE '%target_site_key IS NULL%'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides_target_chk must tie the target to the MATCH action';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_match_overrides_cell_site_id_fkey'
          AND conrelid = to_regclass('public.bts_match_overrides')
          AND contype = 'f'
          AND confrelid = to_regclass('public.cell_sites')
          AND confdeltype = 'c'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides.cell_site_id must reference cell_sites(id) ON DELETE CASCADE';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_match_overrides_created_by_fkey'
          AND conrelid = to_regclass('public.bts_match_overrides')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'n'
    ) OR NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'bts_match_overrides_revoked_by_fkey'
          AND conrelid = to_regclass('public.bts_match_overrides')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'n'
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides audit columns must reference users(id) ON DELETE SET NULL';
    END IF;

    IF EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = to_regclass('public.bts_match_overrides')
          AND contype = 'f'
          AND confrelid = to_regclass('public.bts_sites')
    ) THEN
        RAISE EXCEPTION 'bts_match_overrides must not have a foreign key to bts_sites';
    END IF;

    -- 0044: the event log is the historical stream, so it must not reference
    -- the rebuilt derived tables. Its closed label sets are part of the
    -- watchdog contract; compare the sorted label set for dump stability.
    IF EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conrelid = to_regclass('public.bts_site_events')
          AND contype = 'f'
          AND confrelid IN (
              to_regclass('public.bts_sites'),
              to_regclass('public.bts_site_members')
          )
    ) THEN
        RAISE EXCEPTION 'bts_site_events must not have a foreign key to the rebuilt bts layer';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'bts_site_events_event_type_chk'
          AND c.conrelid = to_regclass('public.bts_site_events')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z_]+)''', 'g') AS m
          ) = ARRAY['BTS_CHANGED', 'BTS_EXPIRED', 'BTS_MATCH_CHANGED', 'BTS_NEW']
    ) THEN
        RAISE EXCEPTION 'bts_site_events_event_type_chk must allow exactly BTS_NEW, BTS_CHANGED, BTS_MATCH_CHANGED, and BTS_EXPIRED';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'bts_site_events_match_state_chk'
          AND c.conrelid = to_regclass('public.bts_site_events')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z_]+)''', 'g') AS m
          ) = ARRAY['AMBIGUOUS', 'MATCHED', 'OPENCELLID_ONLY', 'UKE_ONLY']
    ) THEN
        RAISE EXCEPTION 'bts_site_events_match_state_chk must allow exactly MATCHED, UKE_ONLY, OPENCELLID_ONLY, and AMBIGUOUS';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'bts_match_overrides_active_cell_uq'
          AND tc.relname = 'bts_match_overrides'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisunique
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'cell_site_id'
          AND regexp_replace(
                  pg_get_expr(i.indpred, i.indrelid), '\s+', ' ', 'g'
              ) = '(revoked_at IS NULL)'
    ) THEN
        RAISE EXCEPTION 'missing the active-cell partial unique index bts_match_overrides_active_cell_uq';
    END IF;

    -- 0045: time-analytics read-path indexes must keep the column order the
    -- changes feed and snapshot diff queries rely on.
    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'station_state_history_snapshot_station_idx'
          AND tc.relname = 'station_state_history'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'snapshot_date'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'station_id'
    ) THEN
        RAISE EXCEPTION 'station_state_history_snapshot_station_idx must be (snapshot_date, station_id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'station_channel_state_history_snapshot_station_idx'
          AND tc.relname = 'station_channel_state_history'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'snapshot_date'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'station_id'
    ) THEN
        RAISE EXCEPTION 'station_channel_state_history_snapshot_station_idx must be (snapshot_date, station_id)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'station_history_snapshot_date_idx'
          AND tc.relname = 'station_history'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'snapshot_date'
          AND pg_get_indexdef(i.indexrelid) NOT LIKE '%DESC%'
    ) THEN
        RAISE EXCEPTION 'station_history_snapshot_date_idx must be ascending (snapshot_date)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'bts_site_events_created_id_idx'
          AND tc.relname = 'bts_site_events'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid) LIKE '%(created_at DESC, id DESC)%'
    ) THEN
        RAISE EXCEPTION 'bts_site_events_created_id_idx must be (created_at DESC, id DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'bts_site_events_type_created_idx'
          AND tc.relname = 'bts_site_events'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND pg_get_indexdef(i.indexrelid) LIKE '%(event_type, created_at DESC, id DESC)%'
    ) THEN
        RAISE EXCEPTION 'bts_site_events_type_created_idx must be (event_type, created_at DESC, id DESC)';
    END IF;
END
$$;

DO $$
DECLARE
    seed record;
    expected_attribution text := 'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.';
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM source_catalog s
        WHERE s.key = 'BTS_MATCH'
          AND s.name = 'Derived BTS sites'
          AND s.category = 'DERIVED'
          AND s.license = 'CC BY-SA 4.0'
          AND s.attribution = expected_attribution
          AND s.enabled
          AND s.auth_mode = 'NO_API'
          AND s.key_free
          AND s.api_key_env IS NULL
          AND s.terms_url IS NULL
          AND s.license_status = 'approved'
          AND s.data_freshness = 'HOURLY'
          AND s.refresh_interval_secs = 3600
          AND s.daily_budget IS NULL
          AND s.stale_after_secs = 7200
          AND s.confidence = 'HIGH'
          AND s.acquisition_mode = 'AUTO_BULK'
          AND s.privacy_review =
              'Derived from public UKE permits and CC BY-SA 4.0 OpenCelliD observations; no personal data; cell positions are estimates.'
    ) THEN
        RAISE EXCEPTION 'the BTS_MATCH source seed is incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM worker_catalog w
        WHERE w.worker = 'bts-matcher'
          AND w.source_key = 'BTS_MATCH'
          AND w.category = 'DERIVED'
          AND w.data_category = 'NETWORK_SITES'
          AND w.worker_kind = 'DERIVED'
          AND w.fetch_mode = 'DATABASE'
          AND w.deployment_kind = 'service'
          AND w.health_mode = 'interval'
          AND w.endpoint IS NULL
          AND w.schedule = '3600s'
          AND w.priority = 80
          AND w.enabled
          AND NOT w.needs_network
          AND NOT w.needs_secrets
          AND w.secret_env_prefix IS NULL
          AND w.retention_days IS NULL
    ) THEN
        RAISE EXCEPTION 'the bts-matcher worker seed is incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM source_freshness
        WHERE source_key = 'BTS_MATCH' AND data_freshness = 'HOURLY'
    ) THEN
        RAISE EXCEPTION 'the BTS_MATCH source_freshness seed is missing';
    END IF;

    IF (SELECT count(*) FROM source_catalog) <> 116 THEN
        RAISE EXCEPTION 'expected 116 source_catalog rows (54 plus 62 W7/archive seeds), found %',
            (SELECT count(*) FROM source_catalog);
    END IF;

    IF (SELECT count(*) FROM worker_catalog) <> 45 THEN
        RAISE EXCEPTION 'expected 45 worker_catalog rows (40 plus 5 W7 workers), found %',
            (SELECT count(*) FROM worker_catalog);
    END IF;
END
$$;

-- 0051: real-time alert NOTIFY trigger. The function is SECURITY INVOKER,
-- emits only the public alert envelope on rf_alert_events, and the two
-- AFTER triggers cover inserts and status changes on alert_events.
DO $$
DECLARE
    fn_oid oid := to_regprocedure('public.notify_alert_event()');
    fn_def text;
    status_attnum smallint;
    expected_literals text[] := ARRAY[
        'created_at', 'entity_id', 'entity_type', 'event_type', 'id',
        'rf_alert_events', 'status', 'title', 'user_id', 'watchdog_id'
    ];
    expected_new_columns text[] := ARRAY[
        'created_at', 'entity_id', 'entity_type', 'event_type', 'id',
        'status', 'title', 'user_id', 'watchdog_id'
    ];
    actual_literals text[];
    actual_new_columns text[];
BEGIN
    IF fn_oid IS NULL THEN
        RAISE EXCEPTION 'missing function notify_alert_event()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE p.oid = fn_oid
          AND n.nspname = 'public'
          AND p.prorettype = 'trigger'::regtype
          AND NOT p.prosecdef
    ) THEN
        RAISE EXCEPTION 'notify_alert_event() must be a SECURITY INVOKER trigger function';
    END IF;

    fn_def := pg_get_functiondef(fn_oid);
    IF fn_def NOT LIKE '%pg_notify%'
       OR fn_def NOT LIKE '%json_build_object%'
       OR fn_def NOT LIKE '%rf_alert_events%'
       OR fn_def NOT LIKE '%NEW.user_id%'
       OR fn_def NOT LIKE '%NEW.watchdog_id%'
       OR fn_def NOT LIKE '%NEW.entity_id%'
       OR fn_def NOT LIKE '%NEW.created_at%'
    THEN
        RAISE EXCEPTION 'notify_alert_event() must publish the public alert envelope on rf_alert_events';
    END IF;
    IF fn_def ~* '(NEW\.(body|payload|dedupe_key)|target_endpoint)' THEN
        RAISE EXCEPTION 'notify_alert_event() must not copy body, payload, dedupe_key, or endpoint data';
    END IF;

    -- Exact key/column allowlist: reject any extra JSON key or extra NEW
    -- column reference beyond the 9 public envelope fields plus the channel.
    SELECT COALESCE(array_agg(match[1] ORDER BY match[1]), ARRAY[]::text[])
    INTO actual_literals
    FROM regexp_matches(fn_def, '''([A-Za-z_][A-Za-z0-9_]*)''', 'g') AS match;
    IF actual_literals <> expected_literals THEN
        RAISE EXCEPTION 'notify_alert_event() literals must be exactly %, found %',
            expected_literals, actual_literals;
    END IF;

    SELECT COALESCE(array_agg(DISTINCT match[1] ORDER BY match[1]), ARRAY[]::text[])
    INTO actual_new_columns
    FROM regexp_matches(fn_def, 'NEW\.([a-z_][a-z0-9_]*)', 'g') AS match;
    IF actual_new_columns <> expected_new_columns THEN
        RAISE EXCEPTION 'notify_alert_event() may read only the public alert columns %, found %',
            expected_new_columns, actual_new_columns;
    END IF;

    IF fn_def !~* 'left\s*\(\s*NEW\.entity_id\s*,\s*128\s*\)' THEN
        RAISE EXCEPTION 'notify_alert_event() must bound entity_id with left(NEW.entity_id, 128)';
    END IF;
    IF fn_def !~* 'left\s*\(\s*NEW\.title\s*,\s*512\s*\)' THEN
        RAISE EXCEPTION 'notify_alert_event() must bound title with left(NEW.title, 512)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgname = 'alert_events_notify_insert'
          AND t.tgrelid = to_regclass('public.alert_events')
          AND NOT t.tgisinternal
          AND t.tgfoid = fn_oid
          AND (t.tgtype & 1) = 1   -- FOR EACH ROW
          AND (t.tgtype & 2) = 0   -- AFTER
          AND (t.tgtype & 4) = 4   -- INSERT
          AND t.tgattr = ''::int2vector
    ) THEN
        RAISE EXCEPTION 'missing AFTER INSERT trigger alert_events_notify_insert on public.alert_events';
    END IF;

    SELECT attnum::smallint INTO status_attnum
    FROM pg_attribute
    WHERE attrelid = to_regclass('public.alert_events')
      AND attname = 'status'
      AND NOT attisdropped;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgname = 'alert_events_notify_update'
          AND t.tgrelid = to_regclass('public.alert_events')
          AND NOT t.tgisinternal
          AND t.tgfoid = fn_oid
          AND (t.tgtype & 1) = 1   -- FOR EACH ROW
          AND (t.tgtype & 2) = 0   -- AFTER
          AND (t.tgtype & 16) = 16 -- UPDATE
          AND t.tgattr IS NOT NULL
          AND t.tgattr::text = status_attnum::text
    ) THEN
        RAISE EXCEPTION 'missing AFTER UPDATE OF status trigger alert_events_notify_update on public.alert_events';
    END IF;

    -- Reject extra notify triggers anywhere (including duplicates on
    -- alert_events or triggers on other tables) firing notify_alert_event(),
    -- and extra trigger objects on alert_events beyond the two notify ones.
    IF (SELECT count(*)
        FROM pg_trigger t
        WHERE NOT t.tgisinternal AND t.tgfoid = fn_oid) <> 2
       OR EXISTS (
           SELECT 1
           FROM pg_trigger t
           WHERE NOT t.tgisinternal
             AND t.tgfoid = fn_oid
             AND (t.tgrelid <> to_regclass('public.alert_events')
                  OR t.tgname NOT IN (
                      'alert_events_notify_insert',
                      'alert_events_notify_update'
                  ))
       )
       OR (SELECT count(*)
           FROM pg_trigger t
           WHERE t.tgrelid = to_regclass('public.alert_events')
             AND NOT t.tgisinternal) <> 2
       OR EXISTS (
           SELECT 1
           FROM pg_trigger t
           WHERE t.tgrelid = to_regclass('public.alert_events')
             AND NOT t.tgisinternal
             AND t.tgname NOT IN (
                 'alert_events_notify_insert',
                 'alert_events_notify_update'
             )
       ) THEN
        RAISE EXCEPTION 'notify_alert_event() must be used only by the two notify triggers on public.alert_events';
    END IF;
END
$$;

-- 0059 watchdog test-alert queue helper. `rf_api` keeps only SELECT plus
-- column-level UPDATE on alert_events (migration 0054), so the test-alert
-- route calls this narrow SECURITY DEFINER function instead of inserting
-- directly. It must pin search_path, insert the fixed TEST/TEST/PENDING row
-- shape, and remain executable only by rf_api (role grants are asserted by
-- scripts/check-db-roles.sh).
DO $$
DECLARE
    fn_oid oid := to_regprocedure(
        'public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)'
    );
    fn_def text;
BEGIN
    IF fn_oid IS NULL THEN
        RAISE EXCEPTION 'missing function public.queue_watchdog_test_alert(uuid, uuid, text, text, text, text)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE p.oid = fn_oid
          AND n.nspname = 'public'
          AND p.prorettype = 'uuid'::regtype
          AND p.prosecdef
    ) THEN
        RAISE EXCEPTION 'queue_watchdog_test_alert(...) must be a SECURITY DEFINER function returning uuid';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_proc p
        WHERE p.oid = fn_oid
          AND p.proconfig IS NOT NULL
          AND EXISTS (
              SELECT 1
              FROM unnest(p.proconfig) AS cfg
              WHERE cfg ~ '^search_path='
                AND replace(replace(replace(cfg, ' ', ''), '"', ''), '''', '') =
                    'search_path=public,pg_temp'
          )
    ) THEN
        RAISE EXCEPTION 'queue_watchdog_test_alert(...) must SET search_path = public, pg_temp';
    END IF;

    fn_def := pg_get_functiondef(fn_oid);
    IF fn_def NOT ILIKE '%INSERT INTO public.alert_events%' THEN
        RAISE EXCEPTION 'queue_watchdog_test_alert(...) must insert into public.alert_events';
    END IF;
    IF fn_def !~ $re$'TEST'\s*,\s*'TEST'$re$ THEN
        RAISE EXCEPTION 'queue_watchdog_test_alert(...) must insert fixed event_type and entity_type TEST values';
    END IF;
    IF fn_def !~ $re$'PENDING'$re$ THEN
        RAISE EXCEPTION 'queue_watchdog_test_alert(...) must insert fixed status PENDING';
    END IF;
END
$$;

-- 0052: append-only admin audit log. `detail` is a JSON object (never secrets
-- or raw request bodies), `outcome` is the three-value enum, action/actor are
-- bounded, actor deletion only nulls the FK, and the read-path indexes match
-- the API sort/filter columns.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'id:bigint:NO',
        'actor_user_id:uuid:YES',
        'actor_username:text:NO',
        'action:text:NO',
        'target_type:text:NO',
        'target_id:text:YES',
        'outcome:text:NO',
        'detail:jsonb:NO',
        'source_ip:inet:YES',
        'created_at:timestamp with time zone:NO'
    ];
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    IF to_regclass('public.admin_audit_log') IS NULL THEN
        RAISE EXCEPTION 'missing table admin_audit_log';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        expected_nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = 'admin_audit_log'
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'admin_audit_log.% must be % nullable=%',
                col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'admin_audit_log'
          AND column_name = 'id'
          AND column_default = 'nextval(''admin_audit_log_id_seq''::regclass)'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log.id must default to admin_audit_log_id_seq';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'admin_audit_log'
          AND column_name = 'detail'
          AND column_default = '''{}''::jsonb'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log.detail must default to ''{}''::jsonb';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'admin_audit_log'
          AND column_name = 'created_at'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log.created_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'admin_audit_log_pkey'
          AND conrelid = to_regclass('public.admin_audit_log')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (id)'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log must use id as its primary key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'admin_audit_log_outcome_chk'
          AND c.conrelid = to_regclass('public.admin_audit_log')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z_]+)''', 'g') AS m
          ) = ARRAY['DENIED', 'ERROR', 'SUCCESS']
    ) THEN
        RAISE EXCEPTION 'admin_audit_log_outcome_chk must allow exactly SUCCESS, DENIED, and ERROR';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'admin_audit_log_detail_object_chk'
          AND conrelid = to_regclass('public.admin_audit_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%jsonb_typeof(detail)%'
          AND pg_get_constraintdef(oid) ILIKE '%object%'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log_detail_object_chk must require a JSON object';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'admin_audit_log_action_chk'
          AND conrelid = to_regclass('public.admin_audit_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(action)%'
          AND pg_get_constraintdef(oid) ILIKE '%120%'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log_action_chk must bound action to 120 characters';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'admin_audit_log_actor_chk'
          AND conrelid = to_regclass('public.admin_audit_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(actor_username)%'
          AND pg_get_constraintdef(oid) ILIKE '%128%'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log_actor_chk must bound actor_username to 128 characters';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'admin_audit_log_actor_user_id_fkey'
          AND conrelid = to_regclass('public.admin_audit_log')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'n'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (actor_user_id) REFERENCES users(id) ON DELETE SET NULL%'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log.actor_user_id must reference users(id) ON DELETE SET NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'admin_audit_log_created_idx'
          AND tc.relname = 'admin_audit_log'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid) LIKE '%(created_at DESC, id DESC)%'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log_created_idx must be (created_at DESC, id DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'admin_audit_log_actor_idx'
          AND tc.relname = 'admin_audit_log'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'actor_user_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log_actor_idx must be (actor_user_id, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'admin_audit_log_action_idx'
          AND tc.relname = 'admin_audit_log'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'action'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'admin_audit_log_action_idx must be (action, created_at DESC)';
    END IF;
END
$$;

-- 0053: API request log. Operational request metadata with bounded route,
-- query, User-Agent, and status/duration/byte limits; query_keys is a text[]
-- defaulting to empty; the actor FK preserves the log row on user deletion.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'id:bigint:NO',
        'created_at:timestamp with time zone:NO',
        'user_id:uuid:YES',
        'username:text:YES',
        'method:character varying:NO',
        'route:text:NO',
        'query:text:YES',
        'status:smallint:NO',
        'duration_ms:integer:NO',
        'response_bytes:bigint:YES',
        'source_ip:inet:YES',
        'user_agent:text:YES'
    ];
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    IF to_regclass('public.api_request_log') IS NULL THEN
        RAISE EXCEPTION 'missing table api_request_log';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        expected_nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = 'api_request_log'
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'api_request_log.% must be % nullable=%',
                col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'api_request_log'
          AND column_name = 'method'
          AND character_maximum_length = 8
    ) THEN
        RAISE EXCEPTION 'api_request_log.method must be varchar(8)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'api_request_log'
          AND column_name = 'query_keys'
          AND data_type = 'ARRAY'
          AND udt_name = '_text'
          AND is_nullable = 'NO'
          AND column_default = '''{}''::text[]'
    ) THEN
        RAISE EXCEPTION 'api_request_log.query_keys must be text[] NOT NULL DEFAULT ''{}''';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'api_request_log'
          AND column_name = 'id'
          AND column_default = 'nextval(''api_request_log_id_seq''::regclass)'
    ) THEN
        RAISE EXCEPTION 'api_request_log.id must default to api_request_log_id_seq';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'api_request_log'
          AND column_name = 'created_at'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'api_request_log.created_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_pkey'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (id)'
    ) THEN
        RAISE EXCEPTION 'api_request_log must use id as its primary key';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'api_request_log_method_chk'
          AND c.conrelid = to_regclass('public.api_request_log')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z]+)''', 'g') AS m
          ) = ARRAY['DELETE', 'GET', 'HEAD', 'OPTIONS', 'PATCH', 'POST', 'PUT']
    ) THEN
        RAISE EXCEPTION 'api_request_log_method_chk must allow exactly the seven HTTP methods';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_route_chk'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(route)%'
          AND pg_get_constraintdef(oid) ILIKE '%300%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_route_chk must bound route to 1-300 characters';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_status_chk'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%status%'
          AND pg_get_constraintdef(oid) ILIKE '%100%'
          AND pg_get_constraintdef(oid) ILIKE '%599%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_status_chk must bound status to 100-599';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_duration_chk'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%duration_ms%'
          AND pg_get_constraintdef(oid) ILIKE '%>= 0%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_duration_chk must require non-negative duration_ms';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_bytes_chk'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%response_bytes%'
          AND pg_get_constraintdef(oid) ILIKE '%IS NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%>= 0%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_bytes_chk must allow NULL or non-negative response_bytes';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_query_len_chk'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(query)%'
          AND pg_get_constraintdef(oid) ILIKE '%1000%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_query_len_chk must bound query to 1000 characters';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_ua_len_chk'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(user_agent)%'
          AND pg_get_constraintdef(oid) ILIKE '%300%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_ua_len_chk must bound user_agent to 300 characters';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'api_request_log_user_id_fkey'
          AND conrelid = to_regclass('public.api_request_log')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'n'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL%'
    ) THEN
        RAISE EXCEPTION 'api_request_log.user_id must reference users(id) ON DELETE SET NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'api_request_log_created_idx'
          AND tc.relname = 'api_request_log'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid) LIKE '%(created_at DESC, id DESC)%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_created_idx must be (created_at DESC, id DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'api_request_log_user_created_idx'
          AND tc.relname = 'api_request_log'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'user_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_user_created_idx must be (user_id, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'api_request_log_route_created_idx'
          AND tc.relname = 'api_request_log'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'route'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_route_created_idx must be (route, created_at DESC)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'api_request_log_status_created_idx'
          AND tc.relname = 'api_request_log'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'status'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
    ) THEN
        RAISE EXCEPTION 'api_request_log_status_created_idx must be (status, created_at DESC)';
    END IF;
END
$$;

-- 0054: notification center read/dismiss timestamps, unread/list indexes, and
-- the per-user preferences table with check constraints and updated_at trigger.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'alert_events:read_at:timestamp with time zone:YES',
        'alert_events:dismissed_at:timestamp with time zone:YES'
    ];
    tbl text;
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        expected_nullable := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = tbl
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION '%.% must be % nullable=%',
                tbl, col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        WHERE i.indexrelid = to_regclass('public.alert_events_user_unread_idx')
          AND i.indrelid = to_regclass('public.alert_events')
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'user_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC%'
          AND i.indpred IS NOT NULL
          AND pg_get_expr(i.indpred, i.indrelid) ILIKE '%read_at IS NULL%'
          AND pg_get_expr(i.indpred, i.indrelid) ILIKE '%dismissed_at IS NULL%'
    ) THEN
        RAISE EXCEPTION 'alert_events_user_unread_idx must be a partial index on (user_id, created_at DESC) WHERE read_at IS NULL AND dismissed_at IS NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        WHERE i.indexrelid = to_regclass('public.alert_events_user_created_idx2')
          AND i.indrelid = to_regclass('public.alert_events')
          AND i.indisvalid
          AND i.indnkeyatts = 3
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'user_id'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'created_at'
          AND pg_get_indexdef(i.indexrelid, 3, true) = 'id'
          AND pg_get_indexdef(i.indexrelid) LIKE '%created_at DESC, id DESC%'
    ) THEN
        RAISE EXCEPTION 'alert_events_user_created_idx2 must be (user_id, created_at DESC, id DESC)';
    END IF;

    IF to_regclass('public.user_preferences') IS NULL THEN
        RAISE EXCEPTION 'missing table user_preferences';
    END IF;

    FOREACH spec IN ARRAY ARRAY[
        'user_id:uuid:NO',
        'toast_enabled:boolean:NO',
        'sound_enabled:boolean:NO',
        'default_map_query:text:YES',
        'frequency_unit:character varying:NO',
        'distance_unit:character varying:NO',
        'updated_at:timestamp with time zone:NO'
    ] LOOP
        col := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        expected_nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = 'user_preferences'
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'user_preferences.% must be % nullable=%',
                col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'user_preferences'
          AND column_name = 'frequency_unit'
          AND character_maximum_length = 10
          AND column_default LIKE '''auto''%'
    ) THEN
        RAISE EXCEPTION 'user_preferences.frequency_unit must be varchar(10) DEFAULT ''auto''';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'user_preferences'
          AND column_name = 'distance_unit'
          AND character_maximum_length = 5
          AND column_default LIKE '''km''%'
    ) THEN
        RAISE EXCEPTION 'user_preferences.distance_unit must be varchar(5) DEFAULT ''km''';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'user_preferences'
          AND column_name = 'toast_enabled'
          AND column_default = 'true'
    ) THEN
        RAISE EXCEPTION 'user_preferences.toast_enabled must default to true';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'user_preferences'
          AND column_name = 'sound_enabled'
          AND column_default = 'false'
    ) THEN
        RAISE EXCEPTION 'user_preferences.sound_enabled must default to false';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'user_preferences'
          AND column_name = 'updated_at'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'user_preferences.updated_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'user_preferences_pkey'
          AND conrelid = to_regclass('public.user_preferences')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (user_id)'
    ) THEN
        RAISE EXCEPTION 'user_preferences must use user_id as its primary key';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'user_preferences_user_id_fkey'
          AND conrelid = to_regclass('public.user_preferences')
          AND contype = 'f'
          AND confrelid = to_regclass('public.users')
          AND confdeltype = 'c'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE%'
    ) THEN
        RAISE EXCEPTION 'user_preferences.user_id must reference users(id) ON DELETE CASCADE';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'user_preferences_map_query_len_chk'
          AND conrelid = to_regclass('public.user_preferences')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%default_map_query IS NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(default_map_query)%'
          AND pg_get_constraintdef(oid) ILIKE '%2000%'
    ) THEN
        RAISE EXCEPTION 'user_preferences_map_query_len_chk must bound default_map_query to 2000 characters or NULL';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'user_preferences_freq_unit_chk'
          AND c.conrelid = to_regclass('public.user_preferences')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([a-z]+)''', 'g') AS m
          ) = ARRAY['auto', 'ghz', 'mhz']
    ) THEN
        RAISE EXCEPTION 'user_preferences_freq_unit_chk must allow exactly auto, mhz, ghz';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'user_preferences_distance_unit_chk'
          AND c.conrelid = to_regclass('public.user_preferences')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([a-z]+)''', 'g') AS m
          ) = ARRAY['km', 'mi']
    ) THEN
        RAISE EXCEPTION 'user_preferences_distance_unit_chk must allow exactly km, mi';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgname = 'user_preferences_set_updated_at'
          AND t.tgrelid = to_regclass('public.user_preferences')
          AND NOT t.tgisinternal
          AND t.tgfoid = 'public.set_updated_at()'::regprocedure
          AND (t.tgtype & 1) = 1
          AND (t.tgtype & 2) = 2
          AND (t.tgtype & 16) = 16
    ) THEN
        RAISE EXCEPTION 'missing BEFORE UPDATE trigger user_preferences_set_updated_at on user_preferences';
    END IF;
END
$$;


-- 0055: satellite pass watchdogs. A satellite target is nullable; min
-- elevation and reminder lead time default to 10/15 and are bounded; the
-- observer is stored in center_point. The FK references satellites(norad_cat_id)
-- with ON DELETE RESTRICT, alert events accept SATELLITE, and rf_watchdog may
-- SELECT satellites for the reminder scheduler.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'watchdogs:satellite_norad_id:bigint:YES',
        'watchdogs:satellite_min_elevation_deg:smallint:NO',
        'watchdogs:satellite_notify_before_min:smallint:NO'
    ];
    tbl text;
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        expected_nullable := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = tbl
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION '%.% must be % nullable=%',
                tbl, col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'satellite_min_elevation_deg'
          AND column_default = '10'
    ) THEN
        RAISE EXCEPTION 'watchdogs.satellite_min_elevation_deg must default to 10';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'watchdogs'
          AND column_name = 'satellite_notify_before_min'
          AND column_default = '15'
    ) THEN
        RAISE EXCEPTION 'watchdogs.satellite_notify_before_min must default to 15';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_satellite_norad_id_fkey'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'f'
          AND confrelid = to_regclass('public.satellites')
          AND confdeltype = 'r'
          AND pg_get_constraintdef(oid) ILIKE
              'FOREIGN KEY (satellite_norad_id) REFERENCES satellites(norad_cat_id) ON DELETE RESTRICT%'
    ) THEN
        RAISE EXCEPTION 'missing foreign key watchdogs.satellite_norad_id -> satellites(norad_cat_id) with ON DELETE RESTRICT';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_target_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%satellite_norad_id IS NOT NULL%'
    ) THEN
        RAISE EXCEPTION 'watchdogs_target_chk must accept a satellite target';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'watchdogs_satellite_chk'
          AND conrelid = to_regclass('public.watchdogs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%satellite_norad_id IS NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%center_point IS NOT NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%satellite_min_elevation_deg >= 0%'
          AND pg_get_constraintdef(oid) ILIKE '%satellite_min_elevation_deg <= 90%'
          AND pg_get_constraintdef(oid) ILIKE '%satellite_notify_before_min >= 0%'
          AND pg_get_constraintdef(oid) ILIKE '%satellite_notify_before_min <= 180%'
    ) THEN
        RAISE EXCEPTION 'watchdogs_satellite_chk must require observer center and bounded satellite settings';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'watchdogs_satellite_idx'
          AND tc.relname = 'watchdogs'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indpred IS NOT NULL
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'satellite_norad_id'
          AND pg_get_expr(i.indpred, i.indrelid) ILIKE '%satellite_norad_id IS NOT NULL%'
    ) THEN
        RAISE EXCEPTION 'watchdogs_satellite_idx must be a partial index on (satellite_norad_id) WHERE satellite_norad_id IS NOT NULL';
    END IF;
END
$$;

-- 0056: global search indexes. `rf_unaccent(text)` must stay an IMMUTABLE
-- PARALLEL SAFE STRICT SECURITY INVOKER wrapper around the explicit
-- `public.unaccent` dictionary so it is usable in expression GIN indexes.
-- Each trigram index expression must remain identical to the predicate in
-- `db/search.rs` (COALESCE order, lower, and wrapper included), including the
-- broadcast/amateur detail-field indexes. The PUBLIC-executable defaults on
-- the extension overloads `unaccent(regdictionary, text)` and
-- `similarity(text, text)` are converged by `scripts/bootstrap-db-roles.sh`
-- and asserted by `scripts/check-db-roles.sh` because applied migration 0056
-- is immutable.
DO $$
DECLARE
    fn_def text;
    fn_volatile "char";
    fn_parallel "char";
    fn_strict boolean;
    fn_security_definer boolean;
    idx_names text[] := ARRAY[
        'stations_search_trgm_idx',
        'bts_sites_search_trgm_idx',
        'external_operators_search_trgm_idx',
        'external_equipment_search_trgm_idx',
        'broadcast_sites_search_trgm_idx',
        'amateur_nodes_search_trgm_idx',
        'broadcast_sites_search_details_trgm_idx',
        'amateur_nodes_search_details_trgm_idx'
    ];
    tbl_names text[] := ARRAY[
        'stations',
        'bts_sites',
        'external_operators',
        'external_equipment',
        'broadcast_sites',
        'amateur_nodes',
        'broadcast_sites',
        'amateur_nodes'
    ];
    idx_exprs text[] := ARRAY[
        $idx$rf_unaccent(lower((((((COALESCE(station_name, ''::character varying)::text || ' '::text) || COALESCE(callsign, ''::character varying)::text) || ' '::text) || COALESCE(location_name, ''::character varying)::text) || ' '::text) || COALESCE(permit_number, ''::character varying)::text))$idx$,
        $idx$rf_unaccent(lower((COALESCE(site_key, ''::text) || ' '::text) || COALESCE(operator_key, ''::text)))$idx$,
        $idx$rf_unaccent(lower((COALESCE(name, ''::text) || ' '::text) || COALESCE(nip, ''::text)))$idx$,
        $idx$rf_unaccent(lower((COALESCE(entity_name, ''::text) || ' '::text) || COALESCE(external_id, ''::text)))$idx$,
        $idx$rf_unaccent(lower((COALESCE(name, ''::text) || ' '::text) || COALESCE(city, ''::text)))$idx$,
        $idx$rf_unaccent(lower((COALESCE(callsign, ''::text) || ' '::text) || COALESCE(name, ''::text)))$idx$,
        $idx$rf_unaccent(lower((((COALESCE(address, ''::text) || ' '::text) || COALESCE(external_id, ''::text)) || ' '::text) || COALESCE(voivodeship, ''::text)))$idx$,
        $idx$rf_unaccent(lower((COALESCE(location_text, ''::text) || ' '::text) || COALESCE(external_id, ''::text)))$idx$
    ];
    idx integer;
BEGIN
    SELECT p.provolatile, p.proparallel, p.proisstrict, p.prosecdef,
           pg_get_functiondef(p.oid)
    INTO fn_volatile, fn_parallel, fn_strict, fn_security_definer, fn_def
    FROM pg_proc p
    WHERE p.oid = to_regprocedure('public.rf_unaccent(text)');

    IF fn_def IS NULL THEN
        RAISE EXCEPTION 'missing function public.rf_unaccent(text)';
    END IF;
    IF fn_volatile <> 'i'
       OR fn_parallel <> 's'
       OR NOT fn_strict
       OR fn_security_definer THEN
        RAISE EXCEPTION 'rf_unaccent(text) must be IMMUTABLE PARALLEL SAFE STRICT SECURITY INVOKER';
    END IF;
    IF position('public.unaccent' in fn_def) = 0
       OR position('''public.unaccent''::regdictionary' in fn_def) = 0 THEN
        RAISE EXCEPTION 'rf_unaccent(text) must pin public.unaccent(regdictionary, text) with the public.unaccent dictionary';
    END IF;

    FOR idx IN 1..array_length(idx_names, 1) LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            JOIN pg_opclass oc ON oc.oid = i.indclass[0]
            WHERE ic.relname = idx_names[idx]
              AND tc.relname = tbl_names[idx]
              AND tc.relnamespace = 'public'::regnamespace
              AND i.indisvalid
              AND i.indisunique = false
              AND i.indpred IS NULL
              AND i.indexprs IS NOT NULL
              AND i.indnkeyatts = 1
              AND am.amname = 'gin'
              AND oc.opcname = 'gin_trgm_ops'
              AND pg_get_indexdef(i.indexrelid, 1, true) = idx_exprs[idx]
        ) THEN
            RAISE EXCEPTION 'index % on public.% must be a valid gin_trgm_ops expression index using rf_unaccent(lower(...)) matching the search query',
                idx_names[idx], tbl_names[idx];
        END IF;
    END LOOP;
END
$$;

-- 0057: append-only backup_runs history. Columns, defaults, allowlist and
-- terminal-finished/error-length checks, and the (backup_kind, finished_at
-- DESC) read-path index are asserted here.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'id:bigint:NO',
        'backup_kind:character varying:NO',
        'status:character varying:NO',
        'started_at:timestamp with time zone:NO',
        'finished_at:timestamp with time zone:YES',
        'size_bytes:bigint:YES',
        'error:text:YES',
        'created_at:timestamp with time zone:NO'
    ];
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    IF to_regclass('public.backup_runs') IS NULL THEN
        RAISE EXCEPTION 'missing table backup_runs';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        expected_nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = 'backup_runs'
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'backup_runs.% must be % nullable=%',
                col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'backup_runs'
          AND column_name = 'backup_kind'
          AND character_maximum_length = 20
    ) THEN
        RAISE EXCEPTION 'backup_runs.backup_kind must be varchar(20)';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'backup_runs'
          AND column_name = 'status'
          AND character_maximum_length = 20
    ) THEN
        RAISE EXCEPTION 'backup_runs.status must be varchar(20)';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'backup_runs'
          AND column_name = 'id'
          AND column_default = 'nextval(''backup_runs_id_seq''::regclass)'
    ) THEN
        RAISE EXCEPTION 'backup_runs.id must default to backup_runs_id_seq';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'backup_runs'
          AND column_name = 'started_at'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'backup_runs.started_at must default to now()';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'backup_runs'
          AND column_name = 'created_at'
          AND column_default = 'now()'
    ) THEN
        RAISE EXCEPTION 'backup_runs.created_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'backup_runs_pkey'
          AND conrelid = to_regclass('public.backup_runs')
          AND contype = 'p'
          AND pg_get_constraintdef(oid) = 'PRIMARY KEY (id)'
    ) THEN
        RAISE EXCEPTION 'backup_runs must use id as its primary key';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'backup_runs_kind_chk'
          AND c.conrelid = to_regclass('public.backup_runs')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z]+)''', 'g') AS m
          ) = ARRAY['POSTGIS', 'SEAWEEDFS']
    ) THEN
        RAISE EXCEPTION 'backup_runs_kind_chk must allow exactly POSTGIS and SEAWEEDFS';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'backup_runs_status_chk'
          AND c.conrelid = to_regclass('public.backup_runs')
          AND c.contype = 'c'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Z]+)''', 'g') AS m
          ) = ARRAY['FAILED', 'RUNNING', 'SUCCESS']
    ) THEN
        RAISE EXCEPTION 'backup_runs_status_chk must allow exactly RUNNING, SUCCESS, and FAILED';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'backup_runs_finished_chk'
          AND conrelid = to_regclass('public.backup_runs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%''RUNNING''%'
          AND pg_get_constraintdef(oid) ILIKE '%finished_at IS NOT NULL%'
    ) THEN
        RAISE EXCEPTION 'backup_runs_finished_chk must require finished_at unless status is RUNNING';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'backup_runs_size_chk'
          AND conrelid = to_regclass('public.backup_runs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%size_bytes IS NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%size_bytes >= 0%'
    ) THEN
        RAISE EXCEPTION 'backup_runs_size_chk must require nonnegative size_bytes or NULL';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'backup_runs_error_len_chk'
          AND conrelid = to_regclass('public.backup_runs')
          AND contype = 'c'
          AND pg_get_constraintdef(oid) ILIKE '%error IS NULL%'
          AND pg_get_constraintdef(oid) ILIKE '%char_length(error)%'
          AND pg_get_constraintdef(oid) ILIKE '%1000%'
    ) THEN
        RAISE EXCEPTION 'backup_runs_error_len_chk must bound error to 1000 characters or NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'backup_runs_kind_finished_idx'
          AND tc.relname = 'backup_runs'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'backup_kind'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'finished_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%finished_at DESC%'
    ) THEN
        RAISE EXCEPTION 'backup_runs_kind_finished_idx must be (backup_kind, finished_at DESC)';
    END IF;
END
$$;

-- 0058: feature_flags operational flags. Columns, key regex check, updated_by
-- FK (ON DELETE SET NULL), shared updated_at trigger, and the three seeded
-- default-off rows are asserted here.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'key:character varying:NO',
        'enabled:boolean:NO',
        'description:text:NO',
        'updated_by:uuid:YES',
        'updated_at:timestamp with time zone:NO'
    ];
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    IF to_regclass('public.feature_flags') IS NULL THEN
        RAISE EXCEPTION 'missing table feature_flags';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        col := split_part(spec, ':', 1);
        expected_type := split_part(spec, ':', 2);
        expected_nullable := split_part(spec, ':', 3);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = 'feature_flags'
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION 'feature_flags.% must be % nullable=%',
                col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'feature_flags'
          AND column_name = 'key'
          AND character_maximum_length = 64
    ) THEN
        RAISE EXCEPTION 'feature_flags.key must be varchar(64)';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'feature_flags'
          AND column_name = 'enabled'
          AND column_default LIKE 'false%'
    ) THEN
        RAISE EXCEPTION 'feature_flags.enabled must default to false';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'feature_flags'
          AND column_name = 'description'
          AND column_default ILIKE '''''::text%'
    ) THEN
        RAISE EXCEPTION 'feature_flags.description must default to an empty string';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = 'feature_flags'
          AND column_name = 'updated_at'
          AND column_default ILIKE 'now()%'
    ) THEN
        RAISE EXCEPTION 'feature_flags.updated_at must default to now()';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'feature_flags_key_chk'
          AND c.conrelid = to_regclass('public.feature_flags')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%^[a-z][a-z0-9_]{1,63}$%'
    ) THEN
        RAISE EXCEPTION 'feature_flags_key_chk must enforce ^[a-z][a-z0-9_]{1,63}$';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conrelid = to_regclass('public.feature_flags')
          AND c.contype = 'f'
          AND pg_get_constraintdef(c.oid) ILIKE '%FOREIGN KEY (updated_by) REFERENCES users(id)%'
          AND pg_get_constraintdef(c.oid) ILIKE '%ON DELETE SET NULL%'
    ) THEN
        RAISE EXCEPTION 'feature_flags.updated_by must reference users(id) ON DELETE SET NULL';
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger t
        WHERE t.tgrelid = to_regclass('public.feature_flags')
          AND t.tgname = 'feature_flags_set_updated_at'
          AND NOT t.tgisinternal
          AND pg_get_triggerdef(t.oid) ILIKE '%BEFORE UPDATE%'
          AND pg_get_triggerdef(t.oid) ILIKE '%EXECUTE FUNCTION set_updated_at()%'
    ) THEN
        RAISE EXCEPTION 'feature_flags_set_updated_at must call set_updated_at() BEFORE UPDATE';
    END IF;

    IF (SELECT count(*) FROM feature_flags) <> 3 THEN
        RAISE EXCEPTION 'feature_flags must seed exactly three rows';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM feature_flags
        WHERE key = 'maintenance_mode'
          AND enabled = false
          AND description = 'Tryb konserwacji: zwykli użytkownicy widzą komunikat, API zwraca 503 (admini mają dostęp).'
    ) THEN
        RAISE EXCEPTION 'feature_flags maintenance_mode seed does not match migration 0058';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM feature_flags
        WHERE key = 'read_only_mode'
          AND enabled = false
          AND description = 'Tryb tylko do odczytu: mutacje zwykłych użytkowników zwracają 503 (admini mogą zapisywać).'
    ) THEN
        RAISE EXCEPTION 'feature_flags read_only_mode seed does not match migration 0058';
    END IF;
    IF NOT EXISTS (
        SELECT 1
        FROM feature_flags
        WHERE key = 'experimental_map_layers'
          AND enabled = false
          AND description = 'Pokazuj eksperymentalne warstwy mapy (BTS klastry/heatmapa, siatka Maidenhead, offline pack).'
    ) THEN
        RAISE EXCEPTION 'feature_flags experimental_map_layers seed does not match migration 0058';
    END IF;
END
$$;

-- 0060 network source gate and written-consent metadata. The consent columns
-- are additive with safe defaults; NETWORK_INFRA requires full licence and
-- privacy metadata, and approved consent-required sources need a recorded
-- reference and date. PeeringDB is approved/enabled on its AUP basis with
-- consent_required=false.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'source_catalog'
          AND column_name = 'consent_required'
          AND data_type = 'boolean' AND is_nullable = 'NO'
          AND column_default LIKE 'false%'
    ) THEN
        RAISE EXCEPTION 'source_catalog.consent_required must be boolean NOT NULL DEFAULT false';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'source_catalog'
          AND column_name = 'consent_reference'
          AND data_type = 'text' AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'source_catalog.consent_reference must be nullable text';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'source_catalog'
          AND column_name = 'consent_date'
          AND data_type = 'date' AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'source_catalog.consent_date must be nullable date';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'source_catalog_consent_chk'
          AND c.conrelid = to_regclass('public.source_catalog')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%consent_reference%'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(consent_reference)%'
          AND pg_get_constraintdef(c.oid) ILIKE '%consent_date%'
    ) THEN
        RAISE EXCEPTION 'source_catalog_consent_chk must require reference and date for approved consent-required sources';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'source_catalog_consent_ref_len_chk'
          AND c.conrelid = to_regclass('public.source_catalog')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%char_length(consent_reference)%'
          AND pg_get_constraintdef(c.oid) ILIKE '%500%'
    ) THEN
        RAISE EXCEPTION 'source_catalog_consent_ref_len_chk must bound consent_reference to 1..500 characters';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'source_catalog_network_meta_chk'
          AND c.conrelid = to_regclass('public.source_catalog')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%NETWORK_INFRA%'
          AND pg_get_constraintdef(c.oid) ILIKE '%terms_url%'
          AND pg_get_constraintdef(c.oid) ILIKE '%privacy_review%'
    ) THEN
        RAISE EXCEPTION 'source_catalog_network_meta_chk must require NETWORK_INFRA licence, attribution, terms_url, and privacy_review';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'PEERINGDB'
          AND name = 'PeeringDB'
          AND category = 'NETWORK_INFRA'
          AND license = 'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)'
          AND attribution = 'PeeringDB'
          AND terms_url = 'https://www.peeringdb.com/aup'
          AND consent_required = false
          AND consent_reference IS NULL
          AND consent_date IS NULL
          AND license_status = 'approved'
          AND enabled = true
          AND data_freshness = 'DAILY'
          AND refresh_interval_secs = 3600
          AND daily_budget = 20
          AND stale_after_secs = 172800
          AND confidence = 'HIGH'
          AND privacy_review ILIKE '%public.peeringdb.com%'
          AND privacy_review ILIKE '%ipaddr4/6%'
    ) THEN
        RAISE EXCEPTION 'PeeringDB source seed does not match migration 0060';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE worker = 'c13-peeringdb'
          AND source_key = 'PEERINGDB'
          AND category = 'NETWORK_INFRA'
          AND data_category = 'NETWORK_FACILITIES'
          AND endpoint = 'https://public.peeringdb.com/'
          AND enabled = true
    ) THEN
        RAISE EXCEPTION 'c13-peeringdb worker seed does not match migration 0060';
    END IF;
END
$$;

-- 0061 Europe-wide city and boundary reference schema. Pinned tables, columns,
-- geography/geometry types, checks, foreign keys, indexes, triggers, and the
-- closed 50-country seed are asserted here.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'geo_countries', 'network_cities', 'network_city_external_refs',
        'network_city_boundaries'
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
        'geo_countries:code:character:NO',
        'geo_countries:iso3:character:NO',
        'geo_countries:name_pl:text:NO',
        'geo_countries:name_en:text:NO',
        'geo_countries:region:text:NO',
        'geo_countries:eu_member:boolean:NO',
        'geo_countries:in_scope:boolean:NO',
        'geo_countries:created_at:timestamp with time zone:NO',
        'network_cities:id:bigint:NO',
        'network_cities:country_code:character:NO',
        'network_cities:city_key:text:NO',
        'network_cities:name:text:NO',
        'network_cities:normalized_name:text:NO',
        'network_cities:population:integer:YES',
        'network_cities:population_year:smallint:YES',
        'network_cities:timezone:text:YES',
        'network_cities:source_key:text:NO',
        'network_cities:external_id:text:NO',
        'network_cities:fetched_at:timestamp with time zone:NO',
        'network_cities:active:boolean:NO',
        'network_cities:created_at:timestamp with time zone:NO',
        'network_cities:updated_at:timestamp with time zone:NO',
        'network_city_external_refs:source_key:text:NO',
        'network_city_external_refs:ref_type:text:NO',
        'network_city_external_refs:external_id:text:NO',
        'network_city_external_refs:city_id:bigint:NO',
        'network_city_external_refs:source_name:text:YES',
        'network_city_external_refs:matched_by:text:NO',
        'network_city_external_refs:confidence:text:NO',
        'network_city_external_refs:fetched_at:timestamp with time zone:NO',
        'network_city_external_refs:active:boolean:NO',
        'network_city_boundaries:id:bigint:NO',
        'network_city_boundaries:city_id:bigint:YES',
        'network_city_boundaries:source_key:text:NO',
        'network_city_boundaries:external_id:text:NO',
        'network_city_boundaries:boundary_type:text:NO',
        'network_city_boundaries:name:text:NO',
        'network_city_boundaries:country_code:character:NO',
        'network_city_boundaries:admin_code:text:YES',
        'network_city_boundaries:nuts_code:text:YES',
        'network_city_boundaries:lau_code:text:YES',
        'network_city_boundaries:teryt_code:text:YES',
        'network_city_boundaries:population:integer:YES',
        'network_city_boundaries:area_km2:numeric:YES',
        'network_city_boundaries:fetched_at:timestamp with time zone:NO',
        'network_city_boundaries:active:boolean:NO',
        'network_city_boundaries:created_at:timestamp with time zone:NO',
        'network_city_boundaries:updated_at:timestamp with time zone:NO'
    ];
    tbl text;
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        expected_nullable := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = tbl
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION '%.% must be % nullable=%',
                tbl, col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'geo_countries'
          AND column_name = 'code' AND character_maximum_length = 2
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'geo_countries'
          AND column_name = 'iso3' AND character_maximum_length = 3
    ) THEN
        RAISE EXCEPTION 'geo_countries code/iso3 must be char(2)/char(3)';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_boundaries'
          AND column_name = 'area_km2'
          AND numeric_precision = 12 AND numeric_scale = 2
    ) THEN
        RAISE EXCEPTION 'network_city_boundaries.area_km2 must be numeric(12,2)';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'geo_countries'
          AND column_name = 'eu_member' AND column_default LIKE 'false%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'geo_countries'
          AND column_name = 'in_scope' AND column_default LIKE 'true%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'geo_countries'
          AND column_name = 'created_at' AND column_default LIKE 'now()%'
    ) THEN
        RAISE EXCEPTION 'geo_countries defaults must be eu_member=false, in_scope=true, created_at=now()';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_cities'
          AND column_name = 'id'
          AND column_default LIKE 'nextval(%network_cities_id_seq%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_cities'
          AND column_name = 'fetched_at'
          AND column_default LIKE 'now()%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_cities'
          AND column_name = 'created_at'
          AND column_default LIKE 'now()%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_cities'
          AND column_name = 'updated_at'
          AND column_default LIKE 'now()%'
    ) THEN
        RAISE EXCEPTION 'network_cities must default id/sequence and timestamps';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_cities'
          AND column_name = 'active' AND column_default LIKE 'true%'
    ) THEN
        RAISE EXCEPTION 'network_cities.active must default to true';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_external_refs'
          AND column_name = 'fetched_at' AND column_default LIKE 'now()%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_external_refs'
          AND column_name = 'active' AND column_default LIKE 'true%'
    ) THEN
        RAISE EXCEPTION 'network_city_external_refs defaults must be fetched_at=now(), active=true';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_boundaries'
          AND column_name = 'id'
          AND column_default LIKE 'nextval(%network_city_boundaries_id_seq%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_boundaries'
          AND column_name = 'fetched_at'
          AND column_default LIKE 'now()%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_boundaries'
          AND column_name = 'created_at'
          AND column_default LIKE 'now()%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_boundaries'
          AND column_name = 'updated_at'
          AND column_default LIKE 'now()%'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_boundaries'
          AND column_name = 'active' AND column_default LIKE 'true%'
    ) THEN
        RAISE EXCEPTION 'network_city_boundaries must default id/sequence, timestamps, and active=true';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM geography_columns
        WHERE f_table_schema = 'public' AND f_table_name = 'network_cities'
          AND f_geography_column = 'location'
          AND srid = 4326 AND type = 'Point'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_cities'
          AND column_name = 'location' AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'missing NOT NULL geography(Point,4326) column public.network_cities.location';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM geometry_columns
        WHERE f_table_schema = 'public' AND f_table_name = 'network_city_boundaries'
          AND f_geometry_column = 'geom'
          AND srid = 4326 AND upper(type) = 'MULTIPOLYGON'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_city_boundaries'
          AND column_name = 'geom' AND is_nullable = 'NO'
    ) THEN
        RAISE EXCEPTION 'missing NOT NULL geometry(MultiPolygon,4326) column public.network_city_boundaries.geom';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'geo_countries:geo_countries_pkey',
        'geo_countries:geo_countries_code_chk',
        'geo_countries:geo_countries_iso3_key',
        'geo_countries:geo_countries_region_check',
        'network_cities:network_cities_pkey',
        'network_cities:network_cities_city_key_key',
        'network_cities:network_cities_source_external_uq',
        'network_cities:network_cities_name_chk',
        'network_cities:network_cities_city_key_chk',
        'network_cities:network_cities_population_chk',
        'network_cities:network_cities_population_year_chk',
        'network_city_external_refs:network_city_external_refs_pkey',
        'network_city_external_refs:network_city_external_refs_ref_type_check',
        'network_city_external_refs:network_city_external_refs_matched_by_check',
        'network_city_external_refs:network_city_external_refs_confidence_check',
        'network_city_boundaries:network_city_boundaries_pkey',
        'network_city_boundaries:network_city_boundaries_source_uq',
        'network_city_boundaries:network_city_boundaries_boundary_type_check',
        'network_city_boundaries:network_city_boundaries_name_chk',
        'network_city_boundaries:network_city_boundaries_population_chk',
        'network_city_boundaries:network_city_boundaries_area_chk'
    ];
    tbl text;
    con text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'geo_countries_code_chk'
          AND c.conrelid = to_regclass('public.geo_countries')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%^[A-Z]{2}$%'
          AND pg_get_constraintdef(c.oid) ILIKE '%^[A-Z]{3}$%'
    ) THEN
        RAISE EXCEPTION 'geo_countries_code_chk must enforce two- and three-letter uppercase codes';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_cities_name_chk'
          AND c.conrelid = to_regclass('public.network_cities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(name)%'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(normalized_name)%'
    ) THEN
        RAISE EXCEPTION 'network_cities_name_chk must reject blank name and normalized_name';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_cities_city_key_chk'
          AND c.conrelid = to_regclass('public.network_cities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(city_key)%'
    ) THEN
        RAISE EXCEPTION 'network_cities_city_key_chk must reject blank city_key';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_cities_population_chk'
          AND c.conrelid = to_regclass('public.network_cities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%population >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_cities_population_year_chk'
          AND c.conrelid = to_regclass('public.network_cities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%1800%'
          AND pg_get_constraintdef(c.oid) ILIKE '%2100%'
    ) THEN
        RAISE EXCEPTION 'network_cities population/year checks are missing';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_city_boundaries_name_chk'
          AND c.conrelid = to_regclass('public.network_city_boundaries')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(name)%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_city_boundaries_population_chk'
          AND c.conrelid = to_regclass('public.network_city_boundaries')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%population >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_city_boundaries_area_chk'
          AND c.conrelid = to_regclass('public.network_city_boundaries')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%area_km2 >=%'
    ) THEN
        RAISE EXCEPTION 'network_city_boundaries checks are missing';
    END IF;

    FOREACH spec IN ARRAY ARRAY[
        'geo_countries:geo_countries_region_check:EEA,EU,OTHER_EUROPE',
        'network_city_external_refs:network_city_external_refs_ref_type_check:BOUNDARY,CITY,URBAN_AREA',
        'network_city_external_refs:network_city_external_refs_matched_by_check:ADMIN_CODE,MANUAL,NAME_DISTANCE,PRIMARY',
        'network_city_external_refs:network_city_external_refs_confidence_check:HIGH,LOW,MEDIUM',
        'network_city_boundaries:network_city_boundaries_boundary_type_check:ADMIN,METRO,MUNICIPALITY,URBAN_AREA'
    ] LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint c
            WHERE c.conname = con
              AND c.conrelid = to_regclass(format('public.%I', tbl))
              AND c.contype = 'c'
              AND (
                  SELECT array_agg(m[1] ORDER BY m[1])
                  FROM regexp_matches(pg_get_constraintdef(c.oid), '''([A-Za-z0-9_]+)''', 'g') AS m
              ) = string_to_array(split_part(spec, ':', 3), ',')
        ) THEN
            RAISE EXCEPTION 'constraint %.% must allow exactly %',
                tbl, con, split_part(spec, ':', 3);
        END IF;
    END LOOP;

    FOREACH spec IN ARRAY ARRAY[
        'geo_countries:geo_countries_pkey:p:PRIMARY KEY (code)',
        'network_cities:network_cities_pkey:p:PRIMARY KEY (id)',
        'network_cities:network_cities_source_external_uq:u:UNIQUE (source_key, external_id)',
        'network_city_external_refs:network_city_external_refs_pkey:p:PRIMARY KEY (source_key, ref_type, external_id)',
        'network_city_boundaries:network_city_boundaries_pkey:p:PRIMARY KEY (id)',
        'network_city_boundaries:network_city_boundaries_source_uq:u:UNIQUE (source_key, external_id, boundary_type)'
    ] LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint c
            WHERE c.conname = con
              AND c.conrelid = to_regclass(format('public.%I', tbl))
              AND c.contype = split_part(spec, ':', 3)
              AND pg_get_constraintdef(c.oid) = substr(
                  spec, length(tbl) + length(con) + 5
              )
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %',
                tbl, con, substr(spec, length(tbl) + length(con) + 5);
        END IF;
    END LOOP;

    FOREACH spec IN ARRAY ARRAY[
        'network_cities:network_cities_country_code_fkey:geo_countries:a',
        'network_cities:network_cities_source_key_fkey:source_catalog:a',
        'network_city_external_refs:network_city_external_refs_source_key_fkey:source_catalog:a',
        'network_city_external_refs:network_city_external_refs_city_id_fkey:network_cities:c',
        'network_city_boundaries:network_city_boundaries_city_id_fkey:network_cities:n',
        'network_city_boundaries:network_city_boundaries_source_key_fkey:source_catalog:a',
        'network_city_boundaries:network_city_boundaries_country_code_fkey:geo_countries:a'
    ] LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = 'f'
              AND confrelid = to_regclass(format('public.%I', split_part(spec, ':', 3)))
              AND confdeltype = split_part(spec, ':', 4)
        ) THEN
            RAISE EXCEPTION 'constraint %.% must reference % with delete action %',
                tbl, con, split_part(spec, ':', 3), split_part(spec, ':', 4);
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_cities_location_gist:network_cities:gist:location',
        'network_cities_country_idx:network_cities:btree:country_code',
        'network_cities_normalized_idx:network_cities:btree:normalized_name',
        'network_cities_source_idx:network_cities:btree:source_key',
        'network_city_external_refs_city_idx:network_city_external_refs:btree:city_id',
        'network_city_boundaries_geom_gist:network_city_boundaries:gist:geom',
        'network_city_boundaries_city_idx:network_city_boundaries:btree:city_id',
        'network_city_boundaries_country_idx:network_city_boundaries:btree:country_code'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'missing % index % on public.% (%)',
                method, idx, tbl, first_col;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'network_cities_country_idx'
          AND tc.relname = 'network_cities'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'country_code'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'active'
    ) THEN
        RAISE EXCEPTION 'network_cities_country_idx must be (country_code, active)';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'network_city_boundaries_country_idx'
          AND tc.relname = 'network_city_boundaries'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'country_code'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'boundary_type'
    ) THEN
        RAISE EXCEPTION 'network_city_boundaries_country_idx must be (country_code, boundary_type)';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_cities:network_cities_set_updated_at',
        'network_city_boundaries:network_city_boundaries_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1
              AND (t.tgtype & 2) = 2
              AND (t.tgtype & 16) = 16
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    country_count integer;
BEGIN
    SELECT count(*) INTO country_count FROM geo_countries;
    IF country_count <> 50 THEN
        RAISE EXCEPTION 'geo_countries must seed exactly 50 rows, got %', country_count;
    END IF;
    IF EXISTS (
        WITH expected(code, iso3, name_pl, name_en, region, eu_member) AS (
            VALUES
                ('AD','AND','Andora','Andorra','OTHER_EUROPE',false),
                ('AL','ALB','Albania','Albania','OTHER_EUROPE',false),
                ('AT','AUT','Austria','Austria','EU',true),
                ('AX','ALA','Wyspy Alandzkie','Åland Islands','EU',true),
                ('BA','BIH','Bośnia i Hercegowina','Bosnia and Herzegovina','OTHER_EUROPE',false),
                ('BE','BEL','Belgia','Belgium','EU',true),
                ('BG','BGR','Bułgaria','Bulgaria','EU',true),
                ('BY','BLR','Białoruś','Belarus','OTHER_EUROPE',false),
                ('CH','CHE','Szwajcaria','Switzerland','EEA',false),
                ('CY','CYP','Cypr','Cyprus','EU',true),
                ('CZ','CZE','Czechy','Czechia','EU',true),
                ('DE','DEU','Niemcy','Germany','EU',true),
                ('DK','DNK','Dania','Denmark','EU',true),
                ('EE','EST','Estonia','Estonia','EU',true),
                ('ES','ESP','Hiszpania','Spain','EU',true),
                ('FI','FIN','Finlandia','Finland','EU',true),
                ('FO','FRO','Wyspy Owcze','Faroe Islands','OTHER_EUROPE',false),
                ('FR','FRA','Francja','France','EU',true),
                ('GB','GBR','Wielka Brytania','United Kingdom','OTHER_EUROPE',false),
                ('GG','GGY','Guernsey','Guernsey','OTHER_EUROPE',false),
                ('GI','GIB','Gibraltar','Gibraltar','OTHER_EUROPE',false),
                ('GR','GRC','Grecja','Greece','EU',true),
                ('HR','HRV','Chorwacja','Croatia','EU',true),
                ('HU','HUN','Węgry','Hungary','EU',true),
                ('IE','IRL','Irlandia','Ireland','EU',true),
                ('IM','IMN','Wyspa Man','Isle of Man','OTHER_EUROPE',false),
                ('IS','ISL','Islandia','Iceland','EEA',false),
                ('IT','ITA','Włochy','Italy','EU',true),
                ('JE','JEY','Jersey','Jersey','OTHER_EUROPE',false),
                ('LI','LIE','Liechtenstein','Liechtenstein','EEA',false),
                ('LT','LTU','Litwa','Lithuania','EU',true),
                ('LU','LUX','Luksemburg','Luxembourg','EU',true),
                ('LV','LVA','Łotwa','Latvia','EU',true),
                ('MC','MCO','Monako','Monaco','OTHER_EUROPE',false),
                ('MD','MDA','Mołdawia','Moldova','OTHER_EUROPE',false),
                ('ME','MNE','Czarnogóra','Montenegro','OTHER_EUROPE',false),
                ('MK','MKD','Macedonia Północna','North Macedonia','OTHER_EUROPE',false),
                ('MT','MLT','Malta','Malta','EU',true),
                ('NL','NLD','Holandia','Netherlands','EU',true),
                ('NO','NOR','Norwegia','Norway','EEA',false),
                ('PL','POL','Polska','Poland','EU',true),
                ('PT','PRT','Portugalia','Portugal','EU',true),
                ('RO','ROU','Rumunia','Romania','EU',true),
                ('RS','SRB','Serbia','Serbia','OTHER_EUROPE',false),
                ('SE','SWE','Szwecja','Sweden','EU',true),
                ('SI','SVN','Słowenia','Slovenia','EU',true),
                ('SK','SVK','Słowacja','Slovakia','EU',true),
                ('SM','SMR','San Marino','San Marino','OTHER_EUROPE',false),
                ('UA','UKR','Ukraina','Ukraine','OTHER_EUROPE',false),
                ('VA','VAT','Watykan','Holy See','OTHER_EUROPE',false)
        )
        SELECT 1
        FROM expected e
        FULL JOIN geo_countries g ON g.code::text = e.code
        WHERE e.code IS NULL
           OR g.code IS NULL
           OR g.iso3::text IS DISTINCT FROM e.iso3
           OR g.name_pl IS DISTINCT FROM e.name_pl
           OR g.name_en IS DISTINCT FROM e.name_en
           OR g.region IS DISTINCT FROM e.region
           OR g.eu_member IS DISTINCT FROM e.eu_member
           OR NOT g.in_scope
    ) THEN
        RAISE EXCEPTION 'geo_countries must exactly seed all 50 migration 0061 rows in_scope';
    END IF;
END
$$;

-- 0062 network operators, facilities, IXPs, presence relations, import audit
-- runs, and open/conditional source seeds. Pinned tables, columns, geometry,
-- checks, foreign keys, indexes, triggers, seeds, and forbidden-column absence
-- are asserted here.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'network_operators', 'network_facilities', 'network_ixps',
        'network_facility_operators', 'network_ixp_members',
        'network_ixp_facilities', 'network_import_runs'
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
        'network_operators:id:bigint:NO',
        'network_operators:source_key:text:NO',
        'network_operators:external_id:text:NO',
        'network_operators:name:text:NO',
        'network_operators:normalized_name:text:NO',
        'network_operators:asn:bigint:YES',
        'network_operators:operator_type:text:NO',
        'network_operators:country_code:character:YES',
        'network_operators:info_traffic:text:YES',
        'network_operators:info_scope:text:YES',
        'network_operators:info_types:ARRAY:NO',
        'network_operators:info_prefixes4:integer:YES',
        'network_operators:info_prefixes6:integer:YES',
        'network_operators:fetched_at:timestamp with time zone:NO',
        'network_operators:active:boolean:NO',
        'network_operators:created_at:timestamp with time zone:NO',
        'network_operators:updated_at:timestamp with time zone:NO',
        'network_facilities:id:bigint:NO',
        'network_facilities:source_key:text:NO',
        'network_facilities:external_id:text:NO',
        'network_facilities:name:text:NO',
        'network_facilities:operator_id:bigint:YES',
        'network_facilities:city_id:bigint:YES',
        'network_facilities:city_name:text:YES',
        'network_facilities:country_code:character:YES',
        'network_facilities:facility_type:text:NO',
        'network_facilities:location_precision:text:NO',
        'network_facilities:status:text:NO',
        'network_facilities:net_count:integer:YES',
        'network_facilities:ix_count:integer:YES',
        'network_facilities:carrier_count:integer:YES',
        'network_facilities:fetched_at:timestamp with time zone:NO',
        'network_facilities:active:boolean:NO',
        'network_facilities:created_at:timestamp with time zone:NO',
        'network_facilities:updated_at:timestamp with time zone:NO',
        'network_ixps:id:bigint:NO',
        'network_ixps:source_key:text:NO',
        'network_ixps:external_id:text:NO',
        'network_ixps:name:text:NO',
        'network_ixps:operator_id:bigint:YES',
        'network_ixps:city_id:bigint:YES',
        'network_ixps:city_name:text:YES',
        'network_ixps:country_code:character:YES',
        'network_ixps:location_precision:text:NO',
        'network_ixps:status:text:NO',
        'network_ixps:net_count:integer:YES',
        'network_ixps:fac_count:integer:YES',
        'network_ixps:fetched_at:timestamp with time zone:NO',
        'network_ixps:active:boolean:NO',
        'network_ixps:created_at:timestamp with time zone:NO',
        'network_ixps:updated_at:timestamp with time zone:NO',
        'network_facility_operators:facility_id:bigint:NO',
        'network_facility_operators:operator_id:bigint:NO',
        'network_facility_operators:role:text:NO',
        'network_facility_operators:source_key:text:NO',
        'network_facility_operators:fetched_at:timestamp with time zone:NO',
        'network_facility_operators:active:boolean:NO',
        'network_ixp_members:ixp_id:bigint:NO',
        'network_ixp_members:operator_id:bigint:NO',
        'network_ixp_members:source_key:text:NO',
        'network_ixp_members:port_count:integer:NO',
        'network_ixp_members:operational_port_count:integer:NO',
        'network_ixp_members:rs_peer_port_count:integer:NO',
        'network_ixp_members:declared_speed_mbps:bigint:NO',
        'network_ixp_members:operational_speed_mbps:bigint:NO',
        'network_ixp_members:fetched_at:timestamp with time zone:NO',
        'network_ixp_members:active:boolean:NO',
        'network_ixp_facilities:ixp_id:bigint:NO',
        'network_ixp_facilities:facility_id:bigint:NO',
        'network_ixp_facilities:source_key:text:NO',
        'network_ixp_facilities:fetched_at:timestamp with time zone:NO',
        'network_ixp_facilities:active:boolean:NO',
        'network_import_runs:id:bigint:NO',
        'network_import_runs:source_key:text:NO',
        'network_import_runs:import_kind:text:NO',
        'network_import_runs:dataset_name:text:NO',
        'network_import_runs:dataset_version:text:YES',
        'network_import_runs:file_sha256:character:YES',
        'network_import_runs:record_counts:jsonb:NO',
        'network_import_runs:status:text:NO',
        'network_import_runs:error:text:YES',
        'network_import_runs:started_at:timestamp with time zone:NO',
        'network_import_runs:finished_at:timestamp with time zone:YES',
        'network_import_runs:created_at:timestamp with time zone:NO'
    ];
    tbl text;
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        expected_nullable := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = tbl
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION '%.% must be % nullable=%',
                tbl, col, expected_type, expected_nullable;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_import_runs'
          AND column_name = 'file_sha256' AND character_maximum_length = 64
    ) THEN
        RAISE EXCEPTION 'network_import_runs.file_sha256 must be char(64)';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_operators'
          AND column_name = 'info_types' AND udt_name = '_text'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_facilities'
          AND column_name = 'location' AND udt_name = 'geography'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_ixps'
          AND column_name = 'location' AND udt_name = 'geography'
    ) THEN
        RAISE EXCEPTION 'network tables must use text[] info_types and geography locations';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_operators'
          AND column_name = 'info_types' AND column_default ILIKE '''{}''::text[]'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_import_runs'
          AND column_name = 'record_counts' AND column_default ILIKE '''{}''::jsonb'
    ) THEN
        RAISE EXCEPTION 'network info_types/record_counts must default to empty arrays/objects';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_ixp_members'
          AND column_name = 'port_count' AND column_default = '0'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_ixp_members'
          AND column_name = 'operational_port_count' AND column_default = '0'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_ixp_members'
          AND column_name = 'rs_peer_port_count' AND column_default = '0'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_ixp_members'
          AND column_name = 'declared_speed_mbps' AND column_default = '0'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_ixp_members'
          AND column_name = 'operational_speed_mbps' AND column_default = '0'
    ) THEN
        RAISE EXCEPTION 'network_ixp_members aggregate counters must default to 0';
    END IF;
    IF EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name IN (
              'network_operators', 'network_facilities', 'network_ixps',
              'network_facility_operators', 'network_ixp_members',
              'network_ixp_facilities', 'network_import_runs'
          )
          AND (
              column_name IN (
                  'raw', 'email', 'phone', 'contact', 'contact_email',
                  'contact_phone', 'peer_ip', 'peer_address', 'next_hop',
                  'ip', 'ipaddr4', 'ipaddr6', 'address', 'address1',
                  'postcode', 'latitude', 'longitude', 'operator_customer',
                  'info_ratio', 'uuid', 'user_id', 'notes', 'website_url',
                  'as_path', 'geom', 'geometry'
              )
              OR column_name LIKE 'contact_%'
              OR column_name LIKE 'address%'
              OR column_name LIKE 'postcode%'
          )
    ) THEN
        RAISE EXCEPTION 'Wave 6 network tables must not have contact/raw/address/PII columns';
    END IF;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM geography_columns
        WHERE f_table_schema = 'public' AND f_table_name = 'network_facilities'
          AND f_geography_column = 'location'
          AND srid = 4326 AND type = 'Point'
    ) OR NOT EXISTS (
        SELECT 1 FROM geography_columns
        WHERE f_table_schema = 'public' AND f_table_name = 'network_ixps'
          AND f_geography_column = 'location'
          AND srid = 4326 AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) location columns on network_facilities/network_ixps';
    END IF;
    -- Facility/IXP locations are optional by schema design; pin that they stay
    -- nullable geography columns (never NOT NULL) while cities/boundaries stay
    -- NOT NULL in the 0061 block above.
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_facilities'
          AND column_name = 'location' AND is_nullable = 'YES'
    ) OR NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'network_ixps'
          AND column_name = 'location' AND is_nullable = 'YES'
    ) THEN
        RAISE EXCEPTION 'network_facilities/network_ixps.location must stay nullable geography';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_operators:network_operators_pkey:p:PRIMARY KEY (id)',
        'network_operators:network_operators_source_external_uq:u:UNIQUE (source_key, external_id)',
        'network_facilities:network_facilities_pkey:p:PRIMARY KEY (id)',
        'network_facilities:network_facilities_source_external_uq:u:UNIQUE (source_key, external_id)',
        'network_ixps:network_ixps_pkey:p:PRIMARY KEY (id)',
        'network_ixps:network_ixps_source_external_uq:u:UNIQUE (source_key, external_id)',
        'network_facility_operators:network_facility_operators_pkey:p:PRIMARY KEY (facility_id, operator_id, role, source_key)',
        'network_ixp_members:network_ixp_members_pkey:p:PRIMARY KEY (ixp_id, operator_id, source_key)',
        'network_ixp_facilities:network_ixp_facilities_pkey:p:PRIMARY KEY (ixp_id, facility_id, source_key)',
        'network_import_runs:network_import_runs_pkey:p:PRIMARY KEY (id)'
    ];
    tbl text;
    con text;
    def text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        def := substr(spec, length(tbl) + length(con) + 5);
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint c
            WHERE c.conname = con
              AND c.conrelid = to_regclass(format('public.%I', tbl))
              AND c.contype = split_part(spec, ':', 3)
              AND pg_get_constraintdef(c.oid) = def
        ) THEN
            RAISE EXCEPTION 'constraint %.% must be %', tbl, con, def;
        END IF;
    END LOOP;

    FOREACH spec IN ARRAY ARRAY[
        'network_operators:network_operators_source_key_fkey:source_catalog:a',
        'network_operators:network_operators_country_code_fkey:geo_countries:a',
        'network_facilities:network_facilities_source_key_fkey:source_catalog:a',
        'network_facilities:network_facilities_operator_id_fkey:network_operators:n',
        'network_facilities:network_facilities_city_id_fkey:network_cities:n',
        'network_facilities:network_facilities_country_code_fkey:geo_countries:a',
        'network_ixps:network_ixps_source_key_fkey:source_catalog:a',
        'network_ixps:network_ixps_operator_id_fkey:network_operators:n',
        'network_ixps:network_ixps_city_id_fkey:network_cities:n',
        'network_ixps:network_ixps_country_code_fkey:geo_countries:a',
        'network_facility_operators:network_facility_operators_facility_id_fkey:network_facilities:c',
        'network_facility_operators:network_facility_operators_operator_id_fkey:network_operators:c',
        'network_facility_operators:network_facility_operators_source_key_fkey:source_catalog:a',
        'network_ixp_members:network_ixp_members_ixp_id_fkey:network_ixps:c',
        'network_ixp_members:network_ixp_members_operator_id_fkey:network_operators:c',
        'network_ixp_members:network_ixp_members_source_key_fkey:source_catalog:a',
        'network_ixp_facilities:network_ixp_facilities_ixp_id_fkey:network_ixps:c',
        'network_ixp_facilities:network_ixp_facilities_facility_id_fkey:network_facilities:c',
        'network_ixp_facilities:network_ixp_facilities_source_key_fkey:source_catalog:a',
        'network_import_runs:network_import_runs_source_key_fkey:source_catalog:a'
    ] LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = 'f'
              AND confrelid = to_regclass(format('public.%I', split_part(spec, ':', 3)))
              AND confdeltype = split_part(spec, ':', 4)
        ) THEN
            RAISE EXCEPTION 'constraint %.% must reference % with delete action %',
                tbl, con, split_part(spec, ':', 3), split_part(spec, ':', 4);
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_operators:network_operators_operator_type_chk:CARRIER,FACILITY_OPERATOR,ISP,IXP,NETWORK,OTHER',
        'network_operators:network_operators_info_traffic_chk:0-20Mbps,20-100Mbps,100-1000Mbps,1-5Gbps,5-10Gbps,10-20Gbps,20-50Gbps,50-100Gbps,100-200Gbps,200-300Gbps,300-500Gbps,500-1000Gbps,1-5Tbps,5-10Tbps,10-20Tbps,20-50Tbps,50-100Tbps,100+Tbps',
        'network_operators:network_operators_info_scope_chk:Global,Regional,Europe,Africa,Asia Pacific,Australia,Middle East,North America,South America,Not Disclosed',
        'network_facilities:network_facilities_facility_type_chk:DATACENTER,COLOCATION,IXP_FACILITY,OTHER',
        'network_facilities:network_facilities_location_precision_chk:EXACT_PUBLIC,CITY,UNKNOWN',
        'network_facilities:network_facilities_status_chk:ACTIVE,PLANNED,DECOMMISSIONED,UNKNOWN',
        'network_ixps:network_ixps_location_precision_chk:EXACT_PUBLIC,CITY,UNKNOWN',
        'network_ixps:network_ixps_status_chk:ACTIVE,PLANNED,DECOMMISSIONED,UNKNOWN',
        'network_facility_operators:network_facility_operators_role_chk:NETWORK,CARRIER,IXP',
        'network_import_runs:network_import_runs_import_kind_chk:CITIES,BOUNDARIES,FACILITIES,ROUTES,LANDINGS,PERFORMANCE,ROUTING,METRICS,COVERAGE,ENERGY,HISTORY,CURATION',
        'network_import_runs:network_import_runs_status_chk:RUNNING,SUCCEEDED,FAILED'
    ];
    tbl text;
    con text;
    expected_labels text[];
BEGIN
    -- Compare label arrays after sorting both sides in the database so the
    -- closure check does not depend on migration ordering or collation.
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        expected_labels := string_to_array(split_part(spec, ':', 3), ',');
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint c
            WHERE c.conname = con
              AND c.conrelid = to_regclass(format('public.%I', tbl))
              AND c.contype = 'c'
              AND (
                  SELECT array_agg(m[1] ORDER BY m[1])
                  FROM regexp_matches(pg_get_constraintdef(c.oid), '''([^'']+)''', 'g') AS m
              ) = (
                  SELECT array_agg(label ORDER BY label)
                  FROM unnest(expected_labels) AS label
              )
        ) THEN
            RAISE EXCEPTION 'constraint %.% must allow exactly %', tbl, con, expected_labels;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_operators_name_chk'
          AND c.conrelid = to_regclass('public.network_operators')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(name)%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_operators_asn_chk'
          AND c.conrelid = to_regclass('public.network_operators')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%4294967295%'
          AND pg_get_constraintdef(c.oid) ILIKE '%1%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_operators_info_types_chk'
          AND c.conrelid = to_regclass('public.network_operators')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%cardinality(info_types)%'
          AND (
              SELECT array_agg(m[1] ORDER BY m[1])
              FROM regexp_matches(
                  pg_get_constraintdef(c.oid), '''([^'']+)''', 'g'
              ) AS m
          ) = (
              SELECT array_agg(label ORDER BY label)
              FROM unnest(ARRAY[
                  'NSP', 'Content', 'Cable/DSL/ISP', 'Enterprise',
                  'Educational/Research', 'Non-Profit', 'Route Server',
                  'Network Services', 'Route Collector', 'Government'
              ]) AS label
          )
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_operators_info_prefixes4_chk'
          AND c.conrelid = to_regclass('public.network_operators')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%info_prefixes4 >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_operators_info_prefixes6_chk'
          AND c.conrelid = to_regclass('public.network_operators')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%info_prefixes6 >= 0%'
    ) THEN
        RAISE EXCEPTION 'network_operators check constraints are incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_facilities_name_chk'
          AND c.conrelid = to_regclass('public.network_facilities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(name)%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_facilities_net_count_chk'
          AND c.conrelid = to_regclass('public.network_facilities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%net_count >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_facilities_ix_count_chk'
          AND c.conrelid = to_regclass('public.network_facilities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%ix_count >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_facilities_carrier_count_chk'
          AND c.conrelid = to_regclass('public.network_facilities')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%carrier_count >= 0%'
    ) THEN
        RAISE EXCEPTION 'network_facilities count/name checks are incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixps_name_chk'
          AND c.conrelid = to_regclass('public.network_ixps')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%btrim(name)%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixps_net_count_chk'
          AND c.conrelid = to_regclass('public.network_ixps')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%net_count >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixps_fac_count_chk'
          AND c.conrelid = to_regclass('public.network_ixps')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%fac_count >= 0%'
    ) THEN
        RAISE EXCEPTION 'network_ixps count/name checks are incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixp_members_port_count_chk'
          AND c.conrelid = to_regclass('public.network_ixp_members')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%port_count >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixp_members_operational_port_count_chk'
          AND c.conrelid = to_regclass('public.network_ixp_members')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%operational_port_count >= 0%'
          AND pg_get_constraintdef(c.oid) ILIKE '%operational_port_count <= port_count%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixp_members_rs_peer_port_count_chk'
          AND c.conrelid = to_regclass('public.network_ixp_members')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%rs_peer_port_count >= 0%'
          AND pg_get_constraintdef(c.oid) ILIKE '%rs_peer_port_count <= port_count%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixp_members_declared_speed_mbps_chk'
          AND c.conrelid = to_regclass('public.network_ixp_members')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%declared_speed_mbps >= 0%'
    ) OR NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_ixp_members_operational_speed_mbps_chk'
          AND c.conrelid = to_regclass('public.network_ixp_members')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%operational_speed_mbps >= 0%'
          AND pg_get_constraintdef(c.oid) ILIKE '%operational_speed_mbps <= declared_speed_mbps%'
    ) THEN
        RAISE EXCEPTION 'network_ixp_members invariant checks are incomplete';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_import_runs_record_counts_chk'
          AND c.conrelid = to_regclass('public.network_import_runs')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) ILIKE '%jsonb_typeof(record_counts)%'
          AND pg_get_constraintdef(c.oid) ILIKE '%object%'
    ) THEN
        RAISE EXCEPTION 'network_import_runs record_counts must enforce a jsonb object';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_operators_normalized_idx:network_operators:btree:normalized_name',
        'network_operators_asn_idx:network_operators:btree:asn',
        'network_operators_country_idx:network_operators:btree:country_code',
        'network_operators_type_idx:network_operators:btree:operator_type',
        'network_operators_info_types_gin:network_operators:gin:info_types',
        'network_operators_info_traffic_idx:network_operators:btree:info_traffic',
        'network_facilities_location_gist:network_facilities:gist:location',
        'network_facilities_country_idx:network_facilities:btree:country_code',
        'network_facilities_source_idx:network_facilities:btree:source_key',
        'network_facilities_city_idx:network_facilities:btree:city_id',
        'network_facilities_status_idx:network_facilities:btree:status',
        'network_ixps_location_gist:network_ixps:gist:location',
        'network_ixps_country_idx:network_ixps:btree:country_code',
        'network_ixps_source_idx:network_ixps:btree:source_key',
        'network_ixps_city_idx:network_ixps:btree:city_id',
        'network_ixps_status_idx:network_ixps:btree:status',
        'network_facility_operators_operator_idx:network_facility_operators:btree:operator_id',
        'network_ixp_members_operator_idx:network_ixp_members:btree:operator_id',
        'network_ixp_facilities_facility_idx:network_ixp_facilities:btree:facility_id',
        'network_import_runs_source_started_idx:network_import_runs:btree:source_key'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'missing % index % on public.% (%)',
                method, idx, tbl, first_col;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'network_operators_asn_idx'
          AND tc.relname = 'network_operators'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid
          AND i.indpred IS NOT NULL
          AND pg_get_expr(i.indpred, i.indrelid) ILIKE '%asn IS NOT NULL%'
    ) THEN
        RAISE EXCEPTION 'network_operators_asn_idx must be partial WHERE asn IS NOT NULL';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        JOIN pg_class ic ON ic.oid = i.indexrelid
        JOIN pg_class tc ON tc.oid = i.indrelid
        WHERE ic.relname = 'network_import_runs_source_started_idx'
          AND tc.relname = 'network_import_runs'
          AND tc.relnamespace = 'public'::regnamespace
          AND i.indisvalid AND i.indnkeyatts = 2
          AND pg_get_indexdef(i.indexrelid, 1, true) = 'source_key'
          AND pg_get_indexdef(i.indexrelid, 2, true) = 'started_at'
          AND pg_get_indexdef(i.indexrelid) LIKE '%started_at DESC%'
    ) THEN
        RAISE EXCEPTION 'network_import_runs_source_started_idx must be (source_key, started_at DESC)';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_operators:network_operators_set_updated_at',
        'network_facilities:network_facilities_set_updated_at',
        'network_ixps:network_ixps_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1
              AND (t.tgtype & 2) = 2
              AND (t.tgtype & 16) = 16
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    seed record;
BEGIN
    FOR seed IN
        SELECT *
        FROM (VALUES
            (
                'GEONAMES', 'GeoNames', 'NETWORK_INFRA', 'CC BY 4.0',
                '© GeoNames (https://www.geonames.org/)', true, 'FREE_NO_KEY',
                true, 'https://www.geonames.org/', 'approved', false,
                'WEEKLY', 3600, 4, 1209600, 'MEDIUM'
            ),
            (
                'GHSL_UCDB', 'GHSL Urban Centre Database R2024A',
                'NETWORK_INFRA', 'CC BY 4.0',
                '© European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0)',
                true, 'FREE_NO_KEY', true,
                'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
                'approved', false, 'YEARLY', 2592000, 1, 31536000, 'HIGH'
            ),
            (
                'EUROSTAT_GISCO', 'Eurostat GISCO statistical units',
                'NETWORK_INFRA',
                'Eurostat/GISCO non-commercial use (© EuroGeographics for the administrative boundaries)',
                '© EuroGeographics for the administrative boundaries; Eurostat/GISCO',
                true, 'FREE_NO_KEY', true,
                'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
                'approved', false, 'YEARLY', 2592000, 1, 31536000, 'HIGH'
            ),
            (
                'WIKIDATA', 'Wikidata', 'NETWORK_INFRA', 'CC0 1.0',
                'Wikidata (https://www.wikidata.org/)', true, 'FREE_NO_KEY',
                true, 'https://www.wikidata.org/wiki/Wikidata:Licensing',
                'approved', false, 'WEEKLY', 3600, 4, 1209600, 'MEDIUM'
            )
        ) AS e (
            key, name, category, license, attribution, enabled, auth_mode,
            key_free, terms_url, license_status, consent_required,
            data_freshness, refresh_interval_secs, daily_budget,
            stale_after_secs, confidence
        )
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM source_catalog s
            WHERE s.key = seed.key
              AND s.name = seed.name
              AND s.category = seed.category
              AND s.license IS NOT DISTINCT FROM seed.license
              AND s.attribution IS NOT DISTINCT FROM seed.attribution
              AND s.enabled = seed.enabled
              AND s.auth_mode = seed.auth_mode
              AND s.key_free = seed.key_free
              AND s.terms_url IS NOT DISTINCT FROM seed.terms_url
              AND s.license_status = seed.license_status
              AND s.consent_required = seed.consent_required
              AND s.data_freshness = seed.data_freshness
              AND s.refresh_interval_secs = seed.refresh_interval_secs
              AND s.daily_budget = seed.daily_budget
              AND s.stale_after_secs = seed.stale_after_secs
              AND s.confidence = seed.confidence
        ) THEN
            RAISE EXCEPTION 'network source seed % is incomplete', seed.key;
        END IF;
    END LOOP;

    -- Pin the full migration 0060/0062 privacy_review text exactly (not by
    -- substring/ILIKE). WIKIDATA intentionally keeps the pre-existing 0062
    -- wording: both migrations are already deployed and sqlx checksums forbid
    -- rewriting them; the disposition is documented in
    -- docs/runbooks/network-data.md. Any wording change requires a new migration.
    IF NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'EUROSTAT_GISCO'
          AND privacy_review = 'Brak danych osobowych; zaakceptowane 2026-12-18 warunki niekomercyjne GISCO: projekt wyłącznie niekomercyjny/badawczy, wymagana widoczna atrybucja „© EuroGeographics for the administrative boundaries”; użycie komercyjne wykluczone (wymagałoby licencji EuroGeographics).'
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'WIKIDATA'
          AND privacy_review = 'CC0; import wyłącznie allowlistowanych pól o obiektach/operatorach/kablach (bez osób fizycznych, kontaktów i notatek); opcjonalne wzbogacenie metadanych, nie źródło geometrii tras.'
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'GEONAMES'
          AND privacy_review = 'Brak danych osobowych; publiczne nazwy miejscowości, współrzędne, populacja i strefa czasowa; bez nazw użytkowników.'
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'GHSL_UCDB'
          AND privacy_review = 'Brak danych osobowych; zagregowane dane urban centres i populacja.'
    ) THEN
        RAISE EXCEPTION 'network source privacy reviews do not match migration 0062';
    END IF;

    IF (
        SELECT count(*) FROM source_catalog
        WHERE category = 'NETWORK_INFRA'
          AND key IN ('GEONAMES','GHSL_UCDB','EUROSTAT_GISCO','WIKIDATA','PEERINGDB')
    ) <> 5 THEN
        RAISE EXCEPTION 'Wave 6 must keep its five NETWORK_INFRA source seeds';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE worker = 'geonames-cities-europe'
          AND source_key = 'GEONAMES'
          AND category = 'NETWORK_INFRA'
          AND data_category = 'NETWORK_CITIES'
          AND worker_kind = 'FETCH_SYNC'
          AND fetch_mode = 'HTTP_ZIP'
          AND deployment_kind = 'service'
          AND health_mode = 'interval'
          AND endpoint = 'https://download.geonames.org/export/dump/cities15000.zip'
          AND schedule = '604800s'
          AND priority = 60
          AND enabled = true
          AND needs_network = true
          AND needs_secrets = false
          AND secret_env_prefix IS NULL
          AND retention_days = 3650
    ) THEN
        RAISE EXCEPTION 'geonames-cities-europe worker seed does not match migration 0062';
    END IF;

    IF (SELECT count(*) FROM source_freshness WHERE
        (source_key, data_freshness) IN (
            ('GEONAMES', 'WEEKLY'),
            ('GHSL_UCDB', 'YEARLY'),
            ('EUROSTAT_GISCO', 'YEARLY'),
            ('WIKIDATA', 'WEEKLY')
        )) <> 4 THEN
        RAISE EXCEPTION 'one or more network source_freshness seeds are missing';
    END IF;
END
$$;

-- 0061/0062 network bigserial sequences: six sequences exist and own the
-- serial id defaults on their tables. Grant matrix is pinned by
-- check-db-roles.sh and the api-server schema tests.
DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_cities_id_seq:network_cities:id',
        'network_city_boundaries_id_seq:network_city_boundaries:id',
        'network_operators_id_seq:network_operators:id',
        'network_facilities_id_seq:network_facilities:id',
        'network_ixps_id_seq:network_ixps:id',
        'network_import_runs_id_seq:network_import_runs:id'
    ];
    seq text;
    tbl text;
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        seq := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        col := split_part(spec, ':', 3);
        IF to_regclass(format('public.%I', seq)) IS NULL THEN
            RAISE EXCEPTION 'missing sequence %', seq;
        END IF;
        IF pg_get_serial_sequence(format('public.%I', tbl), col)
            IS DISTINCT FROM format('public.%I', seq) THEN
            RAISE EXCEPTION 'sequence % must own the serial default for public.%.%',
                seq, tbl, col;
        END IF;
    END LOOP;
END
$$;

-- 0063 consolidated network backbone schema: tables, columns, geometry,
-- constraints, indexes, triggers, source/worker seeds, enum extensions, and
-- sequence ownership are pinned here.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM _sqlx_migrations WHERE version = 63 AND success
    ) THEN
        RAISE EXCEPTION 'migration 0063 must be applied successfully';
    END IF;
END
$$;

DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY[
        'network_landing_points', 'network_routes', 'network_route_segments',
        'network_route_landings', 'network_country_bandwidth',
        'network_performance_samples', 'network_asns', 'network_prefixes',
        'network_peering_edges', 'network_routing_observations',
        'network_outage_events', 'network_network_metrics',
        'network_ixp_traffic_samples', 'network_coverage_units',
        'network_coverage_stats', 'network_facility_energy',
        'network_facility_context', 'network_entity_snapshots',
        'network_change_events', 'network_trend_points', 'network_watchlist',
        'network_curation_rules'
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
        'network_landing_points:id:bigint:NO',
        'network_landing_points:source_key:text:NO',
        'network_landing_points:external_id:text:NO',
        'network_landing_points:name:text:NO',
        'network_landing_points:city_id:bigint:YES',
        'network_landing_points:city_name:text:YES',
        'network_landing_points:country_code:character:YES',
        'network_landing_points:scope:text:NO',
        'network_landing_points:external_country_code:character:YES',
        'network_landing_points:external_country_name:text:YES',
        'network_landing_points:location:USER-DEFINED:YES',
        'network_landing_points:location_precision:text:NO',
        'network_landing_points:status:text:NO',
        'network_landing_points:fetched_at:timestamp with time zone:NO',
        'network_landing_points:active:boolean:NO',
        'network_landing_points:created_at:timestamp with time zone:NO',
        'network_landing_points:updated_at:timestamp with time zone:NO',
        'network_routes:id:bigint:NO',
        'network_routes:source_key:text:NO',
        'network_routes:external_id:text:NO',
        'network_routes:name:text:NO',
        'network_routes:normalized_name:text:NO',
        'network_routes:route_type:text:NO',
        'network_routes:status:text:NO',
        'network_routes:cross_border:boolean:NO',
        'network_routes:owners:ARRAY:NO',
        'network_routes:length_km:numeric:YES',
        'network_routes:capacity_gbps:numeric:YES',
        'network_routes:fiber_pairs:smallint:YES',
        'network_routes:rfs_year:smallint:YES',
        'network_routes:confidence:text:NO',
        'network_routes:fetched_at:timestamp with time zone:NO',
        'network_routes:active:boolean:NO',
        'network_routes:created_at:timestamp with time zone:NO',
        'network_routes:updated_at:timestamp with time zone:NO',
        'network_route_segments:id:bigint:NO',
        'network_route_segments:route_id:bigint:NO',
        'network_route_segments:source_key:text:NO',
        'network_route_segments:external_id:text:YES',
        'network_route_segments:from_city_id:bigint:YES',
        'network_route_segments:to_city_id:bigint:YES',
        'network_route_segments:from_landing_id:bigint:YES',
        'network_route_segments:to_landing_id:bigint:YES',
        'network_route_segments:from_country_code:character:YES',
        'network_route_segments:to_country_code:character:YES',
        'network_route_segments:geometry_kind:text:NO',
        'network_route_segments:is_approximate:boolean:NO',
        'network_route_segments:geom:USER-DEFINED:NO',
        'network_route_segments:confidence:text:NO',
        'network_route_segments:fetched_at:timestamp with time zone:NO',
        'network_route_segments:active:boolean:NO',
        'network_route_segments:created_at:timestamp with time zone:NO',
        'network_route_segments:updated_at:timestamp with time zone:NO',
        'network_route_landings:route_id:bigint:NO',
        'network_route_landings:landing_id:bigint:NO',
        'network_route_landings:source_key:text:NO',
        'network_route_landings:sequence:smallint:NO',
        'network_route_landings:active:boolean:NO',
        'network_route_landings:fetched_at:timestamp with time zone:NO',
        'network_country_bandwidth:id:bigint:NO',
        'network_country_bandwidth:country_code:character:NO',
        'network_country_bandwidth:year:smallint:NO',
        'network_country_bandwidth:indicator:text:NO',
        'network_country_bandwidth:value:numeric:NO',
        'network_country_bandwidth:unit:text:NO',
        'network_country_bandwidth:source_key:text:NO',
        'network_country_bandwidth:fetched_at:timestamp with time zone:NO',
        'network_country_bandwidth:active:boolean:NO',
        'network_country_bandwidth:created_at:timestamp with time zone:NO',
        'network_country_bandwidth:updated_at:timestamp with time zone:NO',
        'network_performance_samples:id:bigint:NO',
        'network_performance_samples:source_key:text:NO',
        'network_performance_samples:country_code:character:NO',
        'network_performance_samples:city_id:bigint:YES',
        'network_performance_samples:city_name:text:YES',
        'network_performance_samples:operator_id:bigint:YES',
        'network_performance_samples:operator_key:text:NO',
        'network_performance_samples:operator_name:text:YES',
        'network_performance_samples:network_kind:text:NO',
        'network_performance_samples:period_start:date:NO',
        'network_performance_samples:period_end:date:NO',
        'network_performance_samples:sample_count:bigint:NO',
        'network_performance_samples:median_download_mbps:numeric:YES',
        'network_performance_samples:median_upload_mbps:numeric:YES',
        'network_performance_samples:median_latency_ms:numeric:YES',
        'network_performance_samples:fetched_at:timestamp with time zone:NO',
        'network_performance_samples:active:boolean:NO',
        'network_performance_samples:created_at:timestamp with time zone:NO',
        'network_performance_samples:updated_at:timestamp with time zone:NO',
        'network_asns:id:bigint:NO',
        'network_asns:asn:bigint:NO',
        'network_asns:name:text:NO',
        'network_asns:normalized_name:text:NO',
        'network_asns:country_code:character:YES',
        'network_asns:operator_id:bigint:YES',
        'network_asns:source_key:text:NO',
        'network_asns:fetched_at:timestamp with time zone:NO',
        'network_asns:active:boolean:NO',
        'network_asns:created_at:timestamp with time zone:NO',
        'network_asns:updated_at:timestamp with time zone:NO',
        'network_prefixes:id:bigint:NO',
        'network_prefixes:prefix:cidr:NO',
        'network_prefixes:af:smallint:NO',
        'network_prefixes:origin_asn:bigint:YES',
        'network_prefixes:origin_asn_id:bigint:YES',
        'network_prefixes:rpki_status:text:NO',
        'network_prefixes:source_key:text:NO',
        'network_prefixes:observed_at:date:NO',
        'network_prefixes:fetched_at:timestamp with time zone:NO',
        'network_prefixes:active:boolean:NO',
        'network_prefixes:created_at:timestamp with time zone:NO',
        'network_prefixes:updated_at:timestamp with time zone:NO',
        'network_peering_edges:id:bigint:NO',
        'network_peering_edges:from_asn_id:bigint:NO',
        'network_peering_edges:to_asn_id:bigint:NO',
        'network_peering_edges:relationship:text:NO',
        'network_peering_edges:source_key:text:NO',
        'network_peering_edges:observed_at:date:NO',
        'network_peering_edges:collectors_count:integer:NO',
        'network_peering_edges:fetched_at:timestamp with time zone:NO',
        'network_peering_edges:active:boolean:NO',
        'network_peering_edges:created_at:timestamp with time zone:NO',
        'network_peering_edges:updated_at:timestamp with time zone:NO',
        'network_routing_observations:id:bigint:NO',
        'network_routing_observations:source_key:text:NO',
        'network_routing_observations:collector:text:NO',
        'network_routing_observations:peer_asn:bigint:NO',
        'network_routing_observations:prefix:cidr:NO',
        'network_routing_observations:as_path:ARRAY:NO',
        'network_routing_observations:origin_asn:bigint:YES',
        'network_routing_observations:observed_at:timestamp with time zone:NO',
        'network_routing_observations:fetched_at:timestamp with time zone:NO',
        'network_routing_observations:active:boolean:NO',
        'network_outage_events:id:bigint:NO',
        'network_outage_events:source_key:text:NO',
        'network_outage_events:external_id:text:NO',
        'network_outage_events:title:text:NO',
        'network_outage_events:scope:text:NO',
        'network_outage_events:country_code:character:YES',
        'network_outage_events:asn:bigint:YES',
        'network_outage_events:city_id:bigint:YES',
        'network_outage_events:ixp_id:bigint:YES',
        'network_outage_events:severity:text:YES',
        'network_outage_events:started_at:timestamp with time zone:YES',
        'network_outage_events:ended_at:timestamp with time zone:YES',
        'network_outage_events:detected_at:timestamp with time zone:NO',
        'network_outage_events:source_url:text:YES',
        'network_outage_events:fetched_at:timestamp with time zone:NO',
        'network_outage_events:active:boolean:NO',
        'network_outage_events:created_at:timestamp with time zone:NO',
        'network_outage_events:updated_at:timestamp with time zone:NO',
        'network_network_metrics:id:bigint:NO',
        'network_network_metrics:source_key:text:NO',
        'network_network_metrics:scope:text:NO',
        'network_network_metrics:entity_code:text:NO',
        'network_network_metrics:metric:text:NO',
        'network_network_metrics:period_start:timestamp with time zone:NO',
        'network_network_metrics:period_end:timestamp with time zone:NO',
        'network_network_metrics:value:numeric:NO',
        'network_network_metrics:unit:text:NO',
        'network_network_metrics:fetched_at:timestamp with time zone:NO',
        'network_network_metrics:active:boolean:NO',
        'network_network_metrics:created_at:timestamp with time zone:NO',
        'network_network_metrics:updated_at:timestamp with time zone:NO',
        'network_ixp_traffic_samples:id:bigint:NO',
        'network_ixp_traffic_samples:source_key:text:NO',
        'network_ixp_traffic_samples:ixp_id:bigint:YES',
        'network_ixp_traffic_samples:ixp_external_id:text:NO',
        'network_ixp_traffic_samples:metric:text:NO',
        'network_ixp_traffic_samples:period_start:date:NO',
        'network_ixp_traffic_samples:period_end:date:NO',
        'network_ixp_traffic_samples:value:numeric:NO',
        'network_ixp_traffic_samples:sample_kind:text:NO',
        'network_ixp_traffic_samples:fetched_at:timestamp with time zone:NO',
        'network_ixp_traffic_samples:active:boolean:NO',
        'network_ixp_traffic_samples:created_at:timestamp with time zone:NO',
        'network_ixp_traffic_samples:updated_at:timestamp with time zone:NO',
        'network_coverage_units:id:bigint:NO',
        'network_coverage_units:source_key:text:NO',
        'network_coverage_units:country_code:character:NO',
        'network_coverage_units:unit_code:text:NO',
        'network_coverage_units:unit_name:text:NO',
        'network_coverage_units:level:text:NO',
        'network_coverage_units:geom:USER-DEFINED:YES',
        'network_coverage_units:fetched_at:timestamp with time zone:NO',
        'network_coverage_units:active:boolean:NO',
        'network_coverage_units:created_at:timestamp with time zone:NO',
        'network_coverage_units:updated_at:timestamp with time zone:NO',
        'network_coverage_stats:id:bigint:NO',
        'network_coverage_stats:unit_id:bigint:NO',
        'network_coverage_stats:source_key:text:NO',
        'network_coverage_stats:technology:text:NO',
        'network_coverage_stats:metric:text:NO',
        'network_coverage_stats:value:numeric:NO',
        'network_coverage_stats:unit:text:NO',
        'network_coverage_stats:period_date:date:NO',
        'network_coverage_stats:geography_type:text:NO',
        'network_coverage_stats:fetched_at:timestamp with time zone:NO',
        'network_coverage_stats:active:boolean:NO',
        'network_coverage_stats:created_at:timestamp with time zone:NO',
        'network_coverage_stats:updated_at:timestamp with time zone:NO',
        'network_facility_energy:id:bigint:NO',
        'network_facility_energy:facility_id:bigint:NO',
        'network_facility_energy:source_key:text:NO',
        'network_facility_energy:metric:text:NO',
        'network_facility_energy:value:numeric:NO',
        'network_facility_energy:unit:text:NO',
        'network_facility_energy:period_year:smallint:NO',
        'network_facility_energy:provenance:text:NO',
        'network_facility_energy:source_url:text:YES',
        'network_facility_energy:fetched_at:timestamp with time zone:NO',
        'network_facility_energy:active:boolean:NO',
        'network_facility_energy:created_at:timestamp with time zone:NO',
        'network_facility_energy:updated_at:timestamp with time zone:NO',
        'network_facility_context:id:bigint:NO',
        'network_facility_context:facility_id:bigint:NO',
        'network_facility_context:source_key:text:NO',
        'network_facility_context:context_type:text:NO',
        'network_facility_context:value:numeric:NO',
        'network_facility_context:unit:text:NO',
        'network_facility_context:period_year:smallint:YES',
        'network_facility_context:provenance:text:NO',
        'network_facility_context:fetched_at:timestamp with time zone:NO',
        'network_facility_context:active:boolean:NO',
        'network_facility_context:created_at:timestamp with time zone:NO',
        'network_facility_context:updated_at:timestamp with time zone:NO',
        'network_entity_snapshots:id:bigint:NO',
        'network_entity_snapshots:entity_type:text:NO',
        'network_entity_snapshots:entity_id:bigint:NO',
        'network_entity_snapshots:source_key:text:NO',
        'network_entity_snapshots:snapshot_date:date:NO',
        'network_entity_snapshots:safe_state:jsonb:NO',
        'network_entity_snapshots:fetched_at:timestamp with time zone:NO',
        'network_entity_snapshots:active:boolean:NO',
        'network_entity_snapshots:created_at:timestamp with time zone:NO',
        'network_entity_snapshots:updated_at:timestamp with time zone:NO',
        'network_change_events:id:bigint:NO',
        'network_change_events:entity_type:text:NO',
        'network_change_events:entity_id:bigint:NO',
        'network_change_events:entity_key:text:YES',
        'network_change_events:source_key:text:NO',
        'network_change_events:change_kind:text:NO',
        'network_change_events:changed_fields:ARRAY:NO',
        'network_change_events:before:jsonb:NO',
        'network_change_events:after:jsonb:NO',
        'network_change_events:snapshot_date:date:NO',
        'network_change_events:created_at:timestamp with time zone:NO',
        'network_trend_points:id:bigint:NO',
        'network_trend_points:entity_type:text:NO',
        'network_trend_points:entity_key:text:NO',
        'network_trend_points:metric:text:NO',
        'network_trend_points:period_date:date:NO',
        'network_trend_points:value:numeric:NO',
        'network_trend_points:unit:text:NO',
        'network_trend_points:source_key:text:NO',
        'network_trend_points:fetched_at:timestamp with time zone:NO',
        'network_trend_points:active:boolean:NO',
        'network_trend_points:created_at:timestamp with time zone:NO',
        'network_trend_points:updated_at:timestamp with time zone:NO',
        'network_watchlist:id:bigint:NO',
        'network_watchlist:user_id:uuid:NO',
        'network_watchlist:watchdog_id:uuid:NO',
        'network_watchlist:entity_type:text:NO',
        'network_watchlist:entity_key:text:NO',
        'network_watchlist:change_filter:text:NO',
        'network_watchlist:active:boolean:NO',
        'network_watchlist:created_at:timestamp with time zone:NO',
        'network_watchlist:updated_at:timestamp with time zone:NO',
        'network_curation_rules:id:bigint:NO',
        'network_curation_rules:action:text:NO',
        'network_curation_rules:entity_type:text:NO',
        'network_curation_rules:entity_id:bigint:YES',
        'network_curation_rules:target_id:bigint:YES',
        'network_curation_rules:conflict_key:text:YES',
        'network_curation_rules:reason:text:NO',
        'network_curation_rules:actor_user_id:uuid:YES',
        'network_curation_rules:active:boolean:NO',
        'network_curation_rules:created_at:timestamp with time zone:NO',
        'network_curation_rules:updated_at:timestamp with time zone:NO'
    ];
    tbl text;
    col text;
    expected_type text;
    expected_nullable text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        col := split_part(spec, ':', 2);
        expected_type := split_part(spec, ':', 3);
        expected_nullable := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM information_schema.columns c
            WHERE c.table_schema = 'public'
              AND c.table_name = tbl
              AND c.column_name = col
              AND c.data_type = expected_type
              AND c.is_nullable = expected_nullable
        ) THEN
            RAISE EXCEPTION '%.% must be % nullable=%',
                tbl, col, expected_type, expected_nullable;
        END IF;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM geography_columns
        WHERE f_table_schema = 'public' AND f_table_name = 'network_landing_points'
          AND f_geography_column = 'location'
          AND srid = 4326 AND type = 'Point'
    ) THEN
        RAISE EXCEPTION 'missing geography(Point,4326) column public.network_landing_points.location';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM geometry_columns
        WHERE f_table_schema = 'public' AND f_table_name = 'network_route_segments'
          AND f_geometry_column = 'geom'
          AND srid = 4326 AND upper(type) = 'LINESTRING'
    ) THEN
        RAISE EXCEPTION 'missing geometry(LineString,4326) column public.network_route_segments.geom';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM geometry_columns
        WHERE f_table_schema = 'public' AND f_table_name = 'network_coverage_units'
          AND f_geometry_column = 'geom'
          AND srid = 4326 AND upper(type) = 'MULTIPOLYGON'
    ) THEN
        RAISE EXCEPTION 'missing geometry(MultiPolygon,4326) column public.network_coverage_units.geom';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_landing_points:network_landing_points_pkey',
        'network_landing_points:network_landing_points_source_external_uq',
        'network_landing_points:network_landing_points_name_chk',
        'network_landing_points:network_landing_points_precision_geom_chk',
        'network_landing_points:network_landing_points_scope_chk',
        'network_routes:network_routes_pkey',
        'network_routes:network_routes_source_external_uq',
        'network_routes:network_routes_name_chk',
        'network_routes:network_routes_owners_chk',
        'network_routes:network_routes_length_chk',
        'network_routes:network_routes_capacity_chk',
        'network_routes:network_routes_fiber_pairs_chk',
        'network_routes:network_routes_rfs_chk',
        'network_route_segments:network_route_segments_pkey',
        'network_route_segments:network_route_segments_source_uq',
        'network_route_segments:network_route_segments_approx_chk',
        'network_route_segments:network_route_segments_endpoint_chk',
        'network_route_landings:network_route_landings_pkey',
        'network_country_bandwidth:network_country_bandwidth_pkey',
        'network_country_bandwidth:network_country_bandwidth_source_uq',
        'network_country_bandwidth:network_country_bandwidth_year_chk',
        'network_country_bandwidth:network_country_bandwidth_unit_chk',
        'network_performance_samples:network_performance_samples_pkey',
        'network_performance_samples:network_performance_samples_source_uq',
        'network_performance_samples:network_performance_samples_period_chk',
        'network_performance_samples:network_performance_samples_metric_chk',
        'network_performance_samples:network_performance_samples_operator_key_chk',
        'network_performance_samples:network_performance_samples_operator_name_chk',
        'network_asns:network_asns_pkey',
        'network_asns:network_asns_asn_key',
        'network_asns:network_asns_asn_chk',
        'network_asns:network_asns_name_chk',
        'network_prefixes:network_prefixes_pkey',
        'network_prefixes:network_prefixes_uq',
        'network_prefixes:network_prefixes_family_chk',
        'network_peering_edges:network_peering_edges_pkey',
        'network_peering_edges:network_peering_edges_uq',
        'network_peering_edges:network_peering_edges_self_chk',
        'network_routing_observations:network_routing_observations_pkey',
        'network_routing_observations:network_routing_observations_uq',
        'network_outage_events:network_outage_events_pkey',
        'network_outage_events:network_outage_events_uq',
        'network_outage_events:network_outage_events_entity_chk',
        'network_outage_events:network_outage_events_title_chk',
        'network_outage_events:network_outage_events_ended_chk',
        'network_network_metrics:network_network_metrics_pkey',
        'network_network_metrics:network_network_metrics_uq',
        'network_network_metrics:network_network_metrics_period_chk',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_pkey',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_uq',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_period_chk',
        'network_coverage_units:network_coverage_units_pkey',
        'network_coverage_units:network_coverage_units_uq',
        'network_coverage_units:network_coverage_units_name_chk',
        'network_coverage_stats:network_coverage_stats_pkey',
        'network_coverage_stats:network_coverage_stats_uq',
        'network_facility_energy:network_facility_energy_pkey',
        'network_facility_energy:network_facility_energy_source_uq',
        'network_facility_energy:network_facility_energy_pue_chk',
        'network_facility_energy:network_facility_energy_source_url_chk',
        'network_facility_context:network_facility_context_pkey',
        'network_facility_context:network_facility_context_uq',
        'network_entity_snapshots:network_entity_snapshots_pkey',
        'network_entity_snapshots:network_entity_snapshots_uq',
        'network_change_events:network_change_events_pkey',
        'network_change_events:network_change_events_uq',
        'network_trend_points:network_trend_points_pkey',
        'network_trend_points:network_trend_points_uq',
        'network_watchlist:network_watchlist_pkey',
        'network_watchlist:network_watchlist_uq',
        'network_curation_rules:network_curation_rules_pkey',
        'network_curation_rules:network_curation_target_chk'
    ];
    tbl text;
    con text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
        ) THEN
            RAISE EXCEPTION 'missing constraint %.%', tbl, con;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_landing_points:network_landing_points_scope_check:EUROPE,EXTERNAL',
        'network_landing_points:network_landing_points_location_precision_check:APPROXIMATE,CITY,EXACT_PUBLIC,UNKNOWN',
        'network_landing_points:network_landing_points_status_check:ACTIVE,UNDER_CONSTRUCTION,DECOMMISSIONED,PLANNED,UNKNOWN',
        'network_routes:network_routes_route_type_check:SUBMARINE_CABLE,TERRESTRIAL_FIBER',
        'network_routes:network_routes_status_check:ACTIVE,UNDER_CONSTRUCTION,DECOMMISSIONED,PLANNED,UNKNOWN',
        'network_routes:network_routes_confidence_check:HIGH,LOW,MEDIUM,UNKNOWN',
        'network_route_segments:network_route_segments_geometry_kind_check:CURVED_APPROX,SIMPLIFIED_GEOMETRY,SOURCE_GEOMETRY,STRAIGHT_APPROX',
        'network_route_segments:network_route_segments_confidence_check:HIGH,LOW,MEDIUM,UNKNOWN',
        'network_country_bandwidth:network_country_bandwidth_indicator_check:IT.NET.BNDW,IT.NET.BNDW.PC',
        'network_country_bandwidth:network_country_bandwidth_unit_check:Mbps,bps_per_user',
        'network_performance_samples:network_performance_samples_network_kind_check:ALL,FIXED,MOBILE',
        'network_prefixes:network_prefixes_rpki_status_check:INVALID,UNKNOWN,VALID',
        'network_peering_edges:network_peering_edges_relationship_check:DOWNSTREAM,PEER,UNKNOWN,UPSTREAM',
        'network_outage_events:network_outage_events_scope_check:ASN,COUNTRY',
        'network_network_metrics:network_network_metrics_scope_check:ASN,COUNTRY',
        'network_network_metrics:network_network_metrics_metric_check:ANOMALY_INDEX,JITTER_MS,LATENCY_MS,OUTAGE_SIGNAL,PACKET_LOSS_PCT,QUALITY_INDEX,TRAFFIC_INDEX',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_metric_check:TRAFFIC_GBPS_95TH,TRAFFIC_GBPS_AVG,TRAFFIC_GBPS_PEAK',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_sample_kind_check:CUSTOMER_SCOPED,PUBLIC_STATS',
        'network_coverage_units:network_coverage_units_level_check:COUNTRY,LAU,MUNICIPALITY,NUTS',
        'network_coverage_stats:network_coverage_stats_technology_check:4G,5G,5G_SA,DSL,FIXED,FTTC,FTTH,FWA,GIGABIT,HFC,VHCN',
        'network_coverage_stats:network_coverage_stats_metric_check:COVERAGE_PCT,MAX_DOWNLOAD_MBPS,MEDIAN_DOWNLOAD_MBPS,PREMISES_COVERED,PREMISES_TOTAL,TAKEUP_PCT',
        'network_coverage_stats:network_coverage_stats_unit_check:Mbps,percent,premises',
        'network_coverage_stats:network_coverage_stats_geography_type_check:INDOOR,OUTDOOR,PREMISES',
        'network_facility_energy:network_facility_energy_metric_check:ENERGY_KWH_YEAR,ERF,IT_POWER_KW,OCCUPANCY_PCT,PUE,RACK_COUNT,REF,TIER,TOTAL_POWER_MW,WATER_M3_YEAR,WUE_L_PER_KWH',
        'network_facility_energy:network_facility_energy_provenance_check:OPERATOR_DISCLOSURE,SELF_REPORTED,SOURCE',
        'network_facility_context:network_facility_context_context_type_check:GRID_PROXIMITY,POWER_PLANT_PROXIMITY,SOLAR_PVOUT,WATER_RISK,WIND_POWER_DENSITY',
        'network_facility_context:network_facility_context_provenance_check:DERIVED,SOURCE',
        'network_entity_snapshots:network_entity_snapshots_entity_type_check:ASN,CITY,COVERAGE_UNIT,FACILITY,IXP,LANDING,MEMBER,OPERATOR,ROUTE',
        'network_change_events:network_change_events_entity_type_check:ASN,CITY,COVERAGE_UNIT,FACILITY,IXP,LANDING,MEMBER,OPERATOR,ROUTE',
        'network_change_events:network_change_events_change_kind_check:CREATED,DEACTIVATED,REACTIVATED,UPDATED',
        'network_trend_points:network_trend_points_entity_type_check:CITY,COUNTRY,COVERAGE,IXP,ROUTE,SOURCE',
        -- Placeholder is a sentinel only: the 13 metric labels are maintained
        -- in the explicit ARRAY override below (the specs array uses
        -- comma-delimited labels), so the override is required to replace this
        -- marker before comparing against the database constraint definition.
        'network_trend_points:network_trend_points_metric_check:placeholder',
        'network_watchlist:network_watchlist_entity_type_check:ASN,CITY,COUNTRY,IXP,ROUTE,SOURCE',
        'network_watchlist:network_watchlist_change_filter_check:ANY,CAPACITY_CHANGED,COVERAGE_CHANGED,FRESHNESS_STALE,OUTAGE,ROUTE_CHANGED',
        'network_curation_rules:network_curation_rules_action_check:APPROXIMATE,DISMISS_CONFLICT,MERGE,SUPPRESS',
        'network_curation_rules:network_curation_rules_entity_type_check:ASN,CITY,CONFLICT,FACILITY,IXP,LANDING,OPERATOR,ROUTE'
    ];
    tbl text;
    con text;
    expected_labels text[];
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint c
        WHERE c.conname = 'network_prefixes_af_check'
          AND c.conrelid = to_regclass('public.network_prefixes')
          AND c.contype = 'c'
          AND pg_get_constraintdef(c.oid) LIKE '%af = ANY (ARRAY[4, 6])%'
    ) THEN
        RAISE EXCEPTION 'network_prefixes_af_check must allow only 4 and 6';
    END IF;

    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        expected_labels := string_to_array(substr(spec, length(tbl) + length(con) + 3), ',');
        -- Why the override is required: specs[] cannot carry the long metric
        -- allowlist without duplicating it across the parser, and the sentinel
        -- must never be treated as a real metric. This branch replaces the
        -- marker with the full allowlist and fails if the marker leaked into
        -- the actual constraint definition.
        IF con = 'network_trend_points_metric_check' THEN
            IF EXISTS (
                SELECT 1
                FROM pg_constraint c
                WHERE c.conname = con
                  AND c.conrelid = to_regclass(format('public.%I', tbl))
                  AND pg_get_constraintdef(c.oid) LIKE '%''placeholder''%'
            ) THEN
                RAISE EXCEPTION 'network_trend_points_metric_check must not contain placeholder; override required';
            END IF;
            expected_labels := ARRAY[
                'declared_ixp_speed_mbps','operational_ixp_speed_mbps',
                'declared_ixp_port_count','routes_active','landings_active',
                'landings_external','coverage_gigabit_pct','coverage_5g_pct',
                'coverage_ftth_pct','country_bandwidth_mbps',
                'country_bandwidth_bps_per_user','measured_median_download_mbps',
                'measured_median_latency_ms'
            ];
        END IF;
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint c
            WHERE c.conname = con
              AND c.conrelid = to_regclass(format('public.%I', tbl))
              AND c.contype = 'c'
              AND (
                  SELECT array_agg(m[1] ORDER BY m[1])
                  FROM regexp_matches(pg_get_constraintdef(c.oid), '''([^'']+)''', 'g') AS m
              ) = (
                  SELECT array_agg(label ORDER BY label)
                  FROM unnest(expected_labels) AS label
              )
        ) THEN
            RAISE EXCEPTION 'constraint %.% must allow exactly %', tbl, con, expected_labels;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_landing_points:network_landing_points_source_key_fkey:source_catalog:a',
        'network_landing_points:network_landing_points_city_id_fkey:network_cities:n',
        'network_landing_points:network_landing_points_country_code_fkey:geo_countries:a',
        'network_routes:network_routes_source_key_fkey:source_catalog:a',
        'network_route_segments:network_route_segments_route_id_fkey:network_routes:c',
        'network_route_segments:network_route_segments_source_key_fkey:source_catalog:a',
        'network_route_segments:network_route_segments_from_city_id_fkey:network_cities:n',
        'network_route_segments:network_route_segments_to_city_id_fkey:network_cities:n',
        'network_route_segments:network_route_segments_from_landing_id_fkey:network_landing_points:n',
        'network_route_segments:network_route_segments_to_landing_id_fkey:network_landing_points:n',
        'network_route_segments:network_route_segments_from_country_code_fkey:geo_countries:a',
        'network_route_segments:network_route_segments_to_country_code_fkey:geo_countries:a',
        'network_route_landings:network_route_landings_route_id_fkey:network_routes:c',
        'network_route_landings:network_route_landings_landing_id_fkey:network_landing_points:c',
        'network_route_landings:network_route_landings_source_key_fkey:source_catalog:a',
        'network_country_bandwidth:network_country_bandwidth_country_code_fkey:geo_countries:a',
        'network_country_bandwidth:network_country_bandwidth_source_key_fkey:source_catalog:a',
        'network_performance_samples:network_performance_samples_source_key_fkey:source_catalog:a',
        'network_performance_samples:network_performance_samples_country_code_fkey:geo_countries:a',
        'network_performance_samples:network_performance_samples_city_id_fkey:network_cities:n',
        'network_performance_samples:network_performance_samples_operator_id_fkey:network_operators:n',
        'network_asns:network_asns_country_code_fkey:geo_countries:a',
        'network_asns:network_asns_operator_id_fkey:network_operators:n',
        'network_asns:network_asns_source_key_fkey:source_catalog:a',
        'network_prefixes:network_prefixes_origin_asn_id_fkey:network_asns:n',
        'network_prefixes:network_prefixes_source_key_fkey:source_catalog:a',
        'network_peering_edges:network_peering_edges_from_asn_id_fkey:network_asns:c',
        'network_peering_edges:network_peering_edges_to_asn_id_fkey:network_asns:c',
        'network_peering_edges:network_peering_edges_source_key_fkey:source_catalog:a',
        'network_routing_observations:network_routing_observations_source_key_fkey:source_catalog:a',
        'network_outage_events:network_outage_events_source_key_fkey:source_catalog:a',
        'network_outage_events:network_outage_events_country_code_fkey:geo_countries:a',
        'network_outage_events:network_outage_events_city_id_fkey:network_cities:n',
        'network_outage_events:network_outage_events_ixp_id_fkey:network_ixps:n',
        'network_network_metrics:network_network_metrics_source_key_fkey:source_catalog:a',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_source_key_fkey:source_catalog:a',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_ixp_id_fkey:network_ixps:n',
        'network_coverage_units:network_coverage_units_source_key_fkey:source_catalog:a',
        'network_coverage_units:network_coverage_units_country_code_fkey:geo_countries:a',
        'network_coverage_stats:network_coverage_stats_unit_id_fkey:network_coverage_units:c',
        'network_coverage_stats:network_coverage_stats_source_key_fkey:source_catalog:a',
        'network_facility_energy:network_facility_energy_facility_id_fkey:network_facilities:c',
        'network_facility_energy:network_facility_energy_source_key_fkey:source_catalog:a',
        'network_facility_context:network_facility_context_facility_id_fkey:network_facilities:c',
        'network_facility_context:network_facility_context_source_key_fkey:source_catalog:a',
        'network_entity_snapshots:network_entity_snapshots_source_key_fkey:source_catalog:a',
        'network_change_events:network_change_events_source_key_fkey:source_catalog:a',
        'network_trend_points:network_trend_points_source_key_fkey:source_catalog:a',
        'network_watchlist:network_watchlist_user_id_fkey:users:c',
        'network_watchlist:network_watchlist_watchdog_id_fkey:watchdogs:c',
        'network_curation_rules:network_curation_rules_actor_user_id_fkey:users:n'
    ];
    tbl text;
    con text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_constraint
            WHERE conname = con
              AND conrelid = to_regclass(format('public.%I', tbl))
              AND contype = 'f'
              AND confrelid = to_regclass(format('public.%I', split_part(spec, ':', 3)))
              AND confdeltype = split_part(spec, ':', 4)
        ) THEN
            RAISE EXCEPTION 'constraint %.% must reference % with delete action %',
                tbl, con, split_part(spec, ':', 3), split_part(spec, ':', 4);
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_landing_points_location_gist:network_landing_points:gist:location',
        'network_landing_points_country_idx:network_landing_points:btree:country_code',
        'network_landing_points_scope_idx:network_landing_points:btree:scope',
        'network_landing_points_city_idx:network_landing_points:btree:city_id',
        'network_landing_points_source_idx:network_landing_points:btree:source_key',
        'network_routes_type_idx:network_routes:btree:route_type',
        'network_routes_status_idx:network_routes:btree:status',
        'network_routes_normalized_idx:network_routes:btree:normalized_name',
        'network_routes_owners_gin:network_routes:gin:owners',
        'network_routes_source_idx:network_routes:btree:source_key',
        'network_route_segments_geom_gist:network_route_segments:gist:geom',
        'network_route_segments_route_idx:network_route_segments:btree:route_id',
        'network_route_segments_from_city_idx:network_route_segments:btree:from_city_id',
        'network_route_segments_to_city_idx:network_route_segments:btree:to_city_id',
        'network_route_segments_from_landing_idx:network_route_segments:btree:from_landing_id',
        'network_route_segments_to_landing_idx:network_route_segments:btree:to_landing_id',
        'network_route_segments_countries_idx:network_route_segments:btree:from_country_code',
        'network_route_landings_landing_idx:network_route_landings:btree:landing_id',
        'network_country_bandwidth_country_idx:network_country_bandwidth:btree:country_code',
        'network_country_bandwidth_source_idx:network_country_bandwidth:btree:source_key',
        'network_performance_samples_country_idx:network_performance_samples:btree:country_code',
        'network_performance_samples_city_idx:network_performance_samples:btree:city_id',
        'network_performance_samples_operator_idx:network_performance_samples:btree:operator_id',
        'network_asns_normalized_idx:network_asns:btree:normalized_name',
        'network_asns_operator_idx:network_asns:btree:operator_id',
        'network_asns_country_idx:network_asns:btree:country_code',
        'network_prefixes_prefix_idx:network_prefixes:btree:prefix',
        'network_prefixes_origin_asn_idx:network_prefixes:btree:origin_asn_id',
        'network_prefixes_source_idx:network_prefixes:btree:source_key',
        'network_peering_edges_pair_idx:network_peering_edges:btree:from_asn_id',
        'network_routing_observations_observed_idx:network_routing_observations:btree:observed_at',
        'network_routing_observations_prefix_idx:network_routing_observations:btree:prefix',
        'network_outage_events_country_idx:network_outage_events:btree:country_code',
        'network_outage_events_asn_idx:network_outage_events:btree:asn',
        'network_outage_events_active_idx:network_outage_events:btree:active',
        'network_network_metrics_entity_idx:network_network_metrics:btree:scope',
        'network_ixp_traffic_samples_ixp_idx:network_ixp_traffic_samples:btree:ixp_id',
        'network_coverage_units_geom_gist:network_coverage_units:gist:geom',
        'network_coverage_units_country_idx:network_coverage_units:btree:country_code',
        'network_coverage_stats_unit_idx:network_coverage_stats:btree:unit_id',
        'network_coverage_stats_source_idx:network_coverage_stats:btree:source_key',
        'network_facility_energy_facility_idx:network_facility_energy:btree:facility_id',
        'network_facility_context_facility_idx:network_facility_context:btree:facility_id',
        'network_entity_snapshots_date_idx:network_entity_snapshots:btree:entity_type',
        'network_change_events_snapshot_idx:network_change_events:btree:snapshot_date',
        'network_trend_points_metric_idx:network_trend_points:btree:metric',
        'network_watchlist_user_idx:network_watchlist:btree:user_id',
        'network_curation_active_uq:network_curation_rules:btree:action',
        'network_curation_entity_idx:network_curation_rules:btree:entity_type'
    ];
    idx text;
    tbl text;
    method text;
    first_col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        idx := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        method := split_part(spec, ':', 3);
        first_col := split_part(spec, ':', 4);
        IF NOT EXISTS (
            SELECT 1
            FROM pg_index i
            JOIN pg_class ic ON ic.oid = i.indexrelid
            JOIN pg_class tc ON tc.oid = i.indrelid
            JOIN pg_am am ON am.oid = ic.relam
            WHERE ic.relname = idx
              AND tc.relname = tbl
              AND tc.relnamespace = 'public'::regnamespace
              AND am.amname = method
              AND i.indisvalid
              AND pg_get_indexdef(i.indexrelid, 1, true) = first_col
        ) THEN
            RAISE EXCEPTION 'missing % index % on public.% (%)',
                method, idx, tbl, first_col;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_landing_points:network_landing_points_set_updated_at',
        'network_routes:network_routes_set_updated_at',
        'network_route_segments:network_route_segments_set_updated_at',
        'network_country_bandwidth:network_country_bandwidth_set_updated_at',
        'network_performance_samples:network_performance_samples_set_updated_at',
        'network_asns:network_asns_set_updated_at',
        'network_prefixes:network_prefixes_set_updated_at',
        'network_peering_edges:network_peering_edges_set_updated_at',
        'network_outage_events:network_outage_events_set_updated_at',
        'network_network_metrics:network_network_metrics_set_updated_at',
        'network_ixp_traffic_samples:network_ixp_traffic_samples_set_updated_at',
        'network_coverage_units:network_coverage_units_set_updated_at',
        'network_coverage_stats:network_coverage_stats_set_updated_at',
        'network_facility_energy:network_facility_energy_set_updated_at',
        'network_facility_context:network_facility_context_set_updated_at',
        'network_entity_snapshots:network_entity_snapshots_set_updated_at',
        'network_trend_points:network_trend_points_set_updated_at',
        'network_watchlist:network_watchlist_set_updated_at',
        'network_curation_rules:network_curation_rules_set_updated_at'
    ];
    tbl text;
    trg text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        trg := split_part(spec, ':', 2);
        IF NOT EXISTS (
            SELECT 1 FROM pg_trigger t
            WHERE t.tgname = trg
              AND t.tgrelid = to_regclass(format('public.%I', tbl))
              AND NOT t.tgisinternal
              AND t.tgfoid = 'public.set_updated_at()'::regprocedure
              AND (t.tgtype & 1) = 1
              AND (t.tgtype & 2) = 2
              AND (t.tgtype & 16) = 16
        ) THEN
            RAISE EXCEPTION 'missing BEFORE UPDATE trigger % on public.%', trg, tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'public'
          AND table_name = ANY(ARRAY[
              'network_landing_points', 'network_routes', 'network_route_segments',
              'network_route_landings', 'network_country_bandwidth',
              'network_performance_samples', 'network_asns', 'network_prefixes',
              'network_peering_edges', 'network_routing_observations',
              'network_outage_events', 'network_network_metrics',
              'network_ixp_traffic_samples', 'network_coverage_units',
              'network_coverage_stats', 'network_facility_energy',
              'network_facility_context', 'network_entity_snapshots',
              'network_change_events', 'network_trend_points',
              'network_watchlist', 'network_curation_rules'
          ])
          AND (
              column_name IN (
                  'raw', 'email', 'phone', 'contact', 'contact_email',
                  'contact_phone', 'peer_ip', 'peer_address', 'next_hop',
                  'ip', 'ipaddr4', 'ipaddr6', 'address', 'address1',
                  'postcode', 'latitude', 'longitude', 'operator_customer'
              )
              OR column_name LIKE 'contact_%'
              OR column_name LIKE 'address%'
              OR column_name LIKE 'postcode%'
          )
    ) THEN
        RAISE EXCEPTION '0063 network tables must not have contact/raw/address columns';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'alert_events:alert_events_entity_chk:BTS_SITE,CHANNEL,NETWORK,REPEATER,SATELLITE,STATION,TEST',
        'user_favorites:user_favorites_type_chk:BTS_SITE,NETWORK_ASN,NETWORK_CITY,NETWORK_FACILITY,NETWORK_IXP,NETWORK_LANDING,NETWORK_ROUTE,REPEATER,STATION',
        'network_import_runs:network_import_runs_import_kind_chk:BOUNDARIES,CITIES,COVERAGE,CURATION,ENERGY,FACILITIES,HISTORY,LANDINGS,METRICS,PERFORMANCE,ROUTES,ROUTING'
    ];
    tbl text;
    con text;
    expected_labels text[];
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        con := split_part(spec, ':', 2);
        expected_labels := string_to_array(substr(spec, length(tbl) + length(con) + 3), ',');
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint c
            WHERE c.conname = con
              AND c.conrelid = to_regclass(format('public.%I', tbl))
              AND c.contype = 'c'
              AND (
                  SELECT array_agg(m[1] ORDER BY m[1])
                  FROM regexp_matches(pg_get_constraintdef(c.oid), '''([^'']+)''', 'g') AS m
              ) = (
                  SELECT array_agg(label ORDER BY label)
                  FROM unnest(expected_labels) AS label
              )
        ) THEN
            RAISE EXCEPTION 'constraint %.% must allow exactly %', tbl, con, expected_labels;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    seed_key text;
BEGIN
    -- Open/approved/enabled sources from migration 0063.
    FOREACH seed_key IN ARRAY ARRAY[
        'WORLD_BANK_BANDWIDTH', 'MLAB_NDT', 'OOKLA_OPEN', 'HELCOM_CABLES',
        'PCH_IXP_DIRECTORY', 'OONI', 'RTR_BROADBAND_ATLAS', 'ANACOM_COVERAGE',
        'WRI_POWER_PLANTS', 'CLOUDFLARE_RADAR', 'ROUTEVIEWS', 'ARCEP_COVERAGE',
        'OFCOM_CONNECTED_NATIONS', 'WRI_AQUEDUCT', 'GLOBAL_SOLAR_ATLAS',
        'GLOBAL_WIND_ATLAS', 'ITU_DATAHUB_BANDWIDTH'
    ]::text[] LOOP
        IF NOT EXISTS (
            SELECT 1 FROM source_catalog
            WHERE key = seed_key AND category = 'NETWORK_INFRA'
              AND license_status = 'approved' AND enabled = true
              AND consent_required = false
              AND COALESCE(btrim(license), '') <> ''
              AND COALESCE(btrim(attribution), '') <> ''
              AND COALESCE(btrim(terms_url), '') <> ''
              AND COALESCE(btrim(privacy_review), '') <> ''
        ) THEN
            RAISE EXCEPTION 'approved/enabled W7 source seed % is incomplete', seed_key;
        END IF;
    END LOOP;

    IF NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'OSM' AND category = 'GEOSPATIAL' AND enabled
          AND license_status = 'approved'
          AND refresh_interval_secs = 3600 AND daily_budget = 50
          AND privacy_review ILIKE '%Selektywne tagi OSM%'
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'EMODNET_HA' AND category = 'MARITIME' AND enabled
          AND license_status = 'approved'
          AND refresh_interval_secs = 3600 AND daily_budget = 50
          AND privacy_review ILIKE '%Wybiórcze pola WFS warstw kablowych%'
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'WIKIDATA' AND category = 'NETWORK_INFRA' AND enabled
          AND license_status = 'approved'
    ) THEN
        RAISE EXCEPTION 'OSM/EMODNET_HA/WIKIDATA source seeds do not match migration 0063';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'OPEN_FIBRE_DATA' AND category = 'NETWORK_INFRA'
          AND license_status = 'pending' AND enabled = false AND consent_required = false
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'RIPE_RIS' AND category = 'NETWORK_INFRA'
          AND license_status = 'pending' AND enabled = false AND consent_required = false
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'RIPESTAT' AND category = 'NETWORK_INFRA'
          AND license_status = 'pending' AND enabled = false AND consent_required = false
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'EU_EED_DC_REPORTING' AND category = 'NETWORK_INFRA'
          AND license_status = 'pending' AND enabled = false AND consent_required = false
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'IODA' AND category = 'NETWORK_INFRA'
          AND license_status = 'pending' AND enabled = false AND consent_required = true
    ) OR NOT EXISTS (
        SELECT 1 FROM source_catalog
        WHERE key = 'IXP_TRAFFIC_OPTIONAL' AND category = 'NETWORK_INFRA'
          AND license_status = 'pending' AND enabled = false AND consent_required = true
    ) THEN
        RAISE EXCEPTION 'pending W7 source seeds do not match migration 0063';
    END IF;

    IF (
        SELECT count(*) FROM source_catalog
        WHERE key = ANY(ARRAY[
            'IT_AGCOM_COVERAGE','OSPAR_ODIMS','ICES_DATA','UNEP_MAP',
            'GLOBAL_ENERGY_MONITOR','FCC_FSS','FCC_SUBMARINE_LANDING_LICENSES',
            'GREENCALCULUS_PUE_WUE','EDF_DC_BENCHMARKS','ENTSOE_TRANSPARENCY',
            'MARINE_REGIONS','NATURAL_EARTH'
        ])
          AND category = 'NETWORK_INFRA' AND license_status = 'approved'
          AND enabled = false AND consent_required = false
    ) <> 12 THEN
        RAISE EXCEPTION 'restored approved+disabled source seeds must total 12';
    END IF;

    IF (
        SELECT count(*) FROM source_catalog
        WHERE key = ANY(ARRAY[
            'RPKI_RIPE','NLR_ESIF_BENCHMARKS','BGP_TOOLS','ISOC_PULSE',
            'BEACONDB','CEF_TEN_T','EU_BROADBAND_COVERAGE',
            'EU_DESI_DIGITAL_DECADE','EU_NATIONAL_COVERAGE','TOPOLOGY_ZOO'
        ])
          AND category = 'NETWORK_INFRA' AND license_status = 'pending'
          AND enabled = false AND consent_required = false
    ) <> 10 THEN
        RAISE EXCEPTION 'restored pending+disabled source seeds must total 10';
    END IF;

    IF (
        SELECT count(*) FROM source_catalog
        WHERE key = ANY(ARRAY[
            'TELEGEOGRAPHY','INFRAPEDIA','DATACENTER_MAP','SUBMARINE_NETWORKS',
            'ITU_BBMAPS','IX_F_IXPDB','BAXTEL','CLOUDSCENE','DATACENTERS_COM',
            'FIBERLOCATOR','LIGHTSOURCE','VETRO_FIBERMAP','CAIDA_AS_RANK',
            'CAIDA_ITDK','CLOUD_CDN_POPS','ITU_SNS','FACILITY_ENERGY_PUBLIC'
        ])
          AND category = 'NETWORK_INFRA' AND license_status = 'pending'
          AND enabled = false AND consent_required = true
    ) <> 17 THEN
        RAISE EXCEPTION 'restored consent-required pending source seeds must total 17';
    END IF;

    IF EXISTS (
        SELECT 1 FROM source_catalog s
        WHERE s.key = ANY(ARRAY[
            'IT_AGCOM_COVERAGE','OSPAR_ODIMS','ICES_DATA','UNEP_MAP',
            'GLOBAL_ENERGY_MONITOR','FCC_FSS','FCC_SUBMARINE_LANDING_LICENSES',
            'GREENCALCULUS_PUE_WUE','EDF_DC_BENCHMARKS','ENTSOE_TRANSPARENCY',
            'MARINE_REGIONS','NATURAL_EARTH','RPKI_RIPE','NLR_ESIF_BENCHMARKS',
            'BGP_TOOLS','ISOC_PULSE','BEACONDB','CEF_TEN_T',
            'EU_BROADBAND_COVERAGE','EU_DESI_DIGITAL_DECADE',
            'EU_NATIONAL_COVERAGE','TOPOLOGY_ZOO','TELEGEOGRAPHY','INFRAPEDIA',
            'DATACENTER_MAP','SUBMARINE_NETWORKS','ITU_BBMAPS','IX_F_IXPDB',
            'BAXTEL','CLOUDSCENE','DATACENTERS_COM','FIBERLOCATOR',
            'LIGHTSOURCE','VETRO_FIBERMAP','CAIDA_AS_RANK','CAIDA_ITDK',
            'CLOUD_CDN_POPS','ITU_SNS','FACILITY_ENERGY_PUBLIC'
        ])
          AND (COALESCE(btrim(s.license), '') = ''
               OR COALESCE(btrim(s.attribution), '') = ''
               OR COALESCE(btrim(s.terms_url), '') = ''
               OR COALESCE(btrim(s.privacy_review), '') = '')
    ) THEN
        RAISE EXCEPTION 'restored source seeds must carry full licence/attribution/terms/privacy metadata';
    END IF;

    IF (SELECT count(*) FROM source_catalog WHERE category = 'NETWORK_INFRA') <> 67 THEN
        RAISE EXCEPTION 'migration 0063 NETWORK_INFRA source catalog must contain 67 rows';
    END IF;

    IF EXISTS (
        SELECT 1 FROM source_catalog
        WHERE license_status = 'approved' AND consent_required
    ) THEN
        RAISE EXCEPTION 'approved consent-required sources are forbidden';
    END IF;

    IF (SELECT count(*) FROM source_catalog WHERE key = 'OPENCELLID') <> 1
       OR NOT EXISTS (
           SELECT 1 FROM source_catalog
           WHERE key = 'OPENCELLID' AND enabled AND license_status = 'approved'
       ) THEN
        RAISE EXCEPTION 'OPENCELLID must remain a single approved+enabled seed from 0039';
    END IF;

    IF EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE source_key = ANY(ARRAY[
            'IT_AGCOM_COVERAGE','OSPAR_ODIMS','ICES_DATA','UNEP_MAP',
            'GLOBAL_ENERGY_MONITOR','FCC_FSS','FCC_SUBMARINE_LANDING_LICENSES',
            'GREENCALCULUS_PUE_WUE','EDF_DC_BENCHMARKS','ENTSOE_TRANSPARENCY',
            'MARINE_REGIONS','NATURAL_EARTH','RPKI_RIPE','NLR_ESIF_BENCHMARKS',
            'BGP_TOOLS','ISOC_PULSE','BEACONDB','CEF_TEN_T',
            'EU_BROADBAND_COVERAGE','EU_DESI_DIGITAL_DECADE',
            'EU_NATIONAL_COVERAGE','TOPOLOGY_ZOO','TELEGEOGRAPHY','INFRAPEDIA',
            'DATACENTER_MAP','SUBMARINE_NETWORKS','ITU_BBMAPS','IX_F_IXPDB',
            'BAXTEL','CLOUDSCENE','DATACENTERS_COM','FIBERLOCATOR',
            'LIGHTSOURCE','VETRO_FIBERMAP','CAIDA_AS_RANK','CAIDA_ITDK',
            'CLOUD_CDN_POPS','ITU_SNS','FACILITY_ENERGY_PUBLIC',
            'OPEN_FIBRE_DATA','RIPE_RIS','RIPESTAT','IODA',
            'IXP_TRAFFIC_OPTIONAL','EU_EED_DC_REPORTING','MLAB_NDT','OOKLA_OPEN'
        ])
    ) THEN
        RAISE EXCEPTION 'gated/offline sources must not have worker seeds';
    END IF;

    IF (SELECT count(*) FROM worker_catalog WHERE category = 'NETWORK_INFRA') <> 7 THEN
        RAISE EXCEPTION 'NETWORK_INFRA worker catalog must contain exactly 7 workers';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE worker = 'osm-network-routes' AND source_key = 'OSM'
          AND category = 'NETWORK_INFRA' AND data_category = 'NETWORK_ROUTES'
          AND worker_kind = 'FETCH_SYNC' AND fetch_mode = 'HTTP_POST'
          AND deployment_kind = 'service' AND health_mode = 'interval'
          AND endpoint = 'https://overpass-api.de/api/interpreter'
          AND schedule = '604800s' AND priority = 70 AND enabled
          AND needs_network AND NOT needs_secrets
          AND secret_env_prefix IS NULL AND retention_days = 3650
    ) OR NOT EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE worker = 'emodnet-ha-cables' AND source_key = 'EMODNET_HA'
          AND category = 'NETWORK_INFRA' AND data_category = 'SUBMARINE_CABLES'
          AND worker_kind = 'FETCH_SYNC' AND fetch_mode = 'HTTP_JSON'
          AND deployment_kind = 'service' AND health_mode = 'interval'
          AND endpoint = 'https://ows.emodnet-humanactivities.eu/wfs'
          AND schedule = '604800s' AND priority = 71 AND enabled
          AND needs_network AND NOT needs_secrets
          AND secret_env_prefix IS NULL AND retention_days = 3650
    ) OR NOT EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE worker = 'worldbank-bandwidth' AND source_key = 'WORLD_BANK_BANDWIDTH'
          AND category = 'NETWORK_INFRA' AND data_category = 'ANALYTICS'
          AND worker_kind = 'FETCH_SYNC' AND fetch_mode = 'HTTP_JSON'
          AND deployment_kind = 'service' AND health_mode = 'interval'
          AND endpoint = 'https://api.worldbank.org/v2'
          AND schedule = '604800s' AND priority = 75 AND NOT enabled
          AND needs_network AND NOT needs_secrets
          AND secret_env_prefix IS NULL AND retention_days = 3650
    ) OR NOT EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE worker = 'cloudflare-radar' AND source_key = 'CLOUDFLARE_RADAR'
          AND category = 'NETWORK_INFRA' AND data_category = 'ANALYTICS'
          AND worker_kind = 'FETCH_SYNC' AND fetch_mode = 'HTTP_JSON'
          AND deployment_kind = 'service' AND health_mode = 'interval'
          AND endpoint = 'https://api.cloudflare.com/client/v4/radar'
          AND schedule = '86400s' AND priority = 72 AND enabled
          AND needs_network AND needs_secrets
          AND secret_env_prefix = 'CLOUDFLARE_RADAR' AND retention_days = 730
    ) OR NOT EXISTS (
        SELECT 1 FROM worker_catalog
        WHERE worker = 'network-history-snapshot' AND source_key IS NULL
          AND category = 'NETWORK_INFRA' AND data_category = 'ANALYTICS'
          AND worker_kind = 'FETCH_SYNC' AND fetch_mode = 'DATABASE'
          AND deployment_kind = 'service' AND health_mode = 'interval'
          AND endpoint IS NULL AND schedule = '86400s' AND priority = 73
          AND enabled AND NOT needs_network AND NOT needs_secrets
          AND secret_env_prefix IS NULL AND retention_days = 3650
    ) THEN
        RAISE EXCEPTION 'Wave 7 worker catalog seeds do not match migration 0063';
    END IF;

    IF (
        SELECT count(*) FROM source_freshness f
        JOIN source_catalog s ON s.key = f.source_key
        WHERE s.key = ANY(ARRAY[
            'WIKIDATA','OPEN_FIBRE_DATA','WORLD_BANK_BANDWIDTH','MLAB_NDT',
            'OOKLA_OPEN','HELCOM_CABLES','PCH_IXP_DIRECTORY','OONI',
            'RTR_BROADBAND_ATLAS','ANACOM_COVERAGE','WRI_POWER_PLANTS',
            'CLOUDFLARE_RADAR','ROUTEVIEWS','RIPE_RIS','RIPESTAT','IODA',
            'IXP_TRAFFIC_OPTIONAL','ARCEP_COVERAGE','OFCOM_CONNECTED_NATIONS',
            'WRI_AQUEDUCT','GLOBAL_SOLAR_ATLAS','GLOBAL_WIND_ATLAS',
            'EU_EED_DC_REPORTING','IT_AGCOM_COVERAGE','OSPAR_ODIMS','ICES_DATA',
            'UNEP_MAP','GLOBAL_ENERGY_MONITOR','FCC_FSS',
            'FCC_SUBMARINE_LANDING_LICENSES','GREENCALCULUS_PUE_WUE',
            'EDF_DC_BENCHMARKS','ENTSOE_TRANSPARENCY','MARINE_REGIONS',
            'NATURAL_EARTH','RPKI_RIPE','NLR_ESIF_BENCHMARKS','BGP_TOOLS',
            'ISOC_PULSE','BEACONDB','CEF_TEN_T','EU_BROADBAND_COVERAGE',
            'EU_DESI_DIGITAL_DECADE','EU_NATIONAL_COVERAGE','TOPOLOGY_ZOO',
            'TELEGEOGRAPHY','INFRAPEDIA','DATACENTER_MAP','SUBMARINE_NETWORKS',
            'ITU_BBMAPS','IX_F_IXPDB','BAXTEL','CLOUDSCENE','DATACENTERS_COM',
            'FIBERLOCATOR','LIGHTSOURCE','VETRO_FIBERMAP','CAIDA_AS_RANK',
            'CAIDA_ITDK','CLOUD_CDN_POPS','ITU_SNS','FACILITY_ENERGY_PUBLIC',
            'ITU_DATAHUB_BANDWIDTH'
        ])
    ) <> 63 THEN
        RAISE EXCEPTION 'W7 source_freshness seeds are incomplete';
    END IF;

    IF (SELECT count(*) FROM source_freshness WHERE source_key = ANY(ARRAY[
        'IT_AGCOM_COVERAGE','FCC_FSS'
    ]) AND data_freshness <> 'UNKNOWN') <> 2
       OR (SELECT data_freshness FROM source_freshness WHERE source_key = 'IT_AGCOM_COVERAGE') <> 'QUARTERLY'
       OR (SELECT data_freshness FROM source_freshness WHERE source_key = 'FCC_FSS') <> 'MONTHLY'
       OR (SELECT count(*) FROM source_freshness WHERE source_key = ANY(ARRAY[
           'GLOBAL_ENERGY_MONITOR','GREENCALCULUS_PUE_WUE','EDF_DC_BENCHMARKS',
           'ENTSOE_TRANSPARENCY'
       ]) AND data_freshness = 'YEARLY') <> 4
       OR (SELECT count(*) FROM source_freshness WHERE source_key = ANY(ARRAY[
           'RPKI_RIPE','NLR_ESIF_BENCHMARKS','BGP_TOOLS','ISOC_PULSE',
           'BEACONDB','CEF_TEN_T','EU_BROADBAND_COVERAGE',
           'EU_DESI_DIGITAL_DECADE','EU_NATIONAL_COVERAGE','TOPOLOGY_ZOO',
           'TELEGEOGRAPHY','INFRAPEDIA','DATACENTER_MAP','SUBMARINE_NETWORKS',
           'ITU_BBMAPS','IX_F_IXPDB','BAXTEL','CLOUDSCENE','DATACENTERS_COM',
           'FIBERLOCATOR','LIGHTSOURCE','VETRO_FIBERMAP','CAIDA_AS_RANK',
           'CAIDA_ITDK','CLOUD_CDN_POPS','ITU_SNS','FACILITY_ENERGY_PUBLIC',
           'OSPAR_ODIMS','ICES_DATA','UNEP_MAP',
           'FCC_SUBMARINE_LANDING_LICENSES','MARINE_REGIONS','NATURAL_EARTH'
       ]) AND data_freshness = 'UNKNOWN') <> 33 THEN
        RAISE EXCEPTION 'restored source_freshness values do not match migration 0063';
    END IF;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'network_landing_points_id_seq:network_landing_points:id',
        'network_routes_id_seq:network_routes:id',
        'network_route_segments_id_seq:network_route_segments:id',
        'network_country_bandwidth_id_seq:network_country_bandwidth:id',
        'network_performance_samples_id_seq:network_performance_samples:id',
        'network_asns_id_seq:network_asns:id',
        'network_prefixes_id_seq:network_prefixes:id',
        'network_peering_edges_id_seq:network_peering_edges:id',
        'network_routing_observations_id_seq:network_routing_observations:id',
        'network_outage_events_id_seq:network_outage_events:id',
        'network_network_metrics_id_seq:network_network_metrics:id',
        'network_ixp_traffic_samples_id_seq:network_ixp_traffic_samples:id',
        'network_coverage_units_id_seq:network_coverage_units:id',
        'network_coverage_stats_id_seq:network_coverage_stats:id',
        'network_facility_energy_id_seq:network_facility_energy:id',
        'network_facility_context_id_seq:network_facility_context:id',
        'network_entity_snapshots_id_seq:network_entity_snapshots:id',
        'network_change_events_id_seq:network_change_events:id',
        'network_trend_points_id_seq:network_trend_points:id',
        'network_watchlist_id_seq:network_watchlist:id',
        'network_curation_rules_id_seq:network_curation_rules:id'
    ];
    seq text;
    tbl text;
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        seq := split_part(spec, ':', 1);
        tbl := split_part(spec, ':', 2);
        col := split_part(spec, ':', 3);
        IF to_regclass(format('public.%I', seq)) IS NULL THEN
            RAISE EXCEPTION 'missing sequence %', seq;
        END IF;
        IF pg_get_serial_sequence(format('public.%I', tbl), col)
            IS DISTINCT FROM format('public.%I', seq) THEN
            RAISE EXCEPTION 'sequence % must own the serial default for public.%.%',
                seq, tbl, col;
        END IF;
    END LOOP;
END
$$;

\echo 'schema checks passed'
