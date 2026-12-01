//! Station list, detail, and history endpoint tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=... REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test stations_api -- --ignored`

mod common;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use api_server::app;

use common::{CookieJar, body_json, login_as_admin, request, send, state};

const IP_UNAUTH: &str = "203.0.113.40";
const IP_LIST: &str = "203.0.113.41";
const IP_DETAIL: &str = "203.0.113.42";
const IP_HISTORY: &str = "203.0.113.43";
const IP_SOURCE_HISTORY: &str = "203.0.113.44";
const IP_BBOX: &str = "203.0.113.45";

const ROW_HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ROW_HASH_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ROW_HASH_SOURCE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

const IP_SORT_NAMES: &str = "203.0.113.46";
const IP_SORT_FIELDS: &str = "203.0.113.47";
const IP_SORT_PAGES: &str = "203.0.113.48";
const IP_SORT_INVALID: &str = "203.0.113.49";

struct Fixtures {
    alpha: Uuid,
    beta: Uuid,
}

async fn begin_snapshot<'a>(pool: &'a PgPool, snapshot_date: &'a str) -> Transaction<'a, Postgres> {
    let mut transaction = pool.begin().await.expect("transaction starts");
    sqlx::query("SELECT set_config('app.snapshot_date', $1, true)")
        .bind(snapshot_date)
        .execute(&mut *transaction)
        .await
        .expect("snapshot GUC is set");
    transaction
}

async fn insert_alpha(tx: &mut Transaction<'_, Postgres>, operator_id: i32) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, permit_number, permit_status, \
             operator_id, station_name, station_kind, network_type, location, location_name, \
             location_precision, teryt_code, coverage_radius_km, callsign, status, valid_from, \
             valid_to, first_seen_snapshot, last_seen_snapshot, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'RRL', 'RRL/1', 'RRL/1/2020', 'ACTIVE', $2, 'Alpha FM', 'FB', 'FM', \
             ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, 'Warszawa', \
             'EXACT', '146501', 5.0, 'SP5ABC', 'ACTIVE', '2026-01-01', '2027-01-01', \
             '2026-09-01', '2026-09-30', 'HIGH', 1, '1070', 'rrl.xlsx', \
             'https://example.test/rrl.xlsx', 'CC BY 4.0', now(), $3\
         ) RETURNING id",
    )
    .bind("a".repeat(64))
    .bind(operator_id)
    .bind(ROW_HASH_A)
    .fetch_one(&mut **tx)
    .await
    .expect("alpha station is inserted")
}

async fn insert_beta(tx: &mut Transaction<'_, Postgres>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, permit_number, permit_status, \
             station_name, station_kind, network_type, location, location_name, \
             location_precision, teryt_code, callsign, status, valid_from, valid_to, \
             first_seen_snapshot, last_seen_snapshot, data_quality, occurrence_count, \
             source_dataset, source_file, source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'BROADCAST_TV', 'TV/2', 'TV/2/2020', 'ACTIVE', 'Beta TV', 'BROADCAST', \
             'DVB-T', ST_SetSRID(ST_MakePoint(19.9445, 50.0647), 4326)::geography, 'Kraków', \
             'EXACT', '126101', 'TVP1', 'ACTIVE', '2026-01-01', '2026-12-31', \
             '2026-09-01', '2026-09-30', 'MEDIUM', 1, '1075', 'tv.xlsx', \
             'https://example.test/tv.xlsx', 'CC BY 4.0', now(), $2\
         ) RETURNING id",
    )
    .bind("b".repeat(64))
    .bind(ROW_HASH_B)
    .fetch_one(&mut **tx)
    .await
    .expect("beta station is inserted")
}

struct ChannelSeed<'a> {
    channel_key: &'a str,
    freq_tx_hz: i64,
    modulation: &'a str,
    status: &'a str,
    last_seen_snapshot: &'a str,
    row_hash: &'a str,
}

async fn insert_channel(
    tx: &mut Transaction<'_, Postgres>,
    station_id: Uuid,
    seed: ChannelSeed<'_>,
) {
    sqlx::query(
        "INSERT INTO station_channels (\
             station_id, channel_key, freq_tx_hz, freq_rx_hz, bandwidth_hz, emission_code, \
             modulation, is_digital, modulation_source, erp_dbw, erp_watts, antenna_height_agl, \
             azimuth_deg, antenna_gain_db, polarization, channel_role, status, valid_from, \
             valid_to, last_seen_snapshot, row_hash\
         ) VALUES (\
             $1, $2, $3, $3, 12500, '11K0F3E', $4, false, 'SOURCE', 10.0, 10.0, 30.0, \
             90.0, 3.0, 'V', 'TX', $5::station_status, '2026-01-01', '2027-01-01', $6::date, $7\
         )",
    )
    .bind(station_id)
    .bind(seed.channel_key)
    .bind(seed.freq_tx_hz)
    .bind(seed.modulation)
    .bind(seed.status)
    .bind(seed.last_seen_snapshot)
    .bind(seed.row_hash)
    .execute(&mut **tx)
    .await
    .expect("channel is inserted");
}

