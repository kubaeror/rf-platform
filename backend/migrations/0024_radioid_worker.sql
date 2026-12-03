-- RadioID.net daily AUTO_BULK callsign directory.

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     license_status, data_freshness, acquisition_mode, bulk_source_url,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    ('RADIOID', 'RadioID.net', 'EXTERNAL_STATIC',
     'RadioID.net public DMR ID database', 'RadioID.net', true,
     'FREE_NO_KEY', true, 'approved', 'DAILY', 'AUTO_BULK',
     'https://database.radioid.net/static/user.csv', 86400, 4, 172800, 'HIGH')
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, schedule, priority, enabled, needs_network,
     needs_secrets, retention_days)
VALUES
    ('radioid', 'RADIOID', 'EXTERNAL_STATIC', 'CALLSIGNS', 'FETCH_SYNC',
     'HTTP_CSV', 'service', 'interval', '86400s', 100, true, true, false, NULL)
ON CONFLICT (worker) DO NOTHING;

ALTER TABLE callsign_directory
    ADD CONSTRAINT callsign_directory_dmr_id_chk
    CHECK (dmr_id IS NULL OR dmr_id > 0);

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('RADIOID', 'DAILY')
ON CONFLICT (source_key) DO NOTHING;
