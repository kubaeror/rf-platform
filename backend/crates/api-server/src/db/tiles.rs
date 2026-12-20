//! Mapbox Vector Tile queries.
//!
//! Every layer is rendered from the live tables, or from the latest
//! state-history row at or before `as_of`. Geometries are stored as WGS84
//! geography, so they are transformed into the Web Mercator space used by
//! `ST_TileEnvelope` before being clipped into tile coordinates.
//!
//! Historical station and link tiles read state history alone (decision G1),
//! so rows deleted from live still render in the past. Current tiles read live
//! tables only. Live-feed and external open-data layers are current-only and
//! reject `as_of`.

use chrono::NaiveDate;
use sqlx::{AssertSqlSafe, PgPool};

use crate::error::ApiError;

use super::network_curation::{approximate_clause, resolved_target_sql, visible_clause};
use super::satellite_positions;

/// The `cell_sites` layer is intentionally hidden below this zoom so a
/// country-wide request never attempts to render every observed cell.
pub const CELL_SITES_MIN_ZOOM: u32 = 10;

/// Satellite positions are only meaningful at a regional zoom.
pub const SATELLITE_POSITIONS_MIN_ZOOM: u32 = 4;

/// BTS density clusters replace individual site markers at country/regional
/// zooms only; outside this inclusive range the layer returns an empty tile.
pub const BTS_CLUSTERS_MIN_ZOOM: u32 = 5;
pub const BTS_CLUSTERS_MAX_ZOOM: u32 = 9;

/// Wave 6 Europe network layers are current-only and zoom-gated.
pub const NETWORK_CITIES_MIN_ZOOM: u32 = 4;
pub const NETWORK_CITY_BOUNDARIES_MIN_ZOOM: u32 = 5;
pub const NETWORK_FACILITIES_MIN_ZOOM: u32 = 5;
pub const NETWORK_IXPS_MIN_ZOOM: u32 = 4;

/// Wave 7 network backbone routes and landing points are current-only and
/// zoom-gated.
pub const NETWORK_ROUTES_MIN_ZOOM: u32 = 2;
pub const NETWORK_LANDING_POINTS_MIN_ZOOM: u32 = 4;

/// Wave 7 network enrichment layers (performance, coverage, logical ASN
/// presence and outage events) are current-only and zoom-gated.
pub const NETWORK_PERFORMANCE_MIN_ZOOM: u32 = 4;
pub const NETWORK_COVERAGE_MIN_ZOOM: u32 = 5;
pub const NETWORK_ASN_PRESENCE_MIN_ZOOM: u32 = 4;
pub const NETWORK_OUTAGE_EVENTS_MIN_ZOOM: u32 = 3;

/// A supported vector-tile layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileLayer {
    Stations,
    Links,
    NetworkSites,
    LiveRepeaters,
    LiveSondes,
    LiveAprs,
    MeshNodes,
    LorawanGateways,
    WebSdrs,
    ExternalSites,
    BroadbandSites,
    Airports,
    Navaids,
    Airspaces,
    AirQuality,
    BroadcastSites,
    BroadcastDvbSites,
    AmateurNodes,
    MaritimeZones,
    MaritimePorts,
    MaritimeFeatures,
    Bathymetry,
    SeabedHabitats,
    HumanActivities,
    AtlasProbes,
    CellSites,
    BtsSites,
    BtsClusters,
    SatellitePositions,
    NetworkCities,
    NetworkCityBoundaries,
    NetworkFacilities,
    NetworkIxps,
    NetworkRoutes,
    NetworkLandingPoints,
    NetworkPerformance,
    NetworkCoverage,
    NetworkAsnPresence,
    NetworkOutageEvents,
}

impl TileLayer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stations => "stations",
            Self::Links => "links",
            Self::NetworkSites => "network_sites",
            Self::LiveRepeaters => "live_repeaters",
            Self::LiveSondes => "live_sondes",
            Self::LiveAprs => "live_aprs",
            Self::MeshNodes => "mesh_nodes",
            Self::LorawanGateways => "lorawan_gateways",
            Self::WebSdrs => "web_sdrs",
            Self::ExternalSites => "external_sites",
            Self::BroadbandSites => "broadband_sites",
            Self::Airports => "airports",
            Self::Navaids => "navaids",
            Self::Airspaces => "airspaces",
            Self::AirQuality => "air_quality",
            Self::BroadcastSites => "broadcast_sites",
            Self::BroadcastDvbSites => "broadcast_dvb_sites",
            Self::AmateurNodes => "amateur_nodes",
            Self::MaritimeZones => "maritime_zones",
            Self::MaritimePorts => "maritime_ports",
            Self::MaritimeFeatures => "maritime_features",
            Self::Bathymetry => "bathymetry",
            Self::SeabedHabitats => "seabed_habitats",
            Self::HumanActivities => "human_activities",
            Self::AtlasProbes => "atlas_probes",
            Self::CellSites => "cell_sites",
            Self::BtsSites => "bts_sites",
            Self::BtsClusters => "bts_clusters",
            Self::SatellitePositions => "satellite_positions",
            Self::NetworkCities => "network_cities",
            Self::NetworkCityBoundaries => "network_city_boundaries",
            Self::NetworkFacilities => "network_facilities",
            Self::NetworkIxps => "network_ixps",
            Self::NetworkRoutes => "network_routes",
            Self::NetworkLandingPoints => "network_landing_points",
            Self::NetworkPerformance => "network_performance",
            Self::NetworkCoverage => "network_coverage",
            Self::NetworkAsnPresence => "network_asn_presence",
            Self::NetworkOutageEvents => "network_outage_events",
        }
    }

    /// Live-feed layers are current-state only and reject `as_of`.
    pub fn is_live(self) -> bool {
        matches!(
            self,
            Self::LiveRepeaters
                | Self::LiveSondes
                | Self::LiveAprs
                | Self::MeshNodes
                | Self::WebSdrs
        )
    }

    /// Current-only layers accept no `as_of`, unlike the historical
    /// station/link/site layers. This also covers the live-feed layers.
    pub fn is_current_only(self) -> bool {
        self.is_live()
            || matches!(
                self,
                Self::ExternalSites
                    | Self::BroadbandSites
                    | Self::Airports
                    | Self::Navaids
                    | Self::Airspaces
                    | Self::AirQuality
                    | Self::LorawanGateways
                    | Self::BroadcastSites
                    | Self::BroadcastDvbSites
                    | Self::AmateurNodes
                    | Self::MaritimeZones
                    | Self::MaritimePorts
                    | Self::MaritimeFeatures
                    | Self::Bathymetry
                    | Self::SeabedHabitats
                    | Self::HumanActivities
                    | Self::AtlasProbes
                    | Self::CellSites
                    | Self::BtsSites
                    | Self::BtsClusters
                    | Self::SatellitePositions
                    | Self::NetworkCities
                    | Self::NetworkCityBoundaries
                    | Self::NetworkFacilities
                    | Self::NetworkIxps
                    | Self::NetworkRoutes
                    | Self::NetworkLandingPoints
                    | Self::NetworkPerformance
                    | Self::NetworkCoverage
                    | Self::NetworkAsnPresence
                    | Self::NetworkOutageEvents
            )
    }

    #[allow(clippy::should_implement_trait)]
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "stations" => Some(Self::Stations),
            "links" => Some(Self::Links),
            "network_sites" => Some(Self::NetworkSites),
            "live_repeaters" => Some(Self::LiveRepeaters),
            "live_sondes" => Some(Self::LiveSondes),
            "live_aprs" => Some(Self::LiveAprs),
            "mesh_nodes" => Some(Self::MeshNodes),
            "lorawan_gateways" => Some(Self::LorawanGateways),
            "web_sdrs" => Some(Self::WebSdrs),
            "external_sites" => Some(Self::ExternalSites),
            "broadband_sites" => Some(Self::BroadbandSites),
            "airports" => Some(Self::Airports),
            "navaids" => Some(Self::Navaids),
            "airspaces" => Some(Self::Airspaces),
            "air_quality" => Some(Self::AirQuality),
            "broadcast_sites" => Some(Self::BroadcastSites),
            "broadcast_dvb_sites" => Some(Self::BroadcastDvbSites),
            "amateur_nodes" => Some(Self::AmateurNodes),
            "maritime_zones" => Some(Self::MaritimeZones),
            "maritime_ports" => Some(Self::MaritimePorts),
            "maritime_features" => Some(Self::MaritimeFeatures),
            "bathymetry" => Some(Self::Bathymetry),
            "seabed_habitats" => Some(Self::SeabedHabitats),
            "human_activities" => Some(Self::HumanActivities),
            "atlas_probes" => Some(Self::AtlasProbes),
            "cell_sites" => Some(Self::CellSites),
            "bts_sites" => Some(Self::BtsSites),
            "bts_clusters" => Some(Self::BtsClusters),
            "satellite_positions" => Some(Self::SatellitePositions),
            "network_cities" => Some(Self::NetworkCities),
            "network_city_boundaries" => Some(Self::NetworkCityBoundaries),
            "network_facilities" => Some(Self::NetworkFacilities),
            "network_ixps" => Some(Self::NetworkIxps),
            "network_routes" => Some(Self::NetworkRoutes),
            "network_landing_points" => Some(Self::NetworkLandingPoints),
            "network_performance" => Some(Self::NetworkPerformance),
            "network_coverage" => Some(Self::NetworkCoverage),
            "network_asn_presence" => Some(Self::NetworkAsnPresence),
            "network_outage_events" => Some(Self::NetworkOutageEvents),
            _ => None,
        }
    }
}

impl std::fmt::Display for TileLayer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A validated XYZ tile address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileCoords {
    z: u32,
    x: u32,
    y: u32,
}

impl TileCoords {
    /// Validate a tile address: `z` is at most 22 and `x`/`y` fit the zoom.
    pub fn new(z: u32, x: u32, y: u32) -> Result<Self, ApiError> {
        if z > 22 {
            return Err(ApiError::bad_request("z must be between 0 and 22"));
        }

        let limit = 1_u32 << z;
        if x >= limit {
            return Err(ApiError::bad_request("x must be less than 2^z"));
        }
        if y >= limit {
            return Err(ApiError::bad_request("y must be less than 2^z"));
        }

        Ok(Self { z, x, y })
    }

    pub const fn z(self) -> u32 {
        self.z
    }

    pub const fn x(self) -> u32 {
        self.x
    }

    pub const fn y(self) -> u32 {
        self.y
    }
}

