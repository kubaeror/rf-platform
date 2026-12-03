//! Minimal, streaming XLSX reader.
//!
//! Only the workbook metadata (`xl/workbook.xml`), its relationship map and
//! `xl/sharedStrings.xml` are kept in memory. Worksheet XML is decompressed and
//! parsed one row at a time, so a 179 MB workbook does not have to fit in RAM.
//! The outer ZIP of the UKE equipment register is *not* read here: callers
//! extract each `*.xlsx` member to a temporary file and pass that file in.

use std::collections::HashMap;
use std::io::{BufReader, Read, Seek};

use anyhow::{Context, Result, anyhow, bail};
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use serde_json::{Value, json};
use zip::ZipArchive;

/// One worksheet cell value.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    Number(f64),
    Bool(bool),
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    /// Text representation, using an integer form for whole numbers. Text
    /// cells are returned verbatim so leading zeroes and slashes survive.
    pub fn as_text(&self) -> Option<String> {
        match self {
            Self::Empty => None,
            Self::Text(value) => Some(value.clone()),
            Self::Number(value) => Some(format_number(*value)),
            Self::Bool(value) => Some(value.to_string()),
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            Self::Text(value) => value
                .replace(['\u{a0}', ' '], "")
                .replace(',', ".")
                .parse()
                .ok(),
            Self::Bool(_) | Self::Empty => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number(value)
                if value.is_finite() && value.fract() == 0.0 && value.abs() <= i64::MAX as f64 =>
            {
                Some(*value as i64)
            }
            Self::Number(_) => None,
            Self::Text(value) => value.trim().parse().ok(),
            Self::Bool(_) | Self::Empty => None,
        }
    }

    /// JSON representation used for `raw` snapshots.
    pub fn to_json(&self) -> Value {
        match self {
            Self::Empty => Value::Null,
            Self::Text(value) => Value::String(value.clone()),
            Self::Bool(value) => json!(value),
            Self::Number(value)
                if value.is_finite()
                    && value.fract() == 0.0
                    && value.abs() < 9_000_000_000_000_000.0 =>
            {
                json!(*value as i64)
            }
            Self::Number(value) => json!(value),
        }
    }
}

/// A streaming workbook reader.
pub struct Workbook<R: Read + Seek> {
    archive: ZipArchive<R>,
    /// Sheet name -> ZIP member path, in workbook order.
    sheets: Vec<(String, String)>,
    shared_strings: Vec<String>,
}

impl<R: Read + Seek> Workbook<R> {
    pub fn open(reader: R) -> Result<Self> {
        let mut archive = ZipArchive::new(reader).context("invalid XLSX ZIP archive")?;
        let sheets = read_sheets(&mut archive)?;
        let shared_strings = read_shared_strings(&mut archive)?;
        Ok(Self {
            archive,
            sheets,
            shared_strings,
        })
    }

    pub fn sheet_names(&self) -> impl Iterator<Item = &str> {
        self.sheets.iter().map(|(name, _)| name.as_str())
    }

