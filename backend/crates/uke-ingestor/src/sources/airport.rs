//! Airport station snapshot parser.
//!
//! The UKE BIP airport snapshot is a single PDF whose `pdftotext -layout`
//! output is one row per licensed station: frequency in MHz, an optional
//! offset and channel width, an ITU emission designator, callsign, station
//! type and purpose, packed DMS coordinates, address, document number,
//! decision type, and valid-to date. Rows wrap across lines: a row starts with
//! a frequency and wrapped address/decision fragments can appear both above
//! and below it, so the main line is parsed on its own.

use chrono::NaiveDate;
use core_models::coords::parse_packed_coordinate;
use core_models::dates::parse_date;
use core_models::enums::{
    ChannelRole, DataQuality, LocationPrecision, ModulationSource, SourceType, StationKind,
    StationStatus,
};
use core_models::frequency::{FrequencyUnit, parse_frequency_hz};
use core_models::itu::{EmissionCode, parse_emission_code};
use core_models::models::{ChannelDraft, SourceDraft, StationDraft};

use crate::archive::{RawArchive, RawFile};
use crate::bip::UkeBipClient;
use crate::dane::Snapshot;
use crate::drafts::{ParseContext, ParseIssue, ParseResult, ParsedData, ParsedStation};
use crate::error::{IngestError, Result};
use crate::pdf;
use crate::pipeline::IngestContext;

/// One-word decision types accepted before the valid-to date.
const DECISION_TYPES: [&str; 2] = ["Pozwolenie", "Zezwolenie"];

/// Two-word decision types, in the order their words appear.
const DECISION_PAIRS: [(&str, &str); 2] = [("Decyzja", "zmieniająca"), ("Zmiana", "operatora")];

/// Station-type phrases used to split the callsign from the purpose.
///
/// Longer phrases must win when they start at the same position
/// (`radiodalmierz DME` over `radiodalmierz`).
const STATION_TYPES: [&str; 10] = [
    "radiolatarnia kierunku ILS",
    "radiolatarnia DVOR",
    "radiodalmierz DME",
    "radiolatarnia",
    "radiodalmierz",
    "nadawczo-odbiorcza",
    "nadawczo odbiorcza",
    "radiodalmierz VOR",
    "radiolatarnia NDB",
    "radiodalmierz TACAN",
];

/// Discovers the UKE BIP airport snapshot (`BIP_AIRPORT`).
pub async fn discover(ctx: &IngestContext) -> Result<Vec<Snapshot>> {
    Ok(UkeBipClient::new()
        .discover(&ctx.http)
        .await?
        .into_iter()
        .filter(|snapshot| snapshot.dataset_id == "BIP_AIRPORT")
        .collect())
}

/// Parses the airport PDF (or text) entry in a snapshot archive.
///
/// A `.pdf` entry is preferred; a plain-text entry is accepted so fixtures and
/// manually extracted `pdftotext` output can be parsed without Poppler.
pub fn parse(archive: &RawArchive, ctx: &ParseContext) -> Result<ParseResult> {
    let file = select_document(archive)?;
    let text = if is_pdf(&file.name) {
        pdf::extract_text(&file.bytes, &ctx.pdf_limits)?
    } else {
        decode_text(&file.bytes)
    };

    Ok(parse_lines(&pdf::parse_text(&text), &file.name, ctx))
}

/// Parses extracted airport text. This is the pure test seam: it touches
/// neither the filesystem nor the network.
pub fn parse_text(text: &str, ctx: &ParseContext) -> ParseResult {
    parse_lines(&pdf::parse_text(text), &ctx.snapshot.filename, ctx)
}

fn select_document(archive: &RawArchive) -> Result<&RawFile> {
    archive
        .files
        .iter()
        .find(|file| is_pdf(&file.name))
        .or_else(|| archive.files.iter().find(|file| is_txt(&file.name)))
        .ok_or_else(|| {
            let entries = archive
                .files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            IngestError::Parse(format!(
                "archive {} contains no PDF or text airport document; entries: [{entries}]",
                archive.snapshot.filename
            ))
        })
}

