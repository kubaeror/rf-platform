-- Wave 6 T4: network operators, facilities, IXPs, presence relations, import
-- audit runs, and open/conditional source seeds.
--
-- Tables:
--   * `network_operators` holds allowlisted public operator metadata plus
--     PeeringDB `info_*` declared traffic class/scope/types/prefix counts.
--     No contacts, addresses, `raw`, or `info_ratio` columns are stored.
--   * `network_facilities` and `network_ixps` store public facility/IXP
--     metadata with optional `geography(Point,4326)`, source provenance, and
--     status/count checks. They have no contact, address, email, phone, `raw`,
--     or IP columns; IXP locations stay NULL unless the source provides
--     public coordinates (never fabricated).
--   * `network_facility_operators`, `network_ixp_members`, and
--     `network_ixp_facilities` record source-scoped presence relations.
--     `network_ixp_members` stores self-reported PeeringDB port/speed
--     aggregates (never IPs, UUIDs, raw rows, or router-side identifiers)
--     and enforces nonnegative/ordering invariants.
--   * `network_import_runs` is the bounded import audit trail (`CITIES`,
--     `BOUNDARIES`, `FACILITIES`, `ROUTES`, `LANDINGS`, `PERFORMANCE`) with
--     object-only `record_counts`.
--
-- Source seeds: GeoNames, GHSL UCDB, Eurostat/GISCO, and Wikidata are
-- approved/enabled `NETWORK_INFRA` sources with `consent_required = false`
-- and full licence/attribution/terms/privacy-review metadata (GISCO records
-- its accepted 2026-12-18 non-commercial terms and EuroGeographics
-- attribution). `geonames-cities-europe` is the GeoNames worker seed; the
-- four freshness rows are inserted idempotently. Restored research-source
-- seeds belong to Wave 7 migration 0063 and are intentionally absent here.
--
-- Grants: all seven tables are owner/CLI-written read-only reference/audit
-- tables. `rf_api` and `rf_backup` receive SELECT only; `rf_ingestor`,
-- `rf_live`, `rf_watchdog`, `rf_maint`, `rf_bts_matcher`, and PUBLIC are
-- explicitly denied. The bigserial sequences `network_operators_id_seq`,
-- `network_facilities_id_seq`, `network_ixps_id_seq`, and
-- `network_import_runs_id_seq` are reserved for owner/CLI writes plus the
-- deliberate backup dump grant: PUBLIC and every service role except
-- `rf_backup` (including read-only `rf_api`) are denied all sequence
-- privileges; `rf_backup` keeps only `USAGE, SELECT` for pg_dump sequence
-- state (never UPDATE and no table write grant). Role and sequence grants
-- are guarded by `pg_roles`; `scripts/bootstrap-db-roles.sh` converges the
-- same matrix and `scripts/check-db-roles.sh` asserts it.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 62 in the same change.

CREATE TABLE network_operators (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    name text NOT NULL,
    normalized_name text NOT NULL,
    asn bigint,
    operator_type text NOT NULL CONSTRAINT network_operators_operator_type_chk CHECK (operator_type IN ('NETWORK','ISP','IXP','FACILITY_OPERATOR','CARRIER','OTHER')),
    country_code char(2) REFERENCES geo_countries(code),
    info_traffic text,
    info_scope text,
    info_types text[] NOT NULL DEFAULT '{}',
    info_prefixes4 integer,
    info_prefixes6 integer,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_operators_source_external_uq UNIQUE (source_key, external_id),
    CONSTRAINT network_operators_name_chk CHECK (btrim(name) <> ''),
    CONSTRAINT network_operators_asn_chk CHECK (asn IS NULL OR asn BETWEEN 1 AND 4294967295),
    CONSTRAINT network_operators_info_traffic_chk CHECK (info_traffic IS NULL OR info_traffic IN (
        '0-20Mbps','20-100Mbps','100-1000Mbps','1-5Gbps','5-10Gbps','10-20Gbps',
        '20-50Gbps','50-100Gbps','100-200Gbps','200-300Gbps','300-500Gbps',
        '500-1000Gbps','1-5Tbps','5-10Tbps','10-20Tbps','20-50Tbps','50-100Tbps','100+Tbps'
    )),
    CONSTRAINT network_operators_info_scope_chk CHECK (info_scope IS NULL OR info_scope IN (
        'Global','Regional','Europe','Africa','Asia Pacific','Australia',
        'Middle East','North America','South America','Not Disclosed'
    )),
    CONSTRAINT network_operators_info_types_chk CHECK (
        cardinality(info_types) <= 10
        AND info_types <@ ARRAY[
            'NSP','Content','Cable/DSL/ISP','Enterprise','Educational/Research',
            'Non-Profit','Route Server','Network Services','Route Collector','Government'
        ]::text[]
    ),
    CONSTRAINT network_operators_info_prefixes4_chk CHECK (info_prefixes4 IS NULL OR info_prefixes4 >= 0),
    CONSTRAINT network_operators_info_prefixes6_chk CHECK (info_prefixes6 IS NULL OR info_prefixes6 >= 0)
);
CREATE INDEX network_operators_normalized_idx ON network_operators (normalized_name);
CREATE INDEX network_operators_asn_idx ON network_operators (asn) WHERE asn IS NOT NULL;
CREATE INDEX network_operators_country_idx ON network_operators (country_code);
CREATE INDEX network_operators_type_idx ON network_operators (operator_type);
CREATE INDEX network_operators_info_types_gin ON network_operators USING gin (info_types);
CREATE INDEX network_operators_info_traffic_idx ON network_operators (info_traffic);