async fn insert_source(tx: &mut Transaction<'_, Postgres>, station_id: Uuid) {
    sqlx::query(
        "INSERT INTO station_sources (\
             station_id, source_type, source_record_id, source_dataset, source_file, \
             source_url, source_license, retrieved_at, raw, row_hash, occurrence_count\
         ) VALUES (\
             $1, 'RRL', 'RRL/1', '1070', 'rrl.xlsx', 'https://example.test/rrl.xlsx', \
             'CC BY 4.0', now(), '{\"secret\": \"raw payload must not leak\"}'::jsonb, $2, 1\
         )",
    )
    .bind(station_id)
    .bind(ROW_HASH_SOURCE)
    .execute(&mut **tx)
    .await
    .expect("station source is inserted");
}

async fn insert_bbox_station(
    tx: &mut Transaction<'_, Postgres>,
    business_key: &str,
    station_name: &str,
    lat: f64,
    lon: f64,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO stations (\
             business_key, source_type, source_record_id, station_name, station_kind, \
             location, location_name, location_precision, status, first_seen_snapshot, \
             last_seen_snapshot, data_quality, occurrence_count, source_dataset, source_file, \
             source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, 'RRL', $1, $2, 'LINK', \
             ST_SetSRID(ST_MakePoint($4, $3), 4326)::geography, $2, 'EXACT', 'ACTIVE', \
             '2026-09-30', '2026-09-30', 'HIGH', 1, '1066', 'radiolink.xlsx', \
             'https://example.test/radiolink.xlsx', 'CC BY 4.0', now(), $5\
         ) RETURNING id",
    )
    .bind(business_key)
    .bind(station_name)
    .bind(lat)
    .bind(lon)
    .bind(format!("{business_key:0<64}"))
    .fetch_one(&mut **tx)
    .await
    .expect("bbox station is inserted")
}

async fn insert_history(
    tx: &mut Transaction<'_, Postgres>,
    station_id: Uuid,
    snapshot_date: &str,
    action: &str,
    diff: Value,
) {
    sqlx::query(
        "INSERT INTO station_history (station_id, snapshot_date, action, before, after, diff) \
         VALUES ($1, $2::date, $3::change_action, NULL, '{}'::jsonb, $4)",
    )
    .bind(station_id)
    .bind(snapshot_date)
    .bind(action)
    .bind(diff)
    .execute(&mut **tx)
    .await
    .expect("station history is inserted");
}

/// A minimal station row for the sort tests. All rows share the same snapshot
/// and differ only in the fields exercised by a sort.
struct SortStation<'a> {
    id: Uuid,
    name: Option<&'a str>,
    status: &'a str,
    source_type: &'a str,
    kind: &'a str,
    valid_to: Option<&'a str>,
}

async fn insert_sort_station(tx: &mut Transaction<'_, Postgres>, seed: SortStation<'_>) {
    sqlx::query(
        "INSERT INTO stations (\
             id, business_key, source_type, source_record_id, station_name, station_kind, \
             location_name, location_precision, status, valid_to, first_seen_snapshot, \
             last_seen_snapshot, data_quality, occurrence_count, source_dataset, source_file, \
             source_url, source_license, retrieved_at, row_hash\
         ) VALUES (\
             $1, $2, $3, $2, $4, $5, $4, 'UNKNOWN', $6::station_status, $7::date, \
             '2026-09-30', '2026-09-30', 'HIGH', 1, 'test', 'test.xlsx', \
             'https://example.test/test.xlsx', 'CC BY 4.0', now(), $8\
         )",
    )
    .bind(seed.id)
    .bind(format!("sort-{}", seed.id))
    .bind(seed.source_type)
    .bind(seed.name)
    .bind(seed.kind)
    .bind(seed.status)
    .bind(seed.valid_to)
    .bind(format!("{:<64}", seed.id))
    .execute(&mut **tx)
    .await
    .expect("sort station is inserted");
}

