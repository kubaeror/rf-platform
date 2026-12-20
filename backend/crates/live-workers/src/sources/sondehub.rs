//! SondeHub radiosonde stream source.
//!
//! SondeHub exposes a presigned MQTT-over-WebSocket endpoint at
//! [`PRESIGNED_URL`]. The worker fetches a fresh URL on every connect and
//! reconnect, subscribes to `SONDEHUB_TOPIC`, and parses each message as
//! Universal Sonde Telemetry. The rate-limited telemetry REST endpoint is
//! deliberately not used.
//!
//! New sondes are accepted when their first position falls inside
//! `SONDEHUB_BBOX`; once accepted, a serial is tracked for up to six hours
//! after its last position so a balloon can be followed after it leaves the
//! box. Each accepted position is written by
//! [`crate::db::upsert_sonde_position`], and a 60 s sweep marks stale sondes
//! `LANDED`.
//!
//! The MQTT options are built from the full presigned URL rather than
//! `MqttOptions::parse_url`: `parse_url` in `rumqttc` 0.25 requires a
//! `client_id` query parameter and keeps only the host, while the WebSocket
//! transport needs the complete URL (host, path, and query).

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use chrono::{DateTime, Duration as ChronoDuration, TimeDelta, Utc};
use reqwest::header::RETRY_AFTER;
use rumqttc::{AsyncClient, Event, MqttOptions, Packet, QoS, SubscribeReasonCode, Transport};
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use tokio::time::{Instant, interval_at};
use uuid::Uuid;

use crate::RunStats;
use crate::config::Bbox;
use crate::context::WorkerContext;
use crate::db::{GeoPoint, sweep_landed, upsert_sonde_position};
use crate::heartbeat::{HeartbeatStatus, upsert_heartbeat};
use crate::redact::{redacted_url, short_error};
use crate::sources::SourceKind;

/// Presigned MQTT-over-WebSocket endpoint.
pub const PRESIGNED_URL: &str = crate::config::DEFAULT_SONDEHUB_PRESIGNED_URL;

/// Minimum spacing between presigned GETs in one process. The presigned GET is
/// an explicit cache exception; it is rate-limited and backed off locally and
/// never written to `fetch_cache` or logs.
const PRESIGNED_MIN_INTERVAL: Duration = Duration::from_secs(5);

/// Port used when the presigned URL does not carry one (WebSocket over TLS).
const MQTT_PORT: u16 = 443;
/// MQTT keepalive, so a quiet stream still exchanges pings.
const MQTT_KEEP_ALIVE: Duration = Duration::from_secs(30);
/// Heartbeat cadence while the stream is connected.
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(60);
/// `LANDED` sweep cadence while the stream is connected.
const SWEEP_INTERVAL: Duration = Duration::from_secs(60);
/// First reconnect delay; doubles up to `SONDEHUB_MAX_RECONNECT_SECS`.
const RECONNECT_BASE: Duration = Duration::from_secs(1);
/// Ignore messages older than this.
const MAX_MESSAGE_AGE_SECS: i64 = 24 * 60 * 60;
/// Give up on a TCP/TLS/WebSocket handshake that never reaches `ConnAck`.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
/// Follow an accepted serial for this long after its last position.
const TRACK_WINDOW_SECS: i64 = 6 * 60 * 60;
/// Pending MQTT requests buffered by the client.
const REQUEST_CAPACITY: usize = 16;
/// `live_sondes.serial` is `varchar(50)`.
const MAX_SERIAL_CHARS: usize = 50;
/// `live_sondes.sonde_type` is `varchar(50)`.
const MAX_SONDE_TYPE_CHARS: usize = 50;
/// `live_sondes.manufacturer` is `varchar(100)`.
const MAX_MANUFACTURER_CHARS: usize = 100;
/// A timestamp this far in the future is a clock or payload error.
const MAX_FUTURE_SECS: i64 = 15 * 60;

/// One Universal Sonde Telemetry position.
#[derive(Debug, Clone, PartialEq)]
pub struct SondeUpdate {
    pub serial: String,
    pub sonde_type: Option<String>,
    pub manufacturer: Option<String>,
    pub frequency_hz: Option<i64>,
    pub observed_at: DateTime<Utc>,
    pub location: GeoPoint,
    pub alt_m: Option<f64>,
    pub vel_v_mps: Option<f64>,
    pub vel_h_mps: Option<f64>,
    pub heading_deg: Option<f64>,
    pub temperature_c: Option<f64>,
    pub humidity_pct: Option<f64>,
    pub pressure_hpa: Option<f64>,
    pub snr_db: Option<f64>,
    /// Full source message, internal only.
    pub raw: Value,
}

/// Parse one MQTT payload as Universal Sonde Telemetry.
///
/// Messages without a serial, a valid `datetime`, or a finite in-range
/// position are ignored, as are messages older than 24 h.
pub fn parse_message(value: &Value) -> Option<SondeUpdate> {
    parse_message_at(value, Utc::now())
}