CREATE TABLE network_facilities (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    name text NOT NULL,
    operator_id bigint REFERENCES network_operators(id) ON DELETE SET NULL,
    city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    city_name text,
    country_code char(2) REFERENCES geo_countries(code),
    facility_type text NOT NULL CONSTRAINT network_facilities_facility_type_chk CHECK (facility_type IN ('DATACENTER','COLOCATION','IXP_FACILITY','OTHER')),
    location geography(Point, 4326),
    location_precision text NOT NULL CONSTRAINT network_facilities_location_precision_chk CHECK (location_precision IN ('EXACT_PUBLIC','CITY','UNKNOWN')),
    status text NOT NULL CONSTRAINT network_facilities_status_chk CHECK (status IN ('ACTIVE','PLANNED','DECOMMISSIONED','UNKNOWN')),
    net_count integer CONSTRAINT network_facilities_net_count_chk CHECK (net_count IS NULL OR net_count >= 0),
    ix_count integer CONSTRAINT network_facilities_ix_count_chk CHECK (ix_count IS NULL OR ix_count >= 0),
    carrier_count integer CONSTRAINT network_facilities_carrier_count_chk CHECK (carrier_count IS NULL OR carrier_count >= 0),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_facilities_source_external_uq UNIQUE (source_key, external_id),
    CONSTRAINT network_facilities_name_chk CHECK (btrim(name) <> '')
);
CREATE INDEX network_facilities_location_gist ON network_facilities USING gist (location);
CREATE INDEX network_facilities_country_idx ON network_facilities (country_code, active);
CREATE INDEX network_facilities_source_idx ON network_facilities (source_key);
CREATE INDEX network_facilities_city_idx ON network_facilities (city_id);
CREATE INDEX network_facilities_status_idx ON network_facilities (status);

CREATE TABLE network_ixps (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    name text NOT NULL,
    operator_id bigint REFERENCES network_operators(id) ON DELETE SET NULL,
    city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    city_name text,
    country_code char(2) REFERENCES geo_countries(code),
    location geography(Point, 4326),
    location_precision text NOT NULL CONSTRAINT network_ixps_location_precision_chk CHECK (location_precision IN ('EXACT_PUBLIC','CITY','UNKNOWN')),
    status text NOT NULL CONSTRAINT network_ixps_status_chk CHECK (status IN ('ACTIVE','PLANNED','DECOMMISSIONED','UNKNOWN')),
    net_count integer CONSTRAINT network_ixps_net_count_chk CHECK (net_count IS NULL OR net_count >= 0),
    fac_count integer CONSTRAINT network_ixps_fac_count_chk CHECK (fac_count IS NULL OR fac_count >= 0),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_ixps_source_external_uq UNIQUE (source_key, external_id),
    CONSTRAINT network_ixps_name_chk CHECK (btrim(name) <> '')
);
CREATE INDEX network_ixps_location_gist ON network_ixps USING gist (location);
CREATE INDEX network_ixps_country_idx ON network_ixps (country_code, active);
CREATE INDEX network_ixps_source_idx ON network_ixps (source_key);
CREATE INDEX network_ixps_city_idx ON network_ixps (city_id);
CREATE INDEX network_ixps_status_idx ON network_ixps (status);