/// Render one tile for `layer`, optionally as of an earlier snapshot date.
///
/// `category` selects the external-site category and `source` optionally
/// restricts it further; both are only used by [`TileLayer::ExternalSites`].
/// The route validates the category allowlist before calling here. At least one
/// of category/source is required: the OSM layer uses `source=OSM` alone so its
/// single circle layer can colour every category, while the UKE hotspot layer
/// keeps `category=HOTSPOT`. An absent source keeps the category tile
/// unfiltered.
pub async fn tile(
    pool: &PgPool,
    layer: TileLayer,
    coords: TileCoords,
    as_of: Option<NaiveDate>,
    category: Option<&str>,
    source: Option<&str>,
) -> Result<Vec<u8>, ApiError> {
    if layer == TileLayer::SatellitePositions {
        return satellite_positions::mvt_tile(pool, coords).await;
    }

    let network_sql = if as_of.is_none() {
        match layer {
            TileLayer::NetworkCities => Some(current_network_cities_sql()),
            TileLayer::NetworkFacilities => Some(current_network_facilities_sql()),
            TileLayer::NetworkIxps => Some(current_network_ixps_sql()),
            TileLayer::NetworkRoutes => Some(current_network_routes_sql()),
            TileLayer::NetworkLandingPoints => Some(current_network_landing_points_sql()),
            TileLayer::NetworkPerformance => Some(current_network_performance_sql()),
            TileLayer::NetworkAsnPresence => Some(current_network_asn_presence_sql()),
            _ => None,
        }
    } else {
        None
    };
    let static_sql = match (layer, as_of.is_some()) {
        (TileLayer::Stations, false) => CURRENT_STATIONS_SQL,
        (TileLayer::Stations, true) => HISTORICAL_STATIONS_SQL,
        (TileLayer::Links, false) => CURRENT_LINKS_SQL,
        (TileLayer::Links, true) => HISTORICAL_LINKS_SQL,
        (TileLayer::NetworkSites, false) => CURRENT_NETWORK_SITES_SQL,
        (TileLayer::NetworkSites, true) => HISTORICAL_NETWORK_SITES_SQL,
        (TileLayer::LiveRepeaters, false) => CURRENT_LIVE_REPEATERS_SQL,
        (TileLayer::LiveSondes, false) => CURRENT_LIVE_SONDES_SQL,
        (TileLayer::LiveAprs, false) => CURRENT_LIVE_APRS_SQL,
        (TileLayer::MeshNodes, false) => CURRENT_MESH_NODES_SQL,
        (TileLayer::LorawanGateways, false) => CURRENT_LORAWAN_GATEWAYS_SQL,
        (TileLayer::WebSdrs, false) => CURRENT_WEB_SDRS_SQL,
        (TileLayer::ExternalSites, false) => CURRENT_EXTERNAL_SITES_SQL,
        (TileLayer::BroadbandSites, false) => CURRENT_BROADBAND_SITES_SQL,
        (TileLayer::Airports, false) => CURRENT_AIRPORTS_SQL,
        (TileLayer::Navaids, false) => CURRENT_NAVAIDS_SQL,
        (TileLayer::Airspaces, false) => CURRENT_AIRSPACES_SQL,
        (TileLayer::AirQuality, false) => CURRENT_AIR_QUALITY_SQL,
        (TileLayer::BroadcastSites, false) => CURRENT_BROADCAST_SITES_SQL,
        (TileLayer::BroadcastDvbSites, false) => CURRENT_BROADCAST_DVB_SITES_SQL,
        (TileLayer::AmateurNodes, false) => CURRENT_AMATEUR_NODES_SQL,
        (TileLayer::MaritimeZones, false) => CURRENT_MARITIME_ZONES_SQL,
        (TileLayer::MaritimePorts, false) => CURRENT_MARITIME_PORTS_SQL,
        (TileLayer::MaritimeFeatures, false) => CURRENT_MARITIME_FEATURES_SQL,
        (TileLayer::Bathymetry, false) => CURRENT_BATHYMETRY_SQL,
        (TileLayer::SeabedHabitats, false) => CURRENT_SEABED_HABITATS_SQL,
        (TileLayer::HumanActivities, false) => CURRENT_HUMAN_ACTIVITIES_SQL,
        (TileLayer::AtlasProbes, false) => CURRENT_ATLAS_PROBES_SQL,
        (TileLayer::CellSites, false) => CURRENT_CELL_SITES_SQL,
        (TileLayer::BtsSites, false) => CURRENT_BTS_SITES_SQL,
        (TileLayer::BtsClusters, false) => CURRENT_BTS_CLUSTERS_SQL,
        (TileLayer::NetworkCities, false) => CURRENT_NETWORK_CITIES_SQL,
        (TileLayer::NetworkCityBoundaries, false) => CURRENT_NETWORK_CITY_BOUNDARIES_SQL,
        (TileLayer::NetworkFacilities, false) => CURRENT_NETWORK_FACILITIES_SQL,
        (TileLayer::NetworkIxps, false) => CURRENT_NETWORK_IXPS_SQL,
        (TileLayer::NetworkRoutes, false) => CURRENT_NETWORK_ROUTES_SQL,
        (TileLayer::NetworkLandingPoints, false) => CURRENT_NETWORK_LANDING_POINTS_SQL,
        (TileLayer::NetworkPerformance, false) => CURRENT_NETWORK_PERFORMANCE_SQL,
        (TileLayer::NetworkCoverage, false) => CURRENT_NETWORK_COVERAGE_SQL,
        (TileLayer::NetworkAsnPresence, false) => CURRENT_NETWORK_ASN_PRESENCE_SQL,
        (TileLayer::NetworkOutageEvents, false) => CURRENT_NETWORK_OUTAGE_EVENTS_SQL,
        (TileLayer::SatellitePositions, false) => {
            unreachable!("satellite_positions is handled before the SQL match")
        }
        (
            TileLayer::LiveRepeaters
            | TileLayer::LiveSondes
            | TileLayer::LiveAprs
            | TileLayer::MeshNodes
            | TileLayer::WebSdrs,
            true,
        ) => {
            return Err(ApiError::bad_request(
                "as_of is not supported for live data",
            ));
        }
        (
            TileLayer::ExternalSites
            | TileLayer::BroadbandSites
            | TileLayer::Airports
            | TileLayer::Navaids
            | TileLayer::Airspaces
            | TileLayer::AirQuality
            | TileLayer::LorawanGateways
            | TileLayer::BroadcastSites
            | TileLayer::BroadcastDvbSites
            | TileLayer::AmateurNodes
            | TileLayer::MaritimeZones
            | TileLayer::MaritimePorts
            | TileLayer::MaritimeFeatures
            | TileLayer::Bathymetry
            | TileLayer::SeabedHabitats
            | TileLayer::HumanActivities
            | TileLayer::AtlasProbes
            | TileLayer::CellSites
            | TileLayer::BtsSites
            | TileLayer::BtsClusters
            | TileLayer::SatellitePositions
            | TileLayer::NetworkCities
            | TileLayer::NetworkCityBoundaries
            | TileLayer::NetworkFacilities
            | TileLayer::NetworkIxps
            | TileLayer::NetworkRoutes
            | TileLayer::NetworkLandingPoints
            | TileLayer::NetworkPerformance
            | TileLayer::NetworkCoverage
            | TileLayer::NetworkAsnPresence
            | TileLayer::NetworkOutageEvents,
            true,
        ) => {
            return Err(ApiError::bad_request(
                "as_of is not supported for current data",
            ));
        }
    };
    let sql: &str = network_sql.as_deref().unwrap_or(static_sql);

    if layer == TileLayer::CellSites && coords.z < CELL_SITES_MIN_ZOOM {
        return Ok(Vec::new());
    }

    if layer == TileLayer::BtsClusters
        && !(BTS_CLUSTERS_MIN_ZOOM..=BTS_CLUSTERS_MAX_ZOOM).contains(&coords.z)
    {
        return Ok(Vec::new());
    }

    let network_below_min_zoom = match layer {
        TileLayer::NetworkCities => coords.z < NETWORK_CITIES_MIN_ZOOM,
        TileLayer::NetworkCityBoundaries => coords.z < NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
        TileLayer::NetworkFacilities => coords.z < NETWORK_FACILITIES_MIN_ZOOM,
        TileLayer::NetworkIxps => coords.z < NETWORK_IXPS_MIN_ZOOM,
        TileLayer::NetworkRoutes => coords.z < NETWORK_ROUTES_MIN_ZOOM,
        TileLayer::NetworkLandingPoints => coords.z < NETWORK_LANDING_POINTS_MIN_ZOOM,
        TileLayer::NetworkPerformance => coords.z < NETWORK_PERFORMANCE_MIN_ZOOM,
        TileLayer::NetworkCoverage => coords.z < NETWORK_COVERAGE_MIN_ZOOM,
        TileLayer::NetworkAsnPresence => coords.z < NETWORK_ASN_PRESENCE_MIN_ZOOM,
        TileLayer::NetworkOutageEvents => coords.z < NETWORK_OUTAGE_EVENTS_MIN_ZOOM,
        _ => false,
    };
    if network_below_min_zoom {
        return Ok(Vec::new());
    }

    let mut query = sqlx::query_scalar::<_, Option<Vec<u8>>>(AssertSqlSafe(sql.to_string()))
        .bind(coords.z as i32)
        .bind(coords.x as i32)
        .bind(coords.y as i32);

    if layer == TileLayer::ExternalSites {
        if category.is_none() && source.is_none() {
            return Err(ApiError::bad_request(
                "category or source is required for external_sites tiles",
            ));
        }
        query = query.bind(category).bind(source);
    }

    if let Some(as_of) = as_of {
        query = query.bind(as_of);
    }

    let tile = query
        .fetch_one(pool)
        .await
        .map_err(|error| query_error(layer, error))?;

    Ok(tile.unwrap_or_default())
}

macro_rules! tile_sql {
    ($features:literal) => {
        concat!(
            "WITH envelope AS (SELECT ST_TileEnvelope($1, $2, $3) AS geom), \
             bounds AS ( \
                 SELECT geom, \
                        $1::int AS z, \
                        ST_Transform(geom, 4326) AS geom4326, \
                        ST_Transform(ST_Centroid(geom), 4326)::geography AS center, \
                        1.1 * 0.5 * sqrt( \
                            power(ST_XMax(geom) - ST_XMin(geom), 2) \
                            + power(ST_YMax(geom) - ST_YMin(geom), 2) \
                        ) AS radius \
                 FROM envelope \
             ), ",
            $features,
        )
    };
    ($features:expr) => {
        format!(
            "WITH envelope AS (SELECT ST_TileEnvelope($1, $2, $3) AS geom), \
             bounds AS ( \
                 SELECT geom, \
                        $1::int AS z, \
                        ST_Transform(geom, 4326) AS geom4326, \
                        ST_Transform(ST_Centroid(geom), 4326)::geography AS center, \
                        1.1 * 0.5 * sqrt( \
                            power(ST_XMax(geom) - ST_XMin(geom), 2) \
                            + power(ST_YMax(geom) - ST_YMin(geom), 2) \
                        ) AS radius \
                 FROM envelope \
             ), {}",
            $features
        )
    };
}

// The spatial prefilter runs `ST_DWithin` against a circle that circumscribes
// the tile. The indexed side is the plain geography column, so the GiST index
// on `location` is usable; the exact planar `ST_Intersects` on the 4326
// envelope then removes false positives. Only matching rows are reprojected
// for ST_AsMVTGeom.
const CURRENT_STATIONS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT s.id, s.station_name, s.callsign, s.station_kind, \
               s.status::text AS status, s.source_type, s.location_name, \
               ST_AsMVTGeom( \
                   ST_Transform(s.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM stations s, bounds \
        WHERE s.location IS NOT NULL \
          AND ST_DWithin(s.location, bounds.center, bounds.radius) \
          AND ST_Intersects(s.location::geometry, bounds.geom4326) \
        ORDER BY s.id \
    ) \
    SELECT ST_AsMVT(features.*, 'stations', 4096, 'geom') FROM features"
);

// Historical layers first collect station ids that had a state row inside the
// tile at or before `as_of` (indexable on the history location GiST), then pick
// the latest state row per candidate and apply the exact predicate to it. The
// candidate set is a superset of the stations whose latest state is in the
// tile, so "latest state at or before as_of" semantics are preserved.
//
// Historical tiles read state history alone (decision G1), so a station deleted
// from live still renders in the past.
const HISTORICAL_STATIONS_SQL: &str = tile_sql!(
    "candidates AS ( \
        SELECT DISTINCT h.station_id \
        FROM station_state_history h, bounds \
        WHERE h.snapshot_date <= $4 \
          AND h.location IS NOT NULL \
          AND ST_DWithin(h.location, bounds.center, bounds.radius) \
          AND ST_Intersects(h.location::geometry, bounds.geom4326) \
    ), \
    latest AS ( \
        SELECT c.station_id AS id, \
               h.station_name, h.callsign, h.station_kind, h.status, \
               h.source_type, h.location, h.location_name \
        FROM candidates c \
        CROSS JOIN LATERAL ( \
            SELECT * FROM station_state_history h \
            WHERE h.station_id = c.station_id AND h.snapshot_date <= $4 \
            ORDER BY h.snapshot_date DESC, h.id DESC \
            LIMIT 1 \
        ) h \
    ), \
    features AS ( \
        SELECT l.id, l.station_name, l.callsign, l.station_kind, \
               l.status::text AS status, l.source_type, l.location_name, \
               ST_AsMVTGeom( \
                   ST_Transform(l.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM latest l, bounds \
        WHERE l.location IS NOT NULL \
          AND ST_DWithin(l.location, bounds.center, bounds.radius) \
          AND ST_Intersects(l.location::geometry, bounds.geom4326) \
        ORDER BY l.id \
    ) \
    SELECT ST_AsMVT(features.*, 'stations', 4096, 'geom') FROM features"
);

// Links are derived segments, so there is no index on the line itself. Both the
// predicate and the rendered geometry use the 3857 segment and the 3857 tile
// envelope, matching the Mercator tile space used for station and site
// markers. Testing the line in one space and clipping it in another would drop
// links that cross the tile in the render space.
const CURRENT_LINKS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT s.id, s.station_name, s.callsign, s.station_kind, \
               s.status::text AS status, s.source_type, \
               ST_AsMVTGeom( \
                   ST_Transform( \
                       ST_MakeLine(s.location::geometry, s.point_b_location::geometry), 3857 \
                   ), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM stations s, bounds \
        WHERE s.location IS NOT NULL \
          AND s.point_b_location IS NOT NULL \
          AND ST_Intersects( \
              ST_Transform( \
                  ST_MakeLine(s.location::geometry, s.point_b_location::geometry), 3857 \
              ), bounds.geom \
          ) \
        ORDER BY s.id \
    ) \
    SELECT ST_AsMVT(features.*, 'links', 4096, 'geom') FROM features"
);

// Historical links prefilter with a tile-local Mercator segment intersection
// that matches the expression GiST index from migration 0013, then select the
// latest state per candidate before applying the exact Web Mercator predicate.
const HISTORICAL_LINKS_SQL: &str = tile_sql!(
    "candidates AS ( \
        SELECT DISTINCT h.station_id \
        FROM station_state_history h, bounds \
        WHERE h.snapshot_date <= $4 \
          AND h.location IS NOT NULL \
          AND h.point_b_location IS NOT NULL \
          AND ST_Intersects( \
              ST_Transform( \
                  ST_MakeLine(h.location::geometry, h.point_b_location::geometry), \
                  3857 \
              ), \
              bounds.geom \
          ) \
    ), \
    latest AS ( \
        SELECT DISTINCT ON (h.station_id) \
               h.station_id AS id, h.station_name, h.callsign, h.station_kind, \
               h.status, h.source_type, h.location, h.point_b_location \
        FROM station_state_history h \
        JOIN candidates c ON c.station_id = h.station_id \
        WHERE h.snapshot_date <= $4 \
        ORDER BY h.station_id, h.snapshot_date DESC, h.id DESC \
    ), \
    features AS ( \
        SELECT l.id, l.station_name, l.callsign, l.station_kind, \
               l.status::text AS status, l.source_type, \
               ST_AsMVTGeom( \
                   ST_Transform(ST_MakeLine(l.location::geometry, l.point_b_location::geometry), 3857), \
                   bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM latest l, bounds \
        WHERE l.location IS NOT NULL \
          AND l.point_b_location IS NOT NULL \
          AND ST_Intersects( \
              ST_Transform(ST_MakeLine(l.location::geometry, l.point_b_location::geometry), 3857), \
              bounds.geom \
          ) \
        ORDER BY l.id \
    ) \
    SELECT ST_AsMVT(features.*, 'links', 4096, 'geom') FROM features"
);

const CURRENT_NETWORK_SITES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT s.id, s.network_type, s.site_ref, s.site_category, \
               s.status::text AS status, s.location_name, \
               ST_AsMVTGeom( \
                   ST_Transform(s.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM network_sites s, bounds \
        WHERE s.location IS NOT NULL \
          AND ST_DWithin(s.location, bounds.center, bounds.radius) \
          AND ST_Intersects(s.location::geometry, bounds.geom4326) \
        ORDER BY s.id \
    ) \
    SELECT ST_AsMVT(features.*, 'network_sites', 4096, 'geom') FROM features"
);

const HISTORICAL_NETWORK_SITES_SQL: &str = tile_sql!(
    "candidates AS ( \
        SELECT DISTINCT h.site_id \
        FROM network_site_state_history h, bounds \
        WHERE h.snapshot_date <= $4 \
          AND h.location IS NOT NULL \
          AND ST_DWithin(h.location, bounds.center, bounds.radius) \
          AND ST_Intersects(h.location::geometry, bounds.geom4326) \
    ), \
    latest AS ( \
        SELECT s.id, h.network_type, h.site_ref, s.site_category, h.status, h.location, \
               h.location_name \
        FROM candidates c \
        JOIN network_sites s ON s.id = c.site_id \
        CROSS JOIN LATERAL ( \
            SELECT * FROM network_site_state_history h \
            WHERE h.site_id = c.site_id AND h.snapshot_date <= $4 \
            ORDER BY h.snapshot_date DESC, h.id DESC \
            LIMIT 1 \
        ) h \
    ), \
    features AS ( \
        SELECT l.id, l.network_type, l.site_ref, l.site_category, \
               l.status::text AS status, l.location_name, \
               ST_AsMVTGeom( \
                   ST_Transform(l.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM latest l, bounds \
        WHERE l.location IS NOT NULL \
          AND ST_DWithin(l.location, bounds.center, bounds.radius) \
          AND ST_Intersects(l.location::geometry, bounds.geom4326) \
        ORDER BY l.id \
    ) \
    SELECT ST_AsMVT(features.*, 'network_sites', 4096, 'geom') FROM features"
);

// Live-feed layers render the current row from each source table. They never
// time travel, so there is no history join and no `as_of` path. The same
// circumscribed-circle prefilter as the other point layers keeps the GiST
// index on the live geography column usable.
const CURRENT_LIVE_REPEATERS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT r.id, r.source_type, r.status, r.callsign, r.name, \
               r.repeater_kind, r.freq_tx_hz, \
               ST_AsMVTGeom( \
                   ST_Transform(r.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM live_repeaters r, bounds \
        WHERE r.location IS NOT NULL \
          AND ST_DWithin(r.location, bounds.center, bounds.radius) \
          AND ST_Intersects(r.location::geometry, bounds.geom4326) \
        ORDER BY r.id \
    ) \
    SELECT ST_AsMVT(features.*, 'live_repeaters', 4096, 'geom') FROM features"
);

