-- Wave 7: consolidated network backbone schema (routes, landings, bandwidth,
-- performance, routing/ASNs, outages/metrics, coverage, facility energy and
-- context, history/trends/watchlist, curation), source catalog seeds, worker
-- catalog seeds, and grants.
--
-- This single migration owns every Wave 7 schema object. Downstream tasks only
-- verify these tables/constraints/seeds/grants; they do not add migrations.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 63 in the same change.

-- ---------------------------------------------------------------------------
-- Routes, landing points, country bandwidth, and performance samples.
-- ---------------------------------------------------------------------------

CREATE TABLE network_landing_points (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    name text NOT NULL,
    city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    city_name text,
    country_code char(2) REFERENCES geo_countries(code),
    scope text NOT NULL DEFAULT 'EUROPE' CHECK (scope IN ('EUROPE','EXTERNAL')),
    external_country_code char(2),
    external_country_name text,
    location geography(Point, 4326),
    location_precision text NOT NULL CHECK (location_precision IN ('EXACT_PUBLIC','APPROXIMATE','CITY','UNKNOWN')),
    status text NOT NULL CHECK (status IN ('ACTIVE','PLANNED','UNDER_CONSTRUCTION','DECOMMISSIONED','UNKNOWN')),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_landing_points_source_external_uq UNIQUE (source_key, external_id),
    CONSTRAINT network_landing_points_name_chk CHECK (btrim(name) <> ''),
    CONSTRAINT network_landing_points_precision_geom_chk CHECK (
        (location_precision IN ('EXACT_PUBLIC','APPROXIMATE') AND location IS NOT NULL)
        OR (location_precision IN ('UNKNOWN','CITY') AND location IS NULL)),
    CONSTRAINT network_landing_points_scope_chk CHECK (
        (scope = 'EUROPE' AND country_code IS NOT NULL AND external_country_code IS NULL AND external_country_name IS NULL)
        OR (scope = 'EXTERNAL' AND country_code IS NULL AND external_country_code IS NOT NULL
            AND external_country_name IS NOT NULL AND btrim(external_country_name) <> ''))
);
CREATE INDEX network_landing_points_location_gist ON network_landing_points USING gist (location);
CREATE INDEX network_landing_points_country_idx ON network_landing_points (country_code, active);
CREATE INDEX network_landing_points_scope_idx ON network_landing_points (scope, external_country_code, active);
CREATE INDEX network_landing_points_city_idx ON network_landing_points (city_id);
CREATE INDEX network_landing_points_source_idx ON network_landing_points (source_key);

CREATE TABLE network_routes (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    name text NOT NULL,
    normalized_name text NOT NULL,
    route_type text NOT NULL CHECK (route_type IN ('TERRESTRIAL_FIBER','SUBMARINE_CABLE')),
    status text NOT NULL CHECK (status IN ('ACTIVE','PLANNED','UNDER_CONSTRUCTION','DECOMMISSIONED','UNKNOWN')),
    cross_border boolean NOT NULL DEFAULT false,
    owners text[] NOT NULL DEFAULT '{}',
    length_km numeric(10,2),
    capacity_gbps numeric(12,2),
    fiber_pairs smallint,
    rfs_year smallint,
    confidence text NOT NULL CHECK (confidence IN ('HIGH','MEDIUM','LOW','UNKNOWN')),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_routes_source_external_uq UNIQUE (source_key, external_id),
    CONSTRAINT network_routes_name_chk CHECK (btrim(name) <> '' AND btrim(normalized_name) <> ''),
    CONSTRAINT network_routes_owners_chk CHECK (
        cardinality(owners) <= 20 AND NOT ('' = ANY (owners))
        AND COALESCE(array_to_string(owners, ''), '') NOT LIKE '%@%'),
    CONSTRAINT network_routes_length_chk CHECK (length_km IS NULL OR length_km >= 0),
    CONSTRAINT network_routes_capacity_chk CHECK (capacity_gbps IS NULL OR capacity_gbps >= 0),
    CONSTRAINT network_routes_fiber_pairs_chk CHECK (fiber_pairs IS NULL OR fiber_pairs BETWEEN 1 AND 32767),
    CONSTRAINT network_routes_rfs_chk CHECK (rfs_year IS NULL OR rfs_year BETWEEN 1950 AND 2100)
);
CREATE INDEX network_routes_type_idx ON network_routes (route_type, active);
CREATE INDEX network_routes_status_idx ON network_routes (status);
CREATE INDEX network_routes_normalized_idx ON network_routes (normalized_name);
CREATE INDEX network_routes_owners_gin ON network_routes USING gin (owners);
CREATE INDEX network_routes_source_idx ON network_routes (source_key);

CREATE TABLE network_route_segments (
    id bigserial PRIMARY KEY,
    route_id bigint NOT NULL REFERENCES network_routes(id) ON DELETE CASCADE,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text,
    from_city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    to_city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    from_landing_id bigint REFERENCES network_landing_points(id) ON DELETE SET NULL,
    to_landing_id bigint REFERENCES network_landing_points(id) ON DELETE SET NULL,
    from_country_code char(2) REFERENCES geo_countries(code),
    to_country_code char(2) REFERENCES geo_countries(code),
    geometry_kind text NOT NULL CHECK (geometry_kind IN ('SOURCE_GEOMETRY','SIMPLIFIED_GEOMETRY','STRAIGHT_APPROX','CURVED_APPROX')),
    is_approximate boolean NOT NULL,
    geom geometry(LineString, 4326) NOT NULL,
    confidence text NOT NULL CHECK (confidence IN ('HIGH','MEDIUM','LOW','UNKNOWN')),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_route_segments_source_uq
        UNIQUE NULLS NOT DISTINCT (route_id, source_key, external_id),
    CONSTRAINT network_route_segments_approx_chk
        CHECK (is_approximate = (geometry_kind IN ('STRAIGHT_APPROX','CURVED_APPROX'))),
    CONSTRAINT network_route_segments_endpoint_chk CHECK (
        from_city_id IS NOT NULL OR to_city_id IS NOT NULL
        OR from_landing_id IS NOT NULL OR to_landing_id IS NOT NULL)
);
CREATE INDEX network_route_segments_geom_gist ON network_route_segments USING gist (geom);
CREATE INDEX network_route_segments_route_idx ON network_route_segments (route_id, active);
CREATE INDEX network_route_segments_from_city_idx ON network_route_segments (from_city_id) WHERE active;
CREATE INDEX network_route_segments_to_city_idx ON network_route_segments (to_city_id) WHERE active;
CREATE INDEX network_route_segments_from_landing_idx ON network_route_segments (from_landing_id) WHERE active;
CREATE INDEX network_route_segments_to_landing_idx ON network_route_segments (to_landing_id) WHERE active;
CREATE INDEX network_route_segments_countries_idx ON network_route_segments (from_country_code, to_country_code) WHERE active;

CREATE TABLE network_route_landings (
    route_id bigint NOT NULL REFERENCES network_routes(id) ON DELETE CASCADE,
    landing_id bigint NOT NULL REFERENCES network_landing_points(id) ON DELETE CASCADE,
    source_key text NOT NULL REFERENCES source_catalog(key),
    sequence smallint NOT NULL DEFAULT 0 CHECK (sequence >= 0),
    active boolean NOT NULL DEFAULT true,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (route_id, landing_id, source_key)
);
CREATE INDEX network_route_landings_landing_idx ON network_route_landings (landing_id, active);

CREATE TABLE network_country_bandwidth (
    id bigserial PRIMARY KEY,
    country_code char(2) NOT NULL REFERENCES geo_countries(code),
    year smallint NOT NULL,
    indicator text NOT NULL CHECK (indicator IN ('IT.NET.BNDW','IT.NET.BNDW.PC')),
    value numeric(18,4) NOT NULL CHECK (value >= 0),
    unit text NOT NULL CHECK (unit IN ('Mbps','bps_per_user')),
    source_key text NOT NULL REFERENCES source_catalog(key),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_country_bandwidth_source_uq UNIQUE (source_key, country_code, year, indicator),
    CONSTRAINT network_country_bandwidth_year_chk CHECK (year BETWEEN 2000 AND 2100),
    CONSTRAINT network_country_bandwidth_unit_chk CHECK (
        (indicator = 'IT.NET.BNDW' AND unit = 'Mbps')
        OR (indicator = 'IT.NET.BNDW.PC' AND unit = 'bps_per_user'))
);
CREATE INDEX network_country_bandwidth_country_idx ON network_country_bandwidth (country_code, indicator, year DESC);
CREATE INDEX network_country_bandwidth_source_idx ON network_country_bandwidth (source_key, active);

CREATE TABLE network_performance_samples (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    country_code char(2) NOT NULL REFERENCES geo_countries(code),
    city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    city_name text,
    operator_id bigint REFERENCES network_operators(id) ON DELETE SET NULL,
    operator_key text NOT NULL DEFAULT '',
    operator_name text,
    network_kind text NOT NULL CHECK (network_kind IN ('FIXED','MOBILE','ALL')),
    period_start date NOT NULL,
    period_end date NOT NULL,
    sample_count bigint NOT NULL CHECK (sample_count >= 100),
    median_download_mbps numeric(12,3) CHECK (median_download_mbps IS NULL OR median_download_mbps >= 0),
    median_upload_mbps numeric(12,3) CHECK (median_upload_mbps IS NULL OR median_upload_mbps >= 0),
    median_latency_ms numeric(12,3) CHECK (median_latency_ms IS NULL OR median_latency_ms >= 0),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_performance_samples_source_uq
        UNIQUE NULLS NOT DISTINCT (source_key, country_code, city_id, operator_key, network_kind, period_start, period_end),
    CONSTRAINT network_performance_samples_period_chk CHECK (period_end >= period_start),
    CONSTRAINT network_performance_samples_metric_chk
        CHECK (median_download_mbps IS NOT NULL OR median_upload_mbps IS NOT NULL OR median_latency_ms IS NOT NULL),
    CONSTRAINT network_performance_samples_operator_key_chk CHECK (char_length(operator_key) <= 200),
    CONSTRAINT network_performance_samples_operator_name_chk
        CHECK (operator_name IS NULL OR (char_length(operator_name) BETWEEN 1 AND 200 AND operator_name NOT LIKE '%@%'))
);
CREATE INDEX network_performance_samples_country_idx
    ON network_performance_samples (country_code, period_end DESC, source_key) WHERE active;
CREATE INDEX network_performance_samples_city_idx
    ON network_performance_samples (city_id, period_end DESC) WHERE active;
CREATE INDEX network_performance_samples_operator_idx
    ON network_performance_samples (operator_id) WHERE active;