CREATE TABLE network_facility_operators (
    facility_id bigint NOT NULL REFERENCES network_facilities(id) ON DELETE CASCADE,
    operator_id bigint NOT NULL REFERENCES network_operators(id) ON DELETE CASCADE,
    role text NOT NULL CONSTRAINT network_facility_operators_role_chk CHECK (role IN ('NETWORK','CARRIER','IXP')),
    source_key text NOT NULL REFERENCES source_catalog(key),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    PRIMARY KEY (facility_id, operator_id, role, source_key)
);
CREATE INDEX network_facility_operators_operator_idx ON network_facility_operators (operator_id);

CREATE TABLE network_ixp_members (
    ixp_id bigint NOT NULL REFERENCES network_ixps(id) ON DELETE CASCADE,
    operator_id bigint NOT NULL REFERENCES network_operators(id) ON DELETE CASCADE,
    source_key text NOT NULL REFERENCES source_catalog(key),
    port_count integer NOT NULL DEFAULT 0 CONSTRAINT network_ixp_members_port_count_chk CHECK (port_count >= 0),
    operational_port_count integer NOT NULL DEFAULT 0 CONSTRAINT network_ixp_members_operational_port_count_chk CHECK (operational_port_count >= 0 AND operational_port_count <= port_count),
    rs_peer_port_count integer NOT NULL DEFAULT 0 CONSTRAINT network_ixp_members_rs_peer_port_count_chk CHECK (rs_peer_port_count >= 0 AND rs_peer_port_count <= port_count),
    declared_speed_mbps bigint NOT NULL DEFAULT 0 CONSTRAINT network_ixp_members_declared_speed_mbps_chk CHECK (declared_speed_mbps >= 0),
    operational_speed_mbps bigint NOT NULL DEFAULT 0 CONSTRAINT network_ixp_members_operational_speed_mbps_chk CHECK (operational_speed_mbps >= 0 AND operational_speed_mbps <= declared_speed_mbps),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    PRIMARY KEY (ixp_id, operator_id, source_key)
);
CREATE INDEX network_ixp_members_operator_idx ON network_ixp_members (operator_id);

CREATE TABLE network_ixp_facilities (
    ixp_id bigint NOT NULL REFERENCES network_ixps(id) ON DELETE CASCADE,
    facility_id bigint NOT NULL REFERENCES network_facilities(id) ON DELETE CASCADE,
    source_key text NOT NULL REFERENCES source_catalog(key),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    PRIMARY KEY (ixp_id, facility_id, source_key)
);
CREATE INDEX network_ixp_facilities_facility_idx ON network_ixp_facilities (facility_id);