/// [`parse_message`] with an explicit clock, for deterministic tests.
fn parse_message_at(value: &Value, now: DateTime<Utc>) -> Option<SondeUpdate> {
    let object = value.as_object()?;

    let serial = text_field(object, &["serial"])?;
    if serial.chars().count() > MAX_SERIAL_CHARS {
        return None;
    }

    let observed_at = object
        .get("datetime")
        .and_then(Value::as_str)
        .and_then(|raw| DateTime::parse_from_rfc3339(raw.trim()).ok())
        .map(|value| value.with_timezone(&Utc))?;
    if observed_at < now - TimeDelta::seconds(MAX_MESSAGE_AGE_SECS) {
        return None;
    }
    if observed_at > now + TimeDelta::seconds(MAX_FUTURE_SECS) {
        return None;
    }

    let lat = number_field(object, &["lat"])?;
    let lon = number_field(object, &["lon"])?;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }

    Some(SondeUpdate {
        serial,
        sonde_type: text_field_limited(object, &["type"], MAX_SONDE_TYPE_CHARS),
        manufacturer: text_field_limited(object, &["manufacturer"], MAX_MANUFACTURER_CHARS),
        frequency_hz: frequency_hz(object),
        observed_at,
        location: GeoPoint { lat, lon },
        alt_m: number_field(object, &["alt"]),
        vel_v_mps: number_field(object, &["vel_v"]),
        vel_h_mps: number_field(object, &["vel_h"]),
        heading_deg: number_field(object, &["heading"]),
        temperature_c: number_field(object, &["temp"]),
        humidity_pct: number_field(object, &["humidity"]),
        pressure_hpa: number_field(object, &["pressure"]),
        snr_db: number_field(object, &["snr"]),
        raw: value.clone(),
    })
}

/// Bounding-box and six-hour tracking filter for the stream.
#[derive(Debug, Clone)]
pub struct SondeFilter {
    pub bbox: Bbox,
    /// Last accepted position time per serial.
    pub seen: HashMap<String, DateTime<Utc>>,
}

impl SondeFilter {
    pub fn new(bbox: Bbox) -> Self {
        Self {
            bbox,
            seen: HashMap::new(),
        }
    }

    /// Whether an update should be written.
    ///
    /// A serial is accepted when its first position is inside `bbox`. After
    /// that every position is accepted for six hours after the last accepted
    /// position, even outside the bbox. The window is measured forward from
    /// the latest position; out-of-order messages never move it backwards.
    pub fn accept(&mut self, update: &SondeUpdate) -> bool {
        if let Some(last) = self.seen.get(&update.serial).copied() {
            if update.observed_at >= last {
                if update.observed_at - last <= TimeDelta::seconds(TRACK_WINDOW_SECS) {
                    self.seen.insert(update.serial.clone(), update.observed_at);
                    return true;
                }
                // The tracking window expired; re-evaluate the bbox below.
                self.seen.remove(&update.serial);
            } else {
                // Out of order: accept inside the window, never extend it.
                return last - update.observed_at <= TimeDelta::seconds(TRACK_WINDOW_SECS);
            }
        }

        if self.bbox.contains(update.location.lon, update.location.lat) {
            self.seen.insert(update.serial.clone(), update.observed_at);
            true
        } else {
            false
        }
    }

    /// Drop tracking entries whose last accepted position is older than the
    /// six-hour window. Called from the 60 s sweep so a long-lived stream does
    /// not keep one map entry per sonde forever.
    pub fn prune(&mut self, now: DateTime<Utc>) {
        self.seen
            .retain(|_, last| now - *last <= TimeDelta::seconds(TRACK_WINDOW_SECS));
    }
}

/// Heartbeat state for one stream attempt.
///
/// Kept separate from the network loop so the keepalive contract is testable
/// without a broker: a connected stream reports `OK` on every tick, even when
/// no messages arrive, and `DEGRADED` once the connection drops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamHealth {
    connected: bool,
    /// Whether the current session reached `ConnAck`.
    reached_connack: bool,
    /// Whether the broker accepted the subscription (`SubAck`).
    subscribed: bool,
    status: HeartbeatStatus,
    stats: RunStats,
}

impl StreamHealth {
    pub fn new() -> Self {
        Self {
            connected: false,
            reached_connack: false,
            subscribed: false,
            status: HeartbeatStatus::Unknown,
            stats: RunStats::default(),
        }
    }

    /// Start a new connection attempt without forgetting the last heartbeat
    /// status or the cumulative counters.
    pub fn begin_session(&mut self) {
        self.connected = false;
        self.reached_connack = false;
        self.subscribed = false;
    }

    /// Record a successful MQTT connection.
    pub fn connected(&mut self) {
        self.connected = true;
        self.reached_connack = true;
        self.subscribed = false;
        self.status = HeartbeatStatus::Ok;
    }

    /// Whether the current session reached `ConnAck`.
    pub fn reached_connack(&self) -> bool {
        self.reached_connack
    }

    /// Record a successful `SubAck`, which proves the session is usable.
    pub fn subscription_acked(&mut self) {
        self.subscribed = true;
    }

    /// Whether the broker accepted the subscription in this session.
    pub fn subscribed(&self) -> bool {
        self.subscribed
    }

    /// A SUBACK rejected the subscription. The TCP/TLS session came up, but it
    /// is not usable, so it must not reset the reconnect backoff.
    pub fn subscription_failed(&mut self) {
        self.reached_connack = false;
        self.subscribed = false;
    }

    /// Keepalive tick; `OK` only while the connection is alive.
    pub fn keepalive(&mut self) {
        self.status = if self.connected {
            HeartbeatStatus::Ok
        } else {
            HeartbeatStatus::Degraded
        };
    }

    /// Record a dropped connection.
    pub fn disconnected(&mut self) {
        self.connected = false;
        self.status = HeartbeatStatus::Degraded;
    }

    /// Count one accepted update; `inserted` marks a new history point.
    pub fn record(&mut self, inserted: bool) {
        self.stats.seen = self.stats.seen.saturating_add(1);
        if inserted {
            self.stats.changed = self.stats.changed.saturating_add(1);
        }
    }

    pub fn status(&self) -> HeartbeatStatus {
        self.status
    }

    pub fn stats(&self) -> RunStats {
        self.stats
    }
}

