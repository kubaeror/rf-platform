-- Phase C4: satellite catalog (CelesTrak GP) and SatNOGS transponders.
--
-- `satellites` is the canonical row per NORAD catalog ID. CelesTrak owns the
-- orbital columns (`tle_*`, `omm`) and group categories; SatNOGS owns the
-- descriptive metadata (`operator`, `launched`, `decayed`, ...) and the
-- `satellite_transponders` rows. Neither worker overwrites the other's
-- columns.
--
-- TLE lines are nullable: catalog numbers >= 100000 (six digits) cannot be
-- represented in fixed-width TLE, while their OMM/CSV row is still complete.
-- C4 stores the OMM row for every CelesTrak object and defers positions/SGP4
-- to a later phase.
--
-- `satellite_transponders` is a soft-pruned snapshot: a transmitter that
-- disappears from a complete SatNOGS snapshot gets `withdrawn_at` instead of
-- being deleted, so API history and citations remain stable.
--
-- This migration adds two sources and two workers. Update
-- `api_server::EXPECTED_SCHEMA_VERSION` to 28 in the same change.

CREATE TABLE satellites (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    norad_cat_id bigint NOT NULL,
    norad_follow_id bigint,
    satnogs_sat_id text,
    name text NOT NULL,
    alt_names text,
    status text NOT NULL DEFAULT 'UNKNOWN',
    categories text[] NOT NULL DEFAULT '{}'::text[],
    launched date,
    decayed date,
    operator text,
    countries text,
    website text,

    -- CelesTrak-owned orbital fields. TLE lines stay nullable because objects
    -- with six-digit catalog numbers have no TLE representation.
    tle_line1 text,
    tle_line2 text,
    tle_epoch timestamptz,
    tle_source text,
    tle_license text,
    tle_attribution text,
    tle_fetched_at timestamptz,
    omm jsonb,

    -- SatNOGS-owned descriptive provenance.
    metadata_source text,
    metadata_license text,
    metadata_attribution text,

    -- Full source row for provenance/debugging; never exposed by the API.
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,

    fetched_at timestamptz NOT NULL DEFAULT now(),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT satellites_norad_cat_id_chk CHECK (norad_cat_id > 0),
    CONSTRAINT satellites_status_chk CHECK (
        status IN ('IN_ORBIT', 'FUTURE', 'RE_ENTERED', 'LAUNCH_FAILED', 'UNKNOWN')
    ),
    CONSTRAINT satellites_tle_pair_chk CHECK (
        (tle_line1 IS NULL) = (tle_line2 IS NULL)
    ),
    CONSTRAINT satellites_tle_epoch_chk CHECK (
        tle_line1 IS NULL OR tle_epoch IS NOT NULL
    ),
    CONSTRAINT satellites_tle_length_chk CHECK (
        (tle_line1 IS NULL AND tle_line2 IS NULL)
        OR (char_length(tle_line1) = 69 AND char_length(tle_line2) = 69)
    ),
    CONSTRAINT satellites_norad_cat_id_uq UNIQUE (norad_cat_id)
);

CREATE UNIQUE INDEX satellites_satnogs_sat_id_uq
    ON satellites (satnogs_sat_id)
    WHERE satnogs_sat_id IS NOT NULL;
CREATE INDEX satellites_norad_follow_idx ON satellites (norad_follow_id);
CREATE INDEX satellites_name_trgm
    ON satellites USING gin (name gin_trgm_ops);
CREATE INDEX satellites_alt_names_trgm
    ON satellites USING gin (alt_names gin_trgm_ops);
CREATE INDEX satellites_categories_gin ON satellites USING gin (categories);
CREATE INDEX satellites_status_idx ON satellites (status);
CREATE INDEX satellites_tle_epoch_idx ON satellites (tle_epoch);

