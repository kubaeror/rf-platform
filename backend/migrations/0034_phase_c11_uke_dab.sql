-- Phase C11a: UKE DAB+ broadcast permits.
--
-- `broadcast_*` is a broadcast-specific domain, separate from the UKE
-- regulatory `stations` and `network_sites` tables. The worker writes only
-- these tables; it never inserts, updates, deletes, or merges a DAB permit into
-- `stations`, `station_channels`, `station_sources`, `station_history`, or
-- `network_sites`.
--
-- Source identity:
--   `broadcast_sites.external_id` is the UKE `identyfikator` (stable across
--   decisions for one physical station).
--   `broadcast_networks.network_key` is a synthetic `dab:*` key; the source
--   label alone is not a primary key.
--   `broadcast_multiplexes.mux_key` is `dab:{network_slug}:{block}`. A MUXR3
--   block layer is not an ensemble: one block can span several regions.
--
-- Official DAB ensemble/service identifiers (EId, SId, ONID/NID/TSID/LCN) are
-- nullable and are never inferred from UKE labels, frequencies, or blocks. The
-- UKE permit files contain transmitter parameters only.
--
-- DAB is the only standard in this migration. The DVB work in C11b adds rows
-- to the same shape and relaxes the DAB-only checks in its own migration.
--
-- This migration adds one source and one worker. It also widens the
-- `worker_catalog.category` allowlist with `BROADCAST`. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 34 in the same change.

CREATE TABLE broadcast_networks (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL,
    network_key text NOT NULL,
    label text NOT NULL,
    standard text NOT NULL DEFAULT 'DAB',
    operator text,
    scope text NOT NULL,
    is_experimental boolean NOT NULL DEFAULT false,
    first_seen timestamptz NOT NULL DEFAULT now(),
    last_seen timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT broadcast_networks_source_network_key_uq
        UNIQUE (source_key, network_key),
    CONSTRAINT broadcast_networks_source_key_fkey
        FOREIGN KEY (source_key) REFERENCES source_catalog (key),
    CONSTRAINT broadcast_networks_network_key_chk CHECK (network_key <> ''),
    CONSTRAINT broadcast_networks_label_chk CHECK (label <> ''),
    CONSTRAINT broadcast_networks_standard_chk CHECK (standard = 'DAB'),
    CONSTRAINT broadcast_networks_scope_chk CHECK (
        scope IN ('national', 'regional', 'local', 'experimental', 'cross_border')
    ),
    CONSTRAINT broadcast_networks_seen_window_chk CHECK (last_seen >= first_seen)
);

CREATE INDEX broadcast_networks_source_scope_idx
    ON broadcast_networks (source_key, scope);

CREATE TABLE broadcast_multiplexes (
    id bigserial PRIMARY KEY,
    network_id bigint NOT NULL,
    source_key text NOT NULL,
    mux_key text NOT NULL,
    block_or_channel text NOT NULL,
    frequency_hz bigint NOT NULL,
    bandwidth_hz integer NOT NULL DEFAULT 1536000,
    region_label text,
    official_ensemble_id integer,
    official_network_id integer,
    official_transport_stream_id integer,
    valid_from date,
    valid_to date,
    status text NOT NULL,
    first_seen timestamptz NOT NULL DEFAULT now(),
    last_seen timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT broadcast_multiplexes_source_mux_key_uq
        UNIQUE (source_key, mux_key),
    CONSTRAINT broadcast_multiplexes_network_id_fkey
        FOREIGN KEY (network_id) REFERENCES broadcast_networks (id) ON DELETE CASCADE,
    CONSTRAINT broadcast_multiplexes_source_key_fkey
        FOREIGN KEY (source_key) REFERENCES source_catalog (key),
    CONSTRAINT broadcast_multiplexes_mux_key_chk CHECK (mux_key <> ''),
    CONSTRAINT broadcast_multiplexes_block_chk CHECK (block_or_channel <> ''),
    CONSTRAINT broadcast_multiplexes_frequency_chk CHECK (frequency_hz > 0),
    CONSTRAINT broadcast_multiplexes_bandwidth_chk CHECK (bandwidth_hz > 0),
    CONSTRAINT broadcast_multiplexes_official_ids_chk CHECK (
        (official_ensemble_id IS NULL OR official_ensemble_id >= 0)
        AND (official_network_id IS NULL OR official_network_id >= 0)
        AND (official_transport_stream_id IS NULL
             OR official_transport_stream_id >= 0)
    ),
    CONSTRAINT broadcast_multiplexes_valid_window_chk CHECK (
        valid_from IS NULL OR valid_to IS NULL OR valid_from <= valid_to
    ),
    CONSTRAINT broadcast_multiplexes_status_chk CHECK (
        status IN ('active', 'pending', 'expired', 'revoked', 'experimental')
    ),
    CONSTRAINT broadcast_multiplexes_seen_window_chk CHECK (last_seen >= first_seen)
);

