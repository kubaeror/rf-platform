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

-- LoRaWAN gateways: identity, ranges, and the generated altitude flag.
INSERT INTO lorawan_gateways
    (external_id, net_id, tenant_id, gateway_id, eui, latitude, longitude, geom,
     altitude_m, antenna_count, source_updated_at, first_seen_at, last_synced_at,
     raw, raw_hash, attribution)
VALUES
    ('pb:000013:ttn:gw-1', '000013', 'ttn', 'gw-1', '0011223344556677',
     52.0, 19.2, ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
     120.0, 1, '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
     '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('a', 64), 'test attribution');

-- The generated flag must be true for a known, non-zero altitude.
DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1
    FROM lorawan_gateways
    WHERE external_id = 'pb:000013:ttn:gw-1'
      AND altitude_known
      AND missing_count = 0
  ) THEN
    RAISE EXCEPTION 'expected altitude_known and default missing_count';
  END IF;
END $$;

-- A missing or zero altitude is unknown, and a NULL EUI is allowed.
INSERT INTO lorawan_gateways
    (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
     altitude_m, source_updated_at, first_seen_at, last_synced_at,
     raw, raw_hash, attribution)
VALUES
    ('pb:000013:ttn:gw-2', '000013', 'ttn', 'gw-2', 52.0, 19.2,
     ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
     0, '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
     '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('b', 64), 'test attribution');

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1
    FROM lorawan_gateways
    WHERE external_id = 'pb:000013:ttn:gw-2'
      AND NOT altitude_known
      AND eui IS NULL
  ) THEN
    RAISE EXCEPTION 'expected altitude_known=false for a zero altitude and a null EUI';
  END IF;
END $$;

-- EUI is not unique: a second gateway may share the same physical EUI.
INSERT INTO lorawan_gateways
    (external_id, net_id, tenant_id, gateway_id, eui, latitude, longitude, geom,
     source_updated_at, first_seen_at, last_synced_at,
     raw, raw_hash, attribution)
VALUES
    ('pb:000013:ttn:gw-2b', '000013', 'ttn', 'gw-2b', '0011223344556677',
     52.0, 19.2, ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
     '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
     '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('5', 64), 'test attribution');

DO $$
DECLARE
  same_eui int;
BEGIN
  SELECT count(*) INTO same_eui
  FROM lorawan_gateways
  WHERE eui = '0011223344556677';
  IF same_eui <> 2 THEN
    RAISE EXCEPTION 'expected duplicate EUIs to be accepted, found % rows', same_eui;
  END IF;
END $$;

-- Duplicate external_id must fail.
DO $$
BEGIN
  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
         source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('pb:000013:ttn:gw-1', '000013', 'ttn', 'gw-3', 52.0, 19.2,
         ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('c', 64), 'test attribution');
    RAISE EXCEPTION 'duplicate lorawan_gateways.external_id accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- Duplicate (net_id, tenant_id, gateway_id) must fail even with a new external_id.
DO $$
BEGIN
  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
         source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('pb:000013:ttn:gw-1b', '000013', 'ttn', 'gw-1', 52.0, 19.2,
         ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('d', 64), 'test attribution');
    RAISE EXCEPTION 'duplicate lorawan gateway identity accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- Lowercase net ID and malformed EUI must fail.
DO $$
BEGIN
  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, eui, latitude, longitude,
         geom, source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('pb:abcdef:ttn:gw-4', 'abcdef', 'ttn', 'gw-4', '0011223344556677',
         52.0, 19.2, ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('e', 64), 'test attribution');
    RAISE EXCEPTION 'lowercase lorawan net_id accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, eui, latitude, longitude,
         geom, source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('pb:000013:ttn:gw-5', '000013', 'ttn', 'gw-5', '001122334455667g',
         52.0, 19.2, ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('f', 64), 'test attribution');
    RAISE EXCEPTION 'malformed lorawan EUI accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- Out-of-range coordinates and a zero antenna count must fail.
DO $$
BEGIN
  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
         source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('pb:000013:ttn:gw-6', '000013', 'ttn', 'gw-6', 91.0, 19.2,
         ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('1', 64), 'test attribution');
    RAISE EXCEPTION 'out-of-range lorawan latitude accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
         source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('pb:000013:ttn:gw-6b', '000013', 'ttn', 'gw-6b', 52.0, 181.0,
         ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('4', 64), 'test attribution');
    RAISE EXCEPTION 'out-of-range lorawan longitude accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
         antenna_count, source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('pb:000013:ttn:gw-7', '000013', 'ttn', 'gw-7', 52.0, 19.2,
         ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         0, '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('2', 64), 'test attribution');
    RAISE EXCEPTION 'zero lorawan antenna_count accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- The external_id must carry the Packet Broker prefix.
DO $$
BEGIN
  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
         source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('ttn:gw-8', '000013', 'ttn', 'gw-8', 52.0, 19.2,
         ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('3', 64), 'test attribution');
    RAISE EXCEPTION 'lorawan external_id without pb: prefix accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO lorawan_gateways
        (external_id, net_id, tenant_id, gateway_id, latitude, longitude, geom,
         source_updated_at, first_seen_at, last_synced_at,
         raw, raw_hash, attribution)
    VALUES
        ('xxpb:000013:ttn:gw-8b', '000013', 'ttn', 'gw-8b', 52.0, 19.2,
         ST_SetSRID(ST_MakePoint(19.2, 52.0), 4326)::geography,
         '2026-12-04T00:00:00Z', '2026-12-04T00:00:00Z',
         '2026-12-04T00:00:00Z', '{}'::jsonb, repeat('6', 64), 'test attribution');
    RAISE EXCEPTION 'lorawan external_id with embedded pb: accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

ROLLBACK;
