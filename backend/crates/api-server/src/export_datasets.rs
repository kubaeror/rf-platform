//! Universal dataset export manifest and dispatcher.
//!
//! The manifest advertises a closed allowlist of resources. Each resource has
//! an explicit safe projection (no `raw`, no contacts/PII), existing list
//! filters, source gates, deterministic CSV columns, and optional point
//! geometry rendered through [`crate::export`]. BTS is listed as unavailable
//! until the legal BTS-D08 decision.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::PgPool;

use crate::db::amateur::{self, AmateurNodeFilters};
use crate::db::analytics::{self, CoverageFilters, RegionFilter};
use crate::db::aprs::{self, APRS_PACKET_TYPES, AprsFilters};
use crate::db::broadcast::{self, BroadcastService, BroadcastSiteFilters};
use crate::db::environment::{self, AirQualityStationFilters};
use crate::db::exports::{self, RepeaterExportFilters, StationExportFilters};
use crate::db::external::{
    self, EQUIPMENT_SOURCE, EquipmentFilters, ExternalOperatorFilters, NUMBERING_CATEGORIES,
    NumberingPlanFilters, OPERATOR_STATUSES, TELECOM_OPERATORS_SOURCE,
};
use crate::db::infra::{self, ProbeFilters, ProbeStatus};
use crate::db::live::{self, SondeFilters, WebSdrFilters};
use crate::db::maritime::{self, FeatureFilters, MaritimeGroup};
use crate::db::mesh::{self, MESH_ROLES, MeshFilters};
use crate::db::satellites::{self, SATELLITE_DIRECTIONS, SATELLITE_STATUSES, SatelliteFilters};
use crate::db::stations::Pagination;
use crate::error::ApiError;
use crate::export::{
    self, ExportFormat, PointExportRow, REPEATER_EXPORT_COLUMNS, STATION_EXPORT_COLUMNS, csv_field,
};
use crate::models::{ExportManifestResponse, ExportParam, ExportResource};
use crate::routes::exports::parse_frequencies;
use crate::routes::live::parse_bbox;
use crate::routes::stations::parse_as_of;

/// Hard dataset row cap shared by the manifest and endpoint validation.
pub const MAX_ROWS: i64 = 5000;
/// Default dataset row cap when `limit` is omitted.
pub const DEFAULT_ROWS: i64 = 1000;

/// Legal reason BTS is deliberately not exportable.
pub const BTS_UNAVAILABLE_REASON: &str = "Eksport plikowy BTS jest wstrzymany do czasu prawnej decyzji BTS-D08 (licencja CC BY-SA 4.0 i zasada izolacji surowych źródeł).";

/// One manifest parameter kind.
#[derive(Debug, Clone, Copy)]
pub struct ParamSpec {
    pub name: &'static str,
    pub kind: &'static str,
    pub required: bool,
    pub values: &'static [&'static str],
}

/// One allowlisted resource metadata row.
#[derive(Debug, Clone, Copy)]
pub struct ResourceSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub geometry: bool,
    pub available: bool,
    pub unavailable_reason: &'static str,
    pub license: &'static str,
    pub attribution: &'static str,
    pub params: &'static [ParamSpec],
}

const P_LIMIT: ParamSpec = ParamSpec {
    name: "limit",
    kind: "number",
    required: false,
    values: &[],
};
const P_BBOX: ParamSpec = ParamSpec {
    name: "bbox",
    kind: "bbox",
    required: false,
    values: &[],
};
const P_Q: ParamSpec = ParamSpec {
    name: "q",
    kind: "string",
    required: false,
    values: &[],
};
const P_LICENSE_ATTRIBUTION_COLUMNS: &[&str] = &["license", "attribution"];

