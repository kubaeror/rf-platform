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

ROLLBACK;