-- ---------------------------------------------------------------------------
-- Routing layer: ASNs, prefixes, peering edges, BGP observations (Task 13).
-- ---------------------------------------------------------------------------

CREATE TABLE network_asns (
    id bigserial PRIMARY KEY,
    asn bigint NOT NULL UNIQUE,
    name text NOT NULL,
    normalized_name text NOT NULL,
    country_code char(2) REFERENCES geo_countries(code),
    operator_id bigint REFERENCES network_operators(id) ON DELETE SET NULL,
    source_key text NOT NULL REFERENCES source_catalog(key),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_asns_asn_chk CHECK (asn BETWEEN 1 AND 4294967295),
    CONSTRAINT network_asns_name_chk CHECK (btrim(name) <> '')
);
CREATE INDEX network_asns_normalized_idx ON network_asns (normalized_name);
CREATE INDEX network_asns_operator_idx ON network_asns (operator_id);
CREATE INDEX network_asns_country_idx ON network_asns (country_code);

CREATE TABLE network_prefixes (
    id bigserial PRIMARY KEY,
    prefix cidr NOT NULL,
    af smallint NOT NULL CHECK (af IN (4,6)),
    origin_asn bigint CHECK (origin_asn BETWEEN 1 AND 4294967295),
    origin_asn_id bigint REFERENCES network_asns(id) ON DELETE SET NULL,
    rpki_status text NOT NULL DEFAULT 'UNKNOWN' CHECK (rpki_status IN ('VALID','INVALID','UNKNOWN')),
    source_key text NOT NULL REFERENCES source_catalog(key),
    observed_at date NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_prefixes_uq UNIQUE NULLS NOT DISTINCT (source_key, prefix, origin_asn, observed_at),
    CONSTRAINT network_prefixes_family_chk CHECK (
        (af = 4 AND family(prefix) = 4) OR (af = 6 AND family(prefix) = 6))
);
CREATE INDEX network_prefixes_prefix_idx ON network_prefixes (prefix);
CREATE INDEX network_prefixes_origin_asn_idx ON network_prefixes (origin_asn_id);
CREATE INDEX network_prefixes_source_idx ON network_prefixes (source_key, active);

CREATE TABLE network_peering_edges (
    id bigserial PRIMARY KEY,
    from_asn_id bigint NOT NULL REFERENCES network_asns(id) ON DELETE CASCADE,
    to_asn_id bigint NOT NULL REFERENCES network_asns(id) ON DELETE CASCADE,
    relationship text NOT NULL CHECK (relationship IN ('UPSTREAM','DOWNSTREAM','PEER','UNKNOWN')),
    source_key text NOT NULL REFERENCES source_catalog(key),
    observed_at date NOT NULL,
    collectors_count integer NOT NULL DEFAULT 1 CHECK (collectors_count > 0),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_peering_edges_uq UNIQUE (source_key, from_asn_id, to_asn_id, relationship, observed_at),
    CONSTRAINT network_peering_edges_self_chk CHECK (from_asn_id <> to_asn_id)
);
CREATE INDEX network_peering_edges_pair_idx ON network_peering_edges (from_asn_id, to_asn_id);

CREATE TABLE network_routing_observations (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    collector text NOT NULL,
    peer_asn bigint NOT NULL CHECK (peer_asn BETWEEN 1 AND 4294967295),
    prefix cidr NOT NULL,
    as_path bigint[] NOT NULL DEFAULT '{}'::bigint[] CHECK (cardinality(as_path) <= 64),
    origin_asn bigint CHECK (origin_asn BETWEEN 1 AND 4294967295),
    observed_at timestamptz NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    CONSTRAINT network_routing_observations_uq UNIQUE (source_key, collector, peer_asn, prefix, as_path, observed_at)
);
CREATE INDEX network_routing_observations_observed_idx ON network_routing_observations (observed_at DESC);
CREATE INDEX network_routing_observations_prefix_idx ON network_routing_observations (prefix);

-- ---------------------------------------------------------------------------
-- Outages, network metrics, IXP traffic samples (Task 15).
-- ---------------------------------------------------------------------------

CREATE TABLE network_outage_events (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    title text NOT NULL,
    scope text NOT NULL CHECK (scope IN ('COUNTRY','ASN')),
    country_code char(2) REFERENCES geo_countries(code),
    asn bigint CHECK (asn BETWEEN 1 AND 4294967295),
    city_id bigint REFERENCES network_cities(id) ON DELETE SET NULL,
    ixp_id bigint REFERENCES network_ixps(id) ON DELETE SET NULL,
    severity text,
    started_at timestamptz,
    ended_at timestamptz,
    detected_at timestamptz NOT NULL,
    source_url text,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_outage_events_uq UNIQUE (source_key, external_id),
    CONSTRAINT network_outage_events_entity_chk CHECK (
        (scope='COUNTRY' AND country_code IS NOT NULL AND asn IS NULL) OR
        (scope='ASN' AND asn IS NOT NULL)),
    CONSTRAINT network_outage_events_title_chk CHECK (char_length(title) BETWEEN 1 AND 300),
    CONSTRAINT network_outage_events_ended_chk CHECK (ended_at IS NULL OR started_at IS NULL OR ended_at >= started_at)
);
CREATE INDEX network_outage_events_country_idx ON network_outage_events (country_code, detected_at DESC);
CREATE INDEX network_outage_events_asn_idx ON network_outage_events (asn, detected_at DESC);
CREATE INDEX network_outage_events_active_idx ON network_outage_events (active, detected_at DESC);

CREATE TABLE network_network_metrics (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    scope text NOT NULL CHECK (scope IN ('COUNTRY','ASN')),
    entity_code text NOT NULL,
    metric text NOT NULL CHECK (metric IN ('TRAFFIC_INDEX','QUALITY_INDEX','LATENCY_MS','JITTER_MS','PACKET_LOSS_PCT','OUTAGE_SIGNAL','ANOMALY_INDEX')),
    period_start timestamptz NOT NULL,
    period_end timestamptz NOT NULL,
    value numeric(18,4) NOT NULL,
    unit text NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_network_metrics_uq UNIQUE (source_key, scope, entity_code, metric, period_start, period_end),
    CONSTRAINT network_network_metrics_period_chk CHECK (period_end > period_start)
);
CREATE INDEX network_network_metrics_entity_idx ON network_network_metrics (scope, entity_code, metric, period_end DESC);

CREATE TABLE network_ixp_traffic_samples (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    ixp_id bigint REFERENCES network_ixps(id) ON DELETE SET NULL,
    ixp_external_id text NOT NULL,
    metric text NOT NULL CHECK (metric IN ('TRAFFIC_GBPS_AVG','TRAFFIC_GBPS_PEAK','TRAFFIC_GBPS_95TH')),
    period_start date NOT NULL,
    period_end date NOT NULL,
    value numeric(18,3) NOT NULL CHECK (value >= 0),
    sample_kind text NOT NULL CHECK (sample_kind IN ('PUBLIC_STATS','CUSTOMER_SCOPED')),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_ixp_traffic_samples_uq UNIQUE NULLS NOT DISTINCT (source_key, ixp_id, ixp_external_id, metric, period_start, period_end),
    CONSTRAINT network_ixp_traffic_samples_period_chk CHECK (period_end >= period_start)
);
CREATE INDEX network_ixp_traffic_samples_ixp_idx ON network_ixp_traffic_samples (ixp_id, period_end DESC);

-- ---------------------------------------------------------------------------
-- Coverage units and stats (Task 17).
-- ---------------------------------------------------------------------------

CREATE TABLE network_coverage_units (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    country_code char(2) NOT NULL REFERENCES geo_countries(code),
    unit_code text NOT NULL,
    unit_name text NOT NULL,
    level text NOT NULL CHECK (level IN ('COUNTRY','NUTS','LAU','MUNICIPALITY')),
    geom geometry(MultiPolygon,4326),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_coverage_units_uq UNIQUE (source_key, unit_code, level),
    CONSTRAINT network_coverage_units_name_chk CHECK (btrim(unit_code) <> '' AND btrim(unit_name) <> '')
);
CREATE INDEX network_coverage_units_geom_gist ON network_coverage_units USING gist (geom) WHERE geom IS NOT NULL;
CREATE INDEX network_coverage_units_country_idx ON network_coverage_units (country_code, level, active);

CREATE TABLE network_coverage_stats (
    id bigserial PRIMARY KEY,
    unit_id bigint NOT NULL REFERENCES network_coverage_units(id) ON DELETE CASCADE,
    source_key text NOT NULL REFERENCES source_catalog(key),
    technology text NOT NULL CHECK (technology IN ('FIXED','FTTH','FTTC','DSL','HFC','FWA','4G','5G','5G_SA','VHCN','GIGABIT')),
    metric text NOT NULL CHECK (metric IN ('COVERAGE_PCT','PREMISES_COVERED','PREMISES_TOTAL','TAKEUP_PCT','MAX_DOWNLOAD_MBPS','MEDIAN_DOWNLOAD_MBPS')),
    value numeric(18,4) NOT NULL CHECK (value >= 0),
    unit text NOT NULL CHECK (unit IN ('percent','premises','Mbps')),
    period_date date NOT NULL,
    geography_type text NOT NULL DEFAULT 'PREMISES' CHECK (geography_type IN ('PREMISES','OUTDOOR','INDOOR')),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_coverage_stats_uq UNIQUE NULLS NOT DISTINCT (source_key, unit_id, technology, metric, period_date, geography_type)
);
CREATE INDEX network_coverage_stats_unit_idx ON network_coverage_stats (unit_id, period_date DESC);
CREATE INDEX network_coverage_stats_source_idx ON network_coverage_stats (source_key, active);

-- ---------------------------------------------------------------------------
-- Facility energy and context (Task 19).
-- ---------------------------------------------------------------------------

CREATE TABLE network_facility_energy (
    id bigserial PRIMARY KEY,
    facility_id bigint NOT NULL REFERENCES network_facilities(id) ON DELETE CASCADE,
    source_key text NOT NULL REFERENCES source_catalog(key),
    metric text NOT NULL CHECK (metric IN ('IT_POWER_KW','TOTAL_POWER_MW','ENERGY_KWH_YEAR','PUE','WUE_L_PER_KWH','ERF','REF','WATER_M3_YEAR','RACK_COUNT','OCCUPANCY_PCT','TIER')),
    value numeric(18,4) NOT NULL CHECK (value >= 0),
    unit text NOT NULL,
    period_year smallint NOT NULL CHECK (period_year BETWEEN 2000 AND 2100),
    provenance text NOT NULL CHECK (provenance IN ('SOURCE','SELF_REPORTED','OPERATOR_DISCLOSURE')),
    source_url text,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_facility_energy_source_uq UNIQUE NULLS NOT DISTINCT (source_key, facility_id, metric, period_year),
    CONSTRAINT network_facility_energy_pue_chk CHECK (metric <> 'PUE' OR (metric = 'PUE' AND value >= 1)),
    CONSTRAINT network_facility_energy_source_url_chk CHECK (
        source_url IS NULL OR (
            char_length(source_url) <= 500
            AND source_url ~ '^https?://'
            AND source_url NOT LIKE '%@%'
        ))
);
CREATE INDEX network_facility_energy_facility_idx ON network_facility_energy (facility_id, active);