const STATIONS_PARAMS: &[ParamSpec] = &[
    P_BBOX,
    P_Q,
    ParamSpec {
        name: "kind",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "status",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "source_type",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "freq_min_hz",
        kind: "number",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "freq_max_hz",
        kind: "number",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "as_of",
        kind: "date",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const LIVE_REPEATER_PARAMS: &[ParamSpec] = &[
    P_BBOX,
    P_Q,
    ParamSpec {
        name: "source_type",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "status",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const LIVE_SONDE_PARAMS: &[ParamSpec] = &[
    P_BBOX,
    P_Q,
    ParamSpec {
        name: "status",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const LIVE_APRS_PARAMS: &[ParamSpec] = &[
    P_BBOX,
    P_Q,
    ParamSpec {
        name: "packet_type",
        kind: "enum",
        required: false,
        values: &APRS_PACKET_TYPES,
    },
    ParamSpec {
        name: "since",
        kind: "number",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const LIVE_MESH_PARAMS: &[ParamSpec] = &[
    P_BBOX,
    P_Q,
    ParamSpec {
        name: "source",
        kind: "enum",
        required: false,
        values: &["MESHTASTIC", "MESHCORE"],
    },
    ParamSpec {
        name: "role",
        kind: "enum",
        required: false,
        values: &MESH_ROLES,
    },
    ParamSpec {
        name: "status",
        kind: "enum",
        required: false,
        values: &MESH_ROLES,
    },
    P_LIMIT,
];

const WEB_SDR_PARAMS: &[ParamSpec] = &[
    P_BBOX,
    ParamSpec {
        name: "status",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "sdr_type",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const OPERATOR_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "source",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "status",
        kind: "enum",
        required: false,
        values: &OPERATOR_STATUSES,
    },
    P_Q,
    ParamSpec {
        name: "nip",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const EQUIPMENT_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "source",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "status",
        kind: "string",
        required: false,
        values: &[],
    },
    P_Q,
    P_LIMIT,
];

const NUMBERING_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "category",
        kind: "enum",
        required: false,
        values: &NUMBERING_CATEGORIES,
    },
    ParamSpec {
        name: "provider",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "zone",
        kind: "string",
        required: false,
        values: &[],
    },
    P_Q,
    P_LIMIT,
];

const BROADCAST_SITE_PARAMS: &[ParamSpec] = &[
    P_Q,
    P_BBOX,
    ParamSpec {
        name: "voivodeship",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "network",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const AIR_QUALITY_PARAMS: &[ParamSpec] = &[
    P_Q,
    P_BBOX,
    ParamSpec {
        name: "aqi",
        kind: "number",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const AMATEUR_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "network",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "mode",
        kind: "string",
        required: false,
        values: &[],
    },
    P_BBOX,
    P_Q,
    ParamSpec {
        name: "status",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "country",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const MARITIME_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "type",
        kind: "enum",
        required: false,
        values: &[
            "wreck",
            "restricted_zone",
            "traffic_route",
            "cable_pipeline",
            "safety_zone",
            "wind_farm",
            "investment_permit",
        ],
    },
    P_Q,
    P_BBOX,
    ParamSpec {
        name: "status",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const ATLAS_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "status",
        kind: "enum",
        required: false,
        values: &[
            "connected",
            "disconnected",
            "abandoned",
            "never_connected",
            "written_off",
            "all",
        ],
    },
    ParamSpec {
        name: "country",
        kind: "string",
        required: false,
        values: &[],
    },
    P_BBOX,
    P_Q,
    P_LIMIT,
];

const SATELLITE_PARAMS: &[ParamSpec] = &[
    P_Q,
    ParamSpec {
        name: "category",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "status",
        kind: "enum",
        required: false,
        values: &SATELLITE_STATUSES,
    },
    ParamSpec {
        name: "norad_id",
        kind: "number",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "freq_hz",
        kind: "number",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "freq_min_hz",
        kind: "number",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "freq_max_hz",
        kind: "number",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "direction",
        kind: "enum",
        required: false,
        values: &SATELLITE_DIRECTIONS,
    },
    ParamSpec {
        name: "mode",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "has_transponders",
        kind: "enum",
        required: false,
        values: &["true", "false"],
    },
    P_LIMIT,
];

const COVERAGE_PARAMS: &[ParamSpec] = &[
    ParamSpec {
        name: "band",
        kind: "enum",
        required: false,
        values: &analytics::BANDS,
    },
    ParamSpec {
        name: "region",
        kind: "enum",
        required: false,
        values: &[
            "02", "04", "06", "08", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28",
            "30", "32", "none",
        ],
    },
    ParamSpec {
        name: "operator",
        kind: "string",
        required: false,
        values: &[],
    },
    ParamSpec {
        name: "source",
        kind: "string",
        required: false,
        values: &[],
    },
    P_LIMIT,
];

const EMPTY_PARAMS: &[ParamSpec] = &[];

const SOURCE_LEASE: &str = "CC BY 4.0";
const SOURCE_ATTRIBUTION: &str = "Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.";
const DAB_ATTRIBUTION: &str = "Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.";
const DVB_ATTRIBUTION: &str = "Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.";

pub const RESOURCES: &[ResourceSpec] = &[
    ResourceSpec {
        key: "stations",
        label: "Stacje UKE",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: SOURCE_LEASE,
        attribution: SOURCE_ATTRIBUTION,
        params: STATIONS_PARAMS,
    },
    ResourceSpec {
        key: "live-repeaters",
        label: "Przemienniki (live)",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "BrandMeister / FM Poland public data",
        attribution: "Dane: BrandMeister (https://brandmeister.network/); FM Poland (https://fm-poland.pl/)",
        params: LIVE_REPEATER_PARAMS,
    },
    ResourceSpec {
        key: "live-sondes",
        label: "Sondy meteo (live)",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "SondeHub public data",
        attribution: "Dane: SondeHub (https://sondehub.org/)",
        params: LIVE_SONDE_PARAMS,
    },
    ResourceSpec {
        key: "live-aprs",
        label: "APRS (live)",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "Amateur radio / APRS-IS",
        attribution: "APRS-IS / T2POLAND",
        params: LIVE_APRS_PARAMS,
    },
    ResourceSpec {
        key: "live-mesh",
        label: "Węzły mesh (live)",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "Public MQTT metadata (MeshMap.net / MeshCore Map)",
        attribution: "Meshtastic MQTT via MeshMap.net (https://meshmap.net/); MeshCore Map (https://map.meshcore.io/)",
        params: LIVE_MESH_PARAMS,
    },
    ResourceSpec {
        key: "web-sdrs",
        label: "Odbiorniki WebSDR",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "Receiver metadata; directory reuse requires permission",
        attribution: "WebSDR.org / PA3FWM / KiwiSDR / receiver operator",
        params: WEB_SDR_PARAMS,
    },
    ResourceSpec {
        key: "open-data/operators",
        label: "Operatorzy telekomunikacyjni",
        geometry: false,
        available: true,
        unavailable_reason: "",
        license: "CC0 1.0",
        attribution: "Urząd Komunikacji Elektronicznej",
        params: OPERATOR_PARAMS,
    },
    ResourceSpec {
        key: "open-data/equipment",
        label: "Rejestr urządzeń radiowych",
        geometry: false,
        available: true,
        unavailable_reason: "",
        license: "CC BY 4.0",
        attribution: "Urząd Komunikacji Elektronicznej",
        params: EQUIPMENT_PARAMS,
    },
    ResourceSpec {
        key: "open-data/numbering",
        label: "Plany numeracji UKE",
        geometry: false,
        available: true,
        unavailable_reason: "",
        license: "CC0 1.0",
        attribution: "Urząd Komunikacji Elektronicznej",
        params: NUMBERING_PARAMS,
    },
    ResourceSpec {
        key: "open-data/dab",
        label: "Radiofonia DAB+",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "CC BY 4.0",
        attribution: DAB_ATTRIBUTION,
        params: BROADCAST_SITE_PARAMS,
    },
    ResourceSpec {
        key: "open-data/dvb",
        label: "Telewizja DVB-T",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "CC BY 4.0",
        attribution: DVB_ATTRIBUTION,
        params: BROADCAST_SITE_PARAMS,
    },
    ResourceSpec {
        key: "open-data/air-quality",
        label: "Jakość powietrza GIOŚ",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "CC BY 4.0",
        attribution: "Źródło danych: GIOŚ - EKOINFONET",
        params: AIR_QUALITY_PARAMS,
    },
    ResourceSpec {
        key: "open-data/amateur",
        label: "Sieci amatorskie",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "Zależna od sieci (PZK / AllStarLink / BrandMeister / M17)",
        attribution: "Dane: przemienniki.net / PZK; AllStarLink (CC BY-SA 4.0); BrandMeister; M17 Project / DVRef",
        params: AMATEUR_PARAMS,
    },
    ResourceSpec {
        key: "open-data/maritime",
        label: "Dane morskie (SIPAM)",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "CC BY 3.0 PL",
        attribution: "Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)",
        params: MARITIME_PARAMS,
    },
    ResourceSpec {
        key: "open-data/atlas",
        label: "Sondy RIPE Atlas",
        geometry: true,
        available: true,
        unavailable_reason: "",
        license: "RIPE Atlas Service Terms v3.5",
        attribution: "RIPE Atlas, RIPE NCC",
        params: ATLAS_PARAMS,
    },
    ResourceSpec {
        key: "satellites",
        label: "Katalog satelitów",
        geometry: false,
        available: true,
        unavailable_reason: "",
        license: "CelesTrak GP usage policy / SatNOGS DB CC BY-SA 4.0",
        attribution: "CelesTrak / Dr. T.S. Kelso; SatNOGS DB contributors / Libre Space Foundation",
        params: SATELLITE_PARAMS,
    },
    ResourceSpec {
        key: "analytics/coverage",
        label: "Pokrycie (analityka)",
        geometry: false,
        available: true,
        unavailable_reason: "",
        license: SOURCE_LEASE,
        attribution: SOURCE_ATTRIBUTION,
        params: COVERAGE_PARAMS,
    },
    ResourceSpec {
        key: "bts",
        label: "Stacje bazowe BTS",
        geometry: false,
        available: false,
        unavailable_reason: BTS_UNAVAILABLE_REASON,
        license: "",
        attribution: "",
        params: EMPTY_PARAMS,
    },
];

const POINT_FORMATS: &[&str] = &["json", "csv", "geojson", "kml", "gpx"];
const TABULAR_FORMATS: &[&str] = &["json", "csv"];

/// Discover a resource spec by its manifest key.
pub fn find_resource(key: &str) -> Option<&'static ResourceSpec> {
    RESOURCES.iter().find(|resource| resource.key == key)
}

/// Formats advertised for one resource.
pub fn formats_for(resource: &ResourceSpec) -> Vec<&'static str> {
    if !resource.available {
        Vec::new()
    } else if resource.geometry {
        POINT_FORMATS.to_vec()
    } else {
        TABULAR_FORMATS.to_vec()
    }
}

/// Build the manifest response for the current instant.
pub fn manifest(now: DateTime<Utc>) -> ExportManifestResponse {
    ExportManifestResponse {
        generated_at: now,
        resources: RESOURCES
            .iter()
            .map(|resource| ExportResource {
                key: resource.key.to_string(),
                label: resource.label.to_string(),
                formats: formats_for(resource)
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                max_rows: MAX_ROWS,
                default_rows: DEFAULT_ROWS,
                params: resource
                    .params
                    .iter()
                    .map(|param| ExportParam {
                        name: param.name.to_string(),
                        kind: param.kind.to_string(),
                        required: param.required,
                        values: param
                            .values
                            .iter()
                            .map(|value| (*value).to_string())
                            .collect(),
                    })
                    .collect(),
                geometry: resource.geometry,
                license: (!resource.license.is_empty()).then(|| resource.license.to_string()),
                attribution: (!resource.attribution.is_empty())
                    .then(|| resource.attribution.to_string()),
                available: resource.available,
                unavailable_reason: (!resource.unavailable_reason.is_empty())
                    .then(|| resource.unavailable_reason.to_string()),
            })
            .collect(),
    }
}

/// Formats served by the universal dataset endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatasetFormat {
    Json,
    Csv,
    GeoJson,
    Kml,
    Gpx,
}

impl DatasetFormat {
    fn from_query(value: &str) -> Option<Self> {
        match value.trim() {
            "json" => Some(Self::Json),
            "csv" => Some(Self::Csv),
            "geojson" => Some(Self::GeoJson),
            "kml" => Some(Self::Kml),
            "gpx" => Some(Self::Gpx),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Csv => "csv",
            Self::GeoJson => "geojson",
            Self::Kml => "kml",
            Self::Gpx => "gpx",
        }
    }

    fn content_type(self) -> &'static str {
        match self {
            Self::Json => "application/json",
            Self::Csv => "text/csv; charset=utf-8",
            Self::GeoJson => ExportFormat::GeoJson.content_type(),
            Self::Kml => ExportFormat::Kml.content_type(),
            Self::Gpx => ExportFormat::Gpx.content_type(),
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Csv => ExportFormat::Csv.extension(),
            Self::GeoJson => ExportFormat::GeoJson.extension(),
            Self::Kml => ExportFormat::Kml.extension(),
            Self::Gpx => ExportFormat::Gpx.extension(),
        }
    }

    fn point_format(self) -> Option<ExportFormat> {
        match self {
            Self::Json => None,
            Self::Csv => Some(ExportFormat::Csv),
            Self::GeoJson => Some(ExportFormat::GeoJson),
            Self::Kml => Some(ExportFormat::Kml),
            Self::Gpx => Some(ExportFormat::Gpx),
        }
    }
}

/// A rendered download ready for response headers.
pub struct DatasetDownload {
    pub content_type: String,
    pub filename: String,
    pub body: String,
}

enum DatasetPayload {
    Points {
        columns: Vec<&'static str>,
        rows: Vec<PointExportRow>,
    },
    Tabular {
        columns: Vec<&'static str>,
        rows: Vec<Vec<Value>>,
    },
}

struct DatasetResult {
    payload: DatasetPayload,
    truncated: bool,
    gated: bool,
    filename_date: Option<NaiveDate>,
}

impl DatasetResult {
    fn points(
        columns: Vec<&'static str>,
        rows: Vec<PointExportRow>,
        truncated: bool,
        gated: bool,
        filename_date: Option<NaiveDate>,
    ) -> Self {
        Self {
            payload: DatasetPayload::Points { columns, rows },
            truncated,
            gated,
            filename_date,
        }
    }

    fn tabular(
        columns: Vec<&'static str>,
        rows: Vec<Vec<Value>>,
        truncated: bool,
        gated: bool,
        filename_date: Option<NaiveDate>,
    ) -> Self {
        Self {
            payload: DatasetPayload::Tabular { columns, rows },
            truncated,
            gated,
            filename_date,
        }
    }
}

/// Fetch, validate, and render a dataset download.
pub async fn download_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    now: DateTime<Utc>,
) -> Result<DatasetDownload, ApiError> {
    let resource_key = query
        .get("resource")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApiError::bad_request_with_code(
                "unknown_export_resource",
                "resource is required and must be allowlisted",
            )
        })?;
    let spec = find_resource(resource_key).ok_or_else(|| {
        ApiError::bad_request_with_code("unknown_export_resource", "unknown export resource")
    })?;
    if !spec.available {
        return Err(ApiError::conflict_with_code(
            "export_unavailable",
            spec.unavailable_reason,
        ));
    }

    let format_raw = query
        .get("format")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("json");
    let format = DatasetFormat::from_query(format_raw).ok_or_else(|| {
        ApiError::bad_request("format must be one of json, csv, geojson, kml, gpx")
    })?;
    if !formats_for(spec).contains(&format.name()) {
        return Err(ApiError::bad_request(
            "format is not supported for this resource",
        ));
    }

    let allowed: Vec<&str> = spec.params.iter().map(|param| param.name).collect();
    for key in query.keys() {
        let key = key.as_str();
        if key == "resource" || key == "format" || allowed.contains(&key) {
            continue;
        }
        if key == "as_of" {
            return Err(ApiError::bad_request(
                "as_of is not supported for this resource",
            ));
        }
        return Err(ApiError::bad_request(format!(
            "unknown query parameter: {key}"
        )));
    }

    let limit = parse_limit(query.get("limit"))?;
    let fetch_limit = limit + 1;

    let result = dispatch(pool, spec, query, limit, fetch_limit).await?;
    let row_count = match &result.payload {
        DatasetPayload::Points { rows, .. } => rows.len(),
        DatasetPayload::Tabular { rows, .. } => rows.len(),
    };
    let truncated = result.truncated;
    let filename_date = result.filename_date.unwrap_or_else(|| now.date_naive());
    let filename = format!(
        "rf-{}-{}.{}",
        spec.key.replace('/', "-"),
        filename_date.format("%Y%m%d"),
        format.extension()
    );

    let body = match result.payload {
        DatasetPayload::Points { columns, rows } => match format {
            DatasetFormat::Json => {
                let items: Vec<Value> = rows
                    .iter()
                    .map(|row| {
                        let mut object = Map::new();
                        for (key, value) in &row.properties {
                            object.insert((*key).to_string(), Value::String(value.clone()));
                        }
                        Value::Object(object)
                    })
                    .collect();
                json_body(spec, now, row_count, limit, truncated, result.gated, items)?
            }
            _ => {
                let point_format = format
                    .point_format()
                    .ok_or_else(|| ApiError::internal("export rendering failed"))?;
                export::render_points_with_columns(point_format, &rows, &columns)?.1
            }
        },
        DatasetPayload::Tabular { columns, rows } => match format {
            DatasetFormat::Json => {
                let items: Vec<Value> = rows
                    .iter()
                    .map(|row| {
                        let mut object = Map::new();
                        for (column, value) in columns.iter().zip(row.iter()) {
                            object.insert((*column).to_string(), value.clone());
                        }
                        Value::Object(object)
                    })
                    .collect();
                json_body(spec, now, row_count, limit, truncated, result.gated, items)?
            }
            DatasetFormat::Csv => render_tabular_csv(&columns, &rows),
            _ => {
                return Err(ApiError::bad_request(
                    "format is not supported for this resource",
                ));
            }
        },
    };

    Ok(DatasetDownload {
        content_type: format.content_type().to_string(),
        filename,
        body,
    })
}

fn json_body(
    spec: &ResourceSpec,
    generated_at: DateTime<Utc>,
    row_count: usize,
    limit: i64,
    truncated: bool,
    gated: bool,
    items: Vec<Value>,
) -> Result<String, ApiError> {
    let document = json!({
        "resource": spec.key,
        "generated_at": generated_at,
        "row_count": row_count as i64,
        "limit": limit,
        "truncated": truncated,
        "license": (!spec.license.is_empty()).then_some(spec.license),
        "attribution": (!spec.attribution.is_empty()).then_some(spec.attribution),
        "gated": gated,
        "items": items,
    });
    serde_json::to_string(&document).map_err(|error| {
        tracing::error!(%error, "dataset export JSON rendering failed");
        ApiError::internal("export rendering failed")
    })
}

fn render_tabular_csv(columns: &[&str], rows: &[Vec<Value>]) -> String {
    let mut output = String::new();
    output.push_str(
        &columns
            .iter()
            .map(|column| csv_field(column))
            .collect::<Vec<_>>()
            .join(","),
    );
    output.push('\n');

    for row in rows {
        let line = columns
            .iter()
            .enumerate()
            .map(|(index, _)| {
                let value = row.get(index).cloned().unwrap_or(Value::Null);
                csv_field(&value_to_csv(&value))
            })
            .collect::<Vec<_>>()
            .join(",");
        output.push_str(&line);
        output.push('\n');
    }

    output
}

fn value_to_csv(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => value.to_string(),
        Value::String(value) => value.clone(),
        Value::Array(values) => values
            .iter()
            .map(value_to_csv)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join("; "),
        Value::Object(_) => serde_json::to_string(value).unwrap_or_default(),
    }
}

