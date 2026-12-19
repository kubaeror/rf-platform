//! End-to-end EMODnet Seabed Habitats worker tests against a loopback WFS mock
//! and PostGIS. The live `ows.emodnet-seabedhabitats.eu` host is never
//! contacted, and the HELCOM layer is never requested.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test emodnet_habitats_run -- --ignored`

use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::sources::emodnet_habitats;
use worker_runtime::{WorkerSource, run_once};

const TYPE_NAME: &str = "emodnet_view:eusm2025_eunis2019_800";

#[derive(Clone)]
struct LayerReply {
    features: Vec<Value>,
    page_size: Option<usize>,
    status: Option<&'static str>,
    raw_body: Option<Vec<u8>>,
    crs: Option<&'static str>,
    number_matched: Option<u64>,
}

impl LayerReply {
    fn features(features: Vec<Value>) -> Self {
        Self {
            features,
            page_size: None,
            status: None,
            raw_body: None,
            crs: None,
            number_matched: None,
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status: Some(status),
            ..Self::features(Vec::new())
        }
    }
}

struct MockWfs {
    base_url: String,
    reply: Arc<Mutex<LayerReply>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockWfs {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockWfs {
    async fn start(reply: LayerReply) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let reply = Arc::new(Mutex::new(reply));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shared_reply = reply.clone();
        let captured = requests.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let shared_reply = shared_reply.clone();
                let captured = captured.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().await.push(request.clone());

                    let response = reply_for(&shared_reply, &request).await;
                    let content_type = if response.raw_body.is_some() {
                        "text/html"
                    } else {
                        "application/json"
                    };
                    let head = format!(
                        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        response.status.unwrap_or("200 OK"),
                        content_type,
                        response.body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&response.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            reply,
            requests,
            task,
        }
    }

    async fn set_reply(&self, reply: LayerReply) {
        *self.reply.lock().await = reply;
    }

    async fn requests(&self) -> Vec<String> {
        self.requests.lock().await.clone()
    }
}

struct Reply {
    status: Option<&'static str>,
    body: Vec<u8>,
    raw_body: Option<Vec<u8>>,
}

async fn reply_for(reply: &Mutex<LayerReply>, request: &str) -> Reply {
    let type_name = query_param(request, "typeName");
    if type_name.as_deref() != Some(TYPE_NAME) {
        // The HELCOM layer and any other layer must never be fetched.
        return Reply {
            status: Some("404 Not Found"),
            body: Vec::new(),
            raw_body: None,
        };
    }
    let config = reply.lock().await.clone();
    if let Some(status) = config.status {
        return Reply {
            status: Some(status),
            body: Vec::new(),
            raw_body: None,
        };
    }
    if let Some(raw_body) = config.raw_body {
        return Reply {
            status: None,
            body: raw_body.clone(),
            raw_body: Some(raw_body),
        };
    }

    let start_index = query_param(request, "startIndex")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let page_size = config.page_size.unwrap_or_else(|| {
        query_param(request, "count")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(500)
    });
    let end = start_index
        .saturating_add(page_size)
        .min(config.features.len());
    let page = if start_index >= config.features.len() {
        Vec::new()
    } else {
        config.features[start_index..end].to_vec()
    };
    let matched = config
        .number_matched
        .unwrap_or(config.features.len() as u64);
    let body = serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": page,
        "numberMatched": matched,
        "numberReturned": page.len(),
        "crs": {
            "type": "name",
            "properties": {
                "name": config
                    .crs
                    .unwrap_or("urn:ogc:def:crs:EPSG::4326"),
            },
        },
    }))
    .unwrap();
    Reply {
        status: None,
        body,
        raw_body: None,
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                decoded.push((high * 16 + low) as u8);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn query_param(request: &str, key: &str) -> Option<String> {
    let target = request.lines().next()?.split_whitespace().nth(1)?;
    let query = target.split_once('?')?.1;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name) == key {
            return Some(percent_decode(value));
        }
    }
    None
}

