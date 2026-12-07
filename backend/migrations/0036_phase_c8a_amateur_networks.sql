-- Phase C8a: amateur-network catalog (PZK, BrandMeister talkgroups, AllStar,
-- M17, DVRef).
--
-- These tables are deliberately separate from the UKE `stations` /
-- `network_sites` tables and from the C11 `broadcast_*` tables. The amateur
-- workers only touch `amateur_*`; they never insert, update, delete, or merge
-- an amateur row into the regulatory or broadcast catalogs.
--
-- Privacy: callsigns and public repeater/reflector metadata only. No owner
-- names, emails, postal addresses, or IP addresses. `amateur_optouts` is checked
-- before every upsert/prune by the workers.
--
-- This migration adds the `AMATEUR` catalog category, five amateur tables, and
-- the source/worker/freshness seeds. It adds no grants and no `rf_live` access.
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 36 in the same change.

ALTER TABLE source_catalog DROP CONSTRAINT source_catalog_category_chk;
ALTER TABLE source_catalog ADD CONSTRAINT source_catalog_category_chk CHECK (
    category IN (
        'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
        'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED',
        'AMATEUR'
    )
);

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_category_chk CHECK (
    category IN (
        'UKE_PL', 'UKE_OPEN_DATA', 'EXTERNAL_STATIC', 'LIVE_RF',
        'MESH_LORA', 'DMR_NETWORKS', 'ENVIRONMENT', 'GEOSPATIAL', 'DERIVED',
        'BROADCAST', 'AMATEUR'
    )
);

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_data_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_data_category_chk CHECK (
    data_category IN (
        'STATIONS', 'NETWORK_SITES', 'REGISTRY', 'EXTERNAL_SITES',
        'CALLSIGNS', 'LIVE_NODES', 'LIVE_AIRCRAFT', 'LIVE_VESSELS',
        'HF_SPOTS', 'WEATHER', 'GEOSPATIAL', 'BROADCAST', 'SATELLITES',
        'ANALYTICS', 'OPERATORS', 'EQUIPMENT', 'BROADBAND', 'NUMBERING',
        'AMATEUR'
    )
);

CREATE TABLE amateur_networks (
    network_id text PRIMARY KEY,
    name text NOT NULL,
    mode text NOT NULL,
    operator text,
    homepage text,
    source_key text NOT NULL REFERENCES source_catalog(key),
    license text,
    attribution text,
    auth_mode text NOT NULL DEFAULT 'FREE_NO_KEY',
    enabled boolean NOT NULL DEFAULT false,
    metadata jsonb NOT NULL DEFAULT '{}'::jsonb,
    first_seen timestamptz NOT NULL DEFAULT now(),
    last_seen timestamptz,
    fetched_at timestamptz,
    CONSTRAINT amateur_networks_name_chk CHECK (name <> ''),
    CONSTRAINT amateur_networks_auth_mode_chk CHECK (
        auth_mode IN (
            'FREE_NO_KEY', 'FREE_KEY', 'FREE_ACCOUNT', 'FREE_APPROVAL',
            'RECIPROCITY', 'RESTRICTED', 'NO_API', 'PAID'
        )
    )
);

CREATE TABLE amateur_talkgroups (
    id bigserial PRIMARY KEY,
    network_id text NOT NULL REFERENCES amateur_networks(network_id)
        ON DELETE CASCADE,
    tgid integer NOT NULL,
    name text NOT NULL,
    description text,
    country_code text,
    language text,
    timeslot smallint,
    bridge text,
    source_key text NOT NULL REFERENCES source_catalog(key),
    external_id text NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT amateur_talkgroups_network_tgid_uq UNIQUE (network_id, tgid),
    CONSTRAINT amateur_talkgroups_tgid_chk CHECK (tgid > 0),
    CONSTRAINT amateur_talkgroups_timeslot_chk CHECK (
        timeslot IS NULL OR timeslot IN (1, 2)
    )
);

