-- Source catalog, worker catalog, and run history (Phase A, Task 4).
--
-- The catalog describes every ingest/live source and the workers that feed it.
-- Phase A seeds only the existing UKE ingest sources and the four deployed live
-- workers; future B1/C workers are added later, with `enabled = false` by
-- default.
--
-- This migration also lands the B1 external-data shape early so the table names
-- are stable: `external_sites`, `external_site_channels`, `external_operators`,
-- and `callsign_directory` stay empty until their workers ship. Data in those
-- tables never overwrites the regulatory `stations` / `network_sites` tables.

CREATE TABLE source_catalog (
    key text PRIMARY KEY,
    name text NOT NULL,
    category text NOT NULL,
    license text,
    attribution text,
    enabled boolean NOT NULL DEFAULT false,
    auth_mode text NOT NULL DEFAULT 'FREE_NO_KEY',
    key_free boolean NOT NULL DEFAULT true,
    api_key_env text,
    terms_url text,
    license_status text NOT NULL DEFAULT 'pending',
    privacy_review text,
    data_freshness text NOT NULL DEFAULT 'UNKNOWN',
    refresh_interval_secs int,
    daily_budget int,
    bulk_source_url text,
    stale_after_secs int,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT source_catalog_category_chk CHECK (
        category IN (
            'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
            'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED'
        )
    ),
    CONSTRAINT source_catalog_auth_mode_chk CHECK (
        auth_mode IN (
            'FREE_NO_KEY', 'FREE_KEY', 'FREE_ACCOUNT', 'FREE_APPROVAL',
            'RECIPROCITY', 'RESTRICTED', 'NO_API', 'PAID'
        )
    ),
    CONSTRAINT source_catalog_license_status_chk CHECK (
        license_status IN ('pending', 'approved', 'rejected')
    )
);

CREATE TABLE worker_catalog (
    worker text PRIMARY KEY,
    source_key text REFERENCES source_catalog(key) ON DELETE SET NULL,
    category text NOT NULL,
    data_category text NOT NULL,
    worker_kind text NOT NULL,
    fetch_mode text NOT NULL,
    deployment_kind text NOT NULL,
    health_mode text NOT NULL,
    endpoint text,
    schedule text,
    priority smallint NOT NULL DEFAULT 100,
    enabled boolean NOT NULL DEFAULT false,
    needs_network boolean NOT NULL DEFAULT false,
    needs_secrets boolean NOT NULL DEFAULT false,
    secret_env_prefix text,
    retention_days int,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT worker_catalog_category_chk CHECK (
        category IN (
            'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
            'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED'
        )
    ),
    CONSTRAINT worker_catalog_data_category_chk CHECK (
        data_category IN (
            'STATIONS', 'NETWORK_SITES', 'REGISTRY', 'EXTERNAL_SITES',
            'CALLSIGNS', 'LIVE_NODES', 'LIVE_AIRCRAFT', 'LIVE_VESSELS',
            'HF_SPOTS', 'WEATHER', 'GEOSPATIAL', 'BROADCAST', 'SATELLITES',
            'ANALYTICS'
        )
    ),
    CONSTRAINT worker_catalog_kind_chk CHECK (
        worker_kind IN (
            'BATCH_INGEST', 'FETCH_SYNC', 'LIVE_STREAM', 'LIVE_POLL',
            'DERIVED', 'EXPORT'
        )
    ),
    CONSTRAINT worker_catalog_fetch_mode_chk CHECK (
        fetch_mode IN (
            'HTTP_JSON', 'HTTP_CSV', 'HTTP_XLSX', 'HTTP_ZIP', 'HTTP_POST',
            'FILE', 'S3', 'MQTT', 'WEBSOCKET', 'TCP', 'SCRAPE', 'DATABASE',
            'COMPUTE', 'MANUAL'
        )
    ),
    CONSTRAINT worker_catalog_deployment_kind_chk CHECK (
        deployment_kind IN ('scheduled_task', 'service')
    ),
    CONSTRAINT worker_catalog_health_mode_chk CHECK (
        health_mode IN ('interval', 'stream')
    ),
    CONSTRAINT worker_catalog_priority_chk CHECK (priority >= 0),
    CONSTRAINT worker_catalog_retention_chk CHECK (retention_days IS NULL OR retention_days > 0)
);