const CURRENT_LIVE_SONDES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT s.serial, s.status, s.sonde_type, s.frequency_hz, s.latest_alt_m, \
               ST_AsMVTGeom( \
                   ST_Transform(s.latest_position::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM live_sondes s, bounds \
        WHERE s.latest_position IS NOT NULL \
          AND ST_DWithin(s.latest_position, bounds.center, bounds.radius) \
          AND ST_Intersects(s.latest_position::geometry, bounds.geom4326) \
        ORDER BY s.serial \
    ) \
    SELECT ST_AsMVT(features.*, 'live_sondes', 4096, 'geom') FROM features"
);

// APRS is current-state only. The API and MVT both apply the recent window so
// a delayed prune never leaves stale dots on the map. Weather/telemetry JSON is
// not put in the tile; the popup fetches the detail endpoint.
const CURRENT_LIVE_APRS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT a.callsign, a.packet_type, \
               a.altitude_m::float8 AS altitude_m, \
               a.speed_kmh::float8 AS speed_kmh, \
               a.course_deg::float8 AS course_deg, \
               a.symbol_table, a.symbol_code, a.confidence, \
               extract(epoch FROM a.last_seen_at)::bigint AS last_seen, \
               (a.weather IS NOT NULL) AS has_weather, \
               (a.weather->>'temp_c')::float8 AS temp_c, \
               ST_AsMVTGeom( \
                   ST_Transform(a.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM live_aprs a, bounds \
        WHERE a.location IS NOT NULL \
          AND a.last_seen_at >= now() - interval '24 hours' \
          AND ST_DWithin(a.location, bounds.center, bounds.radius) \
          AND ST_Intersects(a.location::geometry, bounds.geom4326) \
        ORDER BY a.callsign \
    ) \
    SELECT ST_AsMVT(features.*, 'live_aprs', 4096, 'geom') FROM features"
);

// Mesh nodes are current-state only and opt-outs are authoritative in the tile
// SQL. The source-specific 8 h/30 d windows keep a delayed prune off the map.
// `raw` and uploader keys are never put in a tile.
const CURRENT_MESH_NODES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT n.id, n.source, n.node_id, n.role, n.long_name, n.short_name, \
               n.battery_level AS battery_pct, n.confidence, \
               extract(epoch FROM n.last_seen_at)::bigint AS last_seen, \
               ST_AsMVTGeom( \
                   ST_Transform(n.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM live_mesh_nodes n, bounds \
        WHERE n.location IS NOT NULL \
          AND ( \
              (n.source = 'MESHTASTIC' AND n.last_seen_at > now() - interval '8 hours') \
              OR \
              (n.source = 'MESHCORE' AND n.last_seen_at > now() - interval '30 days') \
          ) \
          AND ( \
              n.source <> 'MESHCORE' \
              OR EXISTS ( \
                  SELECT 1 FROM source_catalog sc \
                  WHERE sc.key = 'MESHCORE' \
                    AND sc.enabled \
                    AND sc.license_status = 'approved' \
              ) \
          ) \
          AND NOT EXISTS ( \
              SELECT 1 FROM mesh_node_optouts o \
              WHERE o.revoked_at IS NULL \
                AND o.source = n.source AND o.node_id = n.node_id \
          ) \
          AND ST_DWithin(n.location, bounds.center, bounds.radius) \
          AND ST_Intersects(n.location::geometry, bounds.geom4326) \
        ORDER BY n.id \
    ) \
    SELECT ST_AsMVT(features.*, 'mesh_nodes', 4096, 'geom') FROM features"
);

// LoRaWAN gateways are current-state only and use the same pending gate as the
// JSON API: no row renders unless LORAWAN is enabled and licence-approved.
// Hidden and retired rows disappear on the first and second missed sync. One
// feature represents a physical gateway: registrations sharing an EUI are
// grouped, with the most recently updated registration as the representative.
// `raw`, contacts, and owner identity are never put in a tile.
const CURRENT_LORAWAN_GATEWAYS_SQL: &str = tile_sql!(
    "filtered AS ( \
        SELECT g.id, g.external_id, g.net_id, g.tenant_id, g.gateway_id, \
               g.eui, g.cluster_id, g.latitude, g.longitude, g.geom, \
               g.altitude_m, g.altitude_known, g.accuracy_m, g.online, \
               g.antenna_placement, g.antenna_count, g.fine_timestamps, \
               g.frequency_plan, g.frequency_plan_source, g.source_updated_at, \
               g.first_seen_at, g.last_synced_at, g.attribution, \
               COALESCE(g.eui::text, g.external_id) AS group_key \
        FROM lorawan_gateways g, bounds \
        WHERE g.hidden_at IS NULL \
          AND g.retired_at IS NULL \
          AND EXISTS ( \
              SELECT 1 FROM source_catalog sc \
              WHERE sc.key = 'LORAWAN' \
                AND sc.enabled \
                AND sc.license_status = 'approved' \
          ) \
          AND ST_DWithin(g.geom, bounds.center, bounds.radius) \
          AND ST_Intersects(g.geom::geometry, bounds.geom4326) \
    ), \
    counted AS ( \
        SELECT f.*, count(*) OVER (PARTITION BY f.group_key) AS registration_count \
        FROM filtered f \
    ), \
    representatives AS ( \
        SELECT DISTINCT ON (group_key) * \
        FROM counted \
        ORDER BY group_key, source_updated_at DESC, external_id ASC \
    ), \
    features AS ( \
        SELECT r.external_id, r.gateway_id, r.net_id::text AS net_id, r.tenant_id, \
               r.eui::text AS eui, r.online, r.antenna_placement, r.antenna_count, \
               r.altitude_m, r.frequency_plan, r.frequency_plan_source, \
               r.registration_count, \
               extract(epoch FROM r.source_updated_at)::bigint AS source_updated_at, \
               ST_AsMVTGeom( \
                   ST_Transform(r.geom::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM representatives r, bounds \
        ORDER BY r.group_key \
    ) \
    SELECT ST_AsMVT(features.*, 'lorawan_gateways', 4096, 'geom') FROM features"
);

// Inactive receivers are hidden from the map, matching the public live list.
const CURRENT_WEB_SDRS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT w.id, w.sdr_type, w.status, w.name, w.bands, w.users, w.users_max, \
               w.ext_api, \
               ST_AsMVTGeom( \
                   ST_Transform(w.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM web_sdr_receivers w, bounds \
        WHERE w.is_active \
          AND w.location IS NOT NULL \
          AND ST_DWithin(w.location, bounds.center, bounds.radius) \
          AND ST_Intersects(w.location::geometry, bounds.geom4326) \
        ORDER BY w.id \
    ) \
    SELECT ST_AsMVT(features.*, 'web_sdrs', 4096, 'geom') FROM features"
);

// External open-data layers are current-state only: there is no state
// history for them, so `as_of` is rejected before reaching these queries.
// The category arrives as `$4` and the optional source as `$5`, after the
// three tile coordinates. At least one is non-null (the route rejects an
// unfiltered request). The source predicate keeps the OSM layer isolated from
// same-category rows in other external datasets.
const CURRENT_EXTERNAL_SITES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT s.id, s.name, s.operator, s.category, s.source, s.license, s.attribution, \
               s.tags->>'city_name' AS city, \
               s.tags->>'commune_name' AS commune, \
               s.tags->>'street' AS street, \
               ST_AsMVTGeom( \
                   ST_Transform(s.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_sites s, bounds \
        WHERE s.location IS NOT NULL \
          AND ($4::text IS NULL OR s.category = $4) \
          AND ($5::text IS NULL OR s.source = $5) \
          AND ST_DWithin(s.location, bounds.center, bounds.radius) \
          AND ST_Intersects(s.location::geometry, bounds.geom4326) \
        ORDER BY s.id \
    ) \
    SELECT ST_AsMVT(features.*, 'external_sites', 4096, 'geom') FROM features"
);

const CURRENT_BROADBAND_SITES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT s.id, s.name, s.operator_name, s.snapshot_date, s.source, \
               s.license, s.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(s.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM broadband_sites s, bounds \
        WHERE s.location IS NOT NULL \
          AND ST_DWithin(s.location, bounds.center, bounds.radius) \
          AND ST_Intersects(s.location::geometry, bounds.geom4326) \
        ORDER BY s.id \
    ) \
    SELECT ST_AsMVT(features.*, 'broadband_sites', 4096, 'geom') FROM features"
);

// Aviation layers are current-only and exclude sources that are disabled or
// not licence-approved. Airports dedupe by ICAO (or source key when blank) and
// prefer OurAirports over any future enrichment source.
const CURRENT_AIRPORTS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT a.id, a.ident, a.icao, a.iata, a.name, a.airport_type, \
               a.municipality, a.elevation_m, \
               a.scheduled_service, a.source, a.license, a.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(a.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM ( \
            SELECT DISTINCT ON (COALESCE(x.icao, x.source || ':' || x.external_id)) x.* \
            FROM external_airports x \
            JOIN source_catalog sc ON sc.key = x.source \
             AND sc.enabled AND sc.license_status = 'approved' \
            WHERE x.missing_since IS NULL AND x.location IS NOT NULL \
            ORDER BY COALESCE(x.icao, x.source || ':' || x.external_id), \
                     CASE x.source WHEN 'OURAIRPORTS' THEN 0 ELSE 1 END, \
                     x.updated_at DESC \
        ) a, bounds \
        WHERE ST_DWithin(a.location, bounds.center, bounds.radius) \
          AND ST_Intersects(a.location::geometry, bounds.geom4326) \
        ORDER BY a.id \
    ) \
    SELECT ST_AsMVT(features.*, 'airports', 4096, 'geom') FROM features"
);

// Navaids dedupe on ident + frequency + a roughly 1 km coordinate cell. Ident
// alone is unsafe: Polish NDB/DME identifiers are reused across types. OpenAIP
// wins when it is approved; otherwise OurAirports is the only visible source.
const CURRENT_NAVAIDS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT n.id, n.ident, n.name, n.navaid_type, n.frequency_hz, \
               n.elevation_m, n.associated_airport, n.source, n.license, \
               n.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(n.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM ( \
            SELECT DISTINCT ON ( \
                       COALESCE(x.ident, x.external_id), x.frequency_hz, \
                       round(x.latitude::numeric, 2), round(x.longitude::numeric, 2) \
                   ) x.* \
            FROM external_navaids x \
            JOIN source_catalog sc ON sc.key = x.source \
             AND sc.enabled AND sc.license_status = 'approved' \
            WHERE x.missing_since IS NULL AND x.location IS NOT NULL \
            ORDER BY COALESCE(x.ident, x.external_id), x.frequency_hz, \
                     round(x.latitude::numeric, 2), round(x.longitude::numeric, 2), \
                     CASE x.source WHEN 'OPENAIP' THEN 0 ELSE 1 END, \
                     x.updated_at DESC \
        ) n, bounds \
        WHERE ST_DWithin(n.location, bounds.center, bounds.radius) \
          AND ST_Intersects(n.location::geometry, bounds.geom4326) \
        ORDER BY n.id \
    ) \
    SELECT ST_AsMVT(features.*, 'navaids', 4096, 'geom') FROM features"
);

// Airspaces are OpenAIP-only and stay empty while its licence is pending. The
// low-zoom simplification never mutates the stored geometry.
const CURRENT_AIRSPACES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT a.id, a.name, a.airspace_class, a.airspace_type, \
               a.lower_limit_m, a.upper_limit_m, a.source, a.license, a.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform( \
                       CASE WHEN $1 < 8 \
                            THEN ST_SimplifyPreserveTopology(a.geometry, 0.01) \
                            ELSE a.geometry \
                       END, \
                       3857 \
                   ), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_airspaces a \
        JOIN source_catalog sc ON sc.key = a.source \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE a.missing_since IS NULL \
          AND ST_Intersects(a.geometry, bounds.geom4326) \
        ORDER BY a.id \
    ) \
    SELECT ST_AsMVT(features.*, 'airspaces', 4096, 'geom') FROM features"
);

// GIOŚ air-quality stations are current-only. The layer matches the JSON
// pending gate: nothing renders unless GIOS is enabled and licence-approved.
// A station without an overall AQI row still renders with null aqi/category so
// the UI can draw it grey. `raw` columns are never selected.
const CURRENT_AIR_QUALITY_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT s.id, s.external_id, s.name, s.city, s.voivodeship, \
               c.value AS aqi, c.detail->>'category' AS category, \
               extract(epoch FROM CASE WHEN c.value IS NOT NULL THEN c.observed_at END)::bigint \
                   AS observed_at, \
               ST_AsMVTGeom( \
                   ST_Transform(s.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM env_stations s \
        JOIN source_catalog sc ON sc.key = s.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        LEFT JOIN env_current c ON c.station_id = s.id AND c.variable = 'aqi' \
        CROSS JOIN bounds \
        WHERE s.source_key = 'GIOS' \
          AND s.station_kind = 'AIR_QUALITY' \
          AND s.location IS NOT NULL \
          AND ST_DWithin(s.location, bounds.center, bounds.radius) \
          AND ST_Intersects(s.location::geometry, bounds.geom4326) \
        ORDER BY s.id \
    ) \
    SELECT ST_AsMVT(features.*, 'air_quality', 4096, 'geom') FROM features"
);

// UKE DAB+ sites are current-only and share the JSON pending gate: no row
// renders unless UKE_DAB is enabled and licence-approved. A site renders only
// when it has at least one current transmitter; an expired-only site is
// omitted. `network` and `block` are comma-joined presentation summaries for
// the popup, not a claim that a block layer is an ensemble. `erp` is the
// strongest current transmitter ERP at the site. `raw` is never selected.
const CURRENT_BROADCAST_SITES_SQL: &str = tile_sql!(
    "sites AS ( \
        SELECT s.id AS site_id, s.external_id, s.name, s.voivodeship, \
               catalog.license, catalog.attribution, \
               count(t.id) AS transmitter_count, \
               max(t.erp_watts)::float8 AS erp, \
               string_agg(DISTINCT n.label, ', ' ORDER BY n.label) AS network, \
               string_agg( \
                   DISTINCT m.block_or_channel, ', ' ORDER BY m.block_or_channel \
               ) AS block, \
               s.location AS location \
        FROM broadcast_sites s \
        JOIN source_catalog catalog ON catalog.key = s.source_key \
         AND catalog.enabled AND catalog.license_status = 'approved' \
        JOIN broadcast_transmitters t ON t.site_id = s.id AND t.is_current \
        JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
        JOIN broadcast_networks n ON n.id = m.network_id \
        CROSS JOIN bounds \
        WHERE s.source_key = 'UKE_DAB' \
          AND s.location IS NOT NULL \
          AND ST_DWithin(s.location, bounds.center, bounds.radius) \
          AND ST_Intersects(s.location::geometry, bounds.geom4326) \
        GROUP BY s.id, catalog.license, catalog.attribution \
    ), \
    features AS ( \
        SELECT site_id, external_id, name, voivodeship, network, block, \
               transmitter_count, erp, 'UKE_DAB' AS source, license, attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM sites, bounds \
        ORDER BY site_id \
    ) \
    SELECT ST_AsMVT(features.*, 'broadcast_sites', 4096, 'geom') FROM features"
);

