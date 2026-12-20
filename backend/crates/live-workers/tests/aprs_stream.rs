//! APRS-IS TCP stream integration test against a local mock server.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!   cargo test -p live-workers --test aprs_stream -- --ignored`
//!
//! The test never connects to the real APRS-IS network.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::{Instant, sleep};

use live_workers::config::Config;
use live_workers::context::WorkerContext;
use live_workers::sources::aprs::run_once;

const WEATHER_LINE: &str = "SQ9IAB-13>APU25N,TCPIP*,qAC,T2KA:@040216z4958.89N/02004.33E_000/000g000t033r000p000P000h85b10511op. Rafal QRV SR9OA {UIV32N}";
const MICE_LINE: &str = "OK1ALX-12>TYUQ69,WIDE1-1,WIDE2-1,qAR,OK1LP-1:'+8#l -/]op.Libor@Home QTH";
const TELEMETRY_LINE: &str = "SR9WXL>AKLPRZ,WIDE2-1,qAR,SR9NH:T#012,075,004,000,000,100,00111110";

fn config_for(port: u16, overrides: &[(&str, &str)]) -> Arc<Config> {
    let overrides: Vec<(String, String)> = overrides
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    Arc::new(
        Config::from_lookup(move |key| {
            if let Some((_, value)) = overrides.iter().find(|(name, _)| name == key) {
                return Some(value.clone());
            }
            match key {
                "APRS_ENABLED" => Some("true".to_string()),
                "APRS_SERVER" | "APRS_FALLBACK_SERVER" => Some("127.0.0.1".to_string()),
                "APRS_PORT" => Some(port.to_string()),
                "APRS_CALLSIGN" => Some("SP5ABC".to_string()),
                "APRS_ONCE_SECS" => Some("1".to_string()),
                "APRS_READ_TIMEOUT_SECS" => Some("5".to_string()),
                "APRS_RECONNECT_BASE_MS" => Some("100".to_string()),
                "APRS_HEARTBEAT_SECS" => Some("1".to_string()),
                "APRS_FLUSH_INTERVAL_SECS" => Some("1".to_string()),
                "APRS_MAX_PACKET_AGE_SECS" => Some((365 * 24 * 60 * 60).to_string()),
                _ => None,
            }
        })
        .expect("APRS test config"),
    )
}

/// Accept one connection, send the banner, read the login, and acknowledge it.
async fn accept_and_login(listener: &TcpListener) -> (BufReader<OwnedReadHalf>, OwnedWriteHalf) {
    let (stream, _) = listener.accept().await.expect("accept APRS client");
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    write_half
        .write_all(b"# aprsc 3.0.2-g7b3beb4\r\n")
        .await
        .expect("banner");
    let mut login = String::new();
    reader.read_line(&mut login).await.expect("login line");
    assert!(
        login.starts_with("user SP5ABC pass -1 vers "),
        "unexpected login: {login:?}"
    );
    write_half
        .write_all(b"# logresp SP5ABC unverified, server T2TEST\r\n")
        .await
        .expect("logresp");
    (reader, write_half)
}

