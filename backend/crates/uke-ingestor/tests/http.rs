//! HTTP retry tests against a local TCP server.
//!
//! The server writes a truncated body and closes the connection, which makes
//! `reqwest` fail while reading the response body rather than while sending
//! the request.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use uke_ingestor::http::CachedBytes;
use uke_ingestor::{Config, HttpClient, IngestError};

/// Thin test adapter over the public cached path (the uncached compatibility
/// methods are intentionally not part of `HttpClient` anymore). Without a
/// pool these requests exercise HTTP/retry/limits only.
trait CachedHttpTestExt {
    async fn download(&self, url: &str) -> Result<Bytes, IngestError>;
}

impl CachedHttpTestExt for HttpClient {
    async fn download(&self, url: &str) -> Result<Bytes, IngestError> {
        match self
            .get_cached_bytes("TEST", "test:request", url, false)
            .await?
        {
            CachedBytes::Modified { bytes, .. } => Ok(bytes),
            CachedBytes::NotModified { .. } => Err(IngestError::Http(
                "unexpected HTTP 304 to unconditional test request".to_string(),
            )),
        }
    }
}

fn config(max_retries: u32) -> Config {
    Config::from_lookup(|key| match key {
        "INGEST_MAX_RETRIES" => Some(max_retries.to_string()),
        "INGEST_HTTP_TIMEOUT_SECS" => Some("5".to_string()),
        _ => None,
    })
    .expect("test configuration")
}

fn config_with_download_limit(max_retries: u32, max_download_bytes: u64) -> Config {
    Config::from_lookup(|key| match key {
        "INGEST_MAX_RETRIES" => Some(max_retries.to_string()),
        "INGEST_HTTP_TIMEOUT_SECS" => Some("5".to_string()),
        "INGEST_MAX_DOWNLOAD_BYTES" => Some(max_download_bytes.to_string()),
        _ => None,
    })
    .expect("test configuration")
}

struct MockResponse {
    status: &'static str,
    declared_len: Option<usize>,
    body: &'static [u8],
}

async fn start_server(responses: Vec<MockResponse>) -> (String, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let address = listener.local_addr().expect("listener address");
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&connections);

    let handle = tokio::spawn(async move {
        let mut index = 0;
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            counter.fetch_add(1, Ordering::SeqCst);

            // Read the request headers before replying so closing the socket
            // does not reset the connection before the response is consumed.
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                match socket.read(&mut buffer).await {
                    Ok(0) => break,
                    Ok(read) => {
                        request.extend_from_slice(&buffer[..read]);
                        if request.windows(4).any(|window| window == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }

            let response = responses
                .get(index)
                .or_else(|| responses.last())
                .expect("at least one mock response");
            index += 1;

            let head = match response.declared_len {
                Some(declared_len) => format!(
                    "HTTP/1.1 {}\r\nContent-Length: {declared_len}\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n",
                    response.status
                ),
                None => format!(
                    "HTTP/1.1 {}\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\n",
                    response.status
                ),
            };
            if socket.write_all(head.as_bytes()).await.is_err() {
                continue;
            }
            let _ = socket.write_all(response.body).await;
            let _ = socket.shutdown().await;
        }
    });

    (format!("http://{address}/data"), connections, handle)
}

#[tokio::test]
async fn malformed_url_returns_http_error() {
    let client = HttpClient::new(&config(0)).expect("client");
    let error = client
        .download("not a url")
        .await
        .expect_err("malformed URL should be rejected");

    assert!(matches!(error, IngestError::Http(message) if message.contains("not a url")));
}

#[tokio::test]
async fn retries_when_body_read_fails() {
    let (url, connections, server) = start_server(vec![
        MockResponse {
            status: "200 OK",
            declared_len: Some(128),
            body: b"truncated",
        },
        MockResponse {
            status: "200 OK",
            declared_len: Some(13),
            body: b"complete body",
        },
    ])
    .await;

    let client = HttpClient::new(&config(1)).expect("client");
    let bytes = client.download(&url).await.expect("retry should succeed");

    assert_eq!(bytes, Bytes::from_static(b"complete body"));
    assert_eq!(connections.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
async fn returns_error_after_body_read_retries_are_exhausted() {
    let (url, connections, server) = start_server(vec![MockResponse {
        status: "200 OK",
        declared_len: Some(128),
        body: b"truncated",
    }])
    .await;

    let client = HttpClient::new(&config(1)).expect("client");
    let error = client
        .download(&url)
        .await
        .expect_err("every attempt truncates the body");

    assert!(matches!(error, IngestError::Http(message) if message.contains("failed to read body")));
    assert_eq!(connections.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
async fn http_rejects_content_length_over_limit() {
    let (url, connections, server) = start_server(vec![MockResponse {
        status: "200 OK",
        declared_len: Some(2048),
        body: b"small body",
    }])
    .await;

    let client = HttpClient::new(&config_with_download_limit(3, 1024)).expect("client");
    let error = client
        .download(&url)
        .await
        .expect_err("declared length over the limit must fail");

    assert!(matches!(error, IngestError::Http(message) if message.contains("limit")));
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn http_accepts_content_length_at_limit() {
    let body = b"0123456789abcdef";
    let (url, connections, server) = start_server(vec![MockResponse {
        status: "200 OK",
        declared_len: Some(body.len()),
        body,
    }])
    .await;

    let client =
        HttpClient::new(&config_with_download_limit(3, body.len() as u64)).expect("client");
    let bytes = client
        .download(&url)
        .await
        .expect("declared length exactly at the limit must be accepted");

    assert_eq!(bytes, Bytes::from_static(body));
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn http_accepts_streamed_body_at_limit_without_content_length() {
    let body = b"0123456789abcdef";
    let (url, connections, server) = start_server(vec![MockResponse {
        status: "200 OK",
        declared_len: None,
        body,
    }])
    .await;

    let client =
        HttpClient::new(&config_with_download_limit(3, body.len() as u64)).expect("client");
    let bytes = client
        .download(&url)
        .await
        .expect("streamed body exactly at the limit must be accepted");

    assert_eq!(bytes, Bytes::from_static(body));
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn http_rejects_streamed_body_over_limit_without_content_length() {
    let (url, connections, server) = start_server(vec![MockResponse {
        status: "200 OK",
        declared_len: None,
        body: b"this body is longer than the configured download limit",
    }])
    .await;

    let client = HttpClient::new(&config_with_download_limit(3, 16)).expect("client");
    let error = client
        .download(&url)
        .await
        .expect_err("streamed body over the limit must fail");

    assert!(matches!(error, IngestError::Http(message) if message.contains("limit")));
    assert_eq!(connections.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test]
async fn production_default_retries_a_transient_http_error() {
    let (url, connections, server) = start_server(vec![
        MockResponse {
            status: "503 Service Unavailable",
            declared_len: Some(4),
            body: b"down",
        },
        MockResponse {
            status: "200 OK",
            declared_len: Some(2),
            body: b"ok",
        },
    ])
    .await;

    let default_config = Config::from_lookup(|key| match key {
        "INGEST_HTTP_TIMEOUT_SECS" => Some("5".to_string()),
        _ => None,
    })
    .expect("default configuration");
    assert_eq!(default_config.max_retries, 3);
    let client = HttpClient::new(&default_config).expect("client");
    let bytes = client
        .download(&url)
        .await
        .expect("default retry budget should retry once and succeed");

    assert_eq!(bytes, Bytes::from_static(b"ok"));
    assert_eq!(connections.load(Ordering::SeqCst), 2);
    server.abort();
}