impl Default for StreamHealth {
    fn default() -> Self {
        Self::new()
    }
}

/// Local rate limit and backoff for the SondeHub presigned GET.
///
/// This is deliberately in-memory only: the presigned URL is a runtime
/// credential and must never be stored in `fetch_cache`, the database, or logs.
#[derive(Debug, Clone)]
pub struct PresignedLimiter {
    min_interval: ChronoDuration,
    backoff_cap: ChronoDuration,
    failures: u32,
    next_allowed_at: Option<DateTime<Utc>>,
}

impl PresignedLimiter {
    pub fn new(min_interval: Duration, backoff_cap: Duration) -> Self {
        let min_interval =
            ChronoDuration::from_std(min_interval).unwrap_or_else(|_| ChronoDuration::seconds(5));
        let backoff_cap = ChronoDuration::from_std(backoff_cap)
            .unwrap_or_else(|_| ChronoDuration::seconds(60))
            .max(min_interval);
        Self {
            min_interval,
            backoff_cap,
            failures: 0,
            next_allowed_at: None,
        }
    }

    pub fn next_allowed_at(&self) -> Option<DateTime<Utc>> {
        self.next_allowed_at
    }

    /// How long the caller must wait before the next presigned GET.
    pub fn wait_time(&self, now: DateTime<Utc>) -> Option<Duration> {
        let next = self.next_allowed_at?;
        if next <= now {
            return None;
        }
        (next - now).to_std().ok().filter(|wait| !wait.is_zero())
    }

    /// Mark an attempt as started so concurrent/rapid retries respect the
    /// minimum interval even if the request panics or is cancelled.
    pub fn record_attempt(&mut self, now: DateTime<Utc>) {
        self.next_allowed_at = Some(now + self.min_interval);
    }

    pub fn record_success(&mut self, now: DateTime<Utc>) {
        self.failures = 0;
        self.next_allowed_at = Some(now + self.min_interval);
    }

    pub fn record_failure(&mut self, now: DateTime<Utc>, retry_after: Option<DateTime<Utc>>) {
        self.failures = self.failures.saturating_add(1);
        let base = if self.min_interval > ChronoDuration::zero() {
            self.min_interval
        } else {
            ChronoDuration::seconds(1)
        };
        let delay = fetch_runtime::policy::backoff_delay(
            self.failures.saturating_sub(1),
            base,
            self.backoff_cap.max(base),
        );
        let mut next = (now + delay).max(now + self.min_interval);
        if let Some(retry_after) = retry_after {
            next = next.max(retry_after);
        }
        self.next_allowed_at = Some(next);
    }
}

