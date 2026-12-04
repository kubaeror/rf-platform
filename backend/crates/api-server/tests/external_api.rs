//! Phase B external data JSON endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test external_api -- --ignored`

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "198.51.100.10";
const IP_SITES: &str = "198.51.100.11";
const IP_OPERATORS: &str = "198.51.100.12";
const IP_EQUIPMENT: &str = "198.51.100.13";
const IP_STATION_LIMIT: &str = "198.51.100.14";
const IP_BROADBAND: &str = "198.51.100.15";
const IP_NUMBERING: &str = "198.51.100.16";
const IP_PAGINATION: &str = "198.51.100.17";

const LICENSE: &str = "CC0 1.0";
const ATTRIBUTION: &str = "Urząd Komunikacji Elektronicznej";
const FETCHED_AT: &str = "2026-11-01T12:00:00Z";

struct Fixtures {
    equipment_id: Uuid,
}

/// Seeds deterministic rows in all six Phase B external tables.
async fn seed_fixtures(pool: &PgPool) -> Fixtures {
    // Sites: two HOTSPOT rows in Warsaw/Kraków and one WIFI row without a
    // location. The third row proves category filtering and that a null
    // geography is never admitted by a bbox filter.
    sqlx::query(
        "INSERT INTO external_sites
             (source, external_id, category, name, operator, location, tags,
              license, attribution, confidence, fetched_at)
         VALUES
             ('UKE_HOTSPOTS', 'HOTSPOT-1', 'HOTSPOT', 'Warszawa Rynek',
              'Miasto Warszawa',
              ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
              '{\"city_name\":\"Warszawa\"}',
              'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_HOTSPOTS', 'HOTSPOT-2', 'HOTSPOT', 'Kraków Główny',
              'Miasto Kraków',
              ST_SetSRID(ST_MakePoint(19.9445, 50.0647), 4326)::geography,
              '{\"city_name\":\"Kraków\"}',
              'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_HOTSPOTS', 'WIFI-1', 'WIFI', 'Gdańsk Wrzeszcz',
              'Gdańskie Wodociągi', NULL, '{}',
              'CC0 1.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("external sites are inserted");

    // Operators: active/removed rows, a foreign NIP, and a nil NIP. The
    // foreign NIP must be returned verbatim, not coerced to digits.
    sqlx::query(
        "INSERT INTO external_operators
             (source, external_id, name, nip, legal_form, region, status,
              services, networks, website, entry_date, removal_date, license,
              attribution, confidence, fetched_at)
         VALUES
             ('UKE_TELECOM_OPERATORS', 'OP-1', 'Orange Polska S.A.',
              '5261040828', 'Spółka Akcyjna', 'mazowieckie', 'active',
              '[\"Usługa A\"]', '[\"Sieć A\"]', 'https://www.orange.pl',
              '2006-01-01', NULL, 'CC0 1.0',
              'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_TELECOM_OPERATORS', 'OP-2', 'Compatibility Ltd',
              'GB409741390', 'Limited company', 'zagranica', 'removed',
              NULL, NULL, 'https://www.compatibility.example',
              '2015-02-01', '2020-01-31', 'CC0 1.0',
              'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z'),
             ('UKE_TELECOM_OPERATORS', 'OP-3', 'Netia S.A.',
              NULL, 'Spółka Akcyjna', 'mazowieckie', 'active',
              '[]', '[]', NULL, '2010-05-01', NULL, 'CC0 1.0',
              'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("external operators are inserted");

    let equipment_id: Uuid = sqlx::query_scalar(
        "INSERT INTO external_equipment
             (source, external_id, entity_name, entity_address, legal_form,
              status, decision_text, application_no, entry_date,
              planned_use_start_date, station_count, license, attribution,
              confidence, fetched_at)
         VALUES
             ('UKE_UNLICENSED_EQUIPMENT', 'EQ-1', 'Orange Polska S.A.',
              'Warszawa, ul. Testowa 1', 'Spółka Akcyjna', 'Wpis',
              'Decyzja o wpisie', 'APP-1', '2020-01-01', '2020-06-01', 3,
              'CC BY 4.0', 'Urząd Komunikacji Elektronicznej', 'HIGH',
              '2026-11-01T12:00:00Z')
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("equipment is inserted");

    sqlx::query(
        "INSERT INTO external_equipment
             (source, external_id, entity_name, status, station_count, license,
              attribution, confidence, fetched_at)
         VALUES
             ('UKE_UNLICENSED_EQUIPMENT', 'EQ-2', 'T-Mobile Polska S.A.',
              'Wpis', 0, 'CC BY 4.0', 'Urząd Komunikacji Elektronicznej',
              'HIGH', '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("second equipment is inserted");

    sqlx::query(
        "INSERT INTO external_equipment_stations
             (equipment_id, source, external_id, station_id, station_name,
              city, street, house_no, system_type, cell_type, erp, latitude,
              longitude, location, equipment, frequency_specs, fetched_at)
         VALUES
             ($1, 'UKE_UNLICENSED_EQUIPMENT', 'ST-A', 'ST-A',
              'Warszawa Centrum', 'Warszawa', 'Marszałkowska', '1', 'GSM',
              'OMN', 100.5::float8::numeric, 52.2297, 21.0122,
              ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
              '[\"GSM-900\"]', '[{\"freq_hz\":900000000}]',
              '2026-11-01T12:00:00Z'),
             ($1, 'UKE_UNLICENSED_EQUIPMENT', 'ST-B', 'ST-B',
              'Kraków Centrum', 'Kraków', 'Rynek', '2', 'UMTS', 'SECTOR',
              50.25::float8::numeric, 50.0647, 19.9445,
              ST_SetSRID(ST_MakePoint(19.9445, 50.0647), 4326)::geography,
              '[\"UMTS-900\"]', '[]', '2026-11-01T12:00:00Z'),
             ($1, 'UKE_UNLICENSED_EQUIPMENT', 'ST-C', 'ST-C',
              'Poznań Centrum', 'Poznań', 'Stary Rynek', '3', 'LTE', 'OMN',
              NULL, NULL, NULL, NULL, '[]', '[]',
              '2026-11-01T12:00:00Z')",
    )
    .bind(equipment_id)
    .execute(pool)
    .await
    .expect("equipment stations are inserted");

    // Broadband archive: Warsaw and Kraków nodes plus a location-less node.
    sqlx::query(
        "INSERT INTO broadband_sites
             (source, external_id, operator_id, operator_name, name, node_type,
              voivodeship, county, municipality, city, street, house_no,
              postal_code, location, snapshot_date, license, attribution,
              confidence)
         VALUES
             ('UKE_SIIB_BROADBAND', 'BB-1', 'OP-1', 'Orange Polska S.A.',
              'Warszawa Węzeł', 'WĘZEŁ', 'mazowieckie', 'Warszawa',
              'Warszawa', 'Warszawa', 'Marszałkowska', '1', '00-001',
              ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
              '2020-12-31', 'CC0 1.0', 'Urząd Komunikacji Elektronicznej',
              'MEDIUM'),
             ('UKE_SIIB_BROADBAND', 'BB-2', 'OP-3', 'Netia S.A.',
              'Kraków Węzeł', 'WĘZEŁ', 'małopolskie', 'Kraków', 'Kraków',
              'Kraków', 'Rynek', '2', '30-001',
              ST_SetSRID(ST_MakePoint(19.9445, 50.0647), 4326)::geography,
              '2020-12-31', 'CC0 1.0', 'Urząd Komunikacji Elektronicznej',
              'MEDIUM'),
             ('UKE_SIIB_BROADBAND', 'BB-3', 'OP-3', 'Netia S.A.',
              'Gdańsk Węzeł', 'WĘZEŁ', 'pomorskie', 'Gdańsk', 'Gdańsk',
              'Gdańsk', NULL, NULL, NULL, NULL, '2020-12-31', 'CC0 1.0',
              'Urząd Komunikacji Elektronicznej', 'MEDIUM')",
    )
    .execute(pool)
    .await
    .expect("broadband sites are inserted");

    // Numbering: the raw forms are deliberately not canonicalised. `12(5,7)`
    // and the leading-zero `01` must round-trip exactly.
    sqlx::query(
        "INSERT INTO numbering_plans
             (source, external_id, category, number_raw, number_prefix,
              number_pattern, number_kind, provider_id, provider_name, zone_ab,
              zone_name, zone_symbol, numbering_area, number_type, service_code,
              service_description, service_entity, network, location,
              date_added, date_deleted, modified_at, license, attribution,
              confidence, raw, fetched_at)
         VALUES
             ('UKE_NUMBERING', 'NP-1', 'PSTN', '12(5,7)', '12', '12xxxxx',
              'GEO', 'P-1', 'Orange Polska S.A.', '2', 'krakowskie', 'K',
              'Kraków', 'GEOGRAFICZNY', 'S1', 'Telefonia stacjonarna',
              'Orange Polska S.A.', 'PSTN', 'Kraków', '2006-01-01', NULL,
              '2026-01-01', 'CC0 1.0', 'Urząd Komunikacji Elektronicznej',
              'HIGH', '{}', '2026-11-01T12:00:00Z'),
             ('UKE_NUMBERING', 'NP-2', 'MNC', '01', '0', NULL, NULL, 'P-2',
              'T-Mobile Polska S.A.', '1', 'warszawskie', 'W', 'Warszawa',
              'RUCHOMY', NULL, 'Telefonia ruchoma', 'T-Mobile', 'PLMN',
              'Warszawa', '2010-01-01', NULL, '2026-01-02', 'CC0 1.0',
              'Urząd Komunikacji Elektronicznej', 'HIGH', '{}',
              '2026-11-01T12:00:00Z'),
             ('UKE_NUMBERING', 'NP-3', 'PLMN', '601', '6', NULL, NULL, 'P-1',
              'Orange Polska S.A.', '2', 'krakowskie', 'K', 'Kraków',
              'RUCHOMY', NULL, 'Telefonia ruchoma', 'Orange Polska S.A.',
              'PLMN', 'Kraków', '2011-01-01', NULL, '2026-01-03', 'CC0 1.0',
              'Urząd Komunikacji Elektronicznej', 'HIGH', '{}',
              '2026-11-01T12:00:00Z')",
    )
    .execute(pool)
    .await
    .expect("numbering plans are inserted");

    Fixtures { equipment_id }
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items array")
}

fn id_of(item: &Value) -> i64 {
    item["id"].as_i64().expect("item id")
}

async fn admin(pool: &PgPool, ip: &str, username: &str) -> (CookieJar, Router) {
    let state = state(pool.clone());
    let app = app(state.clone());
    let (jar, _) = login_as_admin(pool, &state, &app, ip, username, "test-password").await;
    (jar, app)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_endpoints_require_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state);
    let jar = CookieJar::default();
    let missing = Uuid::new_v4();

    for uri in [
        "/api/v1/external-sites".to_string(),
        "/api/v1/external-operators".to_string(),
        "/api/v1/equipment".to_string(),
        format!("/api/v1/equipment/{missing}"),
        "/api/v1/broadband-sites".to_string(),
        "/api/v1/numbering-plans".to_string(),
    ] {
        let response = get(&app, &uri, &jar, IP_UNAUTH).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{uri} must require authentication"
        );
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_sites_filters_provenance_and_location(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_SITES, "ext_sites_admin").await;

    // Category filter and provenance.
    let response = get(
        &app,
        "/api/v1/external-sites?category=HOTSPOT",
        &jar,
        IP_SITES,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(items(&body).len(), 2);
    for item in items(&body) {
        assert_eq!(item["category"], "HOTSPOT");
        assert_eq!(item["source"], "UKE_HOTSPOTS");
        assert_eq!(item["license"], LICENSE);
        assert_eq!(item["attribution"], ATTRIBUTION);
        assert_eq!(item["confidence"], "HIGH");
        assert_eq!(item["fetched_at"], FETCHED_AT);
        assert!(item["tags"].is_object());
    }

    let warsaw = items(&body)
        .iter()
        .find(|item| item["external_id"] == "HOTSPOT-1")
        .expect("Warsaw hotspot");
    assert!((warsaw["lat"].as_f64().unwrap() - 52.2297).abs() < 1e-6);
    assert!((warsaw["lon"].as_f64().unwrap() - 21.0122).abs() < 1e-6);
    assert_eq!(warsaw["tags"]["city_name"], "Warszawa");

    // Source filter includes the location-less WIFI site.
    let response = get(
        &app,
        "/api/v1/external-sites?source=UKE_HOTSPOTS",
        &jar,
        IP_SITES,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    let wifi = items(&body)
        .iter()
        .find(|item| item["external_id"] == "WIFI-1")
        .expect("WIFI site");
    assert!(wifi["lat"].is_null());
    assert!(wifi["lon"].is_null());

    // bbox keeps only the Warsaw row and excludes null locations.
    let response = get(
        &app,
        "/api/v1/external-sites?bbox=20.9,52.1,21.1,52.3",
        &jar,
        IP_SITES,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(items(&body)[0]["external_id"], "HOTSPOT-1");

    // q matches both name and operator.
    let response = get(&app, "/api/v1/external-sites?q=Miasto", &jar, IP_SITES).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    let response = get(&app, "/api/v1/external-sites?q=Krak", &jar, IP_SITES).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(items(&body)[0]["external_id"], "HOTSPOT-2");

    // Invalid bboxes are 400.
    for bbox in ["20.9,52.1,21.1", "21.1,52.1,20.9,52.3", "x,52,21,53"] {
        let response = get(
            &app,
            &format!("/api/v1/external-sites?bbox={bbox}"),
            &jar,
            IP_SITES,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "bbox {bbox}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_operators_q_status_and_nip(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_OPERATORS, "ext_operators_admin").await;

    let response = get(
        &app,
        "/api/v1/external-operators?q=Orange",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    let orange = &items(&body)[0];
    assert_eq!(orange["name"], "Orange Polska S.A.");
    assert_eq!(orange["nip"], "5261040828");
    assert_eq!(orange["legal_form"], "Spółka Akcyjna");
    assert_eq!(orange["region"], "mazowieckie");
    assert_eq!(orange["status"], "active");
    assert_eq!(orange["services"], json!(["Usługa A"]));
    assert_eq!(orange["networks"], json!(["Sieć A"]));
    assert_eq!(orange["website"], "https://www.orange.pl");
    assert_eq!(orange["entry_date"], "2006-01-01");
    assert!(orange["removal_date"].is_null());
    assert_eq!(orange["license"], LICENSE);
    assert_eq!(orange["attribution"], ATTRIBUTION);
    assert_eq!(orange["confidence"], "HIGH");
    assert_eq!(orange["fetched_at"], FETCHED_AT);

    // q searches NIP too, and a foreign NIP is preserved verbatim.
    let response = get(
        &app,
        "/api/v1/external-operators?q=GB409741390",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(items(&body)[0]["nip"], "GB409741390");
    assert_eq!(items(&body)[0]["status"], "removed");
    assert_eq!(items(&body)[0]["removal_date"], "2020-01-31");

    // The dedicated nip filter is exact.
    let response = get(
        &app,
        "/api/v1/external-operators?nip=GB409741390",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 1);

    let response = get(
        &app,
        "/api/v1/external-operators?status=active",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    let response = get(
        &app,
        "/api/v1/external-operators?status=removed",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 1);

    let response = get(
        &app,
        "/api/v1/external-operators?status=deleted",
        &jar,
        IP_OPERATORS,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn equipment_list_count_filters_and_detail(pool: PgPool) {
    let fixtures = seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_EQUIPMENT, "ext_equipment_admin").await;

    let response = get(&app, "/api/v1/equipment", &jar, IP_EQUIPMENT).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    let orange = items(&body)
        .iter()
        .find(|item| item["external_id"] == "EQ-1")
        .expect("EQ-1");
    assert_eq!(orange["entity_name"], "Orange Polska S.A.");
    assert_eq!(orange["entity_address"], "Warszawa, ul. Testowa 1");
    assert_eq!(orange["legal_form"], "Spółka Akcyjna");
    assert_eq!(orange["status"], "Wpis");
    assert_eq!(orange["decision_text"], "Decyzja o wpisie");
    assert_eq!(orange["application_no"], "APP-1");
    assert_eq!(orange["entry_date"], "2020-01-01");
    assert_eq!(orange["planned_use_start_date"], "2020-06-01");
    assert_eq!(orange["station_count"], 3);
    assert_eq!(orange["license"], "CC BY 4.0");
    assert_eq!(orange["attribution"], ATTRIBUTION);
    assert_eq!(orange["confidence"], "HIGH");
    assert_eq!(orange["fetched_at"], FETCHED_AT);

    // Equipment status is free text, not an allowlist.
    let response = get(&app, "/api/v1/equipment?status=Wpis", &jar, IP_EQUIPMENT).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    let response = get(
        &app,
        "/api/v1/equipment?status=Nieznany",
        &jar,
        IP_EQUIPMENT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 0);

    let response = get(&app, "/api/v1/equipment?q=Orange", &jar, IP_EQUIPMENT).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 1);

    // Detail includes the stations ordered by id.
    let response = get(
        &app,
        &format!("/api/v1/equipment/{}", fixtures.equipment_id),
        &jar,
        IP_EQUIPMENT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["equipment"]["id"], fixtures.equipment_id.to_string());
    assert_eq!(body["equipment"]["station_count"], 3);
    let stations = body["stations"].as_array().expect("stations array");
    assert_eq!(stations.len(), 3);
    let station_ids: Vec<i64> = stations.iter().map(id_of).collect();
    let mut sorted = station_ids.clone();
    sorted.sort_unstable();
    assert_eq!(station_ids, sorted, "stations are ordered by id");

    let first = &stations[0];
    assert_eq!(first["station_id"], "ST-A");
    assert_eq!(first["station_name"], "Warszawa Centrum");
    assert_eq!(first["city"], "Warszawa");
    assert_eq!(first["street"], "Marszałkowska");
    assert_eq!(first["house_no"], "1");
    assert_eq!(first["system_type"], "GSM");
    assert_eq!(first["cell_type"], "OMN");
    assert!((first["erp"].as_f64().unwrap() - 100.5).abs() < 1e-9);
    assert!((first["latitude"].as_f64().unwrap() - 52.2297).abs() < 1e-9);
    assert!((first["longitude"].as_f64().unwrap() - 21.0122).abs() < 1e-9);
    assert_eq!(first["frequency_specs"], json!([{"freq_hz": 900000000}]));
    assert_eq!(first["equipment"], json!(["GSM-900"]));

    let missing = Uuid::new_v4();
    let response = get(
        &app,
        &format!("/api/v1/equipment/{missing}"),
        &jar,
        IP_EQUIPMENT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(body_json(response).await["error"]["code"], "not_found");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn equipment_detail_station_list_is_capped_at_500(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_STATION_LIMIT, "ext_station_limit_admin").await;

    let bulky: Uuid = sqlx::query_scalar(
        "INSERT INTO external_equipment
             (source, external_id, entity_name, station_count, confidence)
         VALUES ('UKE_UNLICENSED_EQUIPMENT', 'EQ-BULK', 'Bulk Operator', 501,
                 'HIGH')
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("bulk equipment is inserted");

    sqlx::query(
        "INSERT INTO external_equipment_stations
             (equipment_id, source, external_id, station_name)
         SELECT $1, 'UKE_UNLICENSED_EQUIPMENT', 'BULK-' || g, 'Bulk ' || g
         FROM generate_series(1, 501) AS g",
    )
    .bind(bulky)
    .execute(&pool)
    .await
    .expect("bulk stations are inserted");

    let response = get(
        &app,
        &format!("/api/v1/equipment/{bulky}"),
        &jar,
        IP_STATION_LIMIT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["equipment"]["station_count"], 501);
    let stations = body["stations"].as_array().expect("stations array");
    assert_eq!(stations.len(), 500, "station detail is capped at 500");
    let station_ids: Vec<i64> = stations.iter().map(id_of).collect();
    let mut sorted = station_ids.clone();
    sorted.sort_unstable();
    assert_eq!(station_ids, sorted, "capped stations are ordered by id");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn broadband_bbox_search_and_archival_snapshot(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_BROADBAND, "ext_broadband_admin").await;

    let response = get(
        &app,
        "/api/v1/broadband-sites?bbox=20.9,52.1,21.1,52.3",
        &jar,
        IP_BROADBAND,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    let warsaw = &items(&body)[0];
    assert_eq!(warsaw["external_id"], "BB-1");
    assert_eq!(warsaw["name"], "Warszawa Węzeł");
    assert_eq!(warsaw["operator_id"], "OP-1");
    assert_eq!(warsaw["operator_name"], "Orange Polska S.A.");
    assert_eq!(warsaw["node_type"], "WĘZEŁ");
    assert_eq!(warsaw["voivodeship"], "mazowieckie");
    assert_eq!(warsaw["county"], "Warszawa");
    assert_eq!(warsaw["municipality"], "Warszawa");
    assert_eq!(warsaw["city"], "Warszawa");
    assert_eq!(warsaw["street"], "Marszałkowska");
    assert_eq!(warsaw["house_no"], "1");
    assert_eq!(warsaw["postal_code"], "00-001");
    assert_eq!(warsaw["snapshot_date"], "2020-12-31");
    assert_eq!(warsaw["license"], LICENSE);
    assert_eq!(warsaw["attribution"], ATTRIBUTION);
    assert_eq!(warsaw["confidence"], "MEDIUM");
    assert!((warsaw["lat"].as_f64().unwrap() - 52.2297).abs() < 1e-6);
    assert!((warsaw["lon"].as_f64().unwrap() - 21.0122).abs() < 1e-6);

    let response = get(&app, "/api/v1/broadband-sites?q=Netia", &jar, IP_BROADBAND).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    let response = get(&app, "/api/v1/broadband-sites?q=Krak", &jar, IP_BROADBAND).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(items(&body)[0]["external_id"], "BB-2");

    let response = get(
        &app,
        "/api/v1/broadband-sites?source=UKE_SIIB_BROADBAND",
        &jar,
        IP_BROADBAND,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    let no_location = items(&body)
        .iter()
        .find(|item| item["external_id"] == "BB-3")
        .expect("BB-3");
    assert!(no_location["lat"].is_null());
    assert!(no_location["lon"].is_null());

    let response = get(
        &app,
        "/api/v1/broadband-sites?bbox=21.0,52.0,20.0,53.0",
        &jar,
        IP_BROADBAND,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn numbering_category_allowlist_raw_values_and_filters(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_NUMBERING, "ext_numbering_admin").await;

    let response = get(
        &app,
        "/api/v1/numbering-plans?category=PSTN",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    let plan = &items(&body)[0];
    assert_eq!(plan["category"], "PSTN");
    assert_eq!(plan["number_raw"], "12(5,7)");
    assert_eq!(plan["number_prefix"], "12");
    assert_eq!(plan["number_pattern"], "12xxxxx");
    assert_eq!(plan["number_kind"], "GEO");
    assert_eq!(plan["provider_id"], "P-1");
    assert_eq!(plan["provider_name"], "Orange Polska S.A.");
    assert_eq!(plan["zone_ab"], "2");
    assert_eq!(plan["zone_name"], "krakowskie");
    assert_eq!(plan["zone_symbol"], "K");
    assert_eq!(plan["numbering_area"], "Kraków");
    assert_eq!(plan["number_type"], "GEOGRAFICZNY");
    assert_eq!(plan["service_code"], "S1");
    assert_eq!(plan["service_description"], "Telefonia stacjonarna");
    assert_eq!(plan["service_entity"], "Orange Polska S.A.");
    assert_eq!(plan["network"], "PSTN");
    assert_eq!(plan["location"], "Kraków");
    assert_eq!(plan["date_added"], "2006-01-01");
    assert!(plan["date_deleted"].is_null());
    assert_eq!(plan["modified_at"], "2026-01-01");
    assert_eq!(plan["license"], LICENSE);
    assert_eq!(plan["attribution"], ATTRIBUTION);
    assert_eq!(plan["confidence"], "HIGH");

    // A leading-zero raw value survives as text.
    let response = get(
        &app,
        "/api/v1/numbering-plans?category=MNC",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(items(&body)[0]["number_raw"], "01");

    // The category value must be one of the 14 database values.
    let response = get(
        &app,
        "/api/v1/numbering-plans?category=BOGUS",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // q matches number_raw and provider_name.
    let response = get(
        &app,
        "/api/v1/numbering-plans?q=12(5,7)",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 1);
    assert_eq!(items(&body)[0]["number_raw"], "12(5,7)");

    let response = get(&app, "/api/v1/numbering-plans?q=Orange", &jar, IP_NUMBERING).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    // provider matches provider_id or provider_name.
    let response = get(
        &app,
        "/api/v1/numbering-plans?provider=P-1",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    let response = get(
        &app,
        "/api/v1/numbering-plans?provider=Orange",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    // zone matches zone_ab or zone_name.
    let response = get(&app, "/api/v1/numbering-plans?zone=2", &jar, IP_NUMBERING).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    let response = get(
        &app,
        "/api/v1/numbering-plans?zone=krakowskie",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 2);

    let response = get(
        &app,
        "/api/v1/numbering-plans?category=PSTN&provider=P-1",
        &jar,
        IP_NUMBERING,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["total"], 1);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn external_pagination_is_stable_and_capped(pool: PgPool) {
    seed_fixtures(&pool).await;
    let (jar, app) = admin(&pool, IP_PAGINATION, "ext_pagination_admin").await;

    // 205 extra PSTN rows plus the one fixture row makes 206 filtered rows.
    sqlx::query(
        "INSERT INTO numbering_plans
             (source, external_id, category, number_raw, raw)
         SELECT 'UKE_NUMBERING', 'GEN-' || g, 'PSTN', g::text, '{}'
         FROM generate_series(1, 205) AS g",
    )
    .execute(&pool)
    .await
    .expect("generated numbering plans are inserted");

    let response = get(
        &app,
        "/api/v1/numbering-plans?category=PSTN&limit=500&offset=0",
        &jar,
        IP_PAGINATION,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let first_page = body_json(response).await;
    assert_eq!(first_page["limit"], 200, "limit is capped at 200");
    assert_eq!(first_page["offset"], 0);
    assert_eq!(first_page["total"], 206);
    let first_ids: Vec<i64> = items(&first_page).iter().map(id_of).collect();
    assert_eq!(first_ids.len(), 200);
    let mut sorted = first_ids.clone();
    sorted.sort_unstable();
    assert_eq!(first_ids, sorted, "first page is ordered by id");

    let response = get(
        &app,
        "/api/v1/numbering-plans?category=PSTN&limit=200&offset=200",
        &jar,
        IP_PAGINATION,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let second_page = body_json(response).await;
    assert_eq!(second_page["limit"], 200);
    assert_eq!(second_page["offset"], 200);
    assert_eq!(second_page["total"], 206);
    let second_ids: Vec<i64> = items(&second_page).iter().map(id_of).collect();
    assert_eq!(second_ids.len(), 6);
    let mut sorted = second_ids.clone();
    sorted.sort_unstable();
    assert_eq!(second_ids, sorted, "second page is ordered by id");
    assert!(
        second_ids[0] > *first_ids.last().unwrap(),
        "pages do not overlap or repeat rows"
    );
}
