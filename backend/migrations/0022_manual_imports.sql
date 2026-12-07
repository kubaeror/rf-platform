-- Manual-import acquisition metadata and inbox upload fields.
--
-- `acquisition_mode` describes how a source receives data:
-- AUTO_BULK, AUTO_KEY, SEMI_MANUAL, MANUAL_ONLY, DROP.
-- Existing sources keep the default AUTO_BULK until their worker/runtime is
-- planned; manual sources are seeded disabled with pending licenses.

ALTER TABLE source_catalog
    ADD COLUMN acquisition_mode text NOT NULL DEFAULT 'AUTO_BULK',
    ADD COLUMN manual_file_types text[],
    ADD COLUMN manual_max_bytes bigint;

ALTER TABLE source_catalog
    ADD CONSTRAINT source_catalog_acquisition_mode_chk CHECK (
        acquisition_mode IN (
            'AUTO_BULK', 'AUTO_KEY', 'SEMI_MANUAL', 'MANUAL_ONLY', 'DROP'
        )
    ),
    ADD CONSTRAINT source_catalog_manual_file_types_chk CHECK (
        manual_file_types IS NULL OR cardinality(manual_file_types) > 0
    ),
    ADD CONSTRAINT source_catalog_manual_max_bytes_chk CHECK (
        manual_max_bytes IS NULL OR manual_max_bytes > 0
    );

ALTER TABLE manual_imports
    ADD COLUMN license_confirmed boolean NOT NULL DEFAULT false;

CREATE INDEX manual_imports_status_idx ON manual_imports (status);
CREATE INDEX manual_imports_source_uploaded_idx
    ON manual_imports (source_key, uploaded_at DESC, id DESC);

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     license_status, data_freshness, acquisition_mode, manual_file_types,
     manual_max_bytes, terms_url)
VALUES
    (
        'REPEATERBOOK', 'RepeaterBook', 'EXTERNAL_STATIC',
        'RepeaterBook terms (non-commercial)', 'RepeaterBook', false,
        'FREE_APPROVAL', true, 'pending', 'MANUAL', 'SEMI_MANUAL',
        ARRAY['csv', 'json', 'zip'], 67108864,
        'https://www.repeaterbook.com/'
    ),
    (
        'KRRIT', 'KRRiT broadcast licences', 'EXTERNAL_STATIC',
        'KRRiT public pages/PDF', 'KRRiT', false,
        'NO_API', true, 'pending', 'ARCHIVAL', 'MANUAL_ONLY',
        ARRAY['pdf', 'zip'], 67108864,
        'https://www.gov.pl/web/krrit'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
SELECT key, data_freshness
FROM source_catalog
WHERE key IN ('REPEATERBOOK', 'KRRIT')
ON CONFLICT (source_key) DO NOTHING;
