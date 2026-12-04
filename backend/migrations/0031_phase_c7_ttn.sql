-- Phase C7: Packet Broker Mapper LoRaWAN gateways.
--
-- Public gateway metadata from the Packet Broker Mapper API. This table is
-- deliberately separate from the UKE `stations` and `network_sites` tables:
-- a gateway is network infrastructure published by its operator, not a
-- licensed UKE station or a Polish network site.
--
-- The upstream row carries `administrativeContact` and `technicalContact`.
-- The worker removes both before storing `raw`; no owner identity is ever
-- persisted or exposed. `raw` is internal and must never be selected by public
-- API or MVT queries.
--
-- `source_updated_at` is the upstream `updatedAt` timestamp: the source's own
-- "updated" label, never a last-seen time. `first_seen_at` is set once by the
-- worker and preserved on conflict; `last_synced_at` records the completed
-- sync. `hidden_at`, `retired_at`, and `missing_count` implement the
-- two-strike disappearance lifecycle only after a complete sync.
--
-- Packet Broker Mapper has no explicit data-reuse licence; its OpenAPI metadata
-- is Apache-2.0 only. The source stays disabled/pending until written
-- permission is recorded. This migration adds one source and one worker. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 31 in the same change.

CREATE TABLE lorawan_gateways (
    id bigserial PRIMARY KEY,
    -- `pb:{netID}:{tenantID}:{id}`: the stable row key across renames.
    external_id text NOT NULL,
    net_id char(6) NOT NULL,
    tenant_id text NOT NULL,
    gateway_id text NOT NULL,
    eui char(16),
    cluster_id text,
    latitude double precision NOT NULL,
    longitude double precision NOT NULL,
    geom geography(Point, 4326) NOT NULL,
    altitude_m double precision,
    altitude_known boolean GENERATED ALWAYS AS (
        altitude_m IS NOT NULL AND altitude_m <> 0
    ) STORED,
    accuracy_m double precision,
    online boolean,
    antenna_placement text,
    antenna_count smallint,
    fine_timestamps boolean,
    frequency_plan text,
    frequency_plan_source text NOT NULL DEFAULT 'unknown',
    source_updated_at timestamptz NOT NULL,
    first_seen_at timestamptz NOT NULL,
    last_synced_at timestamptz NOT NULL,
    hidden_at timestamptz,
    retired_at timestamptz,
    missing_count integer NOT NULL DEFAULT 0,
    raw jsonb NOT NULL,
    raw_hash text NOT NULL,
    attribution text NOT NULL,

    CONSTRAINT lorawan_gateways_external_id_uq UNIQUE (external_id),
    CONSTRAINT lorawan_gateways_identity_uq
        UNIQUE (net_id, tenant_id, gateway_id),
    CONSTRAINT lorawan_gateways_external_id_chk
        CHECK (external_id LIKE 'pb:%'),
    CONSTRAINT lorawan_gateways_net_id_chk
        CHECK (net_id ~ '^[0-9A-F]{6}$'),
    CONSTRAINT lorawan_gateways_eui_chk
        CHECK (eui IS NULL OR eui ~ '^[0-9A-F]{16}$'),
    CONSTRAINT lorawan_gateways_lat_chk
        CHECK (latitude BETWEEN -90 AND 90),
    CONSTRAINT lorawan_gateways_lon_chk
        CHECK (longitude BETWEEN -180 AND 180),
    CONSTRAINT lorawan_gateways_antenna_count_chk
        CHECK (antenna_count IS NULL OR antenna_count > 0)
);

CREATE INDEX lorawan_gateways_eui_idx ON lorawan_gateways (eui);
CREATE INDEX lorawan_gateways_tenant_id_idx ON lorawan_gateways (tenant_id);
CREATE INDEX lorawan_gateways_online_idx ON lorawan_gateways (online);
CREATE INDEX lorawan_gateways_source_updated_idx
    ON lorawan_gateways (source_updated_at);
CREATE INDEX lorawan_gateways_hidden_at_idx ON lorawan_gateways (hidden_at);
CREATE INDEX lorawan_gateways_retired_at_idx ON lorawan_gateways (retired_at);
CREATE INDEX lorawan_gateways_geom_gist
    ON lorawan_gateways USING gist (geom);

-- Source and worker catalog seeds. The source is disabled and pending: no API
-- or MVT row is exposed until both `enabled` and `license_status` flip.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'LORAWAN',
        'Packet Broker Mapper (LoRaWAN gateways)',
        'MESH_LORA',
        'No explicit data-reuse licence; OpenAPI metadata Apache-2.0 only',
        'Packet Broker Mapper API — The Things Network / The Things Industries and contributing network operators. Data shown as published by the operators.',
        false, 'FREE_NO_KEY', true,
        'https://www.thethingsindustries.com/docs/concepts/packet-broker/api/',
        'pending',
        'Public gateway metadata only; administrative/technical contacts are scrubbed before storage.',
        'LIVE', 10800, 60, 86400, 'MEDIUM'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    (
        'lorawan-gateways', 'LORAWAN', 'MESH_LORA', 'LIVE_NODES', 'LIVE_POLL',
        'HTTP_JSON', 'service', 'interval',
        'https://mapper.packetbroker.net/api/v2/gateways',
        '10800s', 80, false, true, false, 30
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('LORAWAN', 'LIVE')
ON CONFLICT (source_key) DO NOTHING;
