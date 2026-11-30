-- Ingest quality counters: rows that were discarded or collapsed before the
-- write phase, so progress and run summaries can explain the difference
-- between source rows and prepared rows.
--
-- Site category separates the BTS network sites from other site kinds that
-- share the same table. It is immutable for now and therefore not part of the
-- business key or row hash.

ALTER TABLE ingest_runs
    ADD COLUMN rows_skipped bigint
        CONSTRAINT ingest_runs_rows_skipped_chk
        CHECK (rows_skipped IS NULL OR rows_skipped >= 0),
    ADD COLUMN rows_deduplicated bigint
        CONSTRAINT ingest_runs_rows_deduplicated_chk
        CHECK (rows_deduplicated IS NULL OR rows_deduplicated >= 0);

ALTER TABLE network_sites
    ADD COLUMN site_category text NOT NULL DEFAULT 'BTS'
        CONSTRAINT network_sites_site_category_chk
        CHECK (site_category IN ('BTS', 'OTHER'));

CREATE INDEX network_sites_site_category_idx
    ON network_sites (site_category);
