//! End-to-end SIPAM worker tests against a loopback WFS mock and PostGIS.
//!
//! The live `ogc.sipam.gov.pl` host is never contacted. Run with:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     cargo test -p worker-runtime --test sipam_run -- --ignored`

use std::collections::BTreeMap;
use std::sync::Arc;

use blob_store::ManualImportStore;
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::{WorkerSource, run_once};

const ALL_LAYERS: [(&str, &str); 14] = [
    ("a_view_eez", "EEZ"),
    ("a_view_territorial_sea", "TERRITORIAL_SEA"),
    ("a_view_contiguous_zone", "CONTIGUOUS_ZONE"),
    ("a_view_baseline", "BASELINE"),
    ("a_view_coastline", "COASTLINE"),
    ("a_view_port", "PORT"),
    ("a_view_roadstead", "ROADSTEAD"),
    ("a_view_marina", "MARINA"),
    ("a_view_restricted_zone", "RESTRICTED_ZONE"),
    ("a_view_traffic_route", "TRAFFIC_ROUTE"),
    ("a_view_wreck", "WRECK"),
    ("a_view_cable_pipeline_permit", "CABLE_PIPELINE"),
    ("a_view_construction_safety_zone", "SAFETY_ZONE"),
    ("Morskie_farmy_wiatrowe", "WIND_FARM"),
];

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

