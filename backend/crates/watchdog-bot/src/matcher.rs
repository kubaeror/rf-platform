//! Pure event classification and watchdog matching.
//!
//! Everything in this module is independent of the database so the matching
//! rules can be tested exhaustively without a PostGIS instance. The database
//! layer in [`crate::db`] loads history rows, converts them into
//! [`AlertCandidate`] values, and calls [`matches`].

use std::fmt::{self, Display, Formatter};

use chrono::{DateTime, Utc};
use core_models::coords::Coordinate;
use core_models::geo::haversine_km;
use serde_json::Value;
use uuid::Uuid;

/// Default watchdog area radius when `radius_meters` is not set.
pub const DEFAULT_RADIUS_METERS: i32 = 50_000;

/// One event type a watchdog can subscribe to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    StationNew,
    StationChanged,
    StationExpired,
    ChannelNew,
    ChannelChanged,
    ChannelExpired,
    RepeaterNew,
    RepeaterChanged,
    RepeaterStatus,
    BtsNew,
    BtsChanged,
    BtsMatchChanged,
    BtsExpired,
    SatellitePass,
    Test,
}

impl EventKind {
    /// Database/wire representation of the event type.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StationNew => "STATION_NEW",
            Self::StationChanged => "STATION_CHANGED",
            Self::StationExpired => "STATION_EXPIRED",
            Self::ChannelNew => "CHANNEL_NEW",
            Self::ChannelChanged => "CHANNEL_CHANGED",
            Self::ChannelExpired => "CHANNEL_EXPIRED",
            Self::RepeaterNew => "REPEATER_NEW",
            Self::RepeaterChanged => "REPEATER_CHANGED",
            Self::RepeaterStatus => "REPEATER_STATUS",
            Self::BtsNew => "BTS_NEW",
            Self::BtsChanged => "BTS_CHANGED",
            Self::BtsMatchChanged => "BTS_MATCH_CHANGED",
            Self::BtsExpired => "BTS_EXPIRED",
            Self::SatellitePass => "SATELLITE_PASS",
            Self::Test => "TEST",
        }
    }

    /// Whether this is a derived BTS site event.
    pub fn is_bts(self) -> bool {
        matches!(
            self,
            Self::BtsNew | Self::BtsChanged | Self::BtsMatchChanged | Self::BtsExpired
        )
    }

    /// Whether this is a channel event.
    pub fn is_channel(self) -> bool {
        matches!(
            self,
            Self::ChannelNew | Self::ChannelChanged | Self::ChannelExpired
        )
    }

    /// Whether this is a live repeater event.
    pub fn is_repeater(self) -> bool {
        matches!(
            self,
            Self::RepeaterNew | Self::RepeaterChanged | Self::RepeaterStatus
        )
    }

    /// Parse a database/wire event type. Unknown values return `None`.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "STATION_NEW" => Some(Self::StationNew),
            "STATION_CHANGED" => Some(Self::StationChanged),
            "STATION_EXPIRED" => Some(Self::StationExpired),
            "CHANNEL_NEW" => Some(Self::ChannelNew),
            "CHANNEL_CHANGED" => Some(Self::ChannelChanged),
            "CHANNEL_EXPIRED" => Some(Self::ChannelExpired),
            "REPEATER_NEW" => Some(Self::RepeaterNew),
            "REPEATER_CHANGED" => Some(Self::RepeaterChanged),
            "REPEATER_STATUS" => Some(Self::RepeaterStatus),
            "BTS_NEW" => Some(Self::BtsNew),
            "BTS_CHANGED" => Some(Self::BtsChanged),
            "BTS_MATCH_CHANGED" => Some(Self::BtsMatchChanged),
            "BTS_EXPIRED" => Some(Self::BtsExpired),
            "SATELLITE_PASS" => Some(Self::SatellitePass),
            "TEST" => Some(Self::Test),
            _ => None,
        }
    }
}