// UKE DVB-T/T2 sites mirror the DAB tile contract and gate, but read
// `UKE_DVB` and hide the stored 5G Broadcast experiment. The network predicate
// removes 5G-only sites and keeps a shared site without its 5G transmitters in
// the aggregate. `raw` is never selected.
const CURRENT_BROADCAST_DVB_SITES_SQL: &str = tile_sql!(
    "sites AS ( \
        SELECT s.id AS site_id, s.external_id, s.name, s.voivodeship, \
               catalog.license, catalog.attribution, \
               count(t.id) AS transmitter_count, \
               max(t.erp_watts)::float8 AS erp, \
               string_agg(DISTINCT n.label, ', ' ORDER BY n.label) AS network, \
               string_agg( \
                   DISTINCT m.block_or_channel, ', ' ORDER BY m.block_or_channel \
               ) AS block, \
               s.location AS location \
        FROM broadcast_sites s \
        JOIN source_catalog catalog ON catalog.key = s.source_key \
         AND catalog.enabled AND catalog.license_status = 'approved' \
        JOIN broadcast_transmitters t ON t.site_id = s.id AND t.is_current \
        JOIN broadcast_multiplexes m ON m.id = t.multiplex_id \
        JOIN broadcast_networks n ON n.id = m.network_id \
        CROSS JOIN bounds \
        WHERE s.source_key = 'UKE_DVB' \
          AND n.standard <> '5G_BROADCAST' \
          AND s.location IS NOT NULL \
          AND ST_DWithin(s.location, bounds.center, bounds.radius) \
          AND ST_Intersects(s.location::geometry, bounds.geom4326) \
        GROUP BY s.id, catalog.license, catalog.attribution \
    ), \
    features AS ( \
        SELECT site_id, external_id, name, voivodeship, network, block, \
               transmitter_count, erp, 'UKE_DVB' AS source, license, attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM sites, bounds \
        ORDER BY site_id \
    ) \
    SELECT ST_AsMVT(features.*, 'broadcast_dvb_sites', 4096, 'geom') FROM features"
);

// Phase C8a PZK repeaters are current-only and gated on both the network and
// the PZK source being enabled with an approved licence. Only PZK rows render:
// AllStar/M17/DVRef have no coordinates. Opt-outs are authoritative. The
// internal `raw` column is never selected and `node_id` is the stable
// external id, not the internal bigserial. `modes` is a text[] array, which
// MVT cannot encode, so it is comma-joined for the popup.
const CURRENT_AMATEUR_NODES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT n.external_id AS node_id, n.callsign, n.name, \
               array_to_string(n.modes, ',') AS modes, n.status, \
               n.freq_hz, n.offset_hz, \
               ST_AsMVTGeom( \
                   ST_Transform(n.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM amateur_nodes n \
        JOIN amateur_networks net ON net.network_id = n.network_id \
         AND net.enabled \
        JOIN source_catalog sc ON sc.key = n.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE n.network_id = 'PZK' \
          AND n.location IS NOT NULL \
          AND NOT EXISTS ( \
              SELECT 1 FROM amateur_optouts o \
              WHERE o.network_id = n.network_id AND o.external_id = n.external_id \
          ) \
          AND ST_DWithin(n.location, bounds.center, bounds.radius) \
          AND ST_Intersects(n.location::geometry, bounds.geom4326) \
        ORDER BY n.id \
    ) \
    SELECT ST_AsMVT(features.*, 'amateur_nodes', 4096, 'geom') FROM features"
);

// Phase C12a maritime layers are current-only and source-gated. SIPAM and
// EMODNET_HA share `external_maritime_features`, so each layer hard-codes its
// source and feature types: the official SIPAM features never bleed into the
// supplementary EMODnet Human Activities layer. `retired_at` rows stay hidden.
// SIPAM popup dimensions come from `attributes->>` as text; absent factual
// keys are NULL and therefore omitted from the tile. No CC BY-NC-SA free text
// is ever selected.
const CURRENT_MARITIME_ZONES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT f.id::text AS id, f.name, f.name_short, f.feature_type, f.status, \
               f.attributes->>'port_type_code' AS port_type_code, \
               f.attributes->>'area_official' AS area_official, \
               f.attributes->>'area_calculated' AS area_calculated, \
               f.source, f.license, f.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(f.geom, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_maritime_features f \
        JOIN source_catalog sc ON sc.key = f.source \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE f.source = 'SIPAM' \
          AND f.feature_type IN ('EEZ', 'TERRITORIAL_SEA', 'CONTIGUOUS_ZONE', 'BASELINE', 'COASTLINE') \
          AND f.retired_at IS NULL \
          AND f.geom IS NOT NULL \
          AND ST_Intersects(f.geom, bounds.geom4326) \
        ORDER BY f.external_id, f.id \
    ) \
    SELECT ST_AsMVT(features.*, 'maritime_zones', 4096, 'geom') FROM features"
);

const CURRENT_MARITIME_PORTS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT f.id::text AS id, f.name, f.name_short, f.feature_type, f.status, \
               f.attributes->>'port_type_code' AS port_type_code, \
               f.attributes->>'area_official' AS area_official, \
               f.attributes->>'area_calculated' AS area_calculated, \
               f.source, f.license, f.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(f.geom, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_maritime_features f \
        JOIN source_catalog sc ON sc.key = f.source \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE f.source = 'SIPAM' \
          AND f.feature_type IN ('PORT', 'ROADSTEAD', 'MARINA') \
          AND f.retired_at IS NULL \
          AND f.geom IS NOT NULL \
          AND ST_Intersects(f.geom, bounds.geom4326) \
        ORDER BY f.external_id, f.id \
    ) \
    SELECT ST_AsMVT(features.*, 'maritime_ports', 4096, 'geom') FROM features"
);

const CURRENT_MARITIME_FEATURES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT f.id::text AS id, f.name, f.name_short, f.feature_type, f.status, \
               COALESCE( \
                   NULLIF(f.attributes->>'min_wreck_depth', '-9999'), \
                   f.attributes->>'surrounding_depth', \
                   f.attributes->>'depth_m' \
               ) AS min_wreck_depth, \
               f.attributes->>'depth_m' AS depth_m, \
               COALESCE(f.attributes->>'length_m', f.attributes->>'length') AS length_m, \
               COALESCE(f.attributes->>'width_m', f.attributes->>'width') AS width_m, \
               COALESCE(f.attributes->>'height_m', f.attributes->>'height') AS height_m, \
               f.attributes->>'area_official' AS area_official, \
               f.attributes->>'area_calculated' AS area_calculated, \
               COALESCE(f.attributes->>'target_mw', f.attributes->>'power_mw') AS target_mw, \
               COALESCE( \
                   f.attributes->>'n_turbines', \
                   f.attributes->>'turbine_count', \
                   f.attributes->>'number_of_turbines' \
               ) AS n_turbines, \
               COALESCE(f.attributes->>'power_mw', f.attributes->>'target_mw') AS power_mw, \
               COALESCE( \
                   f.attributes->>'area_sqkm', \
                   f.attributes->>'area', \
                   f.attributes->>'area_official', \
                   f.attributes->>'area_calculated' \
               ) AS area_sqkm, \
               f.source, f.license, f.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(f.geom, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_maritime_features f \
        JOIN source_catalog sc ON sc.key = f.source \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE f.source = 'SIPAM' \
          AND f.feature_type IN ( \
              'WRECK', 'RESTRICTED_ZONE', 'TRAFFIC_ROUTE', 'CABLE_PIPELINE', \
              'SAFETY_ZONE', 'WIND_FARM', 'INVESTMENT_PERMIT' \
          ) \
          AND f.retired_at IS NULL \
          AND f.geom IS NOT NULL \
          AND ST_Intersects(f.geom, bounds.geom4326) \
        ORDER BY f.external_id, f.id \
    ) \
    SELECT ST_AsMVT(features.*, 'maritime_features', 4096, 'geom') FROM features"
);

const CURRENT_BATHYMETRY_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT c.id, c.external_id, c.elevation_m, c.source, c.license, \
               c.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(c.geom, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_bathymetry_contours c \
        JOIN source_catalog sc ON sc.key = c.source \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE c.source = 'EMODNET_BATHY' \
          AND c.retired_at IS NULL \
          AND ST_Intersects(c.geom, bounds.geom4326) \
        ORDER BY c.elevation_m, c.external_id, c.id \
    ) \
    SELECT ST_AsMVT(features.*, 'bathymetry', 4096, 'geom') FROM features"
);

const CURRENT_SEABED_HABITATS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT h.id, h.external_id, h.eunis2019_code, h.eunis_level2, \
               h.substrate, h.biozone, h.energy_class, h.salinity, h.oxygen, \
               h.msfd_bbht, h.source, h.license, h.attribution, \
               h.confidence, \
               ST_AsMVTGeom( \
                   ST_Transform(h.geom, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_seabed_habitats h \
        JOIN source_catalog sc ON sc.key = h.source \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE h.source = 'EMODNET_HABITATS' \
          AND h.retired_at IS NULL \
          AND ST_Intersects(h.geom, bounds.geom4326) \
        ORDER BY h.eunis2019_code NULLS LAST, h.external_id, h.id \
    ) \
    SELECT ST_AsMVT(features.*, 'seabed_habitats', 4096, 'geom') FROM features"
);

const CURRENT_HUMAN_ACTIVITIES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT f.id::text AS id, f.name, f.feature_type, f.status, \
               f.attributes->>'power_mw' AS power_mw, \
               f.attributes->>'n_turbines' AS n_turbines, \
               f.attributes->>'area_sqkm' AS area_sqkm, \
               f.attributes->>'length_m' AS length_m, \
               f.source, f.license, f.attribution, \
               ST_AsMVTGeom( \
                   ST_Transform(f.geom, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM external_maritime_features f \
        JOIN source_catalog sc ON sc.key = f.source \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE f.source = 'EMODNET_HA' \
          AND f.feature_type IN ( \
              'WIND_FARM_POINT', 'WIND_FARM_AREA', 'PIPELINE', 'PORT_POINT' \
          ) \
          AND f.retired_at IS NULL \
          AND f.geom IS NOT NULL \
          AND ST_Intersects(f.geom, bounds.geom4326) \
        ORDER BY f.external_id, f.id \
    ) \
    SELECT ST_AsMVT(features.*, 'human_activities', 4096, 'geom') FROM features"
);

// Phase C13a RIPE Atlas probes are current-only, PL-only, and source-gated on
// RIPE_ATLAS enabled + approved. Every active Polish probe with a non-null
// geometry renders, not just connected ones: the UI colours circles by
// `status`. `description` is never selected (reserved owner free text), and the
// exact property set is probe_id/status/asn_v4/asn/is_anchor/country_code/
// first_connected/last_connected/total_uptime/tags. The timestamp and uptime
// columns are text for the popup and stay NULL (omitted by ST_AsMVT) when the
// source did not provide them. Tags are the public name (slug fallback)
// comma-joined because MVT cannot encode a JSON array.
const CURRENT_ATLAS_PROBES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT p.probe_id, p.status_name AS status, p.asn_v4, \
               COALESCE(p.asn_v4, p.asn_v6) AS asn, p.is_anchor, \
               p.country_code::text AS country_code, \
               to_char( \
                   p.first_connected AT TIME ZONE 'UTC', \
                   'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"' \
               ) AS first_connected, \
               to_char( \
                   p.last_connected AT TIME ZONE 'UTC', \
                   'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"' \
               ) AS last_connected, \
               p.total_uptime::text AS total_uptime, \
               COALESCE(( \
                   SELECT string_agg( \
                       DISTINCT COALESCE( \
                           NULLIF(btrim(tag->>'name'), ''), \
                           NULLIF(btrim(tag->>'slug'), '') \
                       ), ',' \
                       ORDER BY COALESCE( \
                           NULLIF(btrim(tag->>'name'), ''), \
                           NULLIF(btrim(tag->>'slug'), '') \
                       ) \
                   ) \
                   FROM jsonb_array_elements(COALESCE(p.tags_json, '[]'::jsonb)) AS tag \
                   WHERE COALESCE( \
                       NULLIF(btrim(tag->>'name'), ''), \
                       NULLIF(btrim(tag->>'slug'), '') \
                   ) IS NOT NULL \
               ), '') AS tags, \
               ST_AsMVTGeom( \
                   ST_Transform(p.geom, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM infra_atlas_probe p \
        JOIN source_catalog sc ON sc.key = 'RIPE_ATLAS' \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE p.active \
          AND p.country_code = 'PL' \
          AND p.geom IS NOT NULL \
          AND ST_Intersects(p.geom, bounds.geom4326) \
        ORDER BY p.probe_id \
    ) \
    SELECT ST_AsMVT(features.*, 'atlas_probes', 4096, 'geom') FROM features"
);

// Phase C14a OpenCelliD cells are current-only, zoom-gated, and source-gated
// on OPENCELLID enabled + approved. Only active rows with a published
// coordinate render; the coordinate is an estimate, never an exact tower
// position. The property set is exactly cell_id/external_id/radio/mcc/mnc/
// lac/range_m/samples: `raw` is never selected, and `pci_psc`, timestamps, and
// provenance stay on the JSON surfaces. Missing mnc/lac/range/samples are NULL
// and therefore omitted by ST_AsMVT. LIMIT 5000 bounds a dense z=10 tile.
const CURRENT_CELL_SITES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT c.cid AS cell_id, c.external_id, c.radio, c.mcc, c.mnc, c.lac, \
               c.range_m, c.samples, \
               ST_AsMVTGeom( \
                   ST_Transform(c.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM cell_sites c \
        JOIN source_catalog sc ON sc.key = c.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE c.source_key = 'OPENCELLID' \
          AND c.active \
          AND c.location IS NOT NULL \
          AND ST_DWithin(c.location, bounds.center, bounds.radius) \
          AND ST_Intersects(c.location::geometry, bounds.geom4326) \
        ORDER BY c.id \
        LIMIT 5000 \
    ) \
    SELECT ST_AsMVT(features.*, 'cell_sites', 4096, 'geom') FROM features"
);

