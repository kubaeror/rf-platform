//! Wave 7 country coverage pack API/analytics tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_coverage_api -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_coverage::{
    ANACOM_LICENSE, ANALYTICS, ARCEP_LICENSE, COVERAGE, OFCOM_LICENSE, PACKS, RTR_LICENSE, SOURCES,
    assert_no_coverage_forbidden, get, get_error, get_json, logged_in, seed,
};

const IP: &str = "198.51.100.262";
const ADMIN_USERNAME: &str = "network-coverage-admin";
const ADMIN_PASSWORD: &str = "network coverage password";

const UNIT_KEYS: [&str; 13] = [
    "country_code",
    "geography_type",
    "has_geometry",
    "level",
    "metric",
    "period_date",
    "source_key",
    "technology",
    "unit",
    "unit_code",
    "unit_id",
    "unit_name",
    "value",
];

const PACK_KEYS: [&str; 9] = [
    "attribution",
    "country_code",
    "data_available",
    "dataset_version",
    "latest_period",
    "license",
    "source_key",
    "terms_url",
    "unit_count",
];

const TECH_STATS_KEYS: [&str; 9] = [
    "max_value",
    "median_value",
    "metric",
    "min_value",
    "period_max",
    "source_key",
    "technology",
    "unit",
    "units",
];

const SOURCE_KEYS: [&str; 4] = [
    "ANACOM_COVERAGE",
    "ARCEP_COVERAGE",
    "OFCOM_CONNECTED_NATIONS",
    "RTR_BROADBAND_ATLAS",
];

fn approx(value: &Value, expected: f64) -> bool {
    value
        .as_f64()
        .is_some_and(|value| (value - expected).abs() < 1e-4)
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items")
}

fn item_for<'a>(body: &'a Value, unit_code: &str, technology: &str, metric: &str) -> &'a Value {
    items(body)
        .iter()
        .find(|item| {
            item["unit_code"] == unit_code
                && item["technology"] == technology
                && item["metric"] == metric
        })
        .unwrap_or_else(|| panic!("missing {unit_code}/{technology}/{metric}: {body}"))
}

fn source_row<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["by_source"]
        .as_array()
        .expect("by_source")
        .iter()
        .find(|row| row["source_key"] == key)
        .unwrap_or_else(|| panic!("missing by_source {key}: {body}"))
}

fn country_row<'a>(body: &'a Value, code: &str) -> &'a Value {
    body["by_country"]
        .as_array()
        .expect("by_country")
        .iter()
        .find(|row| row["country_code"] == code)
        .unwrap_or_else(|| panic!("missing by_country {code}: {body}"))
}

fn tech_row<'a>(rows: &'a [Value], technology: &str, metric: &str, source_key: &str) -> &'a Value {
    rows.iter()
        .find(|row| {
            row["technology"] == technology
                && row["metric"] == metric
                && row["source_key"] == source_key
        })
        .unwrap_or_else(|| panic!("missing tech row {technology}/{metric}/{source_key}: {rows:?}"))
}

