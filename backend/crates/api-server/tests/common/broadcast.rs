//! Shared UKE DAB+ and DVB-T/T2 fixtures for the broadcast JSON and MVT tests.
//!
//! The DAB fixture covers:
//! - a national MUXR3 network with two block layers and two current sites,
//! - a local MUXRL network reusing one of those sites,
//! - an experimental network whose permit has expired (one non-current
//!   transmitter, no current site).
//!
//! The DVB fixture covers:
//! - a national MUX3 DVB-T2 network with a current and an expired layer,
//! - a national MUX8 DVB-T/T2 network on a 7 MHz VHF channel,
//! - local MUXL1 and cross-border MUX Litwa networks,
//! - one partial site with only an expired permit, one shared site where a
//!   current DVB transmitter sits next to a 5G transmitter, and one site whose
//!   only current transmitter is 5G next to an expired DVB permit,
//! - a stored 5G Broadcast experiment that must never leak into the DVB API or
//!   MVT layer.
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

/// Set the UKE DAB source gate to an explicit enabled/licence state.
pub async fn set_gate(pool: &PgPool, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $1, license_status = $2
         WHERE key = 'UKE_DAB'",
    )
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("set UKE_DAB gate");
}

/// Reopen the UKE DAB source gate (enabled + approved licence).
pub async fn open_gate(pool: &PgPool) {
    set_gate(pool, true, "approved").await;
}

pub const DVB_5G_NETWORK_KEY: &str = "dvb:5g-broadcast-eksperyment";

pub struct DvbFixtures {
    pub warsaw_site_id: i64,
    pub katowice_site_id: i64,
    pub wroclaw_site_id: i64,
    pub gdansk_5g_site_id: i64,
    pub opole_shared_site_id: i64,
    pub lodz_expired_5g_site_id: i64,
}

#[allow(clippy::too_many_arguments)]
async fn dvb_network(
    pool: &PgPool,
    network_key: &str,
    label: &str,
    standard: &str,
    scope: &str,
    operator: Option<&str>,
    is_experimental: bool,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO broadcast_networks
             (source_key, network_key, label, standard, operator, scope,
              is_experimental, raw)
         VALUES ('UKE_DVB', $1, $2, $3, $4, $5, $6,
                 jsonb_build_object('marker', $7))
         RETURNING id",
    )
    .bind(network_key)
    .bind(label)
    .bind(standard)
    .bind(operator)
    .bind(scope)
    .bind(is_experimental)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("DVB network")
}

#[allow(clippy::too_many_arguments)]
async fn dvb_multiplex(
    pool: &PgPool,
    network_id: i64,
    mux_key: &str,
    block: &str,
    frequency_hz: i64,
    bandwidth_hz: i32,
    region_label: &str,
    status: &str,
    valid_from: &str,
    valid_to: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO broadcast_multiplexes
             (network_id, source_key, mux_key, block_or_channel, frequency_hz,
              bandwidth_hz, region_label, status, valid_from, valid_to, raw)
         VALUES ($1, 'UKE_DVB', $2, $3, $4, $5, $6, $7, $8::date, $9::date,
                 jsonb_build_object('marker', $10))
         RETURNING id",
    )
    .bind(network_id)
    .bind(mux_key)
    .bind(block)
    .bind(frequency_hz)
    .bind(bandwidth_hz)
    .bind(region_label)
    .bind(status)
    .bind(valid_from)
    .bind(valid_to)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("DVB multiplex")
}

#[allow(clippy::too_many_arguments)]
async fn dvb_site(
    pool: &PgPool,
    external_id: &str,
    name: &str,
    lon: f64,
    lat: f64,
    voivodeship: &str,
    city: &str,
    address: &str,
    site_type: &str,
) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO broadcast_sites
             (source_key, external_id, name, location, voivodeship, city, address,
              site_type, raw)
         VALUES ('UKE_DVB', $1, $2,
                 ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography,
                 $5, $6, $7, $8, jsonb_build_object('marker', $9))
         RETURNING id",
    )
    .bind(external_id)
    .bind(name)
    .bind(lon)
    .bind(lat)
    .bind(voivodeship)
    .bind(city)
    .bind(address)
    .bind(site_type)
    .bind(RAW_SENTINEL)
    .fetch_one(pool)
    .await
    .expect("DVB site")
}