struct MockSipam {
    base_url: String,
    layers: Arc<Mutex<BTreeMap<String, LayerReply>>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockSipam {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockSipam {
    async fn start(layers: BTreeMap<String, LayerReply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let layers = Arc::new(Mutex::new(layers));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let shared_layers = layers.clone();
        let captured = requests.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let shared_layers = shared_layers.clone();
                let captured = captured.clone();
                tokio::spawn(async move {
                    let mut buffer = vec![0u8; 16 * 1024];
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                    captured.lock().await.push(request.clone());

                    let reply = reply_for(&shared_layers, &request).await;
                    let content_type = if reply.raw_body.is_some() {
                        "text/html"
                    } else {
                        "application/json"
                    };
                    let head = format!(
                        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        reply.status.unwrap_or("200 OK"),
                        content_type,
                        reply.body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&reply.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            layers,
            requests,
            task,
        }
    }

    async fn set_layer(&self, layer: &str, reply: LayerReply) {
        self.layers.lock().await.insert(layer.to_string(), reply);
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

async fn reply_for(layers: &Mutex<BTreeMap<String, LayerReply>>, request: &str) -> Reply {
    let Some(type_name) = query_param(request, "typeName") else {
        return Reply {
            status: Some("400 Bad Request"),
            body: Vec::new(),
            raw_body: None,
        };
    };
    let dataset = type_name
        .strip_prefix("SIPAM:")
        .unwrap_or(type_name.as_str())
        .to_string();
    let Some(config) = layers.lock().await.get(&dataset).cloned() else {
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

fn point(lon: f64, lat: f64) -> Value {
    json!({"type": "Point", "coordinates": [lon, lat]})
}

fn feature(properties: Value, geometry: Value) -> Value {
    json!({
        "type": "Feature",
        "id": "a_view.fid-store-generation",
        "geometry": geometry,
        "properties": properties,
    })
}

fn default_properties(dataset: &str, index: usize) -> Value {
    let mut properties = json!({
        "full_name": format!("Feature for {dataset}"),
        "short_name": format!("Short {dataset}"),
        "legal_status": "legal_force",
        "sys_version_start": "2024-01-01T00:00:00Z",
        "sys_version_end": null,
        "document_id": format!("mgm.doc.{index:04}"),
        "description": "NC-SA description must be dropped",
        "comments": "NC-SA comments must be dropped",
        "notes": "NC-SA notes must be dropped",
        "additional_description": "NC-SA additional description must be dropped",
    });
    let object = properties.as_object_mut().unwrap();
    match dataset {
        "a_view_eez" => {
            object.insert("eez_id".into(), json!("mgm.eez.test"));
        }
        "a_view_port" => {
            object.insert("port_id".into(), json!("mgm.por.test"));
            object.insert("port_type_code".into(), json!("morski"));
        }
        "a_view_wreck" => {
            object.insert("wreck_id".into(), json!("mgm.wre.test"));
            object.insert("min_wreck_depth".into(), json!(4.2));
        }
        "a_view_restricted_zone" => {
            object.insert("restricted_zone_id".into(), json!("mgm.rzo.test"));
        }
        "a_view_traffic_route" => {
            object.insert("traffic_route_id".into(), json!("mgm.tro.test"));
        }
        "Morskie_farmy_wiatrowe" => {
            object.remove("legal_status");
            object.insert("owf_id".into(), json!("mgm.owf.test"));
            object.insert("target_mw".into(), json!(1560));
            object.insert("status_group".into(), json!("planning"));
        }
        _ => {
            object.insert(
                "sys_uuid".into(),
                json!(format!("00000000-0000-4000-8000-{index:012}")),
            );
        }
    }
    properties
}

fn default_layers() -> BTreeMap<String, LayerReply> {
    ALL_LAYERS
        .iter()
        .enumerate()
        .map(|(index, (dataset, _))| {
            (
                (*dataset).to_string(),
                LayerReply::features(vec![feature(
                    default_properties(dataset, index),
                    point(18.0 + index as f64 * 0.05, 55.0),
                )]),
            )
        })
        .collect()
}

fn port_feature(port_id: &str, name: &str) -> Value {
    feature(
        json!({
            "port_id": port_id,
            "full_name": name,
            "short_name": name,
            "legal_status": "legal_force",
            "port_type_code": "morski",
            "description": "NC-SA port description",
            "comments": "NC-SA port comments",
            "notes": "NC-SA port notes",
            "additional_description": "NC-SA port additional description",
        }),
        point(18.5, 54.5),
    )
}

async fn configure_source(pool: &PgPool, base_url: &str, refresh_interval_secs: i32) {
    let updated = sqlx::query(
        "UPDATE source_catalog
         SET bulk_source_url = $1, refresh_interval_secs = $2, daily_budget = 30
         WHERE key = 'SIPAM'",
    )
    .bind(format!("{base_url}/geoserver/SIPAM/ows"))
    .bind(refresh_interval_secs)
    .execute(pool)
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1, "the SIPAM source row must exist");
}

async fn run_sipam(pool: &PgPool) -> anyhow::Result<Option<worker_runtime::RunStats>> {
    let store = ManualImportStore::in_memory();
    run_once(pool, &store, WorkerSource::Sipam).await
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn sipam_source_and_worker_are_seeded_enabled_and_approved(pool: PgPool) {
    let source: (bool, String, String, i32, i32, i32, String, String, String) = sqlx::query_as(
        "SELECT enabled, license_status, auth_mode, refresh_interval_secs,
                daily_budget, stale_after_secs, category, license, attribution
         FROM source_catalog WHERE key = 'SIPAM'",
    )
    .fetch_one(&pool)
    .await
    .expect("SIPAM source row");
    assert!(source.0, "SIPAM is enabled");
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "FREE_NO_KEY");
    assert_eq!(source.3, 2_592_000, "monthly cadence");
    assert_eq!(source.4, 30, "daily fetch budget");
    assert_eq!(source.5, 3_888_000, "45-day stale window");
    assert_eq!(source.6, "MARITIME");
    assert_eq!(source.7, "CC BY 3.0 PL");
    assert_eq!(
        source.8,
        "Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)"
    );

    let worker: (bool, String, String, String, bool, bool) = sqlx::query_as(
        "SELECT enabled, fetch_mode, schedule, endpoint, needs_network, needs_secrets
         FROM worker_catalog WHERE worker = 'sipam-maritime'",
    )
    .fetch_one(&pool)
    .await
    .expect("sipam-maritime worker row");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_JSON");
    assert_eq!(worker.2, "2592000s");
    assert_eq!(worker.3, "https://ogc.sipam.gov.pl/geoserver/SIPAM/ows");
    assert!(worker.4);
    assert!(!worker.5, "SIPAM needs no secrets");

    let freshness: String = sqlx::query_scalar(
        "SELECT data_freshness FROM source_freshness WHERE source_key = 'SIPAM'",
    )
    .fetch_one(&pool)
    .await
    .expect("SIPAM freshness row");
    assert_eq!(freshness, "MONTHLY");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn full_run_upserts_all_fourteen_layers_with_factual_attributes(pool: PgPool) {
    let mock = MockSipam::start(default_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_sipam(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 14);
    assert_eq!(stats.changed, 14);
    assert!(!stats.skipped);

    type Row = (
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        i32,
        bool,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT dataset, external_id, feature_type, source, name, name_short,
                status, ST_SRID(geom), ST_IsValid(geom)
         FROM external_maritime_features
         ORDER BY dataset",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), ALL_LAYERS.len());
    for row in &rows {
        assert_eq!(row.3, "SIPAM");
        assert_eq!(row.7, 4326, "{} is stored in EPSG:4326", row.0);
        assert!(row.8, "{} geometry is valid", row.0);
    }

    let expected: BTreeMap<&str, &str> = ALL_LAYERS.into_iter().collect();
    for (dataset, external_id, feature_type, _, name, name_short, status, _, _) in &rows {
        assert_eq!(
            feature_type,
            expected.get(dataset.as_str()).copied().unwrap_or_default(),
            "feature_type for {dataset}"
        );
        assert!(name.is_some(), "{dataset} has a name");
        assert!(name_short.is_some(), "{dataset} has a short name");
        if dataset == "Morskie_farmy_wiatrowe" {
            assert_eq!(status.as_deref(), Some("planning"));
        } else {
            assert_eq!(status.as_deref(), Some("legal_force"));
        }
        assert!(!external_id.is_empty());
    }

    let eez = rows.iter().find(|row| row.0 == "a_view_eez").unwrap();
    assert_eq!(eez.1, "mgm.eez.test", "eez_id is the fallback ID");
    let port = rows.iter().find(|row| row.0 == "a_view_port").unwrap();
    assert_eq!(port.1, "mgm.por.test", "port_id is the fallback ID");
    let wreck = rows.iter().find(|row| row.0 == "a_view_wreck").unwrap();
    assert_eq!(wreck.1, "mgm.wre.test", "wreck_id is the fallback ID");
    let wind = rows
        .iter()
        .find(|row| row.0 == "Morskie_farmy_wiatrowe")
        .unwrap();
    assert_eq!(wind.1, "mgm.owf.test", "owf_id is the fallback ID");
    assert_eq!(wind.6.as_deref(), Some("planning"));

    let wreck_type: String = sqlx::query_scalar(
        "SELECT GeometryType(geom) FROM external_maritime_features
         WHERE dataset = 'a_view_wreck'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        wreck_type, "POINT",
        "non-polygon source geometries stay single; ST_Multi is only for polygons"
    );

    let (license, attribution, confidence, country): (String, String, String, Option<String>) =
        sqlx::query_as(
            "SELECT license, attribution, confidence, country
         FROM external_maritime_features WHERE dataset = 'a_view_eez'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(license, "CC BY 3.0 PL");
    assert_eq!(
        attribution,
        "Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)"
    );
    assert_eq!(confidence, "HIGH");
    assert_eq!(country.as_deref(), Some("PL"));

    let forbidden: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features
         WHERE attributes ?| ARRAY['description','comments','notes','additional_description']",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(forbidden, 0, "no NC-SA free-text key reaches attributes");
    let all_attributes: String = sqlx::query_scalar(
        "SELECT coalesce(string_agg(attributes::text, ' '), '')
         FROM external_maritime_features",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    for marker in ["NC-SA description", "NC-SA comments", "NC-SA notes"] {
        assert!(
            !all_attributes.contains(marker),
            "NC-SA text must not be stored: {marker}"
        );
    }

    let cache: Vec<String> = sqlx::query_scalar(
        "SELECT request_key FROM fetch_cache WHERE source_key = 'SIPAM' ORDER BY request_key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(cache.len(), 14);
    assert!(cache.contains(&"wfs:a_view_eez:4326".to_string()));
    assert!(cache.contains(&"wfs:Morskie_farmy_wiatrowe:4326".to_string()));
    let short_hashes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM fetch_cache
         WHERE source_key = 'SIPAM' AND length(content_sha256) = 64",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(short_hashes, 14);

    let (last_success, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'SIPAM'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(last_success.is_some());
    assert!(last_error.is_none());

    let (heartbeat, run_status): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'sipam-maritime'),
                (SELECT status FROM worker_runs WHERE worker = 'sipam-maritime'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "OK");
    assert_eq!(run_status, "OK");

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 14, "one first page per layer");
    for request in &requests {
        assert_eq!(
            query_param(request, "srsName").as_deref(),
            Some("EPSG:4326")
        );
        assert_eq!(query_param(request, "count").as_deref(), Some("500"));
        assert_eq!(
            query_param(request, "request").as_deref(),
            Some("GetFeature")
        );
        assert_eq!(
            query_param(request, "sortBy").as_deref(),
            Some("full_name"),
            "GeoServer needs a manual sort for startIndex on views without a primary key"
        );
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn pagination_fetches_every_page_for_a_layer(pool: PgPool) {
    let mut layers = default_layers();
    layers.insert(
        "a_view_port".to_string(),
        LayerReply {
            page_size: Some(2),
            ..LayerReply::features(vec![
                port_feature("mgm.por.1", "Port 1"),
                port_feature("mgm.por.2", "Port 2"),
                port_feature("mgm.por.3", "Port 3"),
            ])
        },
    );
    let mock = MockSipam::start(layers).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_sipam(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 16, "thirteen layers plus three port features");
    assert_eq!(stats.changed, 16);

    let ports: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM external_maritime_features
         WHERE dataset = 'a_view_port' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ports, ["mgm.por.1", "mgm.por.2", "mgm.por.3"]);

    let port_requests: Vec<String> = mock
        .requests()
        .await
        .into_iter()
        .filter(|request| query_param(request, "typeName").as_deref() == Some("SIPAM:a_view_port"))
        .collect();
    assert_eq!(port_requests.len(), 2);
    assert_eq!(
        query_param(&port_requests[0], "startIndex").as_deref(),
        Some("0")
    );
    assert_eq!(
        query_param(&port_requests[1], "startIndex").as_deref(),
        Some("2")
    );
    for request in &port_requests {
        assert_eq!(query_param(request, "sortBy").as_deref(), Some("full_name"));
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_failed_layer_keeps_its_rows_and_records_a_partial_failure(pool: PgPool) {
    let mock = MockSipam::start(default_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_sipam(&pool).await.unwrap().unwrap();

    let port_before: (String, Option<String>, DateTime<Utc>) = sqlx::query_as(
        "SELECT external_id, name, fetched_at FROM external_maritime_features
         WHERE dataset = 'a_view_port'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let last_success_before: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT last_success_at FROM source_freshness WHERE source_key = 'SIPAM'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    for (dataset, _) in ALL_LAYERS {
        if dataset == "a_view_port" {
            continue;
        }
        mock.set_layer(
            dataset,
            LayerReply::features(vec![feature(
                json!({
                    "full_name": format!("Updated {dataset}"),
                    "legal_status": "legal_force",
                    "sys_uuid": format!("00000000-0000-4000-8000-{:012}", dataset.len()),
                }),
                point(18.5, 55.0),
            )]),
        )
        .await;
    }
    mock.set_layer(
        "a_view_port",
        LayerReply::status("500 Internal Server Error"),
    )
    .await;

    let error = run_sipam(&pool)
        .await
        .expect_err("a failed layer makes the run a partial failure");
    let text = format!("{error:#}");
    assert!(
        text.contains("a_view_port"),
        "the failure names the failed layer: {text}"
    );

    let port_after: (String, Option<String>, DateTime<Utc>) = sqlx::query_as(
        "SELECT external_id, name, fetched_at FROM external_maritime_features
         WHERE dataset = 'a_view_port'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(port_after.0, port_before.0);
    assert_eq!(port_after.1, port_before.1);
    assert_eq!(
        port_after.2, port_before.2,
        "a failed layer is not rewritten or pruned"
    );

    let eez_name: String = sqlx::query_scalar(
        "SELECT name FROM external_maritime_features WHERE dataset = 'a_view_eez'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(eez_name, "Updated a_view_eez", "healthy layers still sync");

    let (last_success_after, last_error): (Option<DateTime<Utc>>, Option<String>) = sqlx::query_as(
        "SELECT last_success_at, last_error FROM source_freshness WHERE source_key = 'SIPAM'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        last_success_after, last_success_before,
        "a partial failure does not advance last_success_at"
    );
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("a_view_port")),
        "source freshness records the partial failure: {last_error:?}"
    );

    let (heartbeat, run_status): (String, String) = sqlx::query_as(
        "SELECT (SELECT status FROM worker_heartbeats WHERE worker = 'sipam-maritime'),
                (SELECT status FROM worker_runs WHERE worker = 'sipam-maritime'
                 ORDER BY id DESC LIMIT 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(heartbeat, "FAILED");
    assert_eq!(run_status, "FAILED");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn prune_runs_only_after_a_complete_layer_and_at_half_of_current(pool: PgPool) {
    let mut layers = default_layers();
    layers.insert(
        "a_view_port".to_string(),
        LayerReply::features(vec![
            port_feature("mgm.por.1", "Port 1"),
            port_feature("mgm.por.2", "Port 2"),
            port_feature("mgm.por.3", "Port 3"),
            port_feature("mgm.por.4", "Port 4"),
        ]),
    );
    let mock = MockSipam::start(layers).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_sipam(&pool).await.unwrap().unwrap();

    // One of four is below the 50% guard: upsert the one row, keep the rest.
    mock.set_layer(
        "a_view_port",
        LayerReply::features(vec![port_feature("mgm.por.1", "Port 1 second")]),
    )
    .await;
    run_sipam(&pool).await.unwrap().unwrap();
    let after_one: (i64, String) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_maritime_features
                 WHERE dataset = 'a_view_port'),
                (SELECT name FROM external_maritime_features
                 WHERE dataset = 'a_view_port' AND external_id = 'mgm.por.1')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(after_one.0, 4, "the 50% guard keeps the old rows");
    assert_eq!(after_one.1, "Port 1 second");

    // Two of four is exactly 50%: the complete layer may prune the missing rows.
    mock.set_layer(
        "a_view_port",
        LayerReply::features(vec![
            port_feature("mgm.por.1", "Port 1 third"),
            port_feature("mgm.por.2", "Port 2 third"),
        ]),
    )
    .await;
    run_sipam(&pool).await.unwrap().unwrap();
    let ports: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM external_maritime_features
         WHERE dataset = 'a_view_port' ORDER BY external_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ports, ["mgm.por.1", "mgm.por.2"]);
    let eez_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM external_maritime_features WHERE dataset = 'a_view_eez'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(eez_rows, 1, "other layers are never pruned by a port sync");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn repeated_runs_are_idempotent(pool: PgPool) {
    let mock = MockSipam::start(default_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;

    run_sipam(&pool).await.unwrap().unwrap();
    run_sipam(&pool).await.unwrap().unwrap();

    let (rows, datasets, cache): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM external_maritime_features),
                (SELECT count(DISTINCT external_id) FROM external_maritime_features),
                (SELECT count(*) FROM fetch_cache WHERE source_key = 'SIPAM')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(rows, 14);
    assert_eq!(datasets, 14);
    assert_eq!(cache, 14, "cache rows are upserted, not duplicated");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn invalid_rows_are_skipped_and_an_all_invalid_layer_fails(pool: PgPool) {
    let mut layers = default_layers();
    layers.insert(
        "a_view_port".to_string(),
        LayerReply::features(vec![
            port_feature("mgm.por.good", "Good port"),
            feature(json!({"port_id": "mgm.por.null"}), Value::Null),
            feature(
                json!({"port_id": "mgm.por.projected"}),
                point(500_000.0, 700_000.0),
            ),
        ]),
    );
    let mock = MockSipam::start(layers).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let stats = run_sipam(&pool).await.unwrap().unwrap();
    assert_eq!(stats.seen, 16, "all returned features are counted");
    assert_eq!(stats.changed, 14, "only valid rows are stored");
    let ports: Vec<String> = sqlx::query_scalar(
        "SELECT external_id FROM external_maritime_features WHERE dataset = 'a_view_port'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(ports, ["mgm.por.good"]);

    let wreck_before: DateTime<Utc> = sqlx::query_scalar(
        "SELECT fetched_at FROM external_maritime_features WHERE dataset = 'a_view_wreck'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    mock.set_layer(
        "a_view_wreck",
        LayerReply::features(vec![feature(
            json!({"wreck_id": "mgm.wre.null"}),
            Value::Null,
        )]),
    )
    .await;

    let error = run_sipam(&pool)
        .await
        .expect_err("a layer with no usable geometry must fail");
    let text = format!("{error:#}");
    assert!(
        text.contains("a_view_wreck") && text.contains("no usable features"),
        "unexpected error: {text}"
    );

    let wreck_after: (i64, DateTime<Utc>) = sqlx::query_as(
        "SELECT count(*), max(fetched_at) FROM external_maritime_features
         WHERE dataset = 'a_view_wreck'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(wreck_after.0, 1, "the failed layer keeps its row");
    assert_eq!(
        wreck_after.1, wreck_before,
        "the failed layer is not rewritten or pruned"
    );

    let last_error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM source_freshness WHERE source_key = 'SIPAM'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        last_error
            .as_deref()
            .is_some_and(|message| message.contains("a_view_wreck")),
        "unexpected last_error: {last_error:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn html_alias_and_projected_crs_fail_closed(pool: PgPool) {
    let mut layers = BTreeMap::new();
    for (dataset, _) in ALL_LAYERS {
        layers.insert(
            dataset.to_string(),
            LayerReply {
                raw_body: Some(b"<!DOCTYPE html><html><body>SIPAM homepage</body></html>".to_vec()),
                ..LayerReply::features(Vec::new())
            },
        );
    }
    let mock = MockSipam::start(layers).await;
    configure_source(&pool, &mock.base_url, 0).await;

    let error = run_sipam(&pool)
        .await
        .expect_err("an HTML 200 is never an empty FeatureCollection");
    assert!(
        format!("{error:#}").contains("not a GeoJSON FeatureCollection"),
        "unexpected error: {error:#}"
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_maritime_features")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);

    let mut layers = default_layers();
    for reply in layers.values_mut() {
        reply.crs = Some("urn:ogc:def:crs:EPSG::2180");
    }
    let projected = MockSipam::start(layers).await;
    configure_source(&pool, &projected.base_url, 0).await;
    let error = run_sipam(&pool)
        .await
        .expect_err("EPSG:2180 metre coordinates must be rejected");
    assert!(
        format!("{error:#}").contains("EPSG:4326"),
        "unexpected error: {error:#}"
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM external_maritime_features")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn a_self_intersecting_polygon_is_made_valid_and_multi(pool: PgPool) {
    let mut layers = default_layers();
    layers.insert(
        "a_view_port".to_string(),
        LayerReply::features(vec![feature(
            json!({
                "port_id": "mgm.por.bowtie",
                "full_name": "Bowtie port",
                "legal_status": "legal_force",
            }),
            json!({
                "type": "Polygon",
                "coordinates": [[
                    [18.0, 55.0], [18.2, 55.2], [18.2, 55.0], [18.0, 55.2], [18.0, 55.0]
                ]],
            }),
        )]),
    );
    let mock = MockSipam::start(layers).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_sipam(&pool).await.unwrap().unwrap();

    let (kind, valid): (String, bool) = sqlx::query_as(
        "SELECT GeometryType(geom), ST_IsValid(geom)
         FROM external_maritime_features WHERE dataset = 'a_view_port'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(kind, "MULTIPOLYGON");
    assert!(valid, "ST_MakeValid repairs the self-intersection");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn never_writes_uke_c11_or_amateur_tables(pool: PgPool) {
    sqlx::raw_sql(
        "CREATE FUNCTION reject_maritime_write() RETURNS trigger
         LANGUAGE plpgsql AS $$
         BEGIN
             RAISE EXCEPTION 'maritime worker wrote to %', TG_TABLE_NAME;
         END
         $$;
         CREATE TRIGGER reject_stations_write BEFORE INSERT OR UPDATE OR DELETE
             ON stations FOR EACH ROW EXECUTE FUNCTION reject_maritime_write();
         CREATE TRIGGER reject_network_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON network_sites FOR EACH ROW EXECUTE FUNCTION reject_maritime_write();
         CREATE TRIGGER reject_broadcast_networks_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_networks FOR EACH ROW EXECUTE FUNCTION reject_maritime_write();
         CREATE TRIGGER reject_broadcast_sites_write BEFORE INSERT OR UPDATE OR DELETE
             ON broadcast_sites FOR EACH ROW EXECUTE FUNCTION reject_maritime_write();
         CREATE TRIGGER reject_amateur_nodes_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_nodes FOR EACH ROW EXECUTE FUNCTION reject_maritime_write();
         CREATE TRIGGER reject_amateur_talkgroups_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_talkgroups FOR EACH ROW EXECUTE FUNCTION reject_maritime_write();
         CREATE TRIGGER reject_amateur_reflectors_write BEFORE INSERT OR UPDATE OR DELETE
             ON amateur_reflectors FOR EACH ROW EXECUTE FUNCTION reject_maritime_write();",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mock = MockSipam::start(default_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;
    run_sipam(&pool)
        .await
        .expect("the SIPAM worker must not touch UKE, C11, or C8a tables")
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
    let mock = MockSipam::start(default_layers()).await;
    configure_source(&pool, &mock.base_url, 0).await;

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'SIPAM'")
        .execute(&pool)
        .await
        .unwrap();
    let error = run_sipam(&pool).await.expect_err("disabled source fails");
    assert!(
        error.to_string().contains("disabled"),
        "unexpected error: {error}"
    );
    assert!(mock.requests().await.is_empty(), "no request is attempted");

    sqlx::query(
        "UPDATE source_catalog SET enabled = true, license_status = 'pending' WHERE key = 'SIPAM'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = run_sipam(&pool).await.expect_err("unapproved source fails");
    assert!(
        error.to_string().contains("not approved"),
        "unexpected error: {error}"
    );
    assert!(mock.requests().await.is_empty(), "no request is attempted");
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn budget_is_reserved_once_and_blocks_a_second_run(pool: PgPool) {
    let mock = MockSipam::start(default_layers()).await;
    configure_source(&pool, &mock.base_url, 3_600).await;

    run_sipam(&pool).await.unwrap().unwrap();
    let requests_after_first = mock.requests().await.len();
    assert_eq!(requests_after_first, 14);

    let skipped = run_sipam(&pool).await.unwrap().unwrap();
    assert!(skipped.skipped, "the second run is inside the hour window");
    assert_eq!(
        mock.requests().await.len(),
        requests_after_first,
        "a skipped run makes no network request"
    );

    let (used_today, limit, heartbeat): (i64, Option<i64>, String) = sqlx::query_as(
        "SELECT (SELECT used_today FROM fetch_budget WHERE source_key = 'SIPAM'),
                (SELECT daily_limit FROM fetch_budget WHERE source_key = 'SIPAM'),
                (SELECT status FROM worker_heartbeats WHERE worker = 'sipam-maritime')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        used_today, 1,
        "one reservation covers the whole 14-layer sync"
    );
    assert_eq!(limit, Some(30));
    assert_eq!(heartbeat, "DEGRADED");
}
