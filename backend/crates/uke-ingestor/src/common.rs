//! Shared readers for CSV and XLSX source files.
//!
//! Legacy UKE/PLK files mix UTF-8 with and without a byte-order mark, Windows-1250
//! CSV exports, and XLSX workbooks whose headers contain newlines or extra
//! whitespace. The helpers here normalize those differences before the
//! source-specific parsers see the data.

use std::collections::HashMap;
use std::io::Cursor;

use calamine::{Data, Reader, open_workbook_auto_from_rs};
use chrono::NaiveDate;
use core_models::dates::parse_date;

use crate::error::{IngestError, Result};

/// A delimited text table with trimmed headers and values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvTable {
    /// Header row, in column order.
    pub headers: Vec<String>,
    /// Data rows, in file order.
    pub rows: Vec<Vec<String>>,
}

/// An XLSX table whose header was found on the first non-empty row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct XlsxTable {
    /// Normalized headers, in column order.
    pub headers: Vec<String>,
    /// Data rows keyed by normalized header.
    pub rows: Vec<HashMap<String, Cell>>,
}

/// One XLSX cell.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell(Data);

impl Cell {
    /// Wraps a calamine cell value.
    pub fn new(data: Data) -> Self {
        Self(data)
    }

    /// Returns the cell as text when it has a textual or scalar value.
    pub fn as_string(&self) -> Option<String> {
        match &self.0 {
            Data::String(value) => Some(value.clone()),
            Data::Int(value) => Some(value.to_string()),
            Data::Float(value) => Some(value.to_string()),
            Data::Bool(value) => Some(value.to_string()),
            Data::DateTime(value) => value
                .as_datetime()
                .map(|datetime| datetime.date().to_string()),
            Data::DateTimeIso(value) | Data::DurationIso(value) => Some(value.clone()),
            Data::Error(_) | Data::Empty => None,
        }
    }

    /// Returns the cell as a number, accepting comma or dot decimals.
    pub fn as_f64(&self) -> Option<f64> {
        match &self.0 {
            Data::Int(value) => Some(*value as f64),
            Data::Float(value) => Some(*value),
            Data::String(value) => parse_number(value),
            _ => None,
        }
    }

    /// Returns the cell as a number only when it is stored as a numeric cell.
    ///
    /// Unlike [`Cell::as_f64`], numeric-looking text stays text, so raw source
    /// payloads keep the original cell type.
    pub fn as_number(&self) -> Option<f64> {
        match &self.0 {
            Data::Int(value) => Some(*value as f64),
            Data::Float(value) => Some(*value),
            _ => None,
        }
    }

    /// Returns the cell as a date.
    ///
    /// Excel date cells use calamine's datetime conversion; text cells fall
    /// back to the shared date parser.
    pub fn as_date(&self) -> Option<NaiveDate> {
        match &self.0 {
            Data::DateTime(value) => value.as_datetime().map(|datetime| datetime.date()),
            Data::DateTimeIso(value) => parse_date(value).ok(),
            Data::String(value) => parse_date(value).ok(),
            _ => None,
        }
    }

    /// Reports whether the cell is empty or contains only whitespace.
    pub fn is_blank(&self) -> bool {
        match &self.0 {
            Data::Empty => true,
            Data::String(value) => value.trim().is_empty(),
            _ => false,
        }
    }
}

impl From<Data> for Cell {
    fn from(data: Data) -> Self {
        Self(data)
    }
}

impl From<&str> for Cell {
    fn from(value: &str) -> Self {
        Self(Data::String(value.to_string()))
    }
}

impl From<String> for Cell {
    fn from(value: String) -> Self {
        Self(Data::String(value))
    }
}

impl From<f64> for Cell {
    fn from(value: f64) -> Self {
        Self(Data::Float(value))
    }
}

/// Converts a source cell to its JSON representation.
///
/// Numeric cells become JSON numbers and date cells become ISO date strings;
/// text (including numeric-looking text) stays a string. Blank cells are
/// omitted.
pub(crate) fn cell_to_json(cell: &Cell) -> Option<serde_json::Value> {
    if cell.is_blank() {
        return None;
    }
    if let Some(number) = cell.as_number() {
        return Some(serde_json::Value::from(number));
    }
    let value = cell.as_string()?;
    if value.trim().is_empty() {
        return None;
    }
    Some(serde_json::Value::String(value))
}

/// Decodes source bytes as UTF-8 (stripping a BOM) or a detected legacy
/// encoding.
///
/// UKE and PLK exports are commonly Windows-1250, so `chardetng` picks the
/// encoding when the bytes are not valid UTF-8.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(&bytes[bom_len..]);
        return text.into_owned();
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }

    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    let encoding = detector.guess(None, chardetng::Utf8Detection::Deny);
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

