//! Authenticated MVT tile endpoint tests.
//!
//! These tests need a live PostGIS database and Redis. Run them with:
//!
//! ```text
//! DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//! REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test tiles -- --ignored
//! ```

mod common;

use axum::Router;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use http_body_util::BodyExt;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "203.0.113.70";
const IP_LAYERS: &str = "203.0.113.71";
const IP_HISTORY: &str = "203.0.113.72";
const IP_INVALID: &str = "203.0.113.73";
const IP_CROSSING: &str = "203.0.113.74";
const IP_DIAGONAL: &str = "203.0.113.75";
const IP_MOVED: &str = "203.0.113.76";
const IP_LAYER_DELETED: &str = "203.0.113.77";
const IP_LINK_LATEST_STATE: &str = "203.0.113.78";
const IP_LINK_NULL_ENDPOINT: &str = "203.0.113.79";
const IP_HISTORICAL_DIAGONAL: &str = "203.0.113.90";

const ROW_HASH_STATION: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ROW_HASH_LINK: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ROW_HASH_SITE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

const MVT_CONTENT_TYPE: &str = "application/vnd.mapbox-vector-tile";

async fn begin_snapshot<'a>(pool: &'a PgPool, snapshot_date: &'a str) -> Transaction<'a, Postgres> {
    let mut transaction = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', $1, true)")
        .bind(snapshot_date)
        .execute(&mut *transaction)
        .await
        .expect("snapshot GUC is set");
    transaction
}

async fn insert_station(
    tx: &mut Transaction<'_, Postgres>,
    business_key: &str,
    station_name: &str,
    station_kind: &str,
    lon: f64,
    lat: f64,
    row_hash: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, station_name, station_kind, \
             location, location_name, location_precision, status, valid_from, valid_to, \
             first_seen_snapshot, last_seen_snapshot, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'RRL', 'RRL/1', $2, $3, \
             ST_SetSRID(ST_MakePoint($4, $5), 4326)::geography, 'Warszawa', 'EXACT', \
             'ACTIVE', '2026-01-01', '2027-01-01', '2026-09-01', '2026-09-01', 'HIGH', 1, \
             '1070', 'rrl.xlsx', 'https://example.test/rrl.xlsx', 'CC BY 4.0', now(), $6\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(station_name)
    .bind(station_kind)
    .bind(lon)
    .bind(lat)
    .bind(row_hash)
    .fetch_one(&mut **tx)
    .await
    .expect("station is inserted")
}

async fn insert_link(
    tx: &mut Transaction<'_, Postgres>,
    business_key: &str,
    station_name: &str,
    start: (f64, f64),
    end: (f64, f64),
    row_hash: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, station_name, station_kind, \
             location, location_name, location_precision, point_b_location, link_group_key, \
             status, valid_from, valid_to, first_seen_snapshot, last_seen_snapshot, \
             data_quality, occurrence_count, source_dataset, source_file, source_url, \
             source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'RRL', 'RRL/2', $2, 'LINK', \
             ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography, 'Warszawa', 'EXACT', \
             ST_SetSRID(ST_MakePoint($5, $6), 4326)::geography, $7, \
             'ACTIVE', '2026-01-01', '2027-01-01', '2026-09-01', '2026-09-01', 'HIGH', 1, \
             '1070', 'rrl.xlsx', 'https://example.test/rrl.xlsx', 'CC BY 4.0', now(), $8\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(station_name)
    .bind(start.0)
    .bind(start.1)
    .bind(end.0)
    .bind(end.1)
    .bind(format!("{business_key}-group"))
    .bind(row_hash)
    .fetch_one(&mut **tx)
    .await
    .expect("link station is inserted")
}

