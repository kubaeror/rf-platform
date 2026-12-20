//! Satellite pass reminder scheduler.
//!
//! Loads active owned watchdogs with a satellite target, computes upcoming
//! passes from the shared `rf_engine::satellite_pass` math, and inserts one
//! `SATELLITE_PASS` alert event for each pass entering the configured
//! `notify_before` window. Pass selection uses an effective lookahead of
//! `max(notify_before_min, pass_reminder_interval)` so a short lead (including
//! `notify_before_min = 0`) still catches every pass on the scheduler tick
//! before AOS instead of skipping past it between ticks. Deduplication is
//! keyed by
//! `sha256(watchdog_id|norad_id|aos_epoch_bucket)` with a 5-minute epoch-
//! anchored bucket, so repeated runs whose SGP4 sampling phase shifts the
//! interpolated AOS by sub-second/second amounts across a second boundary stay
//! on the same dedupe key. The regular dispatcher then applies quiet hours, daily digest,
//! WebPush, SSE, and notification-center visibility to these events exactly
//! like other non-test alerts.

use anyhow::Context;
use chrono::{DateTime, Duration, Utc};
use rf_engine::satellite_pass::{
    Observer, SatellitePass, SatelliteTle, compute_passes, tle_is_valid,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::sync::watch;
use uuid::Uuid;

use crate::config::Config;

/// Maximum number of passes requested from a single prediction window.
const PASS_REMINDER_LIMIT: usize = 50;

const SATELLITE_WATCHDOG_SQL: &str = r"
SELECT w.id,
       w.user_id,
       w.name,
       w.channel_type,
       w.target_endpoint,
       ST_Y(w.center_point::geometry)::float8 AS center_lat,
       ST_X(w.center_point::geometry)::float8 AS center_lon,
       w.satellite_norad_id,
       w.satellite_min_elevation_deg,
       w.satellite_notify_before_min,
       s.name AS satellite_name,
       s.tle_line1,
       s.tle_line2,
       s.tle_epoch
FROM watchdogs w
LEFT JOIN satellites s ON s.norad_cat_id = w.satellite_norad_id
WHERE w.is_active
  AND w.user_id IS NOT NULL
  AND w.satellite_norad_id IS NOT NULL
  AND 'SATELLITE_PASS' = ANY(w.event_types)
ORDER BY w.id
";

const INSERT_SATELLITE_ALERT_SQL: &str = r"
INSERT INTO alert_events
    (watchdog_id, user_id, event_type, entity_type, entity_id, title, body,
     payload, dedupe_key)
VALUES ($1, $2, 'SATELLITE_PASS', 'SATELLITE', $3, $4, $5, $6, $7)
ON CONFLICT (watchdog_id, dedupe_key) DO NOTHING
RETURNING id
";

#[derive(sqlx::FromRow)]
struct SatelliteWatchdogRow {
    id: Uuid,
    user_id: Uuid,
    name: String,
    channel_type: String,
    target_endpoint: String,
    center_lat: Option<f64>,
    center_lon: Option<f64>,
    satellite_norad_id: Option<i64>,
    satellite_min_elevation_deg: i16,
    satellite_notify_before_min: i16,
    satellite_name: Option<String>,
    tle_line1: Option<String>,
    tle_line2: Option<String>,
    tle_epoch: Option<DateTime<Utc>>,
}

impl std::fmt::Debug for SatelliteWatchdogRow {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SatelliteWatchdogRow")
            .field("id", &self.id)
            .field("user_id", &self.user_id)
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field(
                "target_endpoint_configured",
                &(!self.target_endpoint.is_empty()),
            )
            .field("center_lat", &self.center_lat)
            .field("center_lon", &self.center_lon)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field(
                "satellite_min_elevation_deg",
                &self.satellite_min_elevation_deg,
            )
            .field(
                "satellite_notify_before_min",
                &self.satellite_notify_before_min,
            )
            .field("satellite_name", &self.satellite_name)
            .finish()
    }
}

/// Prediction window in whole hours: `max(24h, lead + 2h)`.
pub fn reminder_window_hours(notify_before_min: i16) -> i32 {
    24.max((i32::from(notify_before_min) + 120 + 59) / 60)
}

/// Prediction window for an arbitrary lead duration (rounded up to whole
/// minutes), keeping the same `max(24h, lead + 2h)` bound as
/// [`reminder_window_hours`].
fn prediction_window_hours_for_lead(lead: Duration) -> i32 {
    let lead_minutes = (lead.num_seconds().max(0) + 59) / 60;
    let hours = (lead_minutes.saturating_add(120 + 59)) / 60;
    i32::try_from(hours.max(24)).unwrap_or(i32::MAX)
}