/// Reads a delimited text table, detecting its encoding and delimiter.
///
/// The delimiter is the one that appears most often on the first non-empty
/// line: `;` or `,`. Files with neither separator are rejected.
pub fn read_csv_table(bytes: &[u8]) -> Result<CsvTable> {
    let text = decode_text(bytes);
    let delimiter = detect_delimiter(&text)?;

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(true)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());

    let headers = reader
        .headers()
        .map_err(|error| IngestError::Parse(format!("invalid CSV header: {error}")))?
        .iter()
        .map(str::to_string)
        .collect();

    let mut rows = Vec::new();
    for record in reader.records() {
        let record =
            record.map_err(|error| IngestError::Parse(format!("invalid CSV row: {error}")))?;
        rows.push(record.iter().map(str::to_string).collect());
    }

    Ok(CsvTable { headers, rows })
}

/// Reads the first worksheet of an XLSX workbook as raw rows.
pub fn read_xlsx_sheet(bytes: &[u8]) -> Result<Vec<Vec<Cell>>> {
    read_xlsx_sheet_optional(bytes, None)
}

/// Reads a named worksheet of an XLSX workbook as raw rows.
pub fn read_xlsx_sheet_named(bytes: &[u8], sheet_name: &str) -> Result<Vec<Vec<Cell>>> {
    read_xlsx_sheet_optional(bytes, Some(sheet_name))
}

fn read_xlsx_sheet_optional(bytes: &[u8], sheet_name: Option<&str>) -> Result<Vec<Vec<Cell>>> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|error| IngestError::Parse(format!("invalid XLSX workbook: {error}")))?;

    let name = match sheet_name {
        Some(name) => name.to_string(),
        None => workbook
            .sheet_names()
            .into_iter()
            .next()
            .ok_or_else(|| IngestError::Parse("XLSX workbook has no worksheets".to_string()))?,
    };

    let range = workbook
        .worksheet_range(&name)
        .map_err(|error| IngestError::Parse(format!("invalid XLSX sheet {name:?}: {error}")))?;

    Ok(range
        .rows()
        .map(|row| row.iter().cloned().map(Cell).collect())
        .collect())
}

/// Reads every worksheet of an XLSX workbook as raw rows.
pub fn read_xlsx_sheets(bytes: &[u8]) -> Result<Vec<(String, Vec<Vec<Cell>>)>> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes.to_vec()))
        .map_err(|error| IngestError::Parse(format!("invalid XLSX workbook: {error}")))?;

    let names = workbook.sheet_names();
    let mut sheets = Vec::with_capacity(names.len());
    for name in names {
        let range = workbook
            .worksheet_range(&name)
            .map_err(|error| IngestError::Parse(format!("invalid XLSX sheet {name:?}: {error}")))?;
        let rows = range
            .rows()
            .map(|row| row.iter().cloned().map(Cell).collect())
            .collect();
        sheets.push((name, rows));
    }

    Ok(sheets)
}

/// Reads an XLSX table whose header is the first row with at least three
/// non-empty cells.
///
/// Headers are trimmed, lowercased, and have their whitespace (including
/// newlines) collapsed. Rows where every cell is blank are skipped.
pub fn read_xlsx_table(bytes: &[u8]) -> Result<XlsxTable> {
    let rows = read_xlsx_sheet(bytes)?;
    xlsx_table_from_rows(rows)
}

/// Reads a named XLSX sheet as a table; see [`read_xlsx_table`].
pub fn read_xlsx_table_named(bytes: &[u8], sheet_name: &str) -> Result<XlsxTable> {
    let rows = read_xlsx_sheet_named(bytes, sheet_name)?;
    xlsx_table_from_rows(rows)
}

fn xlsx_table_from_rows(rows: Vec<Vec<Cell>>) -> Result<XlsxTable> {
    let header_index = rows
        .iter()
        .position(|row| row.iter().filter(|cell| !cell.is_blank()).count() >= 3)
        .ok_or_else(|| {
            IngestError::Parse("XLSX sheet has no header row with at least 3 columns".to_string())
        })?;

    let headers: Vec<String> = rows[header_index]
        .iter()
        .map(|cell| {
            cell.as_string()
                .map(|value| normalize_header(&value))
                .unwrap_or_default()
        })
        .collect();

    let mut table = XlsxTable {
        headers: headers.clone(),
        rows: Vec::new(),
    };

    for row in rows.into_iter().skip(header_index + 1) {
        if row.iter().all(Cell::is_blank) {
            continue;
        }

        let mut values = HashMap::new();
        for (header, cell) in headers.iter().zip(row) {
            if header.is_empty() {
                continue;
            }
            values.entry(header.clone()).or_insert(cell);
        }
        table.rows.push(values);
    }

    Ok(table)
}