-- One row per finished live-worker run. The writer records only OK and FAILED,
-- but RUNNING and DEGRADED are allowed so the model matches heartbeats if a
-- future writer starts using them.
CREATE TABLE worker_runs (
    id bigserial PRIMARY KEY,
    worker text NOT NULL REFERENCES worker_catalog(worker) ON DELETE CASCADE,
    started_at timestamptz NOT NULL,
    finished_at timestamptz,
    status text NOT NULL,
    items_seen bigint NOT NULL DEFAULT 0,
    items_changed bigint NOT NULL DEFAULT 0,
    error text,
    CONSTRAINT worker_runs_status_chk CHECK (
        status IN ('RUNNING', 'OK', 'DEGRADED', 'FAILED')
    ),
    CONSTRAINT worker_runs_finished_chk CHECK (
        finished_at IS NULL OR finished_at >= started_at
    ),
    CONSTRAINT worker_runs_items_chk CHECK (items_seen >= 0 AND items_changed >= 0)
);

-- Manual file imports are schema-only in Phase A. No upload API or UI exists.
CREATE TABLE manual_imports (
    id bigserial PRIMARY KEY,
    source_key text NOT NULL REFERENCES source_catalog(key),
    filename text NOT NULL,
    content_sha256 char(64) NOT NULL,
    bytes bigint NOT NULL,
    content_type text,
    storage_key text,
    uploaded_by uuid NOT NULL REFERENCES users(id),
    uploaded_at timestamptz NOT NULL DEFAULT now(),
    status text NOT NULL,
    error text,
    processed_at timestamptz,
    CONSTRAINT manual_imports_status_chk CHECK (
        status IN ('UPLOADED', 'PARSING', 'SUCCEEDED', 'FAILED')
    ),
    CONSTRAINT manual_imports_bytes_chk CHECK (bytes >= 0)
);

-- B1 external data model. These tables stay empty in Phase A; every later
-- worker adds source/license/attribution/confidence provenance to its rows.
CREATE TABLE external_sites (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    category text NOT NULL,
    name text,
    operator text,
    location geography(Point, 4326),
    tags jsonb NOT NULL DEFAULT '{}'::jsonb,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_sites_source_external_id_uq UNIQUE (source, external_id)
);

CREATE TABLE external_site_channels (
    id bigserial PRIMARY KEY,
    site_id uuid NOT NULL REFERENCES external_sites(id) ON DELETE CASCADE,
    freq_tx_hz bigint NOT NULL,
    freq_rx_hz bigint,
    bandwidth_hz int,
    mode text,
    ctcss_hz double precision,
    offset_hz bigint,
    status text NOT NULL DEFAULT 'UNKNOWN',
    valid_from date,
    valid_to date,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_site_channels_freq_tx_chk CHECK (freq_tx_hz > 0),
    CONSTRAINT external_site_channels_freq_rx_chk CHECK (freq_rx_hz IS NULL OR freq_rx_hz > 0),
    CONSTRAINT external_site_channels_valid_window_chk CHECK (
        valid_to IS NULL OR valid_from IS NULL OR valid_to >= valid_from
    )
);

CREATE TABLE external_operators (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    name text NOT NULL,
    nip text,
    status text,
    services jsonb,
    raw jsonb,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_operators_source_external_id_uq UNIQUE (source, external_id)
);

CREATE TABLE callsign_directory (
    id bigserial PRIMARY KEY,
    source text NOT NULL,
    dmr_id bigint,
    callsign text NOT NULL,
    name text,
    country text,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT callsign_directory_source_dmr_id_uq UNIQUE (source, dmr_id)
);

-- Catalog lookup and run-history indexes.
CREATE INDEX source_catalog_category_idx ON source_catalog (category);
CREATE INDEX worker_catalog_source_key_idx ON worker_catalog (source_key);
CREATE INDEX worker_catalog_category_idx ON worker_catalog (category);
CREATE INDEX worker_runs_worker_started_idx
    ON worker_runs (worker, started_at DESC, id DESC);