/// Joins continuation lines into records and parses each record.
fn parse_lines(lines: &[String], file: &str, ctx: &ParseContext) -> ParseResult {
    let mut stations = Vec::new();
    let mut issues = Vec::new();
    let mut rows_read = 0;
    let mut rows_skipped = 0;

    for (index, record) in records(lines).iter().enumerate() {
        if reached_limit(rows_read, ctx.limit) {
            break;
        }
        rows_read += 1;

        match parse_record(record, file, index + 1, ctx) {
            Ok((parsed, warnings)) => {
                for message in warnings {
                    issues.push(ParseIssue::warning(file, index + 1, message));
                }
                stations.push(parsed);
            }
            Err(message) => {
                rows_skipped += 1;
                issues.push(ParseIssue::skipped(file, index + 1, message));
            }
        }
    }

    ParseResult {
        data: ParsedData::Stations(stations),
        rows_read,
        rows_skipped,
        issues,
    }
}

/// A frequency row split from the layout.
///
/// `pdftotext -layout` can put wrapped fragments before or after the
/// frequency-starting line, so an interstitial line is shared between the
/// previous record's [`trailing`](Self::trailing) lines and the next record's
/// [`leading`](Self::leading) lines.
struct Record {
    /// Non-frequency lines before the main line.
    leading: Vec<String>,
    /// The frequency-starting line.
    main: String,
    /// Non-frequency lines after the main line.
    trailing: Vec<String>,
}

impl Record {
    /// Joins the main line with the lines after it, main line first.
    ///
    /// This is the legacy wrapped layout, where a row's remaining fields
    /// (including document/decision/date) can continue below the frequency.
    fn main_and_trailing(&self) -> String {
        let mut text = self.main.clone();
        for line in &self.trailing {
            text.push(' ');
            text.push_str(line);
        }
        collapse_whitespace(&text)
    }

    /// Returns every continuation token in reading order.
    fn continuation_tokens(&self) -> impl Iterator<Item = &str> {
        self.leading
            .iter()
            .chain(&self.trailing)
            .flat_map(|line| line.split_whitespace())
    }
}

/// Groups layout lines into one record per frequency-starting line.
fn records(lines: &[String]) -> Vec<Record> {
    let mut records = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut current: Option<(Vec<String>, String)> = None;

    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() || is_page_or_header(trimmed) {
            continue;
        }
        if is_page_number_line(
            trimmed,
            current.as_ref().map(|(_, main)| main.as_str()),
            &pending,
        ) {
            continue;
        }

        let starts_record = trimmed
            .split_whitespace()
            .next()
            .is_some_and(is_frequency_token);

        if starts_record {
            // Lines between two frequency rows may be the previous row's
            // trailing text or the next row's leading text; keep both.
            let leading = if current.is_some() {
                pending.clone()
            } else {
                Vec::new()
            };
            if let Some((leading, main)) = current.take() {
                records.push(Record {
                    leading,
                    main,
                    trailing: pending.clone(),
                });
            }
            pending.clear();
            current = Some((leading, trimmed.to_string()));
        } else if current.is_some() {
            pending.push(trimmed.to_string());
        }
    }

    if let Some((leading, main)) = current {
        records.push(Record {
            leading,
            main,
            trailing: pending,
        });
    }

    records
}