async fn insert_network_site(
    tx: &mut Transaction<'_, Postgres>,
    business_key: &str,
    site_category: &str,
    lon: f64,
    lat: f64,
    row_hash: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO network_sites (\
             business_key, source_type, source_record_id, network_type, band_min_hz, \
             band_max_hz, center_hz, site_ref, location, location_name, teryt_code, \
             site_category, status, valid_from, valid_to, last_seen_snapshot, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'GSM', 'GSM/1', 'GSM', 880000000, 915000000, 897500000, 'SITE-1', \
             ST_SetSRID(ST_MakePoint($3, $4), 4326)::geography, 'Warszawa', '146501', \
             $2, 'ACTIVE', '2026-01-01', '2027-01-01', '2026-09-01', '1075', 'gsm.xlsx', \
             'https://example.test/gsm.xlsx', 'CC BY 4.0', now(), $5\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(site_category)
    .bind(lon)
    .bind(lat)
    .bind(row_hash)
    .fetch_one(&mut **tx)
    .await
    .expect("network site is inserted")
}

/// Seeds one station, one link station, and one network site, then renames the
/// station in a later snapshot so current and historical tiles differ.
async fn seed_fixtures(pool: &PgPool) {
    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        "tile-station",
        "Historical Site",
        "FB",
        21.0122,
        52.2297,
        ROW_HASH_STATION,
    )
    .await;
    let link = insert_link(
        &mut tx,
        "tile-link",
        "Tile Link",
        (21.0122, 52.2297),
        (19.9445, 50.0647),
        ROW_HASH_LINK,
    )
    .await;
    let site = insert_network_site(&mut tx, "tile-site", "OTHER", 21.0, 52.1, ROW_HASH_SITE).await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(pool, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET station_name = 'Current Site', last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(station)
    .execute(&mut *tx)
    .await
    .expect("station is renamed");
    tx.commit().await.expect("transaction commits");

    let _ = (station, link, site);
}

async fn get(app: &Router, uri: &str, jar: &CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn body_bytes(response: Response) -> Vec<u8> {
    response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes()
        .to_vec()
}

fn assert_content_type(response: &Response, context: &str) {
    assert_eq!(
        response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some(MVT_CONTENT_TYPE),
        "{context} must return the MVT content type"
    );
}

fn body_contains(bytes: &[u8], needle: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(needle)
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn tile_routes_require_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();

    for layer in [
        "stations",
        "links",
        "network_sites",
        "live_repeaters",
        "live_sondes",
        "web_sdrs",
    ] {
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt");
        let response = get(&app, &uri, &jar, IP_UNAUTH).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{uri} must require authentication"
        );
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "unauthorized", "{uri}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn tiles_render_station_link_and_network_site_layers(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LAYERS,
        "tile-layers-admin",
        "tile layers password",
    )
    .await;
    seed_fixtures(&state.db).await;

    for (layer, feature_name) in [
        ("stations", "Current Site"),
        ("links", "Tile Link"),
        ("network_sites", "GSM"),
    ] {
        let uri = format!("/api/v1/map/tiles/{layer}/0/0/0.mvt");
        let response = get(&app, &uri, &jar, IP_LAYERS).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_content_type(&response, &uri);
        let bytes = body_bytes(response).await;
        assert!(!bytes.is_empty(), "{uri} must return a non-empty tile");
        assert!(
            body_contains(&bytes, layer),
            "{uri} must contain the ASCII layer name {layer}"
        );
        assert!(
            body_contains(&bytes, feature_name),
            "{uri} must contain the seeded feature {feature_name}"
        );
        if layer == "network_sites" {
            assert!(
                body_contains(&bytes, "site_category"),
                "{uri} must expose the site_category property"
            );
            assert!(
                body_contains(&bytes, "OTHER"),
                "{uri} must expose the seeded site category"
            );
        }
    }

    // The suffix-free URL still resolves.
    let response = get(&app, "/api/v1/map/tiles/stations/0/0/0", &jar, IP_LAYERS).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_content_type(&response, "suffix-free station tile");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn link_crossing_a_tile_is_rendered_when_endpoints_are_outside(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_CROSSING,
        "tile-crossing-admin",
        "tile crossing password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    insert_link(
        &mut tx,
        "crossing-link",
        "Crossing Link",
        (-30.0, 10.0),
        (60.0, 10.0),
        ROW_HASH_LINK,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    // At z=3, tile (3, 3) covers lon 0..45 and lat 0..~21.9, so both link
    // endpoints are outside the tile while the segment crosses it.
    let response = get(&app, "/api/v1/map/tiles/links/3/3/3.mvt", &jar, IP_CROSSING).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_content_type(&response, "crossing link tile");
    let bytes = body_bytes(response).await;
    assert!(body_contains(&bytes, "links"));
    assert!(
        body_contains(&bytes, "Crossing Link"),
        "a link crossing the tile must be rendered even when both endpoints are outside"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn link_tiles_use_web_mercator_tile_space(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DIAGONAL,
        "tile-diagonal-admin",
        "tile diagonal password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    insert_link(
        &mut tx,
        "diagonal-link",
        "Diagonal Link",
        (0.0, 0.0),
        (60.0, 60.0),
        ROW_HASH_LINK,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    // Tile z=7/x=74/y=51 is crossed by the 3857 (Mercator) chord of the link
    // but not by its 4326 straight segment. The link must be emitted here: the
    // tile space is Mercator, matching the station and network-site markers.
    let mercator = get(
        &app,
        "/api/v1/map/tiles/links/7/74/51.mvt",
        &jar,
        IP_DIAGONAL,
    )
    .await;
    assert_eq!(mercator.status(), StatusCode::OK);
    assert_content_type(&mercator, "mercator diagonal link tile");
    assert!(
        body_contains(&body_bytes(mercator).await, "Diagonal Link"),
        "a link crossing the tile in 3857 tile space must be emitted"
    );

    // Tile z=7/x=73/y=54 is crossed by the 4326 straight segment but not by the
    // 3857 chord. Rendering or filtering in 4326 would wrongly emit it here.
    let lonlat = get(
        &app,
        "/api/v1/map/tiles/links/7/73/54.mvt",
        &jar,
        IP_DIAGONAL,
    )
    .await;
    assert_eq!(lonlat.status(), StatusCode::OK);
    assert!(
        !body_contains(&body_bytes(lonlat).await, "Diagonal Link"),
        "a tile crossed only by the 4326 segment must not emit a Mercator-rendered link"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_link_tiles_use_web_mercator_tile_space(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORICAL_DIAGONAL,
        "tile-history-diagonal-admin",
        "tile history diagonal password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    insert_link(
        &mut tx,
        "historical-diagonal-link",
        "Historical Diagonal Link",
        (0.0, 0.0),
        (60.0, 60.0),
        ROW_HASH_LINK,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    // Tile z=7/x=74/y=51 is crossed by the 3857 chord but not by the 4326
    // straight segment. The historical candidate prefilter must use the same
    // Mercator space as the exact predicate.
    let mercator = get(
        &app,
        "/api/v1/map/tiles/links/7/74/51.mvt?as_of=2026-09-30",
        &jar,
        IP_HISTORICAL_DIAGONAL,
    )
    .await;
    assert_eq!(mercator.status(), StatusCode::OK);
    assert_content_type(&mercator, "historical mercator diagonal link tile");
    assert!(
        body_contains(&body_bytes(mercator).await, "Historical Diagonal Link"),
        "a historical link crossing the tile in 3857 must not be dropped by a 4326 prefilter"
    );

    // Tile z=7/x=73/y=54 is crossed only by the 4326 segment; the exact 3857
    // predicate must still reject it.
    let lonlat = get(
        &app,
        "/api/v1/map/tiles/links/7/73/54.mvt?as_of=2026-09-30",
        &jar,
        IP_HISTORICAL_DIAGONAL,
    )
    .await;
    assert_eq!(lonlat.status(), StatusCode::OK);
    assert!(
        !body_contains(&body_bytes(lonlat).await, "Historical Diagonal Link"),
        "a tile crossed only by the 4326 segment must not emit a historical link"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_tile_uses_latest_state_even_after_station_moves_out(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_MOVED,
        "tile-moved-admin",
        "tile moved password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        "moved-station",
        "Moved Station",
        "FB",
        26.0,
        26.0,
        ROW_HASH_STATION,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET location = ST_SetSRID(ST_MakePoint($2, $3), 4326)::geography, \
             last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(station)
    .bind(100.0)
    .bind(10.0)
    .execute(&mut *tx)
    .await
    .expect("station is moved");
    tx.commit().await.expect("transaction commits");

    // Before the move, the old in-tile state is the latest state.
    let before = get(
        &app,
        "/api/v1/map/tiles/stations/7/73/54.mvt?as_of=2026-09-30",
        &jar,
        IP_MOVED,
    )
    .await;
    assert_eq!(before.status(), StatusCode::OK);
    assert!(
        body_contains(&body_bytes(before).await, "Moved Station"),
        "the latest state before the move is inside the tile"
    );

    // After the move, the latest state is outside this tile. The older in-tile
    // state must not be resurrected by the candidates prefilter.
    let after = get(
        &app,
        "/api/v1/map/tiles/stations/7/73/54.mvt?as_of=2026-10-05",
        &jar,
        IP_MOVED,
    )
    .await;
    assert_eq!(after.status(), StatusCode::OK);
    assert!(
        !body_contains(&body_bytes(after).await, "Moved Station"),
        "a station that moved out of the tile must not use its older in-tile state"
    );

    // The moved location is rendered in its new tile.
    let moved = get(
        &app,
        "/api/v1/map/tiles/stations/7/99/60.mvt?as_of=2026-10-05",
        &jar,
        IP_MOVED,
    )
    .await;
    assert_eq!(moved.status(), StatusCode::OK);
    assert!(
        body_contains(&body_bytes(moved).await, "Moved Station"),
        "the moved location must render in its new tile"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn as_of_tile_returns_historical_state(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "tile-history-admin",
        "tile history password",
    )
    .await;
    seed_fixtures(&state.db).await;

    let current = get(
        &app,
        "/api/v1/map/tiles/stations/0/0/0.mvt",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(current.status(), StatusCode::OK);
    let current = body_bytes(current).await;
    assert!(
        body_contains(&current, "Current Site"),
        "current tile must contain the current station name"
    );
    assert!(
        !body_contains(&current, "Historical Site"),
        "current tile must not contain the superseded station name"
    );

    let historical = get(
        &app,
        "/api/v1/map/tiles/stations/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(historical.status(), StatusCode::OK);
    let historical = body_bytes(historical).await;
    assert!(
        body_contains(&historical, "Historical Site"),
        "as_of tile must contain the historical station name"
    );
    assert!(
        !body_contains(&historical, "Current Site"),
        "as_of tile must not contain the later station name"
    );

    let links = get(
        &app,
        "/api/v1/map/tiles/links/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(links.status(), StatusCode::OK);
    assert!(body_contains(&body_bytes(links).await, "links"));

    let sites = get(
        &app,
        "/api/v1/map/tiles/network_sites/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(sites.status(), StatusCode::OK);
    let sites = body_bytes(sites).await;
    assert!(body_contains(&sites, "network_sites"));
    assert!(
        body_contains(&sites, "site_category"),
        "historical network sites must expose the site_category property"
    );
    assert!(
        body_contains(&sites, "OTHER"),
        "historical network sites must read the category from the current row"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_station_and_link_tiles_survive_live_station_deletion(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LAYER_DELETED,
        "tile-deleted-admin",
        "tile deleted password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let station = insert_station(
        &mut tx,
        "deleted-station",
        "Deleted Site",
        "FB",
        21.0122,
        52.2297,
        ROW_HASH_STATION,
    )
    .await;
    let link = insert_link(
        &mut tx,
        "deleted-link",
        "Deleted Link",
        (21.0122, 52.2297),
        (19.9445, 50.0647),
        ROW_HASH_LINK,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    for id in [station, link] {
        sqlx::query("DELETE FROM stations WHERE id = $1")
            .bind(id)
            .execute(&state.db)
            .await
            .expect("live station is deleted");
    }

    let historical_stations = get(
        &app,
        "/api/v1/map/tiles/stations/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_LAYER_DELETED,
    )
    .await;
    assert_eq!(historical_stations.status(), StatusCode::OK);
    assert!(
        body_contains(&body_bytes(historical_stations).await, "Deleted Site"),
        "a station deleted from live must remain in historical station tiles"
    );

    let historical_links = get(
        &app,
        "/api/v1/map/tiles/links/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_LAYER_DELETED,
    )
    .await;
    assert_eq!(historical_links.status(), StatusCode::OK);
    assert!(
        body_contains(&body_bytes(historical_links).await, "Deleted Link"),
        "a link deleted from live must remain in historical link tiles"
    );

    let current_stations = get(
        &app,
        "/api/v1/map/tiles/stations/0/0/0.mvt",
        &jar,
        IP_LAYER_DELETED,
    )
    .await;
    assert_eq!(current_stations.status(), StatusCode::OK);
    assert!(
        !body_contains(&body_bytes(current_stations).await, "Deleted Site"),
        "a live station tile must not contain the deleted station"
    );

    let current_links = get(
        &app,
        "/api/v1/map/tiles/links/0/0/0.mvt",
        &jar,
        IP_LAYER_DELETED,
    )
    .await;
    assert_eq!(current_links.status(), StatusCode::OK);
    assert!(
        !body_contains(&body_bytes(current_links).await, "Deleted Link"),
        "a live link tile must not contain the deleted link"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_link_tiles_use_latest_state_with_null_endpoint(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LINK_LATEST_STATE,
        "tile-link-latest-admin",
        "tile link latest password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    let link = insert_link(
        &mut tx,
        "latest-link",
        "Latest Link",
        (21.0122, 52.2297),
        (19.9445, 50.0647),
        ROW_HASH_LINK,
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET point_b_location = NULL, last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(link)
    .execute(&mut *tx)
    .await
    .expect("link endpoint is removed");
    tx.commit().await.expect("transaction commits");

    let before = get(
        &app,
        "/api/v1/map/tiles/links/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_LINK_LATEST_STATE,
    )
    .await;
    assert_eq!(before.status(), StatusCode::OK);
    assert!(
        body_contains(&body_bytes(before).await, "Latest Link"),
        "the link must render at the snapshot where it still had both endpoints"
    );

    // The latest state at this snapshot has no second endpoint. The older
    // in-tile segment must not be resurrected by the latest-row selection.
    let after = get(
        &app,
        "/api/v1/map/tiles/links/0/0/0.mvt?as_of=2026-10-05",
        &jar,
        IP_LINK_LATEST_STATE,
    )
    .await;
    assert_eq!(after.status(), StatusCode::OK);
    assert!(
        !body_contains(&body_bytes(after).await, "Latest Link"),
        "a link whose latest state lost an endpoint must not return an older segment"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_link_candidates_require_both_endpoints(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LINK_NULL_ENDPOINT,
        "tile-link-null-admin",
        "tile link null password",
    )
    .await;

    // This station only ever has a location; its second endpoint is always
    // NULL, so it must never enter the historical link candidate set.
    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    sqlx::query(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, station_name, station_kind, \
             location, location_name, location_precision, status, valid_from, valid_to, \
             first_seen_snapshot, last_seen_snapshot, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'RRL', 'RRL/3', 'Null Endpoint Link', 'LINK', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, 'Warszawa', 'EXACT', \
             'ACTIVE', '2026-01-01', '2027-01-01', '2026-09-01', '2026-09-30', 'HIGH', 1, \
             '1070', 'rrl.xlsx', 'https://example.test/rrl.xlsx', 'CC BY 4.0', now(), $2\
         )",
    )
    .bind("null-endpoint-link")
    .bind(ROW_HASH_LINK)
    .execute(&mut *tx)
    .await
    .expect("null-endpoint station is inserted");
    tx.commit().await.expect("transaction commits");

    let response = get(
        &app,
        "/api/v1/map/tiles/links/0/0/0.mvt?as_of=2026-09-30",
        &jar,
        IP_LINK_NULL_ENDPOINT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        !body_contains(&body_bytes(response).await, "Null Endpoint Link"),
        "a station without a second endpoint must not become a link candidate"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn invalid_layer_and_coordinates_are_rejected(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_INVALID,
        "tile-invalid-admin",
        "tile invalid password",
    )
    .await;

    for uri in [
        "/api/v1/map/tiles/bogus/0/0/0.mvt",
        "/api/v1/map/tiles/stations/23/0/0.mvt",
        "/api/v1/map/tiles/stations/1/2/0.mvt",
        "/api/v1/map/tiles/stations/1/0/2.mvt",
        "/api/v1/map/tiles/stations/abc/0/0.mvt",
        "/api/v1/map/tiles/stations/0/0/notanumber.mvt",
        "/api/v1/map/tiles/stations/-1/0/0.mvt",
    ] {
        let response = get(&app, uri, &jar, IP_INVALID).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{uri}: {body}");
    }

    // A bad as_of is also a 400 with the JSON envelope.
    let response = get(
        &app,
        "/api/v1/map/tiles/stations/0/0/0.mvt?as_of=yesterday",
        &jar,
        IP_INVALID,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "bad_request", "{body}");
}