/// Effective pass-selection lookahead for one scheduler tick.
///
/// The tick period is a lower bound so `notify_before_min = 0` (or any lead
/// shorter than the tick interval) reminds on the scheduled run before AOS
/// rather than missing the pass between two ticks.
pub fn effective_reminder_lead(
    notify_before_min: i16,
    pass_reminder_interval: Duration,
) -> Duration {
    Duration::minutes(i64::from(notify_before_min)).max(pass_reminder_interval)
}

/// Returns the passes whose AOS is still in the future and within the explicit
/// `lead` as of `now`. A zero or negative lead selects no passes; malformed
/// TLEs or invalid arguments yield no passes.
pub fn upcoming_reminder_passes_with_lead(
    tle: SatelliteTle<'_>,
    observer: Observer,
    now: DateTime<Utc>,
    min_elevation_deg: i16,
    lead: Duration,
) -> Vec<SatellitePass> {
    if !(0..=90).contains(&min_elevation_deg) || lead < Duration::zero() {
        return Vec::new();
    }
    let hours = prediction_window_hours_for_lead(lead);
    compute_passes(
        tle,
        observer,
        now,
        hours,
        f64::from(min_elevation_deg),
        PASS_REMINDER_LIMIT,
    )
    .into_iter()
    .filter(|pass| pass.aos_at > now && pass.aos_at - now <= lead)
    .collect()
}

/// Returns the passes whose AOS is still in the future and within the
/// configured `notify_before` minutes as of `now`. This pure wrapper keeps the
/// historical lead semantics; the scheduler passes its effective
/// `max(notify_before, tick interval)` lead to
/// [`upcoming_reminder_passes_with_lead`].
pub fn upcoming_reminder_passes(
    tle: SatelliteTle<'_>,
    observer: Observer,
    now: DateTime<Utc>,
    min_elevation_deg: i16,
    notify_before_min: i16,
) -> Vec<SatellitePass> {
    if !(0..=180).contains(&notify_before_min) {
        return Vec::new();
    }
    upcoming_reminder_passes_with_lead(
        tle,
        observer,
        now,
        min_elevation_deg,
        Duration::minutes(i64::from(notify_before_min)),
    )
}

/// Polish alert title: `Przelot <name> za <N> min`, or `za chwilę` under a
/// minute before AOS.
pub fn reminder_title(satellite_name: &str, now: DateTime<Utc>, pass: &SatellitePass) -> String {
    let minutes = (pass.aos_at - now).num_minutes();
    if minutes < 1 {
        format!("Przelot {satellite_name} za chwilę")
    } else {
        format!("Przelot {satellite_name} za {minutes} min")
    }
}

/// Deep link to the satellite detail drawer (same shape as the web UI).
pub fn satellite_pass_deep_link(public_base_url: &str, norad_id: i64) -> String {
    format!(
        "{}/open-data/satellites?sat={norad_id}",
        public_base_url.trim_end_matches('/')
    )
}

/// Build the Polish alert body and safe payload (no TLE lines).
pub fn reminder_body_and_payload(
    satellite_name: &str,
    norad_id: i64,
    pass: &SatellitePass,
    public_base_url: &str,
) -> (String, Value) {
    let link = satellite_pass_deep_link(public_base_url, norad_id);
    let body = format!(
        "Przelot satelity {satellite_name}: maks. elewacja {:.1}°, \
         AOS {} UTC, LOS {} UTC. Azymut AOS {:.1}°, LOS {:.1}°.\n{link}",
        pass.max_elevation_deg,
        pass.aos_at.format("%Y-%m-%d %H:%M"),
        pass.los_at.format("%Y-%m-%d %H:%M"),
        pass.aos_azimuth_deg,
        pass.los_azimuth_deg,
    );
    let payload = json!({
        "norad_cat_id": norad_id,
        "satellite_name": satellite_name,
        "aos_at": pass.aos_at.to_rfc3339(),
        "los_at": pass.los_at.to_rfc3339(),
        "max_elevation_at": pass.max_elevation_at.to_rfc3339(),
        "max_elevation_deg": pass.max_elevation_deg,
        "aos_azimuth_deg": pass.aos_azimuth_deg,
        "los_azimuth_deg": pass.los_azimuth_deg,
        "max_azimuth_deg": pass.max_azimuth_deg,
        "duration_secs": pass.duration_secs,
        "link": link,
    });
    (body, payload)
}