fn parse_record(
    record: &Record,
    file: &str,
    row: usize,
    ctx: &ParseContext,
) -> std::result::Result<(ParsedStation, Vec<String>), String> {
    let main_tokens: Vec<&str> = record.main.split_whitespace().collect();
    let Some(freq_token) = main_tokens.first().copied() else {
        return Err("empty record".to_string());
    };
    let freq_hz = parse_frequency_hz(freq_token, FrequencyUnit::MHz)
        .map_err(|error| format!("invalid frequency {freq_token:?}: {error}"))?;

    // The real PDF puts the complete document/decision/date tail on the main
    // line. Wrapped fixtures put it below the frequency instead, so only fall
    // back to joining the continuation lines when the main line is incomplete.
    let wrapped_decision = find_wrapped_decision(record);
    let main_has_tail = main_tokens.iter().any(|token| is_document_token(token))
        && (main_tokens
            .last()
            .is_some_and(|token| is_dotted_date(token) || is_decision_token(token))
            || wrapped_decision.is_some());

    let joined = record.main_and_trailing();
    let joined_tokens: Vec<&str> = joined.split_whitespace().collect();
    let (tokens, trailing) = if main_has_tail {
        let trailing = parse_trailing_fields(&main_tokens, wrapped_decision.as_deref())?;
        (&main_tokens, trailing)
    } else {
        let trailing = parse_trailing_fields(&joined_tokens, wrapped_decision.as_deref())?;
        (&joined_tokens, trailing)
    };

    let mut warnings = Vec::new();
    let TrailingFields {
        valid_to,
        valid_to_raw,
        decision,
        document,
        document_index,
    } = trailing;
    if valid_to.is_none() {
        warnings.push("missing valid-to date; imported as active".to_string());
    }
    let (emission, bandwidth_hz, left_end) = parse_leading_fields(tokens, document_index)?;

    let middle = &tokens[left_end..document_index];
    let Some((phrase_start, phrase_end, phrase)) = find_station_phrase(middle) else {
        return Err("missing station type".to_string());
    };

    let callsign = middle[..phrase_start].join(" ");
    if callsign.is_empty() {
        return Err("missing callsign".to_string());
    }

    let (location, purpose, address, longitude, latitude) =
        match find_packed_coordinates(&middle[phrase_end..]) {
            Some(offset) => {
                let coordinates_index = phrase_end + offset;
                let longitude = middle[coordinates_index];
                let latitude = middle[coordinates_index + 1];
                let location = match parse_packed_coordinate(latitude, longitude) {
                    Ok(location) => Some(location),
                    Err(error) => {
                        warnings.push(format!(
                            "invalid packed coordinates (lon={longitude}, lat={latitude}): {error}"
                        ));
                        None
                    }
                };
                let purpose = middle[phrase_end..coordinates_index].join(" ");
                let address = middle[coordinates_index + 2..].join(" ");
                let address = (!address.is_empty()).then_some(address);
                (location, purpose, address, Some(longitude), Some(latitude))
            }
            None => {
                warnings.push("missing packed DMS coordinates".to_string());
                let purpose = middle[phrase_end..].join(" ");
                // Without a coordinate pair there is no column boundary
                // between the purpose and the address. Keeping the same tail
                // in both fields preserves `location_name` for geocoding.
                let address = (!purpose.is_empty()).then(|| purpose.clone());
                (None, purpose, address, None, None)
            }
        };

    let status = match valid_to {
        Some(valid_to) if valid_to < ctx.snapshot.snapshot_date => StationStatus::Expired,
        _ => StationStatus::Active,
    };

    let mut station = StationDraft::new(SourceType::Airport, StationKind::Airport);
    station.source_record_id = Some(document.clone());
    station.permit_number = Some(document.clone());
    station.permit_status = Some(decision.clone());
    station.station_name = Some(callsign.clone());
    station.callsign = Some(callsign.clone());
    station.network_type = Some("LOTNICZA".to_string());
    station.location = location;
    station.location_name = address.clone();
    station.location_precision = if location.is_some() {
        LocationPrecision::PackedDms
    } else {
        LocationPrecision::Unknown
    };
    station.status = status;
    station.valid_to = valid_to;
    station.first_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    station.last_confirmed_at = Some(ctx.now);
    station.data_quality = DataQuality::High;
    station.occurrence_count = 1;
    station.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    station.source_file = Some(file.to_string());
    station.source_url = Some(ctx.snapshot.resource_url.clone());
    station.source_license = Some(ctx.snapshot.license.clone());
    station.retrieved_at = Some(ctx.now);
    station.channels = vec![build_channel(
        freq_hz,
        bandwidth_hz,
        emission.as_ref(),
        status,
        valid_to,
        ctx,
    )];

    let emission_code = emission.as_ref().map(|code| code.raw.clone());
    let raw = serde_json::json!({
        "record": joined,
        "frequency_mhz": freq_token,
        "frequency_hz": freq_hz,
        "bandwidth_hz": bandwidth_hz,
        "emission_code": emission_code,
        "callsign": callsign,
        "station_type": phrase,
        "purpose": purpose,
        "longitude": longitude,
        "latitude": latitude,
        "address": address,
        "document": document,
        "decision_type": decision,
        "valid_to": valid_to_raw,
        "row": row,
    });

    let mut source = SourceDraft::new(SourceType::Airport, raw);
    source.source_record_id = Some(document);
    source.source_dataset = Some(ctx.snapshot.dataset_id.clone());
    source.source_file = Some(file.to_string());
    source.source_url = Some(ctx.snapshot.resource_url.clone());
    source.source_license = Some(ctx.snapshot.license.clone());
    source.retrieved_at = Some(ctx.now);

    Ok((
        ParsedStation {
            station,
            sources: vec![source],
        },
        warnings,
    ))
}