CREATE TABLE network_import_runs (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    import_kind text NOT NULL CONSTRAINT network_import_runs_import_kind_chk CHECK (import_kind IN ('CITIES','BOUNDARIES','FACILITIES','ROUTES','LANDINGS','PERFORMANCE')),
    dataset_name text NOT NULL,
    dataset_version text,
    file_sha256 char(64),
    record_counts jsonb NOT NULL DEFAULT '{}'::jsonb CONSTRAINT network_import_runs_record_counts_chk CHECK (jsonb_typeof(record_counts) = 'object'),
    status text NOT NULL CONSTRAINT network_import_runs_status_chk CHECK (status IN ('RUNNING','SUCCEEDED','FAILED')),
    error text,
    started_at timestamptz NOT NULL DEFAULT now(),
    finished_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX network_import_runs_source_started_idx ON network_import_runs (source_key, started_at DESC);

CREATE TRIGGER network_operators_set_updated_at BEFORE UPDATE ON network_operators
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_facilities_set_updated_at BEFORE UPDATE ON network_facilities
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_ixps_set_updated_at BEFORE UPDATE ON network_ixps
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'GEONAMES',
        'GeoNames',
        'NETWORK_INFRA',
        'CC BY 4.0',
        '© GeoNames (https://www.geonames.org/)',
        true, 'FREE_NO_KEY', true,
        'https://www.geonames.org/',
        'approved',
        'Brak danych osobowych; publiczne nazwy miejscowości, współrzędne, populacja i strefa czasowa; bez nazw użytkowników.',
        'WEEKLY', 3600, 4, 1209600, 'MEDIUM'
    ),
    (
        'GHSL_UCDB',
        'GHSL Urban Centre Database R2024A',
        'NETWORK_INFRA',
        'CC BY 4.0',
        '© European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0)',
        true, 'FREE_NO_KEY', true,
        'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
        'approved',
        'Brak danych osobowych; zagregowane dane urban centres i populacja.',
        'YEARLY', 2592000, 1, 31536000, 'HIGH'
    ),
    (
        'EUROSTAT_GISCO',
        'Eurostat GISCO statistical units',
        'NETWORK_INFRA',
        'Eurostat/GISCO non-commercial use (© EuroGeographics for the administrative boundaries)',
        '© EuroGeographics for the administrative boundaries; Eurostat/GISCO',
        true, 'FREE_NO_KEY', true,
        'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
        'approved',
        'Brak danych osobowych; zaakceptowane 2026-12-18 warunki niekomercyjne GISCO: projekt wyłącznie niekomercyjny/badawczy, wymagana widoczna atrybucja „© EuroGeographics for the administrative boundaries”; użycie komercyjne wykluczone (wymagałoby licencji EuroGeographics).',
        'YEARLY', 2592000, 1, 31536000, 'HIGH'
    ),
    (
        'WIKIDATA',
        'Wikidata',
        'NETWORK_INFRA',
        'CC0 1.0',
        'Wikidata (https://www.wikidata.org/)',
        true, 'FREE_NO_KEY', true,
        'https://www.wikidata.org/wiki/Wikidata:Licensing',
        'approved',
        'CC0; import wyłącznie allowlistowanych pól o obiektach/operatorach/kablach (bez osób fizycznych, kontaktów i notatek); opcjonalne wzbogacenie metadanych, nie źródło geometrii tras.',
        'WEEKLY', 3600, 4, 1209600, 'MEDIUM'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'geonames-cities-europe', 'GEONAMES', 'NETWORK_INFRA', 'NETWORK_CITIES',
        'FETCH_SYNC', 'HTTP_ZIP', 'service', 'interval',
        'https://download.geonames.org/export/dump/cities15000.zip',
        '604800s', 60, true, true, false, NULL, 3650
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES
    ('GEONAMES', 'WEEKLY'),
    ('GHSL_UCDB', 'YEARLY'),
    ('EUROSTAT_GISCO', 'YEARLY'),
    ('WIKIDATA', 'WEEKLY')
ON CONFLICT (source_key) DO NOTHING;

REVOKE ALL ON TABLE
    network_operators,
    network_facilities,
    network_ixps,
    network_facility_operators,
    network_ixp_members,
    network_ixp_facilities,
    network_import_runs
FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON TABLE
            network_operators,
            network_facilities,
            network_ixps,
            network_facility_operators,
            network_ixp_members,
            network_ixp_facilities,
            network_import_runs
        FROM rf_api;
        GRANT SELECT ON TABLE
            network_operators,
            network_facilities,
            network_ixps,
            network_facility_operators,
            network_ixp_members,
            network_ixp_facilities,
            network_import_runs
        TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE
            network_operators,
            network_facilities,
            network_ixps,
            network_facility_operators,
            network_ixp_members,
            network_ixp_facilities,
            network_import_runs
        FROM rf_backup;
        GRANT SELECT ON TABLE
            network_operators,
            network_facilities,
            network_ixps,
            network_facility_operators,
            network_ixp_members,
            network_ixp_facilities,
            network_import_runs
        TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE network_operators, network_facilities, '
                'network_ixps, network_facility_operators, network_ixp_members, '
                'network_ixp_facilities, network_import_runs FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;

-- 0062 bigserial sequences are reserved for owner/CLI writes plus the
-- deliberate backup dump grant. The read-only API and other runtime roles
-- must not allocate or inspect them; rf_backup keeps only `USAGE, SELECT`
-- for pg_dump sequence state (never UPDATE and no table write grant).
REVOKE ALL ON SEQUENCE
    network_operators_id_seq,
    network_facilities_id_seq,
    network_ixps_id_seq,
    network_import_runs_id_seq
FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON SEQUENCE
            network_operators_id_seq,
            network_facilities_id_seq,
            network_ixps_id_seq,
            network_import_runs_id_seq
        FROM rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON SEQUENCE
            network_operators_id_seq,
            network_facilities_id_seq,
            network_ixps_id_seq,
            network_import_runs_id_seq
        FROM rf_backup;
        GRANT USAGE, SELECT ON SEQUENCE
            network_operators_id_seq,
            network_facilities_id_seq,
            network_ixps_id_seq,
            network_import_runs_id_seq
        TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor',
        'rf_live',
        'rf_watchdog',
        'rf_maint',
        'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON SEQUENCE network_operators_id_seq, '
                'network_facilities_id_seq, network_ixps_id_seq, '
                'network_import_runs_id_seq FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