fn parse_limit(raw: Option<&String>) -> Result<i64, ApiError> {
    let Some(raw) = raw
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    else {
        return Ok(DEFAULT_ROWS);
    };
    let limit = raw
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request("limit must be between 1 and 5000"))?;
    if !(1..=MAX_ROWS).contains(&limit) {
        return Err(ApiError::bad_request("limit must be between 1 and 5000"));
    }
    Ok(limit)
}

fn param(query: &HashMap<String, String>, name: &str) -> Option<String> {
    query
        .get(name)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn param_ref<'a>(query: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    query
        .get(name)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

fn parse_int_param(query: &HashMap<String, String>, name: &str) -> Result<Option<i64>, ApiError> {
    let Some(raw) = param_ref(query, name) else {
        return Ok(None);
    };
    raw.parse::<i64>()
        .map(Some)
        .map_err(|_| ApiError::bad_request(format!("{name} must be an integer")))
}

fn bbox_param(
    query: &HashMap<String, String>,
) -> Result<Option<crate::db::stations::Bbox>, ApiError> {
    parse_bbox(query.get("bbox").map(String::as_str))
}

async fn source_open(pool: &PgPool, key: &str) -> Result<bool, ApiError> {
    let row: Option<(bool, String)> =
        sqlx::query_as("SELECT enabled, license_status FROM source_catalog WHERE key = $1")
            .bind(key)
            .fetch_optional(pool)
            .await
            .map_err(|error| {
                tracing::error!(%error, "dataset source gate query failed");
                ApiError::internal("export data unavailable")
            })?;
    Ok(row.is_some_and(|(enabled, status)| enabled && status == "approved"))
}

async fn any_closed_source_in_category(pool: &PgPool, category: &str) -> Result<bool, ApiError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_catalog \
         WHERE category = $1 AND NOT (enabled AND license_status = 'approved')",
    )
    .bind(category)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        tracing::error!(%error, "dataset source gate query failed");
        ApiError::internal("export data unavailable")
    })?;
    Ok(count > 0)
}

async fn dispatch(
    pool: &PgPool,
    spec: &ResourceSpec,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    match spec.key {
        "stations" => stations_dataset(pool, spec, query, limit, fetch_limit).await,
        "live-repeaters" => repeaters_dataset(pool, query, limit, fetch_limit).await,
        "live-sondes" => sondes_dataset(pool, spec, query, limit, fetch_limit).await,
        "live-aprs" => aprs_dataset(pool, spec, query, limit, fetch_limit).await,
        "live-mesh" => mesh_dataset(pool, query, limit, fetch_limit).await,
        "web-sdrs" => web_sdrs_dataset(pool, spec, query, limit, fetch_limit).await,
        "open-data/operators" => operators_dataset(pool, query, limit, fetch_limit).await,
        "open-data/equipment" => equipment_dataset(pool, query, limit, fetch_limit).await,
        "open-data/numbering" => numbering_dataset(pool, query, limit, fetch_limit).await,
        "open-data/dab" => {
            broadcast_dataset(
                pool,
                BroadcastService::Dab,
                "UKE_DAB",
                query,
                limit,
                fetch_limit,
            )
            .await
        }
        "open-data/dvb" => {
            broadcast_dataset(
                pool,
                BroadcastService::Dvb,
                "UKE_DVB",
                query,
                limit,
                fetch_limit,
            )
            .await
        }
        "open-data/air-quality" => air_quality_dataset(pool, query, limit, fetch_limit).await,
        "open-data/amateur" => amateur_dataset(pool, query, limit, fetch_limit).await,
        "open-data/maritime" => maritime_dataset(pool, query, limit, fetch_limit).await,
        "open-data/atlas" => atlas_dataset(pool, query, limit, fetch_limit).await,
        "satellites" => satellites_dataset(pool, spec, query, limit, fetch_limit).await,
        "analytics/coverage" => coverage_dataset(pool, spec, query, limit).await,
        _ => Err(ApiError::bad_request_with_code(
            "unknown_export_resource",
            "unknown export resource",
        )),
    }
}

