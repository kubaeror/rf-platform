-- Phase C14b: derived BTS canonical sites.
--
-- `bts_sites` and `bts_site_members` are a derived, rebuildable, current-only
-- layer over the raw UKE `network_sites` and OpenCelliD `cell_sites` tables.
-- The `bts-matcher` worker owns them; no other writer and no API route may
-- write them. A full rebuild deletes both derived tables and recreates them in
-- one transaction, so a failed run leaves the previous derived snapshot
-- untouched and no historical `bts_sites` rows are kept.
--
-- Source isolation is absolute:
--   * this migration and the matcher only read `network_sites`, `cell_sites`,
--     `operators`, and the catalogs; they never INSERT, UPDATE, DELETE, or
--     alter the raw UKE/OpenCelliD tables, their history, or their rows;
--   * the derived tables are disposable: dropping them and rerunning the
--     matcher reconstructs the layer without touching a raw row;
--   * `bts_sites` stores no licence or attribution. Per-source licence and
--     attribution are derived at read time from the visible members and their
--     `source_catalog` rows, because a site may combine UKE CC BY 4.0 and
--     OpenCelliD CC BY-SA 4.0 data.
--
-- Licensing and privacy:
--   * UKE permit coordinates are published DMS positions. They describe the
--     permitted site, not a surveyed antenna phase centre, so the honest
--     `location_precision` label is `UKE_PERMIT`.
--   * OpenCelliD positions are estimated observations. They are stored as
--     `ESTIMATED`; a derived site without a usable point is `UNKNOWN` and is
--     detail-only, never mapped or invented.
--   * OpenCelliD is CC BY-SA 4.0 and its ShareAlike term applies to the
--     derived BTS layer that includes those members. The exact OpenCelliD
--     attribution is copied from migration 0039 and must stay visible
--     wherever the derived layer is rendered or exported.
--
-- The `bts-matcher` worker is DB-only: `fetch_mode='DATABASE'`, no network,
-- no API key, no secret. This migration seeds `BTS_MATCH`, `bts-matcher`, and
-- the `source_freshness` row, creates `bts_sites`/`bts_site_members`, and
-- establishes the least-privilege `rf_bts_matcher` role. The bootstrap script
-- converges the role login/password and the full grant matrix; the NOLOGIN
-- role here lets fresh databases and `#[sqlx::test]` databases assume the
-- same table and sequence privileges. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to
-- 40 in the same change.

CREATE TABLE bts_sites (
    site_key text PRIMARY KEY,
    operator_key text NOT NULL,
    location geography(Point, 4326),
    location_precision text NOT NULL,
    match_state text NOT NULL,
    confidence smallint NOT NULL,
    match_method text,
    refreshed_at timestamptz NOT NULL,
    first_seen_at timestamptz,
    last_seen_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT bts_sites_match_state_chk CHECK (
        match_state IN ('MATCHED', 'UKE_ONLY', 'OPENCELLID_ONLY', 'AMBIGUOUS')
    ),
    CONSTRAINT bts_sites_location_precision_chk CHECK (
        location_precision IN ('UKE_PERMIT', 'ESTIMATED', 'UNKNOWN')
    ),
    CONSTRAINT bts_sites_confidence_chk CHECK (confidence BETWEEN 0 AND 100)
);

CREATE TABLE bts_site_members (
    id bigserial PRIMARY KEY,
    site_key text NOT NULL REFERENCES bts_sites (site_key) ON DELETE CASCADE,
    source_key text NOT NULL,
    network_site_id uuid REFERENCES network_sites (id) ON DELETE CASCADE,
    cell_site_id bigint REFERENCES cell_sites (id) ON DELETE CASCADE,
    confidence smallint NOT NULL DEFAULT 0,
    match_method text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT bts_site_members_identity_chk CHECK (
        (network_site_id IS NOT NULL)::int + (cell_site_id IS NOT NULL)::int = 1
    ),
    CONSTRAINT bts_site_members_source_chk CHECK (
        (source_key = 'UKE' AND network_site_id IS NOT NULL)
        OR (source_key = 'OPENCELLID' AND cell_site_id IS NOT NULL)
    ),
    CONSTRAINT bts_site_members_confidence_chk CHECK (
        confidence BETWEEN 0 AND 100
    )
);

-- One raw row may belong to at most one derived site. The partial indexes keep
-- the two current source identities independent; add a matching partial unique
-- index when `bts_site_members_source_chk` is widened for another source key.
CREATE UNIQUE INDEX bts_site_members_network_uq
    ON bts_site_members (network_site_id) WHERE source_key = 'UKE';
CREATE UNIQUE INDEX bts_site_members_cell_uq
    ON bts_site_members (cell_site_id) WHERE source_key = 'OPENCELLID';

CREATE INDEX bts_sites_location_gist
    ON bts_sites USING gist (location);
CREATE INDEX bts_sites_match_state_idx
    ON bts_sites (match_state);
CREATE INDEX bts_sites_operator_key_idx
    ON bts_sites (operator_key);
CREATE INDEX bts_site_members_site_key_idx
    ON bts_site_members (site_key);

