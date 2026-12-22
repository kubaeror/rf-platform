\set ON_ERROR_STOP on

-- Behavioral checks for the station key-collision rules, the state-history
-- triggers, and the amateur-network/maritime/Atlas/derived-BTS write-isolation
-- contract.
-- Runs inside a transaction that is always rolled back, so no test rows remain.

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

-- NOAA SWPC: observation identity, quality labels, scales ranges, alert
-- identity, grid shape/length, and feed-state primary key.
INSERT INTO space_weather_observations
    (source_key, product, component, valid_at, value, unit, quality, issued_at)
VALUES
    ('NOAA_SWPC', 'kp_3h', '', '2026-12-04T06:00:00Z', 3.33, 'unitless',
     'observed', '2026-12-04T06:00:00Z');

DO $$
BEGIN
  BEGIN
    INSERT INTO space_weather_observations
        (source_key, product, component, valid_at, value, unit, quality)
    VALUES
        ('NOAA_SWPC', 'kp_3h', '', '2026-12-04T06:00:00Z', 3.33, 'unitless',
         'observed');
    RAISE EXCEPTION 'duplicate space weather observation accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO space_weather_observations
        (source_key, product, component, valid_at, value, unit, quality)
    VALUES
        ('NOAA_SWPC', 'kp_3h', 'bad', '2026-12-04T09:00:00Z', 1.0,
         'unitless', 'unknown');
    RAISE EXCEPTION 'unknown space weather quality label accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

INSERT INTO space_weather_scales
    (source_key, valid_on, issued_at, lead_day, r_scale, r_text, r_minor_prob,
     r_major_prob, s_scale, s_text, s_prob, g_scale, g_text)
VALUES
    ('NOAA_SWPC', '2026-12-04', '2026-12-04T09:30:00Z', 0, 0, 'none', 5, 1,
     0, 'none', 1, 1, 'minor');

DO $$
BEGIN
  BEGIN
    INSERT INTO space_weather_scales
        (source_key, valid_on, lead_day, r_scale)
    VALUES ('NOAA_SWPC', '2026-12-04', 0, 0);
    RAISE EXCEPTION 'duplicate space weather scale accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO space_weather_scales
        (source_key, valid_on, lead_day, r_scale)
    VALUES ('NOAA_SWPC', '2026-12-05', 1, 6);
    RAISE EXCEPTION 'out-of-range R scale accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

INSERT INTO space_weather_alerts
    (source_key, product_id, issue_datetime, message_code, serial_number, message)
VALUES
    ('NOAA_SWPC', 'K04W', '2026-12-04T04:30:03Z', 'WARK04', '5460',
     'WARNING: Geomagnetic K-index of 4 expected');

DO $$
BEGIN
  BEGIN
    INSERT INTO space_weather_alerts
        (source_key, product_id, issue_datetime, message)
    VALUES
        ('NOAA_SWPC', 'K04W', '2026-12-04T04:30:03Z', 'duplicate');
    RAISE EXCEPTION 'duplicate space weather alert accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

INSERT INTO space_weather_grids
    (source_key, product, valid_at, lat_min, lat_max, lon_min, lon_max,
     lat_step, lon_step, rows, cols, grid_order, values, unit, quality,
     bbox_max, bbox_mean, raw_sha256)
VALUES
    ('NOAA_SWPC', 'drap_haf_1db', '2026-12-04T09:31:00Z', 49, 55, 14, 24,
     2, 4, 2, 2, 'lat_desc_lon_asc', ARRAY[0.0, 0.0, 1.1, 1.1]::real[],
     'MHz', 'predicted', 1.1, 0.55, repeat('a', 64));

DO $$
BEGIN
  BEGIN
    INSERT INTO space_weather_grids
        (source_key, product, valid_at, lat_min, lat_max, lon_min, lon_max,
         lat_step, lon_step, rows, cols, grid_order, values, unit)
    VALUES
        ('NOAA_SWPC', 'drap_haf_bad_length', '2026-12-04T09:31:00Z', 49, 55,
         14, 24, 2, 4, 2, 3, 'lat_desc_lon_asc',
         ARRAY[0.0, 0.0, 1.1, 1.1]::real[], 'MHz');
    RAISE EXCEPTION 'grid with mismatched values length accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO space_weather_grids
        (source_key, product, valid_at, lat_min, lat_max, lon_min, lon_max,
         lat_step, lon_step, rows, cols, grid_order, values, unit)
    VALUES
        ('NOAA_SWPC', 'drap_haf_bad_bounds', '2026-12-04T09:31:00Z', 49, 95,
         14, 24, 2, 4, 2, 2, 'lat_desc_lon_asc',
         ARRAY[0.0, 0.0, 1.1, 1.1]::real[], 'MHz');
    RAISE EXCEPTION 'grid with out-of-range latitude accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

INSERT INTO space_weather_feed_state
    (source_key, product, last_success_at, last_attempt_at, last_valid_at,
     expected_interval_secs, stale_after_secs)
VALUES
    ('NOAA_SWPC', 'kp_3h', '2026-12-04T09:30:00Z', '2026-12-04T09:30:00Z',
     '2026-12-04T06:00:00Z', 900, 1800);

DO $$
BEGIN
  BEGIN
    INSERT INTO space_weather_feed_state
        (source_key, product, expected_interval_secs, stale_after_secs)
    VALUES ('NOAA_SWPC', 'kp_3h', 900, 1800);
    RAISE EXCEPTION 'duplicate space weather feed state accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO space_weather_feed_state
        (source_key, product, expected_interval_secs, stale_after_secs)
    VALUES ('NOAA_SWPC', 'bad_interval', 0, 1800);
    RAISE EXCEPTION 'zero space weather expected interval accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- GIOŚ environment tables: station identity, coordinate/precision pairing,
-- current-value identity, and quality labels. Use sentinel IDs and variables so
-- this script is safe to run against a database that already contains real
-- GIOŚ station 52 and current AQI rows.
DO $$
DECLARE
  v_station_id uuid;
  remaining int;
BEGIN
  INSERT INTO env_stations
      (source_key, external_id, station_kind, name, city, voivodeship,
       location, location_precision, metadata, license, attribution, raw)
  VALUES
      ('GIOS', 'check-constraints-gios-station', 'AIR_QUALITY',
       'Check constraints station', 'Legnica', 'DOLNOŚLĄSKIE',
       ST_SetSRID(ST_MakePoint(16.180513, 51.204503), 4326)::geography,
       'EXACT', '{"station_code":"DsLegAlRzecz"}'::jsonb, 'CC BY 4.0',
       'Źródło danych: GIOŚ - EKOINFONET', '{}'::jsonb)
  RETURNING id INTO v_station_id;

  -- A station without a usable point is stored only as UNKNOWN precision.
  INSERT INTO env_stations
      (source_key, external_id, station_kind, name, location_precision)
  VALUES
      ('GIOS', 'check-constraints-gios-unlocated', 'AIR_QUALITY',
       'Unlocated station', 'UNKNOWN');

  BEGIN
    INSERT INTO env_stations
        (source_key, external_id, station_kind, name, location_precision)
    VALUES
        ('GIOS', 'check-constraints-gios-station', 'AIR_QUALITY',
         'Duplicate station', 'UNKNOWN');
    RAISE EXCEPTION 'duplicate env station identity accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_stations
        (source_key, external_id, station_kind, name, location_precision)
    VALUES
        ('GIOS', 'check-constraints-gios-bad-kind', 'WEATHER',
         'Bad kind', 'UNKNOWN');
    RAISE EXCEPTION 'invalid env station kind accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_stations
        (source_key, external_id, station_kind, name, location_precision)
    VALUES
        ('GIOS', 'check-constraints-gios-bad-location', 'AIR_QUALITY',
         'Bad location', 'EXACT');
    RAISE EXCEPTION 'EXACT precision without a location accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_stations
        (source_key, external_id, station_kind, name, location,
         location_precision)
    VALUES
        ('GIOS', 'check-constraints-gios-unknown-with-location',
         'AIR_QUALITY', 'Unknown precision with a location',
         ST_SetSRID(ST_MakePoint(16.180513, 51.204503), 4326)::geography,
         'UNKNOWN');
    RAISE EXCEPTION 'UNKNOWN precision with a location accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_stations
        (source_key, external_id, station_kind, name, location_precision)
    VALUES
        ('GIOS', '', 'AIR_QUALITY', 'Empty external id', 'UNKNOWN');
    RAISE EXCEPTION 'empty env station external_id accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_stations
        (source_key, external_id, station_kind, name, location_precision,
         first_seen_at, last_seen_at)
    VALUES
        ('GIOS', 'check-constraints-gios-time-travel', 'AIR_QUALITY',
         'Bad seen window', 'UNKNOWN',
         '2026-12-04T10:00:00Z', '2026-12-04T09:00:00Z');
    RAISE EXCEPTION 'last_seen_at before first_seen_at accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_stations
        (source_key, external_id, station_kind, name, location_precision)
    VALUES
        ('MISSING_SOURCE', 'check-constraints-missing-source', 'AIR_QUALITY',
         'Bad source', 'UNKNOWN');
    RAISE EXCEPTION 'unknown env source key accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  INSERT INTO env_current
      (station_id, variable, value, unit, observed_at, quality, detail, raw)
  VALUES
      (v_station_id, 'check_aqi', 1, 'index', '2026-12-04T09:20:23Z', 'OK',
       '{"category":"Dobry","critical":"PYL"}'::jsonb, '{}'::jsonb);

  BEGIN
    INSERT INTO env_current
        (station_id, variable, value, unit, quality)
    VALUES (v_station_id, 'check_aqi', 2, 'index', 'OK');
    RAISE EXCEPTION 'duplicate env current variable accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_current
        (station_id, variable, value, unit, quality)
    VALUES (v_station_id, 'check_aqi_pm10', NULL, 'index', 'UNKNOWN');
    RAISE EXCEPTION 'unknown env current quality label accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_current (station_id, variable, value, unit, quality)
    VALUES (v_station_id, '', NULL, 'index', 'MISSING');
    RAISE EXCEPTION 'empty env current variable accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_current (station_id, variable, value, unit, quality)
    VALUES (v_station_id, 'check_aqi_so2', NULL, '', 'MISSING');
    RAISE EXCEPTION 'empty env current unit accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO env_current (station_id, variable, value, unit, quality)
    VALUES (gen_random_uuid(), 'check_aqi_no2', NULL, 'index', 'MISSING');
    RAISE EXCEPTION 'env current row without a station accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  -- A missing sub-index is stored as a null value with quality MISSING.
  INSERT INTO env_current (station_id, variable, value, unit, quality)
  VALUES (v_station_id, 'check_aqi_no2', NULL, 'index', 'MISSING');

  IF NOT EXISTS (
      SELECT 1
      FROM env_current
      WHERE station_id = v_station_id
        AND variable = 'check_aqi_no2'
        AND value IS NULL
        AND quality = 'MISSING'
  ) THEN
    RAISE EXCEPTION 'expected a null MISSING sub-index row';
  END IF;

  IF NOT EXISTS (
      SELECT 1
      FROM env_current
      WHERE station_id = v_station_id
        AND variable = 'check_aqi'
        AND quality = 'OK'
  ) THEN
    RAISE EXCEPTION 'expected the inserted env current row';
  END IF;

  DELETE FROM env_stations WHERE id = v_station_id;

  SELECT count(*) INTO remaining
  FROM env_current
  WHERE station_id = v_station_id;
  IF remaining <> 0 THEN
    RAISE EXCEPTION 'env_current rows must cascade with the station';
  END IF;
END $$;

-- UKE broadcast tables: source/site identity, block-layer uniqueness,
-- permit status, 36-value radiation patterns, history dedupe, and the no-write
-- contract for the UKE regulatory tables.
DO $$
DECLARE
  v_network_id bigint;
  v_multiplex_id bigint;
  v_site_id bigint;
  v_transmitter_id bigint;
  v_pattern jsonb := (SELECT jsonb_agg(0) FROM generate_series(1, 36));
  v_stations_before bigint;
  v_network_sites_before bigint;