/// Width of the epoch-anchored dedupe bucket for interpolated AOS timestamps.
/// Same-satellite passes are tens of minutes apart, so a five-minute bucket
/// cannot merge distinct passes while absorbing the few-second SGP4 grid phase
/// jitter between scheduler ticks.
pub const PASS_REMINDER_DEDUPE_BUCKET_SECS: i64 = 300;

/// Epoch-anchored AOS bucket used in the dedupe key.
pub fn pass_reminder_aos_bucket(aos_at: DateTime<Utc>) -> i64 {
    aos_at
        .timestamp()
        .div_euclid(PASS_REMINDER_DEDUPE_BUCKET_SECS)
}

/// Dedupe key: SHA-256 hex of `watchdog_id|norad_id|aos_bucket`.
pub fn pass_reminder_dedupe_key(watchdog_id: Uuid, norad_id: i64, aos_at: DateTime<Utc>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(
        format!(
            "{watchdog_id}|{norad_id}|{}",
            pass_reminder_aos_bucket(aos_at)
        )
        .as_bytes(),
    );
    hex::encode(hasher.finalize())
}

/// Run one satellite pass reminder pass using the current time and no shutdown
/// signal. Returns the number of inserted alert events.
pub async fn run_pass_reminders(
    pool: &PgPool,
    config: &Config,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let (_shutdown_tx, shutdown_rx) = watch::channel(false);
    run_pass_reminders_with_shutdown(pool, config, now, &shutdown_rx).await
}