CREATE TABLE network_facility_context (
    id bigserial PRIMARY KEY,
    facility_id bigint NOT NULL REFERENCES network_facilities(id) ON DELETE CASCADE,
    source_key text NOT NULL REFERENCES source_catalog(key),
    context_type text NOT NULL CHECK (context_type IN ('GRID_PROXIMITY','WATER_RISK','SOLAR_PVOUT','WIND_POWER_DENSITY','POWER_PLANT_PROXIMITY')),
    value numeric(18,4) NOT NULL CHECK (value >= 0),
    unit text NOT NULL,
    period_year smallint CHECK (period_year BETWEEN 2000 AND 2100),
    provenance text NOT NULL CHECK (provenance IN ('SOURCE','DERIVED')),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_facility_context_uq UNIQUE NULLS NOT DISTINCT (source_key, facility_id, context_type, period_year)
);
CREATE INDEX network_facility_context_facility_idx ON network_facility_context (facility_id, active);

-- ---------------------------------------------------------------------------
-- History snapshots, change events, trend points, watchlist (Task 22).
-- ---------------------------------------------------------------------------

CREATE TABLE network_entity_snapshots (
    id bigserial PRIMARY KEY,
    entity_type text NOT NULL CHECK (entity_type IN ('ROUTE','LANDING','FACILITY','IXP','MEMBER','CITY','OPERATOR','COVERAGE_UNIT','ASN')),
    entity_id bigint NOT NULL,
    source_key text NOT NULL REFERENCES source_catalog(key),
    snapshot_date date NOT NULL,
    safe_state jsonb NOT NULL CHECK (jsonb_typeof(safe_state) = 'object'),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_entity_snapshots_uq UNIQUE (entity_type, entity_id, source_key, snapshot_date)
);
CREATE INDEX network_entity_snapshots_date_idx ON network_entity_snapshots (entity_type, entity_id, snapshot_date DESC);

CREATE TABLE network_change_events (
    id bigserial PRIMARY KEY,
    entity_type text NOT NULL CHECK (entity_type IN ('ROUTE','LANDING','FACILITY','IXP','MEMBER','CITY','OPERATOR','COVERAGE_UNIT','ASN')),
    entity_id bigint NOT NULL,
    entity_key text,
    source_key text NOT NULL REFERENCES source_catalog(key),
    change_kind text NOT NULL CHECK (change_kind IN ('CREATED','UPDATED','DEACTIVATED','REACTIVATED')),
    changed_fields text[] NOT NULL DEFAULT '{}',
    before jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(before) = 'object'),
    after jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(after) = 'object'),
    snapshot_date date NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_change_events_uq UNIQUE (entity_type, entity_id, source_key, snapshot_date, change_kind)
);
CREATE INDEX network_change_events_snapshot_idx ON network_change_events (snapshot_date DESC);

CREATE TABLE network_trend_points (
    id bigserial PRIMARY KEY,
    entity_type text NOT NULL CHECK (entity_type IN ('COUNTRY','CITY','IXP','ROUTE','SOURCE','COVERAGE')),
    entity_key text NOT NULL,
    metric text NOT NULL CHECK (metric IN ('declared_ixp_speed_mbps','operational_ixp_speed_mbps','declared_ixp_port_count','routes_active','landings_active','landings_external','coverage_gigabit_pct','coverage_5g_pct','coverage_ftth_pct','country_bandwidth_mbps','country_bandwidth_bps_per_user','measured_median_download_mbps','measured_median_latency_ms')),
    period_date date NOT NULL,
    value numeric(18,4) NOT NULL,
    unit text NOT NULL,
    source_key text NOT NULL REFERENCES source_catalog(key),
    fetched_at timestamptz NOT NULL DEFAULT now(),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_trend_points_uq UNIQUE (entity_type, entity_key, metric, period_date, source_key)
);
CREATE INDEX network_trend_points_metric_idx ON network_trend_points (metric, entity_type, entity_key, period_date DESC);

CREATE TABLE network_watchlist (
    id bigserial PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    watchdog_id uuid NOT NULL REFERENCES watchdogs(id) ON DELETE CASCADE,
    entity_type text NOT NULL CHECK (entity_type IN ('CITY','COUNTRY','IXP','ROUTE','SOURCE','ASN')),
    entity_key text NOT NULL,
    change_filter text NOT NULL CHECK (change_filter IN ('ANY','ROUTE_CHANGED','CAPACITY_CHANGED','COVERAGE_CHANGED','OUTAGE','FRESHNESS_STALE')),
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_watchlist_uq UNIQUE (user_id, watchdog_id, entity_type, entity_key, change_filter)
);
CREATE INDEX network_watchlist_user_idx ON network_watchlist (user_id, active);

-- ---------------------------------------------------------------------------
-- Admin curation rules (Task 24).
-- ---------------------------------------------------------------------------

CREATE TABLE network_curation_rules (
    id bigserial PRIMARY KEY,
    action text NOT NULL CHECK (action IN ('SUPPRESS','MERGE','APPROXIMATE','DISMISS_CONFLICT')),
    entity_type text NOT NULL CHECK (entity_type IN ('CITY','FACILITY','IXP','OPERATOR','ROUTE','LANDING','ASN','CONFLICT')),
    entity_id bigint,
    target_id bigint,
    conflict_key text,
    reason text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    actor_user_id uuid REFERENCES users(id) ON DELETE SET NULL,
    active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT network_curation_target_chk CHECK (
        (action IN ('SUPPRESS','APPROXIMATE') AND entity_id IS NOT NULL AND target_id IS NULL AND conflict_key IS NULL)
        OR (action = 'MERGE' AND entity_id IS NOT NULL AND target_id IS NOT NULL AND entity_id <> target_id AND conflict_key IS NULL)
        OR (action = 'DISMISS_CONFLICT' AND conflict_key IS NOT NULL AND entity_id IS NULL AND target_id IS NULL))
);
CREATE UNIQUE INDEX network_curation_active_uq
    ON network_curation_rules (action, entity_type, entity_id, target_id, conflict_key)
    NULLS NOT DISTINCT WHERE active;
CREATE INDEX network_curation_entity_idx
    ON network_curation_rules (entity_type, entity_id) WHERE active;

-- ---------------------------------------------------------------------------
-- Shared updated_at triggers.
-- ---------------------------------------------------------------------------

CREATE TRIGGER network_landing_points_set_updated_at BEFORE UPDATE ON network_landing_points
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_routes_set_updated_at BEFORE UPDATE ON network_routes
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_route_segments_set_updated_at BEFORE UPDATE ON network_route_segments
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_country_bandwidth_set_updated_at BEFORE UPDATE ON network_country_bandwidth
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_performance_samples_set_updated_at BEFORE UPDATE ON network_performance_samples
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_asns_set_updated_at BEFORE UPDATE ON network_asns
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_prefixes_set_updated_at BEFORE UPDATE ON network_prefixes
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_peering_edges_set_updated_at BEFORE UPDATE ON network_peering_edges
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_outage_events_set_updated_at BEFORE UPDATE ON network_outage_events
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_network_metrics_set_updated_at BEFORE UPDATE ON network_network_metrics
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_ixp_traffic_samples_set_updated_at BEFORE UPDATE ON network_ixp_traffic_samples
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_coverage_units_set_updated_at BEFORE UPDATE ON network_coverage_units
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_coverage_stats_set_updated_at BEFORE UPDATE ON network_coverage_stats
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_facility_energy_set_updated_at BEFORE UPDATE ON network_facility_energy
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_facility_context_set_updated_at BEFORE UPDATE ON network_facility_context
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_entity_snapshots_set_updated_at BEFORE UPDATE ON network_entity_snapshots
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_trend_points_set_updated_at BEFORE UPDATE ON network_trend_points
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_watchlist_set_updated_at BEFORE UPDATE ON network_watchlist
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER network_curation_rules_set_updated_at BEFORE UPDATE ON network_curation_rules
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- Constraint extensions on pre-existing tables.
-- ---------------------------------------------------------------------------

ALTER TABLE network_import_runs DROP CONSTRAINT IF EXISTS network_import_runs_import_kind_chk;
ALTER TABLE network_import_runs ADD CONSTRAINT network_import_runs_import_kind_chk CHECK (
    import_kind IN (
        'CITIES','BOUNDARIES','FACILITIES','ROUTES','LANDINGS','PERFORMANCE',
        'ROUTING','METRICS','COVERAGE','ENERGY','HISTORY','CURATION'
    ));

ALTER TABLE alert_events DROP CONSTRAINT IF EXISTS alert_events_entity_chk;
ALTER TABLE alert_events ADD CONSTRAINT alert_events_entity_chk CHECK (
    entity_type IN ('STATION','CHANNEL','REPEATER','TEST','BTS_SITE','SATELLITE','NETWORK'));

ALTER TABLE user_favorites DROP CONSTRAINT IF EXISTS user_favorites_type_chk;
ALTER TABLE user_favorites ADD CONSTRAINT user_favorites_type_chk CHECK (
    entity_type IN (
        'STATION','BTS_SITE','REPEATER',
        'NETWORK_CITY','NETWORK_ROUTE','NETWORK_IXP','NETWORK_ASN',
        'NETWORK_LANDING','NETWORK_FACILITY'
    ));