BEGIN
  SELECT count(*) INTO v_stations_before FROM stations;
  SELECT count(*) INTO v_network_sites_before FROM network_sites;

  INSERT INTO broadcast_networks
      (source_key, network_key, label, operator, scope, is_experimental)
  VALUES
      ('UKE_DAB', 'dab:check-constraints-muxr3', 'MUXR3', 'Polskie Radio',
       'national', false)
  RETURNING id INTO v_network_id;

  IF NOT EXISTS (
      SELECT 1
      FROM broadcast_networks
      WHERE id = v_network_id
        AND standard = 'DAB'
        AND NOT is_experimental
  ) THEN
    RAISE EXCEPTION 'expected the default DAB network standard and flags';
  END IF;

  BEGIN
    INSERT INTO broadcast_networks (source_key, network_key, label, scope)
    VALUES ('UKE_DAB', 'dab:check-constraints-muxr3', 'Duplicate MUXR3', 'national');
    RAISE EXCEPTION 'duplicate broadcast network accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_networks (source_key, network_key, label, scope)
    VALUES ('UKE_DAB', 'dab:check-bad-scope', 'Bad scope', 'continental');
    RAISE EXCEPTION 'invalid broadcast network scope accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_networks (source_key, network_key, label, scope)
    VALUES ('UKE_DAB', 'dab:check-empty-label', '', 'national');
    RAISE EXCEPTION 'empty broadcast network label accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_networks
        (source_key, network_key, label, standard, scope)
    VALUES
        ('UKE_DVB', 'dvb:check-bad-standard', 'Bad standard', 'ATSC',
         'national');
    RAISE EXCEPTION 'unknown broadcast network standard accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_networks
        (source_key, network_key, label, scope, first_seen, last_seen)
    VALUES
        ('UKE_DAB', 'dab:check-time-travel', 'Time travel', 'national',
         '2026-12-05T10:00:00Z', '2026-12-05T09:00:00Z');
    RAISE EXCEPTION 'network last_seen before first_seen accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_networks (source_key, network_key, label, scope)
    VALUES
        ('MISSING_SOURCE', 'dab:check-constraints-missing-source',
         'Missing source', 'national');
    RAISE EXCEPTION 'unknown broadcast network source accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  INSERT INTO broadcast_multiplexes
      (network_id, source_key, mux_key, block_or_channel, frequency_hz,
       region_label, valid_from, valid_to, status)
  VALUES
      (v_network_id, 'UKE_DAB', 'dab:check-constraints-muxr3:6a', '6A',
       181936000, 'Mazowieckie', '2026-01-01', '2027-12-31', 'active')
  RETURNING id INTO v_multiplex_id;

  IF NOT EXISTS (
      SELECT 1
      FROM broadcast_multiplexes
      WHERE id = v_multiplex_id
        AND bandwidth_hz = 1536000
        AND official_ensemble_id IS NULL
  ) THEN
    RAISE EXCEPTION 'expected the default DAB bandwidth and a null official EId';
  END IF;

  BEGIN
    INSERT INTO broadcast_multiplexes
        (network_id, source_key, mux_key, block_or_channel, frequency_hz, status)
    VALUES
        (v_network_id, 'UKE_DAB', 'dab:check-constraints-muxr3:6a', '6A',
         181936000, 'active');
    RAISE EXCEPTION 'duplicate broadcast multiplex accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_multiplexes
        (network_id, source_key, mux_key, block_or_channel, frequency_hz, status)
    VALUES
        (v_network_id, 'UKE_DAB', 'dab:muxr3:bad-freq', '6B', 0, 'active');
    RAISE EXCEPTION 'non-positive multiplex frequency accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_multiplexes
        (network_id, source_key, mux_key, block_or_channel, frequency_hz,
         bandwidth_hz, status)
    VALUES
        (v_network_id, 'UKE_DAB', 'dab:muxr3:bad-bw', '6B', 181936000, 0,
         'active');
    RAISE EXCEPTION 'non-positive multiplex bandwidth accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_multiplexes
        (network_id, source_key, mux_key, block_or_channel, frequency_hz, status)
    VALUES
        (v_network_id, 'UKE_DAB', 'dab:muxr3:bad-status', '6B', 181936000,
         'unknown');
    RAISE EXCEPTION 'invalid multiplex status accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_multiplexes
        (network_id, source_key, mux_key, block_or_channel, frequency_hz,
         valid_from, valid_to, status)
    VALUES
        (v_network_id, 'UKE_DAB', 'dab:muxr3:bad-window', '6B', 181936000,
         '2027-01-01', '2026-01-01', 'active');
    RAISE EXCEPTION 'reversed multiplex validity window accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_multiplexes
        (network_id, source_key, mux_key, block_or_channel, frequency_hz,
         official_ensemble_id, status)
    VALUES
        (v_network_id, 'UKE_DAB', 'dab:muxr3:bad-eid', '6B', 181936000, -1,
         'active');
    RAISE EXCEPTION 'negative official ensemble id accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_multiplexes
        (network_id, source_key, mux_key, block_or_channel, frequency_hz, status)
    VALUES
        (v_network_id, 'MISSING_SOURCE',
         'dab:check-constraints-missing-source', '6B', 181936000, 'active');
    RAISE EXCEPTION 'unknown multiplex source accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  INSERT INTO broadcast_sites
      (source_key, external_id, name, location, voivodeship, city, address,
       site_type, height_amsl_m)
  VALUES
      ('UKE_DAB', 'check-constraints-uke-dab-site',
       'Ciechanów ul. Monte Cassino',
       ST_SetSRID(ST_MakePoint(20.580, 52.872), 4326)::geography,
       'MAZOWIECKIE', 'Ciechanów', 'Al. Monte Cassino 1', 'SLR', 357)
  RETURNING id INTO v_site_id;

  BEGIN
    INSERT INTO broadcast_sites
        (source_key, external_id, name, site_type)
    VALUES
        ('UKE_DAB', 'check-constraints-uke-dab-site', 'Duplicate site',
         'SLR');
    RAISE EXCEPTION 'duplicate broadcast site identity accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_sites
        (source_key, external_id, name, site_type)
    VALUES
        ('UKE_DAB', '2958002', 'Bad site type', 'MAST');
    RAISE EXCEPTION 'invalid broadcast site type accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_sites
        (source_key, external_id, name, height_amsl_m)
    VALUES
        ('UKE_DAB', '2958003', 'Bad height', -1001);
    RAISE EXCEPTION 'out-of-range broadcast site height accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_sites (source_key, external_id, name)
    VALUES
        ('MISSING_SOURCE', 'check-constraints-missing-source',
         'Missing source');
    RAISE EXCEPTION 'unknown broadcast site source accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  INSERT INTO broadcast_transmitters
      (multiplex_id, site_id, source_key, decision_number, decision_date,
       permit_status, is_experimental, is_current, erp_watts, erp_dbw,
       antenna_height_agl_m, site_height_amsl_m, polarization, antenna_type,
       antenna_configuration, radiation_pattern, system, valid_from, valid_to,
       row_hash)
  VALUES
      (v_multiplex_id, v_site_id, 'UKE_DAB',
       'check-constraints-decision', '2023-12-20', 'Pozwolenie', false, true,
       8400, 39.24, 120, 357, 'V', 'DAB-1A / (1x1)', '(1x1)', v_pattern,
       'T-DAB', '2023-12-20', '2027-12-31', repeat('a', 64))
  RETURNING id INTO v_transmitter_id;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         system, row_hash)
    VALUES
        (v_multiplex_id, v_site_id, 'UKE_DAB',
         'check-constraints-decision', 'Pozwolenie', 'T-DAB',
         repeat('a', 64));
    RAISE EXCEPTION 'duplicate transmitter row hash accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         polarization, system, row_hash)
    VALUES
        (v_multiplex_id, v_site_id, 'UKE_DAB', 'bad-pol', 'Pozwolenie', 'X',
         'T-DAB', repeat('b', 64));
    RAISE EXCEPTION 'invalid transmitter polarization accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         system, row_hash)
    VALUES
        (v_multiplex_id, v_site_id, 'UKE_DAB', 'bad-system', 'Pozwolenie',
         'ATSC', repeat('c', 64));
    RAISE EXCEPTION 'unknown transmitter system accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         radiation_pattern, system, row_hash)
    VALUES
        (v_multiplex_id, v_site_id, 'UKE_DAB', 'bad-pattern', 'Pozwolenie',
         jsonb_build_array(1, 2, 3), 'T-DAB', repeat('d', 64));
    RAISE EXCEPTION 'short radiation pattern accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         erp_watts, system, row_hash)
    VALUES
        (v_multiplex_id, v_site_id, 'UKE_DAB', 'bad-erp', 'Pozwolenie', -1,
         'T-DAB', repeat('e', 64));
    RAISE EXCEPTION 'negative transmitter ERP accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         valid_from, valid_to, system, row_hash)
    VALUES
        (v_multiplex_id, v_site_id, 'UKE_DAB', 'bad-window', 'Pozwolenie',
         '2027-01-01', '2026-01-01', 'T-DAB', repeat('f', 64));
    RAISE EXCEPTION 'reversed transmitter validity window accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         system, row_hash)
    VALUES
        (999999999, v_site_id, 'UKE_DAB', 'missing-mux', 'Pozwolenie',
         'T-DAB', repeat('1', 64));
    RAISE EXCEPTION 'transmitter without a multiplex accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitters
        (multiplex_id, site_id, source_key, decision_number, permit_status,
         system, row_hash)
    VALUES
        (v_multiplex_id, v_site_id, 'MISSING_SOURCE',
         'check-constraints-missing-source', 'Pozwolenie', 'T-DAB',
         repeat('9', 64));
    RAISE EXCEPTION 'unknown transmitter source accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  INSERT INTO broadcast_transmitter_history
      (transmitter_id, observed_at, decision_number, decision_date, valid_from,
       valid_to, permit_status, erp_watts, antenna_height_agl_m, polarization,
       radiation_pattern, row_hash)
  VALUES
      (v_transmitter_id, '2026-12-05T00:00:00Z', 'check-constraints-decision',
       '2023-12-20', '2023-12-20', '2027-12-31', 'Pozwolenie', 8400, 120, 'V',
       v_pattern, repeat('b', 64));

  BEGIN
    INSERT INTO broadcast_transmitter_history
        (transmitter_id, observed_at, row_hash)
    VALUES
        (v_transmitter_id, '2026-12-05T00:00:00Z', repeat('b', 64));
    RAISE EXCEPTION 'duplicate transmitter history row accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitter_history
        (transmitter_id, observed_at, polarization, row_hash)
    VALUES
        (v_transmitter_id, '2026-12-05T01:00:00Z', 'X', repeat('c', 64));
    RAISE EXCEPTION 'invalid history polarization accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO broadcast_transmitter_history
        (transmitter_id, observed_at, radiation_pattern, row_hash)
    VALUES
        (v_transmitter_id, '2026-12-05T01:00:00Z', jsonb_build_array(1, 2),
         repeat('d', 64));
    RAISE EXCEPTION 'short history radiation pattern accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  IF (SELECT count(*) FROM stations) <> v_stations_before THEN
    RAISE EXCEPTION 'broadcast writes changed the UKE stations count';
  END IF;

  IF (SELECT count(*) FROM network_sites) <> v_network_sites_before THEN
    RAISE EXCEPTION 'broadcast writes changed the UKE network_sites count';
  END IF;

  DELETE FROM broadcast_transmitters WHERE id = v_transmitter_id;

  IF EXISTS (
      SELECT 1
      FROM broadcast_transmitter_history
      WHERE transmitter_id = v_transmitter_id
  ) THEN
    RAISE EXCEPTION 'transmitter history must cascade with the transmitter';
  END IF;
END $$;

-- Amateur catalog: identity, range checks, opt-outs, and isolation from the
-- regulatory/broadcast tables.
DO $$
DECLARE
  v_stations_before bigint;
  v_network_sites_before bigint;
  v_broadcast_networks_before bigint;
  v_broadcast_transmitters_before bigint;
BEGIN
  SELECT count(*) INTO v_stations_before FROM stations;
  SELECT count(*) INTO v_network_sites_before FROM network_sites;
  SELECT count(*) INTO v_broadcast_networks_before FROM broadcast_networks;
  SELECT count(*) INTO v_broadcast_transmitters_before
  FROM broadcast_transmitters;

  INSERT INTO amateur_talkgroups
      (network_id, tgid, name, source_key, external_id)
  VALUES
      ('BRANDMEISTER', 260, 'Poland', 'BRANDMEISTER_TALKGROUPS', '260');

  BEGIN
    INSERT INTO amateur_talkgroups
        (network_id, tgid, name, source_key, external_id)
    VALUES
        ('BRANDMEISTER', 260, 'Duplicate', 'BRANDMEISTER_TALKGROUPS', '260');
    RAISE EXCEPTION 'duplicate amateur talkgroup accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO amateur_talkgroups
        (network_id, tgid, name, source_key, external_id)
    VALUES
        ('BRANDMEISTER', 0, 'Bad TGID', 'BRANDMEISTER_TALKGROUPS', '0');
    RAISE EXCEPTION 'non-positive amateur talkgroup ID accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO amateur_talkgroups
        (network_id, tgid, name, source_key, external_id)
    VALUES
        ('MISSING_NETWORK', 2600, 'Missing network', 'BRANDMEISTER_TALKGROUPS',
         '2600');
    RAISE EXCEPTION 'amateur talkgroup without a network accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  INSERT INTO amateur_nodes
      (network_id, external_id, callsign, modes, source_key, confidence)
  VALUES
      ('PZK', 'check-node', 'SP0TEST', ARRAY['DMR'], 'PZK', 'HIGH');

  BEGIN
    INSERT INTO amateur_nodes
        (network_id, external_id, callsign, modes, source_key, confidence)
    VALUES
        ('PZK', 'check-node', 'SP0TEST', ARRAY['DMR'], 'PZK', 'HIGH');
    RAISE EXCEPTION 'duplicate amateur node accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO amateur_nodes
        (network_id, external_id, status, source_key, confidence)
    VALUES
        ('PZK', 'check-bad-status', 'transmitting', 'PZK', 'HIGH');
    RAISE EXCEPTION 'unknown amateur node status accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO amateur_nodes
        (network_id, external_id, freq_hz, source_key, confidence)
    VALUES
        ('PZK', 'check-bad-freq', 0, 'PZK', 'HIGH');
    RAISE EXCEPTION 'non-positive amateur node frequency accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO amateur_reflectors
        (network_id, external_id, port, source_key)
    VALUES
        ('M17', 'M17-TEST', 70000, 'M17');
    RAISE EXCEPTION 'invalid amateur reflector port accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO amateur_networks
        (network_id, name, mode, source_key, auth_mode)
    VALUES
        ('CHECK_BAD_AUTH', 'Bad auth', 'M17', 'M17', 'NOPE');
    RAISE EXCEPTION 'unknown amateur network auth mode accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO amateur_optouts (network_id, external_id, reason)
  VALUES ('PZK', 'check-node', 'test opt-out');

  BEGIN
    INSERT INTO amateur_optouts (network_id, external_id, reason)
    VALUES ('PZK', 'check-node', 'duplicate opt-out');
    RAISE EXCEPTION 'duplicate amateur opt-out accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  IF (SELECT count(*) FROM stations) <> v_stations_before THEN
    RAISE EXCEPTION 'amateur writes changed the UKE stations count';
  END IF;
  IF (SELECT count(*) FROM network_sites) <> v_network_sites_before THEN
    RAISE EXCEPTION 'amateur writes changed the UKE network_sites count';
  END IF;
  IF (SELECT count(*) FROM broadcast_networks) <> v_broadcast_networks_before THEN
    RAISE EXCEPTION 'amateur writes changed the broadcast_networks count';
  END IF;
  IF (SELECT count(*) FROM broadcast_transmitters)
     <> v_broadcast_transmitters_before THEN
    RAISE EXCEPTION 'amateur writes changed the broadcast_transmitters count';
  END IF;
END $$;

-- Maritime catalog: identity, geometry typmods, provenance, and isolation from
-- the UKE, C11, and C8a tables.
DO $$
DECLARE
  v_stations_before bigint;
  v_network_sites_before bigint;
  v_broadcast_networks_before bigint;
  v_broadcast_transmitters_before bigint;
  v_amateur_networks_before bigint;
  v_amateur_nodes_before bigint;
BEGIN
  SELECT count(*) INTO v_stations_before FROM stations;
  SELECT count(*) INTO v_network_sites_before FROM network_sites;
  SELECT count(*) INTO v_broadcast_networks_before FROM broadcast_networks;
  SELECT count(*) INTO v_broadcast_transmitters_before
  FROM broadcast_transmitters;
  SELECT count(*) INTO v_amateur_networks_before FROM amateur_networks;
  SELECT count(*) INTO v_amateur_nodes_before FROM amateur_nodes;

  INSERT INTO external_maritime_features
      (source, dataset, external_id, feature_type, name, geom, license,
       attribution, source_url)
  VALUES
      ('SIPAM', 'a_view_port', 'check-port', 'PORT', 'Check port',
       ST_SetSRID(ST_MakePoint(18.65, 54.35), 4326), 'CC BY 3.0 PL',
       'Check attribution', 'https://example.test/sipam');

  BEGIN
    INSERT INTO external_maritime_features
        (source, dataset, external_id, feature_type, license, attribution,
         source_url)
    VALUES
        ('SIPAM', 'a_view_port', 'check-port', 'PORT', 'CC BY 3.0 PL',
         'Check attribution', 'https://example.test/sipam');
    RAISE EXCEPTION 'duplicate maritime feature accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO external_maritime_features
        (source, dataset, external_id, feature_type, confidence, license,
         attribution, source_url)
    VALUES
        ('SIPAM', 'a_view_port', 'check-bad-confidence', 'PORT', 'CERTAIN',
         'CC BY 3.0 PL', 'Check attribution', 'https://example.test/sipam');
    RAISE EXCEPTION 'unknown maritime confidence accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO external_bathymetry_contours
      (dataset_version, external_id, elevation_m, geom, license, attribution,
       source_url)
  VALUES
      ('DTM_2024', 'check-contour', 50,
       ST_GeomFromText('LINESTRING(18.0 54.0, 18.1 54.1)', 4326),
       'CC BY 4.0', 'Check bathymetry attribution',
       'https://example.test/bathymetry');

  BEGIN
    INSERT INTO external_bathymetry_contours
        (dataset_version, external_id, elevation_m, geom, license, attribution,
         source_url)
    VALUES
        ('DTM_2024', 'check-contour', 50,
         ST_GeomFromText('LINESTRING(18.0 54.0, 18.1 54.1)', 4326),
         'CC BY 4.0', 'Check bathymetry attribution',
         'https://example.test/bathymetry');
    RAISE EXCEPTION 'duplicate bathymetry contour accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO external_bathymetry_contours
        (dataset_version, external_id, elevation_m, geom, license, attribution,
         source_url)
    VALUES
        ('DTM_2024', 'check-contour-point', 50,
         ST_SetSRID(ST_MakePoint(18.0, 54.0), 4326),
         'CC BY 4.0', 'Check bathymetry attribution',
         'https://example.test/bathymetry');
    RAISE EXCEPTION 'point bathymetry geometry accepted';
  EXCEPTION WHEN invalid_parameter_value THEN
    NULL;
  END;

  INSERT INTO external_seabed_habitats
      (dataset_version, external_id, eunis2019_code, geom, license, attribution,
       source_url)
  VALUES
      ('EUSeaMap_2025', 'check-habitat', 'MB33',
       ST_Multi(ST_GeomFromText(
           'POLYGON((18.0 54.0, 18.2 54.0, 18.2 54.2, 18.0 54.2, 18.0 54.0))',
           4326)),
       'CC BY 4.0', 'Check habitat attribution', 'https://example.test/habitats');

  BEGIN
    INSERT INTO external_seabed_habitats
        (dataset_version, external_id, eunis2019_code, geom, license,
         attribution, source_url)
    VALUES
        ('EUSeaMap_2025', 'check-habitat', 'MB33',
         ST_Multi(ST_GeomFromText(
             'POLYGON((18.0 54.0, 18.2 54.0, 18.2 54.2, 18.0 54.2, 18.0 54.0))',
             4326)),
         'CC BY 4.0', 'Check habitat attribution',
         'https://example.test/habitats');
    RAISE EXCEPTION 'duplicate seabed habitat accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO external_seabed_habitats
        (dataset_version, external_id, eunis2019_code, geom, license,
         attribution, source_url, confidence)
    VALUES
        ('EUSeaMap_2025', 'check-bad-habitat-confidence', 'MB33',
         ST_Multi(ST_GeomFromText(
             'POLYGON((18.0 54.0, 18.2 54.0, 18.2 54.2, 18.0 54.2, 18.0 54.0))',
             4326)),
         'CC BY 4.0', 'Check habitat attribution',
         'https://example.test/habitats', 'CERTAIN');
    RAISE EXCEPTION 'unknown seabed habitat confidence accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  IF (SELECT count(*) FROM stations) <> v_stations_before THEN
    RAISE EXCEPTION 'maritime writes changed the UKE stations count';
  END IF;
  IF (SELECT count(*) FROM network_sites) <> v_network_sites_before THEN
    RAISE EXCEPTION 'maritime writes changed the UKE network_sites count';
  END IF;
  IF (SELECT count(*) FROM broadcast_networks) <> v_broadcast_networks_before THEN
    RAISE EXCEPTION 'maritime writes changed the broadcast_networks count';
  END IF;
  IF (SELECT count(*) FROM broadcast_transmitters)
     <> v_broadcast_transmitters_before THEN
    RAISE EXCEPTION 'maritime writes changed the broadcast_transmitters count';
  END IF;
  IF (SELECT count(*) FROM amateur_networks) <> v_amateur_networks_before THEN
    RAISE EXCEPTION 'maritime writes changed the amateur_networks count';
  END IF;
  IF (SELECT count(*) FROM amateur_nodes) <> v_amateur_nodes_before THEN
    RAISE EXCEPTION 'maritime writes changed the amateur_nodes count';
  END IF;