/// Stream SondeHub until `SONDEHUB_ONCE_SECS` elapses (`--once`) or, in
/// continuous mode, until the process stops.
///
/// Continuous mode reconnects with exponential backoff capped at
/// `SONDEHUB_MAX_RECONNECT_SECS`. Each attempt re-fetches the presigned URL,
/// rate-limited by [`PresignedLimiter`].
pub async fn run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats> {
    let mut filter = SondeFilter::new(ctx.config.sondehub_bbox);
    let mut health = StreamHealth::new();
    let mut presigned =
        PresignedLimiter::new(PRESIGNED_MIN_INTERVAL, ctx.config.sondehub_max_reconnect);

    if ctx.once {
        health.begin_session();
        stream_session(
            ctx,
            &mut filter,
            &mut health,
            &mut presigned,
            Some(ctx.config.sondehub_once),
        )
        .await?;
        // The once deadline starts at ConnAck, so a successful return always
        // means the stream connected. Keep the guard for future refactors.
        if !health.reached_connack() {
            bail!("the SondeHub --once stream ended before ConnAck");
        }
        return Ok(health.stats());
    }

    let mut backoff = ReconnectBackoff::new(ctx.config.sondehub_max_reconnect);
    loop {
        health.begin_session();
        match stream_session(ctx, &mut filter, &mut health, &mut presigned, None).await {
            Ok(()) => backoff.connected(),
            Err(error) => {
                // Only a session whose subscription was accepted proves the
                // endpoint and credentials are usable. A broker that drops
                // after ConnAck but before SubAck must keep backing off instead
                // of retrying every second forever.
                if health.subscribed() {
                    backoff.connected();
                }
                let delay = backoff.failed();
                let message = short_error(&error);
                tracing::warn!(
                    error = %message,
                    ?delay,
                    "sondehub stream disconnected; reconnecting"
                );
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Failure streak for continuous-mode reconnects.
#[derive(Debug, Clone, Copy)]
struct ReconnectBackoff {
    failures: u32,
    cap: Duration,
}

impl ReconnectBackoff {
    fn new(cap: Duration) -> Self {
        Self { failures: 0, cap }
    }

    /// A session reached `ConnAck`; the next failure starts at 1 s again.
    fn connected(&mut self) {
        self.failures = 0;
    }

    /// Record a failed session and return the delay before the next attempt.
    fn failed(&mut self) -> Duration {
        self.failures = self.failures.saturating_add(1);
        reconnect_delay(self.failures, self.cap)
    }
}

/// Run one connection attempt, recording `DEGRADED` on any failure.
async fn stream_session(
    ctx: &WorkerContext,
    filter: &mut SondeFilter,
    health: &mut StreamHealth,
    presigned: &mut PresignedLimiter,
    once: Option<Duration>,
) -> anyhow::Result<()> {
    match stream_connected(ctx, filter, health, presigned, once).await {
        Ok(()) => Ok(()),
        Err(error) => {
            health.disconnected();
            write_heartbeat(ctx, health, Some(&short_error(&error))).await;
            Err(error)
        }
    }
}

async fn stream_connected(
    ctx: &WorkerContext,
    filter: &mut SondeFilter,
    health: &mut StreamHealth,
    presigned: &mut PresignedLimiter,
    once: Option<Duration>,
) -> anyhow::Result<()> {
    let url = fetch_stream_url(ctx, presigned).await?;
    let options = mqtt_options(&url)?;
    let (client, mut eventloop) = AsyncClient::new(options, REQUEST_CAPACITY);

    // `rumqttc::EventLoop::poll` is cancellation-unsafe: dropping its future
    // because a timer won the `select!` can lose MQTT state. Poll it in a
    // dedicated task and select on the channel instead.
    let (poll_tx, mut poll_rx) = mpsc::channel::<Result<Event, anyhow::Error>>(32);
    let poll_task = tokio::spawn(async move {
        loop {
            let item = match eventloop.poll().await {
                Ok(event) => Ok(event),
                Err(error) => Err(anyhow::Error::new(error)),
            };
            let failed = item.is_err();
            if poll_tx.send(item).await.is_err() || failed {
                return;
            }
        }
    });

    let mut keepalive = interval_at(Instant::now() + HEARTBEAT_INTERVAL, HEARTBEAT_INTERVAL);
    let mut sweep = interval_at(Instant::now() + SWEEP_INTERVAL, SWEEP_INTERVAL);
    // `--once` starts its clock at the successful connection, not at process
    // start, so a slow handshake cannot consume the whole observation window.
    let mut deadline: Option<Instant> = None;
    // A handshake that never completes must fail instead of hanging forever.
    let mut connect_deadline = Some(Instant::now() + CONNECT_TIMEOUT);

    let outcome = loop {
        tokio::select! {
            _ = wait_for_deadline(deadline) => break Ok(()),
            _ = wait_for_deadline(connect_deadline) => {
                break Err(anyhow!("timed out waiting for the SondeHub ConnAck"));
            }
            event = poll_rx.recv() => match event {
                None => break Err(anyhow!("the SondeHub event loop ended unexpectedly")),
                Some(Err(error)) => {
                    break Err(error.context("polling the SondeHub stream"));
                }
                Some(Ok(Event::Incoming(Packet::ConnAck(_)))) => {
                    health.connected();
                    connect_deadline = None;
                    if deadline.is_none() {
                        deadline = once.map(|duration| Instant::now() + duration);
                    }
                    write_heartbeat(ctx, health, None).await;
                    if let Err(error) = client
                        .subscribe(&ctx.config.sondehub_topic, QoS::AtLeastOnce)
                        .await
                    {
                        break Err(anyhow::Error::new(error)
                            .context("subscribing to the SondeHub stream"));
                    }
                }
                Some(Ok(Event::Incoming(Packet::SubAck(suback)))) => {
                    if subscription_rejected(&suback.return_codes) {
                        health.subscription_failed();
                        break Err(anyhow!(
                            "SondeHub rejected the subscription to {:?}",
                            ctx.config.sondehub_topic
                        ));
                    }
                    health.subscription_acked();
                }
                Some(Ok(Event::Incoming(Packet::Publish(publish)))) => {
                    handle_publish(ctx, filter, health, &publish.payload).await;
                }
                Some(Ok(_)) => {}
            },
            _ = keepalive.tick() => {
                health.keepalive();
                write_heartbeat(ctx, health, None).await;
            }
            _ = sweep.tick() => {
                filter.prune(Utc::now());
                match sweep_landed(&ctx.pool).await {
                    Ok(0) => {}
                    Ok(landed) => tracing::info!(landed, "sondehub landed sweep"),
                    Err(error) => tracing::warn!(%error, "sondehub landed sweep failed"),
                }
            }
        }
    };

    poll_task.abort();
    let _ = poll_task.await;
    outcome
}

async fn wait_for_deadline(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

async fn handle_publish(
    ctx: &WorkerContext,
    filter: &mut SondeFilter,
    health: &mut StreamHealth,
    payload: &[u8],
) {
    let value: Value = match serde_json::from_slice(payload) {
        Ok(value) => value,
        Err(error) => {
            tracing::debug!(%error, "ignoring a malformed SondeHub payload");
            return;
        }
    };

    let Some(update) = parse_message(&value) else {
        return;
    };
    if !filter.accept(&update) {
        return;
    }

    match upsert_sonde_position(&ctx.pool, &update).await {
        Ok(inserted) => health.record(inserted),
        Err(error) => {
            health.record(false);
            tracing::warn!(
                serial = %update.serial,
                %error,
                "sondehub position write failed"
            );
        }
    }
}

/// Fetch a fresh presigned URL. Called on every connect and reconnect.
///
/// Explicit cache exception: no `fetch_cache`/database row is written, the
/// response body (the presigned URL) is never logged, and the URL is returned
/// only to the in-memory MQTT client. The local limiter enforces the minimum
/// interval and failure backoff.
pub async fn fetch_stream_url(
    ctx: &WorkerContext,
    limiter: &mut PresignedLimiter,
) -> anyhow::Result<String> {
    let endpoint = ctx.config.sondehub_presigned_url.as_str();
    let redacted_endpoint = redacted_url(endpoint);
    let now = Utc::now();
    if let Some(wait) = limiter.wait_time(now) {
        tokio::time::sleep(wait).await;
    }
    let now = Utc::now();
    limiter.record_attempt(now);

    let response = match ctx.http.get(endpoint).send().await {
        Ok(response) => response,
        Err(error) => {
            // Record the failure at completion time so a slow request cannot
            // shorten the backoff window that starts when it finishes.
            limiter.record_failure(Utc::now(), None);
            return Err(anyhow::Error::new(error.without_url())
                .context(format!("fetching {redacted_endpoint}")));
        }
    };
    let status = response.status();
    if !status.is_success() {
        let completed_at = Utc::now();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        let retry_at = fetch_runtime::policy::parse_retry_after(retry_after, completed_at);
        limiter.record_failure(completed_at, retry_at);
        bail!(
            "SondeHub presigned endpoint returned HTTP {}",
            status.as_u16()
        );
    }

    let body = match response.text().await {
        Ok(body) => body,
        Err(error) => {
            limiter.record_failure(Utc::now(), None);
            return Err(anyhow::Error::new(error.without_url())
                .context(format!("reading {redacted_endpoint}")));
        }
    };

    match validate_stream_url(&body) {
        Ok(url) => {
            limiter.record_success(Utc::now());
            Ok(url)
        }
        Err(error) => {
            limiter.record_failure(Utc::now(), None);
            Err(error)
        }
    }
}

/// Validate the presigned endpoint returned by SondeHub.
fn validate_stream_url(body: &str) -> anyhow::Result<String> {
    let url = body.trim().trim_matches('"').trim();
    if url.is_empty() {
        bail!("SondeHub returned an empty stream URL");
    }

    let parsed = reqwest::Url::parse(url)
        .with_context(|| format!("parsing the SondeHub stream URL {}", redacted_url(url)))?;
    if parsed.scheme() != "wss" {
        bail!(
            "the SondeHub stream URL must use wss://, got {:?}",
            parsed.scheme()
        );
    }
    if parsed.host_str().is_none() {
        bail!("the SondeHub stream URL has no host");
    }

    Ok(url.to_string())
}

/// Build MQTT options for the full presigned WebSocket URL.
fn mqtt_options(url: &str) -> anyhow::Result<MqttOptions> {
    install_crypto_provider();

    let parsed = reqwest::Url::parse(url)
        .with_context(|| format!("parsing the SondeHub stream URL {}", redacted_url(url)))?;
    if parsed.scheme() != "wss" {
        bail!(
            "the SondeHub stream URL must use wss://, got {:?}",
            parsed.scheme()
        );
    }

    // A unique client id avoids kicking a session started with a URL that
    // carries a fixed `client_id` query parameter.
    let client_id = format!("rf-platform-{}", Uuid::new_v4());
    let mut options = MqttOptions::new(client_id, url, MQTT_PORT);
    options.set_transport(Transport::wss_with_default_config());
    options.set_keep_alive(MQTT_KEEP_ALIVE);
    options.set_clean_session(true);

    Ok(options)
}

/// Install the process-wide rustls provider used by the WebSocket transport.
///
/// The workspace enables both `ring` (SQLx) and `aws-lc-rs` (reqwest), so
/// rustls cannot choose a default provider automatically and
/// `TlsConfiguration::default()` would panic. Installing one explicitly keeps
/// the SondeHub client usable from the binary and from tests.
fn install_crypto_provider() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    });
}

async fn write_heartbeat(ctx: &WorkerContext, health: &StreamHealth, error: Option<&str>) {
    let expected = SourceKind::SondeHub.expected_interval(&ctx.config);
    if let Err(write_error) = upsert_heartbeat(
        &ctx.pool,
        SourceKind::SondeHub.as_str(),
        health.status(),
        expected,
        health.stats(),
        error,
    )
    .await
    {
        tracing::warn!(%write_error, "could not write the sondehub heartbeat");
    }
}

/// Exponential reconnect delay: 1 s, 2 s, 4 s, … capped at `cap`.
fn reconnect_delay(failures: u32, cap: Duration) -> Duration {
    let exponent = failures.saturating_sub(1).min(16);
    let factor = 1_u32 << exponent;
    RECONNECT_BASE.saturating_mul(factor).min(cap)
}

/// Whether a SUBACK rejected any requested subscription.
fn subscription_rejected(return_codes: &[SubscribeReasonCode]) -> bool {
    return_codes
        .iter()
        .any(|code| matches!(code, SubscribeReasonCode::Failure))
}

/// Read a finite number, accepting numeric strings.
fn number_field(object: &Map<String, Value>, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|key| match object.get(*key)? {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().parse::<f64>().ok(),
            _ => None,
        })
        .filter(|value| value.is_finite())
}

/// Read a non-empty string, accepting JSON numbers.
fn text_field(object: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        let text = match object.get(*key)? {
            Value::String(text) => text.trim().to_string(),
            Value::Number(number) => number.to_string(),
            _ => return None,
        };
        (!text.is_empty()).then_some(text)
    })
}