-- `site_key` is a stable, URL-safe identifier: `uke:` plus the first 16 hex
-- characters of the SHA-256 group identity, or `cell:` plus the raw
-- `cell_sites.id`. A raw `site_ref` is never used in the key because it may
-- contain `/`, `:`, or `%`. The matcher computes the hash from
-- `operator_identity + "|" + group_identity`; the human-readable `site_ref`
-- stays available inside the UKE member list of the detail response.

-- Derived source. There is no external endpoint: the matcher reads the two raw
-- tables and the catalog, then writes only the derived tables. `daily_budget`
-- is NULL because no fetch budget applies, and `AUTO_BULK` is nominal for a
-- DB-only derived worker.
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     api_key_env, terms_url, license_status, privacy_review, data_freshness,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence,
     acquisition_mode)
VALUES
    (
        'BTS_MATCH',
        'Derived BTS sites',
        'DERIVED',
        'CC BY-SA 4.0',
        'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.',
        true, 'NO_API', true, NULL, NULL, 'approved',
        'Derived from public UKE permits and CC BY-SA 4.0 OpenCelliD observations; no personal data; cell positions are estimates.',
        'HOURLY', 3600, NULL, 7200, 'HIGH', 'AUTO_BULK'
    )
ON CONFLICT (key) DO NOTHING;

-- DB-only derived matcher. It declares no endpoint and no secrets, and the
-- runtime reads the source policy from source_catalog, not from these columns.
INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, secret_env_prefix, retention_days)
VALUES
    (
        'bts-matcher', 'BTS_MATCH', 'DERIVED', 'NETWORK_SITES', 'DERIVED',
        'DATABASE', 'service', 'interval', NULL, '3600s', 80, true,
        false, false, NULL, NULL
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('BTS_MATCH', 'HOURLY')
ON CONFLICT (source_key) DO NOTHING;

-- Keep in sync with the `rf_bts_matcher` grant matrix in
-- `scripts/bootstrap-db-roles.sh`. The migration copy is required because
-- `#[sqlx::test]` creates a fresh database and runs migrations only; the
-- bootstrap copy is required after a restore because PostGIS dumps contain no
-- roles. CI runs `bts_schema.rs` and `check-db-roles.sh`, which together catch
-- drift. The matcher role is cluster-wide; create it NOLOGIN here so a fresh
-- database and every #[sqlx::test] database have the role available. The
-- bootstrap converges LOGIN/password and re-applies this matrix. The guard
-- tolerates concurrent test-database migrations.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_bts_matcher') THEN
        CREATE ROLE rf_bts_matcher
            NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
            NOREPLICATION NOBYPASSRLS;
    END IF;
EXCEPTION
    WHEN duplicate_object OR unique_violation THEN
        NULL;
END
$$;

REVOKE ALL ON SCHEMA public FROM rf_bts_matcher;
GRANT USAGE ON SCHEMA public TO rf_bts_matcher;

REVOKE ALL ON TABLE
    bts_sites, bts_site_members,
    network_sites, cell_sites, operators,
    source_catalog, source_freshness, worker_catalog,
    worker_heartbeats, worker_runs
FROM rf_bts_matcher;

-- Read the raw/source inputs. No DML on network_sites or cell_sites: the
-- matcher is a derived reader only. `worker_heartbeats` needs SELECT because
-- the shared runtime upsert preserves `last_success_at` on failure.
-- `spatial_ref_sys` is the PostGIS SRID catalog: ST_Transform and
-- ST_ClusterDBSCAN resolve SRIDs through it, so the matcher needs SELECT on it
-- too (the bootstrap also revokes the PostGIS default PUBLIC grant on it, so
-- this role grant is the only read path).
GRANT SELECT ON TABLE
    network_sites, cell_sites, operators, spatial_ref_sys,
    source_catalog, source_freshness, worker_catalog, worker_heartbeats
TO rf_bts_matcher;

-- PostGIS installs spatial_ref_sys readable by PUBLIC. The bootstrap revokes
-- that on the main database; mirror it here so a fresh `#[sqlx::test]`
-- database has the same state and the matcher role's SELECT grant above is
-- genuinely exercised instead of being masked by the PUBLIC default.
REVOKE ALL ON TABLE spatial_ref_sys FROM PUBLIC;

-- Runtime bookkeeping and the matcher's own freshness write.
GRANT INSERT, UPDATE ON TABLE
    worker_heartbeats, worker_runs, source_freshness
TO rf_bts_matcher;

-- The derived tables are the only tables this role may write. SELECT is
-- included because a targeted UPDATE/DELETE needs to read its predicate
-- columns and a diff writer must read the previous derived rows; it stays
-- scoped to `bts_*` and is never granted on a raw table.
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    bts_sites, bts_site_members
TO rf_bts_matcher;

REVOKE ALL ON SEQUENCE
    bts_site_members_id_seq, worker_runs_id_seq
FROM rf_bts_matcher;
GRANT USAGE ON SEQUENCE
    bts_site_members_id_seq, worker_runs_id_seq
TO rf_bts_matcher;