END $$;

-- Atlas probe catalog: identity, obfuscated precision, geometry typmod, and
-- isolation from the UKE, C11, C8a, and C12a tables.
DO $$
DECLARE
  v_stations_before bigint;
  v_network_sites_before bigint;
  v_broadcast_networks_before bigint;
  v_broadcast_multiplexes_before bigint;
  v_broadcast_sites_before bigint;
  v_broadcast_transmitters_before bigint;
  v_amateur_networks_before bigint;
  v_amateur_talkgroups_before bigint;
  v_amateur_nodes_before bigint;
  v_amateur_reflectors_before bigint;
  v_external_maritime_features_before bigint;
  v_external_bathymetry_contours_before bigint;
  v_external_seabed_habitats_before bigint;
BEGIN
  SELECT count(*) INTO v_stations_before FROM stations;
  SELECT count(*) INTO v_network_sites_before FROM network_sites;
  SELECT count(*) INTO v_broadcast_networks_before FROM broadcast_networks;
  SELECT count(*) INTO v_broadcast_multiplexes_before FROM broadcast_multiplexes;
  SELECT count(*) INTO v_broadcast_sites_before FROM broadcast_sites;
  SELECT count(*) INTO v_broadcast_transmitters_before
  FROM broadcast_transmitters;
  SELECT count(*) INTO v_amateur_networks_before FROM amateur_networks;
  SELECT count(*) INTO v_amateur_talkgroups_before FROM amateur_talkgroups;
  SELECT count(*) INTO v_amateur_nodes_before FROM amateur_nodes;
  SELECT count(*) INTO v_amateur_reflectors_before FROM amateur_reflectors;
  SELECT count(*) INTO v_external_maritime_features_before
  FROM external_maritime_features;
  SELECT count(*) INTO v_external_bathymetry_contours_before
  FROM external_bathymetry_contours;
  SELECT count(*) INTO v_external_seabed_habitats_before
  FROM external_seabed_habitats;

  INSERT INTO infra_atlas_probe
      (probe_id, status_id, status_name, country_code, asn_v4, asn_v6,
       is_anchor, is_public, description, tags_json, prefix_v4,
       prefix_v6, first_connected, last_connected, total_uptime, geom,
       fetched_at, last_seen_at)
  VALUES
      (9000000001, 1, 'connected', 'PL', 42643, NULL, true, true,
       'Check probe',
       '[{"name":"system-ipv4-works","slug":"system-ipv4-works"}]'::jsonb,
       '192.0.2.0/24', NULL,
       '2020-01-01T00:00:00Z', '2026-12-05T03:17:00Z', 123456789,
       ST_SetSRID(ST_MakePoint(20.0085, 50.0775), 4326),
       now(), now());

  IF (SELECT precision FROM infra_atlas_probe
      WHERE probe_id = 9000000001) <> 'obfuscated' THEN
    RAISE EXCEPTION 'Atlas probe precision did not default to obfuscated';
  END IF;

  IF NOT (SELECT active FROM infra_atlas_probe
      WHERE probe_id = 9000000001) THEN
    RAISE EXCEPTION 'Atlas probe active did not default to true';
  END IF;

  BEGIN
    INSERT INTO infra_atlas_probe
        (probe_id, status_name, geom)
    VALUES
        (9000000001, 'duplicate', ST_SetSRID(ST_MakePoint(20.0, 50.0), 4326));
    RAISE EXCEPTION 'duplicate Atlas probe id accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO infra_atlas_probe
        (probe_id, status_name, geom)
    VALUES
        (9000000002, 'line', ST_GeomFromText(
            'LINESTRING(20.0 50.0, 20.1 50.1)', 4326));
    RAISE EXCEPTION 'non-point Atlas probe geometry accepted';
  EXCEPTION WHEN invalid_parameter_value THEN
    NULL;
  END;

  BEGIN
    INSERT INTO infra_atlas_probe
        (probe_id, status_name, precision, geom)
    VALUES
        (9000000003, 'exact', 'exact',
         ST_SetSRID(ST_MakePoint(20.0, 50.0), 4326));
    RAISE EXCEPTION 'non-obfuscated Atlas probe precision accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- A probe without a usable point stays in the table and is never mapped.
  INSERT INTO infra_atlas_probe
      (probe_id, status_name, active)
  VALUES
      (9000000004, 'disconnected', false);

  IF NOT EXISTS (
      SELECT 1
      FROM infra_atlas_probe
      WHERE probe_id = 9000000004
        AND geom IS NULL
        AND NOT active
  ) THEN
    RAISE EXCEPTION 'Atlas probe without geometry was not kept';
  END IF;

  IF (SELECT count(*) FROM stations) <> v_stations_before THEN
    RAISE EXCEPTION 'Atlas writes changed the UKE stations count';
  END IF;
  IF (SELECT count(*) FROM network_sites) <> v_network_sites_before THEN
    RAISE EXCEPTION 'Atlas writes changed the UKE network_sites count';
  END IF;
  IF (SELECT count(*) FROM broadcast_networks)
     <> v_broadcast_networks_before THEN
    RAISE EXCEPTION 'Atlas writes changed the broadcast_networks count';
  END IF;
  IF (SELECT count(*) FROM broadcast_multiplexes)
     <> v_broadcast_multiplexes_before THEN
    RAISE EXCEPTION 'Atlas writes changed the broadcast_multiplexes count';
  END IF;
  IF (SELECT count(*) FROM broadcast_sites) <> v_broadcast_sites_before THEN
    RAISE EXCEPTION 'Atlas writes changed the broadcast_sites count';
  END IF;
  IF (SELECT count(*) FROM broadcast_transmitters)
     <> v_broadcast_transmitters_before THEN
    RAISE EXCEPTION 'Atlas writes changed the broadcast_transmitters count';
  END IF;
  IF (SELECT count(*) FROM amateur_networks) <> v_amateur_networks_before THEN
    RAISE EXCEPTION 'Atlas writes changed the amateur_networks count';
  END IF;
  IF (SELECT count(*) FROM amateur_talkgroups)
     <> v_amateur_talkgroups_before THEN
    RAISE EXCEPTION 'Atlas writes changed the amateur_talkgroups count';
  END IF;
  IF (SELECT count(*) FROM amateur_nodes) <> v_amateur_nodes_before THEN
    RAISE EXCEPTION 'Atlas writes changed the amateur_nodes count';
  END IF;
  IF (SELECT count(*) FROM amateur_reflectors)
     <> v_amateur_reflectors_before THEN
    RAISE EXCEPTION 'Atlas writes changed the amateur_reflectors count';
  END IF;
  IF (SELECT count(*) FROM external_maritime_features)
     <> v_external_maritime_features_before THEN
    RAISE EXCEPTION 'Atlas writes changed the external_maritime_features count';
  END IF;
  IF (SELECT count(*) FROM external_bathymetry_contours)
     <> v_external_bathymetry_contours_before THEN
    RAISE EXCEPTION 'Atlas writes changed the external_bathymetry_contours count';
  END IF;
  IF (SELECT count(*) FROM external_seabed_habitats)
     <> v_external_seabed_habitats_before THEN
    RAISE EXCEPTION 'Atlas writes changed the external_seabed_habitats count';
  END IF;
END $$;

-- OpenCelliD cell-site catalog: identity, defaults, geography typmod, null
-- location retention, and isolation from the UKE, C11, C8a, C12a, and C13a
-- tables.
DO $$
DECLARE
  v_stations_before bigint;
  v_network_sites_before bigint;
  v_broadcast_networks_before bigint;
  v_broadcast_multiplexes_before bigint;
  v_broadcast_sites_before bigint;
  v_broadcast_transmitters_before bigint;
  v_amateur_networks_before bigint;
  v_amateur_talkgroups_before bigint;
  v_amateur_nodes_before bigint;
  v_amateur_reflectors_before bigint;
  v_external_maritime_features_before bigint;
  v_external_bathymetry_contours_before bigint;
  v_external_seabed_habitats_before bigint;
  v_infra_atlas_probe_before bigint;
BEGIN
  SELECT count(*) INTO v_stations_before FROM stations;
  SELECT count(*) INTO v_network_sites_before FROM network_sites;
  SELECT count(*) INTO v_broadcast_networks_before FROM broadcast_networks;
  SELECT count(*) INTO v_broadcast_multiplexes_before FROM broadcast_multiplexes;
  SELECT count(*) INTO v_broadcast_sites_before FROM broadcast_sites;
  SELECT count(*) INTO v_broadcast_transmitters_before
  FROM broadcast_transmitters;
  SELECT count(*) INTO v_amateur_networks_before FROM amateur_networks;
  SELECT count(*) INTO v_amateur_talkgroups_before FROM amateur_talkgroups;
  SELECT count(*) INTO v_amateur_nodes_before FROM amateur_nodes;
  SELECT count(*) INTO v_amateur_reflectors_before FROM amateur_reflectors;
  SELECT count(*) INTO v_external_maritime_features_before
  FROM external_maritime_features;
  SELECT count(*) INTO v_external_bathymetry_contours_before
  FROM external_bathymetry_contours;
  SELECT count(*) INTO v_external_seabed_habitats_before
  FROM external_seabed_habitats;
  SELECT count(*) INTO v_infra_atlas_probe_before FROM infra_atlas_probe;

  INSERT INTO cell_sites
      (source_key, external_id, radio, mcc, mnc, lac, cid, pci_psc,
       location, range_m, samples, first_seen_at, updated_at, fetched_at,
       license, attribution, raw)
  VALUES
      ('OPENCELLID', 'LTE:260:1:100:200:1', 'LTE', 260, 1, 100, 200, 1,
       ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
       1500, 42, '2025-01-01T00:00:00Z', '2026-12-05T03:15:00Z', now(),
       'CC BY-SA 4.0',
       'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.',
       '{"radio":"LTE"}'::jsonb);

  IF NOT (SELECT active FROM cell_sites
      WHERE external_id = 'LTE:260:1:100:200:1') THEN
    RAISE EXCEPTION 'cell-site active did not default to true';
  END IF;

  INSERT INTO cell_sites
      (source_key, external_id, radio, mcc, fetched_at, license, attribution)
  VALUES
      ('OPENCELLID', 'GSM:260:2:300:400', 'GSM', 260, now(),
       'CC BY-SA 4.0', 'Cell tower data from OpenCellID');

  IF NOT EXISTS (
      SELECT 1
      FROM cell_sites
      WHERE external_id = 'GSM:260:2:300:400'
        AND location IS NULL
        AND raw = '{}'::jsonb
        AND active
  ) THEN
    RAISE EXCEPTION 'cell site without geometry was not kept with defaults';
  END IF;

  BEGIN
    INSERT INTO cell_sites
        (source_key, external_id, radio, mcc, fetched_at, license, attribution)
    VALUES
        ('OPENCELLID', 'LTE:260:1:100:200:1', 'LTE', 260, now(),
         'CC BY-SA 4.0', 'Cell tower data from OpenCellID');
    RAISE EXCEPTION 'duplicate cell-site source/external id accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO cell_sites
        (source_key, external_id, radio, mcc, location, fetched_at, license,
         attribution)
    VALUES
        ('OPENCELLID', 'LTE:260:1:100:200:2', 'LTE', 260,
         ST_GeomFromText('LINESTRING(20.0 50.0, 20.1 50.1)', 4326)::geography,
         now(), 'CC BY-SA 4.0', 'Cell tower data from OpenCellID');
    RAISE EXCEPTION 'non-point cell-site geography accepted';
  EXCEPTION WHEN invalid_parameter_value THEN
    NULL;
  END;

  IF (SELECT count(*) FROM stations) <> v_stations_before THEN
    RAISE EXCEPTION 'cell-site writes changed the UKE stations count';
  END IF;
  IF (SELECT count(*) FROM network_sites) <> v_network_sites_before THEN
    RAISE EXCEPTION 'cell-site writes changed the UKE network_sites count';
  END IF;
  IF (SELECT count(*) FROM broadcast_networks)
     <> v_broadcast_networks_before THEN
    RAISE EXCEPTION 'cell-site writes changed the broadcast_networks count';
  END IF;
  IF (SELECT count(*) FROM broadcast_multiplexes)
     <> v_broadcast_multiplexes_before THEN
    RAISE EXCEPTION 'cell-site writes changed the broadcast_multiplexes count';
  END IF;
  IF (SELECT count(*) FROM broadcast_sites) <> v_broadcast_sites_before THEN
    RAISE EXCEPTION 'cell-site writes changed the broadcast_sites count';
  END IF;
  IF (SELECT count(*) FROM broadcast_transmitters)
     <> v_broadcast_transmitters_before THEN
    RAISE EXCEPTION 'cell-site writes changed the broadcast_transmitters count';
  END IF;
  IF (SELECT count(*) FROM amateur_networks) <> v_amateur_networks_before THEN
    RAISE EXCEPTION 'cell-site writes changed the amateur_networks count';
  END IF;
  IF (SELECT count(*) FROM amateur_talkgroups)
     <> v_amateur_talkgroups_before THEN
    RAISE EXCEPTION 'cell-site writes changed the amateur_talkgroups count';
  END IF;
  IF (SELECT count(*) FROM amateur_nodes) <> v_amateur_nodes_before THEN
    RAISE EXCEPTION 'cell-site writes changed the amateur_nodes count';
  END IF;
  IF (SELECT count(*) FROM amateur_reflectors)
     <> v_amateur_reflectors_before THEN
    RAISE EXCEPTION 'cell-site writes changed the amateur_reflectors count';
  END IF;
  IF (SELECT count(*) FROM external_maritime_features)
     <> v_external_maritime_features_before THEN
    RAISE EXCEPTION 'cell-site writes changed the external_maritime_features count';
  END IF;
  IF (SELECT count(*) FROM external_bathymetry_contours)
     <> v_external_bathymetry_contours_before THEN
    RAISE EXCEPTION 'cell-site writes changed the external_bathymetry_contours count';
  END IF;
  IF (SELECT count(*) FROM external_seabed_habitats)
     <> v_external_seabed_habitats_before THEN
    RAISE EXCEPTION 'cell-site writes changed the external_seabed_habitats count';
  END IF;
  IF (SELECT count(*) FROM infra_atlas_probe)
     <> v_infra_atlas_probe_before THEN
    RAISE EXCEPTION 'cell-site writes changed the infra_atlas_probe count';
  END IF;
