//! APRS-IS TCP stream integration test against a local mock server.
//!
//! Run with a local PostGIS database:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
//!   cargo test -p live-workers --test aprs_stream -- --ignored`
//!
//! The test never connects to the real APRS-IS network.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use live_workers::config::Config;
use live_workers::context::WorkerContext;
use live_workers::sources::aprs::run_once;

const WEATHER_LINE: &str = "SQ9IAB-13>APU25N,TCPIP*,qAC,T2KA:@040216z4958.89N/02004.33E_000/000g000t033r000p000P000h85b10511op. Rafal QRV SR9OA {UIV32N}";
const MICE_LINE: &str = "OK1ALX-12>TYUQ69,WIDE1-1,WIDE2-1,qAR,OK1LP-1:'+8#l -/]op.Libor@Home QTH";
const TELEMETRY_LINE: &str = "SR9WXL>AKLPRZ,WIDE2-1,qAR,SR9NH:T#012,075,004,000,000,100,00111110";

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

    let config = Arc::new(
        Config::from_lookup(move |key| match key {
            "APRS_ENABLED" => Some("true".to_string()),
            "APRS_SERVER" => Some("127.0.0.1".to_string()),
            "APRS_FALLBACK_SERVER" => Some("127.0.0.1".to_string()),
            "APRS_PORT" => Some(port.to_string()),
            "APRS_CALLSIGN" => Some("SP5ABC".to_string()),
            "APRS_ONCE_SECS" => Some("1".to_string()),
            "APRS_READ_TIMEOUT_SECS" => Some("10".to_string()),
            _ => None,
        })
        .expect("APRS test config"),
    );
    let mut ctx = WorkerContext::new(pool.clone(), config).expect("context");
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