#[allow(clippy::too_many_arguments)]
async fn dvb_transmitter(
    pool: &PgPool,
    multiplex_id: i64,
    site_id: i64,
    decision_number: &str,
    permit_status: &str,
    is_current: bool,
    erp_watts: i64,
    system: &str,
    valid_from: &str,
    valid_to: &str,
    hash_digit: char,
) {
    let row_hash = hash_digit.to_string().repeat(64);

    sqlx::query(
        "INSERT INTO broadcast_transmitters
             (multiplex_id, site_id, source_key, decision_number, decision_date,
              permit_status, is_experimental, is_current, erp_watts, erp_dbw,
              antenna_height_agl_m, site_height_amsl_m, polarization,
              antenna_type, antenna_configuration, radiation_pattern, system,
              valid_from, valid_to, row_hash, raw)
         VALUES ($1, $2, 'UKE_DVB', $3, '2022-01-10', $4, false, $5, $6,
                 CASE WHEN $6 > 0 THEN 10 * log(10, $6::numeric / 1000) END,
                 100, 200, 'H', 'DIR', 'A', NULL, $7, $8::date, $9::date, $10,
                 jsonb_build_object('marker', $11))",
    )
    .bind(multiplex_id)
    .bind(site_id)
    .bind(decision_number)
    .bind(permit_status)
    .bind(is_current)
    .bind(erp_watts)
    .bind(system)
    .bind(valid_from)
    .bind(valid_to)
    .bind(row_hash)
    .bind(RAW_SENTINEL)
    .execute(pool)
    .await
    .expect("DVB transmitter");
}