END $$;

-- C14b derived BTS constraints and source isolation. These rows never touch
-- the raw UKE/OpenCelliD rows except to prove the member cascade.
DO $$
DECLARE
  v_network_sites_seeded bigint;
  v_cell_sites_seeded bigint;
  v_network_site_id uuid;
  v_cell_site_id bigint;
BEGIN
  INSERT INTO network_sites (business_key, source_type, network_type, row_hash)
  VALUES (repeat('7', 64), 'TEST', 'LTE', repeat('8', 64))
  RETURNING id INTO v_network_site_id;

  INSERT INTO cell_sites
      (source_key, external_id, radio, mcc, location, fetched_at, license,
       attribution)
  VALUES
      ('OPENCELLID', 'LTE:260:9:900:901', 'LTE', 260,
       ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography, now(),
       'CC BY-SA 4.0',
       'Cell tower data from OpenCellID (https://opencellid.org)')
  RETURNING id INTO v_cell_site_id;

  SELECT count(*) INTO v_network_sites_seeded FROM network_sites;
  SELECT count(*) INTO v_cell_sites_seeded FROM cell_sites;

  INSERT INTO bts_sites
      (site_key, operator_key, location, location_precision, match_state,
       confidence, match_method, refreshed_at, first_seen_at, last_seen_at)
  VALUES
      ('uke:bbbbbbbbbbbbbbbb', 'orange',
       ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
       'UKE_PERMIT', 'MATCHED', 95, 'operator_tech_distance', now(),
       '2025-01-01T00:00:00Z', '2026-12-09T00:00:00Z');

  BEGIN
    INSERT INTO bts_sites
        (site_key, operator_key, location_precision, match_state, confidence,
         refreshed_at)
    VALUES ('uke:dddddddddddddddd', 'orange', 'UKE_PERMIT', 'UNKNOWN_STATE',
            100, now());
    RAISE EXCEPTION 'invalid bts match_state accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_sites
        (site_key, operator_key, location_precision, match_state, confidence,
         refreshed_at)
    VALUES ('uke:eeeeeeeeeeeeeeee', 'orange', 'EXACT', 'UKE_ONLY', 100,
            now());
    RAISE EXCEPTION 'invalid bts location_precision accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_sites
        (site_key, operator_key, location_precision, match_state, confidence,
         refreshed_at)
    VALUES ('uke:ffffffffffffffff', 'orange', 'UKE_PERMIT', 'UKE_ONLY', 101,
            now());
    RAISE EXCEPTION 'out-of-range bts confidence accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO bts_site_members
      (site_key, source_key, network_site_id, confidence, match_method)
  VALUES
      ('uke:bbbbbbbbbbbbbbbb', 'UKE', v_network_site_id, 95,
       'operator_tech_distance');

  INSERT INTO bts_site_members
      (site_key, source_key, cell_site_id, confidence, match_method)
  VALUES
      ('uke:bbbbbbbbbbbbbbbb', 'OPENCELLID', v_cell_site_id, 90,
       'operator_tech_distance');

  INSERT INTO bts_sites
      (site_key, operator_key, location_precision, match_state, confidence,
       refreshed_at)
  VALUES ('uke:cccccccccccccccc', 'orange', 'UKE_PERMIT', 'UKE_ONLY', 100,
          now());

  BEGIN
    INSERT INTO bts_site_members
        (site_key, source_key, network_site_id, match_method)
    VALUES
        ('uke:cccccccccccccccc', 'UKE', v_network_site_id, 'uke_only');
    RAISE EXCEPTION 'duplicate UKE member accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_members
        (site_key, source_key, network_site_id, cell_site_id, match_method)
    VALUES
        ('uke:cccccccccccccccc', 'UKE', v_network_site_id, v_cell_site_id,
         'uke_only');
    RAISE EXCEPTION 'member with two raw identities accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_members
        (site_key, source_key, cell_site_id, match_method)
    VALUES
        ('uke:cccccccccccccccc', 'UKE', v_cell_site_id, 'uke_only');
    RAISE EXCEPTION 'UKE member with only a cell_site_id accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_members
        (site_key, source_key, network_site_id, match_method)
    VALUES
        ('uke:cccccccccccccccc', 'OPENCELLID', v_network_site_id,
         'cell_cluster');
    RAISE EXCEPTION 'OpenCelliD member with only a network_site_id accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_members
        (site_key, source_key, cell_site_id, match_method)
    VALUES
        ('uke:cccccccccccccccc', 'OPENCELLID', v_cell_site_id,
         'cell_cluster');
    RAISE EXCEPTION 'duplicate OpenCelliD member accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_members
        (site_key, source_key, network_site_id, confidence, match_method)
    VALUES
        ('uke:cccccccccccccccc', 'UKE', v_network_site_id, 101, 'uke_only');
    RAISE EXCEPTION 'out-of-range member confidence accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_members
        (site_key, source_key, match_method)
    VALUES
        ('uke:cccccccccccccccc', 'UKE', 'uke_only');
    RAISE EXCEPTION 'member without a raw identity accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- Stable cluster aliases have no foreign key: the derived-site rebuild must
  -- never cascade an alias away. The self check rejects an alias of itself and
  -- the primary key keeps one row per old cluster key.
  INSERT INTO bts_sites
      (site_key, operator_key, location_precision, match_state, confidence,
       refreshed_at)
  VALUES ('cell:777777', 'orange', 'ESTIMATED', 'OPENCELLID_ONLY', 0, now());

  INSERT INTO bts_site_aliases (alias_key, site_key, reason)
  VALUES ('cell:666666', 'cell:777777', 'cluster_membership_changed');

  BEGIN
    INSERT INTO bts_site_aliases (alias_key, site_key, reason)
    VALUES ('cell:555555', 'cell:555555', 'cluster_membership_changed');
    RAISE EXCEPTION 'self-referential bts alias accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_aliases (alias_key, site_key, reason)
    VALUES ('cell:666666', 'cell:777777', 'cluster_membership_changed');
    RAISE EXCEPTION 'duplicate bts alias accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  DELETE FROM bts_sites WHERE site_key = 'cell:777777';

  IF NOT EXISTS (
      SELECT 1 FROM bts_site_aliases WHERE alias_key = 'cell:666666'
  ) THEN
    RAISE EXCEPTION 'deleting a bts site cascaded its alias';
  END IF;

  DELETE FROM bts_site_aliases WHERE alias_key = 'cell:666666';

  IF (SELECT count(*) FROM network_sites) <> v_network_sites_seeded THEN
    RAISE EXCEPTION 'BTS writes changed the UKE network_sites count';
  END IF;
  IF (SELECT count(*) FROM cell_sites) <> v_cell_sites_seeded THEN
    RAISE EXCEPTION 'BTS writes changed the OpenCelliD cell_sites count';
  END IF;

  DELETE FROM network_sites WHERE id = v_network_site_id;

  IF EXISTS (
      SELECT 1 FROM bts_site_members
      WHERE site_key = 'uke:bbbbbbbbbbbbbbbb' AND source_key = 'UKE'
  ) THEN
    RAISE EXCEPTION 'deleting a network_sites row did not cascade its member';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM bts_sites WHERE site_key = 'uke:bbbbbbbbbbbbbbbb')
     OR NOT EXISTS (
         SELECT 1 FROM bts_sites WHERE site_key = 'uke:cccccccccccccccc'
     ) THEN
    RAISE EXCEPTION 'a raw cascade deleted an unrelated derived site';
  END IF;
  IF NOT EXISTS (
      SELECT 1 FROM bts_site_members
      WHERE site_key = 'uke:bbbbbbbbbbbbbbbb' AND source_key = 'OPENCELLID'
  ) THEN
    RAISE EXCEPTION 'a raw cascade deleted an unrelated member';
  END IF;

  DELETE FROM cell_sites WHERE id = v_cell_site_id;

  IF EXISTS (
      SELECT 1 FROM bts_site_members
      WHERE site_key = 'uke:bbbbbbbbbbbbbbbb' AND source_key = 'OPENCELLID'
  ) THEN
    RAISE EXCEPTION 'deleting a cell_sites row did not cascade its member';
  END IF;
END $$;

-- 0042 admin MNC aliases: the database refuses `unknown` and every other
-- unsupported operator key, keeps one row per (mcc, mnc), applies the MCC 260
-- default, supports the admin upsert, and clears created_by when its user is
-- deleted without deleting the mapping.
DO $$
DECLARE
  v_owner uuid;
  v_mcc smallint;
BEGIN
  INSERT INTO users (username, password_hash, role)
  VALUES ('bts-alias-check', 'not-a-real-hash', 'admin')
  RETURNING id INTO v_owner;

  INSERT INTO bts_operator_mnc_aliases
      (mnc, operator_key, operator_name, created_by)
  VALUES
      (9, 'orange', 'Orange test', v_owner)
  RETURNING mcc INTO v_mcc;

  IF v_mcc <> 260 THEN
    RAISE EXCEPTION 'bts_operator_mnc_aliases.mcc did not default to 260';
  END IF;

  BEGIN
    INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key)
    VALUES (260, 10, 'unknown');
    RAISE EXCEPTION 'unknown bts operator alias accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key)
    VALUES (260, 11, 'nokia');
    RAISE EXCEPTION 'unsupported bts operator alias accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key)
    VALUES (260, 9, 'play');
    RAISE EXCEPTION 'duplicate bts operator alias accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  INSERT INTO bts_operator_mnc_aliases (mcc, mnc, operator_key)
  VALUES (260, 9, 'play')
  ON CONFLICT (mcc, mnc) DO UPDATE SET
      operator_key = EXCLUDED.operator_key,
      updated_at = now();

  IF NOT EXISTS (
      SELECT 1 FROM bts_operator_mnc_aliases
      WHERE mcc = 260 AND mnc = 9 AND operator_key = 'play'
  ) THEN
    RAISE EXCEPTION 'bts operator alias upsert did not replace the row';
  END IF;

  DELETE FROM users WHERE id = v_owner;

  IF NOT EXISTS (
      SELECT 1 FROM bts_operator_mnc_aliases WHERE mcc = 260 AND mnc = 9
  ) THEN
    RAISE EXCEPTION 'deleting a user deleted a bts operator alias';
  END IF;
  IF (SELECT created_by FROM bts_operator_mnc_aliases
      WHERE mcc = 260 AND mnc = 9) IS NOT NULL THEN
    RAISE EXCEPTION 'deleting a user did not null bts operator alias created_by';
  END IF;

  DELETE FROM bts_operator_mnc_aliases WHERE mcc = 260 AND mnc = 9;
END $$;

-- 0043 admin match overrides: the database enforces the MATCH/LEAVE_CELL_ONLY
-- action set, ties the target to the action, requires a reason, keeps exactly
-- one active override per cell, frees the slot on a soft revoke, cascades on
-- cell delete, and only nulls the audit identities on user delete.
DO $$
DECLARE
  v_owner uuid;
  v_cell_site_id bigint;
  v_override_id bigint;
BEGIN
  INSERT INTO users (username, password_hash, role)
  VALUES ('bts-override-check', 'not-a-real-hash', 'admin')
  RETURNING id INTO v_owner;

  INSERT INTO cell_sites
      (source_key, external_id, radio, mcc, fetched_at, license, attribution)
  VALUES
      ('OPENCELLID', 'LTE:260:6:100:900', 'LTE', 260, now(),
       'CC BY-SA 4.0',
       'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.')
  RETURNING id INTO v_cell_site_id;

  BEGIN
    INSERT INTO bts_match_overrides (cell_site_id, action, reason)
    VALUES (v_cell_site_id, 'BOGUS', 'check');
    RAISE EXCEPTION 'unknown bts override action accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_match_overrides (cell_site_id, action, reason)
    VALUES (v_cell_site_id, 'MATCH', 'check');
    RAISE EXCEPTION 'MATCH override without a target accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_match_overrides
        (cell_site_id, action, target_site_key, reason)
    VALUES (v_cell_site_id, 'LEAVE_CELL_ONLY', 'uke:aaaaaaaaaaaaaaaa', 'check');
    RAISE EXCEPTION 'LEAVE_CELL_ONLY override with a target accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_match_overrides (cell_site_id, action)
    VALUES (v_cell_site_id, 'LEAVE_CELL_ONLY');
    RAISE EXCEPTION 'override without a reason accepted';
  EXCEPTION WHEN not_null_violation THEN
    NULL;
  END;

  INSERT INTO bts_match_overrides
      (cell_site_id, action, target_site_key, reason, created_by)
  VALUES (v_cell_site_id, 'MATCH', 'uke:aaaaaaaaaaaaaaaa', 'check', v_owner)
  RETURNING id INTO v_override_id;

  BEGIN
    INSERT INTO bts_match_overrides (cell_site_id, action, reason)
    VALUES (v_cell_site_id, 'LEAVE_CELL_ONLY', 'check');
    RAISE EXCEPTION 'second active override for one cell accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  UPDATE bts_match_overrides
  SET revoked_at = now(), revoked_by = v_owner
  WHERE id = v_override_id;

  INSERT INTO bts_match_overrides (cell_site_id, action, reason)
  VALUES (v_cell_site_id, 'LEAVE_CELL_ONLY', 'check');

  DELETE FROM users WHERE id = v_owner;

  IF NOT EXISTS (
      SELECT 1 FROM bts_match_overrides WHERE cell_site_id = v_cell_site_id
  ) THEN
    RAISE EXCEPTION 'deleting a user deleted bts match overrides';
  END IF;
  IF EXISTS (
      SELECT 1 FROM bts_match_overrides
      WHERE cell_site_id = v_cell_site_id AND created_by IS NOT NULL
  ) THEN
    RAISE EXCEPTION 'deleting a user did not null bts override created_by';
  END IF;
  IF (SELECT revoked_by FROM bts_match_overrides WHERE id = v_override_id) IS NOT NULL THEN
    RAISE EXCEPTION 'deleting a user did not null bts override revoked_by';
  END IF;

  DELETE FROM cell_sites WHERE id = v_cell_site_id;

  IF EXISTS (
      SELECT 1 FROM bts_match_overrides WHERE cell_site_id = v_cell_site_id
  ) THEN
    RAISE EXCEPTION 'deleting a cell did not cascade to its bts match overrides';
  END IF;
END $$;

-- 0044 BTS site events: a valid event persists, every named check rejects its
-- invalid value, the log survives a derived-site rebuild (no FK), and a
-- BTS_SITE alert entity is accepted while an unknown entity type is not.
DO $$
DECLARE
  v_site_key constant text := 'uke:bbbbbbbbbbbbbbbb';
  v_rebuild_key constant text := 'uke:1234567890abcdef';
  v_event_id bigint;
  v_rebuild_event_id bigint;
  v_user uuid;
  v_watchdog uuid;
