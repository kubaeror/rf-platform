-- Phase C6: Meshtastic and MeshCore live mesh nodes.
--
-- Public node metadata only. No message text, channel payloads, PSKs, uploader
-- contacts, or IP/User-Agent data are stored here. `raw` is internal and must
-- never be selected by public API or MVT queries.
--
-- Visibility and retention are source-specific:
--   MESHTASTIC  the upstream snapshot drops a node after 8 h without a packet;
--               the API hides rows older than 8 h and maintenance deletes
--               rows older than 24 h (a safety margin for delayed prunes).
--   MESHCORE    the upstream map has no enforced deletion window; the API
--               hides rows whose `last_advert` is older than 30 d and
--               maintenance deletes rows older than 90 d.
--
-- `last_seen_at` means:
--   MESHTASTIC  max(seenBy.values()) = last packet heard by an MQTT gateway.
--   MESHCORE    last_advert = the signed, node-claimed advert time.
-- `updated_date` from the MeshCore API is a database touch, not liveness, and
-- is only kept in `raw`/`source_updated_at` for provenance.
--
-- This migration adds two sources and two workers. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 30 in the same change.

CREATE TABLE live_mesh_nodes (
    id bigserial PRIMARY KEY,
    source varchar(16) NOT NULL,
    -- Meshtastic: "!010b5c24" (canonical UI id). MeshCore: 64-char public key.
    node_id varchar(64) NOT NULL,
    -- Meshtastic: decimal node number as text. MeshCore: same as node_id.
    node_id_native text,
    long_name varchar(120),
    short_name varchar(32),
    role varchar(32),
    hardware varchar(64),
    firmware varchar(64),
    region varchar(32),
    modem_preset varchar(32),
    -- MeshCore radio settings {freq_mhz, bw_khz, sf, cr}; NULL for Meshtastic.
    radio_params jsonb,
    location geography(Point, 4326),
    altitude_m integer,
    precision_m smallint,
    battery_level smallint,
    voltage numeric(6, 3),
    -- The public REST snapshots expose no node-level SNR/RSSI/hops. These
    -- columns stay NULL unless a future metadata-only MQTT ingestor fills them.
    snr real,
    rssi smallint,
    hops smallint,
    last_seen_at timestamptz NOT NULL,
    last_position_at timestamptz,
    -- MeshCore updated_date / Meshtastic lastMapReport provenance. Never use
    -- this as `last_seen_at`.
    source_updated_at timestamptz,
    first_seen_at timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    license text NOT NULL,
    attribution text NOT NULL,
    confidence real NOT NULL DEFAULT 0.5,
    row_hash char(64) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT live_mesh_nodes_source_node_uq UNIQUE (source, node_id),
    CONSTRAINT live_mesh_nodes_source_chk
        CHECK (source IN ('MESHTASTIC', 'MESHCORE')),
    CONSTRAINT live_mesh_nodes_node_id_chk CHECK (
        (source = 'MESHTASTIC' AND node_id ~ '^![0-9a-f]{8}$')
        OR (source = 'MESHCORE' AND node_id ~ '^[0-9a-f]{64}$')
    ),
    CONSTRAINT live_mesh_nodes_lat_chk CHECK (
        location IS NULL OR ST_Y(location::geometry) BETWEEN -90 AND 90
    ),
    CONSTRAINT live_mesh_nodes_lon_chk CHECK (
        location IS NULL OR ST_X(location::geometry) BETWEEN -180 AND 180
    ),
    CONSTRAINT live_mesh_nodes_altitude_chk CHECK (
        altitude_m IS NULL OR altitude_m BETWEEN -1000 AND 50000
    ),
    CONSTRAINT live_mesh_nodes_precision_chk CHECK (
        precision_m IS NULL OR precision_m BETWEEN 0 AND 32
    ),
    CONSTRAINT live_mesh_nodes_battery_chk CHECK (
        battery_level IS NULL OR battery_level BETWEEN 0 AND 200
    ),
    CONSTRAINT live_mesh_nodes_voltage_chk CHECK (
        voltage IS NULL OR voltage BETWEEN 0 AND 30
    ),
    CONSTRAINT live_mesh_nodes_confidence_chk CHECK (
        confidence >= 0 AND confidence <= 1
    ),
    CONSTRAINT live_mesh_nodes_hops_chk CHECK (
        hops IS NULL OR hops BETWEEN 0 AND 64
    )
);

CREATE INDEX live_mesh_nodes_location_gist
    ON live_mesh_nodes USING gist (location);
CREATE INDEX live_mesh_nodes_source_last_seen_idx
    ON live_mesh_nodes (source, last_seen_at DESC);
CREATE INDEX live_mesh_nodes_last_seen_idx
    ON live_mesh_nodes (last_seen_at DESC);
CREATE INDEX live_mesh_nodes_role_idx
    ON live_mesh_nodes (role);
CREATE INDEX live_mesh_nodes_long_name_trgm_idx
    ON live_mesh_nodes USING gin (long_name gin_trgm_ops);
CREATE INDEX live_mesh_nodes_short_name_trgm_idx
    ON live_mesh_nodes USING gin (short_name gin_trgm_ops);

