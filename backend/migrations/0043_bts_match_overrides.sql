-- BTS v1.1 D01: admin match overrides for the AMBIGUOUS review queue.
--
-- An active override steers one OpenCelliD cell on the next matcher run:
--   * `MATCH` attaches the cell to the chosen UKE site (`target_site_key`),
--     labelled `match_method='manual_override'` with a distance/range-derived
--     confidence capped at 99;
--   * `LEAVE_CELL_ONLY` removes the cell from UKE matching entirely, so it can
--     never become `AMBIGUOUS`; it stays an OpenCelliD-only cell site.
--
-- `target_site_key` is a logical reference with NO foreign key to `bts_sites`:
-- the matcher deletes and rebuilds that table on every run, and a cascade
-- would erase every override together with the old row. A target that no
-- longer exists is skipped by the matcher (logged, never re-attached to a
-- different site) and can be re-reviewed by an admin. `cell_site_id` keeps a
-- real FK because `cell_sites` is a raw source table that is never rebuilt;
-- deleting a cell removes its overrides with it.
--
-- Exactly one active override per cell: the partial unique index applies only
-- while `revoked_at IS NULL`. Revoking is a soft delete so the audit trail
-- (`created_by`/`created_at`/`revoked_by`/`revoked_at`) survives.
--
-- Grants:
--   * `rf_bts_matcher` needs SELECT only (created by migration 0040).
--   * `rf_api` needs SELECT/INSERT/UPDATE/DELETE for the admin CRUD, plus
--     USAGE/SELECT on the `id` sequence behind `bigserial`.
-- `rf_api` is created by `scripts/bootstrap-db-roles.sh`, which may run after
-- migrations. Grant where the role exists. The bootstrap script converges the
-- same matrix; update both copies and `scripts/check-db-roles.sh` together.

CREATE TABLE bts_match_overrides (
    id bigserial PRIMARY KEY,
    cell_site_id bigint NOT NULL REFERENCES cell_sites(id) ON DELETE CASCADE,
    action text NOT NULL,
    target_site_key text,
    reason text NOT NULL,
    created_by uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    revoked_at timestamptz,
    revoked_by uuid REFERENCES users(id) ON DELETE SET NULL,
    CONSTRAINT bts_match_overrides_action_chk CHECK (action IN ('MATCH', 'LEAVE_CELL_ONLY')),
    CONSTRAINT bts_match_overrides_target_chk CHECK (
        (action = 'MATCH' AND target_site_key IS NOT NULL)
        OR (action = 'LEAVE_CELL_ONLY' AND target_site_key IS NULL)
    )
);

CREATE UNIQUE INDEX bts_match_overrides_active_cell_uq
    ON bts_match_overrides (cell_site_id) WHERE revoked_at IS NULL;

GRANT SELECT ON TABLE bts_match_overrides TO rf_bts_matcher;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'rf_api') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE
            ON TABLE bts_match_overrides TO rf_api;
        -- `id` is a bigserial: table INSERT also needs the sequence.
        -- Bootstrap grants USAGE, SELECT on every public sequence; mirror it
        -- here for a migration-only database where `rf_api` already exists.
        GRANT USAGE, SELECT ON SEQUENCE bts_match_overrides_id_seq TO rf_api;
    END IF;
END
$$;