impl Display for EventKind {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A WGS84 point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoPoint {
    pub lat: f64,
    pub lon: f64,
}

/// The watchdog fields needed to decide whether an event matches.
#[derive(Clone, PartialEq)]
pub struct WatchdogRow {
    pub id: Uuid,
    pub user_id: Option<Uuid>,
    pub name: String,
    pub channel_type: String,
    pub target_endpoint: String,
    pub center: Option<GeoPoint>,
    pub radius_meters: Option<i32>,
    pub teryt_code: Option<String>,
    pub station_id: Option<Uuid>,
    pub bts_site_key: Option<String>,
    pub satellite_norad_id: Option<i64>,
    pub freq_min_hz: Option<i64>,
    pub freq_max_hz: Option<i64>,
    pub event_types: Vec<String>,
    pub is_active: bool,
    pub quiet_hours_start_min: Option<i16>,
    pub quiet_hours_end_min: Option<i16>,
    pub quiet_hours_timezone: String,
    pub digest_enabled: bool,
    pub digest_hour: i16,
    pub last_digest_at: Option<DateTime<Utc>>,
}

impl std::fmt::Debug for WatchdogRow {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WatchdogRow")
            .field("id", &self.id)
            .field("user_id", &self.user_id)
            .field("name", &self.name)
            .field("channel_type", &self.channel_type)
            .field("target_endpoint", &"<redacted>")
            .field("center", &self.center)
            .field("radius_meters", &self.radius_meters)
            .field("teryt_code", &self.teryt_code)
            .field("station_id", &self.station_id)
            .field("bts_site_key", &self.bts_site_key)
            .field("satellite_norad_id", &self.satellite_norad_id)
            .field("freq_min_hz", &self.freq_min_hz)
            .field("freq_max_hz", &self.freq_max_hz)
            .field("event_types", &self.event_types)
            .field("is_active", &self.is_active)
            .field("quiet_hours_start_min", &self.quiet_hours_start_min)
            .field("quiet_hours_end_min", &self.quiet_hours_end_min)
            .field("quiet_hours_timezone", &self.quiet_hours_timezone)
            .field("digest_enabled", &self.digest_enabled)
            .field("digest_hour", &self.digest_hour)
            .field("last_digest_at", &self.last_digest_at)
            .finish()
    }
}

/// A normalized history event ready to be matched against watchdogs.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertCandidate {
    pub event_kind: EventKind,
    pub entity_type: &'static str,
    pub entity_id: String,
    pub title: String,
    pub body: String,
    pub payload: Value,
    pub location: Option<GeoPoint>,
    pub teryt_code: Option<String>,
    pub station_id: Option<Uuid>,
    pub frequencies: Vec<i64>,
    pub change_id: i64,
}

/// The fields of a channel snapshot used for change detection.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelFields {
    pub freq_tx_hz: i64,
    pub freq_rx_hz: Option<i64>,
    pub status: String,
    pub erp_dbw: Option<f64>,
    pub modulation: String,
    pub channel_role: String,
}

/// Map `station_history.action` to an event type.
pub fn station_event_kind(action: &str) -> Option<EventKind> {
    match action.trim().to_ascii_uppercase().as_str() {
        "CREATED" => Some(EventKind::StationNew),
        "MODIFIED" | "REACTIVATED" => Some(EventKind::StationChanged),
        "EXPIRED" => Some(EventKind::StationExpired),
        _ => None,
    }
}

/// Map `live_repeater_history.change_kind` to an event type.
pub fn repeater_event_kind(change_kind: &str) -> Option<EventKind> {
    match change_kind.trim().to_ascii_uppercase().as_str() {
        "NEW" => Some(EventKind::RepeaterNew),
        "CHANGED" => Some(EventKind::RepeaterChanged),
        "STATUS" | "OFFLINE" => Some(EventKind::RepeaterStatus),
        _ => None,
    }
}

/// Classify one `station_channel_state_history` row.
///
/// A row with no earlier row for the same `(station_id, channel_key)` is new.
/// Later rows only produce an event when a tracked field changed. An expired
/// row is a `CHANNEL_EXPIRED` event, including the first row observed for a
/// channel: a channel that appears already expired is not reported as new. The
/// event is suppressed only when the parent station also expired on the same
/// snapshot date, which avoids a per-channel flood on station expiry.
pub fn channel_event_kind(
    is_first: bool,
    current: &ChannelFields,
    previous: Option<&ChannelFields>,
    station_expired_same_snapshot: bool,
) -> Option<EventKind> {
    if !is_first && previous == Some(current) {
        return None;
    }

    if current.status.eq_ignore_ascii_case("EXPIRED") {
        if station_expired_same_snapshot {
            return None;
        }
        return Some(EventKind::ChannelExpired);
    }

    if is_first || previous.is_none() {
        return Some(EventKind::ChannelNew);
    }

    Some(EventKind::ChannelChanged)
}