async fn heartbeat(pool: &sqlx::PgPool) -> Option<(String, Option<String>)> {
    sqlx::query_as("SELECT status, last_error FROM worker_heartbeats WHERE worker = 'aprs'")
        .fetch_optional(pool)
        .await
        .expect("APRS heartbeat")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_logs_in_reads_fixtures_and_upserts(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept APRS client");
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);

        write_half
            .write_all(b"# aprsc 3.0.2-g7b3beb4\r\n")
            .await
            .expect("banner");

        let mut login = String::new();
        reader.read_line(&mut login).await.expect("login line");
        assert!(
            login.starts_with("user SP5ABC pass -1 vers "),
            "unexpected login: {login:?}"
        );
        assert!(
            login.contains(" filter a/55.2/13.8/48.8/24.8"),
            "unexpected filter: {login:?}"
        );

        write_half
            .write_all(b"# logresp SP5ABC unverified, server T2TEST\r\n")
            .await
            .expect("logresp");
        for line in [WEATHER_LINE, MICE_LINE, TELEMETRY_LINE] {
            write_half
                .write_all(format!("{line}\r\n").as_bytes())
                .await
                .expect("fixture line");
            write_half
                .write_all(b"# heartbeat\r\n")
                .await
                .expect("comment");
        }
        // The --once deadline is one second; keep the session alive until the
        // client closes it so the test exercises a normal deadline, not EOF.
        tokio::time::sleep(Duration::from_secs(2)).await;
    });

    let config = Arc::new(
        Config::from_lookup(move |key| match key {
            "APRS_ENABLED" => Some("true".to_string()),
            "APRS_SERVER" => Some("127.0.0.1".to_string()),
            "APRS_FALLBACK_SERVER" => Some("127.0.0.1".to_string()),
            "APRS_PORT" => Some(port.to_string()),
            "APRS_CALLSIGN" => Some("SP5ABC".to_string()),
            "APRS_ONCE_SECS" => Some("1".to_string()),
            "APRS_READ_TIMEOUT_SECS" => Some("10".to_string()),
            "APRS_FLUSH_INTERVAL_SECS" => Some("1".to_string()),
            "APRS_MAX_PACKET_AGE_SECS" => Some((365 * 24 * 60 * 60).to_string()),
            _ => None,
        })
        .expect("APRS test config"),
    );
    let mut ctx = WorkerContext::new(pool.clone(), config).expect("context");
    ctx.once = true;

    let stats = run_once(&ctx).await.expect("APRS --once stream");

    assert_eq!(stats.seen, 3, "all three fixture packets are accepted");
    assert_eq!(stats.changed, 3);

    type AprsRow = (String, String, Option<f64>, Option<f64>, Option<String>);
    let rows: Vec<AprsRow> = sqlx::query_as(
        "SELECT callsign, packet_type, \
                ST_Y(location::geometry)::float8, ST_X(location::geometry)::float8, \
                weather->>'temp_c' \
         FROM live_aprs ORDER BY callsign",
    )
    .fetch_all(&pool)
    .await
    .expect("live_aprs rows");
    assert_eq!(rows.len(), 3);

    assert_eq!(rows[0].0, "OK1ALX-12");
    assert_eq!(rows[0].1, "POSITION");

    assert_eq!(rows[1].0, "SQ9IAB-13");
    assert_eq!(rows[1].1, "WEATHER");
    assert!((rows[1].2.expect("lat") - 49.9815).abs() < 1e-4);
    assert!((rows[1].3.expect("lon") - 20.0722).abs() < 1e-4);
    assert_eq!(rows[1].4.as_deref(), Some("0.56"));

    assert_eq!(rows[2].0, "SR9WXL");
    assert_eq!(rows[2].1, "TELEMETRY");
    assert!(rows[2].2.is_none());

    let raw: String =
        sqlx::query_scalar("SELECT raw->>'tnc2' FROM live_aprs WHERE callsign = 'SQ9IAB-13'")
            .fetch_one(&pool)
            .await
            .expect("raw line");
    assert_eq!(raw, WEATHER_LINE);

    server.abort();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_stall_degrades_and_reconnects(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();
    let accepted = Arc::new(AtomicUsize::new(0));

    let server_counter = Arc::clone(&accepted);
    let server = tokio::spawn(async move {
        let (_reader, _writer) = accept_and_login(&listener).await;
        server_counter.fetch_add(1, Ordering::SeqCst);
        // Stall without even the 20 s server comment. The client read timeout
        // is one second in this test.
        sleep(Duration::from_secs(2)).await;

        // Accept the reconnect and close immediately so the heartbeat stays
        // DEGRADED rather than being overwritten by a second OK login.
        let (_stream, _) = listener.accept().await.expect("reconnect accepted");
        server_counter.fetch_add(1, Ordering::SeqCst);
    });

    let ctx = WorkerContext::new(
        pool.clone(),
        config_for(
            port,
            &[
                ("APRS_READ_TIMEOUT_SECS", "1"),
                ("APRS_RECONNECT_BASE_MS", "100"),
            ],
        ),
    )
    .expect("context");
    let run_ctx = ctx.clone();
    let run = tokio::spawn(async move { run_once(&run_ctx).await });

    let mut saw_timeout = false;
    let mut saw_reconnect = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let Some((status, error)) = heartbeat(&pool).await else {
            sleep(Duration::from_millis(50)).await;
            continue;
        };
        if status == "DEGRADED"
            && error
                .as_deref()
                .unwrap_or_default()
                .contains("read timeout")
        {
            saw_timeout = true;
        }
        if accepted.load(Ordering::SeqCst) >= 2 {
            saw_reconnect = true;
        }
        if saw_timeout && saw_reconnect {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }

    run.abort();
    server.abort();
    let _ = run.await;
    let _ = server.await;

    assert!(
        saw_timeout,
        "the stalled session must report a read timeout"
    );
    assert!(
        saw_reconnect,
        "the client must reconnect after the read timeout"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_dropped_connection_reconnects_and_reports_ok(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();
    let accepted = Arc::new(AtomicUsize::new(0));

    let server_counter = Arc::clone(&accepted);
    let server = tokio::spawn(async move {
        // First connection drops immediately after the banner.
        let (stream, _) = listener.accept().await.expect("first connection");
        let (_read_half, mut write_half) = stream.into_split();
        write_half
            .write_all(b"# aprsc 3.0.2-g7b3beb4\r\n")
            .await
            .expect("banner");
        drop(write_half);
        server_counter.fetch_add(1, Ordering::SeqCst);

        // Second connection is healthy and keeps sending comments.
        let (_reader, mut writer) = accept_and_login(&listener).await;
        server_counter.fetch_add(1, Ordering::SeqCst);
        for _ in 0..30 {
            writer.write_all(b"# heartbeat\r\n").await.expect("comment");
            sleep(Duration::from_millis(100)).await;
        }
    });

    let ctx = WorkerContext::new(
        pool.clone(),
        config_for(
            port,
            &[
                ("APRS_READ_TIMEOUT_SECS", "4"),
                ("APRS_RECONNECT_BASE_MS", "100"),
                ("APRS_HEARTBEAT_SECS", "1"),
            ],
        ),
    )
    .expect("context");
    let run_ctx = ctx.clone();
    let run = tokio::spawn(async move { run_once(&run_ctx).await });

    let mut saw_ok = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let Some((status, error)) = heartbeat(&pool).await else {
            sleep(Duration::from_millis(50)).await;
            continue;
        };
        if status == "OK" && error.is_none() && accepted.load(Ordering::SeqCst) >= 2 {
            saw_ok = true;
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }

    run.abort();
    server.abort();
    let _ = run.await;
    let _ = server.await;

    assert!(saw_ok, "a healthy reconnect must report OK");
    assert!(accepted.load(Ordering::SeqCst) >= 2);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_fails_after_five_connect_failures(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();
    let accepted = Arc::new(AtomicUsize::new(0));

    let server_counter = Arc::clone(&accepted);
    let server = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.expect("connect attempt");
            server_counter.fetch_add(1, Ordering::SeqCst);
            // Immediately close before the banner: every attempt fails.
            drop(stream);
        }
    });

    let ctx = WorkerContext::new(
        pool.clone(),
        config_for(
            port,
            &[
                ("APRS_READ_TIMEOUT_SECS", "1"),
                ("APRS_RECONNECT_BASE_MS", "10"),
                ("APRS_MAX_RECONNECT_SECS", "100"),
            ],
        ),
    )
    .expect("context");
    let run_ctx = ctx.clone();
    let run = tokio::spawn(async move { run_once(&run_ctx).await });

    let mut failed = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let Some((status, _)) = heartbeat(&pool).await else {
            sleep(Duration::from_millis(25)).await;
            continue;
        };
        if status == "FAILED" && accepted.load(Ordering::SeqCst) >= 5 {
            failed = true;
            break;
        }
        sleep(Duration::from_millis(25)).await;
    }

    run.abort();
    server.abort();
    let _ = run.await;
    let _ = server.await;

    assert!(
        failed,
        "five consecutive connect failures must report FAILED"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_backoff_resets_after_a_stable_session(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();
    let (elapsed_tx, mut elapsed_rx) = tokio::sync::mpsc::channel::<Duration>(1);

    let server = tokio::spawn(async move {
        // Two quick failures: 200 ms then 400 ms backoff.
        for _ in 0..2 {
            let (stream, _) = listener.accept().await.expect("failure connection");
            drop(stream);
        }

        // A stable session resets the streak. Keep a clear margin above the
        // 1 s stability threshold so scheduler jitter cannot flake the test.
        let (_reader, _writer) = accept_and_login(&listener).await;
        sleep(Duration::from_millis(1_400)).await;
        let closed_at = Instant::now();
        drop(_writer);
        drop(_reader);

        let (stream, _) = listener.accept().await.expect("fourth connection");
        let accepted_at = Instant::now();
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        write_half
            .write_all(b"# aprsc 3.0.2-g7b3beb4\r\n")
            .await
            .expect("banner");
        let mut login = String::new();
        reader.read_line(&mut login).await.expect("login line");
        write_half
            .write_all(b"# logresp SP5ABC unverified, server T2TEST\r\n")
            .await
            .expect("logresp");
        let elapsed = accepted_at.duration_since(closed_at);
        let _ = elapsed_tx.send(elapsed).await;
        sleep(Duration::from_secs(2)).await;
    });

    let ctx = WorkerContext::new(
        pool.clone(),
        config_for(
            port,
            &[
                ("APRS_READ_TIMEOUT_SECS", "5"),
                ("APRS_RECONNECT_BASE_MS", "400"),
                ("APRS_MAX_RECONNECT_SECS", "2000"),
                ("APRS_STABLE_SECS", "1"),
                ("APRS_HEARTBEAT_SECS", "60"),
            ],
        ),
    )
    .expect("context");
    let run_ctx = ctx.clone();
    let run = tokio::spawn(async move { run_once(&run_ctx).await });

    let elapsed = tokio::time::timeout(Duration::from_secs(8), elapsed_rx.recv())
        .await
        .expect("fourth connection")
        .expect("elapsed measurement");

    run.abort();
    server.abort();
    let _ = run.await;
    let _ = server.await;

    // 400 ms with reset vs 1 600 ms without reset (third failure): a 900 ms
    // threshold keeps >500 ms slack on both sides under load.
    assert!(
        elapsed < Duration::from_millis(900),
        "stable session must reset backoff to the 400 ms base, got {elapsed:?}"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_reports_a_login_rejection(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();

    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept APRS client");
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        write_half
            .write_all(b"# aprsc 3.0.2-g7b3beb4\r\n")
            .await
            .expect("banner");
        let mut login = String::new();
        reader.read_line(&mut login).await.expect("login line");
        write_half
            .write_all(b"# Login by user not allowed\r\n")
            .await
            .expect("rejection");
    });

    let mut ctx = WorkerContext::new(pool.clone(), config_for(port, &[])).expect("context");
    ctx.once = true;

    let error = run_once(&ctx).await.expect_err("login rejection is fatal");
    assert!(
        error.to_string().contains("login"),
        "unexpected error: {error:#}"
    );

    let status: String =
        sqlx::query_scalar("SELECT status FROM worker_heartbeats WHERE worker = 'aprs'")
            .fetch_one(&pool)
            .await
            .expect("APRS heartbeat");
    assert_eq!(status, "FAILED");

    server.abort();
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_partial_line_survives_flush_ticks(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();

    let server = tokio::spawn(async move {
        let (_reader, mut writer) = accept_and_login(&listener).await;
        writer
            .write_all(b"SP1AKB-7>APRSMC,TCPIP*,qAR,SP1AZ-5:!5354.41N/01414.")
            .await
            .expect("partial line");
        // Cross at least one flush tick before completing the line.
        sleep(Duration::from_millis(1_200)).await;
        writer
            .write_all(b"42E#Dom#AKB\r\n")
            .await
            .expect("line completion");
        for _ in 0..20 {
            writer.write_all(b"# heartbeat\r\n").await.expect("comment");
            sleep(Duration::from_millis(200)).await;
        }
    });

    let ctx = WorkerContext::new(
        pool.clone(),
        config_for(
            port,
            &[
                ("APRS_READ_TIMEOUT_SECS", "5"),
                ("APRS_FLUSH_INTERVAL_SECS", "1"),
                ("APRS_HEARTBEAT_SECS", "60"),
            ],
        ),
    )
    .expect("context");
    let run_ctx = ctx.clone();
    let run = tokio::spawn(async move { run_once(&run_ctx).await });

    let mut seen = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM live_aprs")
            .fetch_one(&pool)
            .await
            .expect("APRS count");
        if count == 1 {
            seen = true;
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }

    run.abort();
    server.abort();
    let _ = run.await;
    let _ = server.await;

    assert!(
        seen,
        "a line split across select iterations must still be parsed"
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn aprs_stream_keepalive_without_lines_degrades(pool: sqlx::PgPool) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock APRS-IS");
    let port = listener.local_addr().expect("mock address").port();

    let server = tokio::spawn(async move {
        let (_reader, _writer) = accept_and_login(&listener).await;
        // No server comment and no data line for the whole observation.
        sleep(Duration::from_secs(3)).await;
    });

    let ctx = WorkerContext::new(
        pool.clone(),
        config_for(
            port,
            &[
                ("APRS_READ_TIMEOUT_SECS", "5"),
                ("APRS_HEARTBEAT_SECS", "1"),
            ],
        ),
    )
    .expect("context");
    let run_ctx = ctx.clone();
    let run = tokio::spawn(async move { run_once(&run_ctx).await });

    let mut degraded = false;
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let Some((status, error)) = heartbeat(&pool).await else {
            sleep(Duration::from_millis(50)).await;
            continue;
        };
        if status == "DEGRADED"
            && error
                .as_deref()
                .unwrap_or_default()
                .contains("no APRS-IS line received yet")
        {
            degraded = true;
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }

    run.abort();
    server.abort();
    let _ = run.await;
    let _ = server.await;

    assert!(
        degraded,
        "a keepalive tick without a received line must not report OK"
    );
}