fn header_value(request: &str, name: &str) -> Option<String> {
    request.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

fn habitat_polygon(index: usize) -> Value {
    let offset = (index % 100) as f64 * 0.001;
    let ring = json!([
        [17.0 + offset, 54.0],
        [17.01 + offset, 54.0],
        [17.01 + offset, 54.01],
        [17.0 + offset, 54.0]
    ]);
    if index == 0 {
        json!({"type": "Polygon", "coordinates": [ring]})
    } else {
        json!({"type": "MultiPolygon", "coordinates": [[ring]]})
    }
}

fn habitat_feature(index: usize) -> Value {
    let (code, description, level2, biozone) = if index.is_multiple_of(2) {
        (
            "MB33",
            "MB33: Baltic infralittoral coarse sediment",
            "MB3: Infralittoral coarse sediment",
            "Infralittoral",
        )
    } else {
        (
            "MC33",
            "MC33: Baltic circalittoral coarse sediment",
            "MC3: Circalittoral coarse sediment",
            "Shallow circalittoral",
        )
    };
    json!({
        "type": "Feature",
        "id": format!("eusm2025_eunis2019_800.{}", 2_000_000 + index),
        "geometry": habitat_polygon(index),
        "properties": {
            "oxygen": " ",
            "salinity": "Mesohaline",
            "energy": "High energy",
            "biozone": biozone,
            "substrate": "Coarse substrate",
            "eunis2019c": code,
            "eunis2019d": description,
            "all2019d": description,
            "all2019dl2": level2,
        },
    })
}

fn habitats(count: usize) -> Vec<Value> {
    (0..count).map(habitat_feature).collect()
}

async fn configure_source(pool: &PgPool, base_url: &str, refresh_interval_secs: i32) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = $2, daily_budget = 4
         WHERE key = 'EMODNET_HABITATS'",
    )
    .bind(format!("{base_url}/geoserver/emodnet_view/wfs"))
    .bind(refresh_interval_secs)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "the EMODNET_HABITATS source row must exist");
}

async fn run_habitats(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::EmodnetHabitats).await
}