CREATE INDEX broadcast_multiplexes_network_idx
    ON broadcast_multiplexes (network_id);
CREATE INDEX broadcast_multiplexes_source_status_idx
    ON broadcast_multiplexes (source_key, status);

CREATE TABLE broadcast_sites (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL,
    external_id text NOT NULL,
    name text NOT NULL,
    location geography(Point, 4326),
    voivodeship text,
    city text,
    address text,
    site_type text,
    height_amsl_m numeric,
    first_seen timestamptz NOT NULL DEFAULT now(),
    last_seen timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT broadcast_sites_source_external_id_uq
        UNIQUE (source_key, external_id),
    CONSTRAINT broadcast_sites_source_key_fkey
        FOREIGN KEY (source_key) REFERENCES source_catalog (key),
    CONSTRAINT broadcast_sites_external_id_chk CHECK (external_id <> ''),
    CONSTRAINT broadcast_sites_name_chk CHECK (name <> ''),
    CONSTRAINT broadcast_sites_site_type_chk CHECK (
        site_type IS NULL OR site_type IN ('SLR', 'RTCN', 'RTON', 'TSR', 'other')
    ),
    CONSTRAINT broadcast_sites_height_chk CHECK (
        height_amsl_m IS NULL OR height_amsl_m >= -1000
    ),
    CONSTRAINT broadcast_sites_lat_chk CHECK (
        location IS NULL OR ST_Y(location::geometry) BETWEEN -90 AND 90
    ),
    CONSTRAINT broadcast_sites_lon_chk CHECK (
        location IS NULL OR ST_X(location::geometry) BETWEEN -180 AND 180
    ),
    CONSTRAINT broadcast_sites_seen_window_chk CHECK (last_seen >= first_seen)
);

CREATE INDEX broadcast_sites_location_gist
    ON broadcast_sites USING gist (location);
CREATE INDEX broadcast_sites_source_voivodeship_idx
    ON broadcast_sites (source_key, voivodeship);

CREATE TABLE broadcast_transmitters (
    id bigserial PRIMARY KEY,
    multiplex_id bigint NOT NULL,
    site_id bigint NOT NULL,
    source_key text NOT NULL,
    decision_number text NOT NULL,
    decision_date date,
    permit_status text NOT NULL,
    is_experimental boolean NOT NULL DEFAULT false,
    is_current boolean NOT NULL DEFAULT false,
    erp_watts numeric,
    erp_dbw numeric,
    antenna_height_agl_m numeric,
    site_height_amsl_m numeric,
    polarization text,
    antenna_type text,
    antenna_configuration text,
    radiation_pattern jsonb,
    system text NOT NULL,
    valid_from date,
    valid_to date,
    row_hash char(64) NOT NULL,
    first_seen timestamptz NOT NULL DEFAULT now(),
    last_seen timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT broadcast_transmitters_source_row_hash_uq
        UNIQUE (source_key, row_hash),
    CONSTRAINT broadcast_transmitters_multiplex_id_fkey
        FOREIGN KEY (multiplex_id) REFERENCES broadcast_multiplexes (id)
        ON DELETE CASCADE,
    CONSTRAINT broadcast_transmitters_site_id_fkey
        FOREIGN KEY (site_id) REFERENCES broadcast_sites (id) ON DELETE CASCADE,
    CONSTRAINT broadcast_transmitters_source_key_fkey
        FOREIGN KEY (source_key) REFERENCES source_catalog (key),
    CONSTRAINT broadcast_transmitters_decision_chk CHECK (decision_number <> ''),
    CONSTRAINT broadcast_transmitters_permit_status_chk CHECK (permit_status <> ''),
    CONSTRAINT broadcast_transmitters_erp_chk CHECK (
        erp_watts IS NULL OR erp_watts >= 0
    ),
    CONSTRAINT broadcast_transmitters_antenna_height_chk CHECK (
        antenna_height_agl_m IS NULL OR antenna_height_agl_m >= 0
    ),
    CONSTRAINT broadcast_transmitters_site_height_chk CHECK (
        site_height_amsl_m IS NULL OR site_height_amsl_m >= -1000
    ),
    CONSTRAINT broadcast_transmitters_polarization_chk CHECK (
        polarization IS NULL OR polarization IN ('H', 'V')
    ),
    -- The source carries 36 values at 10-degree steps, or ND when the antenna
    -- is omnidirectional. A directional row without exactly 36 values is a
    -- schema drift and must fail before it reaches a map.
    CONSTRAINT broadcast_transmitters_pattern_chk CHECK (
        radiation_pattern IS NULL
        OR (
            jsonb_typeof(radiation_pattern) = 'array'
            AND jsonb_array_length(radiation_pattern) = 36
        )
    ),
    CONSTRAINT broadcast_transmitters_system_chk CHECK (system = 'T-DAB'),
    CONSTRAINT broadcast_transmitters_valid_window_chk CHECK (
        valid_from IS NULL OR valid_to IS NULL OR valid_from <= valid_to
    ),
    CONSTRAINT broadcast_transmitters_seen_window_chk CHECK (last_seen >= first_seen)
);