-- ---------------------------------------------------------------------------
-- Approved/enabled Wave 7 sources.
-- ---------------------------------------------------------------------------

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'WORLD_BANK_BANDWIDTH',
        'World Bank bandwidth indicators',
        'NETWORK_INFRA',
        'CC BY 4.0 (World Bank Open Data, Terms of Use for Datasets; indicator source ITU)',
        'International Telecommunication Union (ITU) via World Bank Open Data (CC BY 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets',
        'approved',
        'Brak danych osobowych; wskaźniki krajowe IT.NET.BNDW (Mbps) i IT.NET.BNDW.PC (bps/użytkownika), roczne, źródło ITU; wymagana atrybucja ITU/World Bank; API v2 bez klucza, fallback CSV/JSON offline.',
        'YEARLY', 3600, 24, 31536000, 'HIGH'
    ),
    (
        'MLAB_NDT',
        'M-Lab NDT performance data',
        'NETWORK_INFRA',
        'CC0 1.0 Universal',
        'The M-Lab NDT (Network Diagnostic Tool) Dataset, https://measurementlab.net/data/ndt/',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.measurementlab.net/data/ndt/',
        'approved',
        'CC0; import wyłącznie zagregowanych wierszy (kraj/miasto/operator/okres) z offline CLI; bez IP, UUID, surowych rekordów i danych osobowych; minimum 100 próbek; eksport BigQuery z konta użytkownika (subskrypcja M-Lab Discuss), brak SDK/sekretów w runtime/repo.',
        'WEEKLY', 2592000, 1, 7776000, 'MEDIUM'
    ),
    (
        'OOKLA_OPEN',
        'Ookla Open Data speedtest',
        'NETWORK_INFRA',
        'CC BY-NC-SA 4.0',
        'Speedtest by Ookla Global Fixed and Mobile Network Performance Map Tiles (CC BY-NC-SA 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://github.com/teamookla/ookla-open-data',
        'approved',
        'CC BY-NC-SA 4.0; projekt wyłącznie niekomercyjny/badawczy; import tylko zagregowanych wierszy kraj/miasto/okres (fixed/mobile) z offline CLI; bez geometrii kafelków, IP, UUID i danych osobowych; minimum 100 próbek; atrybucja Ookla + share-alike dla bazy pochodnej; brak pobierania świata w aplikacji.',
        'QUARTERLY', 7776000, 1, 15552000, 'MEDIUM'
    ),
    (
        'OPEN_FIBRE_DATA',
        'Open Fibre Data Standard datasets',
        'NETWORK_INFRA',
        'Per-dataset licence (Open Fibre Data Standard / national open data) — verify before enabling',
        'Open Fibre Data Standard publishers (attribution per dataset)',
        false, 'FREE_NO_KEY', true, NULL,
        'https://standard.ofds.info/en/latest/',
        'pending',
        'Brak danych osobowych; licencja zależy od wydawcy zbioru (np. Licence Ouverte, ODbL) — przed włączeniem weryfikacja licencji i atrybucji w PR; brak pisemnej zgody domyślnie; brak danych w repo do czasu weryfikacji.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'HELCOM_CABLES',
        'HELCOM submarine cables (HOLAS 3)',
        'NETWORK_INFRA',
        'CC-BY (HELCOM data policy; cite HELCOM HOLAS 3 Dataset (2023))',
        'HELCOM HOLAS 3 Dataset (2023) — Submarine cables HOLAS 3, HELCOM MADS',
        true, 'FREE_NO_KEY', true, NULL,
        'https://helcom.fi/baltic-sea-trends/data/data-policy/',
        'approved',
        'Offline CLI conversion z HELCOM MADS/ArcGIS REST/WFS/zip dla rekordu HOLAS 3 „cables” (metadata record 9026b43c-7da8-4a8f-8854-4a4dba50fb12; ReMAP 2024 potwierdza oryginalny zbiór kabli); tylko geometrie i bezpieczne pola (name/type/status/start_year/end_year, bez notes/raw/kontaktów); zasięg wyłącznie Baltic Sea (2016–2021) — nie globalny; atrybucja HELCOM HOLAS 3 Dataset (2023).',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'PCH_IXP_DIRECTORY',
        'PCH IXP Directory',
        'NETWORK_INFRA',
        'CC BY-NC-SA 3.0 Unported (PCH API data; site footer CC BY-NC-SA 4.0; non-commercial, attribution, share-alike)',
        'PCH IXP Directory (https://www.pch.net/ixp/data) — CC BY-NC-SA',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.pch.net/ixp/data',
        'approved',
        'Wyłącznie niekomercyjne/badawcze użycie z atrybucją i share-alike; katalog IXP (nazwa, kraj, miasto, publiczne współrzędne, status, liczba uczestników) i publiczne statystyki ruchu; import wyłącznie offline CSV/JSON z udokumentowanego API/eksportu (https://pch.net/api/ixp/directory/Active?format=csv), bez scrapingu HTML; brak kontaktów, osób, URL-i i raw; pola traf/avg/trgh są opisane w dokumentacji jako „bytes” i wymagają weryfikacji jednostki/okresu przed importem — bez weryfikacji wartość nie jest zapisywana; nie mieszać z deklarowaną pojemnością portów PeeringDB.',
        'WEEKLY', 604800, 1, 1209600, 'MEDIUM'
    ),
    (
        'OONI',
        'OONI aggregated network interference',
        'NETWORK_INFRA',
        'CC BY-NC-SA 4.0',
        'Open Observatory of Network Interference (OONI) — data CC BY-NC-SA 4.0',
        true, 'FREE_NO_KEY', true, NULL,
        'https://github.com/ooni/license/blob/master/data/LICENSE.md',
        'approved',
        'CC BY-NC-SA 4.0; wyłącznie niekomercyjne/badawcze użycie z atrybucją i share-alike; import tylko zagregowanych wskaźników anomalii/ograniczeń na poziomie kraj/ASN z offline CLI (S3 ooni-data-eu-fra --no-sign-request lub API); minimum próbek, bez surowych pomiarów probe-level, ID pomiaru/probe, IP, URL-i testowanych i raw; brak scrapingu; dane nie są potwierdzeniem awarii.',
        'MONTHLY', 2592000, 1, 3888000, 'MEDIUM'
    ),
    (
        'RTR_BROADBAND_ATLAS',
        'RTR Breitbandatlas coverage',
        'NETWORK_INFRA',
        'CC BY 3.0 AT',
        'Breitbandatlas — © RTR-GmbH / Breitbandbüro (CC BY 3.0 AT)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.data.gv.at/breitbandatlas',
        'approved',
        'CC BY 3.0 AT (według DCAT data.gv.at; nie używać nieaktualnych kopii oznaczających cc-by-sa); import offline tylko zagregowanych wskaźników pokrycia na poziomie LAU/gminy (agregacja z rastra 100×100 m wykonywana offline poza repo; bez przechowywania komórek rastra, adresów, postcode, punktów i danych osobowych); atrybucja RTR-GmbH/Breitbandbüro.',
        'QUARTERLY', 7776000, 1, 15552000, 'MEDIUM'
    ),
    (
        'ANACOM_COVERAGE',
        'ANACOM fixed broadband coverage',
        'NETWORK_INFRA',
        'CC BY 4.0',
        'ANACOM — Cobertura da Rede Fixa de Comunicações Eletrónicas (GEO.ANACOM, CC BY 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas',
        'approved',
        'CC BY 4.0 (nowy zbiór GEO.ANACOM z 2026-12-07; stary wpis z 2023 „Licença não especificada” nie jest używany); źródło WMS/Geo.ANACOM opisuje pokrycie potencjalne na poziomie adresu — import wyłącznie zagregowanych wskaźników LAU/gmina przygotowanych offline, bez adresów, postcode, geometrii adresowych, punktów i danych osobowych; brak zapisu surowych rekordów; atrybucja ANACOM.',
        'QUARTERLY', 7776000, 1, 15552000, 'MEDIUM'
    ),
    (
        'WRI_POWER_PLANTS',
        'Global Power Plant Database v1.3.0',
        'NETWORK_INFRA',
        'CC BY 4.0',
        'Global Energy Observatory, Google, KTH Royal Institute of Technology in Stockholm, Enipedia, World Resources Institute. 2021. Global Power Plant Database v1.3.0 (CC BY 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://datasets.wri.org/datasets/global-power-plant-database',
        'approved',
        'CC BY 4.0; v1.3.0 (2021, projekt nieaktualizowany od 2022) — tylko kontekst odległości do najbliższej elektrowni (POWER_PLANT_PROXIMITY) liczony offline z publicznych współrzędnych obiektów, nie gwarancja przyłącza/mocy ani źródło energii per-obiekt; brak PII/raw/kontaktów; atrybucja WRI i współautorów.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'CLOUDFLARE_RADAR',
        'Cloudflare Radar',
        'NETWORK_INFRA',
        'CC BY-NC 4.0',
        'Cloudflare Radar (https://radar.cloudflare.com/)',
        true, 'FREE_KEY', false, 'CLOUDFLARE_RADAR_API_TOKEN',
        'https://developers.cloudflare.com/radar/',
        'approved',
        'Wyłącznie niekomercyjne/badawcze użycie; tylko zagregowane metryki kraj/ASN i zdarzenia awarii; bez IP, surowych zdarzeń, danych osobowych; token wyłącznie env/Coolify, nigdy w repo; brak scrapingu.',
        'DAILY', 3600, 12, 172800, 'MEDIUM'
    ),
    (
        'ROUTEVIEWS',
        'RouteViews BGP observations',
        'NETWORK_INFRA',
        'CC BY 4.0',
        'RouteViews (University of Oregon)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.routeviews.org/routeviews/',
        'approved',
        'Tylko zagregowane obserwacje BGP (ASN, prefix, AS_PATH, collector, czas); bez IP peerów, next-hop, surowych MRT i raw; atrybucja RouteViews; import offline po konwersji bgpdump/bgpkit.',
        'WEEKLY', 3600, 4, 1209600, 'MEDIUM'
    ),
    (
        'RIPE_RIS',
        'RIPE NCC Routing Information Service (RIS)',
        'NETWORK_INFRA',
        'RIPE NCC RIS / RIPE Data Repository Terms and Conditions (scientific research/network operation, non-commercial; no redistribution/repackaging; account/T&C)',
        'RIPE NCC RIS',
        false, 'FREE_NO_KEY', true, NULL,
        'https://www.ripe.net/about-us/legal/ripe-data-repository-terms-and-conditions',
        'pending',
        'RESEARCH-CONDITIONAL: Art. 3.1 scientific research/network operation, 3.2 no redistribution, 3.3 no repackaging/compiling/re-distributing/reuse bez pisemnej zgody, 3.6 attribution, 3.8 inform NCC; konto/T&C RIPE NCC Access; po akceptacji tylko lokalne/offline badania/agregaty, bez publicznego bulk/redystrybucji; brak danych w repo do weryfikacji/outreachu.',
        'WEEKLY', 3600, 4, 1209600, 'MEDIUM'
    ),
    (
        'RIPESTAT',
        'RIPE NCC RIPEstat',
        'NETWORK_INFRA',
        'RIPE NCC RIPEstat Service Terms and Conditions (research/analysis allowed; no re-packaging/compiling/redistribution; notification stat@ripe.net + attribution on publication; commercial written consent)',
        'RIPE NCC RIPEstat',
        false, 'FREE_NO_KEY', true, NULL,
        'https://www.ripe.net/about-us/legal/ripestat-service-terms-and-conditions',
        'pending',
        'RESEARCH-CONDITIONAL: Art. 3.1 research/network analysis/monitoring/debugging allowed; 3.2 przy publikacji badań e-mail stat@ripe.net + atrybucja; 3.3 zakaz re-packagingu/kompilowania/redystrybucji; komercja tylko pisemnie; po rejestracji/limicie tylko lokalne/offline zapytania i agregaty badawcze, bez publicznego bulk/redystrybucji; brak danych w repo.',
        'DAILY', 3600, 1, 172800, 'MEDIUM'
    ),
    (
        'IODA',
        'IODA (Internet Outage Detection and Analysis)',
        'NETWORK_INFRA',
        'No formal open license — Copyright Georgia Tech Research Corporation; written permission required',
        'IODA, Georgia Institute of Technology',
        false, 'FREE_NO_KEY', true, NULL,
        'https://api.ioda.inetintel.cc.gatech.edu/v2/',
        'pending',
        'Brak formalnej licencji; API publiczne bez klucza, ale nie wolno zakładać prawa do redystrybucji/utrwalania; do włączenia wymagana pisemna zgoda z consent_reference/consent_date; brak IP/UUID/raw; tylko agregaty kraj/ASN.',
        'UNKNOWN', 86400, 1, 86400, 'LOW'
    ),
    (
        'IXP_TRAFFIC_OPTIONAL',
        'IXP traffic statistics (per-IXP agreement)',
        'NETWORK_INFRA',
        'Per-IXP written agreement (IX-API partner/contract; public stats pages have no verified open licence)',
        'Per-IXP (do ustalenia w umowie)',
        false, 'FREE_KEY', false, 'IXP_TRAFFIC_API_TOKEN',
        'https://www.ix-api.net/',
        'pending',
        'Brak publicznego otwartego API statystyk ruchu dla DE-CIX/AMS-IX/LINX; IX-API/statystyki są customer-scoped i wymagają umowy; import wyłącznie zagregowanych pomiarów IXP po pisemnej zgodzie; bez danych klientów/IP/raw.',
        'UNKNOWN', 86400, 1, 86400, 'LOW'
    ),
    (
        'ARCEP_COVERAGE',
        'ARCEP Mon réseau mobile coverage',
        'NETWORK_INFRA',
        'Licence Ouverte / Open Licence (Etalab)',
        'ARCEP — Mon réseau mobile / données ouvertes (data.gouv.fr, Licence Ouverte)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.data.gouv.fr/datasets/mon-reseau-mobile',
        'approved',
        'Tylko zagregowane wskaźniki pokrycia/przepustowości na poziomie gminy/LAU (bez adresów, współrzędnych punktowych i danych osobowych); import offline; atrybucja ARCEP + link Licencji Ouverte.',
        'QUARTERLY', 7776000, 1, 15552000, 'MEDIUM'
    ),
    (
        'OFCOM_CONNECTED_NATIONS',
        'Ofcom Connected Nations',
        'NETWORK_INFRA',
        'Open Government Licence v3.0',
        '© Ofcom — Connected Nations (Open Government Licence v3.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.ofcom.org.uk/about-ofcom/our-research/opendata',
        'approved',
        'Tylko agregaty LAU/UK/nations z plików LAU/national — pliki postcode/output-area/address są odrzucane przez importer; bez adresów i danych osobowych; import offline; atrybucja Ofcom + link OGL.',
        'QUARTERLY', 15552000, 1, 31536000, 'MEDIUM'
    ),
    (
        'WRI_AQUEDUCT',
        'WRI Aqueduct 4.0 water risk',
        'NETWORK_INFRA',
        'CC BY 4.0',
        'Source: WRI Aqueduct 4.0 (World Resources Institute, CC BY 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.wri.org/aqueduct/faq',
        'approved',
        'Basin-level water risk (Aqueduct 4.0); offline lookup by facility coordinates; no PII/raw; attribution WRI.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'GLOBAL_SOLAR_ATLAS',
        'Global Solar Atlas 2.0',
        'NETWORK_INFRA',
        'CC BY 4.0 (World Bank/Solargis with mandatory World Bank terms and attribution)',
        'Data/information/map obtained from the Global Solar Atlas 2.0 (Solargis s.r.o. for World Bank Group/ESMAP, CC BY 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://globalsolaratlas.info/support/terms-of-use',
        'approved',
        'Tylko próbki rastrowe/punkty offline (PVOUT/GHI), bez pełnego rastra w repo; atrybucja Solargis/World Bank; brak PII.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'GLOBAL_WIND_ATLAS',
        'Global Wind Atlas 4.0',
        'NETWORK_INFRA',
        'CC BY 4.0 (DTU/World Bank)',
        'Data/information/map obtained from the Global Wind Atlas 4.0 (DTU Wind and Energy Systems/World Bank Group/ESMAP, CC BY 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://globalwindatlas.info/en/about/TermsOfUse',
        'approved',
        'Tylko próbki rastrowe/punkty offline; atrybucja DTU/World Bank; brak PII.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'EU_EED_DC_REPORTING',
        'European database on data centres (EED Article 12)',
        'NETWORK_INFRA',
        'EU EED Article 12 / Delegated Regulation (EU) 2024/1364 aggregated EU database — API/reuse terms to verify',
        'European Commission — European database on data centres (EED Article 12, Regulation (EU) 2024/1364)',
        false, 'FREE_NO_KEY', true, NULL,
        'https://energy.ec.europa.eu/topics/energy-efficiency/energy-efficiency-targets-directive-and-rules/energy-efficiency-directive/energy-performance-data-centres_en',
        'pending',
        'Baza UE publikuje wyłącznie agregaty na poziomie państw/UE (bez danych pojedynczych centrów — te są poufne); brak zweryfikowanego API/licencji ponownego użycia; do włączenia po weryfikacji ToU i tylko agregaty krajowe; bez danych osobowych/raw.',
        'YEARLY', 2592000, 1, 31536000, 'MEDIUM'
    )
