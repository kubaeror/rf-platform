-- Add the direct ITU DataHub bandwidth source (CC BY-NC-SA 3.0 IGO) and
-- move the legacy World Bank source to archival/offline mode.
--
-- World Bank API v2 now maps `IT.NET.BNDW`/`.PC` to source 11 (Africa
-- Development Indicators, last updated 2013). It returns only African
-- economies for 1960-2012 with an empty `countryiso3code`, so the live worker
-- can never produce an in-scope row. The official World Bank DataBank WDI
-- Database Archives has real history only for 2000-2008; it stays available
-- only through the offline `network-bandwidth-import` fallback.
--
-- The ITU DataHub series 242 (`International bandwidth usage, in Mbit/s`) and
-- 451 (`International bandwidth usage per inhabitant (bit/s)`) provide the
-- same indicators for 1991-2025 across 45 in-scope countries under
-- CC BY-NC-SA 3.0 IGO (non-commercial/research; attribution + share-alike).
-- They are imported through `network-bandwidth-import --source
-- ITU_DATAHUB_BANDWIDTH --format itu-csv` (offline CLI, no worker app).
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 69 in the same change.

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    (
        'ITU_DATAHUB_BANDWIDTH',
        'ITU DataHub bandwidth indicators',
        'NETWORK_INFRA',
        'CC BY-NC-SA 3.0 IGO (ITU DataHub; non-commercial research, attribution and share-alike)',
        'International Telecommunication Union, ITU DataHub, https://datahub.itu.int/ (CC BY-NC-SA 3.0 IGO)',
        true, 'FREE_NO_KEY', true, NULL,
        'https://datahub.itu.int/about/',
        'approved',
        'CC BY-NC-SA 3.0 IGO; wyłącznie projekt niekomercyjny/badawczy z atrybucją ITU DataHub i share-alike dla bazy pochodnej; import offline zagregowanych wskaźników kraj/rok z oficjalnego eksportu CSV (serie 242/451); bez not/source, IP, UUID i danych osobowych; brak scrapingu i obchodzenia zabezpieczeń; źródło approved+enabled.',
        'YEARLY', 31536000, 1, 31536000, 'HIGH'
    )
ON CONFLICT (key) DO UPDATE SET
    name = EXCLUDED.name,
    category = EXCLUDED.category,
    license = EXCLUDED.license,
    attribution = EXCLUDED.attribution,
    enabled = EXCLUDED.enabled,
    auth_mode = EXCLUDED.auth_mode,
    key_free = EXCLUDED.key_free,
    api_key_env = EXCLUDED.api_key_env,
    terms_url = EXCLUDED.terms_url,
    license_status = EXCLUDED.license_status,
    privacy_review = EXCLUDED.privacy_review,
    data_freshness = EXCLUDED.data_freshness,
    refresh_interval_secs = EXCLUDED.refresh_interval_secs,
    daily_budget = EXCLUDED.daily_budget,
    stale_after_secs = EXCLUDED.stale_after_secs,
    confidence = EXCLUDED.confidence;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('ITU_DATAHUB_BANDWIDTH', 'YEARLY')
ON CONFLICT (source_key) DO NOTHING;

-- World Bank archive data is imported offline only (DataBank WDI Database
-- Archives, 2000-2008 in scope); the legacy API worker is retired/disabled.
UPDATE source_catalog
SET refresh_interval_secs = 31536000,
    daily_budget = 1,
    privacy_review = 'Brak danych osobowych; historyczne wskaźniki krajowe IT.NET.BNDW (Mbps) i IT.NET.BNDW.PC (bps/użytkownika), lata 2000-2008, z oficjalnego DataBank WDI Database Archives (World Bank Open Data, CC BY 4.0; źródło ITU); wymagana atrybucja ITU/World Bank; API v2 bez klucza zwraca wyłącznie archiwalne Africa Development Indicators z pustym countryiso3code — worker wyłączony, dane tylko przez offline CLI network-bandwidth-import.'
WHERE key = 'WORLD_BANK_BANDWIDTH';

UPDATE worker_catalog
SET enabled = false
WHERE worker = 'worldbank-bandwidth' AND source_key = 'WORLD_BANK_BANDWIDTH';