/// Trailing fields of an airport record.
struct TrailingFields<'a> {
    /// Valid-to date; `None` when the record has no date token.
    valid_to: Option<NaiveDate>,
    /// Raw valid-to token, when present.
    valid_to_raw: Option<&'a str>,
    /// Decision type.
    decision: String,
    /// Document number.
    document: String,
    /// Token index of the document number.
    document_index: usize,
}

/// Parses the optional valid-to date, decision type, and document number from
/// the end of a record.
///
/// The date is optional; when it is absent the decision and document are read
/// from the last tokens and the caller imports the station as active. When the
/// decision wrapped away from the main line, `wrapped_decision` supplies it and
/// the document is the last token before the optional date.
fn parse_trailing_fields<'a>(
    tokens: &[&'a str],
    wrapped_decision: Option<&str>,
) -> std::result::Result<TrailingFields<'a>, String> {
    let (valid_to, valid_to_raw, before_date) = match tokens.last() {
        Some(&last) if is_dotted_date(last) => {
            let valid_to = parse_date(last)
                .map_err(|error| format!("invalid valid-to date {last:?}: {error}"))?;
            (Some(valid_to), Some(last), &tokens[..tokens.len() - 1])
        }
        _ => (None, None, tokens),
    };

    let (decision_start, decision) = match split_decision(before_date) {
        Ok((start, decision)) => (start, decision),
        Err(message) => match wrapped_decision {
            Some(decision) => (before_date.len(), decision.to_string()),
            None => return Err(message),
        },
    };
    let document_index = before_date[..decision_start]
        .iter()
        .rposition(|token| is_document_token(token))
        .ok_or_else(|| "missing document number".to_string())?;
    let document = before_date[document_index].to_string();

    Ok(TrailingFields {
        valid_to,
        valid_to_raw,
        decision,
        document,
        document_index,
    })
}

/// Recovers a decision that is present in the row but not at the tail of the
/// main line.
///
/// A one-word decision on the main line can be followed by a wrapped `do`
/// label; a two-word decision can have its words split above and below the
/// main line. A decision already present on the main line wins over a wrapped
/// pair.
fn find_wrapped_decision(record: &Record) -> Option<String> {
    let main_tokens: Vec<&str> = record.main.split_whitespace().collect();
    if let Some(decision) = DECISION_TYPES.iter().find(|decision| {
        main_tokens
            .iter()
            .any(|token| eq_ignore_case(token, decision))
    }) {
        return Some((*decision).to_string());
    }

    let tokens: Vec<&str> = main_tokens
        .iter()
        .copied()
        .chain(record.continuation_tokens())
        .collect();

    for (first, second) in DECISION_PAIRS {
        let has_first = tokens.iter().any(|token| eq_ignore_case(token, first));
        let has_second = tokens.iter().any(|token| eq_ignore_case(token, second));
        if has_first && has_second {
            return Some(format!("{first} {second}"));
        }
    }

    DECISION_TYPES
        .iter()
        .find(|decision| tokens.iter().any(|token| eq_ignore_case(token, decision)))
        .map(|decision| (*decision).to_string())
}

fn split_decision(tokens: &[&str]) -> std::result::Result<(usize, String), String> {
    if tokens.len() >= 2 {
        let pair = &tokens[tokens.len() - 2..];
        if let Some((first, second)) = DECISION_PAIRS.iter().find(|(first, second)| {
            eq_ignore_case(pair[0], first) && eq_ignore_case(pair[1], second)
        }) {
            return Ok((tokens.len() - 2, format!("{first} {second}")));
        }
    }

    if let Some(last) = tokens.last()
        && DECISION_TYPES
            .iter()
            .any(|decision| eq_ignore_case(last, decision))
    {
        return Ok((tokens.len() - 1, last.to_string()));
    }

    Err("missing decision type".to_string())
}