ON CONFLICT (key) DO NOTHING;

-- IODA and per-IXP traffic require written consent before approval/use even
-- though both stay pending+disabled in the catalog.
UPDATE source_catalog
SET consent_required = true
WHERE key IN ('IODA', 'IXP_TRAFFIC_OPTIONAL');

-- Restored research sources: approved+disabled (12).
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'IT_AGCOM_COVERAGE',
        'AGCOM BroadbandMap coverage',
        'NETWORK_INFRA',
        'CC BY 4.0',
        'BroadbandMap di Agcom — Autorità per le garanzie nelle comunicazioni (CC BY 4.0)',
        false, 'FREE_NO_KEY', true,
        'https://www.agcom.it/termini-e-condizioni',
        'approved',
        'Tylko publiczne mapy/raporty pokrycia (fixed/mobile/FWA; agregaty gminne/prowincjonalne/regionalne; offline; bez adresów/postcode/raw); atrybucja AGCOM+link; opcjonalny backlog kolejnej paczki.',
        'QUARTERLY', 7776000, 1, 15552000, 'MEDIUM'
    ),
    (
        'OSPAR_ODIMS',
        'OSPAR ODIMS/OAP marine data',
        'NETWORK_INFRA',
        'CC0 1.0 (ODIMS); OAP CC BY 4.0 per dataset',
        'OSPAR Commission — ODIMS/OAP (CC0 1.0 / CC BY 4.0)',
        false, 'FREE_NO_KEY', true,
        'https://odims.ospar.org/en/data_policy',
        'approved',
        'Tylko kontekst morski/środowiskowy po weryfikacji metadanych per dataset; brak potwierdzonej warstwy kabli telekom.; brak PII/raw.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'ICES_DATA',
        'ICES marine data',
        'NETWORK_INFRA',
        'CC BY 4.0 (public ICES data; restricted exceptions per dataset)',
        'ICES — International Council for the Exploration of the Sea',
        false, 'FREE_NO_KEY', true,
        'https://www.ices.dk/',
        'approved',
        'Tylko kontekst morski/środowiskowy per dataset po weryfikacji wyjątków restricted; brak warstwy kabli; brak PII/raw.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'UNEP_MAP',
        'UNEP/MAP Mediterranean marine data',
        'NETWORK_INFRA',
        'CC BY 4.0 (officially published data, Decision IG.25/10; third-party/restricted exceptions)',
        'UNEP/MAP — Mediterranean Action Plan',
        false, 'FREE_NO_KEY', true,
        'https://www.unep.org/unepmap/',
        'approved',
        'Tylko kontekst morski per dataset po weryfikacji wyjątków third-party/restricted; brak warstwy kabli; brak PII/raw.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'GLOBAL_ENERGY_MONITOR',
        'Global Energy Monitor',
        'NETWORK_INFRA',
        'CC BY 4.0 except TZ ID records (TransitionZero Solar Asset Mapper, Aug 2025) = CC BY-NC 4.0; non-commercial/research only',
        'Global Energy Monitor (CC BY 4.0; TZ records CC BY-NC 4.0)',
        false, 'FREE_APPROVAL', false,
        'https://globalenergymonitor.org/creative-commons-license/',
        'approved',
        'Wyłącznie niekomercyjne/badawcze użycie z atrybucją; rekordy z TZ ID oznaczyć CC BY-NC 4.0; pobrania przez formularz/akceptację warunków offline (bez scrapingu/danych w repo); tylko opcjonalny kontekst energetyczny, nie inwentarz per-facility.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'FCC_FSS',
        'FCC Fixed-Satellite Service Earth Stations',
        'NETWORK_INFRA',
        'Public Domain (U.S. Government; Socrata acbv-jbb4)',
        'FCC FSS Earth Stations (U.S. Government public domain)',
        false, 'FREE_NO_KEY', true,
        'https://opendata.fcc.gov/d/acbv-jbb4',
        'approved',
        'US-only/CONUS kontekst; bez pokrycia Europy; offline/cytowanie, bez scrapingu/danych w repo.',
        'MONTHLY', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'FCC_SUBMARINE_LANDING_LICENSES',
        'FCC submarine cable landing licenses',
        'NETWORK_INFRA',
        'Public Domain (U.S. Government; verify each filing)',
        'FCC Submarine Cable Landing Licenses (U.S. public records)',
        false, 'FREE_NO_KEY', true,
        'https://www.fcc.gov/research-reports/guides/submarine-cable-landing-licenses',
        'approved',
        'US-only rejestry/PDF/EDOCS/MYIBFS; ręczne cytowanie/offline po weryfikacji dokumentu; brak punktów europejskich; bez scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'GREENCALCULUS_PUE_WUE',
        'GreenCalculus data-centre PUE/WUE benchmarks',
        'NETWORK_INFRA',
        'CC BY 4.0',
        'GreenCalculus data-center PUE/water benchmarks (CC BY 4.0)',
        false, 'FREE_NO_KEY', true,
        'https://github.com/greencalculus/data-centre-pue-benchmarks',
        'approved',
        'Tylko zagregowany benchmark kontekstowy (PUE ~105 wierszy/9 wydawców, water ~165; nie inwentarz per-facility); offline; bez danych w repo teraz.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'EDF_DC_BENCHMARKS',
        'EDF data-centre energy performance benchmarks',
        'NETWORK_INFRA',
        'Licence Ouverte 2.0',
        'EDF Open Data — performance énergétique des centres de données (Licence Ouverte 2.0)',
        false, 'FREE_NO_KEY', true,
        'https://opendata.edf.fr/datasets/performance-energetique-des-centres-de-donnees-edf',
        'approved',
        'Tylko benchmark kontekstowy (2 obiekty Pacy/Noé; nie inwentarz per-facility); offline; bez danych w repo teraz.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'ENTSOE_TRANSPARENCY',
        'ENTSO-E Transparency Platform',
        'NETWORK_INFRA',
        'CC BY 4.0 only for items on ENTSO-E free re-use list (18.10.2023); other items require Primary Owner consent',
        'Source: ENTSO-E Transparency Platform',
        false, 'FREE_ACCOUNT', false,
        'https://transparencyplatform.zendesk.com/hc/en-us/articles/40921911218961-Legal-Terms-and-Conditions',
        'approved',
        'Zakres wyłącznie pozycje z listy free re-use (CC BY 4.0); reszta wykluczona do czasu pisemnej zgody Primary Owner; API token/rejestracja poza repo; opcjonalny przyszły grid context, nie per-facility; brak danych w repo teraz.',
        'YEARLY', 31536000, 1, 31536000, 'MEDIUM'
    ),
    (
        'MARINE_REGIONS',
        'Marine Regions (VLIZ)',
        'NETWORK_INFRA',
        'CC BY 4.0',
        'Marine Regions (VLIZ) — CC BY 4.0',
        false, 'FREE_NO_KEY', true,
        'https://www.marineregions.org/disclaimer.php',
        'approved',
        'Kontekst morski; nie rehostować plików źródłowych; zakaz użycia prawnego/nawigacyjnego; offline; bez danych w repo teraz.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'NATURAL_EARTH',
        'Natural Earth',
        'NETWORK_INFRA',
        'Public domain',
        'Natural Earth',
        false, 'FREE_NO_KEY', true,
        'https://www.naturalearthdata.com/about/terms-of-use/',
        'approved',
        'Kontekst bazowy/offline; bez danych w repo teraz.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    )
ON CONFLICT (key) DO NOTHING;

-- Restored research sources: pending+disabled without consent (10).
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'RPKI_RIPE',
        'RIPE NCC RPKI repository',
        'NETWORK_INFRA',
        'RIPE NCC Certification Repository / Publish-in-Parent T&C (effective 2025-11-13; validation/scientific research only, no redistribution)',
        'RIPE NCC RPKI',
        false, 'FREE_NO_KEY', true, NULL,
        'https://www.ripe.net/manage-ips-and-asns/resource-management/rpki/legal/ripe-ncc-certification-repository-terms-and-conditions/',
        'pending',
        'Tylko lokalna/offline walidacja badawcza po akceptacji T&C; Art. 3.1 walidacja/badania, 3.2 inne/komercyjne/marketing forbidden, 6.1 RIPE IP pisemnie; brak publicznego API/MVT/redystrybucji; rpki_status pozostaje UNKNOWN w core; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'NLR_ESIF_BENCHMARKS',
        'NREL/ESIF PUE benchmarks',
        'NETWORK_INFRA',
        'Public PUE timeseries (terms to verify)',
        'NREL/ESIF PUE public timeseries',
        false, 'FREE_NO_KEY', true, NULL,
        'https://www.nrel.gov/',
        'pending',
        'Tylko benchmark kontekstowy po weryfikacji warunków NREL/ESIF; DNS/źródło niepotwierdzone w tej rundzie; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'BGP_TOOLS',
        'bgp.tools',
        'NETWORK_INFRA',
        'Free API/bulk under ToS; no formal open license; no redistribution/resale',
        'bgp.tools (https://bgp.tools/kb/api)',
        false, 'FREE_NO_KEY', true, NULL,
        'https://bgp.tools/kb/api',
        'pending',
        'Po akceptacji ToS/identyfikującego User-Agent i credit tylko offline/agregaty badawcze; zakaz scrapingu HTML/cache/redystrybucji/resale; RouteViews pozostaje źródłem BGP core; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'ISOC_PULSE',
        'Internet Society Pulse',
        'NETWORK_INFRA',
        'Internet Society Pulse T&C (non-commercial, aggregated only, no resale/sublicense)',
        'Provided by Internet Society — Pulse',
        false, 'FREE_KEY', false, 'ISOC_PULSE_TOKEN',
        'https://pulse.internetsociety.org/terms',
        'pending',
        'Po rejestracji/tokenie i weryfikacji endpointów tylko zagregowane wskaźniki kraj/ASN; bez PII/raw/redystrybucji; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'BEACONDB',
        'BeaconDB',
        'NETWORK_INFRA',
        'To verify (crowdsourced cell observations; do not assume open license)',
        'BeaconDB (to verify)',
        false, 'FREE_NO_KEY', true, NULL,
        'https://beacondb.net/',
        'pending',
        'Tylko po weryfikacji T&C/licencji i jakości; crowdsourced/estymowane lokalizacje (nie regulator/5G); brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'CEF_TEN_T',
        'CEF Digital / TEN-T / 5G corridors',
        'NETWORK_INFRA',
        'Per-document EU reuse terms to verify; no verified open bulk fibre-route dataset',
        'European Commission — CEF Digital / TEN-T / 5G corridors',
        false, 'FREE_NO_KEY', true, NULL,
        'https://digital-strategy.ec.europa.eu/en/policies/cef-digital',
        'pending',
        'Tylko kontekst/cytowanie po weryfikacji per dokument; brak tabeli planowanych tras; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'EU_BROADBAND_COVERAGE',
        'EU Open Data Portal broadband coverage',
        'NETWORK_INFRA',
        'Per-dataset EU Open Data Portal terms to verify',
        'European Commission / EU Open Data Portal',
        false, 'FREE_NO_KEY', true, NULL,
        'https://data.europa.eu/en',
        'pending',
        'Weryfikacja licencji konkretnego zbioru w PR; ewentualny przyszły import tylko agregatów LAU/gmina; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'EU_DESI_DIGITAL_DECADE',
        'DESI / Digital Decade',
        'NETWORK_INFRA',
        'Per-document/Eurostat terms to verify',
        'European Commission — DESI / Digital Decade',
        false, 'FREE_NO_KEY', true, NULL,
        'https://digital-decade-desi.digital-strategy.ec.europa.eu/',
        'pending',
        'Tylko kontekst/cytowanie po weryfikacji licencji; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'EU_NATIONAL_COVERAGE',
        'National regulatory coverage portals',
        'NETWORK_INFRA',
        'Per-country portal terms to verify/outreach (DE BNetzA, ES, IE ComReg, NL, BE BIPT, PL UKE, Nordics)',
        'National regulatory/coverage portals (per country)',
        false, 'FREE_NO_KEY', true, NULL,
        'https://data.europa.eu/en',
        'pending',
        'Per-kraj weryfikacja licencji/outreach przed przyszłym pakietem; brak scrapingu/danych w repo; cztery paczki FR/UK/AT/PT bez zmian.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    ),
    (
        'TOPOLOGY_ZOO',
        'Internet Topology Zoo',
        'NETWORK_INFRA',
        'Per-dataset license to verify (historical topology archive)',
        'Internet Topology Zoo (to verify)',
        false, 'FREE_NO_KEY', true, NULL,
        'http://www.topology-zoo.org/',
        'pending',
        'Po weryfikacji licencji tylko porównanie historyczne/badawcze; nie bieżąca warstwa; brak importu/danych w repo w W7.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM'
    )
ON CONFLICT (key) DO NOTHING;

-- Restored research sources: pending+disabled with consent_required=true (17).
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence,
     consent_required)
