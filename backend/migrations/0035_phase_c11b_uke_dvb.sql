-- Phase C11b: UKE DVB-T/T2 broadcast permits.
--
-- The C11a `broadcast_*` tables are standard-neutral; this migration only
-- relaxes the DAB-only checks so the worker can store DVB-T/T2 and the 5G
-- Broadcast experiment in the same shape. 5G rows use
-- `standard = '5G_BROADCAST'`, `system = '5G Broadcast'`, and are excluded from
-- the DVB API/UI surface. MUX8 is VHF 7 MHz; UHF multiplexes are 8 MHz. The
-- source frequency and bandwidth are authoritative, never the channel number.
--
-- The worker writes only `broadcast_*`; it never inserts, updates, deletes, or
-- merges a DVB permit into `stations`, `station_channels`, `station_sources`,
-- `station_history`, or `network_sites`.
--
-- This migration adds one source and one worker. It does not add tables or
-- grants. Update `api_server::EXPECTED_SCHEMA_VERSION` to 35 in the same change.

ALTER TABLE broadcast_networks
    DROP CONSTRAINT broadcast_networks_standard_chk;
ALTER TABLE broadcast_networks
    ADD CONSTRAINT broadcast_networks_standard_chk CHECK (
        standard IN ('DAB', 'DVB-T2', 'DVB-T', 'DVB-T/T2', '5G_BROADCAST')
    );

ALTER TABLE broadcast_transmitters
    DROP CONSTRAINT broadcast_transmitters_system_chk;
ALTER TABLE broadcast_transmitters
    ADD CONSTRAINT broadcast_transmitters_system_chk CHECK (
        system IN ('T-DAB', 'DVB-T2', 'DVB-T', 'DVB-T/T2', '5G Broadcast')
    );

-- Source and worker catalog seeds. UKE DVB-T/T2 data are CC BY 4.0, key-free,
-- and approved. The resource list is polled daily (`refresh_interval_secs=86400`),
-- which is also the fetch-budget retry interval after failures. The worker loop
-- itself stays monthly (`2592000s`) because the ZIP only changes monthly.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'UKE_DVB',
        'UKE DVB-T/T2 permits',
        'EXTERNAL_STATIC',
        'CC BY 4.0',
        'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.',
        true, 'FREE_NO_KEY', true,
        'https://dane.gov.pl/pl/dataset/994',
        'approved',
        'No personal data; public television permit records.',
        'MONTHLY', 86400, 4, 5184000, 'HIGH'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    (
        'uke-dvb-worker', 'UKE_DVB', 'BROADCAST', 'BROADCAST', 'FETCH_SYNC',
        'HTTP_ZIP', 'service', 'interval',
        'https://api.dane.gov.pl/1.4/datasets/994/resources?per_page=100',
        '2592000s', 50, true, true, false, 3650
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('UKE_DVB', 'MONTHLY')
ON CONFLICT (source_key) DO NOTHING;