// Phase C14b canonical BTS sites are current-only and gated on BTS_MATCH being
// enabled + approved. The effective match state, confidence, has_* flags, and
// status are re-derived from the visible member set: UKE members are always
// visible under the BTS gate, while OpenCelliD members require OPENCELLID
// enabled + approved too. A site whose only member is a gated cell disappears.
// At zooms below 10 only sites with a visible UKE member render, so a
// country-wide view never attempts to draw every OpenCelliD-only cluster.
// The property set is exactly site_key/operator_key/match_state/confidence/
// has_uke/has_opencellid/network_types/status; network_types is comma-joined
// because MVT values are scalar. Licence and attribution stay off the tile and
// are fetched from the detail endpoint. `raw` is never selected and null
// locations never render.
//
// Performance/correctness: the tile bounds join into `visible` and the
// ST_DWithin/ST_Intersects prefilter on the indexed `bs.location` run BEFORE
// members are joined and grouped, so a tile request only aggregates sites
// inside the tile instead of grouping the whole derived layer. The final
// ST_DWithin/ST_Intersects on the grouped point in `features` stays as the
// exact geometry filter (the early circle is a slightly larger superset).
// LIMIT 5000 bounds the output of a dense z=10 tile.
const CURRENT_BTS_SITES_SQL: &str = tile_sql!(
    "visible AS ( \
        SELECT bs.site_key, bs.operator_key, bs.confidence, \
               bs.match_state AS stored_match_state, \
               ST_Y(bs.location::geometry)::float8 AS lat, \
               ST_X(bs.location::geometry)::float8 AS lon, \
               n.id AS network_site_id, n.network_type, \
               n.status::text AS uke_status, c.id AS cell_site_id, \
               c.radio AS cell_radio \
        FROM bts_sites bs \
        JOIN source_catalog bts_gate ON bts_gate.key = 'BTS_MATCH' \
         AND bts_gate.enabled AND bts_gate.license_status = 'approved' \
        JOIN bts_site_members m ON m.site_key = bs.site_key \
        LEFT JOIN network_sites n \
               ON n.id = m.network_site_id AND m.source_key = 'UKE' \
        LEFT JOIN cell_sites c \
               ON c.id = m.cell_site_id AND m.source_key = 'OPENCELLID' \
              AND c.active \
              AND EXISTS ( \
                  SELECT 1 FROM source_catalog opencellid \
                  WHERE opencellid.key = 'OPENCELLID' \
                    AND opencellid.enabled \
                    AND opencellid.license_status = 'approved' \
              ) \
        CROSS JOIN bounds \
        WHERE bs.location IS NOT NULL \
          AND (n.id IS NOT NULL OR c.id IS NOT NULL) \
          AND ST_DWithin(bs.location, bounds.center, bounds.radius) \
          AND ST_Intersects(bs.location::geometry, bounds.geom4326) \
    ), \
    grouped AS ( \
        SELECT v.site_key, v.operator_key, v.confidence, v.stored_match_state, \
               v.lat, v.lon, \
               count(v.network_site_id) > 0 AS has_uke, \
               count(v.cell_site_id) > 0 AS has_opencellid, \
               COALESCE( \
                   ( \
                       SELECT array_agg(DISTINCT tech ORDER BY tech) \
                       FROM unnest( \
                           COALESCE( \
                               array_agg(v.network_type) \
                                   FILTER (WHERE v.network_type IS NOT NULL), \
                               ARRAY[]::text[] \
                           ) \
                           || COALESCE( \
                               array_agg(v.cell_radio) \
                                   FILTER (WHERE v.cell_radio IS NOT NULL), \
                               ARRAY[]::text[] \
                           ) \
                       ) AS tech \
                   ), \
                   ARRAY[]::text[] \
               ) AS network_types, \
               count(*) FILTER (WHERE v.uke_status = 'ACTIVE') > 0 AS has_active, \
               count(*) FILTER (WHERE v.uke_status = 'EXPIRED') > 0 AS has_expired, \
               count(*) FILTER (WHERE v.uke_status = 'CONFIRMED_DEAD') > 0 AS has_dead \
        FROM visible v \
        GROUP BY v.site_key, v.operator_key, v.confidence, \
                 v.stored_match_state, v.lat, v.lon \
    ), \
    features AS ( \
        SELECT g.site_key, g.operator_key, \
               CASE WHEN g.has_uke AND g.has_opencellid THEN 'MATCHED' \
                    WHEN g.has_uke THEN 'UKE_ONLY' \
                    WHEN g.stored_match_state = 'AMBIGUOUS' THEN 'AMBIGUOUS' \
                    ELSE 'OPENCELLID_ONLY' END AS match_state, \
               CASE WHEN g.has_uke AND g.has_opencellid THEN g.confidence \
                    WHEN g.has_uke THEN 100::smallint \
                    ELSE 0::smallint END AS confidence, \
               g.has_uke, g.has_opencellid, \
               array_to_string(g.network_types, ',') AS network_types, \
               CASE WHEN g.has_active THEN 'ACTIVE' \
                    WHEN g.has_expired THEN 'EXPIRED' \
                    WHEN g.has_dead THEN 'CONFIRMED_DEAD' \
                    WHEN g.has_opencellid THEN 'OBSERVED' \
                    ELSE 'UNKNOWN' END AS status, \
               ST_AsMVTGeom( \
                   ST_Transform( \
                       ST_SetSRID(ST_MakePoint(g.lon, g.lat), 4326), 3857 \
                   ), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM grouped g, bounds \
        WHERE ($1 >= 10 OR g.has_uke) \
          AND ST_DWithin( \
              ST_SetSRID(ST_MakePoint(g.lon, g.lat), 4326)::geography, \
              bounds.center, bounds.radius \
          ) \
          AND ST_Intersects( \
              ST_SetSRID(ST_MakePoint(g.lon, g.lat), 4326), bounds.geom4326 \
          ) \
        ORDER BY g.site_key \
        LIMIT 5000 \
    ) \
    SELECT ST_AsMVT(features.*, 'bts_sites', 4096, 'geom') FROM features"
);

// Wave 5 Mapa 2.0 low-zoom BTS density clusters. The layer is current-only,
// zoom-gated to 5–9 in `tile()` and gated on BTS_MATCH enabled + approved.
// The `sites` CTE applies the same canonical visibility as `/api/v1/bts`:
// each derived site needs a valid UKE `network_sites` member OR an active
// `cell_sites` member while OPENCELLID is enabled + approved. EXISTS keeps
// member joins from multiplying sites; a cell-only site disappears when
// OPENCELLID is gated out while a site with a UKE member still clusters.
// Sites are grouped by stable integer cell keys `floor(lon / cell)` /
// `floor(lat / cell)` with a zoom-dependent degree cell (0.5° at z5–6, 0.1°
// at z7–8, 0.01° at z9); the feature sits at the mean coordinate of all sites
// in its cell. The site prefilter expands the tile bbox/radius by one cell so
// every tile overlapping a cell sees the same complete cell contents instead
// of double-counting a split cell with partial counts; the final centroid
// filter assigns each cluster to the tile containing its mean coordinate.
// Decimal grid keys use numeric arithmetic so boundary values do not drift
// between tiles. The property set is exactly `count`: operators, keys, raw
// payloads and other PII never reach the tile. Ordering by count then cell
// index makes the 3,000-feature cap deterministic.
const CURRENT_BTS_CLUSTERS_SQL: &str = tile_sql!(
    "cluster_grid AS ( \
        SELECT CASE WHEN $1 <= 6 THEN 0.5 \
                    WHEN $1 <= 8 THEN 0.1 \
                    ELSE 0.01 END AS size \
    ), \
    sites AS ( \
        SELECT ST_X(bs.location::geometry)::float8 AS lon, \
               ST_Y(bs.location::geometry)::float8 AS lat \
        FROM bts_sites bs \
        JOIN source_catalog bts_gate ON bts_gate.key = 'BTS_MATCH' \
         AND bts_gate.enabled AND bts_gate.license_status = 'approved' \
        CROSS JOIN bounds \
        CROSS JOIN cluster_grid cell \
        WHERE bs.location IS NOT NULL \
          AND ( \
              EXISTS ( \
                  SELECT 1 \
                  FROM bts_site_members m \
                  JOIN network_sites n ON n.id = m.network_site_id \
                  WHERE m.site_key = bs.site_key \
                    AND m.source_key = 'UKE' \
              ) \
              OR EXISTS ( \
                  SELECT 1 \
                  FROM bts_site_members m \
                  JOIN cell_sites c ON c.id = m.cell_site_id \
                  WHERE m.site_key = bs.site_key \
                    AND m.source_key = 'OPENCELLID' \
                    AND c.active \
                    AND EXISTS ( \
                        SELECT 1 FROM source_catalog opencellid \
                        WHERE opencellid.key = 'OPENCELLID' \
                          AND opencellid.enabled \
                          AND opencellid.license_status = 'approved' \
                    ) \
              ) \
          ) \
          AND ST_DWithin( \
              bs.location, \
              bounds.center, \
              bounds.radius + cell.size::float8 * 160000.0 \
          ) \
          AND ST_Intersects( \
              bs.location::geometry, \
              ST_Expand(bounds.geom4326, cell.size::float8) \
          ) \
    ), \
    celled AS ( \
        SELECT floor(s.lon::numeric / cell.size)::bigint AS cx, \
               floor(s.lat::numeric / cell.size)::bigint AS cy, \
               s.lon, s.lat \
        FROM sites s \
        CROSS JOIN cluster_grid cell \
    ), \
    clustered AS ( \
        SELECT cx, cy, count(*)::int AS count, \
               avg(lon)::float8 AS lon, avg(lat)::float8 AS lat \
        FROM celled \
        GROUP BY cx, cy \
    ), \
    features AS ( \
        SELECT c.count, \
               ST_AsMVTGeom( \
                   ST_Transform( \
                       ST_SetSRID(ST_MakePoint(c.lon, c.lat), 4326), 3857 \
                   ), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM clustered c CROSS JOIN bounds \
        WHERE ST_DWithin( \
                  ST_SetSRID(ST_MakePoint(c.lon, c.lat), 4326)::geography, \
                  bounds.center, bounds.radius \
              ) \
          AND ST_Intersects( \
                  ST_SetSRID(ST_MakePoint(c.lon, c.lat), 4326), bounds.geom4326 \
              ) \
        ORDER BY c.count DESC, c.cy, c.cx \
        LIMIT 3000 \
    ) \
    SELECT ST_AsMVT(features.*, 'bts_clusters', 4096, 'geom') FROM features"
);

// Wave 6 Europe network layers are current-only and source-gated. Every
// parent, child counter, and declared-capacity relation joins `source_catalog`
// as enabled + approved, so disabled or pending sources contribute no rows and
// zero aggregates. No raw, contact, e-mail, phone, notes, IP, or consent
// fields are selected; each SELECT lists only the public properties below.
const CURRENT_NETWORK_CITIES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT c.id AS city_id, c.name, \
               c.country_code::text AS country_code, \
               c.population, \
               (SELECT count(*) \
                FROM network_facilities f \
                JOIN source_catalog fsc ON fsc.key = f.source_key \
                 AND fsc.enabled AND fsc.license_status = 'approved' \
                WHERE f.city_id = c.id AND f.active)::bigint AS facility_count, \
               (SELECT count(*) \
                FROM network_ixps ix \
                JOIN source_catalog isc ON isc.key = ix.source_key \
                 AND isc.enabled AND isc.license_status = 'approved' \
                WHERE ix.city_id = c.id AND ix.active)::bigint AS ixp_count, \
               (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint \
                FROM network_ixps ix \
                JOIN source_catalog isc ON isc.key = ix.source_key \
                 AND isc.enabled AND isc.license_status = 'approved' \
                JOIN network_ixp_members m ON m.ixp_id = ix.id AND m.active \
                JOIN source_catalog msc ON msc.key = m.source_key \
                 AND msc.enabled AND msc.license_status = 'approved' \
                WHERE ix.city_id = c.id AND ix.active) AS declared_ixp_speed_mbps, \
               ST_AsMVTGeom( \
                   ST_Transform(c.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM network_cities c \
        JOIN source_catalog sc ON sc.key = c.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE c.active \
          AND ST_Intersects(c.location::geometry, bounds.geom4326) \
          AND ( \
              bounds.z >= 9 \
              OR (bounds.z <= 5 AND COALESCE(c.population, 0) >= 300000) \
              OR (bounds.z = 6 AND COALESCE(c.population, 0) >= 100000) \
              OR (bounds.z = 7 AND COALESCE(c.population, 0) >= 30000) \
              OR (bounds.z = 8 AND COALESCE(c.population, 0) >= 10000) \
          ) \
        ORDER BY c.id \
        LIMIT 4000 \
    ) \
    SELECT ST_AsMVT(features.*, 'network_cities', 4096, 'geom') FROM features"
);

const CURRENT_NETWORK_CITY_BOUNDARIES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT b.id AS boundary_id, b.city_id, b.name, \
               b.country_code::text AS country_code, b.boundary_type, b.source_key, \
               ST_AsMVTGeom( \
                   ST_Transform( \
                       ST_SimplifyPreserveTopology( \
                           b.geom, \
                           CASE WHEN bounds.z <= 6 THEN 0.02::double precision \
                                WHEN bounds.z <= 9 THEN 0.005::double precision \
                                ELSE 0.001::double precision END \
                       ), \
                       3857 \
                   ), \
                   bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM network_city_boundaries b \
        JOIN source_catalog sc ON sc.key = b.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE b.active \
          AND ST_Intersects(b.geom, bounds.geom4326) \
        ORDER BY b.id \
        LIMIT 500 \
    ) \
    SELECT ST_AsMVT(features.*, 'network_city_boundaries', 4096, 'geom') FROM features"
);

const CURRENT_NETWORK_FACILITIES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT f.id AS facility_id, f.name, f.city_id, \
               COALESCE(c.name, f.city_name) AS city_name, \
               f.country_code::text AS country_code, \
               op.name AS operator_name, \
               f.facility_type, f.status, f.location_precision, \
               f.net_count, f.ix_count, f.carrier_count, \
               agg.declared_ixp_speed_mbps, agg.declared_ixp_port_count, \
               ST_AsMVTGeom( \
                   ST_Transform(f.location::geometry, 3857), bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM network_facilities f \
        JOIN source_catalog sc ON sc.key = f.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        LEFT JOIN LATERAL ( \
            SELECT op.name \
            FROM network_operators op \
            JOIN source_catalog osc ON osc.key = op.source_key \
             AND osc.enabled AND osc.license_status = 'approved' \
            WHERE op.id = f.operator_id AND op.active \
            LIMIT 1 \
        ) op ON true \
        LEFT JOIN LATERAL ( \
            SELECT c.name \
            FROM network_cities c \
            JOIN source_catalog csc ON csc.key = c.source_key \
             AND csc.enabled AND csc.license_status = 'approved' \
            WHERE c.id = f.city_id AND c.active \
            LIMIT 1 \
        ) c ON true \
        LEFT JOIN LATERAL ( \
            SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint \
                     AS declared_ixp_speed_mbps, \
                   COALESCE(SUM(m.port_count), 0)::bigint \
                     AS declared_ixp_port_count \
            FROM network_ixp_facilities ixf \
            JOIN source_catalog ixfc ON ixfc.key = ixf.source_key \
             AND ixfc.enabled AND ixfc.license_status = 'approved' \
            JOIN network_ixps ix ON ix.id = ixf.ixp_id AND ix.active \
            JOIN source_catalog isc ON isc.key = ix.source_key \
             AND isc.enabled AND isc.license_status = 'approved' \
            JOIN network_ixp_members m ON m.ixp_id = ix.id AND m.active \
            JOIN source_catalog msc ON msc.key = m.source_key \
             AND msc.enabled AND msc.license_status = 'approved' \
            WHERE ixf.facility_id = f.id AND ixf.active \
        ) agg ON true \
        CROSS JOIN bounds \
        WHERE f.active \
          AND f.location IS NOT NULL \
          AND ST_Intersects(f.location::geometry, bounds.geom4326) \
        ORDER BY f.id \
        LIMIT 2000 \
    ) \
    SELECT ST_AsMVT(features.*, 'network_facilities', 4096, 'geom') FROM features"
);