    /// Calls `f(row_number, cells)` for every `<row>` in `sheet`. Row numbers
    /// are the source's one-based Excel row numbers. Missing cells are
    /// `Cell::Empty`, and trailing empty cells are omitted.
    pub fn for_each_row(
        &mut self,
        sheet: &str,
        mut f: impl FnMut(usize, Vec<Cell>) -> Result<()>,
    ) -> Result<()> {
        let path = self
            .sheets
            .iter()
            .find(|(name, _)| name == sheet)
            .map(|(_, path)| path.clone())
            .ok_or_else(|| anyhow!("XLSX workbook has no sheet {sheet:?}"))?;

        let Workbook {
            archive,
            shared_strings,
            ..
        } = self;
        let member = archive
            .by_name(&path)
            .with_context(|| format!("XLSX sheet {sheet:?} is missing from the archive"))?;
        let mut reader = Reader::from_reader(BufReader::new(member));
        let mut buffer = Vec::new();
        let mut row: Option<RowState> = None;
        let mut last_row_number = 0usize;

        loop {
            let event = reader
                .read_event_into(&mut buffer)
                .with_context(|| format!("invalid XLSX sheet XML {path:?}"))?;
            match event {
                Event::Start(element) => {
                    if element.local_name().as_ref() == "row" {
                        handle_row_start(&element, &mut row, &mut last_row_number);
                    } else if let Some(state) = row.as_mut() {
                        state.handle_start(&element);
                    }
                }
                Event::Empty(element) => {
                    if element.local_name().as_ref() == "row" {
                        handle_row_start(&element, &mut row, &mut last_row_number);
                        if let Some(state) = row.take() {
                            f(state.index, state.cells)?;
                        }
                    } else if let Some(state) = row.as_mut() {
                        state.handle_empty(&element);
                    }
                }
                Event::Text(text) => {
                    if let Some(state) = row.as_mut() {
                        state.push_text(text.as_ref());
                    }
                }
                Event::CData(text) => {
                    if let Some(state) = row.as_mut() {
                        state.push_text(text.as_ref());
                    }
                }
                Event::GeneralRef(reference) => {
                    if let Some(state) = row.as_mut() {
                        state.push_reference(reference.as_ref())?;
                    }
                }
                Event::End(element) => {
                    let name = element.local_name();
                    if name.as_ref() == "row" {
                        if let Some(state) = row.take() {
                            f(state.index, state.cells)?;
                        }
                    } else if let Some(state) = row.as_mut() {
                        state.handle_end(name.as_ref(), shared_strings);
                    }
                }
                Event::Eof => break,
                _ => {}
            }
            buffer.clear();
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    None,
    Value,
    Text,
    Formula,
}

#[derive(Debug)]
struct CellState {
    column: usize,
    kind: Option<String>,
    value: String,
    text: String,
}

#[derive(Debug)]
struct RowState {
    index: usize,
    cells: Vec<Cell>,
    cell: Option<CellState>,
    next_column: usize,
    mode: Mode,
    phonetic_depth: usize,
}

impl RowState {
    fn new(index: usize) -> Self {
        Self {
            index,
            cells: Vec::new(),
            cell: None,
            next_column: 0,
            mode: Mode::None,
            phonetic_depth: 0,
        }
    }

    fn handle_start(&mut self, element: &BytesStart<'_>) {
        match element.local_name().as_ref() {
            "c" => {
                self.finish_cell();
                let column = attribute(element, "r")
                    .and_then(|reference| column_index(&reference))
                    .unwrap_or(self.next_column);
                self.next_column = column + 1;
                self.cell = Some(CellState {
                    column,
                    kind: attribute(element, "t"),
                    value: String::new(),
                    text: String::new(),
                });
            }
            "v" => self.mode = Mode::Value,
            "t" => {
                if self.phonetic_depth == 0 {
                    self.mode = Mode::Text;
                }
            }
            "f" => self.mode = Mode::Formula,
            "rPh" => self.phonetic_depth += 1,
            _ => {}
        }
    }

    fn handle_empty(&mut self, element: &BytesStart<'_>) {
        if element.local_name().as_ref() != "c" {
            return;
        }
        self.finish_cell();
        let column = attribute(element, "r")
            .and_then(|reference| column_index(&reference))
            .unwrap_or(self.next_column);
        self.next_column = column + 1;
        self.set_cell(column, Cell::Empty);
    }

    fn handle_end(&mut self, name: &str, shared_strings: &[String]) {
        match name {
            "v" | "t" | "f" => self.mode = Mode::None,
            "rPh" => self.phonetic_depth = self.phonetic_depth.saturating_sub(1),
            "c" => self.finish_cell_with(shared_strings),
            _ => {}
        }
    }

    fn push_text(&mut self, value: &str) {
        if self.phonetic_depth > 0 {
            return;
        }
        let Some(cell) = self.cell.as_mut() else {
            return;
        };
        match self.mode {
            Mode::Value => cell.value.push_str(value),
            Mode::Text => cell.text.push_str(value),
            Mode::None | Mode::Formula => {}
        }
    }

    fn push_reference(&mut self, reference: &str) -> Result<()> {
        if self.phonetic_depth > 0 {
            return Ok(());
        }
        let Some(cell) = self.cell.as_mut() else {
            return Ok(());
        };
        match self.mode {
            Mode::Value => push_reference(&mut cell.value, reference)?,
            Mode::Text => push_reference(&mut cell.text, reference)?,
            Mode::None | Mode::Formula => {}
        }
        Ok(())
    }

    fn finish_cell(&mut self) {
        if let Some(cell) = self.cell.take() {
            let column = cell.column;
            let value = finish_cell_value(cell, &[]);
            self.set_cell(column, value);
        }
    }

    fn finish_cell_with(&mut self, shared_strings: &[String]) {
        if let Some(cell) = self.cell.take() {
            let column = cell.column;
            let value = finish_cell_value(cell, shared_strings);
            self.set_cell(column, value);
        }
    }

    fn set_cell(&mut self, column: usize, value: Cell) {
        if self.cells.len() <= column {
            self.cells.resize(column + 1, Cell::Empty);
        }
        self.cells[column] = value;
    }
}

fn finish_cell_value(cell: CellState, shared_strings: &[String]) -> Cell {
    match cell.kind.as_deref() {
        Some("s") => {
            let index = cell.value.trim();
            if index.is_empty() {
                return Cell::Empty;
            }
            index
                .parse::<usize>()
                .ok()
                .and_then(|index| shared_strings.get(index))
                .cloned()
                .map(Cell::Text)
                .unwrap_or(Cell::Empty)
        }
        Some("inlineStr") => Cell::Text(cell.text),
        Some("str") => Cell::Text(cell.value),
        Some("b") => match cell.value.trim() {
            "1" | "true" | "TRUE" => Cell::Bool(true),
            "0" | "false" | "FALSE" => Cell::Bool(false),
            _ => Cell::Empty,
        },
        Some("e") => Cell::Text(cell.value),
        _ => {
            let value = cell.value.trim();
            if value.is_empty() {
                Cell::Empty
            } else {
                value
                    .parse::<f64>()
                    .map(Cell::Number)
                    .unwrap_or_else(|_| Cell::Text(cell.value))
            }
        }
    }
}

fn handle_row_start(
    element: &BytesStart<'_>,
    row: &mut Option<RowState>,
    last_row_number: &mut usize,
) {
    let index = attribute(element, "r")
        .and_then(|value| value.trim().parse::<usize>().ok())
        .unwrap_or_else(|| *last_row_number + 1);
    *last_row_number = index;
    *row = Some(RowState::new(index));
}

fn read_sheets<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<Vec<(String, String)>> {
    let workbook = read_member(archive, "xl/workbook.xml")?
        .ok_or_else(|| anyhow!("XLSX workbook has no xl/workbook.xml"))?;
    let relationships = read_member(archive, "xl/_rels/workbook.xml.rels")?
        .ok_or_else(|| anyhow!("XLSX workbook has no relationship map"))?;

    let mut targets = HashMap::new();
    let mut reader = Reader::from_reader(BufReader::new(relationships.as_slice()));
    let mut buffer = Vec::new();
    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .context("invalid XLSX relationship XML")?;
        match event {
            Event::Start(element) | Event::Empty(element) => {
                if element.local_name().as_ref() != "Relationship" {
                    buffer.clear();
                    continue;
                }
                let id = attribute(&element, "Id");
                let target = attribute(&element, "Target");
                if let (Some(id), Some(target)) = (id, target) {
                    targets.insert(id, normalize_target(&target));
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }

    let mut sheets = Vec::new();
    let mut reader = Reader::from_reader(BufReader::new(workbook.as_slice()));
    let mut buffer = Vec::new();
    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .context("invalid XLSX workbook XML")?;
        match event {
            Event::Start(element) | Event::Empty(element) => {
                if element.local_name().as_ref() != "sheet" {
                    buffer.clear();
                    continue;
                }
                let Some(name) = attribute(&element, "name") else {
                    buffer.clear();
                    continue;
                };
                let Some(id) = attribute(&element, "id") else {
                    buffer.clear();
                    continue;
                };
                let Some(target) = targets.get(&id) else {
                    bail!("XLSX sheet {name:?} has no relationship target");
                };
                sheets.push((name, target.clone()));
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }

    if sheets.is_empty() {
        bail!("XLSX workbook has no worksheets");
    }
    Ok(sheets)
}

fn read_shared_strings<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Result<Vec<String>> {
    let Some(xml) = read_member(archive, "xl/sharedStrings.xml")? else {
        return Ok(Vec::new());
    };
    let mut reader = Reader::from_reader(BufReader::new(xml.as_slice()));
    let mut buffer = Vec::new();
    let mut strings = Vec::new();
    let mut current: Option<String> = None;
    let mut mode = Mode::None;
    let mut phonetic_depth = 0usize;

    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .context("invalid XLSX shared strings XML")?;
        match event {
            Event::Start(element) => match element.local_name().as_ref() {
                "si" => current = Some(String::new()),
                "rPh" => phonetic_depth += 1,
                "t" if phonetic_depth == 0 => mode = Mode::Text,
                _ => {}
            },
            Event::Empty(element) => {
                if element.local_name().as_ref() == "si" {
                    strings.push(String::new());
                }
            }
            Event::Text(text) => {
                if phonetic_depth == 0
                    && mode == Mode::Text
                    && let Some(current) = current.as_mut()
                {
                    current.push_str(text.as_ref());
                }
            }
            Event::CData(text) => {
                if phonetic_depth == 0
                    && mode == Mode::Text
                    && let Some(current) = current.as_mut()
                {
                    current.push_str(text.as_ref());
                }
            }
            Event::GeneralRef(reference) => {
                if phonetic_depth == 0
                    && mode == Mode::Text
                    && let Some(current) = current.as_mut()
                {
                    push_reference(current, reference.as_ref())?;
                }
            }
            Event::End(element) => match element.local_name().as_ref() {
                "t" => mode = Mode::None,
                "rPh" => phonetic_depth = phonetic_depth.saturating_sub(1),
                "si" => {
                    if let Some(value) = current.take() {
                        strings.push(value);
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }

    Ok(strings)
}

fn read_member<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Result<Option<Vec<u8>>> {
    match archive.by_name(name) {
        Ok(mut member) => {
            let mut bytes = Vec::new();
            member
                .read_to_end(&mut bytes)
                .with_context(|| format!("could not read XLSX member {name:?}"))?;
            Ok(Some(bytes))
        }
        Err(zip::result::ZipError::FileNotFound) => Ok(None),
        Err(error) => Err(anyhow!(error).context(format!("could not open XLSX member {name:?}"))),
    }
}

fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    element
        .attributes()
        .filter_map(Result::ok)
        .find(|attribute| attribute.key.local_name().as_ref() == name)
        .and_then(|attribute| attribute.normalized_value(XmlVersion::Implicit1_0).ok())
        .map(|value| value.into_owned())
}

fn normalize_target(target: &str) -> String {
    let target = target.trim_start_matches('/');
    let combined = if target.starts_with("xl/") {
        target.to_string()
    } else {
        format!("xl/{target}")
    };
    let mut parts = Vec::new();
    for part in combined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    parts.join("/")
}

fn column_index(reference: &str) -> Option<usize> {
    let mut column = 0usize;
    let mut seen = false;
    for byte in reference.bytes() {
        if byte.is_ascii_uppercase() {
            column = column
                .checked_mul(26)?
                .checked_add((byte - b'A' + 1) as usize)?;
            seen = true;
        } else if byte.is_ascii_digit() {
            break;
        } else {
            return None;
        }
    }
    seen.then(|| column - 1)
}

fn push_reference(buffer: &mut String, reference: &str) -> Result<()> {
    match reference {
        "amp" => buffer.push('&'),
        "lt" => buffer.push('<'),
        "gt" => buffer.push('>'),
        "quot" => buffer.push('"'),
        "apos" => buffer.push('\''),
        _ if reference.starts_with("#x") => {
            let code = u32::from_str_radix(&reference[2..], 16).map_err(|error| {
                anyhow!("invalid XML character reference {reference:?}: {error}")
            })?;
            push_char(buffer, code)?;
        }
        _ if reference.starts_with('#') => {
            let code = reference[1..].parse::<u32>().map_err(|error| {
                anyhow!("invalid XML character reference {reference:?}: {error}")
            })?;
            push_char(buffer, code)?;
        }
        _ => {
            buffer.push('&');
            buffer.push_str(reference);
            buffer.push(';');
        }
    }
    Ok(())
}

fn push_char(buffer: &mut String, code: u32) -> Result<()> {
    let character = char::from_u32(code)
        .ok_or_else(|| anyhow!("invalid XML character reference code {code}"))?;
    buffer.push(character);
    Ok(())
}

fn format_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_000_000_000_000_000.0 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}