fn empty_points(columns: &'static [&'static str], gated: bool) -> DatasetResult {
    let mut cols = columns.to_vec();
    if !cols.contains(&"license") {
        cols.push("license");
    }
    if !cols.contains(&"attribution") {
        cols.push("attribution");
    }
    DatasetResult::points(cols, Vec::new(), false, gated, None)
}

fn truncate_points(mut rows: Vec<PointExportRow>, limit: i64) -> (Vec<PointExportRow>, bool) {
    let truncated = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    (rows, truncated)
}

fn truncate_values(mut rows: Vec<Vec<Value>>, limit: i64) -> (Vec<Vec<Value>>, bool) {
    let truncated = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    (rows, truncated)
}

fn lookup_value<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    if let Some(found) = value.get(key) {
        return Some(found);
    }
    if key == "lat" || key == "lon" {
        for nested in ["location", "latest_position", "position"] {
            if let Some(found) = value.get(nested).and_then(|nested| nested.get(key)) {
                return Some(found);
            }
        }
        if let Some(geometry) = value.get("geometry")
            && geometry.get("type").and_then(Value::as_str) == Some("Point")
            && let Some(coordinates) = geometry.get("coordinates").and_then(Value::as_array)
        {
            let index = if key == "lat" { 1 } else { 0 };
            if let Some(found) = coordinates.get(index) {
                return Some(found);
            }
        }
    }
    if key == "symbol_table" || key == "symbol_code" {
        let field = if key == "symbol_table" {
            "table"
        } else {
            "code"
        };
        if let Some(found) = value.get("symbol").and_then(|symbol| symbol.get(field)) {
            return Some(found);
        }
    }
    None
}

fn value_to_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(value)) => value.clone(),
        Some(Value::Bool(value)) => value.to_string(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Array(values)) => values
            .iter()
            .map(value_to_csv)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join("; "),
        Some(Value::Object(_)) => {
            serde_json::to_string(value.unwrap_or(&Value::Null)).unwrap_or_default()
        }
    }
}

fn numeric_coordinate(value: &Value, key: &str) -> Option<f64> {
    match lookup_value(value, key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        _ => None,
    }
}

fn cell_string(value: &Value, key: &str, defaults: &[(&'static str, &'static str)]) -> String {
    let extracted = value_to_string(lookup_value(value, key));
    if !extracted.is_empty() {
        return extracted;
    }
    defaults
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| (*value).to_string())
        .unwrap_or(extracted)
}

fn first_field(
    value: &Value,
    fields: &[&str],
    defaults: &[(&'static str, &'static str)],
) -> String {
    for field in fields {
        let candidate = cell_string(value, field, defaults);
        if !candidate.is_empty() {
            return candidate;
        }
    }
    String::new()
}

