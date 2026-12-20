//! Wave 7 network route, landing point and city connectivity source-gate
//! tests.
//!
//! Run with a local PostGIS database and Redis:
//! `cargo test -p api-server --test network_routes_gate -- --ignored`

mod common;

use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use common::network_routes::{
    LANDINGS, ROUTES, SOURCES, assert_no_forbidden_keys, get_error, get_json, ids, item_named,
    logged_in, names, seed, set_source_gate,
};

const IP: &str = "198.51.100.221";
const ADMIN_USERNAME: &str = "network-routes-gate-admin";
const ADMIN_PASSWORD: &str = "network routes gate password";

fn source<'a>(body: &'a Value, key: &str) -> &'a Value {
    body["sources"]
        .as_array()
        .expect("sources")
        .iter()
        .find(|source| source["key"] == key)
        .unwrap_or_else(|| panic!("missing source {key}: {body}"))
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pending_source_rows_are_hidden_and_license_gate_flips_visibility(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    let routes = get_json(&app, ROUTES, &jar, IP).await;
    assert_no_forbidden_keys(&routes);
    assert_eq!(routes["total"], 3);
    assert!(!ids(&routes).contains(&fixtures.route_c));
    assert!(!ids(&routes).contains(&fixtures.route_d));
    let (status, error) =
        get_error(&app, &format!("{ROUTES}/{}", fixtures.route_c), &jar, IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");

    let landings = get_json(&app, &format!("{LANDINGS}?scope=ALL"), &jar, IP).await;
    assert_no_forbidden_keys(&landings);
    assert_eq!(landings["total"], 4);
    assert!(!ids(&landings).contains(&fixtures.pending_landing));
    assert!(!ids(&landings).contains(&fixtures.inactive_landing));
    assert!(
        names(&landings)
            .iter()
            .all(|name| !name.starts_with("Pending"))
    );

    let (pending_status, pending_error) = get_error(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pending_city
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(pending_status, StatusCode::NOT_FOUND);
    assert_eq!(pending_error["error"]["code"], "not_found");

    let sources = get_json(&app, SOURCES, &jar, IP).await;
    assert_no_forbidden_keys(&sources);
    let test_pending = source(&sources, "TEST_PENDING");
    assert_eq!(test_pending["license_status"], "pending");
    assert_eq!(test_pending["data_available"], false);
    assert_eq!(test_pending["record_count"], 1);
    let ofds = source(&sources, "OPEN_FIBRE_DATA");
    assert_eq!(ofds["license_status"], "pending");
    assert_eq!(ofds["data_available"], false);

    set_source_gate(&state.db, "OPEN_FIBRE_DATA", true, "approved").await;
    let approved_routes = get_json(&app, ROUTES, &jar, IP).await;
    assert_eq!(approved_routes["total"], 4);
    assert!(ids(&approved_routes).contains(&fixtures.route_c));
    let approved_sources = get_json(&app, SOURCES, &jar, IP).await;
    assert_eq!(
        source(&approved_sources, "OPEN_FIBRE_DATA")["data_available"],
        true
    );

    set_source_gate(&state.db, "OPEN_FIBRE_DATA", false, "pending").await;
    let hidden_again = get_json(&app, ROUTES, &jar, IP).await;
    assert_eq!(hidden_again["total"], 3);
    assert!(!ids(&hidden_again).contains(&fixtures.route_c));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_osm_hides_routes_landings_segments_and_zeroes_counts(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    set_source_gate(&state.db, "OSM", false, "approved").await;

    let routes = get_json(&app, ROUTES, &jar, IP).await;
    assert_no_forbidden_keys(&routes);
    assert_eq!(routes["total"], 2);
    assert_eq!(ids(&routes), vec![fixtures.route_b, fixtures.route_e]);
    assert_eq!(
        item_named(&routes, "Delta Metadata Route")["landing_count"],
        0,
        "gated OSM landing no longer counts"
    );
    assert_eq!(item_named(&routes, "Beta Cable")["landing_count"], 1);

    let (status, error) =
        get_error(&app, &format!("{ROUTES}/{}", fixtures.route_a), &jar, IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(error["error"]["code"], "not_found");

    let beta_detail = get_json(&app, &format!("{ROUTES}/{}", fixtures.route_b), &jar, IP).await;
    let beta_landings = beta_detail["landings"].as_array().expect("landings");
    assert_eq!(beta_landings.len(), 1);
    assert_eq!(beta_landings[0]["name"], "Gdynia Unknown Landing");
    assert_eq!(beta_detail["route"]["landing_count"], 1);

    let pl_country = get_json(&app, &format!("{ROUTES}?country=PL"), &jar, IP).await;
    assert_eq!(
        ids(&pl_country),
        vec![fixtures.route_b],
        "route_e matched only via its now-hidden OSM landing"
    );

    let europe = get_json(&app, LANDINGS, &jar, IP).await;
    assert_eq!(
        names(&europe),
        vec!["Berlin Landing", "Gdynia Unknown Landing"]
    );
    assert!(!ids(&europe).contains(&fixtures.pl_landing));
    let bbox = get_json(
        &app,
        &format!("{LANDINGS}?bbox=20.9,52.1,21.2,52.4"),
        &jar,
        IP,
    )
    .await;
    assert_eq!(
        bbox["total"], 0,
        "hidden landing location cannot leak via bbox"
    );

    let pl_connectivity = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(
        pl_connectivity["routes"],
        json!([]),
        "hidden landing no longer matches city connectivity"
    );
    let de_connectivity = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.de_city
        ),
        &jar,
        IP,
    )
    .await;
    let de_routes = de_connectivity["routes"].as_array().expect("routes");
    assert_eq!(de_routes.len(), 1);
    assert_eq!(de_routes[0]["route_name"], "Beta Cable");
    assert_eq!(de_routes[0]["other_landing_id"], Value::Null);
    assert_eq!(de_routes[0]["other_landing_name"], Value::Null);

    let sources = get_json(&app, SOURCES, &jar, IP).await;
    let osm = source(&sources, "OSM");
    assert_eq!(osm["enabled"], false);
    assert_eq!(osm["data_available"], false);
    assert_eq!(osm["record_count"], 2, "stored active route + landing rows");

    set_source_gate(&state.db, "OSM", true, "approved").await;
    let restored = get_json(&app, ROUTES, &jar, IP).await;
    assert_eq!(restored["total"], 3);
    assert_eq!(item_named(&restored, "Alpha Fiber")["landing_count"], 2);
    let restored_pl = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(restored_pl["routes"].as_array().expect("routes").len(), 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabling_emodnet_hides_its_routes_landings_and_license_pending_behaves_same(
    pool: PgPool,
) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    set_source_gate(&state.db, "EMODNET_HA", false, "approved").await;

    let routes = get_json(&app, ROUTES, &jar, IP).await;
    assert_eq!(routes["total"], 2);
    assert_eq!(ids(&routes), vec![fixtures.route_a, fixtures.route_e]);
    assert_eq!(
        item_named(&routes, "Alpha Fiber")["landing_count"],
        1,
        "EMODNET Berlin Landing is hidden"
    );
    let (status, _) = get_error(&app, &format!("{ROUTES}/{}", fixtures.route_b), &jar, IP).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let alpha_detail = get_json(&app, &format!("{ROUTES}/{}", fixtures.route_a), &jar, IP).await;
    let landings = alpha_detail["landings"].as_array().expect("landings");
    assert_eq!(landings.len(), 1);
    assert_eq!(landings[0]["source_key"], "OSM");

    let all_landings = get_json(&app, &format!("{LANDINGS}?scope=ALL"), &jar, IP).await;
    assert_eq!(ids(&all_landings), vec![fixtures.pl_landing]);
    let external = get_json(&app, &format!("{LANDINGS}?scope=EXTERNAL"), &jar, IP).await;
    assert_eq!(external["total"], 0);

    let pl_connectivity = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        IP,
    )
    .await;
    let pl_routes = pl_connectivity["routes"].as_array().expect("routes");
    assert_eq!(pl_routes.len(), 1);
    assert_eq!(pl_routes[0]["route_name"], "Alpha Fiber");

    let sources = get_json(&app, SOURCES, &jar, IP).await;
    let emodnet = source(&sources, "EMODNET_HA");
    assert_eq!(emodnet["enabled"], false);
    assert_eq!(emodnet["data_available"], false);
    assert_eq!(emodnet["record_count"], 4);

    set_source_gate(&state.db, "EMODNET_HA", true, "pending").await;
    let pending_routes = get_json(&app, ROUTES, &jar, IP).await;
    assert_eq!(pending_routes["total"], 2);
    assert!(!ids(&pending_routes).contains(&fixtures.route_b));
    let pending_sources = get_json(&app, SOURCES, &jar, IP).await;
    let emodnet_pending = source(&pending_sources, "EMODNET_HA");
    assert_eq!(emodnet_pending["license_status"], "pending");
    assert_eq!(emodnet_pending["data_available"], false);

    set_source_gate(&state.db, "EMODNET_HA", true, "approved").await;
    let restored = get_json(&app, ROUTES, &jar, IP).await;
    assert_eq!(restored["total"], 3);
    let restored_landings = get_json(&app, &format!("{LANDINGS}?scope=ALL"), &jar, IP).await;
    assert_eq!(restored_landings["total"], 4);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn city_connectivity_requires_gated_active_city_source(pool: PgPool) {
    let (state, app, jar) = logged_in(&pool, IP, ADMIN_USERNAME, ADMIN_PASSWORD).await;
    let fixtures = seed(&pool).await;

    set_source_gate(&state.db, "GEONAMES", false, "approved").await;
    for city in [fixtures.pl_city, fixtures.de_city] {
        let (status, error) = get_error(
            &app,
            &format!("/api/infra/v1/network/cities/{city}/connectivity"),
            &jar,
            IP,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "city {city}");
        assert_eq!(error["error"]["code"], "not_found");
    }
    let sources = get_json(&app, SOURCES, &jar, IP).await;
    assert_eq!(source(&sources, "GEONAMES")["data_available"], false);

    set_source_gate(&state.db, "GEONAMES", true, "pending").await;
    let (status, _) = get_error(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    set_source_gate(&state.db, "GEONAMES", true, "approved").await;
    let restored = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        IP,
    )
    .await;
    assert_eq!(restored["routes"].as_array().expect("routes").len(), 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routes_landings_and_connectivity_require_written_consent_evidence(pool: PgPool) {
    use common::network_consent::{
        drop_consent_constraint, set_complete_consent_keys, set_consent_evidence,
        set_incomplete_consent_variant,
    };

    let (state, app, jar) = logged_in(
        &pool,
        "198.51.100.246",
        "network-routes-consent-admin",
        "network routes consent password",
    )
    .await;
    let ip = "198.51.100.246";
    let fixtures = seed(&pool).await;

    for key in ["OSM", "EMODNET_HA", "WIKIDATA"] {
        set_complete_consent_keys(&state.db, &[key]).await;
    }

    let routes = get_json(&app, ROUTES, &jar, ip).await;
    assert_eq!(
        routes["total"], 3,
        "complete consent keeps all routes visible"
    );
    assert!(ids(&routes).contains(&fixtures.route_a));
    let landings = get_json(&app, &format!("{LANDINGS}?scope=ALL"), &jar, ip).await;
    assert_eq!(
        landings["total"], 4,
        "complete consent keeps landings visible"
    );
    let connectivity = get_json(
        &app,
        &format!(
            "/api/infra/v1/network/cities/{}/connectivity",
            fixtures.pl_city
        ),
        &jar,
        ip,
    )
    .await;
    assert_eq!(connectivity["routes"].as_array().expect("routes").len(), 2);

    drop_consent_constraint(&state.db).await;
    for variant in 0..3 {
        set_incomplete_consent_variant(&state.db, "OSM", variant).await;

        let routes = get_json(&app, ROUTES, &jar, ip).await;
        assert_eq!(routes["total"], 2, "OSM routes hidden, variant {variant}");
        assert!(!ids(&routes).contains(&fixtures.route_a));
        assert_eq!(
            item_named(&routes, "Delta Metadata Route")["landing_count"],
            0,
            "hidden OSM landing no longer counts in connectivity metadata"
        );
        let (status, error) =
            get_error(&app, &format!("{ROUTES}/{}", fixtures.route_a), &jar, ip).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "variant {variant}");
        assert_eq!(error["error"]["code"], "not_found");

        let landings = get_json(&app, &format!("{LANDINGS}?scope=ALL"), &jar, ip).await;
        assert_eq!(
            landings["total"], 3,
            "OSM landings hidden, variant {variant}"
        );
        assert!(!ids(&landings).contains(&fixtures.pl_landing));

        let pl_connectivity = get_json(
            &app,
            &format!(
                "/api/infra/v1/network/cities/{}/connectivity",
                fixtures.pl_city
            ),
            &jar,
            ip,
        )
        .await;
        assert_eq!(
            pl_connectivity["routes"],
            json!([]),
            "hidden OSM landing no longer matches city connectivity, variant {variant}"
        );
        let sources = get_json(&app, SOURCES, &jar, ip).await;
        assert_eq!(source(&sources, "OSM")["data_available"], false);
    }

    set_consent_evidence(
        &state.db,
        "OSM",
        true,
        Some("TEST-CONSENT-REF"),
        Some("2026-12-18"),
    )
    .await;
    let restored = get_json(&app, ROUTES, &jar, ip).await;
    assert_eq!(restored["total"], 3);
    let restored_landings = get_json(&app, &format!("{LANDINGS}?scope=ALL"), &jar, ip).await;
    assert_eq!(restored_landings["total"], 4);
}
