-- Station provenance state history (Tasks 7-8).
--
-- `station_sources` keeps the current provenance for each source identity.
-- This append-only mirror records the provenance at each ingest snapshot so
-- historical station detail can report it as it stood then.
--
-- `raw` is deliberately not copied: the history table and the API expose only
-- metadata. `row_hash` and `occurrence_count` are kept for identity and audit.
-- `snapshot_date` comes from the transaction-local `app.snapshot_date` GUC set
-- by the ingestor, falling back to today for writes outside a snapshot.

CREATE TABLE station_source_state_history (
    id bigserial PRIMARY KEY,
    station_id uuid NOT NULL,
    snapshot_date date NOT NULL,
    source_type varchar(30) NOT NULL,
    source_record_id varchar(100),
    source_dataset varchar(100),
    source_file varchar(255),
    source_url text,
    source_license varchar(50),
    retrieved_at timestamptz,
    row_hash char(64) NOT NULL,
    occurrence_count int NOT NULL DEFAULT 1,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT station_source_state_history_occurrence_count_chk CHECK (occurrence_count > 0)
);

CREATE INDEX station_source_state_history_station_date_idx
    ON station_source_state_history (station_id, snapshot_date DESC, id DESC);
CREATE INDEX station_source_state_history_identity_idx
    ON station_source_state_history
       (station_id, source_type, coalesce(source_record_id, ''), row_hash, snapshot_date DESC);

CREATE OR REPLACE FUNCTION record_station_source_state()
RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO station_source_state_history (
        station_id, snapshot_date, source_type, source_record_id, source_dataset,
        source_file, source_url, source_license, retrieved_at, row_hash, occurrence_count
    ) VALUES (
        NEW.station_id, state_snapshot_date(NULL), NEW.source_type,
        NEW.source_record_id, NEW.source_dataset, NEW.source_file, NEW.source_url,
        NEW.source_license, NEW.retrieved_at, NEW.row_hash, NEW.occurrence_count
    );
    RETURN NULL;
END;
$$;

CREATE TRIGGER station_sources_record_state
    AFTER INSERT OR UPDATE ON station_sources
    FOR EACH ROW EXECUTE FUNCTION record_station_source_state();

-- Backfill the current provenance at each station's latest known snapshot.
-- Without station history, CURRENT_DATE is the only defensible anchor.
INSERT INTO station_source_state_history (
    station_id, snapshot_date, source_type, source_record_id, source_dataset,
    source_file, source_url, source_license, retrieved_at, row_hash, occurrence_count
)
SELECT s.station_id,
       COALESCE((SELECT max(h.snapshot_date) FROM station_state_history h
                 WHERE h.station_id = s.station_id), CURRENT_DATE),
       s.source_type, s.source_record_id, s.source_dataset, s.source_file,
       s.source_url, s.source_license, s.retrieved_at, s.row_hash, s.occurrence_count
FROM station_sources s;
