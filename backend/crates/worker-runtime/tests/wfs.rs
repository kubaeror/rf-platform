//! Offline tests for the shared WFS 2.0 GeoJSON client.
//!
//! Every request goes to a loopback mock server; the live SIPAM host is never
//! contacted. The checked-in fixtures are trimmed SIPAM responses.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use worker_runtime::sources::wfs;

const USER_AGENT: &str = "rf-platform-sipam-test/0.1";

#[derive(Clone)]
struct MockReply {
    status: &'static str,
    body: Vec<u8>,
    headers: Vec<(&'static str, &'static str)>,
    delay: Duration,
}

impl MockReply {
    fn ok(body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            body,
            headers: Vec::new(),
            delay: Duration::ZERO,
        }
    }

    fn delayed_ok(body: Vec<u8>, delay: Duration) -> Self {
        Self {
            delay,
            ..Self::ok(body)
        }
    }

    fn status(status: &'static str) -> Self {
        Self {
            status,
            body: Vec::new(),
            headers: Vec::new(),
            delay: Duration::ZERO,
        }
    }

    fn retry_after(status: &'static str, retry_after: &'static str) -> Self {
        Self {
            status,
            body: Vec::new(),
            headers: vec![("Retry-After", retry_after)],
            delay: Duration::ZERO,
        }
    }
}