CREATE INDEX worker_runs_finished_idx ON worker_runs (finished_at);
CREATE INDEX manual_imports_source_idx ON manual_imports (source_key);

-- External-data lookup indexes.
CREATE INDEX external_sites_location_gist
    ON external_sites USING gist (location);
CREATE INDEX external_sites_source_idx ON external_sites (source);
CREATE INDEX external_sites_category_idx ON external_sites (category);
CREATE INDEX external_site_channels_site_idx ON external_site_channels (site_id);
CREATE INDEX external_operators_source_idx ON external_operators (source);
CREATE INDEX external_operators_nip_idx ON external_operators (nip);
CREATE INDEX callsign_directory_callsign_idx ON callsign_directory (callsign);
CREATE INDEX callsign_directory_source_idx ON callsign_directory (source);

-- Keep updated_at current on the catalog and external tables that carry it.
CREATE TRIGGER source_catalog_set_updated_at
    BEFORE UPDATE ON source_catalog
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER worker_catalog_set_updated_at
    BEFORE UPDATE ON worker_catalog
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER external_sites_set_updated_at
    BEFORE UPDATE ON external_sites
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER external_site_channels_set_updated_at
    BEFORE UPDATE ON external_site_channels
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER external_operators_set_updated_at
    BEFORE UPDATE ON external_operators
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER callsign_directory_set_updated_at
    BEFORE UPDATE ON callsign_directory
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Seed data: the ten existing UKE ingest sources and the four deployed live
-- sources. ON CONFLICT DO NOTHING keeps local edits when a database already
-- has the rows.
INSERT INTO source_catalog
    (key, name, category, enabled, auth_mode, key_free, license_status, data_freshness)
VALUES
    ('RRL', 'RRL registry', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'DAILY'),
    ('RADIOLINK', 'Radiolink links', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'DAILY'),
    ('PWP', 'PWP permits', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'DAILY'),
    ('BROADCAST_RADIO', 'Broadcast radio', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'DAILY'),
    ('BROADCAST_TV', 'Broadcast TV', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'DAILY'),
    ('AMATEUR', 'Amateur service', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'WEEKLY'),
    ('AIRPORT', 'Airport stations', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'WEEKLY'),
    ('GSM', 'GSM base stations', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'WEEKLY'),
    ('PKP', 'PKP railway', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'WEEKLY'),
    ('REGISTRY', 'UKE registry', 'UKE_PL', true, 'FREE_NO_KEY', true, 'approved', 'WEEKLY'),
    ('BRANDMEISTER', 'BrandMeister', 'LIVE_RF', true, 'FREE_NO_KEY', true, 'approved', 'LIVE'),
    ('FM_POLAND', 'FM Poland', 'LIVE_RF', true, 'FREE_NO_KEY', true, 'approved', 'LIVE'),
    ('SONDEHUB', 'SondeHub', 'LIVE_RF', true, 'FREE_NO_KEY', true, 'approved', 'LIVE'),
    ('WEBSDR', 'WebSDR', 'LIVE_RF', true, 'FREE_NO_KEY', true, 'approved', 'LIVE')
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, schedule, priority, enabled, needs_network,
     needs_secrets, retention_days)
VALUES
    ('brandmeister', 'BRANDMEISTER', 'LIVE_RF', 'LIVE_NODES', 'LIVE_POLL',
     'HTTP_JSON', 'service', 'interval', '900s', 100, true, true, false, 90),
    ('fm-poland', 'FM_POLAND', 'LIVE_RF', 'LIVE_NODES', 'LIVE_POLL',
     'HTTP_JSON', 'service', 'interval', '600s', 100, true, true, false, 90),
    ('sondehub', 'SONDEHUB', 'LIVE_RF', 'LIVE_AIRCRAFT', 'LIVE_STREAM',
     'WEBSOCKET', 'service', 'stream', '120s', 100, true, true, false, 7),
    ('web-sdr', 'WEBSDR', 'LIVE_RF', 'LIVE_NODES', 'FETCH_SYNC',
     'HTTP_JSON', 'service', 'interval', '300s', 100, true, true, false, 7)
ON CONFLICT (worker) DO NOTHING;