/// Normalizes an XLSX header: strips a BOM, collapses whitespace (including
/// newlines), and lowercases.
fn normalize_header(raw: &str) -> String {
    raw.replace('\u{feff}', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Parses a decimal number that may use a comma or spaces as separators.
fn parse_number(raw: &str) -> Option<f64> {
    let normalized: String = raw
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '\u{a0}')
        .map(|character| if character == ',' { '.' } else { character })
        .collect();
    normalized.parse().ok()
}

fn detect_delimiter(text: &str) -> Result<u8> {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| IngestError::Parse("CSV file is empty".to_string()))?;

    let semicolons = line.matches(';').count();
    let commas = line.matches(',').count();

    if semicolons == 0 && commas == 0 {
        return Err(IngestError::Parse(
            "could not detect CSV delimiter; expected ';' or ','".to_string(),
        ));
    }

    Ok(if semicolons >= commas { b';' } else { b',' })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_both_delimiters() {
        assert_eq!(detect_delimiter("a;b;c").unwrap(), b';');
        assert_eq!(detect_delimiter("a,b,c").unwrap(), b',');
        assert!(detect_delimiter("abc").is_err());
    }

    #[test]
    fn normalizes_headers() {
        assert_eq!(normalize_header("  Data\nważności "), "data ważności");
        assert_eq!(normalize_header("A\t B"), "a b");
    }

    #[test]
    fn parses_numbers() {
        assert_eq!(parse_number("12,5"), Some(12.5));
        assert_eq!(parse_number(" 1 234.50 "), Some(1234.5));
        assert_eq!(parse_number("x"), None);
    }

    #[test]
    fn distinguishes_numeric_cells_from_numeric_text() {
        assert_eq!(Cell::from(12.5).as_number(), Some(12.5));
        assert_eq!(Cell::from(12.5).as_f64(), Some(12.5));
        assert_eq!(Cell::from("12.5").as_number(), None);
        assert_eq!(Cell::from("12.5").as_f64(), Some(12.5));
    }

    #[test]
    fn cell_to_json_keeps_numeric_cells_as_numbers() {
        use serde_json::json;

        assert_eq!(
            cell_to_json(&Cell::new(Data::Int(5))),
            Some(json!(5.0)),
            "integer cells must become JSON numbers"
        );
        assert_eq!(
            cell_to_json(&Cell::new(Data::Float(12.5))),
            Some(json!(12.5)),
            "float cells must become JSON numbers"
        );
    }

    #[test]
    fn cell_to_json_keeps_numeric_text_as_string() {
        use serde_json::json;

        assert_eq!(
            cell_to_json(&Cell::from("12.5")),
            Some(json!("12.5")),
            "numeric-looking text must stay a JSON string"
        );
        assert_eq!(
            cell_to_json(&Cell::from("00123")),
            Some(json!("00123")),
            "leading zeros must survive because the cell is text"
        );
    }

    #[test]
    fn cell_to_json_renders_dates_as_iso_strings() {
        use calamine::{ExcelDateTime, ExcelDateTimeType};
        use serde_json::json;

        // Excel serial 46397 is 2027-01-10 in the 1900 date system.
        let datetime = ExcelDateTime::new(46397.0, ExcelDateTimeType::DateTime, false);
        assert_eq!(
            cell_to_json(&Cell::new(Data::DateTime(datetime))),
            Some(json!("2027-01-10"))
        );
        assert_eq!(
            cell_to_json(&Cell::new(Data::DateTimeIso("2027-01-10".to_string()))),
            Some(json!("2027-01-10"))
        );
    }

    #[test]
    fn cell_to_json_renders_bools_as_strings() {
        use serde_json::json;

        assert_eq!(
            cell_to_json(&Cell::new(Data::Bool(true))),
            Some(json!("true"))
        );
        assert_eq!(
            cell_to_json(&Cell::new(Data::Bool(false))),
            Some(json!("false"))
        );
    }

    #[test]
    fn cell_to_json_omits_blank_and_error_cells() {
        use calamine::CellErrorType;

        assert_eq!(cell_to_json(&Cell::new(Data::Empty)), None);
        assert_eq!(cell_to_json(&Cell::from("   ")), None);
        assert_eq!(cell_to_json(&Cell::from("\t\n")), None);
        assert_eq!(
            cell_to_json(&Cell::new(Data::Error(CellErrorType::Div0))),
            None
        );
    }
}