CREATE TABLE amateur_nodes (
    id bigserial PRIMARY KEY,
    network_id text NOT NULL REFERENCES amateur_networks(network_id)
        ON DELETE CASCADE,
    external_id text NOT NULL,
    callsign text,
    name text,
    modes text[] NOT NULL DEFAULT '{}',
    freq_hz bigint,
    offset_hz bigint,
    color_code smallint,
    ran smallint,
    nac smallint,
    location geography(Point, 4326),
    location_text text,
    country_code text,
    status text,
    last_seen_at timestamptz,
    source_key text NOT NULL REFERENCES source_catalog(key),
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    fetched_at timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT amateur_nodes_network_external_uq UNIQUE (network_id, external_id),
    CONSTRAINT amateur_nodes_freq_chk CHECK (freq_hz IS NULL OR freq_hz > 0),
    CONSTRAINT amateur_nodes_color_code_chk CHECK (
        color_code IS NULL OR color_code BETWEEN 0 AND 15
    ),
    CONSTRAINT amateur_nodes_ran_chk CHECK (ran IS NULL OR ran BETWEEN 0 AND 63),
    CONSTRAINT amateur_nodes_nac_chk CHECK (
        nac IS NULL OR nac BETWEEN 0 AND 4095
    ),
    CONSTRAINT amateur_nodes_status_chk CHECK (
        status IS NULL
        OR status IN ('on_air', 'off_air', 'unknown', 'testing', 'building', 'planned')
    ),
    CONSTRAINT amateur_nodes_confidence_chk CHECK (
        confidence IN ('HIGH', 'MEDIUM', 'LOW', 'UNKNOWN')
    )
);

CREATE INDEX amateur_nodes_location_gist ON amateur_nodes USING gist (location);

CREATE TABLE amateur_reflectors (
    id bigserial PRIMARY KEY,
    network_id text NOT NULL REFERENCES amateur_networks(network_id)
        ON DELETE CASCADE,
    external_id text NOT NULL,
    designator text,
    name text,
    modules text[] NOT NULL DEFAULT '{}',
    host text,
    port integer,
    country_code text,
    sponsor text,
    last_verified_at timestamptz,
    source_key text NOT NULL REFERENCES source_catalog(key),
    license text,
    attribution text,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT amateur_reflectors_network_external_uq
        UNIQUE (network_id, external_id),
    CONSTRAINT amateur_reflectors_port_chk CHECK (
        port IS NULL OR port BETWEEN 1 AND 65535
    )
);

CREATE TABLE amateur_optouts (
    network_id text NOT NULL REFERENCES amateur_networks(network_id)
        ON DELETE CASCADE,
    external_id text NOT NULL,
    reason text,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT amateur_optouts_pkey PRIMARY KEY (network_id, external_id)
);