/// Whether an event matches every filter the watchdog specifies.
///
/// Area, TERYT, and frequency filters are ANDed. A specified filter fails when
/// the candidate does not carry the corresponding attribute.
pub fn matches(watchdog: &WatchdogRow, candidate: &AlertCandidate) -> bool {
    if !watchdog.is_active {
        return false;
    }
    // Satellite watchdogs are handled exclusively by the pass reminder
    // scheduler. Never let a malformed stored event_types list deliver
    // station/channel/repeater/BTS events through the generic matcher.
    if watchdog.satellite_norad_id.is_some() {
        return false;
    }
    if !watchdog
        .event_types
        .iter()
        .any(|event| event == candidate.event_kind.as_str())
    {
        return false;
    }

    if let Some(station_id) = watchdog.station_id
        && candidate.station_id != Some(station_id)
    {
        return false;
    }

    if let Some(site_key) = watchdog
        .bts_site_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        && (candidate.entity_type != "BTS_SITE" || candidate.entity_id != site_key)
    {
        return false;
    }

    if let Some(center) = watchdog.center {
        let Some(location) = candidate.location else {
            return false;
        };
        let Some(distance) = distance_meters(center, location) else {
            return false;
        };
        let radius_meters = f64::from(watchdog.radius_meters.unwrap_or(DEFAULT_RADIUS_METERS));
        if distance > radius_meters {
            return false;
        }
    }

    if let Some(teryt) = watchdog
        .teryt_code
        .as_deref()
        .map(str::trim)
        .filter(|code| !code.is_empty())
    {
        let Some(entity_teryt) = candidate.teryt_code.as_deref() else {
            return false;
        };
        if !entity_teryt.trim().starts_with(teryt) {
            return false;
        }
    }

    if watchdog.freq_min_hz.is_some() || watchdog.freq_max_hz.is_some() {
        let min = watchdog.freq_min_hz.unwrap_or(i64::MIN);
        let max = watchdog.freq_max_hz.unwrap_or(i64::MAX);
        if !candidate
            .frequencies
            .iter()
            .any(|frequency| *frequency >= min && *frequency <= max)
        {
            return false;
        }
    }

    true
}

/// Build the station deep link used by alert bodies.
pub fn station_deep_link(public_base_url: &str, station_id: Uuid) -> String {
    format!(
        "{}/map?station={station_id}",
        public_base_url.trim_end_matches('/')
    )
}

/// Build the live repeater deep link used by alert bodies.
///
/// The colon is percent-encoded consistently with the Atom feed and WebPush
/// deep links (`URLSearchParams` decodes `%3A` back to the `repeater:<id>`
/// query value).
pub fn repeater_deep_link(public_base_url: &str, repeater_id: Uuid) -> String {
    format!(
        "{}/map?live=repeater%3A{repeater_id}",
        public_base_url.trim_end_matches('/')
    )
}

/// Build the derived BTS site deep link used by alert bodies.
///
/// The site key contains a colon (`uke:...`/`cell:...`), so the query pair is
/// encoded by [`url::Url`] to match the `/bts?site=` route.
pub fn bts_deep_link(public_base_url: &str, site_key: &str) -> String {
    let base = public_base_url.trim_end_matches('/');
    let Ok(mut link) = url::Url::parse(&format!("{base}/bts")) else {
        return format!("{base}/bts?site={site_key}");
    };
    link.query_pairs_mut().append_pair("site", site_key);
    link.to_string()
}

/// Format a frequency in Hz as MHz with three decimals.
pub fn format_frequency(hz: i64) -> String {
    format!("{:.3} MHz", hz as f64 / 1_000_000.0)
}

/// Polish label for a lifecycle or live status value.
pub fn status_label(status: &str) -> &'static str {
    match status.trim().to_ascii_uppercase().as_str() {
        "ACTIVE" => "Aktywny",
        "EXPIRED" => "Wygasły",
        "CONFIRMED_DEAD" => "Potwierdzony jako nieaktywny",
        "ONLINE" => "Online",
        "OFFLINE" => "Offline",
        _ => "Nieznany",
    }
}

/// Polish label for a channel modulation value.
pub fn modulation_label(modulation: &str) -> &'static str {
    match modulation.trim().to_ascii_uppercase().as_str() {
        "AM" => "AM (amplituda)",
        "FM" => "FM (częstotliwość)",
        "SSB" => "SSB (jednowstęgowa)",
        "CW" => "CW (telegrafia)",
        "PM" => "PM (faza)",
        "PULSE" => "Impulsowa",
        "OFDM" => "OFDM",
        "DIGITAL" => "Cyfrowa",
        _ => "Nieznana",
    }
}

/// Polish label for a derived BTS match state.
pub fn match_state_label(state: &str) -> &'static str {
    match state.trim().to_ascii_uppercase().as_str() {
        "MATCHED" => "Dopasowany",
        "UKE_ONLY" => "Tylko UKE",
        "OPENCELLID_ONLY" => "Tylko OpenCelliD",
        "AMBIGUOUS" => "Niejednoznaczny",
        _ => "Nieznany",
    }
}

