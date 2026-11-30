-- Ingest progress: expose the current phase and write progress so operators
-- can watch a long snapshot run without reading the data transaction.
--
-- rows_read stays the number of source rows. rows_total is the number of rows
-- prepared for writing after deduplication, and rows_processed tracks write
-- progress and never exceeds rows_total.

ALTER TABLE ingest_runs
    ADD COLUMN phase text NOT NULL DEFAULT 'DOWNLOAD'
        CONSTRAINT ingest_runs_phase_chk
        CHECK (phase IN ('DOWNLOAD', 'PARSE', 'WRITE', 'DONE')),
    ADD COLUMN rows_total bigint
        CONSTRAINT ingest_runs_rows_total_chk
        CHECK (rows_total IS NULL OR rows_total >= 0),
    ADD COLUMN rows_processed bigint NOT NULL DEFAULT 0
        CONSTRAINT ingest_runs_rows_processed_chk
        CHECK (rows_processed >= 0),
    ADD COLUMN last_progress_at timestamptz NOT NULL DEFAULT now();

ALTER TABLE ingest_runs
    ADD CONSTRAINT ingest_runs_progress_bounds_chk
    CHECK (rows_total IS NULL OR rows_processed <= rows_total);

-- Stare, zakończone runy nie mają prawdziwego progresu; pokaż je jako DONE.
UPDATE ingest_runs
SET phase = 'DONE',
    rows_processed = rows_read,
    rows_total = COALESCE(rows_total, rows_read),
    last_progress_at = COALESCE(finished_at, started_at)
WHERE status IN ('SUCCEEDED', 'FAILED');

CREATE INDEX ingest_runs_source_started_idx
    ON ingest_runs (source_type, started_at DESC, id DESC);
