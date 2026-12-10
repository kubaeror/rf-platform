-- BTS v1.1 D05: stable cluster aliases.
--
-- `bts_sites` is a disposable derived layer: the matcher deletes and rebuilds
-- it on every run. `bts_site_aliases` therefore has NO foreign key to
-- `bts_sites`; a cascade would erase every alias together with the old anchor
-- row. An alias is a logical reference: the API resolves it only while the
-- target exists, list/MVT never read this table, and the matcher may retarget
-- or leave a stale alias for a later rebuild.
--
-- Only `cell:{id}` keys are ever aliased. UKE keys are hash-derived from stable
-- permit identity, while a cluster's `cell:` key is its current minimum member
-- id and can move when membership changes. The matcher writes
-- `old_key -> new_key` only when an old cluster's members now belong to exactly
-- one new `cell:` cluster.
--
-- Grants mirror migration 0040: `rf_bts_matcher` owns the table (SELECT is
-- included for a diff writer/upsert predicate), and `rf_api` may only read it.
-- The bootstrap script converges the same matrix; update both copies and
-- `scripts/check-db-roles.sh` together.

CREATE TABLE bts_site_aliases (
    alias_key text PRIMARY KEY,
    site_key text NOT NULL,
    reason text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT bts_site_aliases_not_self_chk CHECK (alias_key <> site_key)
);

CREATE INDEX bts_site_aliases_site_key_idx ON bts_site_aliases(site_key);

GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE bts_site_aliases TO rf_bts_matcher;

-- `rf_api` is created by bootstrap-db-roles.sh, which may not have run yet in
-- a migration-only database. Grant the read path when it exists; the bootstrap
-- converges the full matrix and keeps the alias table SELECT-only for the API.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT SELECT ON TABLE bts_site_aliases TO rf_api;
    END IF;
END
$$;