VALUES
    (
        'TELEGEOGRAPHY',
        'TeleGeography Submarine Cable Map',
        'NETWORK_INFRA',
        'Commercial annual license; research access possible via outreach; no scraping',
        'TeleGeography Submarine Cable Map (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://www2.telegeography.com/license-geocoded-map-data',
        'pending',
        'Outreach/licencja badawcza → po umowie opcjonalny CLI network-route-import (JSON/GeoJSON/CSV); stare repo CC BY-NC-SA nie jest źródłem pierwotnym; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'INFRAPEDIA',
        'Infrapedia',
        'NETWORK_INFRA',
        'No data license (API code MIT only); partnership/licensed research access required',
        'Infrapedia (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://www.infrapedia.com/',
        'pending',
        'Outreach/partnerski research account/umowa → po zgodzie opcjonalny import licencjonowanego eksportu CLI; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'DATACENTER_MAP',
        'Data Center Map',
        'NETWORK_INFRA',
        'Commercial license/API; ToS prohibits scraping/cache/programmatic retrieval',
        'Data Center Map (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://www.datacentermap.com/legal/terms',
        'pending',
        'Outreach/licencja/eksport po umowie; brak scrapingu/cache/programmatic retrieval/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'SUBMARINE_NETWORKS',
        'Submarine Networks',
        'NETWORK_INFRA',
        'Editorial copyright/ToS; permission or licensed catalog required',
        'Submarine Networks (permission/license)',
        false, 'FREE_APPROVAL', false,
        'https://www.submarinenetworks.com/en/terms-of-use',
        'pending',
        'Prośba o zgodę/cytat metadanych lub licencjonowany katalog; tylko ręczne/offline po zgodzie; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'ITU_BBMAPS',
        'ITU Broadband Maps',
        'NETWORK_INFRA',
        'ITU/TIES terms; no confirmed open data license; paid/restricted full access',
        'ITU Broadband Maps / Interactive Transmission Maps / DataHub',
        false, 'FREE_APPROVAL', false,
        'https://bbmaps.itu.int/',
        'pending',
        'Konto TIES/wniosek/o umowa → po zgodzie ewentualny import GeoJSON/CSV przez CLI; OFDS otwartą alternatywą; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'IX_F_IXPDB',
        'IX-F / Euro-IX IXPDB',
        'NETWORK_INFRA',
        'IX-F/IXPDB AUP restrictive (operational/research with permission, no target advertising/bulk pass-on; per-IXP verification)',
        'IX-F / Euro-IX IXPDB (per IXP)',
        false, 'FREE_APPROVAL', false,
        'https://ixpdb.euro-ix.net/en/ix-f/acceptable-use-policy/',
        'pending',
        'Outreach/weryfikacja AUP per IXP + zgoda; odrzucić contact_email/contact_phone i raw; po zgodzie opcjonalny CLI katalogowy; PCH+PeeringDB pokrywają rdzeń; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'BAXTEL',
        'Baxtel',
        'NETWORK_INFRA',
        'Commercial API/contract; no open license',
        'Baxtel (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://baxtel.com/',
        'pending',
        'Outreach/umowa → po licencji offline import eksportu z bezpiecznymi polami; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'CLOUDSCENE',
        'Cloudscene',
        'NETWORK_INFRA',
        'Commercial subscription/contract; no open license',
        'Cloudscene (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://cloudscene.com/',
        'pending',
        'Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'DATACENTERS_COM',
        'Datacenters.com',
        'NETWORK_INFRA',
        'Commercial/contract; no open license',
        'Datacenters.com (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://www.datacenters.com/',
        'pending',
        'Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'FIBERLOCATOR',
        'FiberLocator',
        'NETWORK_INFRA',
        'Commercial subscription/contract; no open license',
        'FiberLocator (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://www.fiberlocator.com/',
        'pending',
        'Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'LIGHTSOURCE',
        'LightSource',
        'NETWORK_INFRA',
        'Commercial/contract; no open license',
        'LightSource (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://www.lightsource.com/',
        'pending',
        'Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'VETRO_FIBERMAP',
        'VETRO FiberMap',
        'NETWORK_INFRA',
        'Commercial/contract; no open license',
        'VETRO FiberMap (licensed access)',
        false, 'FREE_APPROVAL', false,
        'https://www.vetrofibermap.com/',
        'pending',
        'Outreach/umowa → po licencji offline import eksportu; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'CAIDA_AS_RANK',
        'CAIDA ASRank',
        'NETWORK_INFRA',
        'CAIDA Acceptable Use Agreement (non-profit research/education; no distribution/transfer outside institution; cite/report/expunge)',
        'CAIDA ASRank (University of California San Diego)',
        false, 'FREE_APPROVAL', false,
        'https://www.caida.org/about/legal/aua/',
        'pending',
        'Rejestracja/akceptacja AUA + consent_reference/date; po zgodzie tylko wewnętrzne wyniki badawcze, bez redystrybucji/API publicznego/raw; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'CAIDA_ITDK',
        'CAIDA ITDK',
        'NETWORK_INFRA',
        'CAIDA AUA; newer ITDK restricted/access request',
        'CAIDA ITDK (University of California San Diego)',
        false, 'FREE_APPROVAL', false,
        'https://catalog.caida.org/dataset/ark_itdk',
        'pending',
        'Wniosek o dostęp + AUA/consent_reference/date; tylko wewnętrzne badanie/historyczne, bez redystrybucji/raw; brak danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'CLOUD_CDN_POPS',
        'Cloud/CDN PoPs',
        'NETWORK_INFRA',
        'Provider ToS; no open redistribution license; written permission/outreach required',
        'Cloud/CDN providers (AWS/Azure/GCP/Cloudflare — per permission)',
        false, 'FREE_APPROVAL', false,
        'https://www.cloudflare.com/',
        'pending',
        'Zgoda/outreach do providerów; po zgodzie tylko ręczne allowlistowane pola/eksport; obecność chmury pośrednio przez PeeringDB/OSM; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'ITU_SNS',
        'ITU Space Network Systems',
        'NETWORK_INFRA',
        'ITU Space Network Systems/TIES terms; paid/restricted/agreement',
        'ITU Space Network Systems (ITU)',
        false, 'FREE_APPROVAL', false,
        'https://www.itu.int/',
        'pending',
        'Wniosek/umowa ITU → po zgodzie opcjonalny kontekst gateway z przeglądem wrażliwości/approximate; brak scrapingu/danych w repo.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    ),
    (
        'FACILITY_ENERGY_PUBLIC',
        'Public facility energy disclosures',
        'NETWORK_INFRA',
        'Per-disclosure license/consent; no single open per-facility source',
        'Per operator/public disclosure (verified)',
        false, 'FREE_APPROVAL', false,
        'https://energy.ec.europa.eu/topics/energy-efficiency/energy-efficiency-targets-directive-and-rules/energy-efficiency-directive/energy-performance-data-centres_en',
        'pending',
        'Tylko jawne ujawnienia per obiekt po licencji/consent i z provenance/source_url; brak szacowania/scrapingu/danych w repo; EU_EED_DC_REPORTING tylko agregaty UE/państwa.',
        'UNKNOWN', 2592000, 1, 31536000, 'MEDIUM', true
    )
ON CONFLICT (key) DO NOTHING;

-- Update existing OSM and EMODNET_HA metadata/privacy review without changing
-- their category, license_status, or enabled state.
UPDATE source_catalog
SET privacy_review = CASE
        WHEN privacy_review IS NULL OR btrim(privacy_review) = '' THEN
            'Selektywne tagi OSM (bez contact:*/phone/email/website/osób/raw); tylko obiekty i geometrie tras/landingów.'
        ELSE privacy_review || ' Selektywne tagi OSM (bez contact:*/phone/email/website/osób/raw); tylko obiekty i geometrie tras/landingów.'
    END,
    refresh_interval_secs = 3600,
    daily_budget = 50
WHERE key = 'OSM';

UPDATE source_catalog
SET privacy_review = CASE
        WHEN privacy_review IS NULL OR btrim(privacy_review) = '' THEN
            'Wybiórcze pola WFS warstw kablowych; brak kontaktów/osób/raw.'
        ELSE privacy_review || ' Wybiórcze pola WFS warstw kablowych; brak kontaktów/osób/raw.'
    END,
    refresh_interval_secs = 3600,
    daily_budget = 50
WHERE key = 'EMODNET_HA';

-- ---------------------------------------------------------------------------
-- Worker catalog seeds for the enabled Wave 7 workers only.
-- ---------------------------------------------------------------------------

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'osm-network-routes', 'OSM', 'NETWORK_INFRA', 'NETWORK_ROUTES',
        'FETCH_SYNC', 'HTTP_POST', 'service', 'interval',
        'https://overpass-api.de/api/interpreter', '604800s', 70, true,
        true, false, NULL, 3650
    ),
    (
        'emodnet-ha-cables', 'EMODNET_HA', 'NETWORK_INFRA', 'SUBMARINE_CABLES',
        'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://ows.emodnet-humanactivities.eu/wfs', '604800s', 71, true,
        true, false, NULL, 3650
    ),
    (
        'cloudflare-radar', 'CLOUDFLARE_RADAR', 'NETWORK_INFRA', 'ANALYTICS',
        'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://api.cloudflare.com/client/v4/radar', '86400s', 72, true,
        true, true, 'CLOUDFLARE_RADAR', 730
    ),
    (
        'network-history-snapshot', NULL, 'NETWORK_INFRA', 'ANALYTICS',
        'FETCH_SYNC', 'DATABASE', 'service', 'interval',
        NULL, '86400s', 73, true,
        false, false, NULL, 3650
    ),
    (
        'worldbank-bandwidth', 'WORLD_BANK_BANDWIDTH', 'NETWORK_INFRA', 'ANALYTICS',
        'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://api.worldbank.org/v2', '604800s', 75, true,
        true, false, NULL, 3650
    )