BEGIN
  INSERT INTO bts_site_events
      (event_type, site_key, operator_key, match_state, confidence,
       location, match_method, summary)
  VALUES
      ('BTS_NEW', v_site_key, 'orange', 'MATCHED', 95,
       ST_SetSRID(ST_MakePoint(21.0, 52.2), 4326)::geography,
       'operator_tech_distance', '{"reason":"check"}'::jsonb)
  RETURNING id INTO v_event_id;

  IF NOT EXISTS (SELECT 1 FROM bts_site_events WHERE id = v_event_id) THEN
    RAISE EXCEPTION 'a valid bts site event was not persisted';
  END IF;

  BEGIN
    INSERT INTO bts_site_events
        (event_type, site_key, operator_key, match_state, confidence)
    VALUES ('BTS_UNKNOWN', v_site_key, 'orange', 'MATCHED', 95);
    RAISE EXCEPTION 'unknown bts site event type accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_events
        (event_type, site_key, operator_key, match_state, confidence)
    VALUES ('BTS_NEW', v_site_key, 'orange', 'MATCHED', 101);
    RAISE EXCEPTION 'out-of-range bts site event confidence accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_events
        (event_type, site_key, operator_key, match_state, confidence)
    VALUES ('BTS_NEW', v_site_key, 'orange', 'UNKNOWN', 95);
    RAISE EXCEPTION 'unknown bts site match state accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_events
        (event_type, site_key, operator_key, match_state, confidence)
    VALUES ('BTS_NEW', 'uke:XYZ', 'orange', 'MATCHED', 95);
    RAISE EXCEPTION 'malformed bts site key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO bts_site_events
        (event_type, site_key, operator_key, match_state, confidence, summary)
    VALUES ('BTS_NEW', v_site_key, 'orange', 'MATCHED', 95, '[]'::jsonb);
    RAISE EXCEPTION 'non-object bts site event summary accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- The event log must outlive the derived site it describes. A foreign key
  -- here would either block the matcher's rebuild or cascade away history.
  INSERT INTO bts_sites
      (site_key, operator_key, location_precision, match_state, confidence,
       refreshed_at)
  VALUES (v_rebuild_key, 'orange', 'UKE_PERMIT', 'UKE_ONLY', 100, now());

  INSERT INTO bts_site_events
      (event_type, site_key, operator_key, match_state, confidence,
       match_method, summary)
  VALUES
      ('BTS_NEW', v_rebuild_key, 'orange', 'UKE_ONLY', 100, 'uke_only',
       '{"reason":"rebuild"}'::jsonb)
  RETURNING id INTO v_rebuild_event_id;

  DELETE FROM bts_sites WHERE site_key = v_rebuild_key;

  IF NOT EXISTS (
      SELECT 1 FROM bts_site_events WHERE id = v_rebuild_event_id
  ) THEN
    RAISE EXCEPTION 'deleting a derived bts site deleted its event history';
  END IF;

  INSERT INTO users (username, password_hash, role)
  VALUES ('bts-site-event-check', 'not-a-real-hash', 'admin')
  RETURNING id INTO v_user;

  -- `watchdogs_target_chk` (0005) also requires one of center_point,
  -- teryt_code, or freq_min_hz; teryt_code is the smallest value that keeps
  -- the documented webhook watchdog valid.
  INSERT INTO watchdogs
      (user_id, name, channel_type, target_endpoint, teryt_code, event_types)
  VALUES
      (v_user, 'BTS check', 'DISCORD_WEBHOOK',
       'https://discord.com/api/webhooks/1/token', '1465', ARRAY['BTS_NEW'])
  RETURNING id INTO v_watchdog;

  INSERT INTO alert_events
      (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
       dedupe_key)
  VALUES
      (v_watchdog, v_user, 'BTS_NEW', 'BTS_SITE', v_site_key,
       'BTS site event', 'A BTS site changed state', repeat('a', 64));

  BEGIN
    INSERT INTO alert_events
        (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
         dedupe_key)
    VALUES
        (v_watchdog, v_user, 'BTS_NEW', 'BTS_UNKNOWN', v_site_key,
         'BTS site event', 'A BTS site changed state', repeat('b', 64));
    RAISE EXCEPTION 'unknown alert entity type accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- 0049 Atom feed tokens: one row per user, unique token hash, and cascade on
-- user deletion (the owner row is deleted only in this rolled-back block).
DO $$
DECLARE
  v_user uuid;
  v_other_user uuid;
  v_hash constant text := repeat('c', 64);
  v_other_hash constant text := repeat('d', 64);
BEGIN
  INSERT INTO users (username, password_hash, role)
  VALUES ('feed-token-check-a', 'not-a-real-hash', 'user')
  RETURNING id INTO v_user;
  INSERT INTO users (username, password_hash, role)
  VALUES ('feed-token-check-b', 'not-a-real-hash', 'user')
  RETURNING id INTO v_other_user;

  INSERT INTO watchdog_feed_tokens (user_id, token_hash)
  VALUES (v_user, v_hash);

  BEGIN
    INSERT INTO watchdog_feed_tokens (user_id, token_hash)
    VALUES (v_user, v_other_hash);
    RAISE EXCEPTION 'second feed token for one user accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO watchdog_feed_tokens (user_id, token_hash)
    VALUES (v_other_user, v_hash);
    RAISE EXCEPTION 'duplicate feed token hash accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  INSERT INTO watchdog_feed_tokens (user_id, token_hash)
  VALUES (v_other_user, v_other_hash);
  DELETE FROM users WHERE id = v_other_user;
  IF EXISTS (
    SELECT 1 FROM watchdog_feed_tokens WHERE user_id = v_other_user
  ) THEN
    RAISE EXCEPTION 'deleting a user did not cascade to its feed token';
  END IF;
END $$;

-- 0050 WebPush subscriptions: https-only endpoint bounds, key lengths,
-- non-negative failure_count, per-user endpoint uniqueness, and user cascade.
DO $$
DECLARE
  v_user uuid;
  v_other_user uuid;
  v_endpoint constant text :=
      'https://fcm.googleapis.com/fcm/send/subscription-token';
  v_p256dh constant text := repeat('p', 87);
  v_auth constant text := repeat('a', 22);
BEGIN
  INSERT INTO users (username, password_hash, role)
  VALUES ('push-sub-check-a', 'not-a-real-hash', 'user')
  RETURNING id INTO v_user;
  INSERT INTO users (username, password_hash, role)
  VALUES ('push-sub-check-b', 'not-a-real-hash', 'user')
  RETURNING id INTO v_other_user;

  INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth, user_agent)
  VALUES (v_user, v_endpoint, v_p256dh, v_auth, 'test-agent');

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_user, v_endpoint, v_p256dh, v_auth);
    RAISE EXCEPTION 'duplicate user endpoint accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_user, 'http://fcm.googleapis.com/fcm/send/token', v_p256dh, v_auth);
    RAISE EXCEPTION 'non-https push endpoint accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_user, 'https://', v_p256dh, v_auth);
    RAISE EXCEPTION 'too-short push endpoint accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_user, 'https://fcm.googleapis.com/fcm/send/' || repeat('x', 2048),
            v_p256dh, v_auth);
    RAISE EXCEPTION 'too-long push endpoint accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_other_user, v_endpoint || '-short-key', 'short', v_auth);
    RAISE EXCEPTION 'short p256dh key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_other_user, v_endpoint || '-long-key', repeat('p', 257), v_auth);
    RAISE EXCEPTION 'long p256dh key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_other_user, v_endpoint || '-short-auth', v_p256dh, 'short');
    RAISE EXCEPTION 'short auth key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
    VALUES (v_other_user, v_endpoint || '-long-auth', v_p256dh, repeat('a', 129));
    RAISE EXCEPTION 'long auth key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth, failure_count)
    VALUES (v_other_user, v_endpoint, v_p256dh, v_auth, -1);
    RAISE EXCEPTION 'negative push failure_count accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
  VALUES (v_other_user, v_endpoint, v_p256dh, v_auth);
  DELETE FROM users WHERE id = v_other_user;
  IF EXISTS (
    SELECT 1 FROM push_subscriptions WHERE user_id = v_other_user
  ) THEN
    RAISE EXCEPTION 'deleting a user did not cascade to its push subscriptions';
  END IF;
END $$;

-- 0052 append-only admin audit log: closed outcome set, object-only detail,
-- bounded action and actor, defaults, and actor FK that preserves history when
-- the user is deleted.
DO $$
DECLARE
  v_user uuid;
  v_audit_id bigint;
BEGIN
  INSERT INTO users (username, password_hash, role)
  VALUES ('audit-log-check', 'not-a-real-hash', 'admin')
  RETURNING id INTO v_user;

  INSERT INTO admin_audit_log
      (actor_user_id, actor_username, action, target_type, outcome)
  VALUES (v_user, 'audit-log-check', 'POST /api/v1/admin/users', 'users', 'SUCCESS')
  RETURNING id INTO v_audit_id;

  IF NOT EXISTS (
      SELECT 1
      FROM admin_audit_log
      WHERE id = v_audit_id
        AND detail = '{}'::jsonb
        AND target_id IS NULL
        AND source_ip IS NULL
        AND created_at IS NOT NULL
  ) THEN
    RAISE EXCEPTION 'admin audit defaults are incomplete';
  END IF;

  -- Boundary lengths are accepted.
  INSERT INTO admin_audit_log
      (actor_username, action, target_type, outcome, detail)
  VALUES
      (repeat('a', 128), repeat('b', 120), 'users', 'ERROR',
       '{"method":"POST","path":"/api/v1/admin/users"}'::jsonb);

  BEGIN
    INSERT INTO admin_audit_log
        (actor_username, action, target_type, outcome)
    VALUES ('audit-log-check', 'POST /api/v1/admin/users', 'users', 'UNKNOWN');
    RAISE EXCEPTION 'unknown audit outcome accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO admin_audit_log
        (actor_username, action, target_type, outcome, detail)
    VALUES ('audit-log-check', 'POST /api/v1/admin/users', 'users', 'SUCCESS',
            '[]'::jsonb);
    RAISE EXCEPTION 'non-object audit detail accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO admin_audit_log
        (actor_username, action, target_type, outcome)
    VALUES ('audit-log-check', '', 'users', 'SUCCESS');
    RAISE EXCEPTION 'empty audit action accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO admin_audit_log
        (actor_username, action, target_type, outcome)
    VALUES ('audit-log-check', repeat('x', 121), 'users', 'SUCCESS');
    RAISE EXCEPTION 'too-long audit action accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO admin_audit_log
        (actor_username, action, target_type, outcome)
    VALUES ('', 'POST /api/v1/admin/users', 'users', 'SUCCESS');
    RAISE EXCEPTION 'empty audit actor accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO admin_audit_log
        (actor_username, action, target_type, outcome)
    VALUES (repeat('x', 129), 'POST /api/v1/admin/users', 'users', 'SUCCESS');
    RAISE EXCEPTION 'too-long audit actor accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- Deleting the user preserves the audit row and its historical username.
  DELETE FROM users WHERE id = v_user;
  IF NOT EXISTS (
      SELECT 1
      FROM admin_audit_log
      WHERE id = v_audit_id
        AND actor_user_id IS NULL
        AND actor_username = 'audit-log-check'
  ) THEN
    RAISE EXCEPTION 'deleting an audit actor must null only actor_user_id';
  END IF;
END $$;


-- 0053 API request log: defaults, method allowlist, route/query/UA length
-- limits, status/duration/byte bounds, query_keys default, and actor FK
-- ON DELETE SET NULL preserving the historical username.
DO $$
DECLARE
  v_user uuid;
  v_log_id bigint;
  v_method text;
BEGIN
  INSERT INTO api_request_log (method, route, status, duration_ms)
  VALUES ('GET', '/api/v1/request-log-check', 200, 0)
  RETURNING id INTO v_log_id;

  IF NOT EXISTS (
      SELECT 1
      FROM api_request_log
      WHERE id = v_log_id
        AND user_id IS NULL
        AND username IS NULL
        AND query IS NULL
        AND query_keys = '{}'::text[]
        AND response_bytes IS NULL
        AND source_ip IS NULL
        AND user_agent IS NULL
        AND created_at IS NOT NULL
  ) THEN
    RAISE EXCEPTION 'api_request_log defaults are incomplete';
  END IF;

  -- All seven methods are accepted.
  FOREACH v_method IN ARRAY ARRAY[
      'GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'
  ] LOOP
    INSERT INTO api_request_log (method, route, status, duration_ms)
    VALUES (v_method, '/api/v1/method-check', 200, 0);
  END LOOP;

  -- Boundary lengths and numeric bounds are accepted.
  INSERT INTO api_request_log
      (username, method, route, query, query_keys, status, duration_ms,
       response_bytes, source_ip, user_agent)
  VALUES
      ('request-log-check', 'POST', repeat('r', 300), repeat('q', 1000),
       ARRAY['a', 'b'], 599, 0, 0, '203.0.113.7'::inet, repeat('u', 300));

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms)
    VALUES ('TRACE', '/api/v1/invalid-method', 200, 0);
    RAISE EXCEPTION 'unsupported request log method accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms)
    VALUES ('GET', '', 200, 0);
    RAISE EXCEPTION 'empty request log route accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms)
    VALUES ('GET', repeat('r', 301), 200, 0);
    RAISE EXCEPTION 'too-long request log route accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms)
    VALUES ('GET', '/api/v1/status-low', 99, 0);
    RAISE EXCEPTION 'status below 100 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms)
    VALUES ('GET', '/api/v1/status-high', 600, 0);
    RAISE EXCEPTION 'status above 599 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms)
    VALUES ('GET', '/api/v1/duration', 200, -1);
    RAISE EXCEPTION 'negative duration accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms, response_bytes)
    VALUES ('GET', '/api/v1/bytes', 200, 0, -1);
    RAISE EXCEPTION 'negative response_bytes accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms, query)
    VALUES ('GET', '/api/v1/query', 200, 0, repeat('q', 1001));
    RAISE EXCEPTION 'too-long request log query accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO api_request_log (method, route, status, duration_ms, user_agent)
    VALUES ('GET', '/api/v1/ua', 200, 0, repeat('u', 301));
    RAISE EXCEPTION 'too-long request log user_agent accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- Deleting the actor preserves the log row and its historical username.
  INSERT INTO users (username, password_hash, role)
  VALUES ('request-log-check', 'not-a-real-hash', 'user')
  RETURNING id INTO v_user;
  INSERT INTO api_request_log
      (user_id, username, method, route, status, duration_ms)
  VALUES (v_user, 'request-log-check', 'GET', '/api/v1/request-log-user', 200, 0)
  RETURNING id INTO v_log_id;

  DELETE FROM users WHERE id = v_user;
  IF NOT EXISTS (
      SELECT 1
      FROM api_request_log
      WHERE id = v_log_id
        AND user_id IS NULL
        AND username = 'request-log-check'
  ) THEN
    RAISE EXCEPTION 'deleting a request log actor must null only user_id';
  END IF;
END $$;

-- 0054 notification center and preferences: default values, map query length
-- in characters, enum allowlists, updated_at trigger, and user delete cascade.
DO $$
DECLARE
  v_user uuid;
BEGIN
  INSERT INTO users (username, password_hash, role)
  VALUES ('notification-center-check', 'not-a-real-hash', 'user')
  RETURNING id INTO v_user;

  INSERT INTO user_preferences (user_id) VALUES (v_user);

  IF NOT EXISTS (
      SELECT 1
      FROM user_preferences
      WHERE user_id = v_user
        AND toast_enabled = true
        AND sound_enabled = false
        AND default_map_query IS NULL
        AND frequency_unit = 'auto'
        AND distance_unit = 'km'
  ) THEN
    RAISE EXCEPTION 'user_preferences defaults are incomplete';
  END IF;

  -- Exactly 2000 multibyte characters are accepted.
  UPDATE user_preferences
  SET default_map_query = repeat('ą', 2000),
      frequency_unit = 'ghz',
      distance_unit = 'mi'
  WHERE user_id = v_user;
  IF NOT EXISTS (
      SELECT 1 FROM user_preferences
      WHERE user_id = v_user
        AND char_length(default_map_query) = 2000
        AND frequency_unit = 'ghz'
        AND distance_unit = 'mi'
  ) THEN
    RAISE EXCEPTION 'boundary user_preferences values were not stored';
  END IF;

  BEGIN
    UPDATE user_preferences
    SET default_map_query = repeat('ą', 2001)
    WHERE user_id = v_user;
    RAISE EXCEPTION 'too-long user_preferences default_map_query accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE user_preferences SET frequency_unit = 'hz' WHERE user_id = v_user;
    RAISE EXCEPTION 'unsupported frequency_unit accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE user_preferences SET distance_unit = 'm' WHERE user_id = v_user;
    RAISE EXCEPTION 'unsupported distance_unit accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  -- The BEFORE UPDATE trigger overwrites a stale supplied updated_at with now().
  UPDATE user_preferences
  SET updated_at = '2000-01-01T00:00:00Z'::timestamptz,
      toast_enabled = false
  WHERE user_id = v_user;
  IF (SELECT updated_at FROM user_preferences WHERE user_id = v_user)
     <= '2000-01-01T00:00:00Z'::timestamptz THEN
    RAISE EXCEPTION 'user_preferences updated_at trigger did not refresh timestamp';
  END IF;

  -- Deleting the user cascades to preferences.
  DELETE FROM users WHERE id = v_user;
  IF EXISTS (SELECT 1 FROM user_preferences WHERE user_id = v_user) THEN
    RAISE EXCEPTION 'deleting a user did not cascade to user_preferences';
  END IF;