/// Polish label for a derived BTS match method.
pub fn match_method_label(method: &str) -> &'static str {
    match method.trim().to_ascii_lowercase().as_str() {
        "operator_tech_distance" => "odległość i technologia",
        "uke_only" => "tylko pozwolenie UKE",
        "manual_override" => "nadpisanie administratora",
        "multiple_candidates" => "wielu kandydatów",
        "cell_cluster" => "klaster komórek",
        _ => "Nieznana",
    }
}

/// Polish label for a derived BTS operator key.
pub fn operator_label(operator_key: &str) -> &'static str {
    match operator_key.trim().to_ascii_lowercase().as_str() {
        "plus" => "Plus",
        "t-mobile" => "T-Mobile",
        "orange" => "Orange",
        "play" => "Play",
        _ => "Nieznany",
    }
}

/// Read an optional string from a JSON object.
pub fn json_string(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

/// Read a `{lat, lon}` point from JSON.
pub fn json_location(value: Option<&Value>) -> Option<GeoPoint> {
    let value = value?;
    let lat = value.get("lat")?.as_f64()?;
    let lon = value.get("lon")?.as_f64()?;
    Some(GeoPoint { lat, lon })
}

/// Convert a [`GeoPoint`] into a validated core coordinate.
pub fn coordinate(point: GeoPoint) -> Option<Coordinate> {
    Coordinate::new(point.lat, point.lon).ok()
}

/// Great-circle distance between two points in metres.
pub fn distance_meters(left: GeoPoint, right: GeoPoint) -> Option<f64> {
    let left = coordinate(left)?;
    let right = coordinate(right)?;
    Some(haversine_km(left, right) * 1000.0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn warsaw() -> GeoPoint {
        GeoPoint {
            lat: 52.2297,
            lon: 21.0122,
        }
    }

    fn krakow() -> GeoPoint {
        GeoPoint {
            lat: 50.0647,
            lon: 19.9450,
        }
    }

    fn all_event_types() -> Vec<String> {
        [
            EventKind::StationNew,
            EventKind::StationChanged,
            EventKind::StationExpired,
            EventKind::ChannelNew,
            EventKind::ChannelChanged,
            EventKind::ChannelExpired,
            EventKind::RepeaterNew,
            EventKind::RepeaterChanged,
            EventKind::RepeaterStatus,
            EventKind::BtsNew,
            EventKind::BtsChanged,
            EventKind::BtsMatchChanged,
            EventKind::BtsExpired,
        ]
        .into_iter()
        .map(|kind| kind.as_str().to_string())
        .collect()
    }

    fn watchdog_with(
        center: Option<GeoPoint>,
        radius_meters: Option<i32>,
        teryt_code: Option<&str>,
        freq_min_hz: Option<i64>,
        freq_max_hz: Option<i64>,
    ) -> WatchdogRow {
        WatchdogRow {
            id: Uuid::nil(),
            user_id: Some(Uuid::nil()),
            name: "Test".to_string(),
            channel_type: "DISCORD_WEBHOOK".to_string(),
            target_endpoint: "https://discord.com/api/webhooks/1/token".to_string(),
            center,
            radius_meters,
            teryt_code: teryt_code.map(str::to_string),
            station_id: None,
            bts_site_key: None,
            satellite_norad_id: None,
            freq_min_hz,
            freq_max_hz,
            event_types: all_event_types(),
            is_active: true,
            quiet_hours_start_min: None,
            quiet_hours_end_min: None,
            quiet_hours_timezone: "Europe/Warsaw".to_string(),
            digest_enabled: false,
            digest_hour: 8,
            last_digest_at: None,
        }
    }

    fn candidate_at(location: GeoPoint, frequency: i64) -> AlertCandidate {
        AlertCandidate {
            event_kind: EventKind::StationNew,
            entity_type: "STATION",
            entity_id: "station".to_string(),
            title: "Nowa stacja".to_string(),
            body: "Treść".to_string(),
            payload: json!({}),
            location: Some(location),
            teryt_code: None,
            station_id: Some(Uuid::nil()),
            frequencies: vec![frequency],
            change_id: 1,
        }
    }

    fn uke_candidate_with_teryt(teryt: &str) -> AlertCandidate {
        AlertCandidate {
            event_kind: EventKind::StationNew,
            entity_type: "STATION",
            entity_id: "station".to_string(),
            title: "Nowa stacja".to_string(),
            body: "Treść".to_string(),
            payload: json!({}),
            location: Some(warsaw()),
            teryt_code: Some(teryt.to_string()),
            station_id: Some(Uuid::nil()),
            frequencies: vec![145_500_000],
            change_id: 1,
        }
    }

    fn repeater_candidate_without_teryt() -> AlertCandidate {
        AlertCandidate {
            event_kind: EventKind::RepeaterNew,
            entity_type: "REPEATER",
            entity_id: "repeater".to_string(),
            title: "Nowy przemiennik".to_string(),
            body: "Treść".to_string(),
            payload: json!({}),
            location: Some(warsaw()),
            teryt_code: None,
            station_id: None,
            frequencies: vec![439_000_000],
            change_id: 1,
        }
    }

    fn bts_candidate_with_key(site_key: &str) -> AlertCandidate {
        AlertCandidate {
            event_kind: EventKind::BtsNew,
            entity_type: "BTS_SITE",
            entity_id: site_key.to_string(),
            title: format!("Nowy BTS: {site_key}"),
            body: "Treść".to_string(),
            payload: json!({}),
            location: Some(warsaw()),
            teryt_code: None,
            station_id: None,
            frequencies: Vec::new(),
            change_id: 1,
        }
    }

    #[test]
    fn satellite_watchdogs_are_skipped_by_the_non_satellite_matcher() {
        let candidate = candidate_at(warsaw(), 145_500_000);
        let mut watchdog = watchdog_with(
            Some(warsaw()),
            Some(50_000),
            None,
            Some(145_000_000),
            Some(146_000_000),
        );
        watchdog.event_types = vec!["STATION_NEW".to_string(), "SATELLITE_PASS".to_string()];
        assert!(
            matches(&watchdog, &candidate),
            "a non-satellite watchdog still matches its subscribed events"
        );

        watchdog.satellite_norad_id = Some(25544);
        assert!(
            !matches(&watchdog, &candidate),
            "a satellite target must never receive generic matcher events"
        );
        assert!(!matches(
            &watchdog,
            &bts_candidate_with_key("uke:0123456789abcdef")
        ));

        watchdog.satellite_norad_id = None;
        assert!(
            matches(&watchdog, &candidate),
            "clearing the satellite target restores normal matching"
        );
    }

    #[test]
    fn matcher_requires_all_specified_filters() {
        let watchdog = watchdog_with(
            Some(warsaw()),
            Some(50_000),
            None,
            Some(145_000_000),
            Some(146_000_000),
        );
        assert!(matches(&watchdog, &candidate_at(warsaw(), 145_500_000)));
        assert!(!matches(&watchdog, &candidate_at(krakow(), 145_500_000)));
        assert!(!matches(&watchdog, &candidate_at(warsaw(), 430_000_000)));
    }

    #[test]
    fn teryt_matches_only_uke_entities() {
        let watchdog = watchdog_with(None, None, Some("1465"), None, None);
        assert!(matches(&watchdog, &uke_candidate_with_teryt("146501")));
        assert!(!matches(&watchdog, &repeater_candidate_without_teryt()));
    }

    #[test]
    fn event_type_must_be_enabled() {
        let mut watchdog = watchdog_with(None, None, None, Some(145_000_000), Some(146_000_000));
        watchdog.event_types = vec!["STATION_NEW".to_string()];

        assert!(matches(&watchdog, &candidate_at(warsaw(), 145_500_000)));
        assert!(!matches(&watchdog, &repeater_candidate_without_teryt()));
    }

    #[test]
    fn open_ended_frequency_range_matches() {
        let mut lower_bound = watchdog_with(None, None, None, Some(145_000_000), None);
        lower_bound.event_types = vec!["STATION_NEW".to_string()];
        assert!(matches(&lower_bound, &candidate_at(warsaw(), 145_000_000)));
        assert!(matches(&lower_bound, &candidate_at(warsaw(), 433_000_000)));
        assert!(!matches(&lower_bound, &candidate_at(warsaw(), 144_999_999)));

        let mut upper_bound = watchdog_with(None, None, None, None, Some(146_000_000));
        upper_bound.event_types = vec!["STATION_NEW".to_string()];
        assert!(matches(&upper_bound, &candidate_at(warsaw(), 146_000_000)));
        assert!(matches(&upper_bound, &candidate_at(warsaw(), 145_000_000)));
        assert!(!matches(&upper_bound, &candidate_at(warsaw(), 146_000_001)));
    }

    #[test]
    fn specified_filters_reject_candidates_without_values() {
        let area = watchdog_with(Some(warsaw()), None, None, None, None);
        let mut no_location = candidate_at(warsaw(), 145_500_000);
        no_location.location = None;
        assert!(!matches(&area, &no_location));

        let teryt = watchdog_with(None, None, Some("1465"), None, None);
        assert!(!matches(&teryt, &candidate_at(warsaw(), 145_500_000)));

        let frequency = watchdog_with(None, None, None, Some(145_000_000), None);
        let mut no_frequency = candidate_at(warsaw(), 145_500_000);
        no_frequency.frequencies.clear();
        assert!(!matches(&frequency, &no_frequency));
    }

    #[test]
    fn default_radius_is_fifty_kilometres() {
        let watchdog = watchdog_with(Some(warsaw()), None, None, None, None);
        let inside = GeoPoint {
            lat: warsaw().lat + 0.4496,
            lon: warsaw().lon,
        };
        let outside = GeoPoint {
            lat: warsaw().lat + 0.4600,
            lon: warsaw().lon,
        };

        assert!(matches(&watchdog, &candidate_at(inside, 145_500_000)));
        assert!(!matches(&watchdog, &candidate_at(outside, 145_500_000)));
    }

    #[test]
    fn inactive_watchdogs_never_match() {
        let mut watchdog = watchdog_with(None, None, None, Some(145_000_000), Some(146_000_000));
        watchdog.is_active = false;
        assert!(!matches(&watchdog, &candidate_at(warsaw(), 145_500_000)));

        let mut targeted = watchdog_with(None, None, None, None, None);
        targeted.station_id = Some(Uuid::nil());
        targeted.is_active = false;
        assert!(!matches(&targeted, &candidate_at(warsaw(), 145_500_000)));

        let mut bts_targeted = watchdog_with(None, None, None, None, None);
        bts_targeted.bts_site_key = Some("uke:0123456789abcdef".to_string());
        bts_targeted.is_active = false;
        assert!(!matches(
            &bts_targeted,
            &bts_candidate_with_key("uke:0123456789abcdef")
        ));
    }

    #[test]
    fn station_target_matches_only_that_stations_events() {
        let station_id = Uuid::from_u128(1);
        let other_station = Uuid::from_u128(2);
        let mut watchdog = watchdog_with(None, None, None, None, None);
        watchdog.station_id = Some(station_id);

        let mut station = candidate_at(warsaw(), 145_500_000);
        station.station_id = Some(station_id);
        assert!(matches(&watchdog, &station));

        let mut other_station_candidate = station.clone();
        other_station_candidate.entity_id = "other".to_string();
        other_station_candidate.station_id = Some(other_station);
        assert!(!matches(&watchdog, &other_station_candidate));

        let mut channel = station.clone();
        channel.event_kind = EventKind::ChannelNew;
        channel.entity_type = "CHANNEL";
        channel.station_id = Some(station_id);
        assert!(
            matches(&watchdog, &channel),
            "a channel event belongs to its parent station target"
        );

        let mut other_channel = channel.clone();
        other_channel.station_id = Some(other_station);
        assert!(!matches(&watchdog, &other_channel));

        let mut channel_without_station = channel.clone();
        channel_without_station.station_id = None;
        assert!(!matches(&watchdog, &channel_without_station));

        assert!(!matches(&watchdog, &repeater_candidate_without_teryt()));
        assert!(!matches(
            &watchdog,
            &bts_candidate_with_key("uke:0123456789abcdef")
        ));
    }

    #[test]
    fn bts_target_matches_exact_bts_site_key_only() {
        let mut watchdog = watchdog_with(None, None, None, None, None);
        watchdog.bts_site_key = Some("uke:0123456789abcdef".to_string());

        assert!(matches(
            &watchdog,
            &bts_candidate_with_key("uke:0123456789abcdef")
        ));
        assert!(!matches(&watchdog, &bts_candidate_with_key("cell:42")));

        let mut station_spoof = candidate_at(warsaw(), 145_500_000);
        station_spoof.entity_id = "uke:0123456789abcdef".to_string();
        assert!(
            !matches(&watchdog, &station_spoof),
            "a BTS target requires the BTS_SITE entity type"
        );

        let mut trimmed = watchdog.clone();
        trimmed.bts_site_key = Some("  uke:0123456789abcdef  ".to_string());
        assert!(matches(
            &trimmed,
            &bts_candidate_with_key("uke:0123456789abcdef")
        ));
    }

    #[test]
    fn station_target_composes_with_teryt_frequency_and_area_filters() {
        let station_id = Uuid::from_u128(7);
        let other_station = Uuid::from_u128(8);
        let mut watchdog = watchdog_with(
            Some(warsaw()),
            Some(50_000),
            Some("1465"),
            Some(145_000_000),
            Some(146_000_000),
        );
        watchdog.station_id = Some(station_id);

        let mut matching = uke_candidate_with_teryt("146501");
        matching.station_id = Some(station_id);
        assert!(matches(&watchdog, &matching));

        let mut wrong_teryt = matching.clone();
        wrong_teryt.teryt_code = Some("149901".to_string());
        assert!(!matches(&watchdog, &wrong_teryt));

        let mut wrong_frequency = matching.clone();
        wrong_frequency.frequencies = vec![430_000_000];
        assert!(!matches(&watchdog, &wrong_frequency));

        let mut wrong_station = matching.clone();
        wrong_station.station_id = Some(other_station);
        assert!(!matches(&watchdog, &wrong_station));

        let mut wrong_area = matching.clone();
        wrong_area.location = Some(krakow());
        assert!(!matches(&watchdog, &wrong_area));
    }

    #[test]
    fn event_kind_round_trips_and_classifies() {
        for kind in [
            EventKind::StationNew,
            EventKind::StationChanged,
            EventKind::StationExpired,
            EventKind::ChannelNew,
            EventKind::ChannelChanged,
            EventKind::ChannelExpired,
            EventKind::RepeaterNew,
            EventKind::RepeaterChanged,
            EventKind::RepeaterStatus,
            EventKind::BtsNew,
            EventKind::BtsChanged,
            EventKind::BtsMatchChanged,
            EventKind::BtsExpired,
            EventKind::Test,
        ] {
            assert_eq!(EventKind::from_str(kind.as_str()), Some(kind));
        }

        assert_eq!(
            EventKind::from_str("station_new"),
            Some(EventKind::StationNew)
        );
        assert_eq!(
            EventKind::from_str(" bts_match_changed "),
            Some(EventKind::BtsMatchChanged)
        );
        assert!(EventKind::from_str("SONDE_NEW").is_none());

        assert!(EventKind::ChannelNew.is_channel());
        assert!(!EventKind::StationNew.is_channel());
        assert!(EventKind::RepeaterStatus.is_repeater());
        assert!(!EventKind::Test.is_repeater());

        for kind in [
            EventKind::BtsNew,
            EventKind::BtsChanged,
            EventKind::BtsMatchChanged,
            EventKind::BtsExpired,
        ] {
            assert!(kind.is_bts(), "{kind} must be a BTS event");
        }
        assert!(!EventKind::StationNew.is_bts());
        assert!(!EventKind::Test.is_bts());
    }

    #[test]
    fn bts_labels_are_polish() {
        assert_eq!(match_state_label("MATCHED"), "Dopasowany");
        assert_eq!(match_state_label("UKE_ONLY"), "Tylko UKE");
        assert_eq!(match_state_label("OPENCELLID_ONLY"), "Tylko OpenCelliD");
        assert_eq!(match_state_label("AMBIGUOUS"), "Niejednoznaczny");
        assert_eq!(match_state_label("matched"), "Dopasowany");
        assert_eq!(match_state_label("UNKNOWN"), "Nieznany");

        assert_eq!(
            match_method_label("operator_tech_distance"),
            "odległość i technologia"
        );
        assert_eq!(match_method_label("uke_only"), "tylko pozwolenie UKE");
        assert_eq!(
            match_method_label("manual_override"),
            "nadpisanie administratora"
        );
        assert_eq!(
            match_method_label("multiple_candidates"),
            "wielu kandydatów"
        );
        assert_eq!(match_method_label("cell_cluster"), "klaster komórek");
        assert_eq!(match_method_label(""), "Nieznana");
        assert_eq!(match_method_label("unknown"), "Nieznana");

        assert_eq!(operator_label("plus"), "Plus");
        assert_eq!(operator_label("t-mobile"), "T-Mobile");
        assert_eq!(operator_label("orange"), "Orange");
        assert_eq!(operator_label("play"), "Play");
        assert_eq!(operator_label("T-Mobile"), "T-Mobile");
        assert_eq!(operator_label("unknown"), "Nieznany");
        assert_eq!(operator_label(""), "Nieznany");
    }

    #[test]
    fn bts_deep_link_encodes_the_site_key() {
        assert_eq!(
            bts_deep_link("https://rf.example", "uke:0123456789abcdef"),
            "https://rf.example/bts?site=uke%3A0123456789abcdef"
        );
        assert_eq!(
            bts_deep_link("https://rf.example/", "cell:42"),
            "https://rf.example/bts?site=cell%3A42"
        );
    }

    #[test]
    fn station_actions_map_to_events() {
        assert_eq!(station_event_kind("CREATED"), Some(EventKind::StationNew));
        assert_eq!(
            station_event_kind("MODIFIED"),
            Some(EventKind::StationChanged)
        );
        assert_eq!(
            station_event_kind("REACTIVATED"),
            Some(EventKind::StationChanged)
        );
        assert_eq!(
            station_event_kind("EXPIRED"),
            Some(EventKind::StationExpired)
        );
        assert_eq!(station_event_kind("INSERTED"), None);
    }

    #[test]
    fn repeater_change_kinds_map_to_events() {
        assert_eq!(repeater_event_kind("NEW"), Some(EventKind::RepeaterNew));
        assert_eq!(
            repeater_event_kind("CHANGED"),
            Some(EventKind::RepeaterChanged)
        );
        assert_eq!(
            repeater_event_kind("STATUS"),
            Some(EventKind::RepeaterStatus)
        );
        assert_eq!(
            repeater_event_kind("OFFLINE"),
            Some(EventKind::RepeaterStatus)
        );
        assert_eq!(repeater_event_kind("UNKNOWN"), None);
    }

    #[test]
    fn channel_rows_are_new_changed_expired_or_skipped() {
        let active = ChannelFields {
            freq_tx_hz: 145_500_000,
            freq_rx_hz: Some(145_100_000),
            status: "ACTIVE".to_string(),
            erp_dbw: Some(10.0),
            modulation: "FM".to_string(),
            channel_role: "TX".to_string(),
        };
        let changed = ChannelFields {
            freq_tx_hz: 145_600_000,
            ..active.clone()
        };
        let expired = ChannelFields {
            status: "EXPIRED".to_string(),
            ..active.clone()
        };

        assert_eq!(
            channel_event_kind(true, &active, None, false),
            Some(EventKind::ChannelNew)
        );
        assert_eq!(
            channel_event_kind(false, &active, Some(&active), false),
            None
        );
        assert_eq!(
            channel_event_kind(false, &changed, Some(&active), false),
            Some(EventKind::ChannelChanged)
        );
        assert_eq!(
            channel_event_kind(false, &expired, Some(&active), false),
            Some(EventKind::ChannelExpired)
        );
        assert_eq!(
            channel_event_kind(false, &expired, Some(&active), true),
            None
        );
        assert_eq!(
            channel_event_kind(true, &expired, None, false),
            Some(EventKind::ChannelExpired),
            "a channel that first appears expired must not be reported as new"
        );
        assert_eq!(
            channel_event_kind(true, &expired, None, true),
            None,
            "a first row is suppressed when its parent expired on the same snapshot"
        );
    }

    #[test]
    fn deep_links_and_frequency_formatting() {
        let station_id = Uuid::nil();
        assert_eq!(
            station_deep_link("https://rf.example/", station_id),
            "https://rf.example/map?station=00000000-0000-0000-0000-000000000000"
        );
        assert_eq!(
            repeater_deep_link("https://rf.example", station_id),
            "https://rf.example/map?live=repeater%3A00000000-0000-0000-0000-000000000000"
        );
        assert_eq!(format_frequency(145_500_000), "145.500 MHz");
        assert_eq!(status_label("ONLINE"), "Online");
        assert_eq!(status_label("OFFLINE"), "Offline");
        assert_eq!(status_label("UNKNOWN"), "Nieznany");
        assert_eq!(status_label("ACTIVE"), "Aktywny");
        assert_eq!(status_label("EXPIRED"), "Wygasły");
        assert_eq!(
            status_label("CONFIRMED_DEAD"),
            "Potwierdzony jako nieaktywny"
        );
        assert_eq!(modulation_label("FM"), "FM (częstotliwość)");
        assert_eq!(modulation_label("am"), "AM (amplituda)");
        assert_eq!(modulation_label("UNKNOWN"), "Nieznana");
    }

    #[test]
    fn watchdog_debug_redacts_target_endpoint() {
        let watchdog = watchdog_with(None, None, None, None, None);
        let debug = format!("{watchdog:?}");
        assert!(!debug.contains(&watchdog.target_endpoint));
        assert!(debug.contains("<redacted>"));
    }

    #[test]
    fn json_helpers_parse_snapshot_attributes() {
        let after = json!({
            "location": {"lat": 52.2297, "lon": 21.0122},
            "teryt_code": "146501",
            "station_name": "Test",
        });
        assert_eq!(
            json_location(after.get("location")),
            Some(GeoPoint {
                lat: 52.2297,
                lon: 21.0122
            })
        );
        assert_eq!(json_string(&after, "teryt_code").as_deref(), Some("146501"));
        assert_eq!(json_location(None), None);
        assert_eq!(json_string(&after, "missing"), None);
    }
}
