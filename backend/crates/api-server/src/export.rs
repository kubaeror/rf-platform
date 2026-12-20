//! Shared export format helpers and point renderers.
//!
//! Only safe allowlisted fields are ever placed into [`PointExportRow`]
//! properties by the export queries. CSV fields are quoted per RFC 4180 and
//! KML/GPX text is XML-escaped; no serialization crate is needed.

use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::error::ApiError;

/// Column order of the station CSV/GeoJSON properties allowlist.
pub const STATION_EXPORT_COLUMNS: &[&str] = &[
    "id",
    "station_name",
    "callsign",
    "station_kind",
    "network_type",
    "source_type",
    "status",
    "lat",
    "lon",
    "location_name",
    "location_precision",
    "teryt_code",
    "valid_to",
    "data_quality",
];

/// Column order of the live repeater CSV/GeoJSON properties allowlist.
pub const REPEATER_EXPORT_COLUMNS: &[&str] = &[
    "id",
    "callsign",
    "name",
    "source_type",
    "freq_tx_hz",
    "freq_rx_hz",
    "mode",
    "status",
    "lat",
    "lon",
    "location_name",
    "last_seen_at",
];

/// Supported export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    GeoJson,
    Csv,
    Kml,
    Gpx,
}

impl ExportFormat {
    /// Parses the `format` query parameter; blank or absent defaults to GeoJSON.
    pub fn from_query(value: Option<&str>) -> Result<Self, ApiError> {
        match value.unwrap_or("geojson").trim() {
            "" | "geojson" => Ok(Self::GeoJson),
            "csv" => Ok(Self::Csv),
            "kml" => Ok(Self::Kml),
            "gpx" => Ok(Self::Gpx),
            _ => Err(ApiError::bad_request(
                "format must be one of geojson, csv, kml, gpx",
            )),
        }
    }

    /// The response `Content-Type`.
    pub fn content_type(self) -> &'static str {
        match self {
            Self::GeoJson => "application/geo+json",
            Self::Csv => "text/csv; charset=utf-8",
            Self::Kml => "application/vnd.google-earth.kml+xml",
            Self::Gpx => "application/gpx+xml",
        }
    }

    /// The attachment file extension.
    pub fn extension(self) -> &'static str {
        match self {
            Self::GeoJson => "geojson",
            Self::Csv => "csv",
            Self::Kml => "kml",
            Self::Gpx => "gpx",
        }
    }

    /// The media type a client should send in `Accept`.
    pub fn accept_header(self) -> &'static str {
        match self {
            Self::GeoJson => "application/geo+json",
            Self::Csv => "text/csv",
            Self::Kml => "application/vnd.google-earth.kml+xml",
            Self::Gpx => "application/gpx+xml",
        }
    }
}

/// A generic point feature used by the shared renderers.
///
/// `properties` is ordered and carries the safe export fields: CSV writes its
/// keys as the header, GeoJSON writes it as the feature properties, while
/// KML/GPX use only `name` and `subtitle`.
#[derive(Debug, Clone, PartialEq)]
pub struct PointExportRow {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub properties: Vec<(&'static str, String)>,
}

/// Quotes a CSV field when it contains a comma, quote, CR, or LF.
pub fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Escapes text and attributes for XML 1.0.
///
/// The five reserved characters are escaped and characters illegal in XML 1.0
/// (C0 controls other than tab/LF/CR, U+FFFE, U+FFFF, and surrogates, which
/// Rust strings cannot contain) are dropped. Valid whitespace and printable
/// Unicode are preserved.
pub fn xml_escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars().filter(|character| is_xml_char(*character)) {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

fn is_xml_char(character: char) -> bool {
    matches!(
        character,
        '\u{9}'
            | '\u{A}'
            | '\u{D}'
            | '\u{20}'..='\u{D7FF}'
            | '\u{E000}'..='\u{FFFD}'
            | '\u{10000}'..='\u{10FFFF}'
    )
}

/// Builds a safe `Content-Disposition` attachment header.
///
/// Only `[A-Za-z0-9._-]` characters survive; everything else becomes `_`.
pub fn content_disposition(filename: &str) -> String {
    let mut safe = String::with_capacity(filename.len());
    for character in filename.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
            safe.push(character);
        } else {
            safe.push('_');
        }
    }
    if safe.is_empty() {
        safe.push_str("export");
    }
    format!("attachment; filename=\"{safe}\"")
}