fn uuid(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

/// Seeds two stations with channels and provenance, then moves station alpha
/// to a newer snapshot so current and historical reads differ.
async fn seed_fixtures(pool: &PgPool) -> Fixtures {
    let operator_id: i32 = sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name) VALUES ('Operator A', 'operator a') \
         RETURNING id",
    )
    .fetch_one(pool)
    .await
    .expect("operator is inserted");

    let mut tx = begin_snapshot(pool, "2026-09-30").await;
    let alpha = insert_alpha(&mut tx, operator_id).await;
    let beta = insert_beta(&mut tx).await;
    insert_channel(
        &mut tx,
        alpha,
        ChannelSeed {
            channel_key: "chan-a",
            freq_tx_hz: 448_687_500,
            modulation: "FM",
            status: "ACTIVE",
            last_seen_snapshot: "2026-09-30",
            row_hash: ROW_HASH_A,
        },
    )
    .await;
    insert_channel(
        &mut tx,
        beta,
        ChannelSeed {
            channel_key: "chan-b",
            freq_tx_hz: 650_000_000,
            modulation: "OFDM",
            status: "ACTIVE",
            last_seen_snapshot: "2026-09-30",
            row_hash: ROW_HASH_B,
        },
    )
    .await;
    insert_source(&mut tx, alpha).await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(pool, "2026-10-05").await;
    sqlx::query(
        "UPDATE stations \
         SET station_name = 'Alpha FM Next', status = 'EXPIRED', last_seen_snapshot = '2026-10-05' \
         WHERE id = $1",
    )
    .bind(alpha)
    .execute(&mut *tx)
    .await
    .expect("alpha station is updated");
    sqlx::query(
        "UPDATE station_channels \
         SET status = 'EXPIRED', last_seen_snapshot = '2026-10-05' \
         WHERE station_id = $1 AND channel_key = 'chan-a'",
    )
    .bind(alpha)
    .execute(&mut *tx)
    .await
    .expect("alpha channel is updated");
    insert_channel(
        &mut tx,
        alpha,
        ChannelSeed {
            channel_key: "chan-c",
            freq_tx_hz: 449_000_000,
            modulation: "FM",
            status: "ACTIVE",
            last_seen_snapshot: "2026-10-05",
            row_hash: ROW_HASH_A,
        },
    )
    .await;
    insert_history(
        &mut tx,
        alpha,
        "2026-09-30",
        "CREATED",
        json!({"station_name": "Alpha FM"}),
    )
    .await;
    insert_history(
        &mut tx,
        alpha,
        "2026-10-05",
        "MODIFIED",
        json!({"status": "EXPIRED"}),
    )
    .await;
    insert_history(
        &mut tx,
        alpha,
        "2026-10-05",
        "MODIFIED",
        json!({"channel": "chan-c"}),
    )
    .await;
    tx.commit().await.expect("transaction commits");

    Fixtures { alpha, beta }
}

async fn get(app: &axum::Router, uri: &str, jar: &CookieJar, ip: &str) -> axum::response::Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

fn items(body: &Value) -> &Vec<Value> {
    body["items"].as_array().expect("items array")
}

fn item_names(body: &Value) -> Vec<String> {
    items(body)
        .iter()
        .map(|item| {
            item["station_name"]
                .as_str()
                .expect("station name")
                .to_string()
        })
        .collect()
}