ON CONFLICT (worker) DO NOTHING;

-- ---------------------------------------------------------------------------
-- source_freshness seeds (existing rows preserved with ON CONFLICT DO NOTHING).
-- ---------------------------------------------------------------------------

INSERT INTO source_freshness (source_key, data_freshness)
VALUES
    ('WIKIDATA', 'WEEKLY'),
    ('OPEN_FIBRE_DATA', 'UNKNOWN'),
    ('WORLD_BANK_BANDWIDTH', 'YEARLY'),
    ('MLAB_NDT', 'WEEKLY'),
    ('OOKLA_OPEN', 'QUARTERLY'),
    ('HELCOM_CABLES', 'YEARLY'),
    ('PCH_IXP_DIRECTORY', 'WEEKLY'),
    ('OONI', 'MONTHLY'),
    ('RTR_BROADBAND_ATLAS', 'QUARTERLY'),
    ('ANACOM_COVERAGE', 'QUARTERLY'),
    ('WRI_POWER_PLANTS', 'YEARLY'),
    ('CLOUDFLARE_RADAR', 'DAILY'),
    ('ROUTEVIEWS', 'WEEKLY'),
    ('RIPE_RIS', 'WEEKLY'),
    ('RIPESTAT', 'DAILY'),
    ('IODA', 'UNKNOWN'),
    ('IXP_TRAFFIC_OPTIONAL', 'UNKNOWN'),
    ('ARCEP_COVERAGE', 'QUARTERLY'),
    ('OFCOM_CONNECTED_NATIONS', 'QUARTERLY'),
    ('WRI_AQUEDUCT', 'YEARLY'),
    ('GLOBAL_SOLAR_ATLAS', 'YEARLY'),
    ('GLOBAL_WIND_ATLAS', 'YEARLY'),
    ('EU_EED_DC_REPORTING', 'YEARLY'),
    ('IT_AGCOM_COVERAGE', 'QUARTERLY'),
    ('OSPAR_ODIMS', 'UNKNOWN'),
    ('ICES_DATA', 'UNKNOWN'),
    ('UNEP_MAP', 'UNKNOWN'),
    ('GLOBAL_ENERGY_MONITOR', 'YEARLY'),
    ('FCC_FSS', 'MONTHLY'),
    ('FCC_SUBMARINE_LANDING_LICENSES', 'UNKNOWN'),
    ('GREENCALCULUS_PUE_WUE', 'YEARLY'),
    ('EDF_DC_BENCHMARKS', 'YEARLY'),
    ('ENTSOE_TRANSPARENCY', 'YEARLY'),
    ('MARINE_REGIONS', 'UNKNOWN'),
    ('NATURAL_EARTH', 'UNKNOWN'),
    ('RPKI_RIPE', 'UNKNOWN'),
    ('NLR_ESIF_BENCHMARKS', 'UNKNOWN'),
    ('BGP_TOOLS', 'UNKNOWN'),
    ('ISOC_PULSE', 'UNKNOWN'),
    ('BEACONDB', 'UNKNOWN'),
    ('CEF_TEN_T', 'UNKNOWN'),
    ('EU_BROADBAND_COVERAGE', 'UNKNOWN'),
    ('EU_DESI_DIGITAL_DECADE', 'UNKNOWN'),
    ('EU_NATIONAL_COVERAGE', 'UNKNOWN'),
    ('TOPOLOGY_ZOO', 'UNKNOWN'),
    ('TELEGEOGRAPHY', 'UNKNOWN'),
    ('INFRAPEDIA', 'UNKNOWN'),
    ('DATACENTER_MAP', 'UNKNOWN'),
    ('SUBMARINE_NETWORKS', 'UNKNOWN'),
    ('ITU_BBMAPS', 'UNKNOWN'),
    ('IX_F_IXPDB', 'UNKNOWN'),
    ('BAXTEL', 'UNKNOWN'),
    ('CLOUDSCENE', 'UNKNOWN'),
    ('DATACENTERS_COM', 'UNKNOWN'),
    ('FIBERLOCATOR', 'UNKNOWN'),
    ('LIGHTSOURCE', 'UNKNOWN'),
    ('VETRO_FIBERMAP', 'UNKNOWN'),
    ('CAIDA_AS_RANK', 'UNKNOWN'),
    ('CAIDA_ITDK', 'UNKNOWN'),
    ('CLOUD_CDN_POPS', 'UNKNOWN'),
    ('ITU_SNS', 'UNKNOWN'),
    ('FACILITY_ENERGY_PUBLIC', 'UNKNOWN')