END $$;


-- 0055 satellite pass watchdogs: defaults, observer requirement, bounded
-- elevation/lead window, SATELLITE alert entity, and restrictive FK.
DO $$
DECLARE
  v_user uuid;
  v_watchdog uuid;
  v_satellite constant bigint := 995501;
BEGIN
  INSERT INTO users (username, password_hash, role)
  VALUES ('satellite-pass-watchdog-check', 'not-a-real-hash', 'user')
  RETURNING id INTO v_user;

  INSERT INTO satellites (norad_cat_id, name)
  VALUES (v_satellite, 'Check satellite');

  INSERT INTO watchdogs
      (user_id, name, channel_type, target_endpoint, center_point,
       satellite_norad_id, event_types)
  VALUES
      (v_user, 'Satellite check', 'DISCORD_WEBHOOK',
       'https://discord.com/api/webhooks/1/token',
       ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
       v_satellite, ARRAY['SATELLITE_PASS'])
  RETURNING id INTO v_watchdog;

  IF NOT EXISTS (
      SELECT 1
      FROM watchdogs
      WHERE id = v_watchdog
        AND satellite_min_elevation_deg = 10
        AND satellite_notify_before_min = 15
  ) THEN
    RAISE EXCEPTION 'satellite watchdog defaults are incomplete';
  END IF;

  BEGIN
    INSERT INTO watchdogs
        (user_id, name, channel_type, target_endpoint, satellite_norad_id,
         event_types)
    VALUES
        (v_user, 'Satellite without observer', 'DISCORD_WEBHOOK',
         'https://discord.com/api/webhooks/1/token', v_satellite,
         ARRAY['SATELLITE_PASS']);
    RAISE EXCEPTION 'satellite watchdog without observer center accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE watchdogs
    SET satellite_min_elevation_deg = 91
    WHERE id = v_watchdog;
    RAISE EXCEPTION 'satellite min elevation above 90 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE watchdogs
    SET satellite_notify_before_min = 181
    WHERE id = v_watchdog;
    RAISE EXCEPTION 'satellite notify lead above 180 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO alert_events
      (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
       dedupe_key)
  VALUES
      (v_watchdog, v_user, 'SATELLITE_PASS', 'SATELLITE', '995501',
       'Przelot satelity', 'Test satellite pass alert', repeat('e', 64));

  BEGIN
    DELETE FROM satellites WHERE norad_cat_id = v_satellite;
    RAISE EXCEPTION 'deleting a satellite referenced by a watchdog succeeded';
  EXCEPTION WHEN restrict_violation THEN
    NULL;
  END;
END $$;

-- 0056 search normalization wrapper: Polish diacritics fold to ASCII and the
-- STRICT SQL wrapper preserves NULL for expression indexes.
DO $$
BEGIN
  IF public.rf_unaccent('Łódź Kraków') IS DISTINCT FROM 'Lodz Krakow' THEN
    RAISE EXCEPTION 'rf_unaccent did not fold Polish diacritics: %',
      public.rf_unaccent('Łódź Kraków');
  END IF;
  IF public.rf_unaccent(NULL) IS NOT NULL THEN
    RAISE EXCEPTION 'rf_unaccent must be STRICT and return NULL for NULL input';
  END IF;
END $$;

-- 0057 backup_runs: terminal rows require finished_at; kind/status allowlists,
-- nonnegative size, and the 1000-character error bound are enforced. RUNNING
-- rows with a null finished_at remain allowed for a future long-running writer.
DO $$
BEGIN
  INSERT INTO backup_runs
      (backup_kind, status, started_at, finished_at, size_bytes, error)
  VALUES ('POSTGIS', 'SUCCESS', now(), now(), 0, NULL);

  INSERT INTO backup_runs
      (backup_kind, status, started_at, finished_at, size_bytes, error)
  VALUES ('SEAWEEDFS', 'FAILED', now(), now(), NULL, repeat('e', 1000));

  INSERT INTO backup_runs (backup_kind, status, started_at)
  VALUES ('POSTGIS', 'RUNNING', now());

  BEGIN
    INSERT INTO backup_runs (backup_kind, status, started_at, finished_at)
    VALUES ('MYSQL', 'SUCCESS', now(), now());
    RAISE EXCEPTION 'invalid backup kind accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO backup_runs (backup_kind, status, started_at, finished_at)
    VALUES ('POSTGIS', 'DONE', now(), now());
    RAISE EXCEPTION 'invalid backup status accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO backup_runs (backup_kind, status, started_at)
    VALUES ('POSTGIS', 'SUCCESS', now());
    RAISE EXCEPTION 'terminal SUCCESS without finished_at accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO backup_runs
        (backup_kind, status, started_at, finished_at, size_bytes)
    VALUES ('SEAWEEDFS', 'FAILED', now(), now(), -1);
    RAISE EXCEPTION 'negative backup size accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO backup_runs
        (backup_kind, status, started_at, finished_at, error)
    VALUES ('SEAWEEDFS', 'FAILED', now(), now(), repeat('e', 1001));
    RAISE EXCEPTION 'backup error longer than 1000 characters accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- 0058 feature_flags: valid keys/defaults, regex allowlist, length, and
-- primary-key uniqueness. The seeded rows remain untouched in the rollback.
DO $$
BEGIN
  INSERT INTO feature_flags (key, enabled, description)
  VALUES ('flag_test_ok', false, 'test flag');

  BEGIN
    INSERT INTO feature_flags (key, enabled) VALUES ('BadKey', false);
    RAISE EXCEPTION 'uppercase feature flag key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO feature_flags (key, enabled) VALUES ('1flag', false);
    RAISE EXCEPTION 'digit-leading feature flag key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO feature_flags (key, enabled) VALUES ('a', false);
    RAISE EXCEPTION 'single-character feature flag key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO feature_flags (key, enabled) VALUES ('flag-dash', false);
    RAISE EXCEPTION 'dash feature flag key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO feature_flags (key, enabled) VALUES (repeat('a', 65), false);
    RAISE EXCEPTION 'over-long feature flag key accepted';
  EXCEPTION WHEN check_violation OR string_data_right_truncation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO feature_flags (key, enabled) VALUES ('maintenance_mode', true);
    RAISE EXCEPTION 'duplicate feature flag key accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  DELETE FROM feature_flags WHERE key = 'flag_test_ok';
END $$;

-- 0060 network source gate: NETWORK_INFRA metadata checks, written-consent
-- reference/date requirement on approval, and the bounded consent reference.
DO $$
BEGIN
  INSERT INTO source_catalog (
      key, name, category, license, attribution, terms_url, privacy_review,
      enabled, auth_mode, key_free, license_status, data_freshness,
      consent_required
  ) VALUES (
      'TEST_CONSENT', 'Consent check', 'NETWORK_INFRA', 'Test licence',
      'Test attribution', 'https://example.test/terms', 'Test privacy review',
      false, 'FREE_NO_KEY', true, 'pending', 'DAILY', true
  );

  BEGIN
    UPDATE source_catalog SET license_status = 'approved'
    WHERE key = 'TEST_CONSENT';
    RAISE EXCEPTION 'approving consent-required source without consent accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE source_catalog
    SET license_status = 'approved',
        consent_reference = '   ',
        consent_date = '2026-12-18'
    WHERE key = 'TEST_CONSENT';
    RAISE EXCEPTION 'approving consent-required source with blank reference accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE source_catalog
    SET license_status = 'approved',
        consent_reference = 'https://example.test/consent-1',
        consent_date = NULL
    WHERE key = 'TEST_CONSENT';
    RAISE EXCEPTION 'approving consent-required source without consent date accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO source_catalog (
        key, name, category, license, attribution, enabled, auth_mode,
        key_free, license_status, data_freshness, consent_reference
    ) VALUES (
        'TEST_CONSENT_LONG', 'Long consent check', 'EXTERNAL_STATIC',
        'Test licence', 'Test attribution', false, 'FREE_NO_KEY', true,
        'pending', 'DAILY', repeat('x', 501)
    );
    RAISE EXCEPTION 'consent reference longer than 500 characters accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  UPDATE source_catalog
  SET license_status = 'approved',
      consent_reference = 'https://example.test/consent-1',
      consent_date = '2026-12-18'
  WHERE key = 'TEST_CONSENT';

  IF NOT EXISTS (
      SELECT 1 FROM source_catalog
      WHERE key = 'TEST_CONSENT'
        AND license_status = 'approved'
        AND consent_required
        AND consent_reference = 'https://example.test/consent-1'
        AND consent_date = '2026-12-18'
  ) THEN
    RAISE EXCEPTION 'approved consent-required source with reference and date was not stored';
  END IF;

  BEGIN
    UPDATE source_catalog SET terms_url = NULL WHERE key = 'PEERINGDB';
    RAISE EXCEPTION 'NETWORK_INFRA source without terms_url accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE source_catalog SET privacy_review = '   ' WHERE key = 'PEERINGDB';
    RAISE EXCEPTION 'NETWORK_INFRA source with blank privacy_review accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE source_catalog SET license = '' WHERE key = 'PEERINGDB';
    RAISE EXCEPTION 'NETWORK_INFRA source with blank license accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    UPDATE source_catalog SET attribution = '   ' WHERE key = 'PEERINGDB';
    RAISE EXCEPTION 'NETWORK_INFRA source with blank attribution accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- 0061 Europe-wide cities and boundaries: closed seed, valid city/boundary
-- inserts, blank city key rejection, boundary type allowlist, and FK guards
-- for country codes and deleting a country with existing city rows.
DO $$
DECLARE
  v_city_id bigint;
  v_boundary_id bigint;
BEGIN
  INSERT INTO source_catalog (
      key, name, category, license, attribution, terms_url, privacy_review,
      enabled, auth_mode, key_free, license_status, data_freshness
  ) VALUES (
      'GEONAMES', 'GeoNames cities', 'NETWORK_INFRA', 'CC BY 4.0',
      '© GeoNames (https://www.geonames.org/)', 'https://www.geonames.org/',
      'Brak danych osobowych; publiczne nazwy miejscowości, współrzędne, populacja i strefa czasowa; bez nazw użytkowników.',
      true, 'FREE_NO_KEY', true, 'approved', 'WEEKLY'
  )
  ON CONFLICT (key) DO NOTHING;

  IF (SELECT count(*) FROM geo_countries) <> 50 THEN
    RAISE EXCEPTION 'geo_countries must seed 50 countries';
  END IF;

  INSERT INTO network_cities (
      country_code, city_key, name, normalized_name, location,
      population, population_year, timezone, source_key, external_id
  ) VALUES (
      'PL', 'pl:check-city', 'Warszawa', 'warszawa',
      ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
      1790651, 2021, 'Europe/Warsaw', 'GEONAMES', 'check-city'
  )
  RETURNING id INTO v_city_id;

  BEGIN
    INSERT INTO network_cities (
        country_code, city_key, name, normalized_name, location,
        source_key, external_id
    ) VALUES (
        'PL', '   ', 'Blank key', 'blank-key',
        ST_SetSRID(ST_MakePoint(21.0, 52.0), 4326)::geography,
        'GEONAMES', 'blank-city-key'
    );
    RAISE EXCEPTION 'blank network_cities.city_key accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_cities (
        country_code, city_key, name, normalized_name, location,
        source_key, external_id
    ) VALUES (
        'XX', 'xx:unknown-country', 'Unknown', 'unknown',
        ST_SetSRID(ST_MakePoint(0.0, 0.0), 4326)::geography,
        'GEONAMES', 'unknown-country'
    );
    RAISE EXCEPTION 'unknown network_cities.country_code XX accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;

  INSERT INTO network_city_boundaries (
      city_id, source_key, external_id, boundary_type, name, country_code, geom
  ) VALUES (
      v_city_id, 'GEONAMES', 'check-boundary', 'ADMIN', 'Warszawa', 'PL',
      ST_GeomFromText(
          'MULTIPOLYGON(((20.8 52.0, 21.3 52.0, 21.3 52.4, 20.8 52.4, 20.8 52.0)))',
          4326
      )
  )
  RETURNING id INTO v_boundary_id;
  IF v_boundary_id IS NULL THEN
    RAISE EXCEPTION 'valid MultiPolygon boundary insert returned no id';
  END IF;

  BEGIN
    INSERT INTO network_city_boundaries (
        city_id, source_key, external_id, boundary_type, name, country_code, geom
    ) VALUES (
        v_city_id, 'GEONAMES', 'check-boundary-invalid', 'X', 'Warszawa', 'PL',
        ST_GeomFromText(
            'MULTIPOLYGON(((20.8 52.0, 21.3 52.0, 21.3 52.4, 20.8 52.4, 20.8 52.0)))',
            4326
        )
    );
    RAISE EXCEPTION 'boundary_type X accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    DELETE FROM geo_countries WHERE code = 'PL';
    RAISE EXCEPTION 'deleting geo_countries PL with existing city accepted';
  EXCEPTION WHEN foreign_key_violation THEN
    NULL;
  END;
END $$;

-- 0062 network operators/facilities/IXPs/members/import audit: valid inserts,
-- ASN/info allowlists, member count/speed invariants, IXP-facility PK, and
-- import_kind allowlist including PERFORMANCE.
DO $$
DECLARE
  v_operator_id bigint;
  v_facility_id bigint;
  v_ixp_id bigint;
