-- Manual worker claim state and the first SEMI_MANUAL worker.

ALTER TABLE manual_imports
    ADD COLUMN attempts int NOT NULL DEFAULT 0,
    ADD COLUMN claimed_at timestamptz,
    ADD CONSTRAINT manual_imports_attempts_chk CHECK (attempts >= 0);

CREATE INDEX manual_imports_claim_idx
    ON manual_imports (source_key, status, uploaded_at, id);

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, schedule, priority, enabled, needs_network,
     needs_secrets, retention_days)
VALUES
    ('repeaterbook', 'REPEATERBOOK', 'EXTERNAL_STATIC', 'EXTERNAL_SITES',
     'FETCH_SYNC', 'MANUAL', 'service', 'interval', '300s', 100, true, false,
     false, NULL)
ON CONFLICT (worker) DO NOTHING;

-- The admin confirms the license on every upload. The pilot source is
-- approved for those admin-supplied exports; it does not fetch the site.
UPDATE source_catalog
SET enabled = true, license_status = 'approved'
WHERE key = 'REPEATERBOOK';