const CURRENT_NETWORK_IXPS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT i.id AS ixp_id, i.name, i.city_id, \
               COALESCE(c.name, i.city_name) AS city_name, \
               i.country_code::text AS country_code, \
               op.name AS operator_name, i.status, \
               CASE WHEN i.location IS NULL AND c.location IS NOT NULL \
                    THEN 'CITY' ELSE i.location_precision END AS location_precision, \
               i.net_count, i.fac_count, \
               agg.declared_speed_mbps, agg.operational_speed_mbps, \
               agg.declared_port_count, agg.operational_port_count, \
               agg.rs_peer_port_count, \
               ST_AsMVTGeom( \
                   ST_Transform( \
                       COALESCE(i.location, c.location)::geometry, 3857 \
                   ), \
                   bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM network_ixps i \
        JOIN source_catalog sc ON sc.key = i.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        LEFT JOIN network_cities c ON c.id = i.city_id AND c.active \
         AND EXISTS ( \
             SELECT 1 FROM source_catalog cs \
             WHERE cs.key = c.source_key \
               AND cs.enabled AND cs.license_status = 'approved' \
         ) \
        LEFT JOIN LATERAL ( \
            SELECT op.name \
            FROM network_operators op \
            JOIN source_catalog osc ON osc.key = op.source_key \
             AND osc.enabled AND osc.license_status = 'approved' \
            WHERE op.id = i.operator_id AND op.active \
            LIMIT 1 \
        ) op ON true \
        LEFT JOIN LATERAL ( \
            SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint AS declared_speed_mbps, \
                   COALESCE(SUM(m.operational_speed_mbps), 0)::bigint AS operational_speed_mbps, \
                   COALESCE(SUM(m.port_count), 0)::bigint AS declared_port_count, \
                   COALESCE(SUM(m.operational_port_count), 0)::bigint AS operational_port_count, \
                   COALESCE(SUM(m.rs_peer_port_count), 0)::bigint AS rs_peer_port_count \
            FROM network_ixp_members m \
            JOIN source_catalog msc ON msc.key = m.source_key \
             AND msc.enabled AND msc.license_status = 'approved' \
            WHERE m.ixp_id = i.id AND m.active \
        ) agg ON true \
        CROSS JOIN bounds \
        WHERE i.active \
          AND COALESCE(i.location, c.location) IS NOT NULL \
          AND ST_Intersects( \
              COALESCE(i.location, c.location)::geometry, bounds.geom4326 \
          ) \
        ORDER BY i.id \
        LIMIT 1000 \
    ) \
    SELECT ST_AsMVT(features.*, 'network_ixps', 4096, 'geom') FROM features"
);

// Wave 7 backbone routes are current-only and source-gated on both the route
// parent and the segment source. Only active routes/segments intersecting the
// tile render; owners is the semicolon-joined public operator array (DB check
// rejects e-mail addresses) and no raw/contact fields are selected. Low-zoom
// geometry is simplified without mutating the stored segment.
const CURRENT_NETWORK_ROUTES_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT r.id AS route_id, s.id AS segment_id, r.name, r.route_type, \
               r.status, r.cross_border, s.is_approximate, s.geometry_kind, \
               s.confidence, array_to_string(r.owners, '; ') AS owners, \
               r.capacity_gbps, r.fiber_pairs, \
               ST_AsMVTGeom( \
                   ST_Transform( \
                       ST_SimplifyPreserveTopology( \
                           s.geom, \
                           CASE WHEN bounds.z <= 5 THEN 0.05::double precision \
                                WHEN bounds.z <= 8 THEN 0.01::double precision \
                                ELSE 0.002::double precision END \
                       ), \
                       3857 \
                   ), \
                   bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM network_route_segments s \
        JOIN network_routes r ON r.id = s.route_id AND r.active \
        JOIN source_catalog sc ON sc.key = r.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        JOIN source_catalog ssc ON ssc.key = s.source_key \
         AND ssc.enabled AND ssc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE s.active \
          AND ST_Intersects(s.geom, bounds.geom4326) \
        ORDER BY r.id, s.id \
        LIMIT 5000 \
    ) \
    SELECT ST_AsMVT(features.*, 'network_routes', 4096, 'geom') FROM features"
);

// Wave 7 landing points are current-only and source-gated. Only active rows
// with a published location render. External landings keep scope='EXTERNAL'
// and external_country_code with country_code NULL so the client can mark them
// as outside Europe; city/unknown precision rows have no location and are
// therefore omitted.
const CURRENT_NETWORK_LANDING_POINTS_SQL: &str = tile_sql!(
    "features AS ( \
        SELECT lp.id AS landing_id, lp.name, lp.scope, \
               lp.country_code::text AS country_code, \
               lp.external_country_code::text AS external_country_code, \
               lp.city_name, lp.location_precision, lp.status, \
               ST_AsMVTGeom( \
                   ST_Transform(lp.location::geometry, 3857), \
                   bounds.geom, 4096, 64, true \
               ) AS geom \
        FROM network_landing_points lp \
        JOIN source_catalog sc ON sc.key = lp.source_key \
         AND sc.enabled AND sc.license_status = 'approved' \
        CROSS JOIN bounds \
        WHERE lp.active \
          AND lp.location IS NOT NULL \
          AND ST_Intersects(lp.location::geometry, bounds.geom4326) \
        ORDER BY lp.id \
        LIMIT 2000 \
    ) \
    SELECT ST_AsMVT(features.*, 'network_landing_points', 4096, 'geom') FROM features"
);

// Wave 7 network performance layer: city points combining declared IXP
// capacity (gated active IXP members/memberships) with measured performance
// samples from M-Lab/Ookla. Declared and measured values come from separate
// per-city aggregates so a city with only one section still renders and the
// sections never multiply rows or fabricate zeroes for missing data.
const CURRENT_NETWORK_PERFORMANCE_SQL: &str = tile_sql!(
    r#"declared_rows AS (
        SELECT ix.city_id,
               ix.source_key AS ixp_source_key,
               m.source_key AS member_source_key,
               m.declared_speed_mbps, m.port_count
        FROM network_ixps ix
        JOIN source_catalog isc ON isc.key = ix.source_key
         AND isc.enabled AND isc.license_status = 'approved'
        JOIN network_ixp_members m ON m.ixp_id = ix.id AND m.active
        JOIN source_catalog msc ON msc.key = m.source_key
         AND msc.enabled AND msc.license_status = 'approved'
        WHERE ix.active AND ix.city_id IS NOT NULL
    ),
    declared_totals AS (
        SELECT city_id,
               SUM(declared_speed_mbps)::bigint AS declared_ixp_speed_mbps,
               SUM(port_count)::bigint AS declared_ixp_port_count,
               array_agg(DISTINCT ixp_source_key) AS ixp_source_keys,
               array_agg(DISTINCT member_source_key) AS member_source_keys
        FROM declared_rows
        GROUP BY city_id
    ),
    declared AS (
        SELECT city_id, declared_ixp_speed_mbps, declared_ixp_port_count,
               (
                   SELECT string_agg(DISTINCT sources.src, ',' ORDER BY sources.src)
                   FROM unnest(ixp_source_keys || member_source_keys) AS sources(src)
               ) AS source_keys
        FROM declared_totals
    ),
    measured_candidates AS (
        SELECT p.city_id, p.period_end, p.median_download_mbps,
               p.median_upload_mbps, p.median_latency_ms, p.sample_count,
               p.source_key
        FROM network_performance_samples p
        JOIN source_catalog psc ON psc.key = p.source_key
         AND psc.enabled AND psc.license_status = 'approved'
        WHERE p.active
          AND p.city_id IS NOT NULL
          AND p.source_key IN ('MLAB_NDT', 'OOKLA_OPEN')
    ),
    measured_latest AS (
        SELECT city_id, MAX(period_end) AS period_end
        FROM measured_candidates
        GROUP BY city_id
    ),
    measured AS (
        SELECT p.city_id,
               ROUND(
                   SUM(p.median_download_mbps * p.sample_count)
                   / NULLIF(SUM(CASE WHEN p.median_download_mbps IS NOT NULL
                                     THEN p.sample_count ELSE 0 END), 0),
                   3
               )::numeric(12, 3) AS measured_median_download_mbps,
               ROUND(
                   SUM(p.median_upload_mbps * p.sample_count)
                   / NULLIF(SUM(CASE WHEN p.median_upload_mbps IS NOT NULL
                                     THEN p.sample_count ELSE 0 END), 0),
                   3
               )::numeric(12, 3) AS measured_median_upload_mbps,
               ROUND(
                   SUM(p.median_latency_ms * p.sample_count)
                   / NULLIF(SUM(CASE WHEN p.median_latency_ms IS NOT NULL
                                     THEN p.sample_count ELSE 0 END), 0),
                   3
               )::numeric(12, 3) AS measured_median_latency_ms,
               SUM(p.sample_count)::bigint AS measured_sample_count,
               MAX(p.period_end) AS measured_period_end,
               string_agg(DISTINCT p.source_key, ',' ORDER BY p.source_key) AS source_keys
        FROM measured_candidates p
        JOIN measured_latest l
          ON l.city_id = p.city_id AND l.period_end = p.period_end
        GROUP BY p.city_id
    ),
    features AS (
        SELECT c.id AS city_id, c.name,
               c.country_code::text AS country_code,
               d.declared_ixp_speed_mbps, d.declared_ixp_port_count,
               m.measured_median_download_mbps,
               m.measured_median_upload_mbps,
               m.measured_median_latency_ms,
               m.measured_sample_count,
               to_char(m.measured_period_end, 'YYYY-MM-DD') AS measured_period_end,
               (
                   SELECT string_agg(DISTINCT sources.src, ',' ORDER BY sources.src)
                   FROM unnest(
                       string_to_array(
                           concat_ws(',', d.source_keys, m.source_keys), ','
                       )
                   ) AS sources(src)
               ) AS source_keys,
               ST_AsMVTGeom(
                   ST_Transform(c.location::geometry, 3857),
                   bounds.geom, 4096, 64, true
               ) AS geom
        FROM network_cities c
        JOIN source_catalog sc ON sc.key = c.source_key
         AND sc.enabled AND sc.license_status = 'approved'
        LEFT JOIN declared d ON d.city_id = c.id
        LEFT JOIN measured m ON m.city_id = c.id
        CROSS JOIN bounds
        WHERE c.active
          AND (d.city_id IS NOT NULL OR m.city_id IS NOT NULL)
          AND ST_Intersects(c.location::geometry, bounds.geom4326)
        ORDER BY c.id
        LIMIT 2000
    )
    SELECT ST_AsMVT(features.*, 'network_performance', 4096, 'geom') FROM features"#
);

// Wave 7 coverage layer: source-gated coverage polygons with the latest
// active+gated COVERAGE_PCT statistics per unit pivoted into the four target
// technology percentages. Units without geometry are never rendered, and the
// polygon is simplified per zoom before the Web Mercator transform.
const CURRENT_NETWORK_COVERAGE_SQL: &str = tile_sql!(
    r#"latest AS (
        SELECT s.unit_id, MAX(s.period_date) AS period_date
        FROM network_coverage_stats s
        JOIN source_catalog ssc ON ssc.key = s.source_key
         AND ssc.enabled AND ssc.license_status = 'approved'
        WHERE s.active
          AND s.metric = 'COVERAGE_PCT'
          AND s.technology IN ('GIGABIT', 'FTTH', '5G', 'FWA')
        GROUP BY s.unit_id
    ),
    pivoted AS (
        SELECT s.unit_id,
               MAX(s.period_date) AS period_date,
               MAX(s.value) FILTER (WHERE s.technology = 'GIGABIT') AS gigabit_pct,
               MAX(s.value) FILTER (WHERE s.technology = 'FTTH') AS ftth_pct,
               MAX(s.value) FILTER (WHERE s.technology = '5G') AS "5g_pct",
               MAX(s.value) FILTER (WHERE s.technology = 'FWA') AS fwa_pct
        FROM network_coverage_stats s
        JOIN latest l ON l.unit_id = s.unit_id AND l.period_date = s.period_date
        JOIN source_catalog ssc ON ssc.key = s.source_key
         AND ssc.enabled AND ssc.license_status = 'approved'
        WHERE s.active
          AND s.metric = 'COVERAGE_PCT'
          AND s.technology IN ('GIGABIT', 'FTTH', '5G', 'FWA')
        GROUP BY s.unit_id
    ),
    features AS (
        SELECT u.id AS unit_id, u.unit_code,
               u.country_code::text AS country_code,
               to_char(p.period_date, 'YYYY-MM-DD') AS period_date,
               p.gigabit_pct, p.ftth_pct, p."5g_pct" AS "5g_pct", p.fwa_pct,
               ST_AsMVTGeom(
                   ST_Transform(
                       ST_SimplifyPreserveTopology(
                           u.geom,
                           CASE WHEN bounds.z <= 7 THEN 0.02::double precision
                                WHEN bounds.z <= 10 THEN 0.005::double precision
                                ELSE 0.001::double precision END
                       ),
                       3857
                   ),
                   bounds.geom, 4096, 64, true
               ) AS geom
        FROM network_coverage_units u
        JOIN source_catalog usc ON usc.key = u.source_key
         AND usc.enabled AND usc.license_status = 'approved'
        JOIN pivoted p ON p.unit_id = u.id
        CROSS JOIN bounds
        WHERE u.active
          AND u.geom IS NOT NULL
          AND ST_Intersects(u.geom, bounds.geom4326)
        ORDER BY u.id
        LIMIT 2000
    )
    SELECT ST_AsMVT(features.*, 'network_coverage', 4096, 'geom') FROM features"#
);

