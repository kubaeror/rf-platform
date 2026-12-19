//! End-to-end EMODnet Human Activities worker tests against a loopback WFS mock
//! and PostGIS. The live `ows.emodnet-humanactivities.eu` host is never
//! contacted; every layer is served from a checked-in fixture or synthetic
//! features.
//!
//! Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test emodnet_ha_run -- --ignored`

use std::collections::BTreeMap;
use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::sources::emodnet_ha;
use worker_runtime::{WorkerSource, run_once};

const WIND_FARMS: &str = "emodnet:windfarms";
const WIND_FARMS_POLY: &str = "emodnet:windfarmspoly";
const PIPELINES: &str = "emodnet:pipelines";
const PORTS: &str = "emodnet:portlocations";
const TYPE_NAMES: [&str; 4] = [WIND_FARMS, WIND_FARMS_POLY, PIPELINES, PORTS];

#[derive(Clone)]
struct LayerReply {
    features: Vec<Value>,
    status: Option<&'static str>,
    raw_body: Option<Vec<u8>>,
    crs: Option<&'static str>,
    number_matched: Option<u64>,
}

impl LayerReply {
    fn features(features: Vec<Value>) -> Self {
        Self {
            features,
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
    replies: Arc<Mutex<BTreeMap<&'static str, LayerReply>>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockWfs {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockWfs {
    async fn start(replies: BTreeMap<&'static str, LayerReply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let replies = Arc::new(Mutex::new(replies));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shared_replies = replies.clone();
        let captured = requests.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let shared_replies = shared_replies.clone();
                let captured = captured.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().await.push(request.clone());

                    let response = reply_for(&shared_replies, &request).await;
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
            base_url: format!("http://{address}/wfs"),
            replies,
            requests,
            task,
        }
    }

    async fn set_layer(&self, type_name: &'static str, reply: LayerReply) {
        self.replies.lock().await.insert(type_name, reply);
    }

    async fn set_all_status(&self, status: &'static str) {
        let mut replies = self.replies.lock().await;
        for type_name in TYPE_NAMES {
            replies.insert(type_name, LayerReply::status(status));
        }
    }

    async fn restore_fixtures(&self) {
        let mut replies = self.replies.lock().await;
        *replies = fixture_layers();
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

async fn reply_for(replies: &Mutex<BTreeMap<&'static str, LayerReply>>, request: &str) -> Reply {
    let Some(type_name) = query_param(request, "typeName") else {
        return Reply {
            status: Some("400 Bad Request"),
            body: Vec::new(),
            raw_body: None,
        };
    };
    let config = replies.lock().await.get(type_name.as_str()).cloned();
    let Some(config) = config else {
        return Reply {
            status: Some("404 Not Found"),
            body: Vec::new(),
            raw_body: None,
        };
    };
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
    let page_size = query_param(request, "count")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(100);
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

fn fixture_features(bytes: &[u8]) -> Vec<Value> {
    let value: Value = serde_json::from_slice(bytes).unwrap();
    value["features"].as_array().unwrap().clone()
}

fn fixture_layers() -> BTreeMap<&'static str, LayerReply> {
    BTreeMap::from([
        (
            WIND_FARMS,
            LayerReply::features(fixture_features(include_bytes!(
                "fixtures/c12/emodnet_ha_windfarms.json"
            ))),
        ),
        (
            WIND_FARMS_POLY,
            LayerReply::features(fixture_features(include_bytes!(
                "fixtures/c12/emodnet_ha_windfarmspoly.json"
            ))),
        ),
        (
            PIPELINES,
            LayerReply::features(fixture_features(include_bytes!(
                "fixtures/c12/emodnet_ha_pipelines.json"
            ))),
        ),
        (
            PORTS,
            LayerReply::features(fixture_features(include_bytes!(
                "fixtures/c12/emodnet_ha_ports.json"
            ))),
        ),
    ])
}

fn windfarm_feature(index: usize) -> Value {
    json!({
        "type": "Feature",
        "id": format!("windfarms.{}", 1_000 + index),
        "geometry": {
            "type": "Point",
            "coordinates": [17.0 + index as f64 * 0.001, 55.0],
        },
        "properties": {
            "country": "Poland",
            "name": format!("Synthetic wind farm {index}"),
            "status": "Planned",
            "power_mw": 100.0 + index as f64,
            "n_turbines": index,
            "year": "2030",
            "dist_coast": 1_000.0 + index as f64,
            "notes": null,
        },
    })
}

fn windfarms(count: usize) -> Vec<Value> {
    (0..count).map(windfarm_feature).collect()
}

fn windfarm_poly_feature(index: usize) -> Value {
    let offset = index as f64 * 0.01;
    json!({
        "type": "Feature",
        "id": format!("windfarmspoly.{}", 2_000 + index),
        "geometry": {
            "type": "MultiPolygon",
            "coordinates": [[[
                [18.0 + offset, 54.5],
                [18.1 + offset, 54.5],
                [18.1 + offset, 54.6],
                [18.0 + offset, 54.6],
                [18.0 + offset, 54.5]
            ]]],
        },
        "properties": {
            "country": "Poland",
            "name": format!("Synthetic area {index}"),
            "status": "Planned",
            "power_mw": 500.0 + index as f64,
            "area_sqkm": 50.0 + index as f64,
            "n_turbines": null,
            "year": null,
            "notes": null,
        },
    })
}

fn windfarm_polys(count: usize) -> Vec<Value> {
    (0..count).map(windfarm_poly_feature).collect()
}

fn pipeline_feature(index: usize) -> Value {
    let offset = index as f64 * 0.001;
    json!({
        "type": "Feature",
        "id": format!("pipelines.{}", 3_000 + index),
        "geometry": {
            "type": "MultiLineString",
            "coordinates": [[
                [18.0 + offset, 54.5],
                [18.1 + offset, 54.6],
            ]],
        },
        "properties": {
            "country": "Poland",
            "name": null,
            "status": "Active",
            "length_m": 100.0 + index as f64,
            "year": "2006",
            "notes": "Maritime Officer Gdynia",
        },
    })
}

fn pipelines(count: usize) -> Vec<Value> {
    (0..count).map(pipeline_feature).collect()
}

fn port_feature(index: usize) -> Value {
    json!({
        "type": "Feature",
        "id": format!("portlocations.{}", 4_000 + index),
        "geometry": {
            "type": "Point",
            "coordinates": [14.0 + index as f64 * 0.1, 54.0],
        },
        "properties": {
            "port_id": format!("PLT{index:02}"),
            "portname": format!("Synthetic port {index}"),
            "port": format!("Port {index}"),
            "country": "PL",
            "source": "GISCO",
            "traffic": "1",
        },
    })
}

fn ports(count: usize) -> Vec<Value> {
    (0..count).map(port_feature).collect()
}

fn layers(
    windfarms: Vec<Value>,
    polys: Vec<Value>,
    pipelines: Vec<Value>,
    ports: Vec<Value>,
) -> BTreeMap<&'static str, LayerReply> {
    BTreeMap::from([
        (WIND_FARMS, LayerReply::features(windfarms)),
        (WIND_FARMS_POLY, LayerReply::features(polys)),
        (PIPELINES, LayerReply::features(pipelines)),
        (PORTS, LayerReply::features(ports)),
    ])
}

async fn configure_source(pool: &PgPool, base_url: &str, refresh_interval_secs: i32) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = $2, daily_budget = 20
         WHERE key = 'EMODNET_HA'",
    )
    .bind(base_url)
    .bind(refresh_interval_secs)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "the EMODNET_HA source row must exist");
}