-- Append-only position history. Deliberately no foreign key to
-- `live_mesh_nodes`: history must survive stale pruning, and an opt-out purge
-- deletes it explicitly in the same transaction as the live row.
CREATE TABLE mesh_node_positions (
    id bigserial PRIMARY KEY,
    source varchar(16) NOT NULL,
    node_id varchar(64) NOT NULL,
    observed_at timestamptz NOT NULL,
    location geography(Point, 4326) NOT NULL,
    altitude_m integer,
    precision_m smallint,
    snr real,
    rssi smallint,
    hops smallint,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT mesh_node_positions_source_chk
        CHECK (source IN ('MESHTASTIC', 'MESHCORE')),
    CONSTRAINT mesh_node_positions_uq
        UNIQUE (source, node_id, observed_at)
);

CREATE INDEX mesh_node_positions_node_date_idx
    ON mesh_node_positions (source, node_id, observed_at DESC);
CREATE INDEX mesh_node_positions_location_gist
    ON mesh_node_positions USING gist (location);
CREATE INDEX mesh_node_positions_observed_idx
    ON mesh_node_positions (observed_at);

-- Operator/owner suppression. Active rows are loaded before every write and
-- are authoritative in the API and MVT queries. Adding an opt-out deletes the
-- live row and all history; the opt-out row stays for audit.
CREATE TABLE mesh_node_optouts (
    id bigserial PRIMARY KEY,
    source varchar(16) NOT NULL,
    node_id varchar(64) NOT NULL,
    reason text,
    -- SHA-256 of a requester contact, never the contact itself.
    requested_by_hash char(64),
    requested_at timestamptz NOT NULL DEFAULT now(),
    status varchar(16) NOT NULL DEFAULT 'ACTIVE',
    revoked_at timestamptz,
    -- Admin account that revoked the local opt-out; NULL while active.
    revoked_by uuid REFERENCES users(id) ON DELETE SET NULL,
    evidence_url text,
    notes text,
    -- Admin account that recorded the local opt-out; NULL for CLI imports.
    created_by uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT mesh_node_optouts_source_node_uq UNIQUE (source, node_id),
    CONSTRAINT mesh_node_optouts_source_chk
        CHECK (source IN ('MESHTASTIC', 'MESHCORE')),
    CONSTRAINT mesh_node_optouts_status_chk
        CHECK (status IN ('ACTIVE', 'REVOKED')),
    CONSTRAINT mesh_node_optouts_revoked_chk
        CHECK ((status = 'ACTIVE' AND revoked_at IS NULL AND revoked_by IS NULL)
            OR (status = 'REVOKED' AND revoked_at IS NOT NULL))
);

CREATE INDEX mesh_node_optouts_active_idx
    ON mesh_node_optouts (source, node_id)
    WHERE revoked_at IS NULL;

-- Conditional-GET/body-hash state for the two workers. MeshCore has no ETag,
-- so `body_sha256` is the only cheap change detector.
CREATE TABLE mesh_source_state (
    source varchar(16) PRIMARY KEY,
    etag text,
    last_modified text,
    body_sha256 char(64),
    last_poll_at timestamptz,
    last_success_at timestamptz,
    last_item_count integer,
    last_error text,
    updated_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT mesh_source_state_source_chk
        CHECK (source IN ('MESHTASTIC', 'MESHCORE'))
);

CREATE TRIGGER live_mesh_nodes_set_updated_at
    BEFORE UPDATE ON live_mesh_nodes
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER mesh_source_state_set_updated_at
    BEFORE UPDATE ON mesh_source_state
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Catalog entries. Meshtastic is enabled while its data-reuse review is
-- pending; MeshCore stays disabled until written permission and the 15-minute
-- poll budget are accepted.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    ('MESHTASTIC',
     'Meshtastic public MQTT (MeshMap.net snapshot)',
     'MESH_LORA',
     'Public MQTT; no explicit data licence; MeshMap.net code AGPL-3.0',
     'Meshtastic MQTT via MeshMap.net (https://meshmap.net/)',
     true, 'FREE_NO_KEY', true, 'https://meshmap.net/', 'pending',
     'Public node metadata only; no message contents; 8 h upstream stale window.',
     'LIVE', 120, 720, 28800, 'MEDIUM'),
    ('MESHCORE',
     'MeshCore Map',
     'MESH_LORA',
     'MeshCore Map code MIT; no explicit data licence',
     'MeshCore Map (https://map.meshcore.io/)',
     false, 'FREE_NO_KEY', true, 'https://map.meshcore.io/', 'pending',
     'Public advert metadata only; no telemetry or messages; deletion on request.',
     'LIVE', 900, 96, 2592000, 'LOW')
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    ('meshtastic', 'MESHTASTIC', 'MESH_LORA', 'LIVE_NODES', 'LIVE_POLL',
     'HTTP_JSON', 'service', 'interval', 'https://meshmap.net/nodes.json',
     '120s', 80, true, true, false, 30),
    ('meshcore', 'MESHCORE', 'MESH_LORA', 'LIVE_NODES', 'LIVE_POLL',
     'HTTP_JSON', 'service', 'interval', 'https://map.meshcore.io/api/v1/nodes',
     '900s', 80, false, true, false, 30)
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('MESHTASTIC', 'LIVE'), ('MESHCORE', 'LIVE')
ON CONFLICT (source_key) DO NOTHING;