fn point_rows_from_models<T: Serialize>(
    items: &[T],
    columns: &[&'static str],
    id_fields: &[&str],
    name_fields: &[&str],
    subtitle_fields: &[&str],
    defaults: &[(&'static str, &'static str)],
) -> Result<Vec<PointExportRow>, ApiError> {
    let mut values = Vec::with_capacity(items.len());
    for item in items {
        values.push(serde_json::to_value(item).map_err(|error| {
            tracing::error!(%error, "dataset export serialization failed");
            ApiError::internal("export data unavailable")
        })?);
    }
    Ok(point_rows_from_values(
        &values,
        columns,
        id_fields,
        name_fields,
        subtitle_fields,
        defaults,
    ))
}

fn point_rows_from_values(
    values: &[Value],
    columns: &[&'static str],
    id_fields: &[&str],
    name_fields: &[&str],
    subtitle_fields: &[&str],
    defaults: &[(&'static str, &'static str)],
) -> Vec<PointExportRow> {
    values
        .iter()
        .map(|value| {
            let properties = columns
                .iter()
                .map(|column| (*column, cell_string(value, column, defaults)))
                .collect::<Vec<_>>();
            let lat = numeric_coordinate(value, "lat").filter(|value| value.is_finite());
            let lon = numeric_coordinate(value, "lon").filter(|value| value.is_finite());
            let id = first_field(value, id_fields, defaults);
            let name = first_field(value, name_fields, defaults);
            let id = if id.is_empty() { name.clone() } else { id };
            let name = if name.is_empty() { id.clone() } else { name };
            let subtitle = subtitle_fields
                .iter()
                .filter_map(|field| {
                    let cell = cell_string(value, field, defaults);
                    (!cell.is_empty()).then(|| format!("{field}={cell}"))
                })
                .collect::<Vec<_>>()
                .join("; ");
            PointExportRow {
                id,
                name,
                subtitle,
                lat,
                lon,
                properties,
            }
        })
        .collect()
}

fn tabular_rows_from_models<T: Serialize>(
    items: &[T],
    columns: &[&'static str],
    defaults: &[(&'static str, &'static str)],
) -> Result<Vec<Vec<Value>>, ApiError> {
    let mut rows = Vec::with_capacity(items.len());
    for item in items {
        let value = serde_json::to_value(item).map_err(|error| {
            tracing::error!(%error, "dataset export serialization failed");
            ApiError::internal("export data unavailable")
        })?;
        let mut row = Vec::with_capacity(columns.len());
        for column in columns {
            let cell = lookup_value(&value, column).cloned().unwrap_or(Value::Null);
            if cell.is_null() {
                if let Some((_, fallback)) = defaults.iter().find(|(name, _)| *name == *column) {
                    row.push(Value::String((*fallback).to_string()));
                } else {
                    row.push(Value::Null);
                }
            } else {
                row.push(cell);
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

fn append_provenance(columns: &'static [&'static str]) -> Vec<&'static str> {
    let mut columns = columns.to_vec();
    columns.extend_from_slice(P_LICENSE_ATTRIBUTION_COLUMNS);
    columns
}

fn with_extra_properties(
    mut rows: Vec<PointExportRow>,
    extra: &[(&'static str, String)],
) -> Vec<PointExportRow> {
    for row in &mut rows {
        for (key, value) in extra {
            row.properties.push((*key, value.clone()));
        }
    }
    rows
}

async fn stations_dataset(
    pool: &PgPool,
    spec: &ResourceSpec,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let (freq_min_hz, freq_max_hz) = parse_frequencies(
        parse_int_param(query, "freq_min_hz")?,
        parse_int_param(query, "freq_max_hz")?,
    )?;
    let filters = StationExportFilters {
        q: param(query, "q"),
        kind: param(query, "kind"),
        status: param(query, "status"),
        source_type: param(query, "source_type"),
        bbox: bbox_param(query)?,
        freq_min_hz,
        freq_max_hz,
        as_of: parse_as_of(query.get("as_of").map(String::as_str))?,
        limit: fetch_limit,
    };
    let rows = exports::export_stations(pool, &filters).await?;
    let rows = with_extra_properties(
        rows,
        &[
            ("license", spec.license.to_string()),
            ("attribution", spec.attribution.to_string()),
        ],
    );
    let (rows, truncated) = truncate_points(rows, limit);
    let gated = any_closed_source_in_category(pool, "UKE_PL").await?;
    Ok(DatasetResult::points(
        append_provenance(STATION_EXPORT_COLUMNS),
        rows,
        truncated,
        gated,
        filters.as_of,
    ))
}

fn repeater_provenance(source_type: &str) -> (&'static str, &'static str) {
    match source_type {
        "BRANDMEISTER" => (
            "BrandMeister public data",
            "Dane: BrandMeister (https://brandmeister.network/)",
        ),
        "FM_POLAND" => (
            "FM Poland public data",
            "Dane: FM Poland (https://fm-poland.pl/)",
        ),
        _ => (
            "Public live repeater data",
            "Dane: BrandMeister / FM Poland",
        ),
    }
}

async fn repeaters_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let filters = RepeaterExportFilters {
        q: param(query, "q"),
        source_type: param(query, "source_type"),
        status: param(query, "status"),
        bbox: bbox_param(query)?,
        limit: fetch_limit,
    };
    let rows = exports::export_repeaters(pool, &filters).await?;
    let rows = rows
        .into_iter()
        .map(|mut row| {
            let source_type = row
                .properties
                .iter()
                .find(|(key, _)| *key == "source_type")
                .map(|(_, value)| value.as_str())
                .unwrap_or("");
            let (license, attribution) = repeater_provenance(source_type);
            row.properties.push(("license", license.to_string()));
            row.properties
                .push(("attribution", attribution.to_string()));
            row
        })
        .collect();
    let (rows, truncated) = truncate_points(rows, limit);
    let gated =
        !(source_open(pool, "BRANDMEISTER").await? && source_open(pool, "FM_POLAND").await?);
    Ok(DatasetResult::points(
        append_provenance(REPEATER_EXPORT_COLUMNS),
        rows,
        truncated,
        gated,
        None,
    ))
}

const SONDE_COLUMNS: &[&str] = &[
    "serial",
    "sonde_type",
    "manufacturer",
    "frequency_hz",
    "status",
    "lat",
    "lon",
    "latest_alt_m",
    "latest_vel_v_mps",
    "latest_vel_h_mps",
    "latest_heading_deg",
    "last_seen_at",
    "license",
    "attribution",
];

async fn sondes_dataset(
    pool: &PgPool,
    spec: &ResourceSpec,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let filters = SondeFilters {
        q: param(query, "q"),
        status: param(query, "status"),
        bbox: bbox_param(query)?,
    };
    if !source_open(pool, "SONDEHUB").await? {
        return Ok(empty_points(SONDE_COLUMNS, true));
    }
    let page = live::list_sondes(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        SONDE_COLUMNS,
        &["serial"],
        &["serial"],
        &["status", "sonde_type"],
        &[("license", spec.license), ("attribution", spec.attribution)],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        SONDE_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

const APRS_COLUMNS: &[&str] = &[
    "callsign",
    "base_callsign",
    "ssid",
    "packet_type",
    "lat",
    "lon",
    "altitude_m",
    "speed_kmh",
    "course_deg",
    "symbol_table",
    "symbol_code",
    "last_seen_at",
    "confidence",
    "license",
    "attribution",
];

async fn aprs_dataset(
    pool: &PgPool,
    spec: &ResourceSpec,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let packet_type = match param_ref(query, "packet_type") {
        Some(value) => {
            let value = value.to_ascii_uppercase();
            if !APRS_PACKET_TYPES.contains(&value.as_str()) {
                return Err(ApiError::bad_request(
                    "packet_type must be one of POSITION, WEATHER, TELEMETRY, STATUS, OBJECT, ITEM, OTHER",
                ));
            }
            Some(value)
        }
        None => None,
    };
    let since_hours = parse_aprs_since(query)?;
    let filters = AprsFilters {
        q: param(query, "q"),
        packet_type,
        bbox: bbox_param(query)?,
        since_hours,
    };
    if !source_open(pool, "APRS_IS").await? {
        return Ok(empty_points(APRS_COLUMNS, true));
    }
    let page = aprs::list_aprs(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        APRS_COLUMNS,
        &["callsign"],
        &["callsign"],
        &["packet_type", "confidence"],
        &[("license", spec.license), ("attribution", spec.attribution)],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        APRS_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

/// APRS export `since` is an integer hour window in 1..=48 (default 24).
/// Out-of-range and non-integer values are rejected with 400 like the API
/// query validation instead of being silently clamped.
fn parse_aprs_since(query: &HashMap<String, String>) -> Result<i64, ApiError> {
    match parse_int_param(query, "since")? {
        None => Ok(24),
        Some(hours) if (1..=48).contains(&hours) => Ok(hours),
        Some(_) => Err(ApiError::bad_request(
            "since must be an integer between 1 and 48 hours",
        )),
    }
}

const MESH_COLUMNS: &[&str] = &[
    "id",
    "source",
    "node_id",
    "node_id_native",
    "long_name",
    "short_name",
    "role",
    "hardware",
    "firmware",
    "region",
    "modem_preset",
    "lat",
    "lon",
    "altitude_m",
    "precision_bits",
    "battery_pct",
    "voltage_v",
    "snr",
    "rssi",
    "hops",
    "last_seen_at",
    "first_seen_at",
    "confidence",
    "license",
    "attribution",
];

async fn mesh_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let requested_source = param(query, "source").map(|value| value.to_ascii_uppercase());
    if let Some(source) = requested_source.as_deref()
        && !matches!(source, "MESHTASTIC" | "MESHCORE")
    {
        return Err(ApiError::bad_request(
            "source must be MESHTASTIC or MESHCORE",
        ));
    }
    let role = param(query, "role")
        .or_else(|| param(query, "status"))
        .map(|value| value.to_ascii_uppercase());
    if let Some(role) = role.as_deref()
        && !MESH_ROLES.contains(&role)
    {
        return Err(ApiError::bad_request(format!(
            "role must be one of {}",
            MESH_ROLES.join(", ")
        )));
    }
    let bbox = bbox_param(query)?;
    let q = param(query, "q");

    let meshtastic_open = source_open(pool, "MESHTASTIC").await?;
    let meshcore_open = source_open(pool, "MESHCORE").await?;
    if let Some(source) = requested_source.as_deref() {
        let open = match source {
            "MESHTASTIC" => meshtastic_open,
            "MESHCORE" => meshcore_open,
            _ => false,
        };
        if !open {
            return Ok(empty_points(MESH_COLUMNS, true));
        }
    }
    let allowed_count = usize::from(meshtastic_open) + usize::from(meshcore_open);
    if allowed_count == 0 {
        return Ok(empty_points(MESH_COLUMNS, true));
    }
    let effective_source = if let Some(source) = requested_source {
        Some(source)
    } else if meshtastic_open && meshcore_open {
        None
    } else if meshtastic_open {
        Some("MESHTASTIC".to_string())
    } else {
        Some("MESHCORE".to_string())
    };
    let filters = MeshFilters {
        source: effective_source,
        role,
        q,
        bbox,
    };
    let page = mesh::list_mesh_nodes(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        MESH_COLUMNS,
        &["id", "node_id"],
        &["long_name", "short_name", "node_id"],
        &["source", "role"],
        &[],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        MESH_COLUMNS.to_vec(),
        rows,
        truncated,
        allowed_count < 2,
        None,
    ))
}

const WEB_SDR_COLUMNS: &[&str] = &[
    "id",
    "name",
    "url",
    "lat",
    "lon",
    "location_name",
    "bands",
    "sdr_type",
    "status",
    "users",
    "users_max",
    "last_checked_at",
    "last_online_at",
    "license",
    "attribution",
];

async fn web_sdrs_dataset(
    pool: &PgPool,
    spec: &ResourceSpec,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let filters = WebSdrFilters {
        status: param(query, "status"),
        sdr_type: param(query, "sdr_type").map(|value| value.to_ascii_uppercase()),
        bbox: bbox_param(query)?,
    };
    if !source_open(pool, "WEBSDR").await? {
        return Ok(empty_points(WEB_SDR_COLUMNS, true));
    }
    let page = live::list_web_sdrs(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        WEB_SDR_COLUMNS,
        &["id"],
        &["name"],
        &["sdr_type", "status"],
        &[("license", spec.license), ("attribution", spec.attribution)],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        WEB_SDR_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

const OPERATOR_COLUMNS: &[&str] = &[
    "id",
    "source",
    "external_id",
    "name",
    "nip",
    "legal_form",
    "region",
    "status",
    "entry_date",
    "removal_date",
    "license",
    "attribution",
    "confidence",
    "fetched_at",
];

async fn operators_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let status = param(query, "status");
    if let Some(status) = status.as_deref()
        && !OPERATOR_STATUSES.contains(&status)
    {
        return Err(ApiError::bad_request(format!(
            "status must be one of {}",
            OPERATOR_STATUSES.join(", ")
        )));
    }
    let filters = ExternalOperatorFilters {
        source: param(query, "source"),
        status,
        q: param(query, "q"),
        nip: param(query, "nip"),
        source_gated: true,
        rank_by_relevance: false,
    };
    let gated = !source_open(pool, TELECOM_OPERATORS_SOURCE).await?;
    let page = external::list_external_operators(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = tabular_rows_from_models(&page.items, OPERATOR_COLUMNS, &[])?;
    let (rows, truncated) = truncate_values(rows, limit);
    Ok(DatasetResult::tabular(
        OPERATOR_COLUMNS.to_vec(),
        rows,
        truncated,
        gated,
        None,
    ))
}

const EQUIPMENT_COLUMNS: &[&str] = &[
    "id",
    "source",
    "external_id",
    "entity_name",
    "entity_address",
    "legal_form",
    "status",
    "decision_text",
    "application_no",
    "entry_date",
    "planned_use_start_date",
    "station_count",
    "license",
    "attribution",
    "confidence",
    "fetched_at",
];

async fn equipment_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let filters = EquipmentFilters {
        source: param(query, "source"),
        status: param(query, "status"),
        q: param(query, "q"),
        source_gated: true,
        rank_by_relevance: false,
    };
    let gated = !source_open(pool, EQUIPMENT_SOURCE).await?;
    let page = external::list_equipment(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = tabular_rows_from_models(&page.items, EQUIPMENT_COLUMNS, &[])?;
    let (rows, truncated) = truncate_values(rows, limit);
    Ok(DatasetResult::tabular(
        EQUIPMENT_COLUMNS.to_vec(),
        rows,
        truncated,
        gated,
        None,
    ))
}

const NUMBERING_COLUMNS: &[&str] = &[
    "id",
    "source",
    "external_id",
    "category",
    "number_raw",
    "number_prefix",
    "number_pattern",
    "number_kind",
    "provider_id",
    "provider_name",
    "zone_ab",
    "zone_name",
    "zone_symbol",
    "numbering_area",
    "number_type",
    "service_code",
    "service_description",
    "service_entity",
    "network",
    "location",
    "date_added",
    "date_deleted",
    "modified_at",
    "license",
    "attribution",
    "confidence",
];

async fn numbering_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let category = param(query, "category");
    if let Some(category) = category.as_deref()
        && !NUMBERING_CATEGORIES.contains(&category)
    {
        return Err(ApiError::bad_request(format!(
            "category must be one of {}",
            NUMBERING_CATEGORIES.join(", ")
        )));
    }
    let filters = NumberingPlanFilters {
        category,
        provider: param(query, "provider"),
        zone: param(query, "zone"),
        q: param(query, "q"),
    };
    if !source_open(pool, "UKE_NUMBERING").await? {
        return Ok(DatasetResult::tabular(
            NUMBERING_COLUMNS.to_vec(),
            Vec::new(),
            false,
            true,
            None,
        ));
    }
    let page = external::list_numbering_plans(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = tabular_rows_from_models(&page.items, NUMBERING_COLUMNS, &[])?;
    let (rows, truncated) = truncate_values(rows, limit);
    Ok(DatasetResult::tabular(
        NUMBERING_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

const BROADCAST_SITE_COLUMNS: &[&str] = &[
    "id",
    "source_key",
    "external_id",
    "name",
    "city",
    "address",
    "voivodeship",
    "site_type",
    "height_amsl_m",
    "lat",
    "lon",
    "transmitter_count",
    "networks",
    "blocks",
    "license",
    "attribution",
];

async fn broadcast_dataset(
    pool: &PgPool,
    service: BroadcastService,
    source_key: &str,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let filters = BroadcastSiteFilters {
        q: param(query, "q"),
        bbox: bbox_param(query)?,
        voivodeship: param(query, "voivodeship"),
        network: param(query, "network"),
        rank_by_relevance: false,
    };
    if !source_open(pool, source_key).await? {
        return Ok(empty_points(BROADCAST_SITE_COLUMNS, true));
    }
    let page = broadcast::list_sites(
        pool,
        service,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        BROADCAST_SITE_COLUMNS,
        &["external_id", "id"],
        &["name"],
        &["site_type", "voivodeship"],
        &[],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        BROADCAST_SITE_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

const AIR_QUALITY_COLUMNS: &[&str] = &[
    "id",
    "source_key",
    "external_id",
    "name",
    "city",
    "voivodeship",
    "lat",
    "lon",
    "location_precision",
    "license",
    "attribution",
    "aqi",
    "category",
    "observed_at",
    "stale",
];

async fn air_quality_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let aqi = match param_ref(query, "aqi") {
        Some(raw) => {
            let parsed = raw
                .parse::<u32>()
                .map_err(|_| ApiError::bad_request("aqi must be an integer between 0 and 5"))?;
            if parsed > 5 {
                return Err(ApiError::bad_request(
                    "aqi must be an integer between 0 and 5",
                ));
            }
            Some(f64::from(parsed))
        }
        None => None,
    };
    let filters = AirQualityStationFilters {
        q: param(query, "q"),
        bbox: bbox_param(query)?,
        aqi,
    };
    if !source_open(pool, environment::SOURCE_KEY).await? {
        return Ok(empty_points(AIR_QUALITY_COLUMNS, true));
    }
    let page = environment::list_stations(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        AIR_QUALITY_COLUMNS,
        &["id", "external_id"],
        &["name"],
        &["city", "voivodeship", "category"],
        &[],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        AIR_QUALITY_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

const AMATEUR_COLUMNS: &[&str] = &[
    "id",
    "network_id",
    "network_name",
    "external_id",
    "callsign",
    "name",
    "modes",
    "freq_hz",
    "offset_hz",
    "color_code",
    "ran",
    "nac",
    "lat",
    "lon",
    "location_text",
    "country_code",
    "status",
    "last_seen_at",
    "source_key",
    "license",
    "attribution",
    "confidence",
    "fetched_at",
];

async fn amateur_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let country = match param(query, "country") {
        Some(value) if value.eq_ignore_ascii_case("all") => None,
        Some(value) => Some(value),
        None => Some("PL".to_string()),
    };
    let filters = AmateurNodeFilters {
        network: param(query, "network"),
        mode: param(query, "mode"),
        bbox: bbox_param(query)?,
        q: param(query, "q"),
        status: param(query, "status").map(|value| value.to_ascii_lowercase()),
        country,
        rank_by_relevance: false,
    };
    let pzk_open = source_open(pool, "PZK").await?;
    let allstar_open = source_open(pool, "ALLSTAR").await?;
    if !pzk_open && !allstar_open {
        return Ok(empty_points(AMATEUR_COLUMNS, true));
    }
    let gated = !(pzk_open && allstar_open);
    let page = amateur::list_nodes(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        AMATEUR_COLUMNS,
        &["id", "external_id"],
        &["name", "callsign", "external_id"],
        &["network_id", "status"],
        &[],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        AMATEUR_COLUMNS.to_vec(),
        rows,
        truncated,
        gated,
        None,
    ))
}

const MARITIME_COLUMNS: &[&str] = &[
    "id",
    "source",
    "dataset",
    "external_id",
    "name",
    "name_short",
    "feature_type",
    "status",
    "country",
    "valid_from",
    "valid_to",
    "license",
    "attribution",
    "source_url",
    "confidence",
    "fetched_at",
    "properties",
    "lat",
    "lon",
];

async fn maritime_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let feature_type = match param_ref(query, "type") {
        Some(raw) => {
            let lowered = raw.to_ascii_lowercase();
            let parsed = maritime::safety_feature_type(&lowered).ok_or_else(|| {
                ApiError::bad_request(
                    "type must be one of wreck, restricted_zone, traffic_route, cable_pipeline, safety_zone, wind_farm, investment_permit",
                )
            })?;
            Some(parsed)
        }
        None => None,
    };
    let filters = FeatureFilters {
        feature_types: feature_type.into_iter().collect(),
        q: param(query, "q"),
        bbox: bbox_param(query)?,
        status: param(query, "status").map(|value| value.to_ascii_lowercase()),
    };
    if !source_open(pool, "SIPAM").await? {
        return Ok(empty_points(MARITIME_COLUMNS, true));
    }
    let page = maritime::list_features(
        pool,
        MaritimeGroup::Features,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page
            .items
            .iter()
            .map(maritime_public_value)
            .collect::<Vec<_>>(),
        MARITIME_COLUMNS,
        &["id", "external_id"],
        &["name", "name_short", "external_id"],
        &["source", "feature_type", "status"],
        &[],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        MARITIME_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

/// Strip runtime-only geometry helpers while keeping safe factual fields.
fn maritime_public_value(feature: &crate::models::MaritimeFeature) -> Value {
    let mut object = Map::new();
    object.insert("id".to_string(), json!(feature.id));
    object.insert("source".to_string(), json!(feature.source));
    object.insert("dataset".to_string(), json!(feature.dataset));
    object.insert("external_id".to_string(), json!(feature.external_id));
    object.insert("name".to_string(), json!(feature.name));
    object.insert("name_short".to_string(), json!(feature.name_short));
    object.insert("feature_type".to_string(), json!(feature.feature_type));
    object.insert("status".to_string(), json!(feature.status));
    object.insert("country".to_string(), json!(feature.country));
    object.insert("valid_from".to_string(), json!(feature.valid_from));
    object.insert("valid_to".to_string(), json!(feature.valid_to));
    object.insert("license".to_string(), json!(feature.license));
    object.insert("attribution".to_string(), json!(feature.attribution));
    object.insert("source_url".to_string(), json!(feature.source_url));
    object.insert("confidence".to_string(), json!(feature.confidence));
    object.insert("fetched_at".to_string(), json!(feature.fetched_at));
    object.insert("properties".to_string(), feature.properties.clone());
    object.insert("geometry".to_string(), json!(feature.geometry));
    Value::Object(object)
}

const ATLAS_COLUMNS: &[&str] = &[
    "id",
    "status",
    "status_id",
    "country_code",
    "asn",
    "asn_v4",
    "asn_v6",
    "is_anchor",
    "is_public",
    "tags",
    "prefix_v4",
    "prefix_v6",
    "first_connected",
    "last_connected",
    "total_uptime",
    "lat",
    "lon",
    "precision",
    "source",
    "license",
    "attribution",
    "external_url",
];

async fn atlas_dataset(
    pool: &PgPool,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let status = match param_ref(query, "status") {
        Some(value) => ProbeStatus::from_str(value).ok_or_else(|| {
            ApiError::bad_request(format!("status must be one of {}", ProbeStatus::VALUES))
        })?,
        None => ProbeStatus::default(),
    };
    let country = param(query, "country")
        .map(|value| value.to_ascii_uppercase())
        .unwrap_or_else(|| "PL".to_string());
    if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(ApiError::bad_request(
            "country must be a two-letter country code",
        ));
    }
    let filters = ProbeFilters {
        status,
        country,
        bbox: bbox_param(query)?,
        q: param(query, "q"),
    };
    if !source_open(pool, infra::SOURCE).await? {
        return Ok(empty_points(ATLAS_COLUMNS, true));
    }
    let page = infra::list_probes(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = point_rows_from_models(
        &page.items,
        ATLAS_COLUMNS,
        &["id"],
        &["id"],
        &["status", "country_code", "asn"],
        &[],
    )?;
    let (rows, truncated) = truncate_points(rows, limit);
    Ok(DatasetResult::points(
        ATLAS_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

const SATELLITE_COLUMNS: &[&str] = &[
    "id",
    "norad_cat_id",
    "name",
    "alt_names",
    "status",
    "categories",
    "tle_epoch",
    "tle_age_hours",
    "active_transponder_count",
    "has_transponders",
    "license",
    "attribution",
];

async fn satellites_dataset(
    pool: &PgPool,
    spec: &ResourceSpec,
    query: &HashMap<String, String>,
    limit: i64,
    fetch_limit: i64,
) -> Result<DatasetResult, ApiError> {
    let status = param(query, "status").map(|value| value.to_ascii_uppercase());
    if let Some(status) = status.as_deref()
        && !SATELLITE_STATUSES.contains(&status)
    {
        return Err(ApiError::bad_request(format!(
            "status must be one of {}",
            SATELLITE_STATUSES.join(", ")
        )));
    }
    let direction = param(query, "direction")
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| "any".to_string());
    if !SATELLITE_DIRECTIONS.contains(&direction.as_str()) {
        return Err(ApiError::bad_request(format!(
            "direction must be one of {}",
            SATELLITE_DIRECTIONS.join(", ")
        )));
    }
    let norad_id = parse_int_param(query, "norad_id")?;
    if norad_id.is_some_and(|value| value <= 0) {
        return Err(ApiError::bad_request("norad_id must be positive"));
    }
    let freq_hz = parse_int_param(query, "freq_hz")?;
    let freq_min_hz = parse_int_param(query, "freq_min_hz")?;
    let freq_max_hz = parse_int_param(query, "freq_max_hz")?;
    for (field, value) in [
        ("freq_hz", freq_hz),
        ("freq_min_hz", freq_min_hz),
        ("freq_max_hz", freq_max_hz),
    ] {
        if value.is_some_and(|value| value <= 0) {
            return Err(ApiError::bad_request(format!(
                "{field} must be a positive frequency in hertz"
            )));
        }
    }
    if freq_hz.is_some() && (freq_min_hz.is_some() || freq_max_hz.is_some()) {
        return Err(ApiError::bad_request(
            "use either freq_hz or freq_min_hz/freq_max_hz, not both",
        ));
    }
    if let (Some(min), Some(max)) = (freq_min_hz, freq_max_hz)
        && min > max
    {
        return Err(ApiError::bad_request(
            "freq_min_hz must not exceed freq_max_hz",
        ));
    }
    let categories = param(query, "category")
        .map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_ascii_lowercase)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let has_transponders = match param_ref(query, "has_transponders") {
        Some(value) => match value.to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => {
                return Err(ApiError::bad_request(
                    "has_transponders must be true or false",
                ));
            }
        },
        None => None,
    };
    let filters = SatelliteFilters {
        q: param(query, "q"),
        categories,
        status,
        norad_id,
        freq_hz,
        freq_min_hz,
        freq_max_hz,
        direction,
        mode: param(query, "mode"),
        has_transponders,
    };
    if !(source_open(pool, "CELESTRAK").await? && source_open(pool, "SATNOGS").await?) {
        return Ok(DatasetResult::tabular(
            SATELLITE_COLUMNS.to_vec(),
            Vec::new(),
            false,
            true,
            None,
        ));
    }
    let page = satellites::list_satellites(
        pool,
        &filters,
        Pagination {
            limit: fetch_limit,
            offset: 0,
        },
    )
    .await?;
    let rows = tabular_rows_from_models(
        &page.items,
        SATELLITE_COLUMNS,
        &[("license", spec.license), ("attribution", spec.attribution)],
    )?;
    let (rows, truncated) = truncate_values(rows, limit);
    Ok(DatasetResult::tabular(
        SATELLITE_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

const COVERAGE_COLUMNS: &[&str] = &[
    "section",
    "key",
    "label",
    "stations",
    "geolocated",
    "channels",
    "operators",
    "sources",
    "value",
    "source",
    "data_freshness",
    "last_success_at",
    "stale",
    "license",
    "attribution",
];

struct CoverageRow {
    cells: Vec<Value>,
}

impl CoverageRow {
    fn new(spec: &ResourceSpec) -> Self {
        Self {
            cells: vec![Value::Null; COVERAGE_COLUMNS.len()],
        }
        .with("license", Value::String(spec.license.to_string()))
        .with("attribution", Value::String(spec.attribution.to_string()))
    }

    fn with(mut self, column: &str, value: Value) -> Self {
        if let Some(index) = COVERAGE_COLUMNS.iter().position(|name| *name == column) {
            self.cells[index] = value;
        }
        self
    }

    fn finish(self) -> Vec<Value> {
        self.cells
    }
}

async fn coverage_dataset(
    pool: &PgPool,
    spec: &ResourceSpec,
    query: &HashMap<String, String>,
    limit: i64,
) -> Result<DatasetResult, ApiError> {
    let band = param(query, "band").map(|value| value.to_ascii_uppercase());
    if let Some(band) = band.as_deref()
        && !analytics::BANDS.contains(&band)
    {
        return Err(ApiError::bad_request(format!(
            "band must be one of {}",
            analytics::BANDS.join(", ")
        )));
    }
    let region = match param_ref(query, "region") {
        Some("none") => Some(RegionFilter::Unassigned),
        Some(value) if value.len() == 2 && value.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(RegionFilter::Code(value.to_string()))
        }
        Some(_) => {
            return Err(ApiError::bad_request(
                "region must be a two-digit TERYT code or none",
            ));
        }
        None => None,
    };
    let operator = param(query, "operator")
        .map(|value| {
            if value.chars().count() > 255 {
                return Err(ApiError::bad_request(
                    "operator must be at most 255 characters",
                ));
            }
            Ok(if value == "none" {
                analytics::UNASSIGNED_OPERATOR.to_string()
            } else {
                value
            })
        })
        .transpose()?;
    let source = param(query, "source")
        .map(|value| {
            if value.chars().count() > 30 {
                return Err(ApiError::bad_request(
                    "source must be at most 30 characters",
                ));
            }
            Ok(value)
        })
        .transpose()?;

    let coverage = analytics::load_coverage(
        pool,
        &CoverageFilters {
            band,
            region,
            operator,
            source,
        },
    )
    .await?;

    let mut rows = Vec::new();
    rows.push(
        CoverageRow::new(spec)
            .with("section", json!("totals"))
            .with("key", json!("all"))
            .with("label", json!("Razem"))
            .with("stations", json!(coverage.totals.stations))
            .with("geolocated", json!(coverage.totals.geolocated))
            .with("channels", json!(coverage.totals.channels))
            .with("operators", json!(coverage.totals.operators))
            .with("sources", json!(coverage.totals.sources))
            .finish(),
    );
    for row in &coverage.by_source {
        rows.push(
            CoverageRow::new(spec)
                .with("section", json!("by_source"))
                .with("key", json!(row.source))
                .with("label", json!(row.source))
                .with("source", json!(row.source))
                .with("stations", json!(row.stations))
                .with("geolocated", json!(row.geolocated))
                .with("channels", json!(row.channels))
                .finish(),
        );
    }
    for row in &coverage.by_band {
        rows.push(
            CoverageRow::new(spec)
                .with("section", json!("by_band"))
                .with("key", json!(row.band))
                .with("label", json!(row.band))
                .with("stations", json!(row.stations))
                .with("channels", json!(row.channels))
                .finish(),
        );
    }
    for row in &coverage.by_operator {
        rows.push(
            CoverageRow::new(spec)
                .with("section", json!("by_operator"))
                .with("key", json!(row.operator))
                .with("label", json!(row.operator))
                .with("stations", json!(row.stations))
                .with("channels", json!(row.channels))
                .finish(),
        );
    }
    for row in &coverage.by_region {
        rows.push(
            CoverageRow::new(spec)
                .with("section", json!("by_region"))
                .with(
                    "key",
                    json!(row.teryt_code.clone().unwrap_or_else(|| "none".to_string())),
                )
                .with("label", json!(row.name))
                .with("stations", json!(row.stations))
                .with("geolocated", json!(row.geolocated))
                .finish(),
        );
    }
    for (key, label, value) in [
        (
            "missing_location",
            "Brak lokalizacji",
            coverage.quality.missing_location,
        ),
        (
            "missing_operator",
            "Brak operatora",
            coverage.quality.missing_operator,
        ),
        (
            "unknown_quality",
            "Nieznana jakość",
            coverage.quality.unknown_quality,
        ),
        (
            "stale_sources",
            "Nieaktualne źródła",
            coverage.quality.stale_sources,
        ),
    ] {
        rows.push(
            CoverageRow::new(spec)
                .with("section", json!("quality"))
                .with("key", json!(key))
                .with("label", json!(label))
                .with("value", json!(value))
                .finish(),
        );
    }
    for row in &coverage.freshness {
        rows.push(
            CoverageRow::new(spec)
                .with("section", json!("freshness"))
                .with("key", json!(row.source))
                .with("label", json!(row.source))
                .with("source", json!(row.source))
                .with("data_freshness", json!(row.data_freshness))
                .with("last_success_at", json!(row.last_success_at))
                .with("stale", json!(row.stale))
                .finish(),
        );
    }

    let (rows, truncated) = truncate_values(rows, limit);
    Ok(DatasetResult::tabular(
        COVERAGE_COLUMNS.to_vec(),
        rows,
        truncated,
        false,
        None,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_unique_resources_with_polish_labels_and_formats() {
        let mut keys = Vec::new();
        for resource in RESOURCES {
            assert!(!keys.contains(&resource.key), "duplicate {}", resource.key);
            keys.push(resource.key);
            assert!(
                !resource.label.trim().is_empty(),
                "empty label {}",
                resource.key
            );
            assert_ne!(
                resource.label, resource.key,
                "{} label must be human readable",
                resource.key
            );
            assert!(
                resource.label.chars().any(char::is_alphabetic),
                "{} label must contain letters",
                resource.key
            );
            assert!(
                resource.label.chars().any(char::is_whitespace),
                "{} label must be a multi-word Polish name",
                resource.key
            );
            let formats = formats_for(resource);
            if resource.key == "bts" {
                assert!(!resource.available);
                assert!(formats.is_empty());
                assert!(resource.unavailable_reason.contains("BTS-D08"));
                continue;
            }
            assert!(resource.available);
            assert!(formats.contains(&"json"));
            assert!(formats.contains(&"csv"));
            if resource.geometry {
                for format in ["geojson", "kml", "gpx"] {
                    assert!(formats.contains(&format), "{} {format}", resource.key);
                }
            } else {
                for format in ["geojson", "kml", "gpx"] {
                    assert!(!formats.contains(&format), "{} {format}", resource.key);
                }
            }
            assert!(!resource.license.is_empty());
            assert!(!resource.attribution.is_empty());
            let mut names = Vec::new();
            for param in resource.params {
                assert!(
                    !names.contains(&param.name),
                    "{} duplicate param {}",
                    resource.key,
                    param.name
                );
                names.push(param.name);
                assert!(
                    matches!(param.kind, "string" | "number" | "date" | "enum" | "bbox"),
                    "{} {} kind",
                    resource.key,
                    param.name
                );
                if param.kind == "enum" {
                    assert!(
                        !param.values.is_empty(),
                        "{} {} enum values",
                        resource.key,
                        param.name
                    );
                }
            }
            assert!(
                names.contains(&"limit"),
                "{} missing limit param",
                resource.key
            );
        }
        for required in [
            "stations",
            "live-repeaters",
            "live-sondes",
            "live-aprs",
            "live-mesh",
            "web-sdrs",
            "open-data/operators",
            "open-data/equipment",
            "open-data/numbering",
            "open-data/dab",
            "open-data/dvb",
            "open-data/air-quality",
            "open-data/amateur",
            "open-data/maritime",
            "open-data/atlas",
            "satellites",
            "analytics/coverage",
            "bts",
        ] {
            assert!(keys.contains(&required), "missing {required}");
        }
        for (key, label) in [
            ("stations", "Stacje UKE"),
            ("live-repeaters", "Przemienniki (live)"),
            ("open-data/dab", "Radiofonia DAB+"),
            ("open-data/air-quality", "Jakość powietrza GIOŚ"),
            ("open-data/amateur", "Sieci amatorskie"),
            ("analytics/coverage", "Pokrycie (analityka)"),
        ] {
            let resource = RESOURCES
                .iter()
                .find(|resource| resource.key == key)
                .expect("resource");
            assert_eq!(resource.label, label, "Polish label for {key}");
        }
    }

    #[test]
    fn manifest_advertises_limits_and_bts_unavailable() {
        let manifest = manifest(Utc::now());
        assert_eq!(manifest.resources.len(), RESOURCES.len());
        let bts = manifest
            .resources
            .iter()
            .find(|resource| resource.key == "bts")
            .expect("bts");
        assert!(!bts.available);
        assert!(bts.formats.is_empty());
        assert!(
            bts.unavailable_reason
                .as_deref()
                .is_some_and(|reason| reason.contains("BTS-D08"))
        );
        for resource in &manifest.resources {
            assert_eq!(resource.max_rows, MAX_ROWS);
            assert_eq!(resource.default_rows, DEFAULT_ROWS);
        }
    }

    #[test]
    fn projections_never_include_raw_or_pii_columns() {
        let forbidden = [
            "raw",
            "payload",
            "source_file",
            "email",
            "phone",
            "comment",
            "weather",
            "telemetry",
            "description",
            "website",
        ];
        for columns in [
            STATION_EXPORT_COLUMNS,
            REPEATER_EXPORT_COLUMNS,
            SONDE_COLUMNS,
            APRS_COLUMNS,
            MESH_COLUMNS,
            WEB_SDR_COLUMNS,
            OPERATOR_COLUMNS,
            EQUIPMENT_COLUMNS,
            NUMBERING_COLUMNS,
            BROADCAST_SITE_COLUMNS,
            AIR_QUALITY_COLUMNS,
            AMATEUR_COLUMNS,
            MARITIME_COLUMNS,
            ATLAS_COLUMNS,
            SATELLITE_COLUMNS,
            COVERAGE_COLUMNS,
        ] {
            for column in columns {
                for word in forbidden {
                    assert_ne!(*column, word, "forbidden column {column}");
                }
            }
        }
        for column in APRS_COLUMNS {
            for word in ["comment", "weather", "telemetry", "raw"] {
                assert_ne!(*column, word, "APRS projection must not include {word}");
            }
        }
        for column in [STATION_EXPORT_COLUMNS, REPEATER_EXPORT_COLUMNS] {
            for word in [
                "raw",
                "payload",
                "source_file",
                "source_url",
                "source_record_id",
                "description",
                "website",
            ] {
                assert!(
                    !column.contains(&word),
                    "export projection must not include {word}"
                );
            }
        }
    }

    #[test]
    fn csv_cells_quote_and_escape_like_the_shared_helper() {
        let columns = &["section", "key", "value"];
        let rows = vec![vec![
            json!("totals"),
            json!("a,b"),
            json!("say \"hi\"\nline"),
        ]];
        let csv = render_tabular_csv(columns, &rows);
        assert_eq!(
            csv,
            "section,key,value\ntotals,\"a,b\",\"say \"\"hi\"\"\nline\"\n"
        );
    }

    #[test]
    fn bbox_and_limit_validation_is_shared() {
        assert_eq!(parse_limit(None).expect("default"), DEFAULT_ROWS);
        assert_eq!(parse_limit(Some(&"1".to_string())).expect("one"), 1);
        assert_eq!(parse_limit(Some(&"5000".to_string())).expect("max"), 5000);
        assert!(parse_limit(Some(&"0".to_string())).is_err());
        assert!(parse_limit(Some(&"5001".to_string())).is_err());
        assert!(parse_limit(Some(&"x".to_string())).is_err());
    }

    #[tokio::test]
    async fn aprs_dataset_since_out_of_range_returns_bad_request_before_querying() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(std::time::Duration::from_millis(50))
            .connect_lazy("postgres://rf:rf@127.0.0.1:1/unused")
            .expect("lazy pool");
        for invalid in ["0", "49", "-1", "1.5"] {
            let mut query = HashMap::new();
            query.insert("resource".to_string(), "live-aprs".to_string());
            query.insert("format".to_string(), "json".to_string());
            query.insert("since".to_string(), invalid.to_string());
            let error = download_dataset(&pool, &query, Utc::now())
                .await
                .err()
                .expect("invalid since must be rejected");
            assert_eq!(
                error.code(),
                "bad_request",
                "since={invalid} error: {error}"
            );
        }
    }

    #[test]
    fn aprs_since_rejects_non_integer_and_out_of_range_hours() {
        let mut query = HashMap::new();
        assert_eq!(parse_aprs_since(&query).expect("default"), 24);
        query.insert("since".to_string(), "   ".to_string());
        assert_eq!(parse_aprs_since(&query).expect("blank default"), 24);
        for valid in [1, 12, 24, 48] {
            query.insert("since".to_string(), valid.to_string());
            assert_eq!(parse_aprs_since(&query).expect("valid"), valid);
        }
        for invalid in ["0", "-1", "49", "1.5", "abc"] {
            query.insert("since".to_string(), invalid.to_string());
            assert!(
                parse_aprs_since(&query).is_err(),
                "since={invalid:?} must be rejected"
            );
        }
    }
}