/// Like [`text_field`], but truncates to the destination column width.
///
/// The stream is untrusted; an overlong `type` or `manufacturer` must not fail
/// the whole position write.
fn text_field_limited(
    object: &Map<String, Value>,
    keys: &[&str],
    max_chars: usize,
) -> Option<String> {
    let text = text_field(object, keys)?;
    if text.chars().count() <= max_chars {
        return Some(text);
    }
    Some(text.chars().take(max_chars).collect())
}

/// Convert the telemetry frequency in MHz to rounded integer Hz.
fn frequency_hz(object: &Map<String, Value>) -> Option<i64> {
    let mhz = number_field(object, &["frequency", "tx_frequency"])?;
    if mhz <= 0.0 {
        return None;
    }

    let hz = (mhz * 1_000_000.0).round();
    if !hz.is_finite() || hz <= 0.0 || hz > i64::MAX as f64 {
        return None;
    }

    Some(hz as i64)
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, TimeDelta, Utc};
    use serde_json::{Value, json};

    use crate::config::Bbox;
    use crate::db::GeoPoint;

    use super::*;

    const FIXTURE: &str = include_str!("fixtures/sondehub_message.json");

    fn fixture_value() -> Value {
        serde_json::from_str(FIXTURE).expect("fixture is valid JSON")
    }

    fn fixture_datetime() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-10-29T15:36:00.000Z")
            .expect("fixture datetime")
            .with_timezone(&Utc)
    }

    fn fixture_now() -> DateTime<Utc> {
        fixture_datetime() + TimeDelta::minutes(1)
    }

    #[test]
    fn parse_message_maps_universal_telemetry() {
        let update = parse_message_at(&fixture_value(), fixture_now()).expect("parse fixture");

        assert_eq!(update.serial, "G3143820");
        assert_eq!(update.frequency_hz, Some(404_999_813));
        assert_eq!(update.location.lat, 52.2);
        assert_eq!(update.location.lon, 21.0);
        assert_eq!(update.observed_at, fixture_datetime());
        assert_eq!(update.alt_m, Some(1234.5));
        assert_eq!(update.sonde_type.as_deref(), Some("RS41-SGP"));
        assert_eq!(update.manufacturer.as_deref(), Some("Vaisala"));
        assert_eq!(update.vel_v_mps, Some(4.2));
        assert_eq!(update.vel_h_mps, Some(11.5));
        assert_eq!(update.heading_deg, Some(87.5));
        assert_eq!(update.temperature_c, Some(-12.3));
        assert_eq!(update.humidity_pct, Some(45.6));
        assert_eq!(update.pressure_hpa, Some(875.2));
        assert_eq!(update.snr_db, Some(21.4));
        assert_eq!(update.raw["serial"], "G3143820");
    }

    #[test]
    fn parse_message_accepts_tx_frequency_and_string_numbers() {
        let value = json!({
            "serial": "S123",
            "datetime": "2026-10-29T15:36:00Z",
            "lat": "52.0",
            "lon": "21.0",
            "alt": "1000",
            "tx_frequency": "405.5",
            "vel_v": "NaN",
            "temp": ""
        });

        let update = parse_message_at(&value, fixture_now()).expect("parse string fields");
        assert_eq!(update.frequency_hz, Some(405_500_000));
        assert_eq!(update.alt_m, Some(1000.0));
        assert_eq!(update.vel_v_mps, None);
        assert_eq!(update.temperature_c, None);
    }

    #[test]
    fn parse_message_rejects_invalid_or_missing_positions() {
        let base = json!({
            "serial": "S123",
            "datetime": "2026-10-29T15:36:00Z",
            "lat": 52.0,
            "lon": 21.0
        });

        let mut missing_lat = base.clone();
        missing_lat.as_object_mut().expect("object").remove("lat");

        let mut missing_lon = base.clone();
        missing_lon.as_object_mut().expect("object").remove("lon");

        let cases = [
            missing_lat,
            missing_lon,
            json!({"serial": "S123", "datetime": "2026-10-29T15:36:00Z", "lat": 91.0, "lon": 21.0}),
            json!({"serial": "S123", "datetime": "2026-10-29T15:36:00Z", "lat": 52.0, "lon": -181.0}),
            json!({"serial": "S123", "datetime": "2026-10-29T15:36:00Z", "lat": "NaN", "lon": 21.0}),
            json!({"serial": "S123", "datetime": "2026-10-29T15:36:00Z", "lat": 52.0, "lon": "inf"}),
            json!({"serial": "S123", "datetime": "2026-10-29T15:36:00Z", "lat": null, "lon": 21.0}),
        ];

        for value in cases {
            assert!(
                parse_message_at(&value, fixture_now()).is_none(),
                "{value} must be ignored"
            );
        }
    }

    #[test]
    fn parse_message_rejects_messages_older_than_24h() {
        let value = fixture_value();
        assert!(parse_message_at(&value, fixture_now()).is_some());

        let stale = fixture_datetime() + TimeDelta::hours(24) + TimeDelta::seconds(1);
        assert!(
            parse_message_at(&value, stale).is_none(),
            "messages older than 24 h must be ignored"
        );
    }

    #[test]
    fn parse_message_rejects_far_future_timestamps() {
        let value = fixture_value();

        let just_ahead = fixture_datetime() - TimeDelta::minutes(14);
        assert!(
            parse_message_at(&value, just_ahead).is_some(),
            "a timestamp inside the clock-skew allowance is accepted"
        );

        let future = fixture_datetime() - TimeDelta::minutes(16);
        assert!(
            parse_message_at(&value, future).is_none(),
            "timestamps more than 15 minutes in the future must be rejected"
        );
    }

    #[test]
    fn parse_message_truncates_overlong_metadata_to_column_widths() {
        let mut value = fixture_value();
        let object = value.as_object_mut().expect("fixture object");
        object.insert("type".to_string(), json!("T".repeat(200)));
        object.insert("manufacturer".to_string(), json!("M".repeat(200)));

        let update = parse_message_at(&value, fixture_now()).expect("parse fixture");
        assert_eq!(
            update.sonde_type.as_deref().map(str::len),
            Some(MAX_SONDE_TYPE_CHARS)
        );
        assert_eq!(
            update.manufacturer.as_deref().map(str::len),
            Some(MAX_MANUFACTURER_CHARS)
        );
    }

    #[test]
    fn parse_message_rejects_messages_without_serial_or_datetime() {
        for value in [
            json!({"datetime": "2026-10-29T15:36:00Z", "lat": 52.0, "lon": 21.0}),
            json!({"serial": "", "datetime": "2026-10-29T15:36:00Z", "lat": 52.0, "lon": 21.0}),
            json!({"serial": "S123", "lat": 52.0, "lon": 21.0}),
            json!({"serial": "S123", "datetime": "not a date", "lat": 52.0, "lon": 21.0}),
        ] {
            assert!(
                parse_message_at(&value, fixture_now()).is_none(),
                "{value} must be ignored"
            );
        }
    }

    fn update(serial: &str, lat: f64, lon: f64, offset: TimeDelta) -> SondeUpdate {
        SondeUpdate {
            serial: serial.to_string(),
            sonde_type: None,
            manufacturer: None,
            frequency_hz: None,
            observed_at: fixture_datetime() + offset,
            location: GeoPoint { lat, lon },
            alt_m: None,
            vel_v_mps: None,
            vel_h_mps: None,
            heading_deg: None,
            temperature_c: None,
            humidity_pct: None,
            pressure_hpa: None,
            snr_db: None,
            raw: json!({ "serial": serial }),
        }
    }

    #[test]
    fn sonde_filter_accepts_inside_bbox_then_tracks_outside() {
        let mut filter = SondeFilter::new(Bbox::default());

        assert!(filter.accept(&update("A", 52.2, 21.0, TimeDelta::zero())));
        assert!(filter.accept(&update("A", 40.0, 5.0, TimeDelta::minutes(10))));
        assert!(filter.accept(&update("A", 40.0, 5.0, TimeDelta::hours(5))));

        // More than six hours after the last accepted position the tracking
        // window expires and an outside position is ignored again.
        assert!(!filter.accept(&update(
            "A",
            40.0,
            5.0,
            TimeDelta::hours(5) + TimeDelta::hours(6) + TimeDelta::seconds(1)
        )));

        // A fresh position inside the bbox re-accepts the serial.
        assert!(filter.accept(&update("A", 52.2, 21.0, TimeDelta::hours(12))));
    }

    #[test]
    fn sonde_filter_ignores_unknown_outside_bbox() {
        let mut filter = SondeFilter::new(Bbox::default());

        assert!(!filter.accept(&update("B", 40.0, 5.0, TimeDelta::zero())));
        assert!(filter.seen.is_empty());

        assert!(filter.accept(&update("B", 52.0, 21.0, TimeDelta::minutes(1))));
        assert!(filter.seen.contains_key("B"));
    }

    #[test]
    fn sonde_filter_does_not_move_the_window_backwards() {
        let mut filter = SondeFilter::new(Bbox::default());

        assert!(filter.accept(&update("C", 52.0, 21.0, TimeDelta::hours(2))));
        // An out-of-order position within the window is accepted but must not
        // shorten the tracking window.
        assert!(filter.accept(&update("C", 40.0, 5.0, TimeDelta::hours(1))));
        assert_eq!(
            filter.seen.get("C").copied(),
            Some(fixture_datetime() + TimeDelta::hours(2))
        );
        assert!(filter.accept(&update("C", 40.0, 5.0, TimeDelta::hours(7))));

        // An old position more than six hours before the last seen position is
        // rejected even if it is inside the bbox.
        assert!(!filter.accept(&update("C", 52.0, 21.0, TimeDelta::zero())));
    }

    #[test]
    fn sonde_filter_prunes_expired_tracking_entries() {
        let mut filter = SondeFilter::new(Bbox::default());
        let start = fixture_datetime();

        assert!(filter.accept(&update("OLD", 52.2, 21.0, TimeDelta::zero())));
        assert!(filter.accept(&update("FRESH", 52.2, 21.0, TimeDelta::hours(5))));

        filter.prune(start + TimeDelta::hours(6) + TimeDelta::seconds(1));
        assert!(!filter.seen.contains_key("OLD"));
        assert!(filter.seen.contains_key("FRESH"));
    }

    #[test]
    fn sondehub_uses_the_presigned_stream_not_telemetry() {
        assert!(PRESIGNED_URL.contains("/sondes/websocket"));
        assert!(!PRESIGNED_URL.contains("/sondes/telemetry"));
    }

    #[test]
    fn sondehub_heartbeat_updates_on_keepalive() {
        let mut health = StreamHealth::new();
        assert_eq!(health.status(), HeartbeatStatus::Unknown);

        health.connected();
        assert_eq!(health.status(), HeartbeatStatus::Ok);

        // A connected stream with no messages must still report OK after a
        // keepalive tick.
        health.keepalive();
        assert_eq!(health.status(), HeartbeatStatus::Ok);
        assert_eq!(health.stats(), RunStats::default());

        health.disconnected();
        assert_eq!(health.status(), HeartbeatStatus::Degraded);
        health.keepalive();
        assert_eq!(health.status(), HeartbeatStatus::Degraded);
    }

    #[test]
    fn validate_stream_url_requires_wss() {
        assert_eq!(
            validate_stream_url("  wss://ws-reader.v2.sondehub.org/\n").expect("valid URL"),
            "wss://ws-reader.v2.sondehub.org/"
        );
        assert_eq!(
            validate_stream_url("\"wss://example.test/?token=1\"").expect("quoted URL"),
            "wss://example.test/?token=1"
        );

        for body in [
            "",
            "https://api.v2.sondehub.org/sondes/websocket",
            "ws://example.test/",
            "not a url",
        ] {
            assert!(
                validate_stream_url(body).is_err(),
                "{body:?} must be rejected"
            );
        }
    }

    #[test]
    fn mqtt_options_keep_the_full_presigned_url() {
        let url = "wss://ws-reader.v2.sondehub.org/?token=abc";
        let options = mqtt_options(url).expect("options");

        assert_eq!(options.broker_address().0, url);
        assert_eq!(options.keep_alive(), MQTT_KEEP_ALIVE);
        assert!(matches!(options.transport(), Transport::Wss(_)));
        assert!(options.client_id().starts_with("rf-platform-"));
    }

    #[test]
    fn presigned_limiter_enforces_rate_limit_and_failure_backoff() {
        let t0 = DateTime::parse_from_rfc3339("2026-12-19T00:00:00Z")
            .expect("timestamp")
            .with_timezone(&Utc);
        let mut limiter = PresignedLimiter::new(Duration::from_secs(5), Duration::from_secs(60));

        assert_eq!(limiter.wait_time(t0), None);
        limiter.record_attempt(t0);
        assert_eq!(
            limiter.wait_time(t0 + ChronoDuration::seconds(2)),
            Some(Duration::from_secs(3))
        );
        assert_eq!(limiter.wait_time(t0 + ChronoDuration::seconds(5)), None);

        limiter.record_success(t0 + ChronoDuration::seconds(5));
        assert_eq!(
            limiter.wait_time(t0 + ChronoDuration::seconds(6)),
            Some(Duration::from_secs(4))
        );

        // A failure backs off multiplicatively (5 s, 10 s, 20 s, ...) and
        // honours a longer Retry-After without ever shortening the interval.
        let failure_at = t0 + ChronoDuration::seconds(20);
        limiter.record_failure(failure_at, None);
        assert_eq!(
            limiter.next_allowed_at(),
            Some(failure_at + ChronoDuration::seconds(5))
        );
        limiter.record_failure(failure_at + ChronoDuration::seconds(5), None);
        assert_eq!(
            limiter.next_allowed_at(),
            Some(failure_at + ChronoDuration::seconds(5) + ChronoDuration::seconds(10))
        );
        let custom_retry = failure_at + ChronoDuration::seconds(300);
        limiter.record_failure(failure_at + ChronoDuration::seconds(6), Some(custom_retry));
        assert_eq!(limiter.next_allowed_at(), Some(custom_retry));

        // A successful session resets the failure streak.
        limiter.record_success(custom_retry);
        limiter.record_failure(custom_retry + ChronoDuration::seconds(5), None);
        assert_eq!(
            limiter.next_allowed_at(),
            Some(custom_retry + ChronoDuration::seconds(10))
        );
    }

    #[test]
    fn reconnect_delay_doubles_and_caps() {
        let cap = Duration::from_secs(60);

        assert_eq!(reconnect_delay(1, cap), Duration::from_secs(1));
        assert_eq!(reconnect_delay(2, cap), Duration::from_secs(2));
        assert_eq!(reconnect_delay(3, cap), Duration::from_secs(4));
        assert_eq!(reconnect_delay(6, cap), Duration::from_secs(32));
        assert_eq!(reconnect_delay(7, cap), cap);
        assert_eq!(reconnect_delay(100, cap), cap);
    }

    #[test]
    fn reconnect_backoff_resets_after_a_successful_connection() {
        let mut backoff = ReconnectBackoff::new(Duration::from_secs(60));
        for _ in 0..8 {
            backoff.failed();
        }
        assert_eq!(backoff.failed(), Duration::from_secs(60));

        // A session that reached ConnAck proves the endpoint works, so the
        // next disconnect must start from 1 s again.
        backoff.connected();
        assert_eq!(backoff.failed(), Duration::from_secs(1));
    }

    #[test]
    fn stream_health_tracks_connack_and_suback() {
        let mut health = StreamHealth::new();

        health.begin_session();
        assert!(!health.reached_connack());
        assert!(!health.subscribed());

        health.connected();
        assert!(health.reached_connack());
        assert!(
            !health.subscribed(),
            "ConnAck alone is not a usable session"
        );

        health.subscription_acked();
        assert!(health.subscribed());

        health.subscription_failed();
        assert!(
            !health.reached_connack() && !health.subscribed(),
            "a rejected subscription must not reset the reconnect backoff"
        );

        health.connected();
        health.subscription_acked();
        assert!(health.reached_connack());
        assert!(health.subscribed());

        health.disconnected();
        assert!(
            health.reached_connack() && health.subscribed(),
            "a dropped session that subscribed still counts as successful"
        );

        health.begin_session();
        assert!(!health.reached_connack());
        assert!(!health.subscribed());
    }

    #[test]
    fn heartbeat_errors_redact_presigned_query_tokens() {
        let error = anyhow::anyhow!(
            "connecting to wss://ws-reader.v2.sondehub.org/?token=super-secret failed"
        );
        let text = short_error(&error);
        assert!(!text.contains("super-secret"), "{text}");
        assert!(text.contains("wss://ws-reader.v2.sondehub.org/"), "{text}");

        assert_eq!(
            redacted_url("wss://ws-reader.v2.sondehub.org/mqtt?token=super-secret#frag"),
            "wss://ws-reader.v2.sondehub.org/mqtt"
        );
        assert_eq!(
            redacted_url("not a url?token=super-secret"),
            "<unparseable URL>"
        );

        let error = mqtt_options("not a url?token=super-secret").expect_err("invalid stream URL");
        let text = format!("{error:#}");
        assert!(!text.contains("super-secret"), "{text}");
        assert!(text.contains("<unparseable URL>"), "{text}");
    }

    #[test]
    fn sondehub_subscription_failures_are_errors() {
        assert!(!subscription_rejected(&[]));
        assert!(!subscription_rejected(&[SubscribeReasonCode::Success(
            QoS::AtLeastOnce
        )]));
        assert!(subscription_rejected(&[SubscribeReasonCode::Failure]));
        assert!(subscription_rejected(&[
            SubscribeReasonCode::Success(QoS::AtMostOnce),
            SubscribeReasonCode::Failure,
        ]));
    }
}