-- Source and worker catalog seeds. PZK is enabled only under its private,
-- non-commercial exception: no public export, no monetisation. If this
-- deployment becomes public or commercial, disable PZK and remove its map
-- layer until written permission is recorded.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'PZK',
        'PZK repeater map',
        'AMATEUR',
        'PZK database rights (private/non-commercial only)',
        'Dane: przemienniki.net / PZK',
        true, 'FREE_NO_KEY', true, NULL,
        'https://przemienniki.net/regulamin/',
        'approved',
        'Private/non-commercial use only: no public export or redistribution; disable PZK if the deployment becomes public or commercial.',
        'DAILY', 3600, 2, 604800, 'HIGH'
    ),
    (
        'BRANDMEISTER_TALKGROUPS',
        'BrandMeister talkgroups',
        'AMATEUR',
        NULL,
        'Dane: BrandMeister',
        true, 'FREE_NO_KEY', true, NULL,
        'https://api.brandmeister.network/docs',
        'approved',
        'Public talkgroup IDs and names only; no devices, hotspots, or personal data.',
        'WEEKLY', 3600, 2, 2592000, 'HIGH'
    ),
    (
        'ALLSTAR',
        'AllStarLink nodes',
        'AMATEUR',
        'CC BY-SA 4.0',
        'Dane: AllStarLink (CC BY-SA 4.0)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://www.allstarlink.org/terms',
        'approved',
        'Public node callsigns and free-text locations only; never fetch or store gennodes.php IPs; do not geocode addresses.',
        'HOURLY', 3600, 4, 86400, 'HIGH'
    ),
    (
        'M17',
        'M17 reflectors',
        'AMATEUR',
        'CC BY 4.0',
        'M17 Project hostfiles (CC BY 4.0); data provided by DVRef',
        true, 'FREE_NO_KEY', true, NULL,
        'https://github.com/M17-Project/hostfiles',
        'approved',
        'No personal data; public reflector hostnames, sponsors, and countries.',
        'DAILY', 3600, 2, 172800, 'HIGH'
    ),
    (
        'DVREF',
        'DVRef YSF reflectors',
        'AMATEUR',
        'CC BY 4.0',
        'Reflector data provided by DVRef',
        false, 'FREE_APPROVAL', false, 'DVREF_CALLSIGN',
        'https://dvref.com/aup',
        'approved',
        'Requires X-DVRef-Callsign and X-DVRef-Contact headers; disabled until a licensed callsign is configured. No public export.',
        'HOURLY', 3600, 4, 86400, 'HIGH'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO amateur_networks
    (network_id, name, mode, operator, homepage, source_key, license,
     attribution, auth_mode, enabled, metadata)
VALUES
    (
        'PZK', 'PZK repeater map', 'MULTI', 'Polski Związek Krótkofalowców',
        'https://przemienniki.net/', 'PZK',
        'PZK database rights (private/non-commercial only)',
        'Dane: przemienniki.net / PZK', 'FREE_NO_KEY', true, '{}'::jsonb
    ),
    (
        'BRANDMEISTER', 'BrandMeister', 'DMR', 'BrandMeister',
        'https://brandmeister.network/', 'BRANDMEISTER_TALKGROUPS', NULL,
        'Dane: BrandMeister', 'FREE_NO_KEY', true, '{}'::jsonb
    ),
    (
        'ALLSTAR', 'AllStarLink', 'AllStar', 'AllStarLink',
        'https://allstarlink.org/', 'ALLSTAR', 'CC BY-SA 4.0',
        'Dane: AllStarLink (CC BY-SA 4.0)', 'FREE_NO_KEY', true, '{}'::jsonb
    ),
    (
        'M17', 'M17 Project', 'M17', 'M17 Project',
        'https://m17project.org/', 'M17', 'CC BY 4.0',
        'M17 Project hostfiles (CC BY 4.0); data provided by DVRef',
        'FREE_NO_KEY', true, '{}'::jsonb
    ),
    (
        'DVREF', 'DVRef YSF reflectors', 'YSF', 'DVRef',
        'https://dvref.com/', 'DVREF', 'CC BY 4.0',
        'Reflector data provided by DVRef', 'FREE_APPROVAL', false,
        '{}'::jsonb
    )
ON CONFLICT (network_id) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'pzk-repeaters', 'PZK', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
        'HTTP_JSON', 'service', 'interval',
        'https://przemienniki.net/export/rpts.json', '86400s', 90, true,
        true, false, NULL, NULL
    ),
    (
        'brandmeister-talkgroups', 'BRANDMEISTER_TALKGROUPS', 'AMATEUR',
        'AMATEUR', 'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://api.brandmeister.network/v2/talkgroup', '604800s', 90, true,
        true, false, NULL, NULL
    ),
    (
        'allstar-nodes', 'ALLSTAR', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
        'HTTP_CSV', 'service', 'interval',
        'https://allmondb.allstarlink.org/allmondb.php', '21600s', 90, true,
        true, false, NULL, NULL
    ),
    (
        'm17-reflectors', 'M17', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
        'HTTP_JSON', 'service', 'interval',
        'https://raw.githubusercontent.com/M17-Project/hostfiles/main/M17Hosts.json',
        '86400s', 90, true, true, false, NULL, NULL
    ),
    (
        'dvref-ysf', 'DVREF', 'AMATEUR', 'AMATEUR', 'FETCH_SYNC',
        'HTTP_JSON', 'service', 'interval',
        'https://dvref.com/api/v2/ysf/reflectors/', '21600s', 90, false,
        true, true, 'DVREF_', NULL
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES
    ('PZK', 'DAILY'),
    ('BRANDMEISTER_TALKGROUPS', 'WEEKLY'),
    ('ALLSTAR', 'HOURLY'),
    ('M17', 'DAILY'),
    ('DVREF', 'HOURLY')
ON CONFLICT (source_key) DO NOTHING;