async fn row_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM external_seabed_habitats")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (
        bool,
        String,
        String,
        i32,
        i32,
        i32,
        String,
        String,
        String,
        String,
    ) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                daily_budget, stale_after_secs, category, license, attribution,
                data_freshness
         FROM source_catalog WHERE key = 'EMODNET_HABITATS'",
    )
    .fetch_one(&pool)
    .await
    .expect("EMODNET_HABITATS source row");
    assert!(source.0, "EMODNET_HABITATS is enabled");
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(
        source.3, 3_600,
        "the shared fetch-budget min interval allows an hourly retry"
    );
    assert_eq!(source.4, 4, "daily fetch budget");
    assert_eq!(source.5, 31_536_000, "365-day stale window");
    assert_eq!(source.6, "MARITIME");
    assert_eq!(source.7, "CC BY 4.0");
    assert_eq!(source.8, emodnet_habitats::ATTRIBUTION);
    assert!(source.8.contains("CC-BY 4.0"));
    assert_eq!(source.9, "QUARTERLY");

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'emodnet-seabed-habitats'",
    )
    .fetch_one(&pool)
    .await
    .expect("emodnet-seabed-habitats worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "7776000s", "the worker loop stays quarterly");
    assert_eq!(
        worker.3,
        "https://ows.emodnet-seabedhabitats.eu/geoserver/emodnet_view/wfs"
    );
    assert!(worker.4);
    assert!(!worker.5, "EMODnet habitats needs no secrets");

    let freshness: String = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'EMODNET_HABITATS'",
    )
    .fetch_one(&pool)
    .await
    .expect("EMODNET_HABITATS freshness row");
    assert_eq!(freshness, "QUARTERLY");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_410_habitats_with_eunis_fields_and_provenance(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_habitats(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 410);
    assert_eq!(stats.changed, 410);
    assert!(!stats.skipped);

    let rows: Vec<(String, String, String, i32, bool, String, String)> = sqlx::query_as(
        "SELECT source, dataset_version, external_id, ST_SRID(geom),
                ST_IsValid(geom), GeometryType(geom), confidence
         FROM external_seabed_habitats ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 410);
    for row in &rows {
        assert_eq!(row.0, "EMODNET_HABITATS");
        assert_eq!(row.1, "EUSeaMap_2025");
        assert!(
            row.2.starts_with("EUSeaMap_2025:eusm2025_eunis2019_800."),
            "unexpected id {}",
            row.2
        );
        assert_eq!(row.3, 4326, "{} is stored in EPSG:4326", row.2);
        assert!(row.4, "{} geometry is valid", row.2);
        assert_eq!(
            row.5, "MULTIPOLYGON",
            "{} is forced to the MultiPolygon column type",
            row.2
        );
        assert_eq!(row.6, "MEDIUM", "a modelled product is never HIGH");
    }

    let fields: (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT eunis2019_code, eunis2019_description, eunis_level2,
                substrate, biozone, energy_class, salinity, oxygen, msfd_bbht
         FROM external_seabed_habitats
         WHERE external_id = 'EUSeaMap_2025:eusm2025_eunis2019_800.2000000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fields.0, "MB33");
    assert_eq!(fields.1, "MB33: Baltic infralittoral coarse sediment");
    assert_eq!(fields.2, "MB3: Infralittoral coarse sediment");
    assert_eq!(fields.3, "Coarse substrate");
    assert_eq!(fields.4, "Infralittoral");
    assert_eq!(fields.5, "High energy");
    assert_eq!(fields.6, "Mesohaline");
    assert_eq!(fields.7, None, "whitespace-only oxygen is stored as NULL");
    assert_eq!(fields.8, None);

    let codes: (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE eunis2019_code = 'MB33'),
                count(*) FILTER (WHERE eunis2019_code = 'MC33')
         FROM external_seabed_habitats",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(codes, (205, 205));

    let (license, attribution, source_url): (String, String, String) = sqlx::query_as(
        "SELECT license, attribution, source_url
         FROM external_seabed_habitats LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(license, "CC BY 4.0");
    assert_eq!(attribution, emodnet_habitats::ATTRIBUTION);
    assert!(source_url.starts_with(&mock.base_url));

    let cache: Vec<(String, i64)> = sqlx::query_as(
        "SELECT request_key, length(content_sha256)::bigint
         FROM fetch_cache WHERE source_key = 'EMODNET_HABITATS'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache,
        vec![(
            "emodnet_habitats:wfs:eusm2025_eunis2019_800:pl:bbox:page:0".to_string(),
            64
        )]
    );

    let (last_success, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness
         WHERE source_key = 'EMODNET_HABITATS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());
    assert!(last_error.is_none());

    let (heartbeat, run_status): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                 WHERE worker = 'emodnet-seabed-habitats'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'emodnet-seabed-habitats' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
    assert_eq!(run_status, "OK");

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1, "410 habitats fit in one count=500 page");
    let request = &requests[0];
    assert_eq!(query_param(request, "typeName").as_deref(), Some(TYPE_NAME));
    assert_ne!(
        query_param(request, "typeName").as_deref(),
        Some(emodnet_habitats::HELCOM_LAYER),
        "the broken HELCOM layer is never requested"
    );
    assert_eq!(
        query_param(request, "bbox").as_deref(),
        Some("14.2,53.8,19.0,54.9,EPSG:4326")
    );
    assert_eq!(
        query_param(request, "srsName").as_deref(),
        Some("EPSG:4326")
    );
    assert_eq!(query_param(request, "count").as_deref(), Some("500"));
    assert_eq!(query_param(request, "startIndex").as_deref(), Some("0"));
    assert_eq!(
        query_param(request, "request").as_deref(),
        Some("GetFeature")
    );
    assert_eq!(
        query_param(request, "outputFormat").as_deref(),
        Some("application/json")
    );
    assert_eq!(
        header_value(request, "Accept").as_deref(),
        Some("application/json")
    );
    assert!(
        header_value(request, "User-Agent")
            .as_deref()
            .is_some_and(|value| value.starts_with("rf-platform-emodnet-habitats")),
        "the worker identifies itself"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pagination_fetches_all_four_hundred_and_ten_habitats(pool: PgPool) {
    let mock = MockWfs::start(LayerReply {
        page_size: Some(100),
        ..LayerReply::features(habitats(410))
    })
    .await;
    configure_source(&pool, &mock.base_url, 0).await;
    sqlx::query("UPDATE source_catalog SET daily_budget = 10 WHERE key = 'EMODNET_HABITATS'")
        .execute(&pool)
        .await
        .unwrap();

    let stats = run_habitats(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 410);
    assert_eq!(stats.changed, 410);
    assert_eq!(row_count(&pool).await, 410);

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 5, "one hundred habitats per page");
    let starts: Vec<String> = requests
        .iter()
        .map(|request| query_param(request, "startIndex").unwrap())
        .collect();
    assert_eq!(starts, ["0", "100", "200", "300", "400"]);
    for request in &requests {
        assert_eq!(query_param(request, "count").as_deref(), Some("500"));
        assert_eq!(query_param(request, "typeName").as_deref(), Some(TYPE_NAME));
        assert!(
            !query_param(request, "typeName")
                .unwrap_or_default()
                .contains("helcom"),
            "the HELCOM layer is never requested"
        );
    }
    let distinct: i64 =
        sqlx::query_scalar("SELECT count(DISTINCT external_id) FROM external_seabed_habitats")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(distinct, 410, "pagination is lossless");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn null_geometry_is_skipped_and_an_all_null_layer_fails(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_habitats(&pool).await.unwrap().unwrap();

    let mut partly_null = habitats(410);
    for feature in partly_null.iter_mut().take(10) {
        feature["geometry"] = Value::Null;
    }
    mock.set_reply(LayerReply::features(partly_null)).await;
    let stats = run_habitats(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 410, "all returned features are counted");
    assert_eq!(stats.changed, 400, "only valid polygons are stored");
    assert_eq!(row_count(&pool).await, 400);

    let before: (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT count(*), max(fetched_at) FROM external_seabed_habitats")
            .fetch_one(&pool)
            .await
            .unwrap();

    // This is exactly the broken HELCOM shape: every feature has null geometry.
    let all_null: Vec<Value> = habitats(410)
        .into_iter()
        .map(|mut feature| {
            feature["geometry"] = Value::Null;
            feature
        })
        .collect();
    mock.set_reply(LayerReply::features(all_null)).await;
    let error = run_habitats(&pool)
        .await
        .expect_err("a layer with no usable geometry must fail");
    let text = format!("{error:#}");
    assert!(
        text.contains("usable polygon") && text.contains("at least 300"),
        "unexpected error: {text}"
    );

    let after: (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT count(*), max(fetched_at) FROM external_seabed_habitats")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, before, "the failed layer keeps its rows untouched");

    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'EMODNET_HABITATS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("at least 300")),
        "source freshness records the guard failure: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fewer_than_three_hundred_habitats_fails_without_touching_rows(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_habitats(&pool).await.unwrap().unwrap();

    let before: (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT count(*), max(fetched_at) FROM external_seabed_habitats")
            .fetch_one(&pool)
            .await
            .unwrap();

    mock.set_reply(LayerReply::features(habitats(299))).await;
    let error = run_habitats(&pool)
        .await
        .expect_err("299 habitats are below the fixed minimum");
    assert!(
        format!("{error:#}").contains("at least 300"),
        "unexpected error: {error:#}"
    );

    let after: (i64, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT count(*), max(fetched_at) FROM external_seabed_habitats")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(after, before, "the guard never prunes or rewrites rows");

    let (heartbeat, run_status): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                 WHERE worker = 'emodnet-seabed-habitats'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'emodnet-seabed-habitats' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(run_status, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_needs_three_hundred_rows_and_half_of_current(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(600))).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_habitats(&pool).await.unwrap().unwrap();
    assert_eq!(row_count(&pool).await, 600);

    // 299 is below the fixed 300-row minimum: the run fails and keeps 600 rows.
    mock.set_reply(LayerReply::features(habitats(299))).await;
    let error = run_habitats(&pool)
        .await
        .expect_err("299 habitats are below the minimum");
    assert!(format!("{error:#}").contains("at least 300"));
    assert_eq!(
        row_count(&pool).await,
        600,
        "the 300-row guard keeps old rows"
    );

    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'EMODNET_HABITATS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    // 300 is exactly 50% of 600: a complete snapshot may prune the missing rows.
    mock.set_reply(LayerReply::features(habitats(300))).await;
    run_habitats(&pool).await.unwrap().unwrap();
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT external_id FROM external_seabed_habitats ORDER BY external_id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(ids.len(), 300);
    assert_eq!(ids[0], "EUSeaMap_2025:eusm2025_eunis2019_800.2000000");
    assert_eq!(ids[299], "EUSeaMap_2025:eusm2025_eunis2019_800.2000299");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn collapsed_and_spiked_polygons_are_skipped_while_good_habitats_import(pool: PgPool) {
    let mut features = habitats(410);
    features[0]["geometry"] = json!({
        "type": "Polygon",
        "coordinates": [[
            [17.0, 54.0],
            [17.0, 54.0],
            [17.0, 54.0],
            [17.0, 54.0]
        ]],
    });
    features[1]["geometry"] = json!({
        "type": "Polygon",
        "coordinates": [[
            [17.0, 54.0],
            [17.2, 54.0],
            [17.2, 54.2],
            [17.2, 54.0],
            [17.0, 54.0]
        ]],
    });
    let mock = MockWfs::start(LayerReply::features(features)).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_habitats(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 410, "the returned features are still counted");
    assert_eq!(
        stats.changed, 408,
        "the collapsed and spiked polygons are skipped"
    );
    assert_eq!(row_count(&pool).await, 408);

    let bad: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_seabed_habitats
         WHERE external_id IN (
             'EUSeaMap_2025:eusm2025_eunis2019_800.2000000',
             'EUSeaMap_2025:eusm2025_eunis2019_800.2000001'
         )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bad, 0, "degenerate polygons are not stored");
    let good: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_seabed_habitats
         WHERE external_id = 'EUSeaMap_2025:eusm2025_eunis2019_800.2000002'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(good, 1, "the remaining habitats still import");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn self_intersecting_polygons_are_made_valid_multi_and_two_d(pool: PgPool) {
    let mut features = habitats(300);
    features[0]["geometry"] = json!({
        "type": "Polygon",
        "coordinates": [[
            [17.0, 54.0, 4.0],
            [17.2, 54.2, 4.0],
            [17.2, 54.0, 4.0],
            [17.0, 54.2, 4.0],
            [17.0, 54.0, 4.0]
        ]],
    });
    let mock = MockWfs::start(LayerReply::features(features)).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_habitats(&pool).await.unwrap().unwrap();

    let (kind, valid, dimensions): (String, bool, i32) = sqlx::query_as(
        "SELECT GeometryType(geom), ST_IsValid(geom), ST_NDims(geom)::int
         FROM external_seabed_habitats
         WHERE external_id = 'EUSeaMap_2025:eusm2025_eunis2019_800.2000000'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kind, "MULTIPOLYGON");
    assert!(valid, "ST_MakeValid repairs the self-intersection");
    assert_eq!(dimensions, 2, "ST_Force2D removes the source Z ordinate");
    assert_eq!(row_count(&pool).await, 300);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 0).await;

    run_habitats(&pool).await.unwrap().unwrap();
    run_habitats(&pool).await.unwrap().unwrap();

    let (rows, ids, cache): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_seabed_habitats),
                (SELECT count(DISTINCT external_id) FROM external_seabed_habitats),
                (SELECT count(*) FROM fetch_cache WHERE source_key = 'EMODNET_HABITATS')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 410);
    assert_eq!(ids, 410);
    assert_eq!(cache, 1, "cache rows are upserted, not duplicated");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_external_ids_fail_the_run_without_pruning(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_habitats(&pool).await.unwrap().unwrap();

    let mut duplicates = habitats(300);
    duplicates[1]["id"] = duplicates[0]["id"].clone();
    mock.set_reply(LayerReply::features(duplicates)).await;
    let error = run_habitats(&pool)
        .await
        .expect_err("duplicate external IDs must fail closed");
    assert!(
        format!("{error:#}").contains("duplicate external ID"),
        "unexpected error: {error:#}"
    );
    assert_eq!(row_count(&pool).await, 410, "the failed run is not pruned");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn never_writes_uke_c11_or_amateur_tables(pool: PgPool) {
    sqlx::raw_sql(
        "CREATE FUNCTION reject_habitats_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'habitats worker wrote to %', TG_TABLE_NAME;
         END
         $$;
         CREATE TRIGGER reject_stations_write BEFORE INSERT OR UPDATE OR DELETE
             ON stations FOR EACH ROW EXECUTE FUNCTION reject_habitats_write();
         CREATE TRIGGER reject_network_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON network_sites FOR EACH ROW EXECUTE FUNCTION reject_habitats_write();
         CREATE TRIGGER reject_broadcast_networks_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_networks FOR EACH ROW EXECUTE FUNCTION reject_habitats_write();
         CREATE TRIGGER reject_broadcast_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_sites FOR EACH ROW EXECUTE FUNCTION reject_habitats_write();
         CREATE TRIGGER reject_amateur_nodes_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_nodes FOR EACH ROW EXECUTE FUNCTION reject_habitats_write();
         CREATE TRIGGER reject_amateur_talkgroups_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_talkgroups FOR EACH ROW EXECUTE FUNCTION reject_habitats_write();
         CREATE TRIGGER reject_amateur_reflectors_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_reflectors FOR EACH ROW EXECUTE FUNCTION reject_habitats_write();",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_habitats(&pool)
        .await
        .expect("the habitats worker must not touch UKE, C11, or C8a tables")
        .expect("a run returns stats");

    for (table, sql) in [
        ("stations", "SELECT count(*) FROM stations"),
        ("network_sites", "SELECT count(*) FROM network_sites"),
        (
            "broadcast_networks",
            "SELECT count(*) FROM broadcast_networks",
        ),
        ("broadcast_sites", "SELECT count(*) FROM broadcast_sites"),
        ("amateur_nodes", "SELECT count(*) FROM amateur_nodes"),
        (
            "amateur_talkgroups",
            "SELECT count(*) FROM amateur_talkgroups",
        ),
        (
            "amateur_reflectors",
            "SELECT count(*) FROM amateur_reflectors",
        ),
    ] {
        let actual: i64 = sqlx::query_scalar(sql).fetch_one(&pool).await.unwrap();
        assert_eq!(actual, 0, "{table} remains untouched");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn disabled_and_pending_sources_refuse_before_any_request(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 0).await;

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'EMODNET_HABITATS'")
        .execute(&pool)
        .await
        .unwrap();
    let error = run_habitats(&pool)
        .await
        .expect_err("disabled source fails");
    assert!(
        error.to_string().contains("disabled"),
        "unexpected error: {error}"
    );
    assert!(mock.requests().await.is_empty(), "no request is attempted");

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending'
         WHERE key = 'EMODNET_HABITATS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_habitats(&pool)
        .await
        .expect_err("unapproved source fails");
    assert!(
        error.to_string().contains("not approved"),
        "unexpected error: {error}"
    );
    assert!(mock.requests().await.is_empty(), "no request is attempted");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_run_can_retry_after_one_hour_while_the_schedule_stays_quarterly(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::status("500 Internal Server Error")).await;
    configure_source(&pool, &mock.base_url, 3_600).await;

    let error = run_habitats(&pool)
        .await
        .expect_err("the WFS 500 fails the run");
    assert!(
        format!("{error:#}").contains("500"),
        "unexpected error: {error:#}"
    );
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'EMODNET_HABITATS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let last_error = last_error.expect("a failed run records last_error");
    assert!(
        last_error.contains("500") && last_error.contains("fetch failed"),
        "source_freshness keeps the full error chain: {last_error}"
    );

    let (source_interval, schedule, retry_secs, budget_interval, budget_seconds): (
        i32,
        String,
        i64,
        i32,
        Option<i64>,
    ) = sqlx::query_as(
        "SELECT (SELECT refresh_interval_secs FROM source_catalog
                 WHERE key = 'EMODNET_HABITATS'),
                (SELECT schedule FROM worker_catalog
                 WHERE worker = 'emodnet-seabed-habitats'),
                $1::bigint,
                (SELECT min_interval_secs FROM fetch_budget
                 WHERE source_key = 'EMODNET_HABITATS'),
                (SELECT EXTRACT(EPOCH FROM (next_allowed_at - last_request_at))::bigint
                 FROM fetch_budget WHERE source_key = 'EMODNET_HABITATS')",
    )
    .bind(WorkerSource::EmodnetHabitats.retry_interval().as_secs() as i64)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(source_interval, 3_600);
    assert_eq!(schedule, "7776000s", "the worker loop remains quarterly");
    assert_eq!(retry_secs, 3_600, "the worker retries hourly");
    assert_eq!(
        budget_interval, 3_600,
        "the budget min interval allows a 1h retry"
    );
    assert_eq!(
        budget_seconds,
        Some(3_600),
        "the next attempt is exactly one hour after the last request"
    );

    sqlx::query(
        "UPDATE fetch_budget
         SET last_request_at = now() - interval '1 hour 1 second',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'EMODNET_HABITATS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE fetch_cache SET next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'EMODNET_HABITATS'",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_reply(LayerReply::features(habitats(410))).await;

    let requests_before = mock.requests().await.len();
    let stats = run_habitats(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 410);
    assert!(
        mock.requests().await.len() > requests_before,
        "the run after the simulated hour is not skipped"
    );
    let used_today: i64 = sqlx::query_scalar(
        "SELECT used_today FROM fetch_budget WHERE source_key = 'EMODNET_HABITATS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used_today, 2, "both runs fit in the daily budget of 4");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn budget_is_reserved_once_and_blocks_a_second_run(pool: PgPool) {
    let mock = MockWfs::start(LayerReply::features(habitats(410))).await;
    configure_source(&pool, &mock.base_url, 3_600).await;

    run_habitats(&pool).await.unwrap().unwrap();
    let requests_after_first = mock.requests().await.len();
    assert_eq!(requests_after_first, 1);

    let skipped = run_habitats(&pool).await.unwrap().unwrap();
    assert!(skipped.skipped, "the second run is inside the hour window");
    assert_eq!(
        mock.requests().await.len(),
        requests_after_first,
        "a skipped run makes no network request"
    );

    let (used_today, limit, heartbeat): (i64, Option<i64>, String) = sqlx::query_as(
        "SELECT (SELECT used_today FROM fetch_budget WHERE source_key = 'EMODNET_HABITATS'),
                (SELECT daily_limit FROM fetch_budget WHERE source_key = 'EMODNET_HABITATS'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'emodnet-seabed-habitats')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used_today, 1, "one reservation covers the whole sync");
    assert_eq!(limit, Some(4));
    assert_eq!(heartbeat, "DEGRADED");
}
