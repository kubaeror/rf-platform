\set ON_ERROR_STOP on

-- Behavioral checks for the station key-collision rules and the state-history
-- triggers. Runs inside a transaction that is always rolled back, so no test
-- rows remain.

BEGIN;

-- Pin the snapshot date used by the state-history trigger checks.
SELECT set_config('app.snapshot_date', '2026-09-30', true);

-- valid minimal station: no location is allowed only with UNKNOWN precision
INSERT INTO stations (business_key, source_type, station_kind, location_precision, row_hash)
VALUES (repeat('a', 64), 'TEST', 'FB', 'UNKNOWN', repeat('b', 64));

-- the station insert trigger records one state row for the pinned date
DO $$
DECLARE
  state_rows int;
BEGIN
  SELECT count(*) INTO state_rows
  FROM station_state_history
  WHERE station_id = (SELECT id FROM stations WHERE business_key = repeat('a', 64))
    AND snapshot_date = '2026-09-30';
  IF state_rows <> 1 THEN
    RAISE EXCEPTION 'expected one station_state_history row, got %', state_rows;
  END IF;
END $$;

-- duplicate business_key must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO stations (business_key, source_type, station_kind, location_precision, row_hash)
    VALUES (repeat('a', 64), 'TEST', 'FB', 'UNKNOWN', repeat('b', 64));
    RAISE EXCEPTION 'duplicate stations.business_key accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- null location with EXACT precision must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO stations (business_key, source_type, station_kind, location_precision, row_hash)
    VALUES (repeat('c', 64), 'TEST', 'FB', 'EXACT', repeat('d', 64));
    RAISE EXCEPTION 'null location with EXACT precision accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- updating the station records a second state row
UPDATE stations SET status = 'EXPIRED' WHERE business_key = repeat('a', 64);

DO $$
DECLARE
  state_rows int;
BEGIN
  SELECT count(*) INTO state_rows
  FROM station_state_history
  WHERE station_id = (SELECT id FROM stations WHERE business_key = repeat('a', 64))
    AND snapshot_date = '2026-09-30';
  IF state_rows <> 2 THEN
    RAISE EXCEPTION 'expected two station_state_history rows after update, got %', state_rows;
  END IF;
END $$;

-- valid channel
INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, row_hash)
SELECT id, repeat('e', 64), 145000000, repeat('f', 64)
FROM stations WHERE business_key = repeat('a', 64);

-- the channel insert trigger records one state row for the pinned date
DO $$
DECLARE
  state_rows int;
BEGIN
  SELECT count(*) INTO state_rows
  FROM station_channel_state_history
  WHERE station_id = (SELECT id FROM stations WHERE business_key = repeat('a', 64))
    AND snapshot_date = '2026-09-30';
  IF state_rows <> 1 THEN
    RAISE EXCEPTION 'expected one station_channel_state_history row, got %', state_rows;
  END IF;
END $$;

-- duplicate channel key on the same station must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, row_hash)
    SELECT id, repeat('e', 64), 145000000, repeat('f', 64)
    FROM stations WHERE business_key = repeat('a', 64);
    RAISE EXCEPTION 'duplicate station channel accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- valid source
INSERT INTO station_sources (station_id, source_type, source_record_id, row_hash)
SELECT id, 'TEST', 'record-1', repeat('1', 64)
FROM stations WHERE business_key = repeat('a', 64);

-- duplicate source identity must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO station_sources (station_id, source_type, source_record_id, row_hash)
    SELECT id, 'TEST', 'record-1', repeat('1', 64)
    FROM stations WHERE business_key = repeat('a', 64);
    RAISE EXCEPTION 'duplicate station source accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- valid network site
INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
VALUES (repeat('2', 64), 'TEST', 'GSM', repeat('3', 64));

-- the network-site insert trigger records one state row for the pinned date
DO $$
DECLARE
  state_rows int;
BEGIN
  SELECT count(*) INTO state_rows
  FROM network_site_state_history
  WHERE site_id = (SELECT id FROM network_sites WHERE business_key = repeat('2', 64))
    AND snapshot_date = '2026-09-30';
  IF state_rows <> 1 THEN
    RAISE EXCEPTION 'expected one network_site_state_history row, got %', state_rows;
  END IF;
END $$;

ROLLBACK;