async fn run_ha(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::EmodnetHa).await
}

async fn dataset_count(pool: &PgPool, dataset: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features
         WHERE source = 'EMODNET_HA' AND dataset = $1",
    )
    .bind(dataset)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn counts(pool: &PgPool) -> (i64, i64, i64, i64) {
    (
        dataset_count(pool, "windfarms").await,
        dataset_count(pool, "windfarmspoly").await,
        dataset_count(pool, "pipelines").await,
        dataset_count(pool, "portlocations").await,
    )
}

async fn fetched_at(pool: &PgPool, dataset: &str) -> (i64, Option<DateTime<Utc>>) {
    sqlx::query_as(
        "SELECT count(*), max(fetched_at) FROM external_maritime_features
         WHERE source = 'EMODNET_HA' AND dataset = $1",
    )
    .bind(dataset)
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
         FROM source_catalog WHERE key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .expect("EMODNET_HA source row");
    assert!(source.0, "EMODNET_HA is enabled");
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(
        source.3, 3_600,
        "the shared fetch-budget min interval allows an hourly retry"
    );
    assert_eq!(source.4, 20, "daily fetch budget");
    assert_eq!(source.5, 5_184_000, "60-day stale window");
    assert_eq!(source.6, "MARITIME");
    assert_eq!(source.7, "CC BY 4.0");
    assert_eq!(source.8, emodnet_ha::ATTRIBUTION);
    assert_eq!(source.9, "WEEKLY");

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'emodnet-human-activities'",
    )
    .fetch_one(&pool)
    .await
    .expect("emodnet-human-activities worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "604800s", "the worker loop stays weekly");
    assert_eq!(worker.3, "https://ows.emodnet-humanactivities.eu/wfs");
    assert!(worker.4);
    assert!(!worker.5, "EMODnet Human Activities needs no secrets");

    let freshness: String = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .expect("EMODNET_HA freshness row");
    assert_eq!(freshness, "WEEKLY");

    assert_eq!(
        WorkerSource::EmodnetHa.worker_name(),
        "emodnet-human-activities"
    );
    assert_eq!(WorkerSource::EmodnetHa.source_key(), "EMODNET_HA");
    assert_eq!(WorkerSource::EmodnetHa.interval().as_secs(), 604_800);
    assert_eq!(WorkerSource::EmodnetHa.retry_interval().as_secs(), 3_600);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_all_four_layers_with_feature_types_and_provenance(pool: PgPool) {
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_ha(&pool).await.unwrap().unwrap();
    assert_eq!(
        stats.seen, 56,
        "26 points + 7 polygons + 17 pipelines + 6 ports"
    );
    assert_eq!(stats.changed, 56);
    assert!(!stats.skipped);
    assert_eq!(counts(&pool).await, (26, 7, 17, 6));

    let per_dataset: Vec<(String, i64, String)> = sqlx::query_as(
        "SELECT dataset, count(*), min(feature_type)
         FROM external_maritime_features
         WHERE source = 'EMODNET_HA'
         GROUP BY dataset ORDER BY dataset",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        per_dataset,
        vec![
            ("pipelines".to_string(), 17, "PIPELINE".to_string()),
            ("portlocations".to_string(), 6, "PORT_POINT".to_string()),
            ("windfarms".to_string(), 26, "WIND_FARM_POINT".to_string()),
            ("windfarmspoly".to_string(), 7, "WIND_FARM_AREA".to_string()),
        ]
    );

    let geometry: Vec<(String, String, i32, bool)> = sqlx::query_as(
        "SELECT dataset, GeometryType(geom), ST_SRID(geom), ST_IsValid(geom)
         FROM external_maritime_features
         WHERE source = 'EMODNET_HA'
         GROUP BY dataset, GeometryType(geom), ST_SRID(geom), ST_IsValid(geom)
         ORDER BY dataset",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        geometry,
        vec![
            (
                "pipelines".to_string(),
                "MULTILINESTRING".to_string(),
                4326,
                true
            ),
            ("portlocations".to_string(), "POINT".to_string(), 4326, true),
            ("windfarms".to_string(), "POINT".to_string(), 4326, true),
            (
                "windfarmspoly".to_string(),
                "MULTIPOLYGON".to_string(),
                4326,
                true
            ),
        ]
    );

    let rows: Vec<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT external_id, feature_type, name, status
         FROM external_maritime_features
         WHERE source = 'EMODNET_HA'
           AND external_id IN (
               'windfarms:windfarms.268',
               'windfarmspoly:windfarmspoly.368',
               'pipelines:pipelines.614',
               'PLGDN'
           )
         ORDER BY external_id COLLATE \"C\"",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                "PLGDN".to_string(),
                "PORT_POINT".to_string(),
                Some("Gdańsk".to_string()),
                None,
            ),
            (
                "pipelines:pipelines.614".to_string(),
                "PIPELINE".to_string(),
                None,
                Some("Active".to_string()),
            ),
            (
                "windfarms:windfarms.268".to_string(),
                "WIND_FARM_POINT".to_string(),
                Some("Baltic Power".to_string()),
                Some("Construction".to_string()),
            ),
            (
                "windfarmspoly:windfarmspoly.368".to_string(),
                "WIND_FARM_AREA".to_string(),
                Some("PZP_43 (Baltex 2)".to_string()),
                Some("Planned".to_string()),
            ),
        ]
    );

    let free_text: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features
         WHERE source = 'EMODNET_HA'
           AND (attributes ? 'notes'
                OR attributes ? 'source'
                OR attributes ? 'from_loc'
                OR attributes ? 'to_loc'
                OR attributes::text ILIKE '%Maritime Officer%')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        free_text, 0,
        "free-text/originator fields never reach attributes"
    );

    let facts: Value = sqlx::query_scalar(
        "SELECT attributes FROM external_maritime_features
         WHERE external_id = 'windfarms:windfarms.268'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(facts["power_mw"], 1140.0);
    assert_eq!(facts["n_turbines"], 76);
    assert_eq!(facts["year"], "2026");
    assert_eq!(facts["dist_coast"], 28426.9069649);
    assert!(facts.get("notes").is_none());

    let provenance: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT DISTINCT license, attribution, confidence, source
         FROM external_maritime_features",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        provenance,
        vec![(
            "CC BY 4.0".to_string(),
            emodnet_ha::ATTRIBUTION.to_string(),
            "MEDIUM".to_string(),
            "EMODNET_HA".to_string(),
        )]
    );
    let source_urls: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT source_url FROM external_maritime_features")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(source_urls.len(), 4, "one distinct source URL per layer");
    for url in &source_urls {
        assert!(
            url.starts_with(&mock.base_url),
            "unexpected source_url {url}"
        );
    }

    let cache: Vec<(String, i64)> = sqlx::query_as(
        "SELECT request_key, length(content_sha256)::bigint
         FROM fetch_cache WHERE source_key = 'EMODNET_HA' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        cache,
        vec![
            ("emodnet_ha:pipelines:pl:page:0".to_string(), 64),
            ("emodnet_ha:portlocations:pl:page:0".to_string(), 64),
            ("emodnet_ha:windfarms:pl:page:0".to_string(), 64),
            ("emodnet_ha:windfarmspoly:pl:page:0".to_string(), 64),
        ]
    );

    let (last_success, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness
         WHERE source_key = 'EMODNET_HA'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());
    assert!(last_error.is_none());

    let (heartbeat, run_status): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                 WHERE worker = 'emodnet-human-activities'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'emodnet-human-activities' ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
    assert_eq!(run_status, "OK");

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 4, "one request per layer");
    let mut seen_types = BTreeMap::new();
    for request in &requests {
        let type_name = query_param(request, "typeName").expect("typeName is present");
        let cql = query_param(request, "CQL_FILTER").expect("CQL_FILTER is present");
        seen_types.insert(type_name.clone(), cql);
        assert_eq!(
            query_param(request, "srsName").as_deref(),
            Some("EPSG:4326")
        );
        assert_eq!(query_param(request, "count").as_deref(), Some("100"));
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
                .is_some_and(|value| value.starts_with("rf-platform-emodnet-ha")),
            "the worker identifies itself"
        );
    }
    assert_eq!(
        seen_types,
        BTreeMap::from([
            (WIND_FARMS.to_string(), "country='Poland'".to_string()),
            (WIND_FARMS_POLY.to_string(), "country='Poland'".to_string()),
            (PIPELINES.to_string(), "country='Poland'".to_string()),
            (PORTS.to_string(), "country='PL'".to_string()),
        ])
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_below_minimum_layer_fails_closed_while_healthy_layers_still_sync(pool: PgPool) {
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_ha(&pool).await.unwrap().unwrap();
    assert_eq!(counts(&pool).await, (26, 7, 17, 6));
    let wind_before = fetched_at(&pool, "windfarms").await;

    // Wind farms fall below 10, pipelines drop from 17 to 16.
    let all = fixture_layers();
    let pipeline_features = all[PIPELINES].features.clone();
    mock.set_layer(WIND_FARMS, LayerReply::features(windfarms(9)))
        .await;
    mock.set_layer(
        PIPELINES,
        LayerReply::features(pipeline_features[..16].to_vec()),
    )
    .await;

    let error = run_ha(&pool)
        .await
        .expect_err("nine wind farms are below the fixed minimum");
    let text = format!("{error:#}");
    assert!(
        text.contains("windfarms") && text.contains("at least 10"),
        "unexpected error: {text}"
    );

    assert_eq!(
        fetched_at(&pool, "windfarms").await,
        wind_before,
        "the failed layer keeps its rows and timestamps untouched"
    );
    assert_eq!(
        dataset_count(&pool, "pipelines").await,
        16,
        "the healthy pipeline layer is still synced and pruned"
    );
    assert_eq!(dataset_count(&pool, "windfarmspoly").await, 7);
    assert_eq!(dataset_count(&pool, "portlocations").await, 6);

    let (heartbeat, run_status, last_error): (String, String, Option<String>) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats
                 WHERE worker = 'emodnet-human-activities'),
                (SELECT status FROM worker_runs
                 WHERE worker = 'emodnet-human-activities' ORDER BY id DESC LIMIT 1),
                (SELECT last_error FROM source_freshness
                 WHERE source_key = 'EMODNET_HA')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(run_status, "FAILED");
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("at least 10")),
        "source freshness records the partial failure: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn duplicate_ids_fail_without_touching_existing_rows(pool: PgPool) {
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_ha(&pool).await.unwrap().unwrap();
    assert_eq!(counts(&pool).await, (26, 7, 17, 6));

    // Duplicate GeoServer feature ids in the pipeline layer.
    let mut pipeline_features =
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_pipelines.json"));
    pipeline_features[1]["id"] = pipeline_features[0]["id"].clone();
    let pipeline_before = fetched_at(&pool, "pipelines").await;
    mock.set_layer(PIPELINES, LayerReply::features(pipeline_features))
        .await;
    let error = run_ha(&pool)
        .await
        .expect_err("duplicate pipeline ids must fail closed");
    assert!(
        format!("{error:#}").contains("duplicate external ID"),
        "unexpected error: {error:#}"
    );
    assert_eq!(
        fetched_at(&pool, "pipelines").await,
        pipeline_before,
        "the failed layer keeps its rows and timestamps untouched"
    );
    assert_eq!(counts(&pool).await, (26, 7, 17, 6));

    // Duplicate port_id values in the port layer.
    mock.set_layer(
        PIPELINES,
        LayerReply::features(fixture_features(include_bytes!(
            "fixtures/c12/emodnet_ha_pipelines.json"
        ))),
    )
    .await;
    let mut port_features = fixture_features(include_bytes!("fixtures/c12/emodnet_ha_ports.json"));
    port_features[1]["properties"]["port_id"] = port_features[0]["properties"]["port_id"].clone();
    let port_before = fetched_at(&pool, "portlocations").await;
    mock.set_layer(PORTS, LayerReply::features(port_features))
        .await;
    let error = run_ha(&pool)
        .await
        .expect_err("duplicate port_id values must fail closed");
    assert!(
        format!("{error:#}").contains("duplicate external ID"),
        "unexpected error: {error:#}"
    );
    assert_eq!(
        fetched_at(&pool, "portlocations").await,
        port_before,
        "the failed layer keeps its rows and timestamps untouched"
    );
    assert_eq!(counts(&pool).await, (26, 7, 17, 6));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn every_layer_enforces_its_own_minimum_guard(pool: PgPool) {
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_ha(&pool).await.unwrap().unwrap();

    for (type_name, dataset, minimum, below) in [
        (WIND_FARMS, "windfarms", 10, windfarms(9)),
        (WIND_FARMS_POLY, "windfarmspoly", 3, windfarm_polys(2)),
        (PIPELINES, "pipelines", 5, pipelines(4)),
        (PORTS, "portlocations", 3, ports(2)),
    ] {
        mock.set_layer(type_name, LayerReply::features(below)).await;
        let before = fetched_at(&pool, dataset).await;
        let error = run_ha(&pool)
            .await
            .expect_err("a layer below its minimum must fail the run");
        let text = format!("{error:#}");
        assert!(
            text.contains(dataset) && text.contains(&format!("at least {minimum}")),
            "unexpected error for {dataset}: {text}"
        );
        assert_eq!(
            fetched_at(&pool, dataset).await,
            before,
            "{dataset} keeps its rows when the layer fails"
        );
        mock.restore_fixtures().await;
    }
    assert_eq!(counts(&pool).await, (26, 7, 17, 6));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_requires_the_layer_minimum_and_half_of_current(pool: PgPool) {
    let mock = MockWfs::start(layers(
        windfarms(26),
        windfarm_polys(7),
        pipelines(17),
        ports(6),
    ))
    .await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_ha(&pool).await.unwrap().unwrap();
    assert_eq!(dataset_count(&pool, "windfarms").await, 26);

    // 10 is the fixed minimum but below 50% of 26: rows are upserted, not pruned.
    mock.set_layer(WIND_FARMS, LayerReply::features(windfarms(10)))
        .await;
    run_ha(&pool).await.unwrap().unwrap();
    assert_eq!(
        dataset_count(&pool, "windfarms").await,
        26,
        "the 50% guard keeps the stale rows"
    );
    let updated_ids: Vec<String> = (0..10)
        .map(|index| format!("windfarms:windfarms.{}", 1_000 + index))
        .collect();
    let updated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features
         WHERE dataset = 'windfarms' AND external_id = ANY($1::text[])",
    )
    .bind(&updated_ids)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(updated, 10, "the new snapshot is still upserted");

    // 13 is exactly 50% of 26: a complete snapshot may prune the missing rows.
    mock.set_layer(WIND_FARMS, LayerReply::features(windfarms(13)))
        .await;
    run_ha(&pool).await.unwrap().unwrap();
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM external_maritime_features
         WHERE dataset = 'windfarms' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ids.len(), 13);
    assert_eq!(ids[0], "windfarms:windfarms.1000");
    assert_eq!(ids[12], "windfarms:windfarms.1012");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn geometry_is_made_valid_multi_two_d_and_in_target_shape(pool: PgPool) {
    let mut windfarm_features =
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_windfarms.json"));
    windfarm_features[0]["geometry"] = json!({
        "type": "Point",
        "coordinates": [17.65, 55.05, 4.0],
    });

    let mut poly_features =
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_windfarmspoly.json"));
    poly_features[0]["geometry"] = json!({
        "type": "Polygon",
        "coordinates": [[
            [18.0, 55.0, 4.0],
            [18.2, 55.2, 4.0],
            [18.2, 55.0, 4.0],
            [18.0, 55.2, 4.0],
            [18.0, 55.0, 4.0]
        ]],
    });

    let mut pipeline_features =
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_pipelines.json"));
    pipeline_features[0]["geometry"] = json!({
        "type": "LineString",
        "coordinates": [[18.5, 54.6, 3.5], [18.6, 54.7, 3.5]],
    });

    let mock = MockWfs::start(layers(
        windfarm_features,
        poly_features,
        pipeline_features,
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_ports.json")),
    ))
    .await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_ha(&pool).await.unwrap().unwrap();

    let polygon: (String, bool, i32) = sqlx::query_as(
        "SELECT GeometryType(geom), ST_IsValid(geom), ST_NDims(geom)::int
         FROM external_maritime_features
         WHERE external_id = 'windfarmspoly:windfarmspoly.368'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(polygon.0, "MULTIPOLYGON");
    assert!(polygon.1, "ST_MakeValid repairs the self-intersection");
    assert_eq!(polygon.2, 2, "ST_Force2D removes the source Z ordinate");

    let pipeline: (String, i32) = sqlx::query_as(
        "SELECT GeometryType(geom), ST_NDims(geom)::int
         FROM external_maritime_features
         WHERE external_id = 'pipelines:pipelines.614'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pipeline.0, "MULTILINESTRING", "a LineString is multi-ified");
    assert_eq!(pipeline.1, 2);

    let point_dimensions: Vec<i32> = sqlx::query_scalar(
        "SELECT DISTINCT ST_NDims(geom)::int FROM external_maritime_features
         WHERE dataset IN ('windfarms', 'portlocations')",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(point_dimensions, vec![2]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn degenerate_geometry_is_skipped_after_make_valid(pool: PgPool) {
    let mut poly_features =
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_windfarmspoly.json"));
    poly_features[0]["geometry"] = json!({
        "type": "Polygon",
        "coordinates": [[
            [18.0, 55.0],
            [18.0, 55.0],
            [18.0, 55.0],
            [18.0, 55.0]
        ]],
    });

    let mut pipeline_features =
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_pipelines.json"));
    pipeline_features[0]["geometry"] = json!({
        "type": "MultiLineString",
        "coordinates": [[[18.5, 54.6], [18.5, 54.6]]],
    });

    let mock = MockWfs::start(layers(
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_windfarms.json")),
        poly_features,
        pipeline_features,
        fixture_features(include_bytes!("fixtures/c12/emodnet_ha_ports.json")),
    ))
    .await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_ha(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 56, "every returned feature is still counted");
    assert_eq!(
        stats.changed, 54,
        "the collapsed polygon and zero-length line are skipped"
    );
    assert_eq!(counts(&pool).await, (26, 6, 16, 6));

    let bad: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features
         WHERE external_id IN (
             'windfarmspoly:windfarmspoly.368',
             'pipelines:pipelines.614'
         )",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(bad, 0, "empty post-MakeValid geometry is never stored");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent(pool: PgPool) {
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;

    run_ha(&pool).await.unwrap().unwrap();
    run_ha(&pool).await.unwrap().unwrap();

    let (rows, ids, cache): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_maritime_features
                 WHERE source = 'EMODNET_HA'),
                (SELECT count(DISTINCT external_id) FROM external_maritime_features
                 WHERE source = 'EMODNET_HA'),
                (SELECT count(*) FROM fetch_cache WHERE source_key = 'EMODNET_HA')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 56);
    assert_eq!(ids, 56);
    assert_eq!(cache, 4, "one cache row per layer, upserted not duplicated");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn never_writes_uke_c11_or_amateur_tables(pool: PgPool) {
    sqlx::raw_sql(
        "CREATE FUNCTION reject_ha_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'human-activities worker wrote to %', TG_TABLE_NAME;
         END
         $$;
         CREATE TRIGGER reject_stations_write BEFORE INSERT OR UPDATE OR DELETE
             ON stations FOR EACH ROW EXECUTE FUNCTION reject_ha_write();
         CREATE TRIGGER reject_network_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON network_sites FOR EACH ROW EXECUTE FUNCTION reject_ha_write();
         CREATE TRIGGER reject_broadcast_networks_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_networks FOR EACH ROW EXECUTE FUNCTION reject_ha_write();
         CREATE TRIGGER reject_broadcast_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_sites FOR EACH ROW EXECUTE FUNCTION reject_ha_write();
         CREATE TRIGGER reject_amateur_nodes_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_nodes FOR EACH ROW EXECUTE FUNCTION reject_ha_write();
         CREATE TRIGGER reject_amateur_talkgroups_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_talkgroups FOR EACH ROW EXECUTE FUNCTION reject_ha_write();
         CREATE TRIGGER reject_amateur_reflectors_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_reflectors FOR EACH ROW EXECUTE FUNCTION reject_ha_write();",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_ha(&pool)
        .await
        .expect("the human-activities worker must not touch UKE, C11, or C8a tables")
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
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'EMODNET_HA'")
        .execute(&pool)
        .await
        .unwrap();
    let error = run_ha(&pool).await.expect_err("disabled source fails");
    assert!(
        error.to_string().contains("disabled"),
        "unexpected error: {error}"
    );
    assert!(mock.requests().await.is_empty(), "no request is attempted");

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending'
         WHERE key = 'EMODNET_HA'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_ha(&pool).await.expect_err("unapproved source fails");
    assert!(
        error.to_string().contains("not approved"),
        "unexpected error: {error}"
    );
    assert!(mock.requests().await.is_empty(), "no request is attempted");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_run_can_retry_after_one_hour_while_the_schedule_stays_weekly(pool: PgPool) {
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 3_600).await;
    sqlx::query("DELETE FROM fetch_budget WHERE source_key = 'EMODNET_HA'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO fetch_budget
             (source_key, daily_limit, window_started_at, min_interval_secs)
         VALUES ('EMODNET_HA', 20, now(), 0)",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.set_all_status("500 Internal Server Error").await;

    let error = run_ha(&pool).await.expect_err("the WFS 500 fails the run");
    assert!(
        format!("{error:#}").contains("500"),
        "unexpected error: {error:#}"
    );
    sqlx::query(
        "UPDATE fetch_budget
         SET min_interval_secs = 3600,
             next_allowed_at = last_request_at + interval '1 hour'
         WHERE source_key = 'EMODNET_HA'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let last_error: Option<String> = sqlx::query_scalar(
        "SELECT last_error FROM source_freshness WHERE source_key = 'EMODNET_HA'",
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
                 WHERE key = 'EMODNET_HA'),
                (SELECT schedule FROM worker_catalog
                 WHERE worker = 'emodnet-human-activities'),
                $1::bigint,
                (SELECT min_interval_secs FROM fetch_budget
                 WHERE source_key = 'EMODNET_HA'),
                (SELECT EXTRACT(EPOCH FROM (next_allowed_at - last_request_at))::bigint
                 FROM fetch_budget WHERE source_key = 'EMODNET_HA')",
    )
    .bind(WorkerSource::EmodnetHa.retry_interval().as_secs() as i64)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(source_interval, 3_600);
    assert_eq!(schedule, "604800s", "the worker loop remains weekly");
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
         SET min_interval_secs = 0,
             last_request_at = now() - interval '1 hour 1 second',
             next_allowed_at = now() - interval '1 second'
         WHERE source_key = 'EMODNET_HA'",
    )
    .execute(&pool)
    .await
    .unwrap();
    mock.restore_fixtures().await;

    let requests_before = mock.requests().await.len();
    let stats = run_ha(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 56);
    assert!(
        mock.requests().await.len() > requests_before,
        "the run after the simulated hour is not skipped"
    );
    let used_today: i64 =
        sqlx::query_scalar("SELECT used_today FROM fetch_budget WHERE source_key = 'EMODNET_HA'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        used_today, 8,
        "each run reserves one unit per layer request"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn budget_is_reserved_per_request_and_blocks_after_exhaustion(pool: PgPool) {
    let mock = MockWfs::start(fixture_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;
    sqlx::query("UPDATE source_catalog SET daily_budget = 4 WHERE key = 'EMODNET_HA'")
        .execute(&pool)
        .await
        .unwrap();

    run_ha(&pool).await.unwrap().unwrap();
    let requests_after_first = mock.requests().await.len();
    assert_eq!(requests_after_first, 4, "one request per layer");

    let skipped = run_ha(&pool).await.unwrap().unwrap();
    assert!(skipped.skipped, "the daily request budget is exhausted");
    assert_eq!(
        mock.requests().await.len(),
        requests_after_first,
        "a skipped run makes no network request"
    );

    let (used_today, limit, heartbeat): (i64, Option<i64>, String) = sqlx::query_as(
        "SELECT (SELECT used_today FROM fetch_budget WHERE source_key = 'EMODNET_HA'),
                (SELECT daily_limit FROM fetch_budget WHERE source_key = 'EMODNET_HA'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'emodnet-human-activities')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(used_today, 4, "one reservation per layer page request");
    assert_eq!(limit, Some(4));
    assert_eq!(heartbeat, "DEGRADED");
}