/// Run one pass reminder pass, stopping before the next watchdog when
/// `shutdown` becomes `true`.
pub async fn run_pass_reminders_with_shutdown(
    pool: &PgPool,
    config: &Config,
    now: DateTime<Utc>,
    shutdown: &watch::Receiver<bool>,
) -> anyhow::Result<usize> {
    let tick_interval = Duration::from_std(config.pass_reminder_interval).unwrap_or_else(|_| {
        tracing::warn!(
            "PASS_REMINDER_INTERVAL_SECS exceeds chrono duration range; clamping lookahead"
        );
        Duration::days(365)
    });

    let watchdogs: Vec<SatelliteWatchdogRow> = sqlx::query_as(SATELLITE_WATCHDOG_SQL)
        .fetch_all(pool)
        .await
        .context("loading satellite pass watchdogs")?;

    let mut inserted = 0;
    for watchdog in watchdogs {
        if *shutdown.borrow() {
            break;
        }

        let Some(norad_id) = watchdog.satellite_norad_id else {
            continue;
        };
        let (Some(center_lat), Some(center_lon)) = (watchdog.center_lat, watchdog.center_lon)
        else {
            tracing::warn!(
                watchdog_id = %watchdog.id,
                "skipping satellite watchdog without observer center coordinates"
            );
            continue;
        };
        let Some(tle_line1) = watchdog.tle_line1.as_deref() else {
            tracing::warn!(
                watchdog_id = %watchdog.id,
                norad_id,
                "skipping satellite watchdog: satellite has no active TLE"
            );
            continue;
        };
        let Some(tle_line2) = watchdog.tle_line2.as_deref() else {
            tracing::warn!(
                watchdog_id = %watchdog.id,
                norad_id,
                "skipping satellite watchdog: satellite has no active TLE"
            );
            continue;
        };
        if watchdog.tle_epoch.is_none() || !tle_is_valid(tle_line1, tle_line2) {
            tracing::warn!(
                watchdog_id = %watchdog.id,
                norad_id,
                "skipping satellite watchdog: satellite has no usable active TLE"
            );
            continue;
        }
        let satellite_name = watchdog
            .satellite_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| norad_id.to_string());

        let effective_lead =
            effective_reminder_lead(watchdog.satellite_notify_before_min, tick_interval);
        let passes = upcoming_reminder_passes_with_lead(
            SatelliteTle::new(tle_line1, tle_line2),
            Observer {
                lat: center_lat,
                lon: center_lon,
            },
            now,
            watchdog.satellite_min_elevation_deg,
            effective_lead,
        );

        for pass in passes {
            let title = reminder_title(&satellite_name, now, &pass);
            let (body, payload) = reminder_body_and_payload(
                &satellite_name,
                norad_id,
                &pass,
                &config.public_base_url,
            );
            let dedupe_key = pass_reminder_dedupe_key(watchdog.id, norad_id, pass.aos_at);
            let entity_id = norad_id.to_string();

            let mut tx = pool
                .begin()
                .await
                .context("starting satellite pass reminder transaction")?;
            let inserted_id: Option<Uuid> = sqlx::query_scalar(INSERT_SATELLITE_ALERT_SQL)
                .bind(watchdog.id)
                .bind(watchdog.user_id)
                .bind(&entity_id)
                .bind(&title)
                .bind(&body)
                .bind(&payload)
                .bind(&dedupe_key)
                .fetch_optional(&mut *tx)
                .await
                .context("inserting satellite pass alert event")?;

            if inserted_id.is_some() {
                sqlx::query("UPDATE watchdogs SET last_fired_at = $2 WHERE id = $1")
                    .bind(watchdog.id)
                    .bind(now)
                    .execute(&mut *tx)
                    .await
                    .context("updating satellite watchdog last_fired_at")?;
                inserted += 1;
            }
            tx.commit()
                .await
                .context("committing satellite pass reminder transaction")?;
        }
    }

    Ok(inserted)
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use sqlx::PgPool;

    use super::*;
    use crate::config::Config;
    use crate::dispatcher::{delivery_client, run_dispatcher_with_shutdown_at};

    const ISS_LINE1: &str = "1 25544U 98067A   08264.51782528 -.00002182  00000-0 -11606-4 0  2927";
    const ISS_LINE2: &str = "2 25544  51.6416 247.4627 0006703 130.5360 325.0288 15.72125391563537";

    fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, hour, minute, second)
            .single()
            .expect("valid timestamp")
    }

    fn iss_epoch() -> DateTime<Utc> {
        utc(2008, 9, 20, 12, 25, 40)
    }

    fn warsaw() -> Observer {
        Observer {
            lat: 52.2297,
            lon: 21.0122,
        }
    }

    fn test_config() -> Config {
        Config::from_lookup(|_| None).expect("default config")
    }

    #[test]
    fn selects_only_passes_inside_the_lead_window() {
        let now = utc(2008, 9, 20, 18, 10, 0);
        let tle = SatelliteTle::new(ISS_LINE1, ISS_LINE2);

        let due = upcoming_reminder_passes(tle, warsaw(), now, 10, 15);
        assert_eq!(due.len(), 1, "the known ISS pass is 12 minutes away");
        assert!(due[0].aos_at > now);
        assert!(due[0].aos_at - now <= Duration::minutes(15));

        assert!(
            upcoming_reminder_passes(tle, warsaw(), now, 10, 5).is_empty(),
            "5 minutes before the pass is still outside a 5 minute window"
        );
        assert!(
            upcoming_reminder_passes(tle, warsaw(), utc(2008, 9, 20, 18, 30, 0), 10, 15).is_empty(),
            "passes after AOS are not reminded again"
        );
        assert!(
            upcoming_reminder_passes(
                SatelliteTle::new("not a tle", "still not a tle"),
                warsaw(),
                now,
                10,
                15
            )
            .is_empty()
        );
        assert_eq!(reminder_window_hours(15), 24);
        assert_eq!(reminder_window_hours(180), 24);
    }

    #[test]
    fn lead_lookahead_selects_passes_with_zero_and_short_leads() {
        let tle = SatelliteTle::new(ISS_LINE1, ISS_LINE2);
        let pass = upcoming_reminder_passes(tle, warsaw(), utc(2008, 9, 20, 18, 10, 0), 10, 15)
            .into_iter()
            .next()
            .expect("known ISS pass");
        let aos = pass.aos_at;
        let tick = Duration::seconds(300);

        assert_eq!(effective_reminder_lead(0, tick), tick);
        assert_eq!(effective_reminder_lead(1, tick), tick);
        assert_eq!(effective_reminder_lead(15, tick), Duration::minutes(15));

        // A zero pure lead selects nothing; the scheduler combines it with the
        // tick interval so the pass is caught 30 seconds before AOS.
        let before = aos - Duration::seconds(30);
        assert!(
            upcoming_reminder_passes_with_lead(tle, warsaw(), before, 10, Duration::zero())
                .is_empty()
        );
        let selected = upcoming_reminder_passes_with_lead(tle, warsaw(), before, 10, tick);
        assert_eq!(selected.len(), 1);
        assert!(selected[0].aos_at > before);

        // A one-minute watchdog lead 90 seconds before AOS is outside the pure
        // lead but inside the minimum 300-second tick lookahead.
        let earlier = aos - Duration::seconds(90);
        assert!(
            upcoming_reminder_passes_with_lead(tle, warsaw(), earlier, 10, Duration::minutes(1))
                .is_empty()
        );
        let selected = upcoming_reminder_passes_with_lead(tle, warsaw(), earlier, 10, tick);
        assert_eq!(selected.len(), 1);
        assert!(selected[0].aos_at > earlier);

        // AOS is never reminded at or after the pass start, even with a wide
        // lead, and negative leads select nothing. Shift past AOS because the
        // interpolated AOS grid phase has sub-second jitter between runs.
        let after = aos + Duration::seconds(30);
        assert!(upcoming_reminder_passes_with_lead(tle, warsaw(), after, 10, tick).is_empty());
        assert!(
            upcoming_reminder_passes_with_lead(
                tle,
                warsaw(),
                after + Duration::seconds(60),
                10,
                tick
            )
            .is_empty()
        );
        assert!(
            upcoming_reminder_passes_with_lead(tle, warsaw(), before, 10, Duration::seconds(-1))
                .is_empty()
        );
    }

    #[test]
    fn builds_polish_title_body_and_safe_payload() {
        let now = utc(2008, 9, 20, 18, 10, 0);
        let pass = upcoming_reminder_passes(
            SatelliteTle::new(ISS_LINE1, ISS_LINE2),
            warsaw(),
            now,
            10,
            15,
        )
        .remove(0);

        assert_eq!(reminder_title("ISS", now, &pass), "Przelot ISS za 12 min");
        assert_eq!(
            reminder_title("ISS", utc(2008, 9, 20, 18, 22, 0), &pass),
            "Przelot ISS za chwilę"
        );

        let (body, payload) = reminder_body_and_payload("ISS", 25544, &pass, "https://rf.example/");
        assert!(body.contains("maks. elewacja"), "{body}");
        assert!(body.contains("Azymut AOS"), "{body}");
        assert!(body.contains("https://rf.example/open-data/satellites?sat=25544"));
        let raw = payload.to_string();
        assert!(
            !raw.contains("25544U"),
            "payload must not contain TLE lines"
        );
        assert!(!raw.contains(ISS_LINE2));
        assert_eq!(payload["norad_cat_id"], 25544);
        assert_eq!(
            payload["link"],
            "https://rf.example/open-data/satellites?sat=25544"
        );
        assert!(payload.get("aos_at").is_some());
        assert!(payload.get("los_at").is_some());
        assert!(payload.get("max_elevation_deg").is_some());
        assert!(payload.get("aos_azimuth_deg").is_some());

        let watchdog_id = Uuid::parse_str("11111111-2222-3333-4444-555555555555").unwrap();
        let key = pass_reminder_dedupe_key(watchdog_id, 25544, pass.aos_at);
        let expected = {
            let mut hasher = Sha256::new();
            hasher.update(
                format!(
                    "{watchdog_id}|25544|{}",
                    pass_reminder_aos_bucket(pass.aos_at)
                )
                .as_bytes(),
            );
            hex::encode(hasher.finalize())
        };
        assert_eq!(key, expected);
        assert_eq!(key.len(), 64);

        // Sub-second phase jitter across an integer-second boundary must not
        // change the dedupe key; a different bucket must.
        let near_boundary = utc(2026, 12, 17, 18, 22, 12);
        let before = near_boundary - Duration::milliseconds(1);
        let after = near_boundary + Duration::milliseconds(1);
        assert_eq!(before.timestamp(), near_boundary.timestamp() - 1);
        assert_eq!(
            pass_reminder_dedupe_key(watchdog_id, 25544, before),
            pass_reminder_dedupe_key(watchdog_id, 25544, after)
        );
        let later_bucket = after + Duration::seconds(PASS_REMINDER_DEDUPE_BUCKET_SECS);
        assert_ne!(
            pass_reminder_dedupe_key(watchdog_id, 25544, after),
            pass_reminder_dedupe_key(watchdog_id, 25544, later_bucket),
            "passes in different epoch buckets keep distinct dedupe keys"
        );
    }

    async fn create_user(pool: &PgPool, username: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO users (username, password_hash) VALUES ($1, 'test-hash') RETURNING id",
        )
        .bind(username)
        .fetch_one(pool)
        .await
        .expect("user is created")
    }

    async fn seed_satellites(pool: &PgPool) {
        sqlx::query(
            "INSERT INTO satellites
                 (norad_cat_id, name, status, tle_line1, tle_line2, tle_epoch, tle_source)
             VALUES
                 (25544, 'ISS', 'IN_ORBIT', $1, $2, $3, 'CELESTRAK'),
                 (7530, 'NO TLE', 'IN_ORBIT', NULL, NULL, NULL, NULL)",
        )
        .bind(ISS_LINE1)
        .bind(ISS_LINE2)
        .bind(iss_epoch())
        .execute(pool)
        .await
        .expect("satellites seeded");
    }

    async fn create_satellite_watchdog(
        pool: &PgPool,
        user_id: Uuid,
        norad_id: i64,
        notify_before_min: i16,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO watchdogs
                 (user_id, name, channel_type, target_endpoint, center_point,
                  satellite_norad_id, satellite_min_elevation_deg,
                  satellite_notify_before_min, event_types)
             VALUES
                 ($1, 'Przeloty', 'DISCORD_WEBHOOK',
                  'https://discord.com/api/webhooks/1/token',
                  ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
                  $2, 10, $3, ARRAY['SATELLITE_PASS'])
             RETURNING id",
        )
        .bind(user_id)
        .bind(norad_id)
        .bind(notify_before_min)
        .fetch_one(pool)
        .await
        .expect("satellite watchdog created")
    }

    async fn alert_count(pool: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM alert_events")
            .fetch_one(pool)
            .await
            .expect("alert count")
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn pass_reminders_insert_once_and_respect_watchdog_state(pool: PgPool) {
        let user = create_user(&pool, "pass-reminders").await;
        seed_satellites(&pool).await;
        let watchdog = create_satellite_watchdog(&pool, user, 25544, 15).await;
        let now = utc(2008, 9, 20, 18, 10, 0);
        let config = test_config();

        let inserted = run_pass_reminders(&pool, &config, now)
            .await
            .expect("first reminder pass");
        assert_eq!(inserted, 1);

        #[derive(sqlx::FromRow)]
        struct AlertRow {
            event_type: String,
            entity_type: String,
            entity_id: String,
            title: String,
            body: String,
            payload: Value,
            dedupe_key: String,
            status: String,
            read_at: Option<DateTime<Utc>>,
            dismissed_at: Option<DateTime<Utc>>,
        }
        let alert: AlertRow = sqlx::query_as(
            "SELECT event_type, entity_type, entity_id, title, body, payload,
                    dedupe_key, status, read_at, dismissed_at
             FROM alert_events WHERE watchdog_id = $1",
        )
        .bind(watchdog)
        .fetch_one(&pool)
        .await
        .expect("satellite alert event");
        assert_eq!(alert.event_type, "SATELLITE_PASS");
        assert_eq!(alert.entity_type, "SATELLITE");
        assert_eq!(alert.entity_id, "25544");
        assert_eq!(alert.title, "Przelot ISS za 12 min");
        assert!(alert.body.contains("maks. elewacja"), "{}", alert.body);
        assert!(!alert.payload.to_string().contains("25544U"));
        assert_eq!(alert.status, "PENDING");
        assert!(alert.read_at.is_none());
        assert!(alert.dismissed_at.is_none());
        let aos_at: DateTime<Utc> =
            DateTime::parse_from_rfc3339(alert.payload["aos_at"].as_str().expect("aos_at"))
                .expect("valid aos timestamp")
                .with_timezone(&Utc);
        assert_eq!(
            alert.dedupe_key,
            pass_reminder_dedupe_key(watchdog, 25544, aos_at)
        );
        let last_fired: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT last_fired_at FROM watchdogs WHERE id = $1")
                .bind(watchdog)
                .fetch_one(&pool)
                .await
                .expect("last_fired_at");
        assert_eq!(last_fired, Some(now));

        let inserted = run_pass_reminders(&pool, &config, now)
            .await
            .expect("second reminder pass");
        assert_eq!(inserted, 0, "a second run must dedupe the same pass");
        assert_eq!(alert_count(&pool).await, 1);

        // Too short a lead window produces no alert.
        sqlx::query("DELETE FROM alert_events")
            .execute(&pool)
            .await
            .expect("clear events");
        sqlx::query("UPDATE watchdogs SET satellite_notify_before_min = 5 WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("shorten lead window");
        assert_eq!(
            run_pass_reminders(&pool, &config, now)
                .await
                .expect("outside window pass"),
            0
        );
        // A now after AOS does not remind an already started pass.
        sqlx::query("UPDATE watchdogs SET satellite_notify_before_min = 15 WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("restore lead window");
        assert_eq!(
            run_pass_reminders(&pool, &config, utc(2008, 9, 20, 18, 30, 0))
                .await
                .expect("after AOS pass"),
            0
        );

        // An inactive watchdog is ignored.
        sqlx::query("UPDATE watchdogs SET is_active = false WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("deactivate watchdog");
        assert_eq!(
            run_pass_reminders(&pool, &config, now)
                .await
                .expect("inactive watchdog pass"),
            0
        );
        assert_eq!(alert_count(&pool).await, 0);

        // Re-activate and run with a tick phase shifted by 7 seconds across the
        // interpolated AOS second boundary; the pass must still dedupe.
        sqlx::query("UPDATE watchdogs SET is_active = true WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("reactivate watchdog");
        assert_eq!(
            run_pass_reminders(&pool, &config, now)
                .await
                .expect("baseline reminder"),
            1
        );
        assert_eq!(
            run_pass_reminders(&pool, &config, now + Duration::seconds(7))
                .await
                .expect("phase shifted reminder"),
            0,
            "a shifted tick must not duplicate the pass reminder"
        );
        assert_eq!(alert_count(&pool).await, 1);
        sqlx::query("DELETE FROM alert_events")
            .execute(&pool)
            .await
            .expect("clear events after shifted check");
        sqlx::query("UPDATE watchdogs SET is_active = false WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("deactivate watchdog again");

        // A satellite without an active TLE is skipped without failing.
        let second_user = create_user(&pool, "pass-reminders-no-tle").await;
        let _no_tle = create_satellite_watchdog(&pool, second_user, 7530, 15).await;
        assert_eq!(
            run_pass_reminders(&pool, &config, now)
                .await
                .expect("missing TLE must not fail"),
            0
        );
        assert_eq!(alert_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn pass_reminders_honor_minimum_lookahead_for_short_and_zero_leads(pool: PgPool) {
        let user = create_user(&pool, "pass-reminders-lookahead").await;
        seed_satellites(&pool).await;
        let config = test_config();
        let tle = SatelliteTle::new(ISS_LINE1, ISS_LINE2);
        let pass = upcoming_reminder_passes(tle, warsaw(), utc(2008, 9, 20, 18, 10, 0), 10, 15)
            .into_iter()
            .next()
            .expect("known ISS pass");
        let aos_at = pass.aos_at;

        let watchdog = create_satellite_watchdog(&pool, user, 25544, 0).await;
        let before_zero_lead = aos_at - Duration::seconds(30);
        assert_eq!(
            run_pass_reminders(&pool, &config, before_zero_lead)
                .await
                .expect("zero lead reminder"),
            1,
            "notify_before_min=0 must catch the pass on the tick before AOS"
        );
        assert_eq!(
            run_pass_reminders(&pool, &config, before_zero_lead)
                .await
                .expect("duplicate zero lead reminder"),
            0
        );
        assert_eq!(
            run_pass_reminders(&pool, &config, before_zero_lead + Duration::seconds(7))
                .await
                .expect("shifted zero lead reminder"),
            0,
            "a shifted tick must not duplicate the same pass reminder"
        );
        assert_eq!(alert_count(&pool).await, 1);

        sqlx::query("DELETE FROM alert_events")
            .execute(&pool)
            .await
            .expect("clear events");
        sqlx::query("UPDATE watchdogs SET satellite_notify_before_min = 1 WHERE id = $1")
            .bind(watchdog)
            .execute(&pool)
            .await
            .expect("set one minute lead");
        let before_short_lead = aos_at - Duration::seconds(90);
        assert_eq!(
            run_pass_reminders(&pool, &config, before_short_lead)
                .await
                .expect("one minute lead reminder"),
            1,
            "a one minute lead must use the tick interval lookahead"
        );
        assert_eq!(
            run_pass_reminders(&pool, &config, before_short_lead + Duration::seconds(5))
                .await
                .expect("shifted one minute lead reminder"),
            0,
            "a shifted tick must not duplicate the short lead reminder"
        );
        assert_eq!(alert_count(&pool).await, 1);

        // Once AOS has passed the pass is never reminded, even with a wide
        // scheduler lookahead.
        sqlx::query("DELETE FROM alert_events")
            .execute(&pool)
            .await
            .expect("clear events after short lead");
        assert_eq!(
            run_pass_reminders(&pool, &config, aos_at + Duration::seconds(30))
                .await
                .expect("after AOS reminder"),
            0
        );
        assert_eq!(alert_count(&pool).await, 0);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn satellite_pass_alert_respects_quiet_hours_and_digest(pool: PgPool) {
        let user = create_user(&pool, "satellite-quiet").await;
        let watchdog: Uuid = sqlx::query_scalar(
            "INSERT INTO watchdogs
                 (user_id, name, channel_type, target_endpoint, freq_min_hz, event_types,
                  quiet_hours_start_min, quiet_hours_end_min)
             VALUES ($1, 'Quiet satellite', 'DISCORD_WEBHOOK',
                     'https://discord.com/api/webhooks/1/token', 145000000,
                     ARRAY['SATELLITE_PASS'], 22 * 60, 7 * 60)
             RETURNING id",
        )
        .bind(user)
        .fetch_one(&pool)
        .await
        .expect("quiet watchdog");

        let now = utc(2026, 12, 17, 23, 0, 0); // 00:00 Europe/Warsaw
        let event: Uuid = sqlx::query_scalar(
            "INSERT INTO alert_events
                 (watchdog_id, user_id, event_type, entity_type, entity_id,
                  title, body, dedupe_key, next_attempt_at)
             VALUES ($1, $2, 'SATELLITE_PASS', 'SATELLITE', '25544',
                     'Przelot ISS za 12 min', 'Treść', $3, $4)
             RETURNING id",
        )
        .bind(watchdog)
        .bind(user)
        .bind("q".repeat(64))
        .bind(now)
        .fetch_one(&pool)
        .await
        .expect("satellite event");

        let client = delivery_client().expect("client");
        let (_tx, rx) = watch::channel(false);
        let processed = run_dispatcher_with_shutdown_at(&pool, &test_config(), &client, &rx, now)
            .await
            .expect("quiet dispatcher");
        assert_eq!(processed, 1);
        let (status, next_attempt_at): (String, DateTime<Utc>) =
            sqlx::query_as("SELECT status, next_attempt_at FROM alert_events WHERE id = $1")
                .bind(event)
                .fetch_one(&pool)
                .await
                .expect("deferred event");
        assert_eq!(status, "PENDING");
        assert_eq!(next_attempt_at, utc(2026, 12, 18, 6, 0, 0));

        // A digest-enabled watchdog keeps non-TEST events (including
        // SATELLITE_PASS) out of the immediate dispatcher.
        sqlx::query(
            "UPDATE watchdogs
             SET quiet_hours_start_min = NULL, quiet_hours_end_min = NULL,
                 digest_enabled = true, digest_hour = 8
             WHERE id = $1",
        )
        .bind(watchdog)
        .execute(&pool)
        .await
        .expect("enable digest");
        let digest_now = utc(2026, 12, 17, 8, 0, 0); // 09:00 Europe/Warsaw
        sqlx::query("UPDATE alert_events SET next_attempt_at = $2 WHERE id = $1")
            .bind(event)
            .bind(digest_now)
            .execute(&pool)
            .await
            .expect("reschedule event");
        let processed =
            run_dispatcher_with_shutdown_at(&pool, &test_config(), &client, &rx, digest_now)
                .await
                .expect("digest dispatcher");
        assert_eq!(processed, 0, "digest watchdogs are handled by run_digest");
        let status: String = sqlx::query_scalar("SELECT status FROM alert_events WHERE id = $1")
            .bind(event)
            .fetch_one(&pool)
            .await
            .expect("digest event status");
        assert_eq!(status, "PENDING");
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn pass_reminders_skip_satellite_watchdogs_without_satellite_pass_event_type(
        pool: PgPool,
    ) {
        let user = create_user(&pool, "pass-reminders-event-filter").await;
        seed_satellites(&pool).await;
        sqlx::query(
            "INSERT INTO watchdogs
                 (user_id, name, channel_type, target_endpoint, center_point,
                  satellite_norad_id, satellite_min_elevation_deg,
                  satellite_notify_before_min, event_types)
             VALUES
                 ($1, 'No pass event', 'DISCORD_WEBHOOK',
                  'https://discord.com/api/webhooks/1/token',
                  ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography,
                  25544, 10, 15, ARRAY['STATION_NEW'])",
        )
        .bind(user)
        .execute(&pool)
        .await
        .expect("satellite watchdog without SATELLITE_PASS");

        let now = utc(2008, 9, 20, 18, 10, 0);
        assert_eq!(
            run_pass_reminders(&pool, &test_config(), now)
                .await
                .expect("filtered pass reminders"),
            0
        );
        assert_eq!(alert_count(&pool).await, 0);
    }
}