BEGIN
  INSERT INTO network_operators (
      source_key, external_id, name, normalized_name, asn, operator_type,
      country_code, info_traffic, info_scope, info_types,
      info_prefixes4, info_prefixes6
  ) VALUES (
      'PEERINGDB', 'net:check-64500', 'Test Network', 'test network', 64500,
      'NETWORK', 'PL', '1-5Gbps', 'Europe', ARRAY['NSP'], 100, 20
  )
  RETURNING id INTO v_operator_id;

  BEGIN
    INSERT INTO network_operators (
        source_key, external_id, name, normalized_name, asn, operator_type
    ) VALUES (
        'PEERINGDB', 'net:check-asn-zero', 'Bad ASN', 'bad asn', 0, 'NETWORK'
    );
    RAISE EXCEPTION 'network_operators.asn = 0 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_operators (
        source_key, external_id, name, normalized_name, operator_type,
        info_traffic
    ) VALUES (
        'PEERINGDB', 'net:check-traffic', 'Bad Traffic', 'bad traffic',
        'NETWORK', 'Not-A-Traffic-Class'
    );
    RAISE EXCEPTION 'network_operators.info_traffic outside allowlist accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_operators (
        source_key, external_id, name, normalized_name, operator_type,
        info_scope
    ) VALUES (
        'PEERINGDB', 'net:check-scope', 'Bad Scope', 'bad scope',
        'NETWORK', 'Mars'
    );
    RAISE EXCEPTION 'network_operators.info_scope = Mars accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_operators (
        source_key, external_id, name, normalized_name, operator_type,
        info_types
    ) VALUES (
        'PEERINGDB', 'net:check-types-unknown', 'Bad Types', 'bad types',
        'NETWORK', ARRAY['NSP', 'Bogus']
    );
    RAISE EXCEPTION 'network_operators.info_types outside allowlist accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_operators (
        source_key, external_id, name, normalized_name, operator_type,
        info_types
    ) VALUES (
        'PEERINGDB', 'net:check-types-limit', 'Too Many Types', 'too many types',
        'NETWORK', ARRAY['NSP','NSP','NSP','NSP','NSP','NSP','NSP','NSP','NSP','NSP','NSP']
    );
    RAISE EXCEPTION 'network_operators.info_types with >10 entries accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_operators (
        source_key, external_id, name, normalized_name, operator_type,
        info_prefixes4
    ) VALUES (
        'PEERINGDB', 'net:check-prefixes4', 'Bad Prefixes4', 'bad prefixes4',
        'NETWORK', -1
    );
    RAISE EXCEPTION 'negative network_operators.info_prefixes4 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_facilities (
      source_key, external_id, name, facility_type, country_code,
      location_precision, status, net_count, ix_count, carrier_count
  ) VALUES (
      'PEERINGDB', 'fac:check-datacenter', 'Check Data Center', 'DATACENTER',
      'PL', 'EXACT_PUBLIC', 'ACTIVE', 3, 1, 2
  )
  RETURNING id INTO v_facility_id;

  IF v_facility_id IS NULL THEN
    RAISE EXCEPTION 'valid network_facilities DATACENTER insert returned no id';
  END IF;

  BEGIN
    INSERT INTO network_facilities (
        source_key, external_id, name, facility_type, country_code,
        location_precision, status
    ) VALUES (
        'PEERINGDB', 'fac:check-bad-type', 'Bad Type', 'X', 'PL',
        'UNKNOWN', 'ACTIVE'
    );
    RAISE EXCEPTION 'network_facilities.facility_type X accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_ixps (
      source_key, external_id, name, country_code, location_precision, status
  ) VALUES (
      'PEERINGDB', 'ix:check-ixp', 'Check IXP', 'PL', 'UNKNOWN', 'ACTIVE'
  )
  RETURNING id INTO v_ixp_id;

  IF v_ixp_id IS NULL THEN
    RAISE EXCEPTION 'valid network_ixps insert returned no id';
  END IF;

  INSERT INTO network_facility_operators (
      facility_id, operator_id, role, source_key
  ) VALUES (v_facility_id, v_operator_id, 'NETWORK', 'PEERINGDB');

  INSERT INTO network_ixp_members (
      ixp_id, operator_id, source_key, port_count, operational_port_count,
      rs_peer_port_count, declared_speed_mbps, operational_speed_mbps
  ) VALUES (v_ixp_id, v_operator_id, 'PEERINGDB', 2, 1, 1, 140000, 100000);

  DELETE FROM network_ixp_members
  WHERE ixp_id = v_ixp_id AND operator_id = v_operator_id
    AND source_key = 'PEERINGDB';

  BEGIN
    INSERT INTO network_ixp_members (
        ixp_id, operator_id, source_key, port_count, operational_port_count,
        rs_peer_port_count, declared_speed_mbps, operational_speed_mbps
    ) VALUES (v_ixp_id, v_operator_id, 'PEERINGDB', 2, 3, 0, 0, 0);
    RAISE EXCEPTION 'operational_port_count > port_count accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_ixp_members (
        ixp_id, operator_id, source_key, port_count, operational_port_count,
        rs_peer_port_count, declared_speed_mbps, operational_speed_mbps
    ) VALUES (v_ixp_id, v_operator_id, 'PEERINGDB', 2, 0, 3, 0, 0);
    RAISE EXCEPTION 'rs_peer_port_count > port_count accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_ixp_members (
        ixp_id, operator_id, source_key, port_count, operational_port_count,
        rs_peer_port_count, declared_speed_mbps, operational_speed_mbps
    ) VALUES (v_ixp_id, v_operator_id, 'PEERINGDB', 2, 0, 0, 140, 150);
    RAISE EXCEPTION 'operational_speed_mbps > declared_speed_mbps accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_ixp_members (
        ixp_id, operator_id, source_key, port_count, operational_port_count,
        rs_peer_port_count, declared_speed_mbps, operational_speed_mbps
    ) VALUES (v_ixp_id, v_operator_id, 'PEERINGDB', -1, 0, 0, 0, 0);
    RAISE EXCEPTION 'negative port_count accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_ixp_members (
        ixp_id, operator_id, source_key, port_count, operational_port_count,
        rs_peer_port_count, declared_speed_mbps, operational_speed_mbps
    ) VALUES (v_ixp_id, v_operator_id, 'PEERINGDB', 2, 0, 0, -1, 0);
    RAISE EXCEPTION 'negative declared_speed_mbps accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_ixp_facilities (ixp_id, facility_id, source_key)
  VALUES (v_ixp_id, v_facility_id, 'PEERINGDB');

  BEGIN
    INSERT INTO network_ixp_facilities (ixp_id, facility_id, source_key)
    VALUES (v_ixp_id, v_facility_id, 'PEERINGDB');
    RAISE EXCEPTION 'duplicate network_ixp_facilities PK accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_import_runs (
        source_key, import_kind, dataset_name, status
    ) VALUES ('PEERINGDB', 'X', 'bad-kind', 'RUNNING');
    RAISE EXCEPTION 'network_import_runs.import_kind X accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_import_runs (
        source_key, import_kind, dataset_name, status
    ) VALUES ('PEERINGDB', 'FACILITIES', 'bad-status', 'X');
    RAISE EXCEPTION 'network_import_runs.status X accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_import_runs (
      source_key, import_kind, dataset_name, status
  ) VALUES ('PEERINGDB', 'PERFORMANCE', 'check-performance', 'RUNNING');

  IF NOT EXISTS (
      SELECT 1 FROM network_import_runs
      WHERE source_key = 'PEERINGDB'
        AND import_kind = 'PERFORMANCE'
        AND dataset_name = 'check-performance'
  ) THEN
    RAISE EXCEPTION 'network_import_runs PERFORMANCE row not stored';
  END IF;
END $$;

-- 0063 consolidated network backbone: base route/landing/segment/bandwidth/
-- performance constraints, routing/outage/coverage/facility/history/curation
-- constraints, source seed statuses, enum extensions, and import_kind values.
DO $$
DECLARE
  v_route_id bigint;
  v_landing_city bigint;
  v_landing_external bigint;
  v_user uuid;
  v_watchdog uuid;
  v_rule_id bigint;