/// Seed a compact DVB-T/T2 fixture covering every DVB-only surface.
///
/// Visible DVB rows: 4 networks, 5 multiplex layers, 5 sites, 6 current
/// transmitters. Stored but hidden 5G rows: 1 network, 1 multiplex layer,
/// 3 sites, 3 current transmitters.
pub async fn seed_dvb(pool: &PgPool) -> DvbFixtures {
    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now(), last_attempt_at = now(), stale = false
         WHERE source_key = 'UKE_DVB'",
    )
    .execute(pool)
    .await
    .expect("UKE_DVB freshness");

    let mux3 = dvb_network(
        pool,
        "dvb:mux3",
        "MUX3",
        "DVB-T2",
        "national",
        Some("EmiTel"),
        false,
    )
    .await;
    let mux8 = dvb_network(
        pool,
        "dvb:mux8",
        "MUX8",
        "DVB-T/T2",
        "national",
        Some("EmiTel"),
        false,
    )
    .await;
    let muxl1 = dvb_network(
        pool,
        "dvb:muxl1",
        "MUXL1",
        "DVB-T2",
        "local",
        Some("EmiTel"),
        false,
    )
    .await;
    let litwa = dvb_network(
        pool,
        "dvb:mux-litwa",
        "MUX Litwa",
        "DVB-T",
        "cross_border",
        None,
        false,
    )
    .await;
    let five_g = dvb_network(
        pool,
        DVB_5G_NETWORK_KEY,
        "5G Broadcast - eksperyment",
        "5G_BROADCAST",
        "experimental",
        None,
        true,
    )
    .await;

    let mux3_25 = dvb_multiplex(
        pool,
        mux3,
        "dvb:mux3:25",
        "25",
        506_000_000,
        8_000_000,
        "mazowieckie",
        "active",
        "2022-01-01",
        "2030-12-31",
    )
    .await;
    let mux3_43 = dvb_multiplex(
        pool,
        mux3,
        "dvb:mux3:43",
        "43",
        650_000_000,
        8_000_000,
        "dolnośląskie",
        "expired",
        "2015-01-01",
        "2026-01-01",
    )
    .await;
    let mux8_7 = dvb_multiplex(
        pool,
        mux8,
        "dvb:mux8:7",
        "7",
        191_500_000,
        7_000_000,
        "mazowieckie",
        "active",
        "2023-01-01",
        "2030-12-31",
    )
    .await;
    let muxl1_38 = dvb_multiplex(
        pool,
        muxl1,
        "dvb:muxl1:38",
        "38",
        618_000_000,
        8_000_000,
        "mazowieckie",
        "active",
        "2022-06-01",
        "2030-06-30",
    )
    .await;
    let litwa_29 = dvb_multiplex(
        pool,
        litwa,
        "dvb:mux-litwa:29",
        "29",
        538_000_000,
        8_000_000,
        "podlaskie",
        "active",
        "2021-01-01",
        "2030-12-31",
    )
    .await;
    let five_g_21 = dvb_multiplex(
        pool,
        five_g,
        "dvb:5g-broadcast-eksperyment:21",
        "21",
        474_000_000,
        8_000_000,
        "pomorskie",
        "experimental",
        "2024-01-01",
        "2030-12-31",
    )
    .await;

    let warsaw_site_id = dvb_site(
        pool,
        "2001",
        "Warszawa, al. Bema 1",
        20.991,
        52.239,
        "mazowieckie",
        "Warszawa",
        "al. Bema 1",
        "RTCN",
    )
    .await;
    let katowice_site_id = dvb_site(
        pool,
        "2002",
        "Katowice, ul. Bytkowska 1",
        19.023,
        50.261,
        "śląskie",
        "Katowice",
        "ul. Bytkowska 1",
        "RTCN",
    )
    .await;
    let wroclaw_site_id = dvb_site(
        pool,
        "2003",
        "Wrocław, ul. Ślężna 1",
        17.032,
        51.095,
        "dolnośląskie",
        "Wrocław",
        "ul. Ślężna 1",
        "other",
    )
    .await;
    let gdansk_5g_site_id = dvb_site(
        pool,
        "2004",
        "Gdańsk, al. Grunwaldzka 1",
        18.568,
        54.4,
        "pomorskie",
        "Gdańsk",
        "al. Grunwaldzka 1",
        "RTCN",
    )
    .await;
    let opole_shared_site_id = dvb_site(
        pool,
        "2005",
        "Opole, ul. Wrocławska 1",
        17.921,
        50.668,
        "opolskie",
        "Opole",
        "ul. Wrocławska 1",
        "SLR",
    )
    .await;
    let lodz_expired_5g_site_id = dvb_site(
        pool,
        "2006",
        "Łódź, ul. Narutowicza 1",
        19.458,
        51.77,
        "łódzkie",
        "Łódź",
        "ul. Narutowicza 1",
        "RTON",
    )
    .await;

    dvb_transmitter(
        pool,
        mux3_25,
        warsaw_site_id,
        "DC.WRT.DVB.1.2022",
        "Obowiązuje",
        true,
        100_000,
        "DVB-T2",
        "2022-01-01",
        "2030-12-31",
        '1',
    )
    .await;
    dvb_transmitter(
        pool,
        mux8_7,
        warsaw_site_id,
        "DC.WRT.DVB.2.2022",
        "Obowiązuje",
        true,
        50_000,
        "DVB-T/T2",
        "2023-01-01",
        "2030-12-31",
        '2',
    )
    .await;
    dvb_transmitter(
        pool,
        muxl1_38,
        warsaw_site_id,
        "DC.WRT.DVB.3.2022",
        "Obowiązuje",
        true,
        1_000,
        "DVB-T2",
        "2022-06-01",
        "2030-06-30",
        '3',
    )
    .await;
    dvb_transmitter(
        pool,
        mux3_25,
        katowice_site_id,
        "DC.WRT.DVB.4.2022",
        "Obowiązuje",
        true,
        20_000,
        "DVB-T2",
        "2022-01-01",
        "2030-12-31",
        '4',
    )
    .await;
    dvb_transmitter(
        pool,
        litwa_29,
        katowice_site_id,
        "DC.WRT.DVB.5.2022",
        "Obowiązuje",
        true,
        10_000,
        "DVB-T",
        "2021-01-01",
        "2030-12-31",
        '5',
    )
    .await;
    dvb_transmitter(
        pool,
        mux3_43,
        wroclaw_site_id,
        "DC.WRT.DVB.6.2015",
        "Wygasło",
        false,
        5_000,
        "DVB-T",
        "2015-01-01",
        "2026-01-01",
        '6',
    )
    .await;
    dvb_transmitter(
        pool,
        five_g_21,
        gdansk_5g_site_id,
        "DC.WRT.5G.1.2024",
        "Obowiązuje",
        true,
        5_000,
        "5G Broadcast",
        "2024-01-01",
        "2030-12-31",
        '7',
    )
    .await;
    dvb_transmitter(
        pool,
        five_g_21,
        opole_shared_site_id,
        "DC.WRT.5G.2.2024",
        "Obowiązuje",
        true,
        4_000,
        "5G Broadcast",
        "2024-01-01",
        "2030-12-31",
        '8',
    )
    .await;
    dvb_transmitter(
        pool,
        mux3_25,
        opole_shared_site_id,
        "DC.WRT.DVB.7.2022",
        "Obowiązuje",
        true,
        3_000,
        "DVB-T2",
        "2022-01-01",
        "2030-12-31",
        '9',
    )
    .await;
    dvb_transmitter(
        pool,
        mux3_43,
        lodz_expired_5g_site_id,
        "DC.WRT.DVB.8.2015",
        "Wygasło",
        false,
        2_000,
        "DVB-T",
        "2015-01-01",
        "2026-01-01",
        'a',
    )
    .await;
    dvb_transmitter(
        pool,
        five_g_21,
        lodz_expired_5g_site_id,
        "DC.WRT.5G.3.2024",
        "Obowiązuje",
        true,
        1_500,
        "5G Broadcast",
        "2024-01-01",
        "2030-12-31",
        'b',
    )
    .await;

    DvbFixtures {
        warsaw_site_id,
        katowice_site_id,
        wroclaw_site_id,
        gdansk_5g_site_id,
        opole_shared_site_id,
        lodz_expired_5g_site_id,
    }
}

