//! Wave 7 outage, network metric and IXP traffic API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_outages_api -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_outages::{
    ANALYTICS, CLOUDFLARE_RADAR_SAMPLE_NOTICE, IXP_TRAFFIC, IXP_TRAFFIC_PENDING_NOTICE,
    OONI_ANOMALY_NOTICE, OUTAGES, PCH_TRAFFIC_UNIT_NOTICE, RANGE, SOURCES,
    assert_no_outage_forbidden, get, get_error, get_json, insert_extra_ixp_sample,
    insert_recent_cloudflare_outage, insert_temp_consent_traffic_source, logged_in, seed,
};

const IP: &str = "198.51.100.260";
const ADMIN_USERNAME: &str = "network-outages-admin";
const ADMIN_PASSWORD: &str = "network outages password";

const ANALYTICS_SOURCE_KEYS: [&str; 6] = [
    "CLOUDFLARE_RADAR",
    "OONI",
    "PCH_IXP_DIRECTORY",
    "IODA",
    "IXP_TRAFFIC_OPTIONAL",
    "ISOC_PULSE",
];

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-4)
}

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

fn source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|row| row["key"] == key)
        .unwrap_or_else(|| panic!("missing source {key}: {body}"))
}

fn outage_items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items")
}

fn assert_zero_source(row: &Value) {
    assert_eq!(row["outages"], 0, "{row}");
    assert_eq!(row["metrics"], 0, "{row}");
    assert_eq!(row["ixp_samples"], 0, "{row}");
    assert_eq!(row["data_available"], false, "{row}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outage_endpoints_require_auth_reject_as_of_and_validate(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = common::CookieJar::default();
    for base in [OUTAGES, ANALYTICS, IXP_TRAFFIC] {
        let response = get(&app, base, &anonymous, IP).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{base}");
        let body = common::body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{base}");
    }

    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    for base in [OUTAGES, ANALYTICS, IXP_TRAFFIC] {
        let response = get(&app, base, &jar, IP).await;
        assert_eq!(response.status(), StatusCode::OK, "{base}");
        assert_eq!(
            response
                .headers()
                .get("cache-control")
                .and_then(|value| value.to_str().ok()),
            Some("no-store"),
            "{base}"
        );
        let body = common::body_json(response).await;
        assert_no_outage_forbidden(&body);

        let (status, error) = get_error(&app, &format!("{base}?as_of=2026-12-01"), &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{base}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{base}"
        );
    }

    let _fixtures = seed(&pool).await;

    for (uri, expected_fragment) in [
        (format!("{OUTAGES}?country=POL"), "two-letter"),
        (format!("{OUTAGES}?country=P1"), "two-letter"),
        (format!("{OUTAGES}?asn=0"), "4294967295"),
        (format!("{OUTAGES}?asn=4294967296"), "4294967295"),
        (format!("{OUTAGES}?asn=abc"), "asn"),
        (format!("{OUTAGES}?scope=BOGUS"), "COUNTRY"),
        (format!("{OUTAGES}?from=not-a-date"), "from"),
        (format!("{OUTAGES}?to=2026-13-01"), "to"),
        (format!("{OUTAGES}?from=2026-02-01&to=2026-01-01"), "from"),
        (format!("{OUTAGES}?from=2025-01-01&to=2026-01-03"), "366"),
        (format!("{OUTAGES}?limit=0"), "1 and 200"),
        (format!("{OUTAGES}?limit=201"), "1 and 200"),
        (format!("{OUTAGES}?limit=abc"), "limit"),
        (format!("{OUTAGES}?offset=-1"), "offset"),
        (format!("{OUTAGES}?offset=abc"), "offset"),
        (format!("{ANALYTICS}?country=POL"), "two-letter"),
        (format!("{ANALYTICS}?from=bad"), "from"),
        (format!("{ANALYTICS}?to=bad"), "to"),
        (format!("{ANALYTICS}?from=2026-02-01&to=2026-01-01"), "from"),
        (format!("{ANALYTICS}?from=2024-01-01&to=2026-01-03"), "366"),
        (format!("{IXP_TRAFFIC}?ixp_id=0"), "positive"),
        (format!("{IXP_TRAFFIC}?ixp_id=-1"), "positive"),
        (format!("{IXP_TRAFFIC}?ixp_id=abc"), "ixp_id"),
        (format!("{IXP_TRAFFIC}?from=bad"), "from"),
        (format!("{IXP_TRAFFIC}?to=bad"), "to"),
        (
            format!("{IXP_TRAFFIC}?from=2026-02-01&to=2026-01-01"),
            "from",
        ),
        (
            format!("{IXP_TRAFFIC}?from=2024-01-01&to=2026-01-03"),
            "366",
        ),
        (format!("{IXP_TRAFFIC}?limit=0"), "1 and 200"),
        (format!("{IXP_TRAFFIC}?limit=201"), "1 and 200"),
        (format!("{IXP_TRAFFIC}?limit=abc"), "limit"),
    ] {
        let (status, error) = get_error(&app, &uri, &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {error}");
        let message = error["error"]["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(expected_fragment),
            "{uri}: expected {expected_fragment:?} in {message:?}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outages_list_contract_filters_sorting_pagination_and_default_range(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-list-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, &format!("{OUTAGES}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&body);
    assert_eq!(body["total"], 2);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    let items = outage_items(&body);
    assert_eq!(items.len(), 2, "pending/inactive/old rows hidden: {body}");
    assert_eq!(items[0]["id"], fixtures.outage_pl_id);
    assert_eq!(items[0]["source_key"], "CLOUDFLARE_RADAR");
    assert_eq!(items[0]["external_id"], "cf:outage:pl");
    assert_eq!(items[0]["title"], "Cloudflare outage PL");
    assert_eq!(items[0]["scope"], "COUNTRY");
    assert_eq!(items[0]["country_code"], "PL");
    assert_eq!(items[0]["asn"], Value::Null);
    assert_eq!(items[0]["city_id"], fixtures.pl_city);
    assert_eq!(items[0]["city_name"], "Warszawa");
    assert_eq!(items[0]["ixp_id"], fixtures.pch_ixp_pl);
    assert_eq!(items[0]["severity"], "HIGH");
    assert_eq!(items[0]["started_at"], "2026-12-18T10:00:00Z");
    assert_eq!(items[0]["ended_at"], Value::Null);
    assert_eq!(items[0]["detected_at"], "2026-12-18T10:05:00Z");
    assert_eq!(
        items[0]["source_url"],
        "https://radar.cloudflare.com/outages/cf-outage-pl"
    );
    assert_eq!(items[1]["id"], fixtures.outage_asn_id);
    assert_eq!(items[1]["external_id"], "cf:outage:asn");
    assert_eq!(items[1]["scope"], "ASN");
    assert_eq!(items[1]["country_code"], "DE");
    assert_eq!(items[1]["asn"], 64_500);
    assert_eq!(items[1]["city_id"], Value::Null);
    assert_eq!(items[1]["city_name"], Value::Null);
    assert_eq!(items[1]["ixp_id"], Value::Null);
    assert_eq!(items[1]["severity"], "MEDIUM");
    assert_eq!(items[1]["started_at"], "2026-12-17T07:30:00Z");
    assert_eq!(items[1]["ended_at"], "2026-12-17T09:00:00Z");
    assert_eq!(items[1]["detected_at"], "2026-12-17T08:00:00Z");
    assert_eq!(items[1]["source_url"], Value::Null);

    for (query, expected_external_ids) in [
        (format!("country=de&{RANGE}"), vec!["cf:outage:asn"]),
        (format!("country=PL&{RANGE}"), vec!["cf:outage:pl"]),
        (format!("asn=64500&{RANGE}"), vec!["cf:outage:asn"]),
        (format!("scope=asn&{RANGE}"), vec!["cf:outage:asn"]),
        (format!("scope=COUNTRY&{RANGE}"), vec!["cf:outage:pl"]),
        (
            "from=2026-12-17T00:00:00Z&to=2026-12-17T23:59:59Z".to_string(),
            vec!["cf:outage:asn"],
        ),
        (
            "from=2025-11-01&to=2025-11-30".to_string(),
            vec!["cf:outage:old"],
        ),
    ] {
        let filtered = get_json(&app, &format!("{OUTAGES}?{query}"), &jar, IP).await;
        assert_no_outage_forbidden(&filtered);
        let external_ids: Vec<&str> = outage_items(&filtered)
            .iter()
            .map(|item| item["external_id"].as_str().expect("external_id"))
            .collect();
        assert_eq!(external_ids, expected_external_ids, "{query}: {filtered}");
    }

    let no_asn = get_json(&app, &format!("{OUTAGES}?asn=64501&{RANGE}"), &jar, IP).await;
    assert_eq!(no_asn["total"], 0);
    assert_eq!(no_asn["items"], json!([]));

    let page_one = get_json(
        &app,
        &format!("{OUTAGES}?limit=1&offset=0&{RANGE}"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(page_one["total"], 2);
    assert_eq!(page_one["limit"], 1);
    assert_eq!(page_one["offset"], 0);
    assert_eq!(outage_items(&page_one).len(), 1);
    assert_eq!(outage_items(&page_one)[0]["external_id"], "cf:outage:pl");

    let page_two = get_json(
        &app,
        &format!("{OUTAGES}?limit=1&offset=1&{RANGE}"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(page_two["total"], 2);
    assert_eq!(outage_items(&page_two).len(), 1);
    assert_eq!(outage_items(&page_two)[0]["external_id"], "cf:outage:asn");

    let past_end = get_json(&app, &format!("{OUTAGES}?offset=5&{RANGE}"), &jar, IP).await;
    assert_eq!(past_end["total"], 2);
    assert_eq!(past_end["items"], json!([]));

    // Default range is now-30d; a just-inserted row is returned without filters.
    insert_recent_cloudflare_outage(&pool, "cf:outage:recent").await;
    let default_body = get_json(&app, OUTAGES, &jar, IP).await;
    assert_no_outage_forbidden(&default_body);
    assert_eq!(default_body["limit"], 50);
    assert_eq!(default_body["offset"], 0);
    assert!(
        outage_items(&default_body)
            .iter()
            .any(|item| item["external_id"] == "cf:outage:recent"),
        "default range must include recent rows: {default_body}"
    );
    assert!(
        outage_items(&default_body)
            .iter()
            .all(|item| item["external_id"] != "cf:outage:old"),
        "default range must exclude old rows: {default_body}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outages_date_only_to_includes_fractional_final_second(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-boundary-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;
    sqlx::query(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code,
             detected_at, active
         ) VALUES (
             'CLOUDFLARE_RADAR', 'cf:outage:boundary', 'Boundary outage',
             'COUNTRY', 'PL', '2026-12-31T23:59:59.999999Z', true
         )",
    )
    .execute(&pool)
    .await
    .expect("insert fractional-second boundary outage");

    let inclusive = get_json(
        &app,
        &format!("{OUTAGES}?from=2026-12-01&to=2026-12-31"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(inclusive["total"], 3, "{inclusive}");
    assert_eq!(
        outage_items(&inclusive)[0]["external_id"],
        "cf:outage:boundary"
    );

    let previous_day = get_json(
        &app,
        &format!("{OUTAGES}?from=2026-12-01&to=2026-12-30"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(previous_day["total"], 2, "{previous_day}");
    assert!(
        outage_items(&previous_day)
            .iter()
            .all(|item| item["external_id"] != "cf:outage:boundary")
    );

    let analytics = get_json(
        &app,
        &format!("{ANALYTICS}?from=2026-12-01&to=2026-12-31"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(analytics["totals"]["outages"], 3, "{analytics}");
    assert!(
        analytics["outages"]
            .as_array()
            .expect("outages")
            .iter()
            .any(|item| item["external_id"] == "cf:outage:boundary")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn asn_metric_country_mapping_ignores_non_numeric_entity_codes(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-asn-guard-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;
    sqlx::query(
        "INSERT INTO network_network_metrics (
             source_key, scope, entity_code, metric, period_start, period_end,
             value, unit, active
         ) VALUES (
             'OONI', 'ASN', 'not-a-number', 'ANOMALY_INDEX',
             '2026-12-17T00:00:00Z', '2026-12-18T00:00:00Z', 55.0, 'percent',
             true
         )",
    )
    .execute(&pool)
    .await
    .expect("insert malformed ASN metric entity");

    let pl = get_json(&app, &format!("{ANALYTICS}?country=PL&{RANGE}"), &jar, IP).await;
    assert_eq!(pl["totals"]["metric_points"], 5, "{pl}");
    assert_eq!(pl["by_metric"][0]["metric"], "ANOMALY_INDEX");
    assert_eq!(pl["by_metric"][0]["points"], 2);

    let all = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_eq!(all["totals"]["metric_points"], 7, "{all}");
    assert_eq!(all["by_metric"][0]["metric"], "ANOMALY_INDEX");
    assert_eq!(all["by_metric"][0]["points"], 3);
    let pl_country = all["by_country"]
        .as_array()
        .expect("by_country")
        .iter()
        .find(|row| row["country_code"] == "PL")
        .expect("PL country");
    assert_eq!(pl_country["metric_points"], 5);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outage_analytics_returns_contract_totals_breakdowns_notices_and_sources(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-analytics-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, &format!("{ANALYTICS}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&body);
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["gated"], false);
    assert_eq!(body["outages_available"], true);
    assert_eq!(body["metrics_available"], true);
    assert_eq!(body["ixp_traffic_available"], true);
    assert_eq!(
        body["notices"],
        json!([
            CLOUDFLARE_RADAR_SAMPLE_NOTICE,
            OONI_ANOMALY_NOTICE,
            PCH_TRAFFIC_UNIT_NOTICE,
            IXP_TRAFFIC_PENDING_NOTICE
        ])
    );

    assert_eq!(
        body["totals"],
        json!({"outages": 2, "countries": 2, "asns": 1, "metric_points": 6})
    );
    assert_eq!(
        body["by_country"],
        json!([
            {
                "country_code": "PL",
                "country_name_pl": "Polska",
                "outages": 1,
                "asns": 0,
                "metric_points": 5
            },
            {
                "country_code": "DE",
                "country_name_pl": "Niemcy",
                "outages": 1,
                "asns": 1,
                "metric_points": 1
            }
        ])
    );

    let by_metric = body["by_metric"].as_array().expect("by_metric");
    assert_eq!(by_metric.len(), 3, "{body}");
    assert_eq!(by_metric[0]["metric"], "ANOMALY_INDEX");
    assert_eq!(by_metric[0]["unit"], "percent");
    assert_eq!(by_metric[0]["points"], 2);
    assert!(approx(&by_metric[0]["latest_value"], 30.0));
    assert_eq!(by_metric[0]["latest_period_end"], "2026-12-18T00:00:00Z");
    assert_eq!(by_metric[1]["metric"], "LATENCY_MS");
    assert_eq!(by_metric[1]["unit"], "ms");
    assert_eq!(by_metric[1]["points"], 2);
    assert!(approx(&by_metric[1]["latest_value"], 20.0));
    assert_eq!(by_metric[1]["latest_period_end"], "2026-12-19T00:00:00Z");
    assert_eq!(by_metric[2]["metric"], "QUALITY_INDEX");
    assert_eq!(by_metric[2]["unit"], "index");
    assert_eq!(by_metric[2]["points"], 2);
    assert!(approx(&by_metric[2]["latest_value"], 4.1));
    assert_eq!(by_metric[2]["latest_period_end"], "2026-12-18T00:00:00Z");

    let outages = body["outages"].as_array().expect("outages");
    assert_eq!(outages.len(), 2);
    assert_eq!(outages[0]["id"], fixtures.outage_pl_id);
    assert_eq!(outages[0]["external_id"], "cf:outage:pl");
    assert_eq!(outages[0]["city_id"], fixtures.pl_city);
    assert_eq!(outages[0]["city_name"], "Warszawa");
    assert_eq!(outages[0]["ixp_id"], fixtures.pch_ixp_pl);
    assert_eq!(
        outages[0]["source_url"],
        "https://radar.cloudflare.com/outages/cf-outage-pl"
    );
    assert_eq!(outages[1]["id"], fixtures.outage_asn_id);
    assert_eq!(outages[1]["asn"], 64_500);

    let ixp_samples = body["ixp_samples"].as_array().expect("ixp_samples");
    assert_eq!(ixp_samples.len(), 3, "{body}");
    assert_eq!(ixp_samples[0]["source_key"], "PCH_IXP_DIRECTORY");
    assert_eq!(ixp_samples[0]["ixp_id"], fixtures.pch_ixp_pl);
    assert_eq!(ixp_samples[0]["ixp_external_id"], "ix:pl-waw");
    assert_eq!(ixp_samples[0]["ixp_name"], "PCH IXP Warszawa");
    assert_eq!(ixp_samples[0]["metric"], "TRAFFIC_GBPS_PEAK");
    assert_eq!(ixp_samples[0]["period_start"], "2026-12-02");
    assert_eq!(ixp_samples[0]["period_end"], "2026-12-03");
    assert!(approx(&ixp_samples[0]["value"], 200.5));
    assert_eq!(ixp_samples[0]["unit"], "Gbps");
    assert_eq!(ixp_samples[0]["sample_kind"], "PUBLIC_STATS");
    assert_eq!(ixp_samples[1]["ixp_id"], fixtures.pch_ixp_de);
    assert_eq!(ixp_samples[1]["ixp_external_id"], "ix:de-fra");
    assert_eq!(ixp_samples[1]["ixp_name"], "PCH IXP Frankfurt");
    assert_eq!(ixp_samples[1]["metric"], "TRAFFIC_GBPS_95TH");
    assert!(approx(&ixp_samples[1]["value"], 88.0));
    assert_eq!(ixp_samples[2]["ixp_external_id"], "ix:pl-waw");
    assert_eq!(ixp_samples[2]["metric"], "TRAFFIC_GBPS_AVG");
    assert!(approx(&ixp_samples[2]["value"], 123.456));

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
    assert_eq!(source_keys, ANALYTICS_SOURCE_KEYS);
    assert_eq!(freshness_keys, ANALYTICS_SOURCE_KEYS);

    let cloudflare = by_source(&body, "CLOUDFLARE_RADAR");
    assert_eq!(cloudflare["outages"], 2);
    assert_eq!(cloudflare["metrics"], 4);
    assert_eq!(cloudflare["ixp_samples"], 0);
    assert_eq!(cloudflare["data_available"], true);
    let ooni = by_source(&body, "OONI");
    assert_eq!(ooni["outages"], 0);
    assert_eq!(ooni["metrics"], 2);
    assert_eq!(ooni["ixp_samples"], 0);
    assert_eq!(ooni["data_available"], true);
    let pch = by_source(&body, "PCH_IXP_DIRECTORY");
    assert_eq!(pch["outages"], 0);
    assert_eq!(pch["metrics"], 0);
    assert_eq!(pch["ixp_samples"], 3);
    assert_eq!(pch["data_available"], true);
    for key in ["IODA", "IXP_TRAFFIC_OPTIONAL", "ISOC_PULSE"] {
        assert_zero_source(by_source(&body, key));
    }
    assert_eq!(freshness(&body, "CLOUDFLARE_RADAR")["record_count"], 8);
    assert_eq!(freshness(&body, "OONI")["record_count"], 2);
    assert_eq!(freshness(&body, "PCH_IXP_DIRECTORY")["record_count"], 6);
    assert_eq!(freshness(&body, "IODA")["record_count"], 1);
    assert_eq!(
        freshness(&body, "IXP_TRAFFIC_OPTIONAL")["record_count"],
        0,
        "non-admissible/unconsented traffic samples are excluded from the source count"
    );
    assert_eq!(freshness(&body, "ISOC_PULSE")["record_count"], 1);
    assert_eq!(freshness(&body, "IODA")["license_status"], "pending");
    assert_eq!(freshness(&body, "IODA")["data_available"], false);
    assert_eq!(freshness(&body, "ISOC_PULSE")["consent_required"], false);
    assert_eq!(
        freshness(&body, "IXP_TRAFFIC_OPTIONAL")["consent_required"],
        true
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn outage_analytics_country_and_date_filters(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-filters-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let pl = get_json(&app, &format!("{ANALYTICS}?country=pl&{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&pl);
    assert_eq!(pl["gated"], false);
    assert_eq!(pl["outages_available"], true);
    assert_eq!(pl["metrics_available"], true);
    assert_eq!(pl["ixp_traffic_available"], true);
    assert_eq!(
        pl["totals"],
        json!({"outages": 1, "countries": 1, "asns": 0, "metric_points": 5})
    );
    assert_eq!(
        pl["by_country"],
        json!([{
            "country_code": "PL",
            "country_name_pl": "Polska",
            "outages": 1,
            "asns": 0,
            "metric_points": 5
        }])
    );
    let pl_metrics = pl["by_metric"].as_array().expect("by_metric");
    assert_eq!(pl_metrics.len(), 3);
    assert_eq!(pl_metrics[0]["metric"], "ANOMALY_INDEX");
    assert_eq!(pl_metrics[0]["points"], 2);
    assert_eq!(pl_metrics[1]["metric"], "LATENCY_MS");
    assert_eq!(pl_metrics[1]["points"], 1);
    assert!(approx(&pl_metrics[1]["latest_value"], 12.5));
    assert_eq!(pl_metrics[2]["metric"], "QUALITY_INDEX");
    assert_eq!(pl_metrics[2]["points"], 2);
    assert_eq!(pl["outages"].as_array().expect("outages").len(), 1);
    assert_eq!(pl["outages"][0]["external_id"], "cf:outage:pl");
    assert_eq!(pl["ixp_samples"].as_array().expect("samples").len(), 2);
    assert_eq!(by_source(&pl, "CLOUDFLARE_RADAR")["outages"], 1);
    assert_eq!(by_source(&pl, "CLOUDFLARE_RADAR")["metrics"], 3);
    assert_eq!(by_source(&pl, "OONI")["metrics"], 2);
    assert_eq!(by_source(&pl, "PCH_IXP_DIRECTORY")["ixp_samples"], 2);

    let de = get_json(&app, &format!("{ANALYTICS}?country=DE&{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&de);
    assert_eq!(
        de["totals"],
        json!({"outages": 1, "countries": 1, "asns": 1, "metric_points": 1})
    );
    assert_eq!(
        de["by_country"],
        json!([{
            "country_code": "DE",
            "country_name_pl": "Niemcy",
            "outages": 1,
            "asns": 1,
            "metric_points": 1
        }])
    );
    assert_eq!(de["by_metric"].as_array().expect("by_metric").len(), 1);
    assert_eq!(de["by_metric"][0]["metric"], "LATENCY_MS");
    assert_eq!(de["by_metric"][0]["points"], 1);
    assert!(approx(&de["by_metric"][0]["latest_value"], 20.0));
    assert_eq!(
        de["by_metric"][0]["latest_period_end"],
        "2026-12-19T00:00:00Z"
    );
    assert_eq!(de["outages"].as_array().expect("outages").len(), 1);
    assert_eq!(de["outages"][0]["external_id"], "cf:outage:asn");
    assert_eq!(de["ixp_samples"].as_array().expect("samples").len(), 1);
    assert_eq!(de["ixp_samples"][0]["ixp_external_id"], "ix:de-fra");
    assert_eq!(by_source(&de, "OONI")["metrics"], 0);
    assert_eq!(by_source(&de, "PCH_IXP_DIRECTORY")["ixp_samples"], 1);

    let old = get_json(
        &app,
        &format!("{ANALYTICS}?from=2025-11-01&to=2025-11-30"),
        &jar,
        IP,
    )
    .await;
    assert_no_outage_forbidden(&old);
    assert_eq!(old["gated"], false);
    assert_eq!(
        old["totals"],
        json!({"outages": 1, "countries": 1, "asns": 0, "metric_points": 1})
    );
    assert_eq!(old["by_metric"].as_array().expect("by_metric").len(), 1);
    assert_eq!(old["by_metric"][0]["metric"], "QUALITY_INDEX");
    assert_eq!(old["by_metric"][0]["points"], 1);
    assert!(approx(&old["by_metric"][0]["latest_value"], 1.0));
    assert_eq!(
        old["by_metric"][0]["latest_period_end"],
        "2025-11-02T00:00:00Z"
    );
    assert_eq!(old["outages"][0]["external_id"], "cf:outage:old");
    assert_eq!(old["ixp_samples"].as_array().expect("samples").len(), 1);
    assert_eq!(old["ixp_samples"][0]["metric"], "TRAFFIC_GBPS_95TH");
    assert!(approx(&old["ixp_samples"][0]["value"], 10.0));
    assert_eq!(by_source(&old, "CLOUDFLARE_RADAR")["outages"], 1);
    assert_eq!(by_source(&old, "CLOUDFLARE_RADAR")["metrics"], 1);
    assert_eq!(by_source(&old, "OONI")["metrics"], 0);
    assert_eq!(by_source(&old, "PCH_IXP_DIRECTORY")["ixp_samples"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn analytics_caps_outages_and_ixp_samples_at_fifty(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-caps-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    sqlx::query(
        "INSERT INTO network_outage_events (
             source_key, external_id, title, scope, country_code, detected_at, active
         )
         SELECT 'CLOUDFLARE_RADAR', 'cf:cap:' || g, 'Capacity outage ' || g,
                'COUNTRY', 'PL', '2026-12-20T00:00:00Z'::timestamptz + (g || ' seconds')::interval,
                true
         FROM generate_series(1, 55) AS g",
    )
    .execute(&pool)
    .await
    .expect("bulk outage rows");
    sqlx::query(
        "INSERT INTO network_ixp_traffic_samples (
             source_key, ixp_id, ixp_external_id, metric, period_start,
             period_end, value, sample_kind, active
         )
         SELECT 'PCH_IXP_DIRECTORY', $1, 'ix:pl-waw', 'TRAFFIC_GBPS_AVG',
                ('2026-01-01'::date + g), ('2026-01-02'::date + g),
                50.0 + g, 'PUBLIC_STATS', true
         FROM generate_series(1, 55) AS g",
    )
    .bind(fixtures.pch_ixp_pl)
    .execute(&pool)
    .await
    .expect("bulk IXP samples");

    let body = get_json(
        &app,
        &format!("{ANALYTICS}?from=2026-01-01&to=2026-12-31"),
        &jar,
        IP,
    )
    .await;
    assert_no_outage_forbidden(&body);
    assert_eq!(body["totals"]["outages"], 57);
    assert_eq!(body["outages"].as_array().expect("outages").len(), 50);
    // Newest detected_at first, deterministic id tie-breaker.
    assert_eq!(body["outages"][0]["external_id"], "cf:cap:55");
    assert_eq!(body["ixp_samples"].as_array().expect("samples").len(), 50);
    assert_eq!(by_source(&body, "CLOUDFLARE_RADAR")["outages"], 57);
    assert_eq!(by_source(&body, "PCH_IXP_DIRECTORY")["ixp_samples"], 58);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn ixp_traffic_endpoint_pch_filters_ordering_and_temp_consent_source(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-ixp-traffic-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let body = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&body);
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["available"], true);
    assert_eq!(body["gated"], false);
    let notice = body["notice"].as_str().expect("notice");
    assert!(notice.contains(PCH_TRAFFIC_UNIT_NOTICE), "{notice}");
    assert!(notice.contains(IXP_TRAFFIC_PENDING_NOTICE), "{notice}");
    let samples = body["samples"].as_array().expect("samples");
    assert_eq!(samples.len(), 3, "{body}");
    assert_eq!(samples[0]["source_key"], "PCH_IXP_DIRECTORY");
    assert_eq!(samples[0]["ixp_id"], fixtures.pch_ixp_pl);
    assert_eq!(samples[0]["ixp_external_id"], "ix:pl-waw");
    assert_eq!(samples[0]["ixp_name"], "PCH IXP Warszawa");
    assert_eq!(samples[0]["metric"], "TRAFFIC_GBPS_PEAK");
    assert_eq!(samples[0]["period_start"], "2026-12-02");
    assert_eq!(samples[0]["period_end"], "2026-12-03");
    assert!(approx(&samples[0]["value"], 200.5));
    assert_eq!(samples[0]["unit"], "Gbps");
    assert_eq!(samples[0]["sample_kind"], "PUBLIC_STATS");
    assert_eq!(samples[1]["ixp_id"], fixtures.pch_ixp_de);
    assert_eq!(samples[1]["metric"], "TRAFFIC_GBPS_95TH");
    assert!(approx(&samples[1]["value"], 88.0));
    assert_eq!(samples[2]["metric"], "TRAFFIC_GBPS_AVG");
    assert!(approx(&samples[2]["value"], 123.456));
    assert!(
        samples
            .iter()
            .all(|sample| sample["source_key"] == "PCH_IXP_DIRECTORY"),
        "pending IXP_TRAFFIC_OPTIONAL/TEST_PENDING samples hidden: {body}"
    );

    let pl = get_json(
        &app,
        &format!("{IXP_TRAFFIC}?ixp_id={}&{RANGE}", fixtures.pch_ixp_pl),
        &jar,
        IP,
    )
    .await;
    assert_eq!(pl["available"], true);
    let pl_samples = pl["samples"].as_array().expect("samples");
    assert_eq!(pl_samples.len(), 2);
    assert_eq!(pl_samples[0]["metric"], "TRAFFIC_GBPS_PEAK");
    assert_eq!(pl_samples[1]["metric"], "TRAFFIC_GBPS_AVG");

    let de = get_json(
        &app,
        &format!("{IXP_TRAFFIC}?ixp_id={}&{RANGE}", fixtures.pch_ixp_de),
        &jar,
        IP,
    )
    .await;
    assert_eq!(de["samples"].as_array().expect("samples").len(), 1);
    assert_eq!(de["samples"][0]["ixp_external_id"], "ix:de-fra");

    let unknown = get_json(
        &app,
        &format!("{IXP_TRAFFIC}?ixp_id=999999&{RANGE}"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(unknown["available"], true);
    assert_eq!(unknown["samples"], json!([]));

    let limited = get_json(&app, &format!("{IXP_TRAFFIC}?limit=1&{RANGE}"), &jar, IP).await;
    assert_eq!(limited["samples"].as_array().expect("samples").len(), 1);
    assert_eq!(limited["samples"][0]["metric"], "TRAFFIC_GBPS_PEAK");

    let old = get_json(
        &app,
        &format!("{IXP_TRAFFIC}?from=2025-11-01&to=2025-11-30"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(old["available"], true);
    assert_eq!(old["samples"].as_array().expect("samples").len(), 1);
    assert!(approx(&old["samples"][0]["value"], 10.0));

    // A temporary approved+enabled consent-required source is exposed, while
    // pending IXP_TRAFFIC_OPTIONAL stays excluded.
    insert_temp_consent_traffic_source(&pool, &fixtures).await;
    let with_temp = get_json(&app, &format!("{IXP_TRAFFIC}?{RANGE}"), &jar, IP).await;
    assert_no_outage_forbidden(&with_temp);
    let temp_samples = with_temp["samples"].as_array().expect("samples");
    assert_eq!(temp_samples.len(), 4);
    assert_eq!(temp_samples[0]["source_key"], "TEST_IXP_TRAFFIC");
    assert_eq!(temp_samples[0]["ixp_id"], fixtures.pch_ixp_pl);
    assert_eq!(temp_samples[0]["metric"], "TRAFFIC_GBPS_AVG");
    assert_eq!(temp_samples[0]["period_start"], "2026-12-03");
    assert_eq!(temp_samples[0]["period_end"], "2026-12-04");
    assert!(approx(&temp_samples[0]["value"], 42.5));
    assert_eq!(temp_samples[0]["unit"], "Gbps");
    assert_eq!(temp_samples[0]["sample_kind"], "CUSTOMER_SCOPED");
    assert!(
        temp_samples
            .iter()
            .all(|sample| sample["source_key"] != "IXP_TRAFFIC_OPTIONAL")
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sources_route_reports_new_analytics_record_counts_and_restored_sources_empty(
    pool: PgPool,
) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-outages-sources-admin", ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    // Non-admissible traffic samples (OONI is generic-approved without written
    // consent evidence; CUSTOMER_SCOPED under PCH is not PUBLIC_STATS) must not
    // inflate `/network/sources` record_count.
    insert_extra_ixp_sample(
        &pool,
        &fixtures,
        "OONI",
        "TRAFFIC_GBPS_AVG",
        "2026-12-05",
        "2026-12-06",
        1.0,
        "PUBLIC_STATS",
    )
    .await;
    insert_extra_ixp_sample(
        &pool,
        &fixtures,
        "PCH_IXP_DIRECTORY",
        "TRAFFIC_GBPS_AVG",
        "2026-12-05",
        "2026-12-06",
        2.0,
        "CUSTOMER_SCOPED",
    )
    .await;

    let body = get_json(&app, SOURCES, &jar, IP).await;
    assert_no_outage_forbidden(&body);
    let cloudflare = source(&body, "CLOUDFLARE_RADAR");
    assert_eq!(cloudflare["record_count"], 8);
    assert_eq!(cloudflare["data_available"], true);
    assert_eq!(cloudflare["license_status"], "approved");
    let ooni = source(&body, "OONI");
    assert_eq!(ooni["record_count"], 2);
    assert_eq!(ooni["data_available"], true);
    let pch = source(&body, "PCH_IXP_DIRECTORY");
    assert_eq!(
        pch["record_count"], 6,
        "2 IXPs + 4 admissible PUBLIC_STATS samples; CUSTOMER_SCOPED is excluded"
    );
    assert_eq!(pch["data_available"], true);
    let ioda = source(&body, "IODA");
    assert_eq!(ioda["record_count"], 1);
    assert_eq!(ioda["data_available"], false);
    assert_eq!(ioda["consent_required"], true);
    let ixp_optional = source(&body, "IXP_TRAFFIC_OPTIONAL");
    assert_eq!(
        ixp_optional["record_count"], 0,
        "IXP_TRAFFIC_OPTIONAL requires consent_required=true plus written consent"
    );
    assert_eq!(ixp_optional["data_available"], false);
    assert_eq!(ixp_optional["consent_required"], true);
    let isoc = source(&body, "ISOC_PULSE");
    assert_eq!(isoc["record_count"], 1);
    assert_eq!(isoc["data_available"], false);
    assert_eq!(isoc["consent_required"], false);
    let restored = source(&body, "IT_AGCOM_COVERAGE");
    assert_eq!(restored["record_count"], 0);
    assert_eq!(restored["data_available"], false);
    assert_eq!(restored["enabled"], false);
    assert_eq!(restored["license_status"], "approved");

    // IXP_TRAFFIC_OPTIONAL must keep consent_required=true even when consent
    // reference/date are present; flipping it off cannot activate the source.
    common::network_consent::drop_consent_constraint(&pool).await;
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = true, license_status = 'approved', consent_required = false,
             consent_reference = 'TEST-IXP-OPTIONAL', consent_date = '2026-12-01'
         WHERE key = 'IXP_TRAFFIC_OPTIONAL'",
    )
    .execute(&pool)
    .await
    .expect("activate IXP_TRAFFIC_OPTIONAL with consent_required=false");
    let without_required = get_json(&app, SOURCES, &jar, IP).await;
    let ixp_optional = source(&without_required, "IXP_TRAFFIC_OPTIONAL");
    assert_eq!(
        ixp_optional["record_count"], 0,
        "consent_required=false must not admit IXP_TRAFFIC_OPTIONAL traffic samples"
    );
    assert_eq!(ixp_optional["data_available"], false);

    sqlx::query(
        "UPDATE source_catalog SET consent_required = true
         WHERE key = 'IXP_TRAFFIC_OPTIONAL'",
    )
    .execute(&pool)
    .await
    .expect("restore consent_required=true");
    let with_required = get_json(&app, SOURCES, &jar, IP).await;
    let ixp_optional = source(&with_required, "IXP_TRAFFIC_OPTIONAL");
    assert_eq!(ixp_optional["record_count"], 1);
    assert_eq!(ixp_optional["data_available"], true);
}