BEGIN
  IF EXISTS (
      SELECT 1 FROM source_catalog
      WHERE key = 'IT_AGCOM_COVERAGE'
        AND license_status = 'approved' AND NOT enabled AND NOT consent_required
  ) IS NOT TRUE THEN
    RAISE EXCEPTION 'IT_AGCOM_COVERAGE approved+disabled seed missing';
  END IF;
  IF EXISTS (
      SELECT 1 FROM source_catalog
      WHERE key = 'TELEGEOGRAPHY'
        AND license_status = 'pending' AND NOT enabled AND consent_required
  ) IS NOT TRUE THEN
    RAISE EXCEPTION 'TELEGEOGRAPHY pending+disabled consent seed missing';
  END IF;
  IF EXISTS (
      SELECT 1 FROM source_catalog
      WHERE key = 'OPEN_FIBRE_DATA'
        AND license_status = 'pending' AND NOT enabled AND NOT consent_required
  ) IS NOT TRUE THEN
    RAISE EXCEPTION 'OPEN_FIBRE_DATA pending+disabled seed missing';
  END IF;
  IF (SELECT count(*) FROM source_catalog WHERE key = 'OPENCELLID') <> 1
     OR NOT EXISTS (
       SELECT 1 FROM source_catalog
       WHERE key = 'OPENCELLID' AND enabled AND license_status = 'approved'
     ) THEN
    RAISE EXCEPTION 'OPENCELLID must remain approved+enabled without duplicate seed';
  END IF;
  IF (SELECT count(*) FROM source_catalog
      WHERE category = 'NETWORK_INFRA' AND key NOT LIKE 'TEST_%') <> 67 THEN
    RAISE EXCEPTION '0063/0069 NETWORK_INFRA source seed count is not 67';
  END IF;
  IF EXISTS (
      SELECT 1 FROM source_catalog
      WHERE license_status = 'approved' AND consent_required
        AND key NOT LIKE 'TEST_%'
  ) THEN
    RAISE EXCEPTION 'approved consent-required source accepted';
  END IF;
  IF (SELECT count(*) FROM source_catalog
      WHERE key IN (
        'IT_AGCOM_COVERAGE','OSPAR_ODIMS','ICES_DATA','UNEP_MAP',
        'GLOBAL_ENERGY_MONITOR','FCC_FSS','FCC_SUBMARINE_LANDING_LICENSES',
        'GREENCALCULUS_PUE_WUE','EDF_DC_BENCHMARKS','ENTSOE_TRANSPARENCY',
        'MARINE_REGIONS','NATURAL_EARTH'
      ) AND license_status = 'approved' AND NOT enabled) <> 12
     OR (SELECT count(*) FROM source_catalog
         WHERE key IN (
           'RPKI_RIPE','NLR_ESIF_BENCHMARKS','BGP_TOOLS','ISOC_PULSE',
           'BEACONDB','CEF_TEN_T','EU_BROADBAND_COVERAGE',
           'EU_DESI_DIGITAL_DECADE','EU_NATIONAL_COVERAGE','TOPOLOGY_ZOO'
         ) AND license_status = 'pending' AND NOT enabled
           AND NOT consent_required) <> 10
     OR (SELECT count(*) FROM source_catalog
         WHERE key IN (
           'TELEGEOGRAPHY','INFRAPEDIA','DATACENTER_MAP','SUBMARINE_NETWORKS',
           'ITU_BBMAPS','IX_F_IXPDB','BAXTEL','CLOUDSCENE','DATACENTERS_COM',
           'FIBERLOCATOR','LIGHTSOURCE','VETRO_FIBERMAP','CAIDA_AS_RANK',
           'CAIDA_ITDK','CLOUD_CDN_POPS','ITU_SNS','FACILITY_ENERGY_PUBLIC'
         ) AND license_status = 'pending' AND NOT enabled
           AND consent_required) <> 17 THEN
    RAISE EXCEPTION 'restored source seed matrix (12/10/17) mismatch';
  END IF;

  INSERT INTO network_routes (
      source_key, external_id, name, normalized_name, route_type, status,
      cross_border, owners, length_km, capacity_gbps, fiber_pairs, rfs_year,
      confidence
  ) VALUES (
      'OSM', 'check63-route', 'Check 63 Route', 'check 63 route',
      'TERRESTRIAL_FIBER', 'ACTIVE', true, ARRAY['Check Operator'],
      100.50, 400.00, 24, 2024, 'HIGH'
  ) RETURNING id INTO v_route_id;

  BEGIN
    INSERT INTO network_routes (
        source_key, external_id, name, normalized_name, route_type, status,
        owners, confidence
    ) VALUES (
        'OSM', 'check63-route-email', 'Bad Owners', 'bad owners',
        'TERRESTRIAL_FIBER', 'ACTIVE', ARRAY['a@b.pl'], 'LOW'
    );
    RAISE EXCEPTION 'route owners with email accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_routes (
        source_key, external_id, name, normalized_name, route_type, status,
        owners, confidence
    ) VALUES (
        'OSM', 'check63-route-many', 'Too Many Owners', 'too many owners',
        'TERRESTRIAL_FIBER', 'ACTIVE',
        ARRAY['o1','o2','o3','o4','o5','o6','o7','o8','o9','o10','o11',
              'o12','o13','o14','o15','o16','o17','o18','o19','o20','o21'],
        'LOW'
    );
    RAISE EXCEPTION 'route with 21 owners accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_landing_points (
      source_key, external_id, name, country_code, scope, location_precision,
      status
  ) VALUES (
      'HELCOM_CABLES', 'check63-landing-city', 'Check City Landing', 'PL',
      'EUROPE', 'CITY', 'ACTIVE'
  ) RETURNING id INTO v_landing_city;

  INSERT INTO network_landing_points (
      source_key, external_id, name, country_code, scope, external_country_code,
      external_country_name, location_precision, status
  ) VALUES (
      'HELCOM_CABLES', 'check63-landing-us', 'Check US Landing', NULL,
      'EXTERNAL', 'US', 'United States', 'UNKNOWN', 'ACTIVE'
  ) RETURNING id INTO v_landing_external;

  BEGIN
    INSERT INTO network_landing_points (
        source_key, external_id, name, country_code, scope, location_precision,
        status
    ) VALUES (
        'HELCOM_CABLES', 'check63-landing-exact-null', 'Exact Null', 'PL',
        'EUROPE', 'EXACT_PUBLIC', 'ACTIVE'
    );
    RAISE EXCEPTION 'EXACT_PUBLIC landing without location accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_landing_points (
        source_key, external_id, name, scope, location_precision, status
    ) VALUES (
        'HELCOM_CABLES', 'check63-landing-europe-none', 'Europe None',
        'EUROPE', 'UNKNOWN', 'ACTIVE'
    );
    RAISE EXCEPTION 'EUROPE landing without country accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_landing_points (
        source_key, external_id, name, country_code, scope,
        external_country_code, external_country_name, location_precision, status
    ) VALUES (
        'HELCOM_CABLES', 'check63-landing-external-pl', 'External PL', 'PL',
        'EXTERNAL', 'US', 'United States', 'UNKNOWN', 'ACTIVE'
    );
    RAISE EXCEPTION 'EXTERNAL landing with country_code accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_route_landings (route_id, landing_id, source_key, sequence)
  VALUES (v_route_id, v_landing_city, 'HELCOM_CABLES', 1);

  INSERT INTO network_route_segments (
      route_id, source_key, external_id, from_landing_id, to_landing_id,
      geometry_kind, is_approximate, geom, confidence
  ) VALUES (
      v_route_id, 'OSM', 'check63-segment', v_landing_city, v_landing_external,
      'SOURCE_GEOMETRY', false, ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326),
      'HIGH'
  );

  BEGIN
    INSERT INTO network_route_segments (
        route_id, source_key, external_id, from_landing_id, geometry_kind,
        is_approximate, geom, confidence
    ) VALUES (
        v_route_id, 'OSM', 'check63-segment-bad-approx', v_landing_city,
        'SOURCE_GEOMETRY', true, ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326),
        'LOW'
    );
    RAISE EXCEPTION 'approximate mismatch segment accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_route_segments (
      route_id, source_key, external_id, from_landing_id, geometry_kind,
      is_approximate, geom, confidence
  ) VALUES (
      v_route_id, 'OSM', NULL, v_landing_city, 'STRAIGHT_APPROX', true,
      ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'LOW'
  );
  BEGIN
    INSERT INTO network_route_segments (
        route_id, source_key, external_id, from_landing_id, geometry_kind,
        is_approximate, geom, confidence
    ) VALUES (
        v_route_id, 'OSM', NULL, v_landing_city, 'STRAIGHT_APPROX', true,
        ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'LOW'
    );
    RAISE EXCEPTION 'duplicate NULL external_id segment accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_route_segments (
        route_id, source_key, external_id, geometry_kind, is_approximate,
        geom, confidence
    ) VALUES (
        v_route_id, 'OSM', 'check63-segment-no-endpoint', 'STRAIGHT_APPROX',
        true, ST_GeomFromText('LINESTRING(21 52, 22 53)', 4326), 'LOW'
    );
    RAISE EXCEPTION 'segment without endpoint accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_country_bandwidth (
      country_code, year, indicator, value, unit, source_key
  ) VALUES ('PL', 2024, 'IT.NET.BNDW', 123.45, 'Mbps', 'WORLD_BANK_BANDWIDTH');

  BEGIN
    INSERT INTO network_country_bandwidth (
        country_code, year, indicator, value, unit, source_key
    ) VALUES ('PL', 2023, 'IT.NET.BNDW.PC', 50, 'Mbps', 'WORLD_BANK_BANDWIDTH');
    RAISE EXCEPTION 'bandwidth wrong unit accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_country_bandwidth (
        country_code, year, indicator, value, unit, source_key
    ) VALUES ('PL', 1999, 'IT.NET.BNDW', 50, 'Mbps', 'WORLD_BANK_BANDWIDTH');
    RAISE EXCEPTION 'bandwidth year 1999 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_performance_samples (
      source_key, country_code, network_kind, period_start, period_end,
      sample_count, median_download_mbps, operator_key
  ) VALUES (
      'MLAB_NDT', 'PL', 'FIXED', '2026-01-01', '2026-01-31', 100, 120.5, ''
  );

  BEGIN
    INSERT INTO network_performance_samples (
        source_key, country_code, network_kind, period_start, period_end,
        sample_count, median_download_mbps, operator_key
    ) VALUES (
        'MLAB_NDT', 'PL', 'FIXED', '2026-02-01', '2026-02-28', 99, 120.5, ''
    );
    RAISE EXCEPTION 'performance sample_count 99 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_performance_samples (
        source_key, country_code, network_kind, period_start, period_end,
        sample_count, median_download_mbps, operator_key
    ) VALUES (
        'MLAB_NDT', 'PL', 'FIXED', '2026-03-10', '2026-03-01', 100, 120.5, ''
    );
    RAISE EXCEPTION 'inverted performance period accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_performance_samples (
        source_key, country_code, network_kind, period_start, period_end,
        sample_count, operator_key
    ) VALUES ('MLAB_NDT', 'PL', 'FIXED', '2026-04-01', '2026-04-30', 100, '');
    RAISE EXCEPTION 'performance sample without any metric accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_performance_samples (
        source_key, country_code, network_kind, period_start, period_end,
        sample_count, median_download_mbps, operator_key, operator_name
    ) VALUES (
        'MLAB_NDT', 'PL', 'FIXED', '2026-05-01', '2026-05-31', 100, 120.5,
        'op', 'a@b'
    );
    RAISE EXCEPTION 'performance operator email accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_asns (asn, name, normalized_name, source_key)
  VALUES (64500, 'Check ASN', 'check asn', 'ROUTEVIEWS')
  RETURNING id INTO v_route_id;
  INSERT INTO network_asns (asn, name, normalized_name, source_key)
  VALUES (64501, 'Check ASN 2', 'check asn 2', 'ROUTEVIEWS');

  BEGIN
    INSERT INTO network_asns (asn, name, normalized_name, source_key)
    VALUES (0, 'Bad ASN', 'bad asn', 'ROUTEVIEWS');
    RAISE EXCEPTION 'ASN 0 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_prefixes (
      prefix, af, origin_asn, origin_asn_id, source_key, observed_at
  ) VALUES ('198.51.100.0/24', 4, 64500, v_route_id, 'ROUTEVIEWS', '2026-12-18');

  BEGIN
    INSERT INTO network_prefixes (
        prefix, af, origin_asn, source_key, observed_at
    ) VALUES ('198.51.101.0/24', 6, 64500, 'ROUTEVIEWS', '2026-12-18');
    RAISE EXCEPTION 'prefix family mismatch accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_peering_edges (
        from_asn_id, to_asn_id, relationship, source_key, observed_at
    ) VALUES (v_route_id, v_route_id, 'PEER', 'ROUTEVIEWS', '2026-12-18');
    RAISE EXCEPTION 'self peering edge accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_routing_observations (
        source_key, collector, peer_asn, prefix, as_path, observed_at
    ) VALUES (
        'ROUTEVIEWS', 'rrc00', 64500, '198.51.100.0/24',
        ARRAY(SELECT 64500 FROM generate_series(1, 65)), '2026-12-18T12:00:00Z'
    );
    RAISE EXCEPTION 'as_path with 65 entries accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_routing_observations (
      source_key, collector, peer_asn, prefix, as_path, origin_asn, observed_at
  ) VALUES (
      'ROUTEVIEWS', 'rrc00', 64500, '198.51.100.0/24',
      ARRAY[64500, 64501]::bigint[], 64501, '2026-12-18T12:00:00Z'
  );

  INSERT INTO network_outage_events (
      source_key, external_id, title, scope, country_code, detected_at
  ) VALUES (
      'CLOUDFLARE_RADAR', 'check63-outage', 'Check outage', 'COUNTRY', 'PL',
      '2026-12-18T10:00:00Z'
  );

  BEGIN
    INSERT INTO network_outage_events (
        source_key, external_id, title, scope, country_code, asn, detected_at
    ) VALUES (
        'CLOUDFLARE_RADAR', 'check63-outage-bad', 'Bad outage', 'COUNTRY',
        'PL', 64500, '2026-12-18T10:00:00Z'
    );
    RAISE EXCEPTION 'outage COUNTRY with ASN accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_outage_events (
        source_key, external_id, title, scope, asn, started_at, ended_at,
        detected_at
    ) VALUES (
        'CLOUDFLARE_RADAR', 'check63-outage-dates', 'Bad dates', 'ASN', 64500,
        '2026-12-18T12:00:00Z', '2026-12-18T11:00:00Z',
        '2026-12-18T10:00:00Z'
    );
    RAISE EXCEPTION 'outage ended before started accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_network_metrics (
      source_key, scope, entity_code, metric, period_start, period_end,
      value, unit
  ) VALUES (
      'OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX',
      '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 1.5, 'percent'
  );

  BEGIN
    INSERT INTO network_network_metrics (
        source_key, scope, entity_code, metric, period_start, period_end,
        value, unit
    ) VALUES (
        'OONI', 'COUNTRY', 'PL', 'ANOMALY_INDEX',
        '2026-12-03T00:00:00Z', '2026-12-02T00:00:00Z', 1.5, 'percent'
    );
    RAISE EXCEPTION 'network metric inverted period accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_ixp_traffic_samples (
      source_key, ixp_external_id, metric, period_start, period_end, value,
      sample_kind
  ) VALUES (
      'PCH_IXP_DIRECTORY', 'check63-ixp', 'TRAFFIC_GBPS_AVG',
      '2026-12-01', '2026-12-02', 123.456, 'PUBLIC_STATS'
  );

  BEGIN
    INSERT INTO network_ixp_traffic_samples (
        source_key, ixp_external_id, metric, period_start, period_end, value,
        sample_kind
    ) VALUES (
        'PCH_IXP_DIRECTORY', 'check63-ixp', 'TRAFFIC_GBPS_AVG',
        '2026-12-03', '2026-12-02', 1, 'PUBLIC_STATS'
    );
    RAISE EXCEPTION 'IXP traffic inverted period accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_coverage_units (
      source_key, country_code, unit_code, unit_name, level, geom
  ) VALUES (
      'ARCEP_COVERAGE', 'FR', 'check63-unit', 'Check Unit', 'LAU',
      ST_Multi(ST_GeomFromText(
          'POLYGON((2.2 48.8, 2.5 48.8, 2.5 49.0, 2.2 49.0, 2.2 48.8))', 4326
      ))
  ) RETURNING id INTO v_route_id;

  BEGIN
    INSERT INTO network_coverage_units (
        source_key, country_code, unit_code, unit_name, level
    ) VALUES ('ARCEP_COVERAGE', 'FR', 'check63-unit-bad', 'Bad', 'X');
    RAISE EXCEPTION 'coverage unit level X accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_coverage_stats (
      unit_id, source_key, technology, metric, value, unit, period_date,
      geography_type
  ) VALUES (
      v_route_id, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', 75.5, 'percent',
      '2026-09-30', 'PREMISES'
  );

  BEGIN
    INSERT INTO network_coverage_stats (
        unit_id, source_key, technology, metric, value, unit, period_date
    ) VALUES (
        v_route_id, 'ARCEP_COVERAGE', 'FTTH', 'COVERAGE_PCT', -1, 'percent',
        '2026-09-30'
    );
    RAISE EXCEPTION 'coverage stat negative value accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_coverage_stats (
        unit_id, source_key, technology, metric, value, unit, period_date
    ) VALUES (
        v_route_id, 'ARCEP_COVERAGE', 'X', 'COVERAGE_PCT', 1, 'percent',
        '2026-09-30'
    );
    RAISE EXCEPTION 'coverage stat technology X accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_facilities (
      source_key, external_id, name, facility_type, country_code,
      location_precision, status
  ) VALUES (
      'PEERINGDB', 'check63-facility', 'Check 63 Facility', 'DATACENTER',
      'PL', 'UNKNOWN', 'ACTIVE'
  ) RETURNING id INTO v_route_id;

  INSERT INTO network_facility_energy (
      facility_id, source_key, metric, value, unit, period_year, provenance,
      source_url
  ) VALUES (
      v_route_id, 'WRI_POWER_PLANTS', 'PUE', 1.25, 'ratio', 2024, 'SOURCE',
      'https://example.test/disclosure'
  );

  BEGIN
    INSERT INTO network_facility_energy (
        facility_id, source_key, metric, value, unit, period_year, provenance
    ) VALUES (
        v_route_id, 'WRI_POWER_PLANTS', 'PUE', 0.9, 'ratio', 2023, 'SOURCE'
    );
    RAISE EXCEPTION 'facility PUE below 1 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_facility_energy (
        facility_id, source_key, metric, value, unit, period_year, provenance,
        source_url
    ) VALUES (
        v_route_id, 'WRI_POWER_PLANTS', 'IT_POWER_KW', 10, 'kW', 2022,
        'SOURCE', 'https://example.test/@bad'
    );
    RAISE EXCEPTION 'facility source_url with @ accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_facility_context (
      facility_id, source_key, context_type, value, unit, period_year,
      provenance
  ) VALUES (
      v_route_id, 'WRI_POWER_PLANTS', 'POWER_PLANT_PROXIMITY', 12.5, 'km',
      2021, 'DERIVED'
  );

  BEGIN
    INSERT INTO network_facility_context (
        facility_id, source_key, context_type, value, unit, period_year,
        provenance
    ) VALUES (
        v_route_id, 'WRI_POWER_PLANTS', 'POWER_PLANT_PROXIMITY', 1, 'km',
        2101, 'DERIVED'
    );
    RAISE EXCEPTION 'facility context year 2101 accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_entity_snapshots (
      entity_type, entity_id, source_key, snapshot_date, safe_state
  ) VALUES ('ROUTE', v_route_id, 'OSM', '2026-12-18', '{"name":"Check"}'::jsonb);

  BEGIN
    INSERT INTO network_entity_snapshots (
        entity_type, entity_id, source_key, snapshot_date, safe_state
    ) VALUES ('ROUTE', v_route_id, 'OSM', '2026-12-19', '[]'::jsonb);
    RAISE EXCEPTION 'snapshot non-object safe_state accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_change_events (
      entity_type, entity_id, entity_key, source_key, change_kind,
      changed_fields, before, after, snapshot_date
  ) VALUES (
      'ROUTE', v_route_id, 'route:check63', 'OSM', 'UPDATED',
      ARRAY['name'], '{"name":"Old"}'::jsonb, '{"name":"New"}'::jsonb,
      '2026-12-18'
  );

  BEGIN
    INSERT INTO network_change_events (
        entity_type, entity_id, source_key, change_kind, snapshot_date
    ) VALUES ('ROUTE', v_route_id, 'OSM', 'X', '2026-12-19');
    RAISE EXCEPTION 'unknown change_kind accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_trend_points (
      entity_type, entity_key, metric, period_date, value, unit, source_key
  ) VALUES (
      'COUNTRY', 'PL', 'routes_active', '2026-12-18', 10, 'count', 'OSM'
  );

  BEGIN
    INSERT INTO network_trend_points (
        entity_type, entity_key, metric, period_date, value, unit, source_key
    ) VALUES (
        'COUNTRY', 'PL', 'not_a_metric', '2026-12-19', 10, 'count', 'OSM'
    );
    RAISE EXCEPTION 'unknown trend metric accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO users (username, password_hash, role)
  VALUES ('check63-network-user', 'not-a-real-hash', 'user')
  RETURNING id INTO v_user;
  INSERT INTO watchdogs (
      user_id, name, channel_type, target_endpoint, teryt_code, event_types
  ) VALUES (
      v_user, 'Check 63 watchdog', 'DISCORD_WEBHOOK',
      'https://discord.com/api/webhooks/1/token', '1465', ARRAY['NETWORK_CHANGE']
  ) RETURNING id INTO v_watchdog;

  INSERT INTO network_watchlist (
      user_id, watchdog_id, entity_type, entity_key, change_filter
  ) VALUES (v_user, v_watchdog, 'ROUTE', 'route:check63', 'ROUTE_CHANGED');

  BEGIN
    INSERT INTO network_watchlist (
        user_id, watchdog_id, entity_type, entity_key, change_filter
    ) VALUES (v_user, v_watchdog, 'ROUTE', 'route:check63', 'ROUTE_CHANGED');
    RAISE EXCEPTION 'duplicate network_watchlist row accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  INSERT INTO alert_events (
      watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
      dedupe_key
  ) VALUES (
      v_watchdog, v_user, 'NETWORK_CHANGE', 'NETWORK', 'route:check63',
      'Network change', 'Safe network change alert', repeat('6', 64)
  );

  BEGIN
    INSERT INTO alert_events (
        watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
        dedupe_key
    ) VALUES (
        v_watchdog, v_user, 'NETWORK_CHANGE', 'BOGUS', 'route:check63',
        'Bad entity', 'Bad entity alert', repeat('7', 64)
    );
    RAISE EXCEPTION 'unknown alert entity type accepted after 0063';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO user_favorites (user_id, entity_type, entity_key)
  VALUES
      (v_user, 'STATION', 'station-1'),
      (v_user, 'NETWORK_CITY', 'city-1'),
      (v_user, 'NETWORK_ROUTE', 'route-1'),
      (v_user, 'NETWORK_IXP', 'ixp-1'),
      (v_user, 'NETWORK_ASN', '64500'),
      (v_user, 'NETWORK_LANDING', 'landing-1'),
      (v_user, 'NETWORK_FACILITY', 'facility-1');

  BEGIN
    INSERT INTO user_favorites (user_id, entity_type, entity_key)
    VALUES (v_user, 'BOGUS', 'bogus-1');
    RAISE EXCEPTION 'unknown user favorite type accepted after 0063';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_curation_rules (
      action, entity_type, entity_id, reason, actor_user_id
  ) VALUES ('SUPPRESS', 'ROUTE', 1, 'Check 63 suppression', v_user)
  RETURNING id INTO v_rule_id;

  BEGIN
    INSERT INTO network_curation_rules (
        action, entity_type, entity_id, target_id, reason
    ) VALUES ('SUPPRESS', 'ROUTE', 1, 2, 'Bad target');
    RAISE EXCEPTION 'SUPPRESS with target_id accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  BEGIN
    INSERT INTO network_curation_rules (
        action, entity_type, entity_id, target_id, reason
    ) VALUES ('MERGE', 'ROUTE', 1, 1, 'Self merge');
    RAISE EXCEPTION 'MERGE self target accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;

  INSERT INTO network_curation_rules (
      action, entity_type, entity_id, target_id, reason
  ) VALUES ('MERGE', 'ROUTE', 2, 3, 'Check 63 merge');

  BEGIN
    INSERT INTO network_curation_rules (
        action, entity_type, entity_id, target_id, reason
    ) VALUES ('MERGE', 'ROUTE', 2, 3, 'Duplicate active merge');
    RAISE EXCEPTION 'duplicate active curation rule accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;

  INSERT INTO network_curation_rules (
      action, entity_type, conflict_key, reason
  ) VALUES ('DISMISS_CONFLICT', 'CONFLICT', 'sha256:check63', 'Check 63 dismiss');

END $$;

DO $$
DECLARE
  v_kind text;
BEGIN
  FOREACH v_kind IN ARRAY ARRAY[
      'ROUTING','METRICS','COVERAGE','ENERGY','HISTORY','CURATION'
  ] LOOP
    INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
    VALUES ('ROUTEVIEWS', v_kind, 'check63-' || v_kind, 'RUNNING');
  END LOOP;

  BEGIN
    INSERT INTO network_import_runs (source_key, import_kind, dataset_name, status)
    VALUES ('ROUTEVIEWS', 'X', 'check63-bad-kind', 'RUNNING');
    RAISE EXCEPTION 'network_import_runs.import_kind X accepted after 0063';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

ROLLBACK;