fn assert_keys(value: &Value, expected: &[&str]) {
    let mut actual: Vec<&str> = value
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    actual.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(actual, expected, "unexpected keys in {value}");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_endpoints_require_auth_reject_as_of_and_validate(pool: PgPool) {
    let state = common::state(pool.clone());
    let app = api_server::app(state.clone());
    let anonymous = common::CookieJar::default();
    for base in [COVERAGE, PACKS, ANALYTICS] {
        let response = get(&app, base, &anonymous, IP).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{base}");
        let body = common::body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{base}");
    }

    let (_state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    for base in [COVERAGE, PACKS, ANALYTICS] {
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
        assert_no_coverage_forbidden(&body);

        let (status, error) = get_error(&app, &format!("{base}?as_of=2026-12-01"), &jar, IP).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{base}");
        assert_eq!(
            error["error"]["message"], "as_of is not supported for current data",
            "{base}"
        );
    }

    // Before data is seeded, approved packs are still listed without values.
    let empty_packs = get_json(&app, PACKS, &jar, IP).await;
    assert_eq!(empty_packs.as_array().expect("packs").len(), 4);
    for pack in empty_packs.as_array().expect("packs") {
        assert_eq!(pack["unit_count"], 0);
        assert_eq!(pack["latest_period"], Value::Null);
        assert_eq!(pack["data_available"], false);
        assert_eq!(pack["dataset_version"], Value::Null);
    }
    let empty_analytics = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_eq!(empty_analytics["available"], true);
    assert_eq!(empty_analytics["gated"], false);
    assert_eq!(empty_analytics["by_country"], json!([]));
    assert_eq!(empty_analytics["by_technology"], json!([]));

    let _fixtures = seed(&pool).await;

    for (uri, expected_fragment) in [
        (format!("{COVERAGE}?country=POL"), "two-letter"),
        (format!("{COVERAGE}?country=P1"), "two-letter"),
        (format!("{COVERAGE}?technology=NOPE"), "technology"),
        (format!("{COVERAGE}?metric=AVG"), "metric"),
        (format!("{COVERAGE}?level=REGION"), "level"),
        (
            format!("{COVERAGE}?geography_type=INDOORX"),
            "geography_type",
        ),
        (
            format!("{COVERAGE}?source=IT_AGCOM_COVERAGE"),
            "source must be one of",
        ),
        (
            format!("{COVERAGE}?source=EU_BROADBAND_COVERAGE"),
            "source must be one of",
        ),
        (
            format!("{COVERAGE}?source=TEST_PENDING"),
            "source must be one of",
        ),
        (format!("{COVERAGE}?period_date=not-a-date"), "period_date"),
        (format!("{COVERAGE}?period_date=2026-13-01"), "period_date"),
        (format!("{COVERAGE}?limit=0"), "1 and 200"),
        (format!("{COVERAGE}?limit=201"), "1 and 200"),
        (format!("{COVERAGE}?limit=abc"), "1 and 200"),
        (format!("{COVERAGE}?offset=-1"), "offset"),
        (format!("{COVERAGE}?offset=abc"), "offset"),
        (format!("{ANALYTICS}?country=POL"), "two-letter"),
        (format!("{ANALYTICS}?technology=SATELLITE"), "technology"),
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
async fn coverage_list_contract_latest_period_filters_sorting_and_pagination(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-coverage-list-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let body = get_json(&app, COVERAGE, &jar, IP).await;
    assert_no_coverage_forbidden(&body);
    assert_eq!(body["total"], 14);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    let all = items(&body);
    assert_eq!(all.len(), 14);
    for item in all {
        assert_keys(item, &UNIT_KEYS);
        assert!(
            !matches!(
                item["unit_code"].as_str(),
                Some("FR-INACTIVE-1" | "PL-PENDING-1" | "IT-DISABLED-1")
            ),
            "hidden unit leaked: {item}"
        );
        assert_eq!(
            item["period_date"], "2026-09-30",
            "older/inactive period leaked: {item}"
        );
    }
    let values: Vec<f64> = all
        .iter()
        .map(|item| item["value"].as_f64().expect("value"))
        .collect();
    assert!(
        values.windows(2).all(|pair| pair[0] >= pair[1]),
        "default order must be value DESC: {values:?}"
    );

    let top = &all[0];
    assert!(top["unit_id"].as_i64().is_some_and(|id| id > 0));
    assert_eq!(top["unit_code"], "PT-LAU-1");
    assert_eq!(top["unit_name"], "Testópolis");
    assert_eq!(top["country_code"], "PT");
    assert_eq!(top["level"], "LAU");
    assert_eq!(top["technology"], "FIXED");
    assert_eq!(top["metric"], "MAX_DOWNLOAD_MBPS");
    assert!(approx(&top["value"], 940.5));
    assert_eq!(top["unit"], "Mbps");
    assert_eq!(top["period_date"], "2026-09-30");
    assert_eq!(top["geography_type"], "PREMISES");
    assert_eq!(top["source_key"], "ANACOM_COVERAGE");
    assert_eq!(top["has_geometry"], true);

    // France FTTH: one latest row per unit, sorted value DESC then unit_name.
    let fr = get_json(
        &app,
        &format!("{COVERAGE}?country=FR&technology=FTTH&metric=COVERAGE_PCT"),
        &jar,
        IP,
    )
    .await;
    assert_no_coverage_forbidden(&fr);
    assert_eq!(fr["total"], 4);
    let fr_items = items(&fr);
    let names: Vec<&str> = fr_items
        .iter()
        .map(|item| item["unit_name"].as_str().expect("unit_name"))
        .collect();
    assert_eq!(
        names,
        vec![
            "Testbourg Delta",
            "Testbourg Alpha",
            "Testbourg Region",
            "Testbourg Beta"
        ]
    );
    let fr_values: Vec<f64> = fr_items
        .iter()
        .map(|item| item["value"].as_f64().expect("value"))
        .collect();
    assert_eq!(fr_values, vec![90.0, 80.0, 80.0, 60.0]);
    assert_eq!(
        item_for(&fr, "FR-LAU-1", "FTTH", "COVERAGE_PCT")["has_geometry"],
        true
    );
    assert_eq!(
        item_for(&fr, "FR-LAU-2", "FTTH", "COVERAGE_PCT")["has_geometry"],
        false
    );
    assert_eq!(
        item_for(&fr, "FR-NUTS-1", "FTTH", "COVERAGE_PCT")["level"],
        "NUTS"
    );
    assert!(
        fr_items
            .iter()
            .all(|item| item["period_date"] == "2026-09-30" && item["unit"] == "percent")
    );

    // Explicit period_date returns that exact older period, still gated and
    // excluding the inactive future row.
    let older = get_json(
        &app,
        &format!(
            "{COVERAGE}?country=FR&technology=FTTH&metric=COVERAGE_PCT&period_date=2026-06-30"
        ),
        &jar,
        IP,
    )
    .await;
    assert_no_coverage_forbidden(&older);
    assert_eq!(older["total"], 2);
    let older_items = items(&older);
    assert_eq!(older_items[0]["unit_code"], "FR-LAU-1");
    assert!(approx(&older_items[0]["value"], 65.0));
    assert_eq!(older_items[0]["period_date"], "2026-06-30");
    assert_eq!(older_items[1]["unit_code"], "FR-LAU-2");
    assert!(approx(&older_items[1]["value"], 50.0));

    // Technology/metric filters.
    let gigabit = get_json(
        &app,
        &format!("{COVERAGE}?technology=GIGABIT&metric=COVERAGE_PCT"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(gigabit["total"], 2);
    assert_eq!(
        items(&gigabit)
            .iter()
            .map(|item| item["unit_code"].as_str().expect("code"))
            .collect::<Vec<_>>(),
        vec!["AT-MUN-1", "AT-MUN-2"]
    );
    let gb_values: Vec<f64> = items(&gigabit)
        .iter()
        .map(|item| item["value"].as_f64().expect("value"))
        .collect();
    assert_eq!(gb_values, vec![88.5, 66.5]);
    assert!(
        items(&gigabit)
            .iter()
            .all(|item| item["source_key"] == "RTR_BROADBAND_ATLAS"
                && item["level"] == "MUNICIPALITY")
    );

    let max_download = get_json(
        &app,
        &format!("{COVERAGE}?metric=MAX_DOWNLOAD_MBPS"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(max_download["total"], 1);
    let download_item = &items(&max_download)[0];
    assert_eq!(download_item["technology"], "FIXED");
    assert_eq!(download_item["unit"], "Mbps");
    assert!(approx(&download_item["value"], 940.5));

    // Level filters.
    for (level, expected_codes) in [
        ("NUTS", vec!["FR-NUTS-1"]),
        ("COUNTRY", vec!["GB-COUNTRY-1"]),
        ("MUNICIPALITY", vec!["AT-MUN-1", "AT-MUN-1", "AT-MUN-2"]),
    ] {
        let filtered = get_json(&app, &format!("{COVERAGE}?level={level}"), &jar, IP).await;
        let codes: Vec<&str> = items(&filtered)
            .iter()
            .map(|item| item["unit_code"].as_str().expect("unit_code"))
            .collect();
        let mut actual = codes.clone();
        let mut expected = expected_codes.clone();
        actual.sort_unstable();
        expected.sort_unstable();
        assert_eq!(actual, expected, "level={level}: {filtered}");
        assert!(items(&filtered).iter().all(|item| item["level"] == level));
    }
    let lau = get_json(&app, &format!("{COVERAGE}?level=LAU"), &jar, IP).await;
    assert_eq!(lau["total"], 9);

    // Geography type filter.
    let outdoor = get_json(
        &app,
        &format!("{COVERAGE}?geography_type=OUTDOOR"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(outdoor["total"], 1);
    let outdoor_item = &items(&outdoor)[0];
    assert_eq!(outdoor_item["unit_code"], "PT-LAU-1");
    assert_eq!(outdoor_item["technology"], "5G");
    assert_eq!(outdoor_item["geography_type"], "OUTDOOR");

    // Source filter for each of the four approved packs.
    for (source_key, expected_total, country_code) in [
        ("ARCEP_COVERAGE", 5, "FR"),
        ("OFCOM_CONNECTED_NATIONS", 3, "GB"),
        ("RTR_BROADBAND_ATLAS", 3, "AT"),
        ("ANACOM_COVERAGE", 3, "PT"),
    ] {
        let filtered = get_json(
            &app,
            &format!("{COVERAGE}?source={source_key}&limit=200"),
            &jar,
            IP,
        )
        .await;
        assert_no_coverage_forbidden(&filtered);
        assert_eq!(filtered["total"], expected_total, "{source_key}");
        assert_eq!(items(&filtered).len(), expected_total as usize);
        assert!(
            items(&filtered).iter().all(|item| {
                item["source_key"] == source_key && item["country_code"] == country_code
            }),
            "{source_key}: {filtered}"
        );
    }

    // Country parsing normalizes case.
    let pt = get_json(&app, &format!("{COVERAGE}?country=pt"), &jar, IP).await;
    assert_eq!(pt["total"], 3);
    assert!(items(&pt).iter().all(|item| item["country_code"] == "PT"));

    // Pagination over the deterministic FR FTTH ordering.
    let page = get_json(
        &app,
        &format!("{COVERAGE}?country=FR&technology=FTTH&metric=COVERAGE_PCT&limit=2&offset=1"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(page["total"], 4);
    assert_eq!(page["limit"], 2);
    assert_eq!(page["offset"], 1);
    let page_names: Vec<&str> = items(&page)
        .iter()
        .map(|item| item["unit_name"].as_str().expect("name"))
        .collect();
    assert_eq!(page_names, vec!["Testbourg Alpha", "Testbourg Region"]);

    // Existing source catalog counts include coverage units/stats.
    let sources = get_json(&app, SOURCES, &jar, IP).await;
    let arcep_source = sources["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == "ARCEP_COVERAGE")
        .expect("ARCEP source");
    assert_eq!(arcep_source["data_available"], true);
    assert!(
        arcep_source["record_count"]
            .as_i64()
            .is_some_and(|count| count > 0)
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_packs_list_only_approved_four_with_metadata(pool: PgPool) {
    let (_state, app, jar) =
        logged_in(&pool, IP, "network-coverage-packs-admin", ADMIN_PASSWORD).await;
    let _fixtures = seed(&pool).await;

    let packs = get_json(&app, PACKS, &jar, IP).await;
    assert_no_coverage_forbidden(&packs);
    let rows = packs.as_array().expect("packs");
    assert_eq!(rows.len(), 4);
    let keys: Vec<&str> = rows
        .iter()
        .map(|pack| pack["source_key"].as_str().expect("source_key"))
        .collect();
    assert_eq!(
        keys,
        vec![
            "ANACOM_COVERAGE",
            "ARCEP_COVERAGE",
            "OFCOM_CONNECTED_NATIONS",
            "RTR_BROADBAND_ATLAS"
        ]
    );
    for pack in rows {
        assert_keys(pack, &PACK_KEYS);
        assert_eq!(pack["latest_period"], "2026-09-30");
        assert_eq!(pack["data_available"], true);
    }

    let by_key = |key: &str| {
        rows.iter()
            .find(|pack| pack["source_key"] == key)
            .unwrap_or_else(|| panic!("missing pack {key}"))
    };

    let anacom = by_key("ANACOM_COVERAGE");
    assert_eq!(anacom["country_code"], "PT");
    assert_eq!(anacom["license"], ANACOM_LICENSE);
    assert!(
        anacom["attribution"]
            .as_str()
            .is_some_and(|value| value.contains("ANACOM"))
    );
    assert_eq!(
        anacom["terms_url"],
        "https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas"
    );
    assert_eq!(anacom["dataset_version"], "anacom-2026-q3");
    assert_eq!(anacom["unit_count"], 1);

    let arcep = by_key("ARCEP_COVERAGE");
    assert_eq!(arcep["country_code"], "FR");
    assert_eq!(arcep["license"], ARCEP_LICENSE);
    assert!(
        arcep["attribution"]
            .as_str()
            .is_some_and(|value| value.contains("ARCEP"))
    );
    assert_eq!(
        arcep["terms_url"],
        "https://www.data.gouv.fr/datasets/mon-reseau-mobile"
    );
    assert_eq!(arcep["dataset_version"], "arcep-2026-q3");
    assert_eq!(arcep["unit_count"], 4);

    let ofcom = by_key("OFCOM_CONNECTED_NATIONS");
    assert_eq!(ofcom["country_code"], "GB");
    assert_eq!(ofcom["license"], OFCOM_LICENSE);
    assert!(
        ofcom["attribution"]
            .as_str()
            .is_some_and(|value| value.contains("Ofcom"))
    );
    assert_eq!(
        ofcom["terms_url"],
        "https://www.ofcom.org.uk/about-ofcom/our-research/opendata"
    );
    assert_eq!(ofcom["dataset_version"], "ofcom-2026-q3");
    assert_eq!(ofcom["unit_count"], 3);

    let rtr = by_key("RTR_BROADBAND_ATLAS");
    assert_eq!(rtr["country_code"], "AT");
    assert_eq!(rtr["license"], RTR_LICENSE);
    assert!(
        rtr["attribution"]
            .as_str()
            .is_some_and(|value| value.contains("Breitbandatlas"))
    );
    assert_eq!(rtr["terms_url"], "https://www.data.gv.at/breitbandatlas");
    assert_eq!(rtr["dataset_version"], "rtr-2026-q3");
    assert_eq!(rtr["unit_count"], 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn coverage_analytics_aggregates_min_median_max_and_filters(pool: PgPool) {
    let (_state, app, jar) = logged_in(
        &pool,
        IP,
        "network-coverage-analytics-admin",
        ADMIN_PASSWORD,
    )
    .await;
    let _fixtures = seed(&pool).await;

    let body = get_json(&app, ANALYTICS, &jar, IP).await;
    assert_no_coverage_forbidden(&body);
    let serialized = serde_json::to_string(&body).expect("serialize analytics");
    for forbidden in ["\"average\"", "\"avg\"", "\"mean\""] {
        assert!(
            !serialized.contains(forbidden),
            "unweighted average key {forbidden} must not appear: {serialized}"
        );
    }
    assert!(body["generated_at"].as_str().is_some());
    assert_eq!(body["gated"], false);
    assert_eq!(body["available"], true);
    assert_eq!(body["country_code"], Value::Null);
    assert_eq!(body["packs"].as_array().expect("packs").len(), 4);
    assert_eq!(
        body["packs"]
            .as_array()
            .expect("packs")
            .iter()
            .map(|pack| pack["source_key"].as_str().expect("key"))
            .collect::<Vec<_>>(),
        vec![
            "ANACOM_COVERAGE",
            "ARCEP_COVERAGE",
            "OFCOM_CONNECTED_NATIONS",
            "RTR_BROADBAND_ATLAS"
        ]
    );

    // by_country: country names from geo_countries and unit counts.
    let countries = body["by_country"].as_array().expect("by_country");
    assert_eq!(
        countries
            .iter()
            .map(|row| row["country_code"].as_str().expect("country"))
            .collect::<Vec<_>>(),
        vec!["AT", "FR", "GB", "PT"]
    );
    for (code, name, units) in [
        ("AT", "Austria", 2),
        ("FR", "Francja", 4),
        ("GB", "Wielka Brytania", 3),
        ("PT", "Portugalia", 1),
    ] {
        let row = country_row(&body, code);
        assert_eq!(row["country_name_pl"], name);
        assert_eq!(row["units"], units);
        assert_eq!(row["latest_period"], "2026-09-30");
    }
    let fr = country_row(&body, "FR");
    let fr_breakdown = fr["technology_breakdown"].as_array().expect("breakdown");
    assert_eq!(fr_breakdown.len(), 2);
    let fr_ftth = tech_row(fr_breakdown, "FTTH", "COVERAGE_PCT", "ARCEP_COVERAGE");
    assert_keys(fr_ftth, &TECH_STATS_KEYS);
    assert_eq!(fr_ftth["technology"], "FTTH");
    assert_eq!(fr_ftth["metric"], "COVERAGE_PCT");
    assert_eq!(fr_ftth["unit"], "percent");
    assert_eq!(fr_ftth["units"], 4);
    assert!(approx(&fr_ftth["min_value"], 60.0));
    assert!(approx(&fr_ftth["median_value"], 80.0));
    assert!(approx(&fr_ftth["max_value"], 90.0));
    assert_eq!(fr_ftth["period_max"], "2026-09-30");
    assert_eq!(fr_ftth["source_key"], "ARCEP_COVERAGE");
    let fr_5g = tech_row(fr_breakdown, "5G", "COVERAGE_PCT", "ARCEP_COVERAGE");
    assert_eq!(fr_5g["units"], 1);
    assert!(approx(&fr_5g["min_value"], 91.0));
    assert!(approx(&fr_5g["median_value"], 91.0));
    assert!(approx(&fr_5g["max_value"], 91.0));

    // by_technology: deterministic order, median SQL, no weighted/unweighted average.
    let by_tech = body["by_technology"].as_array().expect("by_technology");
    assert_eq!(by_tech.len(), 8);
    let sort_keys: Vec<(String, String, String)> = by_tech
        .iter()
        .map(|row| {
            (
                row["technology"].as_str().expect("tech").to_string(),
                row["metric"].as_str().expect("metric").to_string(),
                row["source_key"].as_str().expect("source").to_string(),
            )
        })
        .collect();
    let mut sorted_keys = sort_keys.clone();
    sorted_keys.sort();
    assert_eq!(
        sort_keys, sorted_keys,
        "by_technology must be deterministic"
    );

    let arcep_ftth = tech_row(by_tech, "FTTH", "COVERAGE_PCT", "ARCEP_COVERAGE");
    assert_eq!(arcep_ftth["units"], 4);
    assert!(approx(&arcep_ftth["min_value"], 60.0));
    assert!(approx(&arcep_ftth["median_value"], 80.0));
    assert!(approx(&arcep_ftth["max_value"], 90.0));
    assert_eq!(arcep_ftth["period_max"], "2026-09-30");
    assert_eq!(arcep_ftth["unit"], "percent");

    let ofcom_ftth = tech_row(by_tech, "FTTH", "COVERAGE_PCT", "OFCOM_CONNECTED_NATIONS");
    assert_eq!(ofcom_ftth["units"], 3);
    assert!(approx(&ofcom_ftth["min_value"], 75.0));
    assert!(approx(&ofcom_ftth["median_value"], 85.0));
    assert!(approx(&ofcom_ftth["max_value"], 95.0));

    let rtr_gigabit = tech_row(by_tech, "GIGABIT", "COVERAGE_PCT", "RTR_BROADBAND_ATLAS");
    assert_eq!(rtr_gigabit["units"], 2);
    assert!(approx(&rtr_gigabit["min_value"], 66.5));
    assert!(approx(&rtr_gigabit["median_value"], 77.5));
    assert!(approx(&rtr_gigabit["max_value"], 88.5));
    assert_eq!(rtr_gigabit["period_max"], "2026-09-30");

    let anacom_max = tech_row(by_tech, "FIXED", "MAX_DOWNLOAD_MBPS", "ANACOM_COVERAGE");
    assert_eq!(anacom_max["units"], 1);
    assert_eq!(anacom_max["metric"], "MAX_DOWNLOAD_MBPS");
    assert_eq!(anacom_max["unit"], "Mbps");
    assert!(approx(&anacom_max["min_value"], 940.5));
    assert!(approx(&anacom_max["median_value"], 940.5));
    assert!(approx(&anacom_max["max_value"], 940.5));

    let anacom_5g = tech_row(by_tech, "5G", "COVERAGE_PCT", "ANACOM_COVERAGE");
    assert!(approx(&anacom_5g["median_value"], 95.0));
    let arcep_5g = tech_row(by_tech, "5G", "COVERAGE_PCT", "ARCEP_COVERAGE");
    assert!(approx(&arcep_5g["median_value"], 91.0));

    // by_source: canonical four keys, sorted, active gated latest-stat counts.
    let by_source = body["by_source"].as_array().expect("by_source");
    assert_eq!(
        by_source
            .iter()
            .map(|row| row["source_key"].as_str().expect("source"))
            .collect::<Vec<_>>(),
        SOURCE_KEYS
    );
    for (key, units, stats) in [
        ("ANACOM_COVERAGE", 1, 3),
        ("ARCEP_COVERAGE", 4, 5),
        ("OFCOM_CONNECTED_NATIONS", 3, 3),
        ("RTR_BROADBAND_ATLAS", 2, 3),
    ] {
        let row = source_row(&body, key);
        assert_eq!(row["units"], units, "{key}");
        assert_eq!(row["stats"], stats, "{key}");
        assert_eq!(row["latest_period"], "2026-09-30", "{key}");
        assert_eq!(row["data_available"], true, "{key}");
    }

    // Country filter narrows every aggregate but keeps the pack catalog.
    let fr_body = get_json(&app, &format!("{ANALYTICS}?country=FR"), &jar, IP).await;
    assert_no_coverage_forbidden(&fr_body);
    assert_eq!(fr_body["country_code"], "FR");
    assert_eq!(fr_body["available"], true);
    assert_eq!(fr_body["gated"], false);
    assert_eq!(fr_body["packs"].as_array().expect("packs").len(), 4);
    assert_eq!(
        fr_body["by_country"].as_array().expect("countries").len(),
        1
    );
    assert_eq!(country_row(&fr_body, "FR")["units"], 4);
    assert_eq!(
        fr_body["by_technology"]
            .as_array()
            .expect("tech")
            .iter()
            .map(|row| row["technology"].as_str().expect("tech"))
            .collect::<Vec<_>>(),
        vec!["5G", "FTTH"]
    );
    assert_eq!(source_row(&fr_body, "ARCEP_COVERAGE")["units"], 4);
    assert_eq!(source_row(&fr_body, "ARCEP_COVERAGE")["stats"], 5);
    assert_eq!(
        source_row(&fr_body, "ARCEP_COVERAGE")["data_available"],
        true
    );
    for key in [
        "ANACOM_COVERAGE",
        "OFCOM_CONNECTED_NATIONS",
        "RTR_BROADBAND_ATLAS",
    ] {
        let row = source_row(&fr_body, key);
        assert_eq!(row["units"], 0, "{key}");
        assert_eq!(row["stats"], 0, "{key}");
        assert_eq!(row["latest_period"], Value::Null, "{key}");
        assert_eq!(row["data_available"], false, "{key}");
    }

    // Country + technology filters narrow breakdown and technology aggregates.
    let fr_ftth_body = get_json(
        &app,
        &format!("{ANALYTICS}?country=FR&technology=FTTH"),
        &jar,
        IP,
    )
    .await;
    assert_no_coverage_forbidden(&fr_ftth_body);
    assert_eq!(
        fr_ftth_body["by_technology"]
            .as_array()
            .expect("tech")
            .len(),
        1
    );
    let fr_ftth_row = &fr_ftth_body["by_technology"][0];
    assert_eq!(fr_ftth_row["source_key"], "ARCEP_COVERAGE");
    assert_eq!(fr_ftth_row["units"], 4);
    assert!(approx(&fr_ftth_row["median_value"], 80.0));
    assert_eq!(
        country_row(&fr_ftth_body, "FR")["technology_breakdown"]
            .as_array()
            .expect("breakdown")
            .len(),
        1
    );
    assert_eq!(source_row(&fr_ftth_body, "ARCEP_COVERAGE")["stats"], 4);

    let gigabit_body = get_json(&app, &format!("{ANALYTICS}?technology=GIGABIT"), &jar, IP).await;
    assert_no_coverage_forbidden(&gigabit_body);
    assert_eq!(
        gigabit_body["by_country"]
            .as_array()
            .expect("countries")
            .iter()
            .map(|row| row["country_code"].as_str().expect("country"))
            .collect::<Vec<_>>(),
        vec!["AT"]
    );
    assert_eq!(
        gigabit_body["by_technology"]
            .as_array()
            .expect("tech")
            .len(),
        1
    );
    assert_eq!(
        gigabit_body["by_technology"][0]["source_key"],
        "RTR_BROADBAND_ATLAS"
    );
    assert_eq!(source_row(&gigabit_body, "RTR_BROADBAND_ATLAS")["units"], 2);
    assert_eq!(source_row(&gigabit_body, "RTR_BROADBAND_ATLAS")["stats"], 2);
    assert_eq!(source_row(&gigabit_body, "ARCEP_COVERAGE")["units"], 0);

    // Unknown but valid ISO2 country yields no rows while packs stay available.
    let empty = get_json(&app, &format!("{ANALYTICS}?country=ZZ"), &jar, IP).await;
    assert_no_coverage_forbidden(&empty);
    assert_eq!(empty["available"], true);
    assert_eq!(empty["gated"], false);
    assert_eq!(empty["packs"].as_array().expect("packs").len(), 4);
    assert_eq!(empty["by_country"], json!([]));
    assert_eq!(empty["by_technology"], json!([]));
    for key in SOURCE_KEYS {
        let row = source_row(&empty, key);
        assert_eq!(row["units"], 0, "{key}");
        assert_eq!(row["stats"], 0, "{key}");
        assert_eq!(row["latest_period"], Value::Null, "{key}");
        assert_eq!(row["data_available"], false, "{key}");
    }
}
