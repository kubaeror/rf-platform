//! Shared UKE DAB+ fixtures for the broadcast JSON and MVT tests.
//!
//! The fixture covers:
//! - a national MUXR3 network with two block layers and two current sites,
//! - a local MUXRL network reusing one of those sites,
//! - an experimental network whose permit has expired (one non-current
//!   transmitter, no current site).
//!
//! Every inserted row carries a `raw` marker that must never reach an API
//! response or a vector tile.

use sqlx::PgPool;

/// Marker stored in every `raw` column. No response may contain it.
pub const RAW_SENTINEL: &str = "RAW_SECRET_BROADCAST";

pub struct BroadcastFixtures {
    pub warsaw_site_id: i64,
    pub katowice_site_id: i64,
    pub wroclaw_site_id: i64,
}

pub async fn seed(pool: &PgPool) -> BroadcastFixtures {
    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now(), last_attempt_at = now(), stale = false
         WHERE source_key = 'UKE_DAB'",
    )
    .execute(pool)
    .await
    .expect("UKE_DAB freshness");

    let muxr3: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_networks
             (source_key, network_key, label, standard, operator, scope,
              is_experimental, raw)
         VALUES ('UKE_DAB', 'dab:muxr3', 'MUXR3', 'DAB', 'Polskie Radio',
                 'national', false, jsonb_build_object('marker', $1))
         RETURNING id",
    )
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("MUXR3 network");

    let muxrl: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_networks
             (source_key, network_key, label, standard, operator, scope,
              is_experimental, raw)
         VALUES ('UKE_DAB', 'dab:muxrl-warszawa', 'MUXRL Warszawa', 'DAB',
                 'Radio Eska', 'local', false, jsonb_build_object('marker', $1))
         RETURNING id",
    )
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("MUXRL network");

    let experimental: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_networks
             (source_key, network_key, label, standard, operator, scope,
              is_experimental, raw)
         VALUES ('UKE_DAB', 'dab:muxr-exp-wroclaw', 'MUXR-Exp Wrocław', 'DAB',
                 NULL, 'experimental', true, jsonb_build_object('marker', $1))
         RETURNING id",
    )
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("experimental network");

    let mux_11a: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_multiplexes
             (network_id, source_key, mux_key, block_or_channel, frequency_hz,
              bandwidth_hz, region_label, status, valid_from, valid_to, raw)
         VALUES ($1, 'UKE_DAB', 'dab:muxr3:11a', '11A', 216928000, 1536000,
                 'mazowieckie', 'active', '2020-01-01', '2030-12-31',
                 jsonb_build_object('marker', $2))
         RETURNING id",
    )
    .bind(muxr3)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("MUXR3 11A");

    sqlx::query(
        "INSERT INTO broadcast_multiplexes
             (network_id, source_key, mux_key, block_or_channel, frequency_hz,
              bandwidth_hz, region_label, status, valid_from, valid_to, raw)
         VALUES ($1, 'UKE_DAB', 'dab:muxr3:11b', '11B', 218640000, 1536000,
                 'śląskie', 'active', '2020-01-01', '2030-12-31',
                 jsonb_build_object('marker', $2))",
    )
    .bind(muxr3)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("MUXR3 11B");

    let mux_10b: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_multiplexes
             (network_id, source_key, mux_key, block_or_channel, frequency_hz,
              bandwidth_hz, region_label, status, valid_from, valid_to, raw)
         VALUES ($1, 'UKE_DAB', 'dab:muxrl-warszawa:10b', '10B', 209936000,
                 1536000, 'mazowieckie', 'active', '2022-01-01', '2030-06-30',
                 jsonb_build_object('marker', $2))
         RETURNING id",
    )
    .bind(muxrl)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("MUXRL 10B");

    let mux_exp: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_multiplexes
             (network_id, source_key, mux_key, block_or_channel, frequency_hz,
              bandwidth_hz, region_label, status, valid_from, valid_to, raw)
         VALUES ($1, 'UKE_DAB', 'dab:muxr-exp-wroclaw:12b', '12B', 225648000,
                 1536000, 'dolnośląskie', 'expired', '2023-01-01', '2026-01-01',
                 jsonb_build_object('marker', $2))
         RETURNING id",
    )
    .bind(experimental)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("experimental 12B");

    let warsaw_site_id: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_sites
             (source_key, external_id, name, location, voivodeship, city, address,
              site_type, height_amsl_m, raw)
         VALUES ('UKE_DAB', '1001', 'Warszawa, al. Jana Pawła II 22',
                 ST_SetSRID(ST_MakePoint(20.991, 52.239), 4326)::geography,
                 'mazowieckie', 'Warszawa', 'al. Jana Pawła II 22', 'RTCN', 120.5,
                 jsonb_build_object('marker', $1))
         RETURNING id",
    )
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("Warszawa site");

    let katowice_site_id: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_sites
             (source_key, external_id, name, location, voivodeship, city, address,
              site_type, height_amsl_m, raw)
         VALUES ('UKE_DAB', '1002', 'Katowice, ul. Mickiewicza 29',
                 ST_SetSRID(ST_MakePoint(19.023, 50.261), 4326)::geography,
                 'śląskie', 'Katowice', 'ul. Mickiewicza 29', 'RTCN', 340.0,
                 jsonb_build_object('marker', $1))
         RETURNING id",
    )
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("Katowice site");

    let wroclaw_site_id: i64 = sqlx::query_scalar(
        "INSERT INTO broadcast_sites
             (source_key, external_id, name, location, voivodeship, city, address,
              site_type, height_amsl_m, raw)
         VALUES ('UKE_DAB', '1003', 'Wrocław, ul. Ślężna 1',
                 ST_SetSRID(ST_MakePoint(17.032, 51.095), 4326)::geography,
                 'dolnośląskie', 'Wrocław', 'ul. Ślężna 1', 'other', NULL,
                 jsonb_build_object('marker', $1))
         RETURNING id",
    )
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("Wrocław site");

    let pattern = serde_json::json!(
        (0..36)
            .map(|step| serde_json::json!(step as f64 * 0.5))
            .collect::<Vec<_>>()
    )
    .to_string();

    sqlx::query(
        "INSERT INTO broadcast_transmitters
             (multiplex_id, site_id, source_key, decision_number, decision_date,
              permit_status, is_experimental, is_current, erp_watts, erp_dbw,
              antenna_height_agl_m, site_height_amsl_m, polarization,
              antenna_type, antenna_configuration, radiation_pattern, system,
              valid_from, valid_to, row_hash, raw)
         VALUES
             ($1, $2, 'UKE_DAB', 'DC.WRT.5101.1.2022', '2022-01-10',
              'Obowiązuje', false, true, 10000, 40, 120, 240, 'H',
              'DIR', 'A', $4::jsonb, 'T-DAB', '2020-01-01', '2030-12-31',
              repeat('1', 64), jsonb_build_object('marker', $5)),
             ($3, $2, 'UKE_DAB', 'DC.WRT.5101.2.2022', '2022-02-10',
              'Obowiązuje', false, true, 2000, 33, 100, 240, 'V',
              'DIR', 'B', NULL, 'T-DAB', '2022-01-01', '2030-06-30',
              repeat('2', 64), jsonb_build_object('marker', $5))",
    )
    .bind(mux_11a)
    .bind(warsaw_site_id)
    .bind(mux_10b)
    .bind(&pattern)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("Warszawa transmitters");

    sqlx::query(
        "INSERT INTO broadcast_transmitters
             (multiplex_id, site_id, source_key, decision_number, decision_date,
              permit_status, is_experimental, is_current, erp_watts, erp_dbw,
              antenna_height_agl_m, site_height_amsl_m, polarization,
              antenna_type, antenna_configuration, radiation_pattern, system,
              valid_from, valid_to, row_hash, raw)
         VALUES ($1, $2, 'UKE_DAB', 'DC.WRT.5201.1.2023', '2023-01-10',
                 'Obowiązuje', false, true, 5000, 37, 200, 340, 'H',
                 'DIR', 'C', NULL, 'T-DAB', '2023-01-01', '2030-12-31',
                 repeat('3', 64), jsonb_build_object('marker', $3))",
    )
    .bind(mux_11a)
    .bind(katowice_site_id)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("Katowice transmitter");

    sqlx::query(
        "INSERT INTO broadcast_transmitters
             (multiplex_id, site_id, source_key, decision_number, decision_date,
              permit_status, is_experimental, is_current, erp_watts, erp_dbw,
              antenna_height_agl_m, site_height_amsl_m, polarization,
              antenna_type, antenna_configuration, radiation_pattern, system,
              valid_from, valid_to, row_hash, raw)
         VALUES ($1, $2, 'UKE_DAB', 'DC.WRT.EXP.1.2023', '2023-02-10',
                 'Wygasło', true, false, 1000, 30, 80, 110, 'V',
                 'DIR', 'D', NULL, 'T-DAB', '2023-01-01', '2026-01-01',
                 repeat('4', 64), jsonb_build_object('marker', $3))",
    )
    .bind(mux_exp)
    .bind(wroclaw_site_id)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("Wrocław expired transmitter");

    BroadcastFixtures {
        warsaw_site_id,
        katowice_site_id,
        wroclaw_site_id,
    }
}

/// Close the UKE DAB source gate (disabled + pending licence).
pub async fn close_gate(pool: &PgPool) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = false, license_status = 'pending'
         WHERE key = 'UKE_DAB'",
    )
    .execute(pool)
    .await
    .expect("close UKE_DAB gate");
}

/// Reopen the UKE DAB source gate (enabled + approved licence).
pub async fn open_gate(pool: &PgPool) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved'
         WHERE key = 'UKE_DAB'",
    )
    .execute(pool)
    .await
    .expect("open UKE_DAB gate");
}

/// Counts of every UKE regulatory table the broadcast API must never write.
pub async fn regulatory_counts(pool: &PgPool) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT
             (SELECT count(*) FROM stations),
             (SELECT count(*) FROM station_channels),
             (SELECT count(*) FROM station_sources),
             (SELECT count(*) FROM station_history),
             (SELECT count(*) FROM network_sites)",
    )
    .fetch_one(pool)
    .await
    .expect("regulatory table counts")
}