CREATE INDEX broadcast_transmitters_site_multiplex_idx
    ON broadcast_transmitters (site_id, multiplex_id);
CREATE INDEX broadcast_transmitters_multiplex_current_idx
    ON broadcast_transmitters (multiplex_id, is_current);

CREATE TABLE broadcast_transmitter_history (
    id bigserial PRIMARY KEY,
    transmitter_id bigint NOT NULL,
    observed_at timestamptz NOT NULL,
    decision_number text,
    decision_date date,
    valid_from date,
    valid_to date,
    permit_status text,
    erp_watts numeric,
    antenna_height_agl_m numeric,
    polarization text,
    radiation_pattern jsonb,
    row_hash char(64) NOT NULL,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    CONSTRAINT broadcast_transmitter_history_transmitter_row_hash_uq
        UNIQUE (transmitter_id, row_hash),
    CONSTRAINT broadcast_transmitter_history_transmitter_id_fkey
        FOREIGN KEY (transmitter_id) REFERENCES broadcast_transmitters (id)
        ON DELETE CASCADE,
    CONSTRAINT broadcast_transmitter_history_erp_chk CHECK (
        erp_watts IS NULL OR erp_watts >= 0
    ),
    CONSTRAINT broadcast_transmitter_history_antenna_height_chk CHECK (
        antenna_height_agl_m IS NULL OR antenna_height_agl_m >= 0
    ),
    CONSTRAINT broadcast_transmitter_history_polarization_chk CHECK (
        polarization IS NULL OR polarization IN ('H', 'V')
    ),
    CONSTRAINT broadcast_transmitter_history_pattern_chk CHECK (
        radiation_pattern IS NULL
        OR (
            jsonb_typeof(radiation_pattern) = 'array'
            AND jsonb_array_length(radiation_pattern) = 36
        )
    ),
    CONSTRAINT broadcast_transmitter_history_valid_window_chk CHECK (
        valid_from IS NULL OR valid_to IS NULL OR valid_from <= valid_to
    )
);

CREATE INDEX broadcast_transmitter_history_transmitter_observed_idx
    ON broadcast_transmitter_history (transmitter_id, observed_at DESC);

-- `BROADCAST` is the source-domain category for the new worker. The source row
-- itself stays `EXTERNAL_STATIC`; `data_category` already allows `BROADCAST`.
ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_category_chk CHECK (
    category IN (
        'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
        'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED',
        'BROADCAST'
    )
);

-- Source and worker catalog seeds. UKE DAB+ data are CC BY 4.0, key-free, and
-- approved. The resource list is polled daily (`refresh_interval_secs=86400`),
-- which is also the fetch-budget retry interval after failures. The worker
-- loop itself stays monthly (`2592000s`) because the ZIP only changes monthly.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'UKE_DAB',
        'UKE DAB+ permits',
        'EXTERNAL_STATIC',
        'CC BY 4.0',
        'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.',
        true, 'FREE_NO_KEY', true,
        'https://dane.gov.pl/pl/dataset/723',
        'approved',
        'No personal data; public radio permit records.',
        'MONTHLY', 86400, 4, 5184000, 'HIGH'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    (
        'uke-dab-worker', 'UKE_DAB', 'BROADCAST', 'BROADCAST', 'FETCH_SYNC',
        'HTTP_ZIP', 'service', 'interval',
        'https://api.dane.gov.pl/1.4/datasets/723/resources?per_page=100',
        '2592000s', 50, true, true, false, 3650
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('UKE_DAB', 'MONTHLY')
ON CONFLICT (source_key) DO NOTHING;