// Wave 7 logical ASN presence layer: one point per ASN+city where the ASN's
// operator has an active gated IXP membership in a gated city. No BGP edges or
// physical routes are drawn. `prefix_count_kind` makes the basis explicit:
// 'OBSERVED' counts distinct active gated prefix rows, 'DECLARED' falls back to
// non-null operator PeeringDB metadata, and both properties are NULL when
// there is no prefix data (never fabricated as zero). `country_code` is the
// city/point country from the gated city row, not the ASN registration country.
const CURRENT_NETWORK_ASN_PRESENCE_SQL: &str = tile_sql!(
    r#"asn_base AS (
        SELECT a.id AS asn_id, a.asn, a.name,
               op.id AS operator_id,
               op.info_prefixes4::bigint AS info_prefixes4,
               op.info_prefixes6::bigint AS info_prefixes6
        FROM network_asns a
        JOIN source_catalog ac ON ac.key = a.source_key
         AND ac.enabled AND ac.license_status = 'approved'
        LEFT JOIN LATERAL (
            SELECT op.id, op.info_prefixes4, op.info_prefixes6
            FROM network_operators op
            JOIN source_catalog osc ON osc.key = op.source_key
             AND osc.enabled AND osc.license_status = 'approved'
            WHERE op.active
              AND (
                  op.id = a.operator_id
                  OR (a.operator_id IS NULL AND op.asn = a.asn)
              )
            ORDER BY CASE WHEN op.id = a.operator_id THEN 0 ELSE 1 END, op.id
            LIMIT 1
        ) op ON true
        WHERE a.active
    ),
    presence AS (
        SELECT b.asn_id, b.asn, b.name,
               c.id AS city_id, c.name AS city_name,
               count(DISTINCT ix.id)::bigint AS ixp_count
        FROM asn_base b
        JOIN network_ixp_members m ON m.operator_id = b.operator_id AND m.active
        JOIN source_catalog msc ON msc.key = m.source_key
         AND msc.enabled AND msc.license_status = 'approved'
        JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
        JOIN source_catalog isc ON isc.key = ix.source_key
         AND isc.enabled AND isc.license_status = 'approved'
        JOIN network_cities c ON c.id = ix.city_id AND c.active
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled AND csc.license_status = 'approved'
        WHERE b.operator_id IS NOT NULL
        GROUP BY b.asn_id, b.asn, b.name, c.id, c.name
    ),
    prefix_counts AS (
        SELECT b.asn_id, count(DISTINCT p.prefix)::bigint AS observed_prefixes
        FROM asn_base b
        JOIN network_prefixes p
          ON p.active
         AND (
             p.origin_asn_id = b.asn_id
             OR (p.origin_asn_id IS NULL AND p.origin_asn = b.asn)
         )
        JOIN source_catalog psc ON psc.key = p.source_key
         AND psc.enabled AND psc.license_status = 'approved'
        GROUP BY b.asn_id
    ),
    features AS (
        SELECT pr.asn, pr.name,
               c.country_code::text AS country_code,
               pr.city_id, pr.city_name, pr.ixp_count,
               CASE WHEN COALESCE(pc.observed_prefixes, 0) > 0
                    THEN pc.observed_prefixes
                    WHEN b.info_prefixes4 IS NOT NULL OR b.info_prefixes6 IS NOT NULL
                    THEN COALESCE(b.info_prefixes4, 0) + COALESCE(b.info_prefixes6, 0)
                    ELSE NULL::bigint
               END AS prefix_count,
               CASE WHEN COALESCE(pc.observed_prefixes, 0) > 0
                    THEN 'OBSERVED'::text
                    WHEN b.info_prefixes4 IS NOT NULL OR b.info_prefixes6 IS NOT NULL
                    THEN 'DECLARED'::text
                    ELSE NULL::text
               END AS prefix_count_kind,
               'CITY'::text AS location_precision,
               ST_AsMVTGeom(
                   ST_Transform(c.location::geometry, 3857),
                   bounds.geom, 4096, 64, true
               ) AS geom
        FROM presence pr
        JOIN asn_base b ON b.asn_id = pr.asn_id
        LEFT JOIN prefix_counts pc ON pc.asn_id = pr.asn_id
        JOIN network_cities c ON c.id = pr.city_id
        CROSS JOIN bounds
        WHERE ST_Intersects(c.location::geometry, bounds.geom4326)
        ORDER BY pr.asn, pr.city_id
        LIMIT 2000
    )
    SELECT ST_AsMVT(features.*, 'network_asn_presence', 4096, 'geom') FROM features"#
);

// Wave 7 outage event layer: source-gated active events mapped only when they
// resolve to a recognized city or IXP location. Events without a location are
// never geocoded or fabricated. Title HTML tags are stripped and bounded to
// 300 characters; source URLs and raw payloads are not exposed.
const CURRENT_NETWORK_OUTAGE_EVENTS_SQL: &str = tile_sql!(
    r#"events AS (
        SELECT ev.id AS event_id, ev.title, ev.scope,
               ev.country_code, ev.asn, ev.severity,
               ev.detected_at, ev.source_key, ev.city_id, ev.ixp_id
        FROM network_outage_events ev
        JOIN source_catalog esc ON esc.key = ev.source_key
         AND esc.enabled AND esc.license_status = 'approved'
        WHERE ev.active
    ),
    located AS (
        SELECT e.event_id, e.title, e.scope, e.country_code, e.asn,
               e.severity, e.detected_at, e.source_key,
               COALESCE(city_direct.location, ix.location, ix_city.location) AS location
        FROM events e
        LEFT JOIN network_cities city_direct
          ON city_direct.id = e.city_id
         AND city_direct.active
         AND EXISTS (
             SELECT 1 FROM source_catalog csc
             WHERE csc.key = city_direct.source_key
               AND csc.enabled AND csc.license_status = 'approved'
         )
        LEFT JOIN network_ixps ix
          ON ix.id = e.ixp_id
         AND ix.active
         AND EXISTS (
             SELECT 1 FROM source_catalog isc
             WHERE isc.key = ix.source_key
               AND isc.enabled AND isc.license_status = 'approved'
         )
        LEFT JOIN network_cities ix_city
          ON ix_city.id = ix.city_id
         AND ix_city.active
         AND EXISTS (
             SELECT 1 FROM source_catalog icsc
             WHERE icsc.key = ix_city.source_key
               AND icsc.enabled AND icsc.license_status = 'approved'
         )
    ),
    features AS (
        SELECT l.event_id,
               left(
                   btrim(regexp_replace(l.title, '<[^>]*>', '', 'g')),
                   300
               ) AS title,
               l.scope,
               l.country_code::text AS country_code,
               l.asn, l.severity,
               to_char(
                   l.detected_at AT TIME ZONE 'UTC',
                   'YYYY-MM-DD"T"HH24:MI:SS"Z"'
               ) AS detected_at,
               l.source_key,
               ST_AsMVTGeom(
                   ST_Transform(l.location::geometry, 3857),
                   bounds.geom, 4096, 64, true
               ) AS geom
        FROM located l
        CROSS JOIN bounds
        WHERE l.location IS NOT NULL
          AND ST_Intersects(l.location::geometry, bounds.geom4326)
        ORDER BY l.detected_at DESC, l.event_id DESC
        LIMIT 1000
    )
    SELECT ST_AsMVT(features.*, 'network_outage_events', 4096, 'geom') FROM features"#
);

fn current_network_cities_sql() -> String {
    let approx = approximate_clause("CITY", "c.id");
    tile_sql!(format!(
        "features AS ( \
                SELECT c.id AS city_id, c.name, \
                       c.country_code::text AS country_code, \
                       c.population, \
                       (SELECT count(*) \
                        FROM network_facilities f \
                        JOIN source_catalog fsc ON fsc.key = f.source_key \
                         AND fsc.enabled AND fsc.license_status = 'approved' \
                        WHERE f.city_id = c.id AND f.active)::bigint AS facility_count, \
                       (SELECT count(*) \
                        FROM network_ixps ix \
                        JOIN source_catalog isc ON isc.key = ix.source_key \
                         AND isc.enabled AND isc.license_status = 'approved' \
                        WHERE ix.city_id = c.id AND ix.active)::bigint AS ixp_count, \
                       (SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint \
                        FROM network_ixps ix \
                        JOIN source_catalog isc ON isc.key = ix.source_key \
                         AND isc.enabled AND isc.license_status = 'approved' \
                        JOIN network_ixp_members m ON m.ixp_id = ix.id AND m.active \
                        JOIN source_catalog msc ON msc.key = m.source_key \
                         AND msc.enabled AND msc.license_status = 'approved' \
                        WHERE ix.city_id = c.id AND ix.active) AS declared_ixp_speed_mbps, \
                       CASE WHEN {approx} THEN NULL::geometry ELSE ST_AsMVTGeom( \
                           ST_Transform(c.location::geometry, 3857), bounds.geom, 4096, 64, true \
                       ) END AS geom \
                FROM network_cities c \
                JOIN source_catalog sc ON sc.key = c.source_key \
                 AND sc.enabled AND sc.license_status = 'approved' \
                CROSS JOIN bounds \
                WHERE c.active \
                  AND {visible} \
                  AND ST_Intersects(c.location::geometry, bounds.geom4326) \
                  AND ( \
                      bounds.z >= 9 \
                      OR (bounds.z <= 5 AND COALESCE(c.population, 0) >= 300000) \
                      OR (bounds.z = 6 AND COALESCE(c.population, 0) >= 100000) \
                      OR (bounds.z = 7 AND COALESCE(c.population, 0) >= 30000) \
                      OR (bounds.z = 8 AND COALESCE(c.population, 0) >= 10000) \
                  ) \
                ORDER BY c.id \
                LIMIT 4000 \
            ) \
            SELECT ST_AsMVT(features.*, 'network_cities', 4096, 'geom') FROM features",
        visible = visible_clause("CITY", "c.id")
    ))
}

fn current_network_facilities_sql() -> String {
    let approx = approximate_clause("FACILITY", "f.id");
    let visible = visible_clause("FACILITY", "f.id");
    let city_resolved = resolved_target_sql("CITY", "f.city_id");
    let city_visible = visible_clause("CITY", "c.id");
    tile_sql!(format!(
        "features AS ( \
                SELECT f.id AS facility_id, f.name, f.city_id, \
                       COALESCE(c.name, CASE WHEN f.city_id IS NULL THEN f.city_name ELSE NULL END) AS city_name, \
                       f.country_code::text AS country_code, \
                       op.name AS operator_name, \
                       f.facility_type, f.status, \
                       CASE WHEN {approx} THEN \
                           CASE WHEN f.city_id IS NOT NULL \
                                     OR (f.city_name IS NOT NULL AND btrim(f.city_name) <> '') \
                                THEN 'CITY' ELSE 'UNKNOWN' END \
                           ELSE f.location_precision END AS location_precision, \
                       f.net_count, f.ix_count, f.carrier_count, \
                       agg.declared_ixp_speed_mbps, agg.declared_ixp_port_count, \
                       CASE WHEN {approx} THEN NULL::geometry ELSE ST_AsMVTGeom( \
                           ST_Transform(f.location::geometry, 3857), bounds.geom, 4096, 64, true \
                       ) END AS geom \
                FROM network_facilities f \
                JOIN source_catalog sc ON sc.key = f.source_key \
                 AND sc.enabled AND sc.license_status = 'approved' \
                LEFT JOIN LATERAL ( \
                    SELECT op.name \
                    FROM network_operators op \
                    JOIN source_catalog osc ON osc.key = op.source_key \
                     AND osc.enabled AND osc.license_status = 'approved' \
                    WHERE op.id = f.operator_id AND op.active \
                    LIMIT 1 \
                ) op ON true \
                LEFT JOIN LATERAL ( \
                    SELECT c.name \
                    FROM network_cities c \
                    JOIN source_catalog csc ON csc.key = c.source_key \
                     AND csc.enabled AND csc.license_status = 'approved' \
                    WHERE c.id = {city_resolved} AND c.active \
                      AND {city_visible} \
                    LIMIT 1 \
                ) c ON true \
                LEFT JOIN LATERAL ( \
                    SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint \
                             AS declared_ixp_speed_mbps, \
                           COALESCE(SUM(m.port_count), 0)::bigint \
                             AS declared_ixp_port_count \
                    FROM network_ixp_facilities ixf \
                    JOIN source_catalog ixfc ON ixfc.key = ixf.source_key \
                     AND ixfc.enabled AND ixfc.license_status = 'approved' \
                    JOIN network_ixps ix ON ix.id = ixf.ixp_id AND ix.active \
                    JOIN source_catalog isc ON isc.key = ix.source_key \
                     AND isc.enabled AND isc.license_status = 'approved' \
                    JOIN network_ixp_members m ON m.ixp_id = ix.id AND m.active \
                    JOIN source_catalog msc ON msc.key = m.source_key \
                     AND msc.enabled AND msc.license_status = 'approved' \
                    WHERE ixf.facility_id = f.id AND ixf.active \
                ) agg ON true \
                CROSS JOIN bounds \
                WHERE f.active \
                  AND {visible} \
                  AND f.location IS NOT NULL \
                  AND ST_Intersects(f.location::geometry, bounds.geom4326) \
                ORDER BY f.id \
                LIMIT 2000 \
            ) \
            SELECT ST_AsMVT(features.*, 'network_facilities', 4096, 'geom') FROM features",
        approx = approx,
        visible = visible,
        city_resolved = city_resolved,
        city_visible = city_visible
    ))
}

fn current_network_ixps_sql() -> String {
    let approx = approximate_clause("IXP", "i.id");
    let visible = visible_clause("IXP", "i.id");
    let city_resolved = resolved_target_sql("CITY", "i.city_id");
    let city_visible = visible_clause("CITY", "c.id");
    tile_sql!(format!(
        "features AS ( \
                SELECT i.id AS ixp_id, i.name, i.city_id, \
                       COALESCE(c.name, CASE WHEN i.city_id IS NULL THEN i.city_name ELSE NULL END) AS city_name, \
                       i.country_code::text AS country_code, \
                       op.name AS operator_name, i.status, \
                       CASE WHEN {approx} THEN \
                           CASE WHEN i.city_id IS NOT NULL \
                                     OR (i.city_name IS NOT NULL AND btrim(i.city_name) <> '') \
                                THEN 'CITY' ELSE 'UNKNOWN' END \
                           WHEN i.location IS NULL AND c.location IS NOT NULL \
                                THEN 'CITY' ELSE i.location_precision END AS location_precision, \
                       i.net_count, i.fac_count, \
                       agg.declared_speed_mbps, agg.operational_speed_mbps, \
                       agg.declared_port_count, agg.operational_port_count, \
                       agg.rs_peer_port_count, \
                       CASE WHEN {approx} THEN NULL::geometry ELSE ST_AsMVTGeom( \
                           ST_Transform( \
                               COALESCE(i.location, c.location)::geometry, 3857 \
                           ), \
                           bounds.geom, 4096, 64, true \
                       ) END AS geom \
                FROM network_ixps i \
                JOIN source_catalog sc ON sc.key = i.source_key \
                 AND sc.enabled AND sc.license_status = 'approved' \
                LEFT JOIN network_cities c ON c.id = {city_resolved} AND c.active \
                 AND {city_visible} \
                 AND EXISTS ( \
                     SELECT 1 FROM source_catalog cs \
                     WHERE cs.key = c.source_key \
                       AND cs.enabled AND cs.license_status = 'approved' \
                 ) \
                LEFT JOIN LATERAL ( \
                    SELECT op.name \
                    FROM network_operators op \
                    JOIN source_catalog osc ON osc.key = op.source_key \
                     AND osc.enabled AND osc.license_status = 'approved' \
                    WHERE op.id = i.operator_id AND op.active \
                    LIMIT 1 \
                ) op ON true \
                LEFT JOIN LATERAL ( \
                    SELECT COALESCE(SUM(m.declared_speed_mbps), 0)::bigint AS declared_speed_mbps, \
                           COALESCE(SUM(m.operational_speed_mbps), 0)::bigint AS operational_speed_mbps, \
                           COALESCE(SUM(m.port_count), 0)::bigint AS declared_port_count, \
                           COALESCE(SUM(m.operational_port_count), 0)::bigint AS operational_port_count, \
                           COALESCE(SUM(m.rs_peer_port_count), 0)::bigint AS rs_peer_port_count \
                    FROM network_ixp_members m \
                    JOIN source_catalog msc ON msc.key = m.source_key \
                     AND msc.enabled AND msc.license_status = 'approved' \
                    WHERE m.ixp_id = i.id AND m.active \
                ) agg ON true \
                CROSS JOIN bounds \
                WHERE i.active \
                  AND {visible} \
                  AND COALESCE(i.location, c.location) IS NOT NULL \
                  AND ST_Intersects( \
                      COALESCE(i.location, c.location)::geometry, bounds.geom4326 \
                  ) \
                ORDER BY i.id \
                LIMIT 1000 \
            ) \
            SELECT ST_AsMVT(features.*, 'network_ixps', 4096, 'geom') FROM features",
        approx = approx,
        visible = visible,
        city_resolved = city_resolved,
        city_visible = city_visible
    ))
}