ON CONFLICT (source_key) DO NOTHING;

-- ---------------------------------------------------------------------------
-- Grants: all new tables are owner/CLI-written read-only reference/audit
-- tables with rf_api + rf_backup SELECT only, except the API-owned
-- network_watchlist and network_curation_rules tables (rf_api DML).
-- Sequences are restricted like Wave 6 (rf_backup USAGE/SELECT only), except
-- network_watchlist_id_seq and network_curation_rules_id_seq also grant
-- USAGE to rf_api for API inserts.
-- ---------------------------------------------------------------------------

REVOKE ALL ON TABLE
    network_landing_points,
    network_routes,
    network_route_segments,
    network_route_landings,
    network_country_bandwidth,
    network_performance_samples,
    network_asns,
    network_prefixes,
    network_peering_edges,
    network_routing_observations,
    network_outage_events,
    network_network_metrics,
    network_ixp_traffic_samples,
    network_coverage_units,
    network_coverage_stats,
    network_facility_energy,
    network_facility_context,
    network_entity_snapshots,
    network_change_events,
    network_trend_points,
    network_watchlist,
    network_curation_rules
FROM PUBLIC;

DO $$
DECLARE
    role_name text;
    readonly_tables text[] := ARRAY[
        'network_landing_points', 'network_routes', 'network_route_segments',
        'network_route_landings', 'network_country_bandwidth',
        'network_performance_samples', 'network_asns', 'network_prefixes',
        'network_peering_edges', 'network_routing_observations',
        'network_outage_events', 'network_network_metrics',
        'network_ixp_traffic_samples', 'network_coverage_units',
        'network_coverage_stats', 'network_facility_energy',
        'network_facility_context', 'network_entity_snapshots',
        'network_change_events', 'network_trend_points'
    ];
    api_writable_tables text[] := ARRAY[
        'network_watchlist', 'network_curation_rules'
    ];
    all_tables text[] := readonly_tables || api_writable_tables;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON TABLE
            network_landing_points, network_routes, network_route_segments,
            network_route_landings, network_country_bandwidth,
            network_performance_samples, network_asns, network_prefixes,
            network_peering_edges, network_routing_observations,
            network_outage_events, network_network_metrics,
            network_ixp_traffic_samples, network_coverage_units,
            network_coverage_stats, network_facility_energy,
            network_facility_context, network_entity_snapshots,
            network_change_events, network_trend_points,
            network_watchlist, network_curation_rules
        FROM rf_api;
        GRANT SELECT ON TABLE
            network_landing_points, network_routes, network_route_segments,
            network_route_landings, network_country_bandwidth,
            network_performance_samples, network_asns, network_prefixes,
            network_peering_edges, network_routing_observations,
            network_outage_events, network_network_metrics,
            network_ixp_traffic_samples, network_coverage_units,
            network_coverage_stats, network_facility_energy,
            network_facility_context, network_entity_snapshots,
            network_change_events, network_trend_points,
            network_watchlist, network_curation_rules
        TO rf_api;
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            network_watchlist, network_curation_rules TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON TABLE
            network_landing_points, network_routes, network_route_segments,
            network_route_landings, network_country_bandwidth,
            network_performance_samples, network_asns, network_prefixes,
            network_peering_edges, network_routing_observations,
            network_outage_events, network_network_metrics,
            network_ixp_traffic_samples, network_coverage_units,
            network_coverage_stats, network_facility_energy,
            network_facility_context, network_entity_snapshots,
            network_change_events, network_trend_points,
            network_watchlist, network_curation_rules
        FROM rf_backup;
        GRANT SELECT ON TABLE
            network_landing_points, network_routes, network_route_segments,
            network_route_landings, network_country_bandwidth,
            network_performance_samples, network_asns, network_prefixes,
            network_peering_edges, network_routing_observations,
            network_outage_events, network_network_metrics,
            network_ixp_traffic_samples, network_coverage_units,
            network_coverage_stats, network_facility_energy,
            network_facility_context, network_entity_snapshots,
            network_change_events, network_trend_points,
            network_watchlist, network_curation_rules
        TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON TABLE network_landing_points, network_routes, '
                'network_route_segments, network_route_landings, '
                'network_country_bandwidth, network_performance_samples, '
                'network_asns, network_prefixes, network_peering_edges, '
                'network_routing_observations, network_outage_events, '
                'network_network_metrics, network_ixp_traffic_samples, '
                'network_coverage_units, network_coverage_stats, '
                'network_facility_energy, network_facility_context, '
                'network_entity_snapshots, network_change_events, '
                'network_trend_points, network_watchlist, '
                'network_curation_rules FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;

REVOKE ALL ON SEQUENCE
    network_landing_points_id_seq,
    network_routes_id_seq,
    network_route_segments_id_seq,
    network_country_bandwidth_id_seq,
    network_performance_samples_id_seq,
    network_asns_id_seq,
    network_prefixes_id_seq,
    network_peering_edges_id_seq,
    network_routing_observations_id_seq,
    network_outage_events_id_seq,
    network_network_metrics_id_seq,
    network_ixp_traffic_samples_id_seq,
    network_coverage_units_id_seq,
    network_coverage_stats_id_seq,
    network_facility_energy_id_seq,
    network_facility_context_id_seq,
    network_entity_snapshots_id_seq,
    network_change_events_id_seq,
    network_trend_points_id_seq,
    network_watchlist_id_seq,
    network_curation_rules_id_seq
FROM PUBLIC;

DO $$
DECLARE
    role_name text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        REVOKE ALL ON SEQUENCE
            network_landing_points_id_seq,
            network_routes_id_seq,
            network_route_segments_id_seq,
            network_country_bandwidth_id_seq,
            network_performance_samples_id_seq,
            network_asns_id_seq,
            network_prefixes_id_seq,
            network_peering_edges_id_seq,
            network_routing_observations_id_seq,
            network_outage_events_id_seq,
            network_network_metrics_id_seq,
            network_ixp_traffic_samples_id_seq,
            network_coverage_units_id_seq,
            network_coverage_stats_id_seq,
            network_facility_energy_id_seq,
            network_facility_context_id_seq,
            network_entity_snapshots_id_seq,
            network_change_events_id_seq,
            network_trend_points_id_seq,
            network_watchlist_id_seq,
            network_curation_rules_id_seq
        FROM rf_api;
        GRANT USAGE ON SEQUENCE
            network_watchlist_id_seq,
            network_curation_rules_id_seq
        TO rf_api;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_backup') THEN
        REVOKE ALL ON SEQUENCE
            network_landing_points_id_seq,
            network_routes_id_seq,
            network_route_segments_id_seq,
            network_country_bandwidth_id_seq,
            network_performance_samples_id_seq,
            network_asns_id_seq,
            network_prefixes_id_seq,
            network_peering_edges_id_seq,
            network_routing_observations_id_seq,
            network_outage_events_id_seq,
            network_network_metrics_id_seq,
            network_ixp_traffic_samples_id_seq,
            network_coverage_units_id_seq,
            network_coverage_stats_id_seq,
            network_facility_energy_id_seq,
            network_facility_context_id_seq,
            network_entity_snapshots_id_seq,
            network_change_events_id_seq,
            network_trend_points_id_seq,
            network_watchlist_id_seq,
            network_curation_rules_id_seq
        FROM rf_backup;
        GRANT USAGE, SELECT ON SEQUENCE
            network_landing_points_id_seq,
            network_routes_id_seq,
            network_route_segments_id_seq,
            network_country_bandwidth_id_seq,
            network_performance_samples_id_seq,
            network_asns_id_seq,
            network_prefixes_id_seq,
            network_peering_edges_id_seq,
            network_routing_observations_id_seq,
            network_outage_events_id_seq,
            network_network_metrics_id_seq,
            network_ixp_traffic_samples_id_seq,
            network_coverage_units_id_seq,
            network_coverage_stats_id_seq,
            network_facility_energy_id_seq,
            network_facility_context_id_seq,
            network_entity_snapshots_id_seq,
            network_change_events_id_seq,
            network_trend_points_id_seq,
            network_watchlist_id_seq,
            network_curation_rules_id_seq
        TO rf_backup;
    END IF;

    FOREACH role_name IN ARRAY ARRAY[
        'rf_ingestor', 'rf_live', 'rf_watchdog', 'rf_maint', 'rf_bts_matcher'
    ] LOOP
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = role_name) THEN
            EXECUTE format(
                'REVOKE ALL ON SEQUENCE network_landing_points_id_seq, '
                'network_routes_id_seq, network_route_segments_id_seq, '
                'network_country_bandwidth_id_seq, '
                'network_performance_samples_id_seq, network_asns_id_seq, '
                'network_prefixes_id_seq, network_peering_edges_id_seq, '
                'network_routing_observations_id_seq, '
                'network_outage_events_id_seq, network_network_metrics_id_seq, '
                'network_ixp_traffic_samples_id_seq, '
                'network_coverage_units_id_seq, network_coverage_stats_id_seq, '
                'network_facility_energy_id_seq, network_facility_context_id_seq, '
                'network_entity_snapshots_id_seq, network_change_events_id_seq, '
                'network_trend_points_id_seq, network_watchlist_id_seq, '
                'network_curation_rules_id_seq FROM %I',
                role_name
            );
        END IF;
    END LOOP;
END
$$;