/// Renders point features using an explicit CSV header/column list.
///
/// Returns `(content_type, body)`.
pub fn render_points_with_columns(
    format: ExportFormat,
    features: &[PointExportRow],
    columns: &[&str],
) -> Result<(String, String), ApiError> {
    let body = match format {
        ExportFormat::Csv => render_csv(features, columns),
        ExportFormat::GeoJson => render_geojson(features)?,
        ExportFormat::Kml => render_kml(features),
        ExportFormat::Gpx => render_gpx(features),
    };
    Ok((format.content_type().to_string(), body))
}

fn render_csv(features: &[PointExportRow], columns: &[&str]) -> String {
    let mut output = String::new();
    let header = columns
        .iter()
        .map(|column| csv_field(column))
        .collect::<Vec<_>>()
        .join(",");
    output.push_str(&header);
    output.push('\n');

    for feature in features {
        let row = columns
            .iter()
            .map(|column| csv_field(&column_value(feature, column)))
            .collect::<Vec<_>>()
            .join(",");
        output.push_str(&row);
        output.push('\n');
    }

    output
}

fn column_value(feature: &PointExportRow, column: &str) -> String {
    if let Some((_, value)) = feature.properties.iter().find(|(key, _)| *key == column) {
        return value.clone();
    }

    match column {
        "id" => feature.id.clone(),
        "name" => feature.name.clone(),
        "subtitle" => feature.subtitle.clone(),
        "lat" => feature
            .lat
            .filter(|value| value.is_finite())
            .map(|value| value.to_string())
            .unwrap_or_default(),
        "lon" => feature
            .lon
            .filter(|value| value.is_finite())
            .map(|value| value.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn render_geojson(features: &[PointExportRow]) -> Result<String, ApiError> {
    let features_json: Vec<Value> = features
        .iter()
        .map(|feature| {
            let geometry = match valid_coordinates(feature) {
                Some((lat, lon)) => json!({
                    "type": "Point",
                    "coordinates": [lon, lat],
                }),
                None => Value::Null,
            };
            let mut properties = serde_json::Map::new();
            for (key, value) in &feature.properties {
                properties.insert((*key).to_string(), Value::String(value.clone()));
            }
            json!({
                "type": "Feature",
                "geometry": geometry,
                "properties": Value::Object(properties),
            })
        })
        .collect();

    let document = json!({
        "type": "FeatureCollection",
        "features": features_json,
    });
    serde_json::to_string(&document).map_err(|error| {
        tracing::error!(%error, "export GeoJSON rendering failed");
        ApiError::internal("export rendering failed")
    })
}

fn render_kml(features: &[PointExportRow]) -> String {
    let mut output = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <kml xmlns=\"http://www.opengis.net/kml/2.2\">\n\
         \x20\x20<Document>\n\
         \x20\x20\x20\x20<name>RF Platform</name>\n",
    );

    for feature in features {
        let Some((lat, lon)) = valid_coordinates(feature) else {
            continue;
        };
        let _ = writeln!(output, "    <Placemark>");
        let _ = writeln!(output, "      <name>{}</name>", xml_escape(&feature.name));
        let _ = writeln!(
            output,
            "      <description>{}</description>",
            xml_escape(&feature.subtitle)
        );
        let _ = writeln!(output, "      <Point>");
        let _ = writeln!(output, "        <coordinates>{lon},{lat},0</coordinates>");
        let _ = writeln!(output, "      </Point>");
        let _ = writeln!(output, "    </Placemark>");
    }

    output.push_str("  </Document>\n</kml>\n");
    output
}

fn render_gpx(features: &[PointExportRow]) -> String {
    let mut output = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <gpx version=\"1.1\" creator=\"RF Platform\" \
         xmlns=\"http://www.topografix.com/GPX/1/1\">\n",
    );

    for feature in features {
        let Some((lat, lon)) = valid_coordinates(feature) else {
            continue;
        };
        let _ = writeln!(output, "  <wpt lat=\"{lat}\" lon=\"{lon}\">");
        let _ = writeln!(output, "    <name>{}</name>", xml_escape(&feature.name));
        let _ = writeln!(output, "    <desc>{}</desc>", xml_escape(&feature.subtitle));
        let _ = writeln!(output, "  </wpt>");
    }

    output.push_str("</gpx>\n");
    output
}

fn valid_coordinates(feature: &PointExportRow) -> Option<(f64, f64)> {
    match (feature.lat, feature.lon) {
        (Some(lat), Some(lon)) if lat.is_finite() && lon.is_finite() => Some((lat, lon)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;

    const TEST_COLUMNS: &[&str] = &["id", "station_name", "station_kind", "status", "lat", "lon"];

    fn sample_row() -> PointExportRow {
        PointExportRow {
            id: "00000000-0000-0000-0000-000000000001".to_string(),
            name: "Alpha, \"Quoted\" & <Name>".to_string(),
            subtitle: "kind=FB; status=ACTIVE".to_string(),
            lat: Some(52.2297),
            lon: Some(21.0122),
            properties: vec![
                ("id", "00000000-0000-0000-0000-000000000001".to_string()),
                ("station_name", "Alpha, \"Quoted\" & <Name>".to_string()),
                ("station_kind", "FB".to_string()),
                ("status", "ACTIVE".to_string()),
                ("lat", "52.2297".to_string()),
                ("lon", "21.0122".to_string()),
            ],
        }
    }

    fn error_status(error: ApiError) -> StatusCode {
        error.into_response().status()
    }

    #[test]
    fn exports_format_defaults_to_geojson() {
        assert_eq!(
            ExportFormat::from_query(None).expect("default format"),
            ExportFormat::GeoJson
        );
        assert_eq!(
            ExportFormat::from_query(Some("")).expect("blank defaults"),
            ExportFormat::GeoJson
        );
        assert_eq!(
            ExportFormat::from_query(Some("  ")).expect("whitespace defaults"),
            ExportFormat::GeoJson
        );
    }

    #[test]
    fn exports_format_parses_allowlisted_values() {
        assert_eq!(
            ExportFormat::from_query(Some("geojson")).expect("geojson"),
            ExportFormat::GeoJson
        );
        assert_eq!(
            ExportFormat::from_query(Some("csv")).expect("csv"),
            ExportFormat::Csv
        );
        assert_eq!(
            ExportFormat::from_query(Some("kml")).expect("kml"),
            ExportFormat::Kml
        );
        assert_eq!(
            ExportFormat::from_query(Some("gpx")).expect("gpx"),
            ExportFormat::Gpx
        );
        assert_eq!(
            ExportFormat::from_query(Some(" csv ")).expect("trimmed csv"),
            ExportFormat::Csv
        );
    }

    #[test]
    fn exports_format_rejects_unknown_values_with_bad_request() {
        for value in ["json", "xml", "GEJSON", "CSV", "html", "csv,geojson"] {
            let error = ExportFormat::from_query(Some(value)).expect_err(value);
            assert_eq!(error_status(error), StatusCode::BAD_REQUEST, "{value}");
        }
    }

    #[test]
    fn exports_format_metadata_is_stable() {
        assert_eq!(ExportFormat::GeoJson.content_type(), "application/geo+json");
        assert_eq!(ExportFormat::GeoJson.extension(), "geojson");
        assert_eq!(
            ExportFormat::GeoJson.accept_header(),
            "application/geo+json"
        );

        assert_eq!(ExportFormat::Csv.content_type(), "text/csv; charset=utf-8");
        assert_eq!(ExportFormat::Csv.extension(), "csv");
        assert_eq!(ExportFormat::Csv.accept_header(), "text/csv");

        assert_eq!(
            ExportFormat::Kml.content_type(),
            "application/vnd.google-earth.kml+xml"
        );
        assert_eq!(ExportFormat::Kml.extension(), "kml");
        assert_eq!(
            ExportFormat::Kml.accept_header(),
            "application/vnd.google-earth.kml+xml"
        );

        assert_eq!(ExportFormat::Gpx.content_type(), "application/gpx+xml");
        assert_eq!(ExportFormat::Gpx.extension(), "gpx");
        assert_eq!(ExportFormat::Gpx.accept_header(), "application/gpx+xml");
    }

    #[test]
    fn exports_csv_field_quotes_only_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field(""), "");
        assert_eq!(csv_field("with space"), "with space");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("line\nbreak"), "\"line\nbreak\"");
        assert_eq!(csv_field("carriage\rreturn"), "\"carriage\rreturn\"");
        assert_eq!(csv_field("a,\"b\"\r\nc"), "\"a,\"\"b\"\"\r\nc\"");
    }

    #[test]
    fn exports_xml_escape_covers_all_reserved_characters() {
        assert_eq!(
            xml_escape("A & B <x> \"q\" 'a'"),
            "A &amp; B &lt;x&gt; &quot;q&quot; &apos;a&apos;"
        );
        assert_eq!(xml_escape("plain"), "plain");
        assert_eq!(xml_escape("&lt;"), "&amp;lt;");
    }

    #[test]
    fn exports_content_disposition_keeps_only_safe_filename_characters() {
        assert_eq!(
            content_disposition("rf-stations-20261217.geojson"),
            "attachment; filename=\"rf-stations-20261217.geojson\""
        );
        assert_eq!(
            content_disposition("evil\"name\r\nX-Injected: 1.csv"),
            "attachment; filename=\"evil_name__X-Injected__1.csv\""
        );
        assert_eq!(
            content_disposition("../../etc/passwd"),
            "attachment; filename=\".._.._etc_passwd\""
        );
        assert_eq!(content_disposition(""), "attachment; filename=\"export\"");
    }

    #[test]
    fn exports_render_points_csv_has_header_and_quoted_values() {
        let rows = vec![sample_row()];
        let (content_type, body) = render_points_with_columns(
            ExportFormat::Csv,
            &rows,
            &["id", "station_name", "station_kind", "status", "lat", "lon"],
        )
        .expect("csv renders");
        assert_eq!(content_type, "text/csv; charset=utf-8");
        let lines: Vec<&str> = body.lines().collect();
        assert_eq!(lines.len(), 2, "{body:?}");
        assert_eq!(lines[0], "id,station_name,station_kind,status,lat,lon");
        assert_eq!(
            lines[1],
            "00000000-0000-0000-0000-000000000001,\"Alpha, \"\"Quoted\"\" & <Name>\",FB,ACTIVE,52.2297,21.0122"
        );
    }

    #[test]
    fn exports_render_points_geojson_is_feature_collection() {
        let rows = vec![sample_row()];
        let (content_type, body) =
            render_points_with_columns(ExportFormat::GeoJson, &rows, TEST_COLUMNS)
                .expect("geojson renders");
        assert_eq!(content_type, "application/geo+json");
        let value: serde_json::Value = serde_json::from_str(&body).expect("valid JSON");
        assert_eq!(value["type"], "FeatureCollection");
        assert_eq!(value["features"][0]["type"], "Feature");
        assert_eq!(value["features"][0]["geometry"]["type"], "Point");
        assert_eq!(value["features"][0]["geometry"]["coordinates"][0], 21.0122);
        assert_eq!(value["features"][0]["geometry"]["coordinates"][1], 52.2297);
        assert_eq!(
            value["features"][0]["properties"]["station_name"],
            "Alpha, \"Quoted\" & <Name>"
        );
    }

    #[test]
    fn exports_render_points_kml_and_gpx_escape_xml() {
        let rows = vec![sample_row()];

        let (content_type, kml) =
            render_points_with_columns(ExportFormat::Kml, &rows, TEST_COLUMNS).expect("kml");
        assert_eq!(content_type, "application/vnd.google-earth.kml+xml");
        assert!(kml.contains("<?xml"), "{kml}");
        assert!(kml.contains("<kml"), "{kml}");
        assert!(
            kml.contains("Alpha, &quot;Quoted&quot; &amp; &lt;Name&gt;"),
            "{kml}"
        );
        assert!(!kml.contains("Alpha, \"Quoted\""), "{kml}");
        assert!(
            kml.contains("<coordinates>21.0122,52.2297,0</coordinates>"),
            "{kml}"
        );

        let (content_type, gpx) =
            render_points_with_columns(ExportFormat::Gpx, &rows, TEST_COLUMNS).expect("gpx");
        assert_eq!(content_type, "application/gpx+xml");
        assert!(gpx.contains("<?xml"), "{gpx}");
        assert!(gpx.contains("<gpx"), "{gpx}");
        assert!(
            gpx.contains("<wpt lat=\"52.2297\" lon=\"21.0122\">"),
            "{gpx}"
        );
        assert!(
            gpx.contains("Alpha, &quot;Quoted&quot; &amp; &lt;Name&gt;"),
            "{gpx}"
        );
    }

    #[test]
    fn exports_render_points_handles_missing_location() {
        let mut row = sample_row();
        row.lat = None;
        row.lon = None;
        let rows = vec![row];

        let (_, geojson) = render_points_with_columns(ExportFormat::GeoJson, &rows, TEST_COLUMNS)
            .expect("geojson");
        let value: serde_json::Value = serde_json::from_str(&geojson).expect("valid JSON");
        assert_eq!(value["features"].as_array().expect("features").len(), 1);
        assert!(value["features"][0]["geometry"].is_null());

        let (_, kml) =
            render_points_with_columns(ExportFormat::Kml, &rows, TEST_COLUMNS).expect("kml");
        assert!(!kml.contains("<Placemark>"), "{kml}");
        assert!(kml.contains("<Document>"), "{kml}");

        let (_, gpx) =
            render_points_with_columns(ExportFormat::Gpx, &rows, TEST_COLUMNS).expect("gpx");
        assert!(!gpx.contains("<wpt"), "{gpx}");
    }

    #[test]
    fn exports_xml_strips_invalid_control_characters_from_kml_and_gpx() {
        let mut row = sample_row();
        row.name = "Name\u{0000}\u{0001} & <ok> \u{0008}\u{000B}".to_string();
        row.subtitle = "sub\u{0002}\u{001F} text\ttab\nline".to_string();
        let rows = vec![row];

        for format in [ExportFormat::Kml, ExportFormat::Gpx] {
            let (_, body) = render_points_with_columns(format, &rows, TEST_COLUMNS)
                .expect("xml point format renders");
            for invalid in [
                '\u{0000}', '\u{0001}', '\u{0002}', '\u{0008}', '\u{000B}', '\u{001F}',
            ] {
                assert!(!body.contains(invalid), "invalid {invalid:?} in {body:?}");
            }
            assert!(body.contains("Name &amp; &lt;ok&gt;"), "{body}");
            assert!(body.contains("sub text\ttab\nline"), "{body}");
        }
    }
}