/// Set the UKE DVB source gate to an explicit enabled/licence state.
pub async fn set_dvb_gate(pool: &PgPool, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $1, license_status = $2
         WHERE key = 'UKE_DVB'",
    )
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("set UKE_DVB gate");
}

/// Reopen the UKE DVB source gate (enabled + approved licence).
pub async fn open_dvb_gate(pool: &PgPool) {
    set_dvb_gate(pool, true, "approved").await;
}

const FULL_DVB_ZIP: &[u8] =
    include_bytes!("../../../worker-runtime/tests/fixtures/phase_c11b/dvb.zip");

/// Ingest the researched full dataset-994 snapshot through the real DVB
/// parser and sync path. This is the same fixture pinned by the worker tests.
pub async fn seed_full_dvb(pool: &PgPool) {
    use chrono::NaiveDate;
    use worker_runtime::sources::uke_broadcast;
    use worker_runtime::sources::uke_dvb;

    let snapshot = uke_dvb::parse_zip(
        FULL_DVB_ZIP,
        NaiveDate::from_ymd_opt(2026, 12, 5).expect("valid snapshot date"),
    )
    .expect("the full DVB fixture must parse");

    uke_broadcast::sync(pool, &snapshot, chrono::Utc::now(), &uke_dvb::PROFILE)
        .await
        .expect("the full DVB fixture must sync");

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now(), last_attempt_at = now(), stale = false
         WHERE source_key = 'UKE_DVB'",
    )
    .execute(pool)
    .await
    .expect("UKE_DVB freshness");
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
