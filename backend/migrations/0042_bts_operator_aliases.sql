-- BTS v1.1 D12: admin-managed MNC -> operator aliases.
--
-- The matcher resolves a cell MNC against an active row here before its
-- built-in verified Polish map. Unknown/null MNCs stay `unknown` and never
-- auto-match; `unknown` is not a valid stored operator key. The table is
-- in the same generated layer family as the other `bts_*` tables but, unlike
-- them, it is API-owned: admins maintain it, and the matcher only reads it.
--
-- `created_by` is nullable and `ON DELETE SET NULL` so removing an admin
-- account never deletes an alias that still affects matching. DELETE through
-- the admin API is a hard delete; the next matcher run falls back to the
-- built-in map immediately.
--
-- Grants:
--   * `rf_bts_matcher` needs SELECT only.
--   * `rf_api` needs SELECT/INSERT/UPDATE/DELETE for the admin CRUD.
-- Migration 0040 creates the matcher role skeleton; `rf_api` is created by
-- `scripts/bootstrap-db-roles.sh`, which may run after migrations. Grant where
-- the role exists. The bootstrap script converges the same matrix; update both
-- copies and `scripts/check-db-roles.sh` together.

CREATE TABLE bts_operator_mnc_aliases (
    mcc smallint NOT NULL DEFAULT 260,
    mnc smallint NOT NULL,
    operator_key text NOT NULL,
    operator_name text,
    source_key text NOT NULL DEFAULT 'ADMIN',
    is_active boolean NOT NULL DEFAULT true,
    created_by uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (mcc, mnc),
    CONSTRAINT bts_operator_mnc_aliases_operator_chk CHECK (
        operator_key IN ('plus', 't-mobile', 'orange', 'play')
    )
);

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_bts_matcher') THEN
        GRANT SELECT ON TABLE bts_operator_mnc_aliases TO rf_bts_matcher;
    END IF;

    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE
            ON TABLE bts_operator_mnc_aliases TO rf_api;
    END IF;
END
$$;
