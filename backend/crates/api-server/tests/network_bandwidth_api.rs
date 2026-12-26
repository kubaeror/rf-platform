//! Wave 7 network bandwidth analytics endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_bandwidth_api -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_bandwidth::{
    BANDWIDTH, SOURCES, assert_no_forbidden_keys, get, get_error, get_json, logged_in, seed,
};

const IP: &str = "198.51.100.240";
const ADMIN_USERNAME: &str = "network-bandwidth-admin";
const ADMIN_PASSWORD: &str = "network bandwidth password";

fn by_source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .find(|row| row["source_key"] == key)
        .unwrap_or_else(|| panic!("missing by_source {key}: {body}"))
}

fn freshness<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("missing freshness {key}: {body}"))
}

fn assert_zero_declared(body: &Value) {
    let declared = &body["declared_ixp"];
    assert_eq!(declared["total_declared_speed_mbps"], 0);
    assert_eq!(declared["total_operational_speed_mbps"], 0);
    assert_eq!(declared["total_declared_port_count"], 0);
    assert_eq!(declared["total_operational_port_count"], 0);
    assert_eq!(declared["ixp_count"], 0);
    assert_eq!(declared["top_ixps"], json!([]));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bandwidth_requires_auth_rejects_as_of_and_validates_filters(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = common::CookieJar::default();
    let response = get(&app, BANDWIDTH, &anonymous, IP).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = common::body_json(response).await;
    assert_eq!(body["error"]["code"], "unauthorized");

    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let response = get(&app, BANDWIDTH, &jar, IP).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|value| value.to_str().ok()),
        Some("no-store")
    );
    let body = common::body_json(response).await;
    assert_no_forbidden_keys(&body);

    let (status, error) = get_error(&app, &format!("{BANDWIDTH}?as_of=2026-01-01"), &jar, IP).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        error["error"]["message"],
        "as_of is not supported for current data"
    );

    for uri in [
        format!("{BANDWIDTH}?country=POL"),
        format!("{BANDWIDTH}?country=P1"),
        format!("{BANDWIDTH}?city_id=0"),
        format!("{BANDWIDTH}?city_id=-1"),
        format!("{BANDWIDTH}?year=1999"),
        format!("{BANDWIDTH}?year=2101"),
        format!("{BANDWIDTH}?network_kind=SATELLITE"),
        format!("{BANDWIDTH}?source=TEST_PENDING"),
        format!("{BANDWIDTH}?source=OPEN_FIBRE_DATA"),
        format!("{BANDWIDTH}?source=ROUTEVIEWS"),
        format!("{BANDWIDTH}?limit=not-a-number"),
        format!("{BANDWIDTH}?limit=-1"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        let message = error["error"]["message"].as_str().unwrap_or_default();
        if uri.contains("network_kind") {
            assert!(message.contains("FIXED"), "{message}");
            assert!(message.contains("MOBILE"), "{message}");
            assert!(message.contains("ALL"), "{message}");
        }
        if uri.contains("source") {
            assert!(message.contains("PEERINGDB"), "{message}");
            assert!(message.contains("WORLD_BANK_BANDWIDTH"), "{message}");
            assert!(message.contains("ITU_DATAHUB_BANDWIDTH"), "{message}");
            assert!(message.contains("MLAB_NDT"), "{message}");
            assert!(message.contains("OOKLA_OPEN"), "{message}");
        }
        if uri.contains("year") {
            assert!(message.contains("2000"), "{message}");
            assert!(message.contains("2100"), "{message}");
        }
        if uri.contains("country") {
            assert!(message.contains("two-letter"), "{message}");
        }
        if uri.contains("city_id") {
            assert!(message.contains("positive"), "{message}");
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bandwidth_sections_totals_ordering_and_limit(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let body = get_json(&app, BANDWIDTH, &jar, IP).await;
    assert_no_forbidden_keys(&body);
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["gated"], false);
    assert_eq!(body["declared_ixp_available"], true);
    assert_eq!(body["country_bandwidth_available"], true);
    assert_eq!(body["measured_available"], true);

    let declared = &body["declared_ixp"];
    assert_eq!(declared["total_declared_speed_mbps"], 140_000);
    assert_eq!(declared["total_operational_speed_mbps"], 100_000);
    assert_eq!(declared["total_declared_port_count"], 2);
    assert_eq!(declared["total_operational_port_count"], 1);
    assert_eq!(declared["ixp_count"], 1);
    let top_ixps = declared["top_ixps"].as_array().expect("top_ixps");
    assert_eq!(top_ixps.len(), 1);
    assert_eq!(top_ixps[0]["name"], "PeeringDB IXP Beta");
    assert_eq!(top_ixps[0]["city_name"], "Warszawa");
    assert_eq!(top_ixps[0]["country_code"], "PL");
    assert_eq!(top_ixps[0]["declared_speed_mbps"], 140_000);
    assert_eq!(top_ixps[0]["operational_speed_mbps"], 100_000);
    assert_eq!(top_ixps[0]["declared_port_count"], 2);
    assert_eq!(top_ixps[0]["operational_port_count"], 1);
    assert_eq!(top_ixps[0]["source_key"], "PEERINGDB");
    assert!(top_ixps[0]["ixp_id"].as_i64().is_some());

    let country_bandwidth = body["country_bandwidth"]
        .as_array()
        .expect("country_bandwidth");
    assert_eq!(
        country_bandwidth.len(),
        4,
        "latest year per country+indicator"
    );
    assert_eq!(country_bandwidth[0]["country_code"], "DE");
    assert_eq!(country_bandwidth[0]["country_name_pl"], "Niemcy");
    assert_eq!(country_bandwidth[0]["year"], 2024);
    assert_eq!(country_bandwidth[0]["indicator"], "IT.NET.BNDW");
    assert_eq!(country_bandwidth[0]["value"], 500.0);
    assert_eq!(country_bandwidth[0]["unit"], "Mbps");
    assert_eq!(country_bandwidth[0]["source_key"], "WORLD_BANK_BANDWIDTH");
    assert_eq!(country_bandwidth[1]["indicator"], "IT.NET.BNDW.PC");
    assert_eq!(country_bandwidth[1]["unit"], "bps_per_user");
    assert_eq!(country_bandwidth[1]["value"], 0.25);
    assert_eq!(country_bandwidth[2]["country_code"], "PL");
    assert_eq!(country_bandwidth[2]["country_name_pl"], "Polska");
    assert_eq!(country_bandwidth[2]["year"], 2024);
    assert_eq!(country_bandwidth[2]["indicator"], "IT.NET.BNDW");
    assert_eq!(country_bandwidth[2]["value"], 1234.5);
    assert_eq!(country_bandwidth[3]["country_code"], "PL");
    assert_eq!(country_bandwidth[3]["indicator"], "IT.NET.BNDW.PC");
    assert_eq!(country_bandwidth[3]["value"], 0.42);

    let measured = body["measured"].as_array().expect("measured");
    assert_eq!(measured.len(), 4, "pending/inactive samples hidden");
    assert_eq!(measured[0]["source_key"], "OOKLA_OPEN");
    assert_eq!(measured[0]["country_code"], "DE");
    assert_eq!(measured[0]["city_name"], "Berlin");
    assert_eq!(measured[0]["operator_name"], "Telekom");
    assert_eq!(measured[0]["network_kind"], "MOBILE");
    assert_eq!(measured[0]["period_end"], "2026-03-31");
    assert_eq!(measured[0]["sample_count"], 180);
    assert_eq!(measured[1]["source_key"], "OOKLA_OPEN");
    assert_eq!(measured[1]["country_code"], "PL");
    assert_eq!(measured[1]["city_name"], "Warszawa");
    assert_eq!(measured[1]["operator_name"], "Orange");
    assert_eq!(measured[1]["network_kind"], "FIXED");
    assert_eq!(measured[1]["sample_count"], 400);
    assert_eq!(measured[1]["median_download_mbps"], 200.0);
    assert_eq!(measured[1]["median_upload_mbps"], 80.0);
    assert_eq!(measured[1]["median_latency_ms"], 12.0);
    assert_eq!(measured[2]["source_key"], "MLAB_NDT");
    assert_eq!(measured[2]["country_code"], "DE");
    assert_eq!(measured[2]["operator_id"], Value::Null);
    assert_eq!(measured[2]["operator_name"], Value::Null);
    assert_eq!(measured[2]["median_download_mbps"], 90.0);
    assert_eq!(measured[2]["median_upload_mbps"], Value::Null);
    assert_eq!(measured[2]["median_latency_ms"], 25.0);
    assert_eq!(measured[3]["source_key"], "MLAB_NDT");
    assert_eq!(measured[3]["country_code"], "PL");
    assert_eq!(measured[3]["operator_name"], "Test Network");
    assert_eq!(measured[3]["network_kind"], "ALL");
    assert_eq!(measured[3]["sample_count"], 250);

    let source_keys: Vec<&str> = body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .map(|row| row["source_key"].as_str().expect("source_key"))
        .collect();
    let freshness_keys: Vec<&str> = body["freshness"]
        .as_array()
        .expect("freshness")
        .iter()
        .map(|row| row["key"].as_str().expect("key"))
        .collect();
    assert_eq!(
        source_keys,
        vec![
            "PEERINGDB",
            "WORLD_BANK_BANDWIDTH",
            "ITU_DATAHUB_BANDWIDTH",
            "MLAB_NDT",
            "OOKLA_OPEN"
        ]
    );
    assert_eq!(freshness_keys, source_keys);
    assert_eq!(by_source(&body, "PEERINGDB")["records"], 1);
    assert_eq!(by_source(&body, "WORLD_BANK_BANDWIDTH")["records"], 6);
    assert_eq!(by_source(&body, "ITU_DATAHUB_BANDWIDTH")["records"], 4);
    assert_eq!(by_source(&body, "MLAB_NDT")["records"], 2);
    assert_eq!(by_source(&body, "OOKLA_OPEN")["records"], 2);
    for key in source_keys {
        assert_eq!(by_source(&body, key)["data_available"], true, "{key}");
        assert_eq!(freshness(&body, key)["data_available"], true, "{key}");
    }
    assert_eq!(freshness(&body, "WORLD_BANK_BANDWIDTH")["record_count"], 6);
    assert_eq!(freshness(&body, "ITU_DATAHUB_BANDWIDTH")["record_count"], 4);
    assert_eq!(freshness(&body, "MLAB_NDT")["record_count"], 2);
    assert_eq!(freshness(&body, "OOKLA_OPEN")["record_count"], 2);

    // limit applies only to measured, clamped 1..=200.
    let limited = get_json(&app, &format!("{BANDWIDTH}?limit=2"), &jar, IP).await;
    assert_eq!(limited["measured"].as_array().expect("measured").len(), 2);
    assert_eq!(
        limited["country_bandwidth"].as_array().expect("bw").len(),
        4
    );
    assert_eq!(
        limited["declared_ixp"]["total_declared_speed_mbps"],
        140_000
    );
    let clamped_low = get_json(&app, &format!("{BANDWIDTH}?limit=0"), &jar, IP).await;
    assert_eq!(
        clamped_low["measured"].as_array().expect("measured").len(),
        1
    );
    let clamped_high = get_json(&app, &format!("{BANDWIDTH}?limit=999"), &jar, IP).await;
    assert_eq!(
        clamped_high["measured"].as_array().expect("measured").len(),
        4
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bandwidth_filters_and_source_narrowing(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let pl = get_json(&app, &format!("{BANDWIDTH}?country=pl"), &jar, IP).await;
    assert_no_forbidden_keys(&pl);
    assert_eq!(pl["declared_ixp"]["total_declared_speed_mbps"], 140_000);
    let pl_bw = pl["country_bandwidth"].as_array().expect("bw");
    assert_eq!(pl_bw.len(), 2);
    assert_eq!(pl_bw[0]["country_code"], "PL");
    assert_eq!(pl_bw[0]["value"], 1234.5);
    assert_eq!(pl_bw[1]["value"], 0.42);
    let pl_measured = pl["measured"].as_array().expect("measured");
    assert_eq!(pl_measured.len(), 2);
    assert!(pl_measured.iter().all(|row| row["country_code"] == "PL"));

    let de = get_json(&app, &format!("{BANDWIDTH}?country=DE"), &jar, IP).await;
    assert_eq!(
        de["declared_ixp_available"], true,
        "source available even without DE IXP rows"
    );
    assert_zero_declared(&de);
    assert_eq!(de["country_bandwidth"].as_array().expect("bw").len(), 2);
    assert_eq!(de["measured"].as_array().expect("measured").len(), 2);
    assert!(
        de["measured"]
            .as_array()
            .expect("measured")
            .iter()
            .all(|row| row["country_code"] == "DE")
    );

    let city = get_json(
        &app,
        &format!("{BANDWIDTH}?city_id={}", fixtures.pl_city),
        &jar,
        IP,
    )
    .await;
    assert_eq!(city["declared_ixp"]["total_declared_speed_mbps"], 140_000);
    assert_eq!(city["country_bandwidth"].as_array().expect("bw").len(), 4);
    let city_measured = city["measured"].as_array().expect("measured");
    assert_eq!(city_measured.len(), 2);
    assert!(
        city_measured
            .iter()
            .all(|row| row["city_id"] == fixtures.pl_city)
    );

    let year = get_json(&app, &format!("{BANDWIDTH}?year=2023"), &jar, IP).await;
    let year_bw = year["country_bandwidth"].as_array().expect("bw");
    assert_eq!(year_bw.len(), 2);
    assert!(
        year_bw
            .iter()
            .all(|row| row["country_code"] == "PL" && row["year"] == 2023)
    );
    assert_eq!(year_bw[0]["value"], 100.0);
    assert_eq!(year_bw[1]["value"], 0.1);
    assert_eq!(year["measured"].as_array().expect("measured").len(), 4);
    assert_eq!(year["declared_ixp"]["total_declared_speed_mbps"], 140_000);

    let fixed = get_json(&app, &format!("{BANDWIDTH}?network_kind=fixed"), &jar, IP).await;
    let fixed_measured = fixed["measured"].as_array().expect("measured");
    assert_eq!(fixed_measured.len(), 1);
    assert_eq!(fixed_measured[0]["source_key"], "OOKLA_OPEN");
    assert_eq!(fixed_measured[0]["network_kind"], "FIXED");
    assert_eq!(fixed["country_bandwidth"].as_array().expect("bw").len(), 4);
    assert_eq!(fixed["declared_ixp"]["total_declared_speed_mbps"], 140_000);

    let all = get_json(&app, &format!("{BANDWIDTH}?network_kind=all"), &jar, IP).await;
    assert_eq!(all["measured"].as_array().expect("measured").len(), 2);
    assert!(
        all["measured"]
            .as_array()
            .expect("measured")
            .iter()
            .all(|row| row["network_kind"] == "ALL")
    );

    // source narrows only the matching section; other availability flags false.
    let peeringdb = get_json(&app, &format!("{BANDWIDTH}?source=peeringdb"), &jar, IP).await;
    assert_no_forbidden_keys(&peeringdb);
    assert_eq!(peeringdb["gated"], false);
    assert_eq!(peeringdb["declared_ixp_available"], true);
    assert_eq!(peeringdb["country_bandwidth_available"], false);
    assert_eq!(peeringdb["measured_available"], false);
    assert_eq!(
        peeringdb["declared_ixp"]["total_declared_speed_mbps"],
        140_000
    );
    assert_eq!(peeringdb["country_bandwidth"], json!([]));
    assert_eq!(peeringdb["measured"], json!([]));
    assert_eq!(
        peeringdb["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .map(|row| row["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        vec!["PEERINGDB"]
    );
    assert_eq!(
        peeringdb["freshness"].as_array().expect("freshness").len(),
        1
    );
    assert_eq!(peeringdb["freshness"][0]["key"], "PEERINGDB");

    let world_bank = get_json(
        &app,
        &format!("{BANDWIDTH}?source=world_bank_bandwidth"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(world_bank["gated"], false);
    assert_eq!(world_bank["declared_ixp_available"], false);
    assert_eq!(world_bank["country_bandwidth_available"], true);
    assert_eq!(world_bank["measured_available"], false);
    assert_zero_declared(&world_bank);
    assert_eq!(
        world_bank["country_bandwidth"]
            .as_array()
            .expect("bw")
            .len(),
        4
    );
    assert_eq!(world_bank["measured"], json!([]));
    assert_eq!(
        world_bank["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .map(|row| row["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        vec!["WORLD_BANK_BANDWIDTH"]
    );
    assert_eq!(by_source(&world_bank, "WORLD_BANK_BANDWIDTH")["records"], 6);

    let itu = get_json(
        &app,
        &format!("{BANDWIDTH}?source=itu_datahub_bandwidth"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(itu["gated"], false);
    assert_eq!(itu["declared_ixp_available"], false);
    assert_eq!(itu["country_bandwidth_available"], true);
    assert_eq!(itu["measured_available"], false);
    let itu_bw = itu["country_bandwidth"].as_array().expect("bw");
    assert_eq!(itu_bw.len(), 4);
    assert!(itu_bw.iter().all(|row| row["year"] == 2022));
    assert!(
        itu_bw
            .iter()
            .all(|row| row["source_key"] == "ITU_DATAHUB_BANDWIDTH")
    );
    assert_eq!(
        itu["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .map(|row| row["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        vec!["ITU_DATAHUB_BANDWIDTH"]
    );
    assert_eq!(by_source(&itu, "ITU_DATAHUB_BANDWIDTH")["records"], 4);

    let mlab = get_json(&app, &format!("{BANDWIDTH}?source=MLAB_NDT"), &jar, IP).await;
    assert_eq!(mlab["gated"], false);
    assert_eq!(mlab["declared_ixp_available"], false);
    assert_eq!(mlab["country_bandwidth_available"], false);
    assert_eq!(mlab["measured_available"], true);
    assert_zero_declared(&mlab);
    assert_eq!(mlab["country_bandwidth"], json!([]));
    let mlab_measured = mlab["measured"].as_array().expect("measured");
    assert_eq!(mlab_measured.len(), 2);
    assert!(
        mlab_measured
            .iter()
            .all(|row| row["source_key"] == "MLAB_NDT")
    );
    assert_eq!(
        mlab["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .map(|row| row["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        vec!["MLAB_NDT"]
    );
    assert_eq!(by_source(&mlab, "MLAB_NDT")["records"], 2);

    let ookla_fixed = get_json(
        &app,
        &format!("{BANDWIDTH}?source=OOKLA_OPEN&network_kind=FIXED"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(ookla_fixed["gated"], false);
    assert_eq!(ookla_fixed["declared_ixp_available"], false);
    assert_eq!(ookla_fixed["country_bandwidth_available"], false);
    assert_eq!(ookla_fixed["measured_available"], true);
    assert_zero_declared(&ookla_fixed);
    assert_eq!(ookla_fixed["country_bandwidth"], json!([]));
    let ookla_measured = ookla_fixed["measured"].as_array().expect("measured");
    assert_eq!(ookla_measured.len(), 1);
    assert_eq!(ookla_measured[0]["source_key"], "OOKLA_OPEN");
    assert_eq!(ookla_measured[0]["network_kind"], "FIXED");
    assert_eq!(
        ookla_fixed["by_source"]
            .as_array()
            .expect("by_source")
            .iter()
            .map(|row| row["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        vec!["OOKLA_OPEN"]
    );
    assert_eq!(by_source(&ookla_fixed, "OOKLA_OPEN")["records"], 2);

    // `/network/sources` reports active gated row counts and availability for
    // the three new bandwidth/performance sources.
    let sources = get_json(&app, SOURCES, &jar, IP).await;
    assert_no_forbidden_keys(&sources);
    for (key, expected) in [
        ("WORLD_BANK_BANDWIDTH", 6),
        ("ITU_DATAHUB_BANDWIDTH", 4),
        ("MLAB_NDT", 2),
        ("OOKLA_OPEN", 2),
    ] {
        let row = sources["sources"]
            .as_array()
            .expect("sources")
            .iter()
            .find(|row| row["key"] == key)
            .unwrap_or_else(|| panic!("missing source {key}"));
        assert_eq!(row["record_count"], expected, "{key}");
        assert_eq!(row["data_available"], true, "{key}");
        assert!(row["license"].is_string(), "{key}");
        assert!(row["attribution"].is_string(), "{key}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bandwidth_multi_ixp_tie_ordering_and_measured_limit_clamp(pool: PgPool) {
    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;
    let operator_id: i64 = sqlx::query_scalar(
        "SELECT id FROM network_operators
         WHERE source_key = 'PEERINGDB' AND active
         ORDER BY id ASC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("operator id");
    let tied_ixp_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_ixps (
             source_key, external_id, name, operator_id, city_id, city_name,
             country_code, location_precision, status, active
         ) VALUES (
             'PEERINGDB', 'ix:tie:2', 'PeeringDB IXP Tie', $1, $2, 'Warszawa',
             'PL', 'CITY', 'ACTIVE', true
         ) RETURNING id",
    )
    .bind(operator_id)
    .bind(fixtures.pl_city)
    .fetch_one(&pool)
    .await
    .expect("insert tied IXP");
    sqlx::query(
        "INSERT INTO network_ixp_members (
             ixp_id, operator_id, source_key, port_count, operational_port_count,
             rs_peer_port_count, declared_speed_mbps, operational_speed_mbps, active
         ) VALUES ($1, $2, 'PEERINGDB', 2, 1, 0, 140000, 100000, true)",
    )
    .bind(tied_ixp_id)
    .bind(operator_id)
    .execute(&pool)
    .await
    .expect("insert tied member");

    let body = get_json(&app, &format!("{BANDWIDTH}?country=PL"), &jar, IP).await;
    assert_no_forbidden_keys(&body);
    let declared = &body["declared_ixp"];
    assert_eq!(declared["total_declared_speed_mbps"], 280_000);
    assert_eq!(declared["total_operational_speed_mbps"], 200_000);
    assert_eq!(declared["total_declared_port_count"], 4);
    assert_eq!(declared["total_operational_port_count"], 2);
    assert_eq!(declared["ixp_count"], 2);
    let top_ixps = declared["top_ixps"].as_array().expect("top_ixps");
    assert_eq!(top_ixps.len(), 2);
    assert_eq!(top_ixps[0]["name"], "PeeringDB IXP Beta");
    assert_eq!(top_ixps[1]["name"], "PeeringDB IXP Tie");
    assert_eq!(top_ixps[0]["declared_speed_mbps"], 140_000);
    assert_eq!(top_ixps[1]["declared_speed_mbps"], 140_000);
    assert!(
        top_ixps[0]["ixp_id"].as_i64().expect("first id")
            < top_ixps[1]["ixp_id"].as_i64().expect("second id"),
        "declared_speed ties break by ixp_id ASC"
    );

    // Seed 205 newer measured samples so limit > 200 must clamp to 200,
    // limit 0 must clamp to 1, and ordering remains deterministic.
    sqlx::query(
        "INSERT INTO network_performance_samples (
             source_key, country_code, city_id, operator_key, network_kind,
             period_start, period_end, sample_count, median_download_mbps,
             median_upload_mbps, median_latency_ms, active
         )
         SELECT 'OOKLA_OPEN', 'PL', $1, 'name:bulk-' || g, 'FIXED',
                '2026-05-01'::date, '2026-05-31'::date, 100, 10.0, 5.0, 20.0, true
         FROM generate_series(1, 205) AS g",
    )
    .bind(fixtures.pl_city)
    .execute(&pool)
    .await
    .expect("insert 205 bulk measured samples");

    let clamped_high = get_json(&app, &format!("{BANDWIDTH}?limit=999"), &jar, IP).await;
    let measured_high = clamped_high["measured"].as_array().expect("measured");
    assert_eq!(measured_high.len(), 200);
    let clamped_low = get_json(&app, &format!("{BANDWIDTH}?limit=0"), &jar, IP).await;
    assert_eq!(
        clamped_low["measured"].as_array().expect("measured").len(),
        1
    );
}