/// Parses the frequency-side numeric tokens and the emission designator.
///
/// Returns the emission code (if any), the channel width in hertz (if any),
/// and the index where the callsign/station text starts.
fn parse_leading_fields(
    tokens: &[&str],
    document_index: usize,
) -> std::result::Result<(Option<EmissionCode>, Option<i32>, usize), String> {
    let mut numeric: Vec<&str> = Vec::new();
    let mut index = 1;
    let mut emission = None;

    while index < document_index {
        let token = tokens[index];
        if is_numeric_token(token) {
            if numeric.len() == 2 {
                break;
            }
            numeric.push(token);
            index += 1;
            continue;
        }
        if is_emission_token(token) {
            emission = parse_emission_code(token).ok();
            index += 1;
        }
        break;
    }

    // Two numerics: offset then channel width. One comma decimal: an offset.
    // One integer: the channel width.
    let bandwidth_hz = match numeric.as_slice() {
        [only] if is_integer_token(only) => Some(khz_to_hz(only)?),
        [_, second] if is_integer_token(second) => Some(khz_to_hz(second)?),
        _ => None,
    };

    Ok((emission, bandwidth_hz, index))
}

fn build_channel(
    freq_hz: i64,
    bandwidth_hz: Option<i32>,
    emission: Option<&EmissionCode>,
    status: StationStatus,
    valid_to: Option<NaiveDate>,
    ctx: &ParseContext,
) -> ChannelDraft {
    let mut channel = ChannelDraft::new(freq_hz);
    channel.bandwidth_hz = bandwidth_hz;
    channel.emission_code = emission.map(|code| code.raw.clone());
    if let Some(code) = emission {
        channel.modulation = code.modulation;
        channel.is_digital = code.is_digital;
        channel.modulation_source = ModulationSource::Itu;
    }
    channel.channel_role = ChannelRole::Tx;
    channel.status = status;
    channel.valid_to = valid_to;
    channel.last_seen_snapshot = Some(ctx.snapshot.snapshot_date);
    channel
}