fn current_network_routes_sql() -> String {
    let approx = approximate_clause("ROUTE", "r.id");
    let visible = visible_clause("ROUTE", "r.id");
    tile_sql!(format!(
        "features AS ( \
                SELECT r.id AS route_id, s.id AS segment_id, r.name, r.route_type, \
                       r.status, r.cross_border, s.is_approximate, s.geometry_kind, \
                       s.confidence, array_to_string(r.owners, '; ') AS owners, \
                       r.capacity_gbps, r.fiber_pairs, \
                       CASE WHEN {approx} THEN NULL::geometry ELSE ST_AsMVTGeom( \
                           ST_Transform( \
                               ST_SimplifyPreserveTopology( \
                                   s.geom, \
                                   CASE WHEN bounds.z <= 5 THEN 0.05::double precision \
                                        WHEN bounds.z <= 8 THEN 0.01::double precision \
                                        ELSE 0.002::double precision END \
                               ), \
                               3857 \
                           ), \
                           bounds.geom, 4096, 64, true \
                       ) END AS geom \
                FROM network_route_segments s \
                JOIN network_routes r ON r.id = s.route_id AND r.active \
                JOIN source_catalog sc ON sc.key = r.source_key \
                 AND sc.enabled AND sc.license_status = 'approved' \
                JOIN source_catalog ssc ON ssc.key = s.source_key \
                 AND ssc.enabled AND ssc.license_status = 'approved' \
                CROSS JOIN bounds \
                WHERE s.active \
                  AND {visible} \
                  AND ST_Intersects(s.geom, bounds.geom4326) \
                ORDER BY r.id, s.id \
                LIMIT 5000 \
            ) \
            SELECT ST_AsMVT(features.*, 'network_routes', 4096, 'geom') FROM features",
        approx = approx,
        visible = visible
    ))
}

fn current_network_landing_points_sql() -> String {
    let approx = approximate_clause("LANDING", "lp.id");
    let visible = visible_clause("LANDING", "lp.id");
    tile_sql!(format!(
        "features AS ( \
                SELECT lp.id AS landing_id, lp.name, lp.scope, \
                       lp.country_code::text AS country_code, \
                       lp.external_country_code::text AS external_country_code, \
                       lp.city_name, \
                       CASE WHEN {approx} THEN \
                           CASE WHEN lp.city_id IS NOT NULL \
                                     OR (lp.city_name IS NOT NULL AND btrim(lp.city_name) <> '') \
                                THEN 'CITY' ELSE 'UNKNOWN' END \
                           ELSE lp.location_precision END AS location_precision, \
                       lp.status, \
                       CASE WHEN {approx} THEN NULL::geometry ELSE ST_AsMVTGeom( \
                           ST_Transform(lp.location::geometry, 3857), \
                           bounds.geom, 4096, 64, true \
                       ) END AS geom \
                FROM network_landing_points lp \
                JOIN source_catalog sc ON sc.key = lp.source_key \
                 AND sc.enabled AND sc.license_status = 'approved' \
                CROSS JOIN bounds \
                WHERE lp.active \
                  AND {visible} \
                  AND lp.location IS NOT NULL \
                  AND ST_Intersects(lp.location::geometry, bounds.geom4326) \
                ORDER BY lp.id \
                LIMIT 2000 \
            ) \
            SELECT ST_AsMVT(features.*, 'network_landing_points', 4096, 'geom') FROM features",
        approx = approx,
        visible = visible
    ))
}

fn current_network_performance_sql() -> String {
    let approx = approximate_clause("CITY", "c.id");
    let visible = visible_clause("CITY", "c.id");
    let ixp_visible = visible_clause("IXP", "ix.id");
    tile_sql!(format!(
        r#"declared_rows AS (
        SELECT ix.city_id,
               ix.source_key AS ixp_source_key,
               m.source_key AS member_source_key,
               m.declared_speed_mbps, m.port_count
        FROM network_ixps ix
        JOIN source_catalog isc ON isc.key = ix.source_key
         AND isc.enabled AND isc.license_status = 'approved'
        JOIN network_ixp_members m ON m.ixp_id = ix.id AND m.active
        JOIN source_catalog msc ON msc.key = m.source_key
         AND msc.enabled AND msc.license_status = 'approved'
        WHERE ix.active AND ix.city_id IS NOT NULL
          AND {ixp_visible}
    ),
    declared_totals AS (
        SELECT city_id,
               SUM(declared_speed_mbps)::bigint AS declared_ixp_speed_mbps,
               SUM(port_count)::bigint AS declared_ixp_port_count,
               array_agg(DISTINCT ixp_source_key) AS ixp_source_keys,
               array_agg(DISTINCT member_source_key) AS member_source_keys
        FROM declared_rows
        GROUP BY city_id
    ),
    declared AS (
        SELECT city_id, declared_ixp_speed_mbps, declared_ixp_port_count,
               (
                   SELECT string_agg(DISTINCT sources.src, ',' ORDER BY sources.src)
                   FROM unnest(ixp_source_keys || member_source_keys) AS sources(src)
               ) AS source_keys
        FROM declared_totals
    ),
    measured_candidates AS (
        SELECT p.city_id, p.period_end, p.median_download_mbps,
               p.median_upload_mbps, p.median_latency_ms, p.sample_count,
               p.source_key
        FROM network_performance_samples p
        JOIN source_catalog psc ON psc.key = p.source_key
         AND psc.enabled AND psc.license_status = 'approved'
        WHERE p.active
          AND p.city_id IS NOT NULL
          AND p.source_key IN ('MLAB_NDT', 'OOKLA_OPEN')
    ),
    measured_latest AS (
        SELECT city_id, MAX(period_end) AS period_end
        FROM measured_candidates
        GROUP BY city_id
    ),
    measured AS (
        SELECT p.city_id,
               ROUND(
                   SUM(p.median_download_mbps * p.sample_count)
                   / NULLIF(SUM(CASE WHEN p.median_download_mbps IS NOT NULL
                                     THEN p.sample_count ELSE 0 END), 0),
                   3
               )::numeric(12, 3) AS measured_median_download_mbps,
               ROUND(
                   SUM(p.median_upload_mbps * p.sample_count)
                   / NULLIF(SUM(CASE WHEN p.median_upload_mbps IS NOT NULL
                                     THEN p.sample_count ELSE 0 END), 0),
                   3
               )::numeric(12, 3) AS measured_median_upload_mbps,
               ROUND(
                   SUM(p.median_latency_ms * p.sample_count)
                   / NULLIF(SUM(CASE WHEN p.median_latency_ms IS NOT NULL
                                     THEN p.sample_count ELSE 0 END), 0),
                   3
               )::numeric(12, 3) AS measured_median_latency_ms,
               SUM(p.sample_count)::bigint AS measured_sample_count,
               MAX(p.period_end) AS measured_period_end,
               string_agg(DISTINCT p.source_key, ',' ORDER BY p.source_key) AS source_keys
        FROM measured_candidates p
        JOIN measured_latest l
          ON l.city_id = p.city_id AND l.period_end = p.period_end
        GROUP BY p.city_id
    ),
    features AS (
        SELECT c.id AS city_id, c.name,
               c.country_code::text AS country_code,
               d.declared_ixp_speed_mbps, d.declared_ixp_port_count,
               m.measured_median_download_mbps,
               m.measured_median_upload_mbps,
               m.measured_median_latency_ms,
               m.measured_sample_count,
               to_char(m.measured_period_end, 'YYYY-MM-DD') AS measured_period_end,
               (
                   SELECT string_agg(DISTINCT sources.src, ',' ORDER BY sources.src)
                   FROM unnest(
                       string_to_array(
                           concat_ws(',', d.source_keys, m.source_keys), ','
                       )
                   ) AS sources(src)
               ) AS source_keys,
               CASE WHEN {approx} THEN NULL::geometry ELSE ST_AsMVTGeom(
                   ST_Transform(c.location::geometry, 3857),
                   bounds.geom, 4096, 64, true
               ) END AS geom
        FROM network_cities c
        JOIN source_catalog sc ON sc.key = c.source_key
         AND sc.enabled AND sc.license_status = 'approved'
        LEFT JOIN declared d ON d.city_id = c.id
        LEFT JOIN measured m ON m.city_id = c.id
        CROSS JOIN bounds
        WHERE c.active
          AND {visible}
          AND (d.city_id IS NOT NULL OR m.city_id IS NOT NULL)
          AND ST_Intersects(c.location::geometry, bounds.geom4326)
        ORDER BY c.id
        LIMIT 2000
    )
    SELECT ST_AsMVT(features.*, 'network_performance', 4096, 'geom') FROM features"#,
        approx = approx,
        visible = visible,
        ixp_visible = ixp_visible
    ))
}

fn current_network_asn_presence_sql() -> String {
    let asn_visible = visible_clause("ASN", "a.id");
    let op_visible = visible_clause("OPERATOR", "op.id");
    let city_visible = visible_clause("CITY", "c.id");
    let city_approx = approximate_clause("CITY", "c.id");
    let ixp_visible = visible_clause("IXP", "ix.id");
    tile_sql!(format!(
        r#"asn_base AS (
        SELECT a.id AS asn_id, a.asn, a.name,
               op.id AS operator_id,
               op.info_prefixes4::bigint AS info_prefixes4,
               op.info_prefixes6::bigint AS info_prefixes6
        FROM network_asns a
        JOIN source_catalog ac ON ac.key = a.source_key
         AND ac.enabled AND ac.license_status = 'approved'
        LEFT JOIN LATERAL (
            SELECT op.id, op.info_prefixes4, op.info_prefixes6
            FROM network_operators op
            JOIN source_catalog osc ON osc.key = op.source_key
             AND osc.enabled AND osc.license_status = 'approved'
            WHERE op.active
              AND {op_visible}
              AND (
                  op.id = a.operator_id
                  OR (a.operator_id IS NULL AND op.asn = a.asn)
              )
            ORDER BY CASE WHEN op.id = a.operator_id THEN 0 ELSE 1 END, op.id
            LIMIT 1
        ) op ON true
        WHERE a.active
          AND {asn_visible}
    ),
    presence AS (
        SELECT b.asn_id, b.asn, b.name,
               c.id AS city_id, c.name AS city_name,
               count(DISTINCT ix.id)::bigint AS ixp_count
        FROM asn_base b
        JOIN network_ixp_members m ON m.operator_id = b.operator_id AND m.active
        JOIN source_catalog msc ON msc.key = m.source_key
         AND msc.enabled AND msc.license_status = 'approved'
        JOIN network_ixps ix ON ix.id = m.ixp_id AND ix.active
        JOIN source_catalog isc ON isc.key = ix.source_key
         AND isc.enabled AND isc.license_status = 'approved'
        JOIN network_cities c ON c.id = ix.city_id AND c.active
        JOIN source_catalog csc ON csc.key = c.source_key
         AND csc.enabled AND csc.license_status = 'approved'
        WHERE b.operator_id IS NOT NULL
          AND {city_visible}
          AND {ixp_visible}
        GROUP BY b.asn_id, b.asn, b.name, c.id, c.name
    ),
    prefix_counts AS (
        SELECT b.asn_id, count(DISTINCT p.prefix)::bigint AS observed_prefixes
        FROM asn_base b
        JOIN network_prefixes p
          ON p.active
         AND (
             p.origin_asn_id = b.asn_id
             OR (p.origin_asn_id IS NULL AND p.origin_asn = b.asn)
         )
        JOIN source_catalog psc ON psc.key = p.source_key
         AND psc.enabled AND psc.license_status = 'approved'
        GROUP BY b.asn_id
    ),
    features AS (
        SELECT pr.asn, pr.name,
               c.country_code::text AS country_code,
               pr.city_id, pr.city_name, pr.ixp_count,
               CASE WHEN COALESCE(pc.observed_prefixes, 0) > 0
                    THEN pc.observed_prefixes
                    WHEN b.info_prefixes4 IS NOT NULL OR b.info_prefixes6 IS NOT NULL
                    THEN COALESCE(b.info_prefixes4, 0) + COALESCE(b.info_prefixes6, 0)
                    ELSE NULL::bigint
               END AS prefix_count,
               CASE WHEN COALESCE(pc.observed_prefixes, 0) > 0
                    THEN 'OBSERVED'::text
                    WHEN b.info_prefixes4 IS NOT NULL OR b.info_prefixes6 IS NOT NULL
                    THEN 'DECLARED'::text
                    ELSE NULL::text
               END AS prefix_count_kind,
               'CITY'::text AS location_precision,
               CASE WHEN {city_approx} THEN NULL::geometry ELSE ST_AsMVTGeom(
                   ST_Transform(c.location::geometry, 3857),
                   bounds.geom, 4096, 64, true
               ) END AS geom
        FROM presence pr
        JOIN asn_base b ON b.asn_id = pr.asn_id
        LEFT JOIN prefix_counts pc ON pc.asn_id = pr.asn_id
        JOIN network_cities c ON c.id = pr.city_id
        CROSS JOIN bounds
        WHERE ST_Intersects(c.location::geometry, bounds.geom4326)
        ORDER BY pr.asn, pr.city_id
        LIMIT 2000
    )
    SELECT ST_AsMVT(features.*, 'network_asn_presence', 4096, 'geom') FROM features"#,
        op_visible = op_visible,
        asn_visible = asn_visible,
        city_visible = city_visible,
        city_approx = city_approx,
        ixp_visible = ixp_visible
    ))
}

fn query_error(layer: TileLayer, error: sqlx::Error) -> ApiError {
    tracing::error!(%error, layer = %layer, "tile query failed");
    ApiError::internal("map data unavailable")
}
