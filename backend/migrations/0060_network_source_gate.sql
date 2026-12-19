-- Wave 6: source catalog network-infrastructure category and written-consent gate.
--
-- `source_catalog` gains additive consent metadata:
--   * `consent_required boolean NOT NULL DEFAULT false` - when true, an
--     approved source must record a non-blank `consent_reference` and a
--     `consent_date` (`source_catalog_consent_chk`). The reference is internal
--     licence evidence and is never returned by the public API.
--   * `consent_reference text` - bounded to 1..500 characters when present
--     (`source_catalog_consent_ref_len_chk`).
--   * `consent_date date`.
--
-- `NETWORK_INFRA` is added to the source and worker category allowlists, and
-- the worker data-category allowlist gains the network-infrastructure values
-- `NETWORK_CITIES`, `NETWORK_FACILITIES`, `NETWORK_ROUTES`, and
-- `SUBMARINE_CABLES`. A `NETWORK_INFRA` source must carry non-empty `license`,
-- `attribution`, `terms_url`, and `privacy_review` metadata
-- (`source_catalog_network_meta_chk`).
--
-- Seed update: PeeringDB moves from pending/disabled to approved/enabled on
-- its Acceptable Use Policy basis (non-commercial Internet research and
-- analysis, official daily snapshots only, allowlisted public business fields,
-- no contacts/raw). `consent_required` stays false because the AUP itself is
-- the basis. The `c13-peeringdb` catalog worker moves to `NETWORK_INFRA` /
-- `NETWORK_FACILITIES`, points at the official public snapshot host, and is
-- enabled. No data rows are seeded.
--
-- Grants: this migration adds no tables, sequences, or roles and intentionally
-- makes no grant changes. The new columns inherit the existing table-level
-- privileges on `source_catalog` (including `rf_api` SELECT), and
-- `scripts/bootstrap-db-roles.sh` / `scripts/check-db-roles.sh` stay
-- unchanged.
--
-- Update `api_server::EXPECTED_SCHEMA_VERSION` to 60 in the same change.

ALTER TABLE source_catalog
    ADD COLUMN consent_required boolean NOT NULL DEFAULT false,
    ADD COLUMN consent_reference text,
    ADD COLUMN consent_date date;

ALTER TABLE source_catalog DROP CONSTRAINT source_catalog_category_chk;
ALTER TABLE source_catalog ADD CONSTRAINT source_catalog_category_chk CHECK (
    category IN ('UKE_PL','UKE_OPEN_DATA','EXTERNAL_STATIC','LIVE_RF','MESH_LORA',
                 'DMR_NETWORKS','ENVIRONMENT','GEOSPATIAL','DERIVED','AMATEUR',
                 'MARITIME','SPECTRUM','CELLULAR','NETWORK_INFRA'));

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_category_chk CHECK (
    category IN ('UKE_PL','UKE_OPEN_DATA','EXTERNAL_STATIC','LIVE_RF','MESH_LORA',
                 'DMR_NETWORKS','ENVIRONMENT','GEOSPATIAL','DERIVED','BROADCAST',
                 'AMATEUR','MARITIME','SPECTRUM','CELLULAR','NETWORK_INFRA'));

ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_data_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_data_category_chk CHECK (
    data_category IN ('STATIONS','NETWORK_SITES','REGISTRY','EXTERNAL_SITES','CALLSIGNS',
                      'LIVE_NODES','LIVE_AIRCRAFT','LIVE_VESSELS','HF_SPOTS','WEATHER',
                      'GEOSPATIAL','BROADCAST','SATELLITES','ANALYTICS','OPERATORS',
                      'EQUIPMENT','BROADBAND','NUMBERING','AMATEUR','MARITIME',
                      'SPECTRUM','CELL_SITES','NETWORK_CITIES','NETWORK_FACILITIES',
                      'NETWORK_ROUTES','SUBMARINE_CABLES'));

ALTER TABLE source_catalog ADD CONSTRAINT source_catalog_consent_chk CHECK (
    license_status <> 'approved' OR NOT consent_required
    OR (consent_reference IS NOT NULL AND btrim(consent_reference) <> '' AND consent_date IS NOT NULL));

ALTER TABLE source_catalog ADD CONSTRAINT source_catalog_consent_ref_len_chk CHECK (
    consent_reference IS NULL OR char_length(consent_reference) BETWEEN 1 AND 500);

UPDATE source_catalog SET
    name = 'PeeringDB', category = 'NETWORK_INFRA',
    license = 'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)',
    attribution = 'PeeringDB', terms_url = 'https://www.peeringdb.com/aup',
    consent_required = false, license_status = 'approved', enabled = true,
    privacy_review = 'Projekt niekomercyjny/badawczy. AUP PeeringDB: użycie w zakresie Internet research and analysis, bez użycia komercyjnego, bez przekazywania w bulk osobom trzecim. Ingest wyłącznie z oficjalnych dziennych snapshotów public.peeringdb.com; allowlista publicznych pól biznesowych (nazwa, miasto, kraj, publiczne współrzędne obiektu, org, liczniki, status, relacje) oraz pól deklarowanej pojemności/klas ruchu (net.info_traffic/info_scope/info_types/info_prefixes4/info_prefixes6; netixlan.speed/operational/is_rs_peer) wyłącznie jako agregaty portów/prędkości; odrzucane są e-maile, telefony, osoby kontaktowe (poc), notatki, adresy uliczne, ipaddr4/6, net_side_id/ix_side_id, UUID i raw. Atrybucja PeeringDB + link do AUP w UI.',
    data_freshness = 'DAILY', refresh_interval_secs = 3600, daily_budget = 20,
    stale_after_secs = 172800, confidence = 'HIGH'
WHERE key = 'PEERINGDB';

UPDATE worker_catalog SET category = 'NETWORK_INFRA', data_category = 'NETWORK_FACILITIES',
    endpoint = 'https://public.peeringdb.com/', enabled = true
WHERE worker = 'c13-peeringdb';

ALTER TABLE source_catalog ADD CONSTRAINT source_catalog_network_meta_chk CHECK (
    category <> 'NETWORK_INFRA' OR (
        license IS NOT NULL AND btrim(license) <> '' AND
        attribution IS NOT NULL AND btrim(attribution) <> '' AND
        terms_url IS NOT NULL AND btrim(terms_url) <> '' AND
        privacy_review IS NOT NULL AND btrim(privacy_review) <> ''));