CREATE TABLE satellite_transponders (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    satellite_id uuid NOT NULL REFERENCES satellites (id) ON DELETE CASCADE,
    source text NOT NULL DEFAULT 'SATNOGS',
    source_uuid text NOT NULL,
    description text NOT NULL,
    transmitter_type text NOT NULL,
    mode text,
    mode_id integer,
    uplink_mode text,
    uplink_low_hz bigint,
    uplink_high_hz bigint,
    downlink_low_hz bigint,
    downlink_high_hz bigint,
    uplink_drift_ppb integer,
    downlink_drift_ppb integer,
    uplink_drifted_hz bigint,
    downlink_drifted_hz bigint,
    baud double precision,
    invert boolean NOT NULL DEFAULT false,
    status text NOT NULL,
    service text,
    iaru_coordination text,
    iaru_coordination_url text,
    frequency_violation boolean NOT NULL DEFAULT false,
    unconfirmed boolean NOT NULL DEFAULT false,
    citation text,
    license text NOT NULL DEFAULT 'CC BY-SA 4.0',
    attribution text NOT NULL DEFAULT 'SatNOGS DB contributors / Libre Space Foundation',
    source_updated_at timestamptz,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    last_seen_at timestamptz NOT NULL DEFAULT now(),
    withdrawn_at timestamptz,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),

    -- Range columns keep frequency search indexable: `downlink_range @> query`
    -- and `downlink_range && query_range`. A null high bound becomes a point.
    downlink_range int8range GENERATED ALWAYS AS (
        CASE
            WHEN downlink_low_hz IS NULL THEN NULL
            ELSE int8range(
                downlink_low_hz,
                COALESCE(downlink_high_hz, downlink_low_hz),
                '[]'
            )
        END
    ) STORED,
    uplink_range int8range GENERATED ALWAYS AS (
        CASE
            WHEN uplink_low_hz IS NULL THEN NULL
            ELSE int8range(
                uplink_low_hz,
                COALESCE(uplink_high_hz, uplink_low_hz),
                '[]'
            )
        END
    ) STORED,

    CONSTRAINT satellite_transponders_source_uuid_uq
        UNIQUE (source, source_uuid),
    CONSTRAINT satellite_transponders_source_uuid_chk
        CHECK (length(source_uuid) > 0),
    CONSTRAINT satellite_transponders_type_chk
        CHECK (transmitter_type IN ('Transmitter', 'Transceiver', 'Transponder')),
    CONSTRAINT satellite_transponders_status_chk
        CHECK (status IN ('active', 'inactive', 'invalid')),
    CONSTRAINT satellite_transponders_uplink_chk CHECK (
        uplink_low_hz IS NULL OR uplink_low_hz > 0
    ),
    CONSTRAINT satellite_transponders_downlink_chk CHECK (
        downlink_low_hz IS NULL OR downlink_low_hz > 0
    ),
    CONSTRAINT satellite_transponders_uplink_order_chk CHECK (
        uplink_high_hz IS NULL
        OR (uplink_low_hz IS NOT NULL AND uplink_high_hz >= uplink_low_hz)
    ),
    CONSTRAINT satellite_transponders_downlink_order_chk CHECK (
        downlink_high_hz IS NULL
        OR (downlink_low_hz IS NOT NULL AND downlink_high_hz >= downlink_low_hz)
    ),
    CONSTRAINT satellite_transponders_mode_id_chk CHECK (
        mode_id IS NULL OR mode_id > 0
    ),
    CONSTRAINT satellite_transponders_baud_chk CHECK (
        baud IS NULL OR baud >= 0
    ),
    CONSTRAINT satellite_transponders_withdrawn_chk CHECK (
        withdrawn_at IS NULL OR withdrawn_at >= created_at
    )
);

CREATE INDEX satellite_transponders_satellite_idx
    ON satellite_transponders (satellite_id);
CREATE INDEX satellite_transponders_active_satellite_idx
    ON satellite_transponders (satellite_id)
    WHERE withdrawn_at IS NULL AND status = 'active';
CREATE INDEX satellite_transponders_downlink_gist
    ON satellite_transponders USING gist (downlink_range);
CREATE INDEX satellite_transponders_uplink_gist
    ON satellite_transponders USING gist (uplink_range);
CREATE INDEX satellite_transponders_mode_idx
    ON satellite_transponders (lower(mode));
CREATE INDEX satellite_transponders_status_idx
    ON satellite_transponders (status);

CREATE TRIGGER satellites_set_updated_at
    BEFORE UPDATE ON satellites
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER satellite_transponders_set_updated_at
    BEFORE UPDATE ON satellite_transponders
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------------------------------------------------------------------------
-- Source and worker catalog seeds.
--
-- daily_budget counts worker reservations, not subrequests: each CelesTrak run
-- makes four group requests under one reservation, and each SatNOGS run makes
-- two endpoint requests under one reservation.
-- ---------------------------------------------------------------------------
INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     license_status, data_freshness, acquisition_mode, bulk_source_url,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence,
     terms_url)
VALUES
    (
        'CELESTRAK', 'CelesTrak GP', 'EXTERNAL_STATIC',
        'USSF GP public data; CelesTrak usage policy',
        'CelesTrak / Dr. T.S. Kelso', true, 'FREE_NO_KEY', true,
        'approved', 'HOURLY', 'AUTO_BULK',
        'https://celestrak.org/NORAD/elements/gp.php?GROUP=active&FORMAT=csv',
        21600, 4, 43200, 'HIGH',
        'https://celestrak.org/usage-policy.php'
    ),
    (
        'SATNOGS', 'SatNOGS DB', 'EXTERNAL_STATIC',
        'CC BY-SA 4.0',
        'SatNOGS DB contributors / Libre Space Foundation', true,
        'FREE_NO_KEY', true, 'approved', 'DAILY', 'AUTO_BULK',
        'https://db.satnogs.org/api/satellites/?format=json',
        86400, 4, 129600, 'MEDIUM',
        'https://db.satnogs.org/about/'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, endpoint, schedule, priority, enabled,
     needs_network, needs_secrets, retention_days)
VALUES
    (
        'celestrak-worker', 'CELESTRAK', 'EXTERNAL_STATIC', 'SATELLITES',
        'FETCH_SYNC', 'HTTP_CSV', 'service', 'interval',
        'https://celestrak.org/NORAD/elements/gp.php?GROUP=active&FORMAT=csv',
        '21600s', 220, true, true, false, NULL
    ),
    (
        'satnogs-worker', 'SATNOGS', 'EXTERNAL_STATIC', 'SATELLITES',
        'FETCH_SYNC', 'HTTP_JSON', 'service', 'interval',
        'https://db.satnogs.org/api/satellites/?format=json',
        '86400s', 230, true, true, false, NULL
    )
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('CELESTRAK', 'HOURLY'), ('SATNOGS', 'DAILY')
ON CONFLICT (source_key) DO NOTHING;