struct MockWfs {
    base_url: String,
    requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for MockWfs {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl MockWfs {
    async fn start(replies: Vec<MockReply>) -> Self {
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
                    captured.lock().await.push(request);

                    let reply = {
                        let mut replies = shared_replies.lock().await;
                        if replies.is_empty() {
                            MockReply::status("500 Internal Server Error")
                        } else {
                            replies.remove(0)
                        }
                    };
                    if !reply.delay.is_zero() {
                        tokio::time::sleep(reply.delay).await;
                    }
                    let mut head = format!(
                        "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                        reply.status,
                        reply.body.len()
                    );
                    for (name, value) in &reply.headers {
                        head.push_str(&format!("{name}: {value}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes()).await;
                    let _ = stream.write_all(&reply.body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        Self {
            base_url: format!("http://{address}"),
            requests,
            task,
        }
    }

    async fn requests(&self) -> Vec<String> {
        self.requests.lock().await.clone()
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

fn point_feature(lon: f64, lat: f64) -> Value {
    json!({
        "type": "Feature",
        "geometry": {"type": "Point", "coordinates": [lon, lat]},
        "properties": {},
    })
}

fn collection(features: Vec<Value>, number_matched: u64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "type": "FeatureCollection",
        "features": features,
        "numberMatched": number_matched,
        "numberReturned": features.len(),
        "crs": {
            "type": "name",
            "properties": {"name": "urn:ogc:def:crs:EPSG::4326"},
        },
    }))
    .unwrap()
}

async fn fetch(mock: &MockWfs, type_name: &str) -> anyhow::Result<wfs::FeatureCollection> {
    let url = wfs::layer_url(&mock.base_url, type_name, 0).unwrap();
    let client = wfs::client(USER_AGENT).unwrap();
    wfs::fetch_features(&client, &url, USER_AGENT, None).await
}

#[tokio::test]
async fn parses_the_eez_fixture_and_sends_4326_json_headers() {
    let mock = MockWfs::start(vec![MockReply::ok(
        include_bytes!("fixtures/c12/sipam_eez.json").to_vec(),
    )])
    .await;

    let collection = fetch(&mock, "SIPAM:a_view_eez").await.unwrap();
    assert_eq!(collection.features.len(), 1);
    assert_eq!(collection.number_matched, 1);
    assert_eq!(collection.number_returned, 1);
    assert_eq!(collection.sha256.len(), 64);

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    let lower = request.to_ascii_lowercase();
    assert!(
        lower.contains("accept: application/json"),
        "the client requests GeoJSON: {request}"
    );
    assert!(
        request.contains(USER_AGENT),
        "the client sends its user agent: {request}"
    );
    assert_eq!(
        query_param(request, "service").as_deref(),
        Some("WFS"),
        "WFS service parameter"
    );
    assert_eq!(
        query_param(request, "version").as_deref(),
        Some("2.0.0"),
        "WFS 2.0 parameter"
    );
    assert_eq!(
        query_param(request, "request").as_deref(),
        Some("GetFeature")
    );
    assert_eq!(
        query_param(request, "typeName").as_deref(),
        Some("SIPAM:a_view_eez")
    );
    assert_eq!(
        query_param(request, "outputFormat").as_deref(),
        Some("application/json")
    );
    assert_eq!(
        query_param(request, "srsName").as_deref(),
        Some("EPSG:4326")
    );
    assert_eq!(query_param(request, "count").as_deref(), Some("500"));
    assert_eq!(query_param(request, "startIndex").as_deref(), Some("0"));
}

#[tokio::test]
async fn rejects_a_200_html_homepage() {
    let mock = MockWfs::start(vec![MockReply::ok(
        include_bytes!("fixtures/c12/sipam_alias_html.html").to_vec(),
    )])
    .await;

    let error = fetch(&mock, "SIPAM:a_view_eez")
        .await
        .expect_err("an HTML homepage is not a WFS collection");
    let text = format!("{error:#}");
    assert!(
        text.contains("not a GeoJSON FeatureCollection"),
        "the host trap must fail closed: {text}"
    );
    assert!(!text.is_empty());
}

#[tokio::test]
async fn rejects_a_wfs_hits_xml_response() {
    let mock = MockWfs::start(vec![MockReply::ok(
        include_bytes!("fixtures/c12/sipam_hits.xml").to_vec(),
    )])
    .await;

    let error = fetch(&mock, "SIPAM:a_view_port")
        .await
        .expect_err("resultType=hits XML is not a GeoJSON collection");
    let text = format!("{error:#}");
    assert!(
        text.contains("not a GeoJSON FeatureCollection"),
        "XML must never parse as an empty collection: {text}"
    );
}

#[test]
fn rejects_non_4326_crs_and_missing_crs() {
    let mut value: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/sipam_eez.json")).unwrap();
    value["crs"]["properties"]["name"] = json!("urn:ogc:def:crs:EPSG::2180");
    let error = wfs::parse_page(&serde_json::to_vec(&value).unwrap())
        .expect_err("EPSG:2180 is the SIPAM default and must be rejected");
    assert!(
        format!("{error:#}").contains("EPSG:4326"),
        "unexpected error: {error:#}"
    );

    value["crs"] = Value::Null;
    let error = wfs::parse_page(&serde_json::to_vec(&value).unwrap())
        .expect_err("a collection without a CRS cannot prove 4326");
    assert!(
        format!("{error:#}").contains("crs"),
        "unexpected error: {error:#}"
    );
}

#[test]
fn rejects_a_collection_without_number_matched() {
    let mut value: Value =
        serde_json::from_slice(include_bytes!("fixtures/c12/sipam_eez.json")).unwrap();
    value.as_object_mut().unwrap().remove("numberMatched");
    let error = wfs::parse_page(&serde_json::to_vec(&value).unwrap())
        .expect_err("pagination requires numberMatched");
    assert!(
        format!("{error:#}").contains("numberMatched"),
        "unexpected error: {error:#}"
    );
}

#[tokio::test]
async fn paginates_with_start_index_and_hashes_every_body() {
    let first = collection(
        vec![point_feature(18.0, 55.0), point_feature(19.0, 55.0)],
        3,
    );
    let second = collection(vec![point_feature(20.0, 55.0)], 3);
    let first_hash = wfs::parse_page(&first).unwrap().sha256;
    let mock = MockWfs::start(vec![MockReply::ok(first), MockReply::ok(second)]).await;

    let collection = fetch(&mock, "SIPAM:a_view_port").await.unwrap();
    assert_eq!(collection.features.len(), 3);
    assert_eq!(collection.number_matched, 3);
    assert_eq!(collection.number_returned, 3);
    assert_ne!(
        collection.sha256, first_hash,
        "the snapshot hash covers every page"
    );

    let requests = mock.requests().await;
    assert_eq!(requests.len(), 2, "two pages are fetched");
    assert_eq!(
        query_param(&requests[0], "startIndex").as_deref(),
        Some("0")
    );
    assert_eq!(
        query_param(&requests[1], "startIndex").as_deref(),
        Some("2"),
        "startIndex advances by the number of features returned"
    );
    assert_eq!(query_param(&requests[1], "count").as_deref(), Some("500"));
}

#[tokio::test]
async fn a_failed_second_page_retries_then_aborts_the_whole_layer() {
    let first = collection(vec![point_feature(18.0, 55.0)], 2);
    let mock = MockWfs::start(vec![
        MockReply::ok(first),
        MockReply::status("500 Internal Server Error"),
    ])
    .await;

    let error = fetch(&mock, "SIPAM:a_view_port")
        .await
        .expect_err("a failed page must not yield a partial collection");
    let text = format!("{error:#}");
    assert!(text.contains("500"), "unexpected error: {text}");
    assert!(
        text.contains("after 3 attempts"),
        "two retries are exhausted before aborting: {text}"
    );
    assert_eq!(
        mock.requests().await.len(),
        4,
        "one first page plus three attempts at the failed second page"
    );
}

#[tokio::test]
async fn retries_a_5xx_response_then_succeeds() {
    let mock = MockWfs::start(vec![
        MockReply::status("500 Internal Server Error"),
        MockReply::ok(include_bytes!("fixtures/c12/sipam_eez.json").to_vec()),
    ])
    .await;

    let collection = fetch(&mock, "SIPAM:a_view_eez").await.unwrap();
    assert_eq!(collection.features.len(), 1);
    assert_eq!(mock.requests().await.len(), 2);
}

#[tokio::test]
async fn gives_up_after_two_retries_on_5xx() {
    let mock = MockWfs::start(vec![
        MockReply::status("500 Internal Server Error"),
        MockReply::status("502 Bad Gateway"),
        MockReply::status("503 Service Unavailable"),
    ])
    .await;

    let error = fetch(&mock, "SIPAM:a_view_eez")
        .await
        .expect_err("three server errors exhaust the attempts");
    let text = format!("{error:#}");
    assert!(
        text.contains("after 3 attempts"),
        "unexpected error: {text}"
    );
    assert_eq!(mock.requests().await.len(), 3);
}

#[tokio::test]
async fn retries_a_timeout_then_succeeds() {
    let fixture = include_bytes!("fixtures/c12/sipam_eez.json").to_vec();
    let mock = MockWfs::start(vec![
        MockReply::delayed_ok(fixture.clone(), Duration::from_millis(100)),
        MockReply::ok(fixture),
    ])
    .await;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(30))
        .build()
        .unwrap();
    let url = wfs::layer_url(&mock.base_url, "SIPAM:a_view_eez", 0).unwrap();

    let collection = wfs::fetch_features(&client, &url, USER_AGENT, None)
        .await
        .unwrap();
    assert_eq!(collection.features.len(), 1);
    assert_eq!(mock.requests().await.len(), 2);
}

#[tokio::test]
async fn honors_a_short_retry_after_on_429() {
    let mock = MockWfs::start(vec![
        MockReply::retry_after("429 Too Many Requests", "0"),
        MockReply::ok(include_bytes!("fixtures/c12/sipam_eez.json").to_vec()),
    ])
    .await;

    let collection = fetch(&mock, "SIPAM:a_view_eez").await.unwrap();
    assert_eq!(collection.features.len(), 1);
    assert_eq!(mock.requests().await.len(), 2);
}

#[tokio::test]
async fn does_not_hammer_a_long_retry_after_on_429() {
    let mock = MockWfs::start(vec![MockReply::retry_after("429 Too Many Requests", "120")]).await;

    let error = fetch(&mock, "SIPAM:a_view_eez")
        .await
        .expect_err("a long Retry-After is honored by failing to the outer retry");
    let text = format!("{error:#}");
    assert!(text.contains("retry after"), "unexpected error: {text}");
    assert_eq!(
        mock.requests().await.len(),
        1,
        "no immediate request is sent before the Retry-After window"
    );
}

#[tokio::test]
async fn does_not_retry_other_4xx_responses() {
    let mock = MockWfs::start(vec![MockReply::status("400 Bad Request")]).await;

    let error = fetch(&mock, "SIPAM:a_view_eez")
        .await
        .expect_err("a 400 is a permanent request error");
    assert!(
        format!("{error:#}").contains("400"),
        "unexpected error: {error:#}"
    );
    assert_eq!(mock.requests().await.len(), 1);
}

#[tokio::test]
async fn a_number_matched_change_aborts_pagination() {
    let first = collection(vec![point_feature(18.0, 55.0)], 2);
    let second = collection(vec![point_feature(19.0, 55.0)], 3);
    let mock = MockWfs::start(vec![MockReply::ok(first), MockReply::ok(second)]).await;

    let error = fetch(&mock, "SIPAM:a_view_port")
        .await
        .expect_err("a moving numberMatched is inconsistent");
    assert!(
        format!("{error:#}").contains("numberMatched"),
        "unexpected error: {error:#}"
    );
}

#[tokio::test]
async fn an_empty_page_before_number_matched_aborts() {
    let first = collection(Vec::new(), 2);
    let mock = MockWfs::start(vec![MockReply::ok(first)]).await;

    let error = fetch(&mock, "SIPAM:a_view_port")
        .await
        .expect_err("a stalled page must abort instead of looping");
    let text = format!("{error:#}");
    assert!(
        text.contains("no features") || text.contains("pagination"),
        "unexpected error: {text}"
    );
}