/// Finds the earliest known station-type phrase in the middle tokens.
///
/// Ties at the same start position go to the phrase with more words, so
/// `radiodalmierz DME` beats `radiodalmierz`.
fn find_station_phrase(tokens: &[&str]) -> Option<(usize, usize, &'static str)> {
    let mut best: Option<(usize, usize, &'static str)> = None;

    for phrase in STATION_TYPES {
        let words: Vec<&str> = phrase.split_whitespace().collect();
        if words.len() > tokens.len() {
            continue;
        }

        for start in 0..=tokens.len() - words.len() {
            let matches = tokens[start..start + words.len()]
                .iter()
                .zip(&words)
                .all(|(token, word)| eq_ignore_case(token, word));
            if !matches {
                continue;
            }

            let candidate = (start, start + words.len(), phrase);
            best = match best {
                None => Some(candidate),
                Some(current)
                    if start < current.0
                        || (start == current.0 && words.len() > current.1 - current.0) =>
                {
                    Some(candidate)
                }
                other => other,
            };
            break;
        }
    }

    best
}

/// Returns the index of the first pair of consecutive packed DMS tokens.
fn find_packed_coordinates(tokens: &[&str]) -> Option<usize> {
    tokens
        .windows(2)
        .position(|pair| is_packed_token(pair[0]) && is_packed_token(pair[1]))
}

fn khz_to_hz(khz: &str) -> std::result::Result<i32, String> {
    let khz: i64 = khz
        .parse()
        .map_err(|_| format!("invalid channel width {khz:?}"))?;
    let hz = khz
        .checked_mul(1000)
        .ok_or_else(|| format!("channel width {khz} kHz is out of range"))?;
    i32::try_from(hz).map_err(|_| format!("channel width {khz} kHz is out of range"))
}

/// Drops `Strona N z M`/`Page N of M` footers and repeated table headers.
///
/// Bare numeric lines are handled by [`is_page_number_line`] because the same
/// shape can be a wrapped continuation token.
fn is_page_or_header(line: &str) -> bool {
    let trimmed = line.trim();

    let lower = trimmed.to_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    if let ["strona" | "page", number, "z" | "of", total] = words.as_slice()
        && is_integer_token(number)
        && is_integer_token(total)
    {
        return true;
    }

    lower.contains("częstotliwość")
        || lower.contains("nr dokumentu")
        || lower.contains("rodzaj decyzji")
}

/// Recognizes a bare page-number footer without discarding wrapped data.
///
/// A bare numeric line is only a page number when it is short (page numbers
/// are 1-4 digits) and either no record is active or the active record is
/// already complete: it ends with a valid-to date or a decision type. Otherwise
/// it is a wrapped channel width (`25`) or packed coordinate (`212744`/`501920`)
/// and must stay in the record.
fn is_page_number_line(line: &str, main: Option<&str>, pending: &[String]) -> bool {
    if !is_integer_token(line) || line.len() > 4 {
        return false;
    }

    main.is_none_or(|main| record_is_complete(main, pending))
}

/// Reports whether the accumulated record already ends with its valid-to date
/// or its decision type.
///
/// A date-less record ends with `Pozwolenie`, `Zezwolenie`, or the
/// `Decyzja zmieniająca` pair, so a following bare page number must not be
/// appended to it.
fn record_is_complete(main: &str, pending: &[String]) -> bool {
    let tokens: Vec<&str> = main
        .split_whitespace()
        .chain(pending.iter().flat_map(|line| line.split_whitespace()))
        .collect();
    let Some(&last) = tokens.last() else {
        return false;
    };
    if is_dotted_date(last) || is_decision_token(last) {
        return true;
    }
    tokens.len() >= 2
        && eq_ignore_case(tokens[tokens.len() - 2], "Decyzja")
        && eq_ignore_case(last, "zmieniająca")
}

/// Reports whether a token is a one-word decision type.
fn is_decision_token(token: &str) -> bool {
    DECISION_TYPES
        .iter()
        .any(|decision| eq_ignore_case(token, decision))
}

fn is_frequency_token(token: &str) -> bool {
    let Some((integer, fraction)) = token.split_once(',') else {
        return false;
    };
    (1..=3).contains(&integer.len())
        && integer.bytes().all(|byte| byte.is_ascii_digit())
        && !fraction.is_empty()
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_numeric_token(token: &str) -> bool {
    match token.split_once(',') {
        Some((integer, fraction)) => {
            !integer.is_empty()
                && integer.bytes().all(|byte| byte.is_ascii_digit())
                && !fraction.is_empty()
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        }
        None => is_integer_token(token),
    }
}

fn is_integer_token(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_dotted_date(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    matches!(
        parts.as_slice(),
        [day, month, year]
            if (1..=2).contains(&day.len())
                && day.bytes().all(|byte| byte.is_ascii_digit())
                && (1..=2).contains(&month.len())
                && month.bytes().all(|byte| byte.is_ascii_digit())
                && year.len() == 4
                && year.bytes().all(|byte| byte.is_ascii_digit())
    )
}

fn is_document_token(token: &str) -> bool {
    let Some(rest) = token
        .strip_prefix("DC.")
        .or_else(|| token.strip_prefix("DZC."))
    else {
        return false;
    };

    !rest.is_empty()
        && rest
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '.')
        && rest
            .chars()
            .any(|character| character.is_ascii_alphanumeric())
}

/// Matches an ITU designator token: `[A-Z0-9]{2,10}` with a digit and a letter.
fn is_emission_token(token: &str) -> bool {
    let length = token.chars().count();
    (2..=10).contains(&length)
        && token
            .chars()
            .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit())
        && token.chars().any(|character| character.is_ascii_digit())
        && token
            .chars()
            .any(|character| character.is_ascii_uppercase())
}

fn is_packed_token(token: &str) -> bool {
    token.len() == 6 && token.bytes().all(|byte| byte.is_ascii_digit())
}

fn eq_ignore_case(left: &str, right: &str) -> bool {
    left.to_lowercase() == right.to_lowercase()
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decodes a plain-text entry as UTF-8 or, for legacy exports, Windows-1250.
fn decode_text(bytes: &[u8]) -> String {
    if let Some((encoding, bom_len)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, _) = encoding.decode(&bytes[bom_len..]);
        return text.into_owned();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    let (text, _, _) = encoding_rs::WINDOWS_1250.decode(bytes);
    text.into_owned()
}

fn is_pdf(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".pdf")
}

fn is_txt(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".txt")
}

fn reached_limit(rows_read: usize, limit: Option<usize>) -> bool {
    limit.is_some_and(|limit| rows_read >= limit)
}