fn item_ids(body: &Value) -> Vec<Uuid> {
    items(body)
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .expect("station id")
                .parse::<Uuid>()
                .expect("station id is a uuid")
        })
        .collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_routes_require_auth(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let jar = CookieJar::default();
    let missing = Uuid::new_v4();

    for uri in [
        "/api/v1/stations".to_string(),
        format!("/api/v1/stations/{missing}"),
        format!("/api/v1/stations/{missing}/history"),
    ] {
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
async fn station_list_supports_filters_bbox_and_pagination(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_LIST,
        "station-list-admin",
        "station list password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let response = get(&app, "/api/v1/stations", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    assert_eq!(item_names(&body), vec!["Alpha FM Next", "Beta TV"]);

    let alpha = &items(&body)[0];
    assert_eq!(alpha["id"], fixtures.alpha.to_string());
    assert_eq!(alpha["callsign"], "SP5ABC");
    assert_eq!(alpha["station_kind"], "FB");
    assert_eq!(alpha["network_type"], "FM");
    assert_eq!(alpha["source_type"], "RRL");
    assert_eq!(alpha["status"], "EXPIRED");
    assert_eq!(alpha["location_name"], "Warszawa");
    assert_eq!(alpha["location_precision"], "EXACT");
    assert_eq!(alpha["valid_to"], "2027-01-01");
    assert_eq!(alpha["data_quality"], "HIGH");
    let lat = alpha["location"]["lat"].as_f64().expect("latitude");
    let lon = alpha["location"]["lon"].as_f64().expect("longitude");
    assert!((lat - 52.2297).abs() < 1e-6, "lat={lat}");
    assert!((lon - 21.0122).abs() < 1e-6, "lon={lon}");

    // q matches station_name, callsign, and location_name case-insensitively.
    for (query, expected) in [
        ("q=alpha", vec!["Alpha FM Next"]),
        ("q=sp5abc", vec!["Alpha FM Next"]),
        ("q=Krak%C3%B3w", vec!["Beta TV"]),
        ("q=%25", vec![]),
    ] {
        let response = get(&app, &format!("/api/v1/stations?{query}"), &jar, IP_LIST).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        assert_eq!(item_names(&body), expected, "{query}");
        assert_eq!(body["total"], expected.len(), "{query}");
    }

    for (query, expected) in [
        ("kind=FB", vec!["Alpha FM Next"]),
        ("kind=BROADCAST", vec!["Beta TV"]),
        ("status=EXPIRED", vec!["Alpha FM Next"]),
        ("status=ACTIVE", vec!["Beta TV"]),
        ("source_type=RRL", vec!["Alpha FM Next"]),
        ("source_type=BROADCAST_TV", vec!["Beta TV"]),
        ("bbox=20.9,52.1,21.2,52.4", vec!["Alpha FM Next"]),
        ("bbox=0,0,1,1", vec![]),
    ] {
        let response = get(&app, &format!("/api/v1/stations?{query}"), &jar, IP_LIST).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        assert_eq!(item_names(&body), expected, "{query}");
        assert_eq!(body["total"], expected.len(), "{query}");
    }

    let response = get(&app, "/api/v1/stations?limit=1&offset=1", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(body["limit"], 1);
    assert_eq!(body["offset"], 1);
    assert_eq!(item_names(&body), vec!["Beta TV"]);

    let response = get(&app, "/api/v1/stations?limit=500", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["limit"], 200);

    // as_of reads the latest state row at or before the date.
    let response = get(&app, "/api/v1/stations?as_of=2026-09-30", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(item_names(&body), vec!["Alpha FM", "Beta TV"]);
    assert_eq!(items(&body)[0]["status"], "ACTIVE");
    assert_eq!(items(&body)[0]["id"], fixtures.alpha.to_string());

    let response = get(&app, "/api/v1/stations?as_of=2026-09-29", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 0);
    assert!(items(&body).is_empty());

    // Historical bbox filters use the same planar geometry predicate and still
    // include in-box stations while excluding points outside the box.
    for (query, expected) in [
        (
            "as_of=2026-09-30&bbox=20.9,52.1,21.2,52.4",
            vec!["Alpha FM"],
        ),
        (
            "as_of=2026-10-05&bbox=20.9,52.1,21.2,52.4",
            vec!["Alpha FM Next"],
        ),
        ("as_of=2026-09-30&bbox=0,0,1,1", vec![]),
    ] {
        let response = get(&app, &format!("/api/v1/stations?{query}"), &jar, IP_LIST).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        assert_eq!(item_names(&body), expected, "{query}");
        assert_eq!(body["total"], expected.len(), "{query}");
    }

    // Wide bboxes keep planar semantics. A geography envelope would exclude
    // Warsaw for the wide longitude box and raise an antipodal error for the
    // 180-degree latitude span.
    for (query, expected) in [
        ("bbox=-170,52.0,170,52.5", vec!["Alpha FM Next"]),
        ("as_of=2026-09-30&bbox=-170,52.0,170,52.5", vec!["Alpha FM"]),
        ("bbox=20.9,-90,21.2,90", vec!["Alpha FM Next"]),
        ("as_of=2026-09-30&bbox=20.9,-90,21.2,90", vec!["Alpha FM"]),
    ] {
        let response = get(&app, &format!("/api/v1/stations?{query}"), &jar, IP_LIST).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        assert_eq!(item_names(&body), expected, "{query}");
        assert_eq!(body["total"], expected.len(), "{query}");
    }

    for (query, status, code) in [
        (
            "as_of=2025-12-31",
            StatusCode::UNPROCESSABLE_ENTITY,
            "unprocessable",
        ),
        ("as_of=not-a-date", StatusCode::BAD_REQUEST, "bad_request"),
        ("as_of=2026-13-01", StatusCode::BAD_REQUEST, "bad_request"),
        ("bbox=1,2,3", StatusCode::BAD_REQUEST, "bad_request"),
        ("bbox=20,52,19,53", StatusCode::BAD_REQUEST, "bad_request"),
        ("bbox=0,100,1,101", StatusCode::BAD_REQUEST, "bad_request"),
        ("bbox=-181,0,0,1", StatusCode::BAD_REQUEST, "bad_request"),
        ("bbox=a,b,c,d", StatusCode::BAD_REQUEST, "bad_request"),
    ] {
        let response = get(&app, &format!("/api/v1/stations?{query}"), &jar, IP_LIST).await;
        assert_eq!(response.status(), status, "{query}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], code, "{query}: {body}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_list_sorts_polish_names_with_icu_collation(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORT_NAMES,
        "station-sort-names-admin",
        "station sort names password",
    )
    .await;

    // Polish alphabet order. Ł after L and Ż after Z are the cases the
    // cluster's en_US.utf8 collation gets wrong (Łódź sorts before Lublin
    // under libc); Ą/Ć/Ę/Ś sit after their base letters.
    let ordered_names = [
        "A", "Ą", "C", "Ć", "E", "Ę", "L", "Lublin", "Ł", "Łódź", "S", "Ś", "Z", "Ź", "Ż",
    ];
    let ordered_ids: Vec<Uuid> = (0..ordered_names.len())
        .map(|index| uuid(1_000 + index as u128))
        .collect();

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    // Insert in reverse so the physical order cannot mask a missing ORDER BY.
    for (name, id) in ordered_names.iter().zip(&ordered_ids).rev() {
        insert_sort_station(
            &mut tx,
            SortStation {
                id: *id,
                name: Some(*name),
                status: "ACTIVE",
                source_type: "RRL",
                kind: "FB",
                valid_to: None,
            },
        )
        .await;
    }
    let unnamed = uuid(2_000);
    insert_sort_station(
        &mut tx,
        SortStation {
            id: unnamed,
            name: None,
            status: "ACTIVE",
            source_type: "RRL",
            kind: "FB",
            valid_to: None,
        },
    )
    .await;
    tx.commit().await.expect("transaction commits");

    let mut ascending = ordered_ids.clone();
    ascending.push(unnamed);
    let mut descending = ordered_ids.clone();
    descending.reverse();
    // NULLS LAST for both directions.
    descending.push(unnamed);

    let uri = |query: &str, as_of: bool| {
        let mut uri = String::from("/api/v1/stations");
        if as_of {
            uri.push_str("?as_of=2026-09-30");
            if !query.is_empty() {
                uri.push('&');
                uri.push_str(query);
            }
        } else if !query.is_empty() {
            uri.push('?');
            uri.push_str(query);
        }
        uri
    };

    for (query, expected) in [
        ("sort=name", ascending.as_slice()),
        ("sort=name_desc", descending.as_slice()),
        // An absent or empty sort keeps the default name ordering.
        ("", ascending.as_slice()),
        ("sort=", ascending.as_slice()),
    ] {
        for as_of in [false, true] {
            let uri = uri(query, as_of);
            let response = get(&app, &uri, &jar, IP_SORT_NAMES).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            let body = body_json(response).await;
            assert_eq!(body["total"], 16, "{uri}");
            assert_eq!(
                item_ids(&body).as_slice(),
                expected,
                "{uri} must use the Polish ICU ordering"
            );
            assert!(
                items(&body).last().expect("last item")["station_name"].is_null(),
                "{uri} must sort unnamed stations last"
            );
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_list_sorts_by_each_metadata_field(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORT_FIELDS,
        "station-sort-fields-admin",
        "station sort fields password",
    )
    .await;

    let alpha = uuid(3_001);
    let bravo = uuid(3_002);
    let charlie = uuid(3_003);
    let delta = uuid(3_004);

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    // Insert out of every sort order; ids are unique so the tie-breaker is
    // deterministic for equal primary keys.
    for seed in [
        SortStation {
            id: charlie,
            name: Some("Charlie"),
            status: "EXPIRED",
            source_type: "BROADCAST_TV",
            kind: "BROADCAST",
            valid_to: Some("2026-06-30"),
        },
        SortStation {
            id: alpha,
            name: Some("Alpha"),
            status: "ACTIVE",
            source_type: "RRL",
            kind: "FB",
            valid_to: Some("2027-01-01"),
        },
        SortStation {
            id: delta,
            name: Some("Delta"),
            status: "CONFIRMED_DEAD",
            source_type: "RRL",
            kind: "FB",
            valid_to: None,
        },
        SortStation {
            id: bravo,
            name: Some("Bravo"),
            status: "ACTIVE",
            source_type: "RRL",
            kind: "LINK",
            valid_to: Some("2026-12-31"),
        },
    ] {
        insert_sort_station(&mut tx, seed).await;
    }
    tx.commit().await.expect("transaction commits");

    // status uses the station_status enum order (ACTIVE, EXPIRED,
    // CONFIRMED_DEAD), not the alphabetical label order.
    let cases = [
        ("status", vec![alpha, bravo, charlie, delta]),
        ("source_type", vec![charlie, alpha, bravo, delta]),
        ("kind", vec![charlie, alpha, delta, bravo]),
        ("valid_to", vec![charlie, bravo, alpha, delta]),
        ("name", vec![alpha, bravo, charlie, delta]),
        ("name_desc", vec![delta, charlie, bravo, alpha]),
    ];

    for (sort, expected) in cases {
        for as_of in [false, true] {
            let uri = if as_of {
                format!("/api/v1/stations?as_of=2026-09-30&sort={sort}")
            } else {
                format!("/api/v1/stations?sort={sort}")
            };
            let response = get(&app, &uri, &jar, IP_SORT_FIELDS).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            let body = body_json(response).await;
            assert_eq!(body["total"], 4, "{uri}");
            assert_eq!(item_ids(&body), expected, "{uri}");
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_list_paginates_duplicate_names_without_gaps_or_repeats(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORT_PAGES,
        "station-sort-pages-admin",
        "station sort pages password",
    )
    .await;

    const DUPLICATE: &str = "Stacja Duplikat";
    let inserted_ids = [
        uuid(5_003),
        uuid(5_001),
        uuid(5_005),
        uuid(5_002),
        uuid(5_004),
    ];

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    for id in inserted_ids {
        insert_sort_station(
            &mut tx,
            SortStation {
                id,
                name: Some(DUPLICATE),
                status: "ACTIVE",
                source_type: "RRL",
                kind: "FB",
                valid_to: None,
            },
        )
        .await;
    }
    tx.commit().await.expect("transaction commits");

    let mut ascending = inserted_ids.to_vec();
    ascending.sort();
    let mut descending = ascending.clone();
    descending.reverse();

    for (sort, expected) in [
        ("name", ascending.as_slice()),
        ("name_desc", descending.as_slice()),
    ] {
        for as_of in [false, true] {
            let mut paged = Vec::new();
            for offset in [0, 2, 4] {
                let uri = if as_of {
                    format!("/api/v1/stations?as_of=2026-09-30&sort={sort}&limit=2&offset={offset}")
                } else {
                    format!("/api/v1/stations?sort={sort}&limit=2&offset={offset}")
                };
                let response = get(&app, &uri, &jar, IP_SORT_PAGES).await;
                assert_eq!(response.status(), StatusCode::OK, "{uri}");
                let body = body_json(response).await;
                assert_eq!(body["total"], 5, "{uri}");
                let page = item_ids(&body);
                assert_eq!(page.len(), if offset == 4 { 1 } else { 2 }, "{uri}");
                paged.extend(page);
            }

            assert_eq!(
                paged.as_slice(),
                expected,
                "sort={sort} as_of={as_of} must page every row exactly once"
            );
        }
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_list_rejects_unknown_sort(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SORT_INVALID,
        "station-sort-invalid-admin",
        "station sort invalid password",
    )
    .await;

    for sort in [
        "id",
        "status_desc",
        "name_desc,status",
        "NAME",
        "valid_to.asc",
    ] {
        let uri = format!("/api/v1/stations?sort={sort}");
        let response = get(&app, &uri, &jar, IP_SORT_INVALID).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        let body = body_json(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{uri}");
        assert_eq!(
            body["error"]["message"],
            "sort must be one of name, name_desc, status, source_type, kind, valid_to",
            "{uri}"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn bbox_uses_planar_high_latitude_corners(pool: PgPool) {
    // A box from lat 60 to 75 at lon 10-40 is planar below its top edge.
    // PostGIS geography envelopes bow north to about lat 75.45 at the
    // midpoint, so the 75.4 station is outside the planar box but inside the
    // geodesic bulge; the 75.5 station is outside both and is retained as a
    // boundary control.
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_BBOX,
        "station-bbox-admin",
        "station bbox password",
    )
    .await;

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    insert_bbox_station(&mut tx, "bbox-boundary", "Bulge Boundary", 75.5, 25.0).await;
    insert_bbox_station(&mut tx, "bbox-outside", "Geodesic Bulge Link", 75.4, 25.0).await;
    insert_bbox_station(&mut tx, "bbox-control", "Planar Control", 74.0, 25.0).await;
    tx.commit().await.expect("transaction commits");

    for query in ["bbox=10,60,40,75", "as_of=2026-09-30&bbox=10,60,40,75"] {
        let response = get(&app, &format!("/api/v1/stations?{query}"), &jar, IP_BBOX).await;
        assert_eq!(response.status(), StatusCode::OK, "{query}");
        let body = body_json(response).await;
        assert_eq!(item_names(&body), vec!["Planar Control"], "{query}");
        assert_eq!(body["total"], 1, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_detail_returns_channels_and_source_metadata_without_raw(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_DETAIL,
        "station-detail-admin",
        "station detail password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let response = get(
        &app,
        &format!("/api/v1/stations/{}", fixtures.alpha),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;

    assert_eq!(body["id"], fixtures.alpha.to_string());
    assert_eq!(body["station_name"], "Alpha FM Next");
    assert_eq!(body["status"], "EXPIRED");
    assert_eq!(body["permit_number"], "RRL/1/2020");
    assert_eq!(body["permit_status"], "ACTIVE");
    assert_eq!(body["operator_name"], "Operator A");
    assert_eq!(body["teryt_code"], "146501");
    assert_eq!(body["coverage_radius_km"], 5.0);
    assert!(body["point_b_location"].is_null());
    assert_eq!(body["first_seen_snapshot"], "2026-09-01");
    assert_eq!(body["last_seen_snapshot"], "2026-10-05");
    assert_eq!(body["location_name"], "Warszawa");

    let channels = body["channels"].as_array().expect("channels array");
    assert_eq!(channels.len(), 2, "current channels: {channels:?}");
    assert_eq!(channels[0]["channel_key"], "chan-a");
    assert_eq!(channels[0]["freq_tx_hz"], 448_687_500);
    assert_eq!(channels[0]["freq_rx_hz"], 448_687_500);
    assert_eq!(channels[0]["bandwidth_hz"], 12_500);
    assert_eq!(channels[0]["emission_code"], "11K0F3E");
    assert_eq!(channels[0]["modulation"], "FM");
    assert_eq!(channels[0]["is_digital"], false);
    assert_eq!(channels[0]["erp_dbw"], 10.0);
    assert_eq!(channels[0]["erp_watts"], 10.0);
    assert!(channels[0]["eirp_dbm"].is_null());
    assert_eq!(channels[0]["antenna_height_agl"], 30.0);
    assert_eq!(channels[0]["azimuth_deg"], 90.0);
    assert!(channels[0]["elevation_deg"].is_null());
    assert_eq!(channels[0]["antenna_gain_db"], 3.0);
    assert_eq!(channels[0]["polarization"], "V");
    assert_eq!(channels[0]["channel_role"], "TX");
    assert_eq!(channels[0]["status"], "EXPIRED");
    assert_eq!(channels[0]["valid_from"], "2026-01-01");
    assert_eq!(channels[0]["valid_to"], "2027-01-01");
    assert_eq!(channels[1]["channel_key"], "chan-c");
    assert_eq!(channels[1]["status"], "ACTIVE");

    let sources = body["sources"].as_array().expect("sources array");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["source_type"], "RRL");
    assert_eq!(sources[0]["source_record_id"], "RRL/1");
    assert_eq!(sources[0]["source_dataset"], "1070");
    assert_eq!(sources[0]["source_file"], "rrl.xlsx");
    assert_eq!(sources[0]["source_url"], "https://example.test/rrl.xlsx");
    assert_eq!(sources[0]["source_license"], "CC BY 4.0");
    assert!(sources[0]["retrieved_at"].is_string());

    let serialized = body.to_string();
    assert!(
        !serialized.contains("raw"),
        "station detail must never expose provenance raw data: {serialized}"
    );
    assert!(
        !serialized.contains("raw payload must not leak"),
        "provenance raw contents leaked: {serialized}"
    );

    let missing = Uuid::new_v4();
    let response = get(
        &app,
        &format!("/api/v1/stations/{missing}"),
        &jar,
        IP_DETAIL,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_detail_returns_historical_source_provenance(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_SOURCE_HISTORY,
        "station-source-history-admin",
        "station source history password",
    )
    .await;

    // Keep the station state available from 2026-01-01 so an early as_of can
    // still resolve the detail while having no source history yet.
    let operator_id: i32 = sqlx::query_scalar(
        "INSERT INTO operators (name, normalized_name) VALUES ('Operator A', 'operator a') \
         RETURNING id",
    )
    .fetch_one(&state.db)
    .await
    .expect("operator is inserted");

    let mut tx = begin_snapshot(&state.db, "2026-01-01").await;
    let alpha = insert_alpha(&mut tx, operator_id).await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-09-30").await;
    insert_source(&mut tx, alpha).await;
    tx.commit().await.expect("transaction commits");

    let mut tx = begin_snapshot(&state.db, "2026-10-05").await;
    sqlx::query(
        "UPDATE station_sources \
         SET source_url = 'https://example.test/rrl-new.xlsx', \
             source_license = 'CC BY-SA 4.0' \
         WHERE station_id = $1",
    )
    .bind(alpha)
    .execute(&mut *tx)
    .await
    .expect("source is updated");
    tx.commit().await.expect("transaction commits");

    let detail = |as_of: &'static str| {
        let app = app.clone();
        let jar = jar.clone();
        async move {
            let response = get(
                &app,
                &format!("/api/v1/stations/{alpha}?as_of={as_of}"),
                &jar,
                IP_SOURCE_HISTORY,
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "as_of={as_of}");
            body_json(response).await
        }
    };

    let old = detail("2026-09-30").await;
    let sources = old["sources"].as_array().expect("sources array");
    assert_eq!(sources.len(), 1, "as_of=2026-09-30: {old}");
    assert_eq!(sources[0]["source_url"], "https://example.test/rrl.xlsx");
    assert_eq!(sources[0]["source_license"], "CC BY 4.0");

    let new = detail("2026-10-05").await;
    let sources = new["sources"].as_array().expect("sources array");
    assert_eq!(sources.len(), 1, "as_of=2026-10-05: {new}");
    assert_eq!(
        sources[0]["source_url"],
        "https://example.test/rrl-new.xlsx"
    );
    assert_eq!(sources[0]["source_license"], "CC BY-SA 4.0");

    let response = get(
        &app,
        &format!("/api/v1/stations/{alpha}"),
        &jar,
        IP_SOURCE_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let current = body_json(response).await;
    let sources = current["sources"].as_array().expect("sources array");
    assert_eq!(
        sources.len(),
        1,
        "current detail must return the latest provenance: {current}"
    );
    assert_eq!(
        sources[0]["source_url"],
        "https://example.test/rrl-new.xlsx"
    );
    assert_eq!(sources[0]["source_license"], "CC BY-SA 4.0");

    let early = detail("2026-01-01").await;
    assert_eq!(
        early["sources"].as_array().expect("sources array").len(),
        0,
        "a snapshot before the backfill returns an empty source list: {early}"
    );

    let serialized = old.to_string();
    assert!(
        !serialized.contains("raw"),
        "historical provenance must never expose raw data: {serialized}"
    );
    assert!(
        !serialized.contains("raw payload must not leak"),
        "historical provenance raw contents leaked: {serialized}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn historical_reads_use_latest_state_not_after_as_of(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "station-history-admin",
        "station history password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let response = get(
        &app,
        &format!("/api/v1/stations/{}?as_of=2026-09-30", fixtures.alpha),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["id"], fixtures.alpha.to_string());
    assert_eq!(body["station_name"], "Alpha FM");
    assert_eq!(body["status"], "ACTIVE");
    assert_eq!(body["last_seen_snapshot"], "2026-09-30");
    assert_eq!(body["location_name"], "Warszawa");
    let channels = body["channels"].as_array().expect("channels array");
    assert_eq!(
        channels.len(),
        1,
        "only the channel set as of the date is returned: {channels:?}"
    );
    assert_eq!(channels[0]["channel_key"], "chan-a");
    assert_eq!(channels[0]["status"], "ACTIVE");
    let sources = body["sources"].as_array().expect("sources array");
    assert_eq!(
        sources.len(),
        1,
        "source provenance is read at the as_of snapshot"
    );

    let response = get(
        &app,
        &format!("/api/v1/stations/{}?as_of=2026-10-05", fixtures.alpha),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["station_name"], "Alpha FM Next");
    assert_eq!(body["status"], "EXPIRED");
    assert_eq!(body["channels"].as_array().expect("channels").len(), 2);

    // No state exists at or before this date, so the historical view is absent
    // even though the live station exists.
    let response = get(
        &app,
        &format!("/api/v1/stations/{}?as_of=2026-09-29", fixtures.alpha),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let response = get(
        &app,
        &format!("/api/v1/stations/{}?as_of=2025-12-31", fixtures.beta),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "unprocessable");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn station_history_is_newest_first_and_paginated(pool: PgPool) {
    let state = state(pool);
    let app = app(state.clone());
    let (jar, _) = login_as_admin(
        &state.db,
        &state,
        &app,
        IP_HISTORY,
        "station-changes-admin",
        "station changes password",
    )
    .await;
    let fixtures = seed_fixtures(&state.db).await;

    let response = get(
        &app,
        &format!("/api/v1/stations/{}/history", fixtures.alpha),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 50);
    assert_eq!(body["offset"], 0);
    let entries = items(&body);
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry["snapshot_date"].as_str().expect("date"))
            .collect::<Vec<_>>(),
        vec!["2026-10-05", "2026-10-05", "2026-09-30"],
        "history must be newest-first by (snapshot_date DESC, id DESC)"
    );
    assert_eq!(entries[0]["action"], "MODIFIED");
    assert_eq!(entries[0]["diff"], json!({"channel": "chan-c"}));
    assert_eq!(entries[1]["action"], "MODIFIED");
    assert_eq!(entries[1]["diff"], json!({"status": "EXPIRED"}));
    assert_eq!(entries[2]["action"], "CREATED");
    assert_eq!(entries[2]["diff"], json!({"station_name": "Alpha FM"}));
    let ids: Vec<i64> = entries
        .iter()
        .map(|entry| entry["id"].as_i64().expect("history id"))
        .collect();
    assert!(ids[0] > ids[1], "same-date rows use id DESC: {ids:?}");
    assert!(ids[1] > ids[2], "same-date rows use id DESC: {ids:?}");
    assert!(entries[0]["created_at"].is_string());

    let response = get(
        &app,
        &format!(
            "/api/v1/stations/{}/history?limit=2&offset=0",
            fixtures.alpha
        ),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 3);
    assert_eq!(body["limit"], 2);
    assert_eq!(items(&body).len(), 2);
    assert_eq!(items(&body)[0]["diff"], json!({"channel": "chan-c"}));

    let response = get(
        &app,
        &format!(
            "/api/v1/stations/{}/history?limit=2&offset=2",
            fixtures.alpha
        ),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["offset"], 2);
    let entries = items(&body);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["action"], "CREATED");

    let response = get(
        &app,
        &format!("/api/v1/stations/{}/history", fixtures.beta),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["total"], 0);
    assert!(items(&body).is_empty());

    let missing = Uuid::new_v4();
    let response = get(
        &app,
        &format!("/api/v1/stations/{missing}/history"),
        &jar,
        IP_HISTORY,
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert_eq!(body["error"]["code"], "not_found");
}
