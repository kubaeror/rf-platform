#!/usr/bin/env bash
# Assert the per-service role grant matrix. Run as the owner role after
# scripts/bootstrap-db-roles.sh. Exits non-zero when any privilege is missing
# or over-granted.
set -euo pipefail

: "${OWNER_DATABASE_URL:?OWNER_DATABASE_URL must be set to the owner connection string}"

psql_owner() {
  if command -v psql >/dev/null 2>&1; then
    psql -X "$@"
  else
    docker run --rm -i --network host \
      postgis/postgis:18-3.6 psql -X "$@"
  fi
}

psql_owner -v ON_ERROR_STOP=1 "$OWNER_DATABASE_URL" <<'SQL'
DO $$
DECLARE
    failures text[] := ARRAY[]::text[];
    role_name text;
    relation_name text;
    privilege_name text;
    table_name text;
    function_name text;
    app_tables text[] := ARRAY[
        'stations', 'station_channels', 'station_sources', 'station_history',
        'network_sites', 'operators', 'admin_boundaries', 'ingest_runs',
        'registry_entries', 'reference_channels', 'reference_sectors',
        'pkp_lines', 'pkp_gsm_r_segments'
    ];
    live_tables text[] := ARRAY[
        'live_repeaters', 'live_repeater_history', 'live_sondes',
        'sonde_positions', 'web_sdr_receivers', 'web_sdr_checks',
        'worker_heartbeats'
    ];
    watchdog_dml_tables text[] := ARRAY[
        'watchdogs', 'alert_events', 'alert_scan_state'
    ];
    watchdog_read_tables text[] := ARRAY[
        'worker_heartbeats', 'station_history', 'station_channel_state_history',
        'live_repeater_history', 'live_repeaters', 'ingest_runs', 'stations'
    ];
    maint_dml_tables text[] := ARRAY[
        'station_history', 'station_state_history',
        'station_channel_state_history', 'network_site_state_history',
        'alert_scan_state'
    ];
    dml_privileges text[] := ARRAY['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
    write_privileges text[] := ARRAY['INSERT', 'UPDATE', 'DELETE'];
BEGIN
    -- Every role must exist, be able to log in, and be able to connect.
    FOREACH role_name IN ARRAY ARRAY[
        'rf_api', 'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_backup',
        'rf_maint'
    ] LOOP
        IF NOT EXISTS (
            SELECT 1 FROM pg_roles
            WHERE rolname = role_name AND rolcanlogin
        ) THEN
            failures := failures || format(
                'role %s must exist with LOGIN', role_name
            );
        END IF;
        IF NOT has_database_privilege(role_name, current_database(), 'CONNECT') THEN
            failures := failures || format(
                '%s must have CONNECT on %s', role_name, current_database()
            );
        END IF;
        IF has_schema_privilege(role_name, 'public', 'CREATE') THEN
            failures := failures || format(
                '%s must not have CREATE on schema public', role_name
            );
        END IF;
    END LOOP;

    -- rf_api: DML on every application relation; SELECT-only bookkeeping.
    FOR relation_name IN
        SELECT c.relname
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relkind IN ('r', 'p', 'v', 'f')
        ORDER BY c.relname
    LOOP
        IF relation_name IN ('_sqlx_migrations', 'spatial_ref_sys') THEN
            IF NOT has_table_privilege(
                'rf_api', format('public.%I', relation_name), 'SELECT'
            ) THEN
                failures := failures || format(
                    'rf_api must SELECT %s', relation_name
                );
            END IF;
            FOREACH privilege_name IN ARRAY ARRAY[
                'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE'
            ] LOOP
                IF has_table_privilege(
                    'rf_api', format('public.%I', relation_name), privilege_name
                ) THEN
                    failures := failures || format(
                        'rf_api must not %s %s', privilege_name, relation_name
                    );
                END IF;
            END LOOP;
        ELSE
            FOREACH privilege_name IN ARRAY dml_privileges LOOP
                IF NOT has_table_privilege(
                    'rf_api', format('public.%I', relation_name), privilege_name
                ) THEN
                    failures := failures || format(
                        'rf_api must %s %s', privilege_name, relation_name
                    );
                END IF;
            END LOOP;
            IF has_table_privilege(
                'rf_api', format('public.%I', relation_name), 'TRUNCATE'
            ) THEN
                failures := failures || format(
                    'rf_api must not TRUNCATE %s', relation_name
                );
            END IF;
        END IF;
    END LOOP;

    -- rf_ingestor: explicit DML allow-list plus read-only reference data.
    FOREACH table_name IN ARRAY app_tables LOOP
        FOREACH privilege_name IN ARRAY dml_privileges LOOP
            IF NOT has_table_privilege(
                'rf_ingestor', format('public.%I', table_name), privilege_name
            ) THEN
                failures := failures || format(
                    'rf_ingestor must %s %s', privilege_name, table_name
                );
            END IF;
        END LOOP;
    END LOOP;
    IF NOT has_table_privilege('rf_ingestor', 'public.city_centroids', 'SELECT') THEN
        failures := failures || 'rf_ingestor must SELECT city_centroids';
    END IF;
    IF NOT has_table_privilege(
        'rf_ingestor', 'public.city_centroid_unique', 'SELECT'
    ) THEN
        failures := failures || 'rf_ingestor must SELECT city_centroid_unique';
    END IF;
    IF has_table_privilege('rf_ingestor', 'public.city_centroids', 'INSERT') THEN
        failures := failures || 'rf_ingestor must not INSERT city_centroids';
    END IF;
    IF has_table_privilege('rf_ingestor', 'public.users', 'SELECT') THEN
        failures := failures || 'rf_ingestor must not SELECT users';
    END IF;
    IF has_table_privilege('rf_ingestor', 'public.users', 'INSERT') THEN
        failures := failures || 'rf_ingestor must not INSERT users';
    END IF;
    IF has_table_privilege('rf_ingestor', 'public.sessions', 'SELECT') THEN
        failures := failures || 'rf_ingestor must not SELECT sessions';
    END IF;
    IF has_table_privilege('rf_ingestor', 'public.watchdogs', 'SELECT') THEN
        failures := failures || 'rf_ingestor must not SELECT watchdogs';
    END IF;
    IF has_table_privilege('rf_ingestor', 'public.station_state_history', 'INSERT') THEN
        failures := failures || 'rf_ingestor must not INSERT station_state_history';
    END IF;
    IF has_table_privilege(
        'rf_ingestor', 'public.station_channel_state_history', 'INSERT'
    ) THEN
        failures := failures || 'rf_ingestor must not INSERT station_channel_state_history';
    END IF;
    IF has_table_privilege(
        'rf_ingestor', 'public.network_site_state_history', 'INSERT'
    ) THEN
        failures := failures || 'rf_ingestor must not INSERT network_site_state_history';
    END IF;
    IF has_table_privilege(
        'rf_ingestor', 'public.station_source_state_history', 'INSERT'
    ) THEN
        failures := failures || 'rf_ingestor must not INSERT station_source_state_history';
    END IF;

    -- rf_live: live tables only.
    FOREACH table_name IN ARRAY live_tables LOOP
        FOREACH privilege_name IN ARRAY dml_privileges LOOP
            IF NOT has_table_privilege(
                'rf_live', format('public.%I', table_name), privilege_name
            ) THEN
                failures := failures || format(
                    'rf_live must %s %s', privilege_name, table_name
                );
            END IF;
        END LOOP;
    END LOOP;
    IF has_table_privilege('rf_live', 'public.users', 'SELECT') THEN
        failures := failures || 'rf_live must not SELECT users';
    END IF;
    IF has_table_privilege('rf_live', 'public.sessions', 'SELECT') THEN
        failures := failures || 'rf_live must not SELECT sessions';
    END IF;
    IF has_table_privilege('rf_live', 'public.stations', 'INSERT') THEN
        failures := failures || 'rf_live must not INSERT stations';
    END IF;

    -- rf_watchdog: owns alert state and reads (not writes) match sources.
    FOREACH table_name IN ARRAY watchdog_dml_tables LOOP
        FOREACH privilege_name IN ARRAY dml_privileges LOOP
            IF NOT has_table_privilege(
                'rf_watchdog', format('public.%I', table_name), privilege_name
            ) THEN
                failures := failures || format(
                    'rf_watchdog must %s %s', privilege_name, table_name
                );
            END IF;
        END LOOP;
    END LOOP;
    FOREACH table_name IN ARRAY watchdog_read_tables LOOP
        IF NOT has_table_privilege(
            'rf_watchdog', format('public.%I', table_name), 'SELECT'
        ) THEN
            failures := failures || format(
                'rf_watchdog must SELECT %s', table_name
            );
        END IF;
    END LOOP;
    IF has_table_privilege('rf_watchdog', 'public.users', 'INSERT') THEN
        failures := failures || 'rf_watchdog must not INSERT users';
    END IF;
    IF has_table_privilege('rf_watchdog', 'public.users', 'UPDATE') THEN
        failures := failures || 'rf_watchdog must not UPDATE users';
    END IF;
    IF has_table_privilege('rf_watchdog', 'public.users', 'DELETE') THEN
        failures := failures || 'rf_watchdog must not DELETE users';
    END IF;
    IF has_table_privilege('rf_watchdog', 'public.sessions', 'INSERT') THEN
        failures := failures || 'rf_watchdog must not INSERT sessions';
    END IF;
    IF has_table_privilege('rf_watchdog', 'public.stations', 'INSERT') THEN
        failures := failures || 'rf_watchdog must not INSERT stations';
    END IF;

    -- rf_backup: read-only on every relation.
    FOR relation_name IN
        SELECT c.relname
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relkind IN ('r', 'p', 'v', 'f')
        ORDER BY c.relname
    LOOP
        IF NOT has_table_privilege(
            'rf_backup', format('public.%I', relation_name), 'SELECT'
        ) THEN
            failures := failures || format(
                'rf_backup must SELECT %s', relation_name
            );
        END IF;
        FOREACH privilege_name IN ARRAY write_privileges LOOP
            IF has_table_privilege(
                'rf_backup', format('public.%I', relation_name), privilege_name
            ) THEN
                failures := failures || format(
                    'rf_backup must not %s %s', privilege_name, relation_name
                );
            END IF;
        END LOOP;
        IF has_table_privilege(
            'rf_backup', format('public.%I', relation_name), 'TRUNCATE'
        ) THEN
            failures := failures || format(
                'rf_backup must not TRUNCATE %s', relation_name
            );
        END IF;
    END LOOP;

    -- rf_maint: state-history rebuild privileges.
    FOREACH table_name IN ARRAY maint_dml_tables LOOP
        FOREACH privilege_name IN ARRAY dml_privileges LOOP
            IF NOT has_table_privilege(
                'rf_maint', format('public.%I', table_name), privilege_name
            ) THEN
                failures := failures || format(
                    'rf_maint must %s %s', privilege_name, table_name
                );
            END IF;
        END LOOP;
    END LOOP;
    IF NOT has_table_privilege(
        'rf_maint', 'public.station_state_history', 'TRUNCATE'
    ) THEN
        failures := failures || 'rf_maint must TRUNCATE station_state_history';
    END IF;
    IF NOT has_table_privilege(
        'rf_maint', 'public.station_channel_state_history', 'TRUNCATE'
    ) THEN
        failures := failures || 'rf_maint must TRUNCATE station_channel_state_history';
    END IF;
    IF NOT has_table_privilege(
        'rf_maint', 'public.network_site_state_history', 'TRUNCATE'
    ) THEN
        failures := failures || 'rf_maint must TRUNCATE network_site_state_history';
    END IF;
    FOREACH table_name IN ARRAY ARRAY[
        'operators', 'station_history', 'network_sites'
    ] LOOP
        IF NOT has_table_privilege(
            'rf_maint', format('public.%I', table_name), 'SELECT'
        ) THEN
            failures := failures || format(
                'rf_maint must SELECT %s', table_name
            );
        END IF;
    END LOOP;
    IF has_table_privilege('rf_maint', 'public.stations', 'INSERT') THEN
        failures := failures || 'rf_maint must not INSERT stations';
    END IF;
    IF has_table_privilege('rf_maint', 'public.live_repeaters', 'INSERT') THEN
        failures := failures || 'rf_maint must not INSERT live_repeaters';
    END IF;
    IF has_table_privilege('rf_maint', 'public.users', 'SELECT') THEN
        failures := failures || 'rf_maint must not SELECT users';
    END IF;

    -- Every service role gets USAGE and SELECT on every sequence.
    FOREACH role_name IN ARRAY ARRAY[
        'rf_api', 'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_backup',
        'rf_maint'
    ] LOOP
        FOR relation_name IN
            SELECT c.relname
            FROM pg_class c
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname = 'public' AND c.relkind = 'S'
            ORDER BY c.relname
        LOOP
            IF NOT has_sequence_privilege(
                role_name, format('public.%I', relation_name), 'USAGE'
            ) THEN
                failures := failures || format(
                    '%s must have USAGE on sequence %s',
                    role_name, relation_name
                );
            END IF;
            IF NOT has_sequence_privilege(
                role_name, format('public.%I', relation_name), 'SELECT'
            ) THEN
                failures := failures || format(
                    '%s must have SELECT on sequence %s',
                    role_name, relation_name
                );
            END IF;
        END LOOP;
    END LOOP;

    -- PUBLIC must not be able to create objects or read the bookkeeping
    -- tables directly.
    IF EXISTS (
        SELECT 1
        FROM pg_namespace n, aclexplode(n.nspacl) acl
        WHERE n.nspname = 'public'
          AND acl.grantee = 0
          AND acl.privilege_type = 'CREATE'
    ) THEN
        failures := failures || 'PUBLIC must not have CREATE on schema public';
    END IF;
    FOREACH table_name IN ARRAY ARRAY['_sqlx_migrations', 'spatial_ref_sys'] LOOP
        IF EXISTS (
            SELECT 1
            FROM pg_class c, aclexplode(c.relacl) acl
            WHERE c.oid = to_regclass(format('public.%I', table_name))
              AND acl.grantee = 0
        ) THEN
            failures := failures || format(
                'PUBLIC must not have privileges on %s', table_name
            );
        END IF;
    END LOOP;

    -- The history triggers must be able to write the derived tables on behalf
    -- of the least-privilege service roles.
    FOREACH function_name IN ARRAY ARRAY[
        'record_station_state',
        'record_station_channel_state',
        'record_network_site_state',
        'record_station_source_state'
    ] LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_proc p
            JOIN pg_namespace n ON n.oid = p.pronamespace
            WHERE n.nspname = 'public'
              AND p.proname = function_name
              AND p.prosecdef
        ) THEN
            failures := failures || format(
                'trigger function %s must be SECURITY DEFINER', function_name
            );
        END IF;
    END LOOP;

    IF array_length(failures, 1) IS NOT NULL THEN
        RAISE EXCEPTION 'database role checks failed: %',
            array_to_string(failures, '; ');
    END IF;
END
$$;
SQL

echo "database role checks passed"
