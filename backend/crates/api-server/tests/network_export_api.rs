//! Admin network export API tests: CSV/GeoJSON headers, metadata, safe
//! allowlisted fields, RFC4180 quoting, source/country filters, source gates,
//! curation application, row cap, and admin authorization.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_export_api -- --ignored`

mod common;

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_curation::{assert_no_forbidden_keys, get, insert_rule, logged_in, seed};
use common::{CookieJar, body_json, body_text};

const ADMIN_IP: &str = "198.51.100.251";
const USER_IP: &str = "198.51.100.252";
const ANON_IP: &str = "198.51.100.253";

fn header_str<'a>(response: &'a Response, name: &str) -> Option<&'a str> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
}

async fn export(app: &axum::Router, jar: &CookieJar, ip: &str, query: &str) -> Response {
    get(app, &format!("/api/admin/network/export?{query}"), jar, ip).await
}

fn decode_csv(body: &str) -> Vec<Vec<String>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(body.as_bytes());
    reader
        .records()
        .map(|record| {
            record
                .expect("valid CSV")
                .iter()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_requires_admin_and_validates_filters(pool: PgPool) {
    let _fixture = seed(&pool).await;
    let (_state, app, admin_jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-export-admin",
        "admin password 123",
    )
    .await;
    let anonymous = CookieJar::default();
    let response = export(&app, &anonymous, ANON_IP, "dataset=routes&format=csv").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let (_other_state, _other_app, user_jar, _) = common::network_curation::logged_in_user(
        &pool,
        USER_IP,
        "network-export-user",
        "normal user password",
    )
    .await;
    let response = export(&app, &user_jar, USER_IP, "dataset=routes&format=csv").await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    for query in [
        "",
        "format=csv",
        "dataset=routes",
        "dataset=bogus&format=csv",
        "dataset=routes&format=xml",
        "dataset=landings&format=csv&country=POL",
        "dataset=landings&format=csv&country=1A",
        "dataset=landings&format=csv&source=bad%20source!",
    ] {
        let response = export(&app, &admin_jar, ADMIN_IP, query).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
    // A valid empty source filter should succeed with an empty export.
    let response = export(
        &app,
        &admin_jar,
        ADMIN_IP,
        "dataset=routes&format=csv&source=NO_SUCH_SOURCE",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_csv_headers_rfc4180_quoting_and_safe_fields(pool: PgPool) {
    let _fixture = seed(&pool).await;
    let (_state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-export-csv", "admin password 123").await;

    let response = export(
        &app,
        &jar,
        ADMIN_IP,
        "dataset=routes&format=csv&source=OSM&country=PL",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_str(&response, "content-type"),
        Some("text/csv; charset=utf-8")
    );
    let disposition = header_str(&response, "content-disposition").expect("disposition");
    assert!(
        disposition.starts_with("attachment; filename=\"rf-network-routes-"),
        "{disposition}"
    );
    assert!(disposition.ends_with(".csv\""), "{disposition}");

    let license = header_str(&response, "x-rf-network-license").expect("license header");
    let attribution =
        header_str(&response, "x-rf-network-attribution").expect("attribution header");
    let sources = header_str(&response, "x-rf-network-sources").expect("sources header");
    let terms = header_str(&response, "x-rf-network-terms-url").expect("terms header");
    assert!(!license.is_empty());
    assert!(!attribution.is_empty());
    assert_eq!(sources, "OSM");
    assert!(terms.contains("http"), "{terms}");
    assert!(license.is_ascii() && attribution.is_ascii() && terms.is_ascii());
    assert_eq!(
        header_str(&response, "cache-control"),
        Some("no-store"),
        "export inherits global no-store"
    );

    let body = body_text(response).await;
    let rows = decode_csv(&body);
    assert!(rows.len() >= 3, "{body}");
    let headers = &rows[0];
    for expected in ["id", "name", "route_type", "status", "owners", "source_key"] {
        assert!(
            headers.iter().any(|column| column == expected),
            "missing {expected}: {headers:?}"
        );
    }
    // Route `North Fiber, "A"` must round-trip through RFC4180 quoting.
    let name_index = headers
        .iter()
        .position(|column| column == "name")
        .expect("name column");
    let names: Vec<&str> = rows[1..]
        .iter()
        .map(|row| row[name_index].as_str())
        .collect();
    assert!(names.contains(&"North Fiber, \"A\""), "{names:?}");
    assert!(
        body.contains("\"North Fiber, \"\"A\"\"\""),
        "quoted CSV field: {body}"
    );

    let serialized = body.to_lowercase();
    for forbidden in [
        "\"raw\"",
        "\"email\"",
        "\"phone\"",
        "\"contact",
        "\"address\"",
        "\"postcode\"",
        "\"postal_code\"",
        "\"ipaddr4\"",
        "\"ipaddr6\"",
        "consent_reference",
        "privacy_review",
        "example.test",
        "contact@",
        "uuid",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "forbidden {forbidden} in CSV: {body}"
        );
    }

    // Every other dataset renders CSV with safe headers and data.
    for (dataset, expected_column) in [
        ("landings", "location_precision"),
        ("facilities", "facility_type"),
        ("ixps", "net_count"),
        ("operators", "operator_type"),
        ("coverage", "gigabit_pct"),
    ] {
        let response = export(
            &app,
            &jar,
            ADMIN_IP,
            &format!("dataset={dataset}&format=csv"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{dataset}");
        let disposition = header_str(&response, "content-disposition").expect("disposition");
        assert!(
            disposition.starts_with(&format!("attachment; filename=\"rf-network-{dataset}-")),
            "{disposition}"
        );
        assert!(disposition.ends_with(".csv\""), "{disposition}");
        assert!(header_str(&response, "x-rf-network-license").is_some());
        assert!(header_str(&response, "x-rf-network-attribution").is_some());
        assert!(header_str(&response, "x-rf-network-sources").is_some());
        assert!(header_str(&response, "x-rf-network-terms-url").is_some());
        let body = body_text(response).await;
        let rows = decode_csv(&body);
        assert!(
            rows[0].iter().any(|column| column == expected_column),
            "{dataset}: {body}"
        );
        let lower = body.to_lowercase();
        for forbidden in [
            "\"raw\"",
            "\"email\"",
            "\"phone\"",
            "\"address\"",
            "\"postcode\"",
            "consent_reference",
        ] {
            assert!(
                !lower.contains(forbidden),
                "{dataset} leaked {forbidden}: {body}"
            );
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_geojson_metadata_geometry_and_null_geometry_datasets(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (_state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-export-geo", "admin password 123").await;

    for (dataset, has_geometry) in [
        ("routes", false),
        ("operators", false),
        ("landings", true),
        ("facilities", true),
        ("ixps", true),
        ("coverage", true),
    ] {
        let response = export(
            &app,
            &jar,
            ADMIN_IP,
            &format!("dataset={dataset}&format=geojson"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{dataset}");
        assert_eq!(
            header_str(&response, "content-type"),
            Some("application/geo+json")
        );
        let disposition = header_str(&response, "content-disposition").expect("disposition");
        assert!(
            disposition.starts_with(&format!("attachment; filename=\"rf-network-{dataset}-")),
            "{disposition}"
        );
        assert!(disposition.ends_with(".geojson\""), "{disposition}");
        let body = body_json(response).await;
        assert_no_forbidden_keys(&body);
        assert_eq!(body["type"], "FeatureCollection");
        let metadata = &body["metadata"];
        assert!(metadata["generated_at"].is_string());
        assert_eq!(metadata["dataset"], dataset);
        assert!(metadata["source_keys"].is_array());
        assert!(metadata["notices"].is_array());
        assert!(metadata["counts"].is_object());
        assert!(metadata["license"].is_string() || metadata["license"].is_null());
        assert!(metadata["attribution"].is_string() || metadata["attribution"].is_null());
        assert!(metadata["terms_url"].is_string() || metadata["terms_url"].is_null());

        let features = body["features"].as_array().expect("features array");
        assert!(!features.is_empty(), "{dataset} must export fixture rows");
        assert_eq!(
            metadata["counts"]["rows"].as_u64().expect("count rows"),
            features.len() as u64,
            "{dataset}"
        );
        for feature in features {
            assert_eq!(feature["type"], "Feature");
            assert!(feature["properties"].is_object());
            if has_geometry {
                if feature["properties"]["id"] == fixture.facility_target
                    || feature["properties"]["unit_id"] == fixture.coverage_unit
                    || feature["properties"]["id"] == fixture.landing_a
                    || feature["properties"]["id"] == fixture.ixp_a
                {
                    assert!(feature["geometry"].is_object(), "{dataset}: {feature}");
                }
            } else {
                assert_eq!(
                    feature["geometry"],
                    Value::Null,
                    "{dataset} geometry must be null"
                );
            }
        }
        let serialized = body.to_string().to_lowercase();
        for forbidden in [
            "\"raw\"",
            "\"email\"",
            "\"phone\"",
            "\"address\"",
            "\"postcode\"",
            "contact_email",
            "consent_reference",
            "privacy_review",
            "contact@",
        ] {
            assert!(
                !serialized.contains(forbidden),
                "{dataset} leaked {forbidden}"
            );
        }
    }

    // Coverage GeoJSON carries the pivoted coverage values and polygon geometry.
    let response = export(&app, &jar, ADMIN_IP, "dataset=coverage&format=geojson").await;
    let coverage = body_json(response).await;
    let unit = coverage["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|feature| feature["properties"]["unit_id"] == fixture.coverage_unit)
        .expect("coverage unit feature");
    assert_eq!(unit["properties"]["gigabit_pct"], 75.5);
    assert_eq!(unit["properties"]["ftth_pct"], 70.0);
    assert_eq!(unit["geometry"]["type"], "MultiPolygon");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_applies_source_gates_filters_and_curation(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-export-gate", "admin password 123").await;

    // Country filter.
    let response = export(
        &app,
        &jar,
        ADMIN_IP,
        "dataset=facilities&format=geojson&country=PL",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert!(
        body["features"]
            .as_array()
            .expect("features")
            .iter()
            .all(|feature| { feature["properties"]["country_code"] == "PL" })
    );

    // Source filter.
    let response = export(
        &app,
        &jar,
        ADMIN_IP,
        "dataset=ixps&format=geojson&source=PEERINGDB",
    )
    .await;
    let body = body_json(response).await;
    assert_eq!(body["metadata"]["source_keys"], json!(["PEERINGDB"]));

    // Disabling the source empties all its export rows; metadata counts are 0.
    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'OSM'")
        .execute(&state.db)
        .await
        .expect("disable OSM");
    let response = export(
        &app,
        &jar,
        ADMIN_IP,
        "dataset=facilities&format=geojson&source=OSM",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert!(body["features"].as_array().expect("features").is_empty());
    assert_eq!(body["metadata"]["counts"]["rows"], 0);
    assert_eq!(body["metadata"]["source_keys"], json!([]));
    let response = export(
        &app,
        &jar,
        ADMIN_IP,
        "dataset=landings&format=csv&source=OSM",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    assert_eq!(
        decode_csv(&body).len(),
        1,
        "empty CSV has only header: {body}"
    );
    sqlx::query("UPDATE source_catalog SET enabled = true WHERE key = 'OSM'")
        .execute(&state.db)
        .await
        .expect("re-enable OSM");

    // Curation: SUPPRESS, MERGE source exclusion, and APPROXIMATE hidden location.
    let suppress_id = insert_rule(
        &state.db,
        "SUPPRESS",
        "FACILITY",
        Some(fixture.facility_a),
        None,
        None,
        "export suppress",
    )
    .await;
    let merge_id = insert_rule(
        &state.db,
        "MERGE",
        "ROUTE",
        Some(fixture.route_a),
        Some(fixture.route_target),
        None,
        "export merge",
    )
    .await;
    let approx_id = insert_rule(
        &state.db,
        "APPROXIMATE",
        "FACILITY",
        Some(fixture.facility_target),
        None,
        None,
        "export approx",
    )
    .await;
    let approx_landing_id = insert_rule(
        &state.db,
        "APPROXIMATE",
        "LANDING",
        Some(fixture.landing_a),
        None,
        None,
        "export landing approx",
    )
    .await;

    let response = export(&app, &jar, ADMIN_IP, "dataset=facilities&format=geojson").await;
    let facilities = body_json(response).await;
    let features = facilities["features"].as_array().expect("features");
    assert!(
        !features
            .iter()
            .any(|feature| feature["properties"]["id"] == fixture.facility_a)
    );
    let approx = features
        .iter()
        .find(|feature| feature["properties"]["id"] == fixture.facility_target)
        .expect("approx facility present");
    assert_eq!(approx["properties"]["lat"], Value::Null);
    assert_eq!(approx["properties"]["lon"], Value::Null);
    assert_eq!(approx["properties"]["location_precision"], "CITY");
    assert_eq!(approx["geometry"], Value::Null);
    assert!(!facilities["properties"].is_object());

    let response = export(&app, &jar, ADMIN_IP, "dataset=facilities&format=csv").await;
    let csv_text = body_text(response).await;
    let rows = decode_csv(&csv_text);
    let headers = &rows[0];
    let id_idx = headers.iter().position(|h| h == "id").expect("id");
    let lat_idx = headers.iter().position(|h| h == "lat").expect("lat");
    let precision_idx = headers
        .iter()
        .position(|h| h == "location_precision")
        .expect("precision");
    let approx_row = rows[1..]
        .iter()
        .find(|row| row[id_idx] == fixture.facility_target.to_string())
        .expect("approx row");
    assert_eq!(approx_row[lat_idx], "");
    assert_eq!(approx_row[precision_idx], "CITY");

    let response = export(&app, &jar, ADMIN_IP, "dataset=routes&format=geojson").await;
    let routes = body_json(response).await;
    let route_ids: Vec<i64> = routes["features"]
        .as_array()
        .expect("features")
        .iter()
        .map(|feature| feature["properties"]["id"].as_i64().expect("route id"))
        .collect();
    assert!(!route_ids.contains(&fixture.route_a));
    assert!(route_ids.contains(&fixture.route_target));

    let response = export(&app, &jar, ADMIN_IP, "dataset=landings&format=geojson").await;
    let landings = body_json(response).await;
    let landing = landings["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|feature| feature["properties"]["id"] == fixture.landing_a)
        .expect("approx landing");
    assert_eq!(landing["geometry"], Value::Null);
    assert_eq!(landing["properties"]["location_precision"], "CITY");

    // Raw reason/actor never appear in exports.
    let raw = serde_json::to_string(&facilities).expect("serialize");
    assert!(!raw.contains("export suppress"));
    assert!(!raw.contains("actor_user_id"));

    for id in [suppress_id, merge_id, approx_id, approx_landing_id] {
        sqlx::query("UPDATE network_curation_rules SET active = false WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await
            .expect("deactivate rule");
    }
    let response = export(&app, &jar, ADMIN_IP, "dataset=facilities&format=geojson").await;
    let restored = body_json(response).await;
    let restored_feature = restored["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|feature| feature["properties"]["id"] == fixture.facility_a)
        .expect("suppressed facility restored");
    assert!(restored_feature["properties"]["lat"].as_f64().is_some());
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_rejects_more_than_100000_rows(pool: PgPool) {
    let fixture_pool = pool.clone();
    let _fixture = seed(&pool).await;
    let (_state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-export-cap", "admin password 123").await;
    sqlx::query(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             confidence, active
         )
         SELECT 'OSM', 'cap-export-' || g, 'Cap Export ' || g, 'cap export ' || g,
                'TERRESTRIAL_FIBER', 'ACTIVE', 'LOW', true
         FROM generate_series(1, 100000) AS g",
    )
    .execute(&fixture_pool)
    .await
    .expect("insert export cap rows");
    let response = export(&app, &jar, ADMIN_IP, "dataset=routes&format=csv").await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "export_too_large");
    assert_eq!(body["error"]["message"], "export exceeds 100000 rows");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_csv_neutralizes_formula_prefixes_without_prefixed_numeric_columns(pool: PgPool) {
    let _fixture = seed(&pool).await;
    let (state, app, jar) = logged_in(
        &pool,
        ADMIN_IP,
        "network-export-formula",
        "admin password 123",
    )
    .await;

    sqlx::query(
        "INSERT INTO network_routes (
             source_key, external_id, name, normalized_name, route_type, status,
             cross_border, owners, length_km, capacity_gbps, fiber_pairs,
             rfs_year, confidence, active
         ) VALUES (
             'OSM', 'test:formula:route', '=cmd|calc', 'formula route',
             'TERRESTRIAL_FIBER', 'ACTIVE', false,
             ARRAY['+SUM(A1)', '-2+3'], 10.5, 100.0, 4,
             2020, 'HIGH', true
         )",
    )
    .execute(&state.db)
    .await
    .expect("insert formula route");

    sqlx::query(
        "INSERT INTO network_facilities (
             source_key, external_id, name, city_id, city_name, country_code,
             facility_type, location, location_precision, status, active
         ) VALUES (
             'OSM', 'test:formula:fac', '=FORMULA', NULL, '@City', 'PL',
             'DATACENTER',
             ST_SetSRID(ST_MakePoint(-5.0, 48.0), 4326)::geography,
             'EXACT_PUBLIC', 'ACTIVE', true
         )",
    )
    .execute(&state.db)
    .await
    .expect("insert formula facility");

    sqlx::query("UPDATE source_catalog SET attribution = '=ATTRIB' WHERE key = 'OSM'")
        .execute(&state.db)
        .await
        .expect("set formula attribution");

    let response = export(&app, &jar, ADMIN_IP, "dataset=routes&format=csv&source=OSM").await;
    assert_eq!(response.status(), StatusCode::OK);
    let attribution = header_str(&response, "x-rf-network-attribution").expect("attribution");
    assert!(
        !attribution.starts_with(['=', '+', '-', '@']),
        "{attribution}"
    );
    assert!(attribution.contains("=ATTRIB"), "{attribution}");
    let body = body_text(response).await;
    let rows = decode_csv(&body);
    let headers = &rows[0];
    let name_idx = headers.iter().position(|h| h == "name").expect("name");
    let owners_idx = headers.iter().position(|h| h == "owners").expect("owners");
    let formula_row = rows[1..]
        .iter()
        .find(|row| row[name_idx].contains("cmd|calc"))
        .expect("formula route row");
    assert_eq!(formula_row[name_idx], "'=cmd|calc");
    assert!(
        formula_row[owners_idx].starts_with('\'') && formula_row[owners_idx].contains("+SUM(A1)"),
        "owners formula cell neutralized: {}",
        formula_row[owners_idx]
    );
    for cell in formula_row {
        // Only neutralized string fields may retain formula characters; no
        // parsed cell may begin with a raw formula lead character here.
        assert!(
            !cell.starts_with(['=', '+', '@']),
            "unneutralized formula cell: {cell}"
        );
    }

    let response = export(
        &app,
        &jar,
        ADMIN_IP,
        "dataset=facilities&format=csv&source=OSM",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_text(response).await;
    let rows = decode_csv(&body);
    let headers = &rows[0];
    let col = |name: &str| headers.iter().position(|h| h == name).expect(name);
    let formula_row = rows[1..]
        .iter()
        .find(|row| row[col("name")].contains("FORMULA"))
        .expect("formula facility row");
    assert_eq!(formula_row[col("name")], "'=FORMULA");
    assert_eq!(formula_row[col("city_name")], "'@City");
    let lon: f64 = formula_row[col("lon")].parse().expect("numeric lon");
    assert!(
        (lon + 5.0).abs() < 1e-9,
        "negative numeric must stay numeric"
    );
    let lat: f64 = formula_row[col("lat")].parse().expect("numeric lat");
    assert!((lat - 48.0).abs() < 1e-9);
    assert_eq!(formula_row[col("facility_type")], "DATACENTER");

    // GeoJSON properties keep the original JSON strings (no CSV quoting).
    let response = export(
        &app,
        &jar,
        ADMIN_IP,
        "dataset=routes&format=geojson&source=OSM",
    )
    .await;
    let geo = body_json(response).await;
    assert!(
        geo["features"]
            .as_array()
            .expect("features")
            .iter()
            .any(|feature| { feature["properties"]["name"] == "=cmd|calc" })
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn export_resolves_merged_city_ids_and_excludes_hidden_operator_children(pool: PgPool) {
    let fixture = seed(&pool).await;
    let (state, app, jar) =
        logged_in(&pool, ADMIN_IP, "network-export-r2", "admin password 123").await;
    sqlx::query("UPDATE network_facilities SET operator_id = $1 WHERE id = $2")
        .bind(fixture.operator_a)
        .bind(fixture.facility_a)
        .execute(&state.db)
        .await
        .expect("link facility operator");
    sqlx::query("UPDATE network_ixps SET operator_id = $1 WHERE id = $2")
        .bind(fixture.operator_a)
        .bind(fixture.ixp_a)
        .execute(&state.db)
        .await
        .expect("link ixp operator");

    let response = export(&app, &jar, ADMIN_IP, "dataset=operators&format=geojson").await;
    assert_eq!(response.status(), StatusCode::OK);
    let operators = body_json(response).await;
    let operator_a = operators["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|feature| feature["properties"]["id"] == fixture.operator_a)
        .expect("operator_a feature");
    assert_eq!(operator_a["properties"]["facility_count"], 1);
    assert_eq!(operator_a["properties"]["ixp_count"], 1);
    assert_eq!(operator_a["properties"]["declared_ixp_speed_mbps"], 100000);

    let suppress_fac = insert_rule(
        &state.db,
        "SUPPRESS",
        "FACILITY",
        Some(fixture.facility_a),
        None,
        None,
        "export op facility suppress",
    )
    .await;
    let suppress_ixp = insert_rule(
        &state.db,
        "SUPPRESS",
        "IXP",
        Some(fixture.ixp_a),
        None,
        None,
        "export op ixp suppress",
    )
    .await;
    let response = export(&app, &jar, ADMIN_IP, "dataset=operators&format=geojson").await;
    let operators = body_json(response).await;
    let operator_a = operators["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|feature| feature["properties"]["id"] == fixture.operator_a)
        .expect("operator_a feature");
    assert_eq!(operator_a["properties"]["facility_count"], 0);
    assert_eq!(operator_a["properties"]["ixp_count"], 0);
    assert_eq!(operator_a["properties"]["declared_ixp_speed_mbps"], 0);
    sqlx::query("UPDATE network_curation_rules SET active = false WHERE id = ANY($1::bigint[])")
        .bind(vec![suppress_fac, suppress_ixp])
        .execute(&state.db)
        .await
        .expect("deactivate suppress rules");

    // Merged source operator children count toward the canonical target.
    let merge_operator = insert_rule(
        &state.db,
        "MERGE",
        "OPERATOR",
        Some(fixture.operator_a),
        Some(fixture.operator_target),
        None,
        "export operator merge",
    )
    .await;
    let response = export(&app, &jar, ADMIN_IP, "dataset=operators&format=geojson").await;
    let operators = body_json(response).await;
    assert!(
        operators["features"]
            .as_array()
            .expect("features")
            .iter()
            .all(|feature| feature["properties"]["id"] != fixture.operator_a)
    );
    let operator_target = operators["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|feature| feature["properties"]["id"] == fixture.operator_target)
        .expect("operator_target feature");
    assert_eq!(operator_target["properties"]["facility_count"], 1);
    assert_eq!(operator_target["properties"]["ixp_count"], 1);
    assert_eq!(
        operator_target["properties"]["declared_ixp_speed_mbps"],
        100000
    );
    sqlx::query("UPDATE network_curation_rules SET active = false WHERE id = $1")
        .bind(merge_operator)
        .execute(&state.db)
        .await
        .expect("deactivate operator merge");

    let merge_city = insert_rule(
        &state.db,
        "MERGE",
        "CITY",
        Some(fixture.pl_city),
        Some(fixture.de_city),
        None,
        "export city merge",
    )
    .await;
    for (dataset, id, expected_key) in [
        ("facilities", fixture.facility_a, "id"),
        ("ixps", fixture.ixp_a, "id"),
        ("landings", fixture.landing_a, "id"),
    ] {
        let response = export(
            &app,
            &jar,
            ADMIN_IP,
            &format!("dataset={dataset}&format=geojson"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        let feature = body["features"]
            .as_array()
            .expect("features")
            .iter()
            .find(|feature| feature["properties"][expected_key] == id)
            .unwrap_or_else(|| panic!("missing {dataset} feature {id}: {body}"));
        assert_eq!(
            feature["properties"]["city_id"], fixture.de_city,
            "{dataset}: {feature}"
        );
        assert_eq!(feature["properties"]["city_name"], "Berlin", "{dataset}");
    }
    sqlx::query("UPDATE network_curation_rules SET active = false WHERE id = $1")
        .bind(merge_city)
        .execute(&state.db)
        .await
        .expect("deactivate city merge");
}
