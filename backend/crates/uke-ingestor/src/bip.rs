//! UKE BIP and PLK page discovery.
//!
//! UKE publishes the airport and registry PDFs as links on a single BIP page;
//! PLK publishes the network statement attachments on its regulations page.
//! Both sources are plain HTML, so discovery parses the page and returns one
//! [`Snapshot`] per selected document. Parsing the documents themselves is
//! handled by the source-specific parsers.

use chrono::{Datelike, NaiveDate, Utc};
use fetch_runtime::ErrorStatus;
use scraper::{Html, Selector};

use crate::dane::{DiscoveryOutcome, Snapshot};
use crate::error::{IngestError, Result};
use crate::http::{
    BIP_SHARED_SOURCE_KEY, CacheMeta, CachedBytes, HttpClient, UKE_BIP_DATASET_KEY,
    bip_request_key, decode_text, plk_request_key, stable_short_hash,
};
use crate::sources::Source;

/// UKE BIP page listing the airport and registry documents.
pub const UKE_BIP_PAGE_URL: &str = "https://bip.uke.gov.pl/pozwolenia-radiowe/wykaz-pozwolen-radiowych-tresci/stacje-morskie-lotnicze-radiolokacyjne-i-radionawigacyjne,15.html";

/// Stable PLK network-statement index page.
///
/// The index links to the year pages (`regulamin-sieci-20XX/20XX`); the year
/// pages carry the actual `ZAL_1_`/`ZAL_2.3_` attachments.
pub const PLK_PAGE_URL: &str = "https://www.plk-sa.pl/udostepnianie-infrastruktury-kolejowej/zasady-udostepniania-infrastruktury-kolejowej/regulamin-sieci/";

/// Licence declared for UKE BIP documents.
pub const UKE_BIP_LICENSE: &str = "UKE BIP";

/// Licence declared for PLK documents.
pub const PLK_LICENSE: &str = "PLK";

/// UKE datasets in the order discovery returns them.
///
/// The airport snapshot comes first because it feeds the `AIRPORT` source; the
/// four registry documents follow in their archive order.
const UKE_DATASETS: [(&str, Source); 5] = [
    ("BIP_AIRPORT", Source::Airport),
    ("BIP_SHIP", Source::Registry),
    ("BIP_COAST", Source::Registry),
    ("BIP_AIRCRAFT", Source::Registry),
    ("BIP_RLOC", Source::Registry),
];

/// Client for the UKE BIP page.
#[derive(Debug, Clone)]
pub struct UkeBipClient {
    page_url: String,
}

impl UkeBipClient {
    /// Build a client using the public UKE BIP page.
    pub fn new() -> Self {
        Self::with_page_url(UKE_BIP_PAGE_URL)
    }

    /// Build a client against an alternative page (used by tests or proxies).
    pub fn with_page_url(page_url: impl Into<String>) -> Self {
        Self {
            page_url: page_url.into(),
        }
    }

    /// Discover the airport and registry snapshots.
    ///
    /// The returned vector is in [`UKE_DATASETS`] order and contains at most
    /// one snapshot per dataset. Documents without a parseable date fall back
    /// to the current UTC date.
    pub async fn discover(&self, http: &HttpClient) -> Result<Vec<Snapshot>> {
        match self.discover_cached(http, true).await? {
            DiscoveryOutcome::Snapshots(snapshots) => Ok(snapshots),
            DiscoveryOutcome::NotModified => Ok(Vec::new()),
        }
    }

    /// Cache-aware BIP page discovery shared by Airport and Registry.
    ///
    /// Both sources use the same `source_key` (`AIRPORT`) and request key
    /// `bip:UKE_BIP:page:1`, so the second source gets `NOT_MODIFIED` or an
    /// in-process cached body instead of downloading the page again.
    pub async fn discover_cached(
        &self,
        http: &HttpClient,
        conditional: bool,
    ) -> Result<DiscoveryOutcome> {
        self.discover_inner(http, conditional).await
    }

    /// Unconditional BIP discovery used as a recovery fallback.
    pub async fn discover_fresh(&self, http: &HttpClient) -> Result<Vec<Snapshot>> {
        match self.discover_inner(http, false).await? {
            DiscoveryOutcome::Snapshots(snapshots) => Ok(snapshots),
            DiscoveryOutcome::NotModified => Err(IngestError::Http(
                "UKE BIP returned 304 to an unconditional request".to_string(),
            )),
        }
    }

    async fn discover_inner(
        &self,
        http: &HttpClient,
        conditional: bool,
    ) -> Result<DiscoveryOutcome> {
        let request_key = bip_request_key(UKE_BIP_DATASET_KEY, 1);
        match fetch_page_text(
            http,
            BIP_SHARED_SOURCE_KEY,
            &request_key,
            &self.page_url,
            conditional,
        )
        .await?
        {
            PageFetch::NotModified => Ok(DiscoveryOutcome::NotModified),
            PageFetch::Body { html, meta } => {
                let result = discover_bip_from_html(&self.page_url, &html, Utc::now().date_naive());
                match result {
                    Ok(snapshots) => {
                        commit_page(http, meta).await?;
                        Ok(DiscoveryOutcome::Snapshots(snapshots))
                    }
                    Err(error) => {
                        record_page_parse_error(
                            http,
                            BIP_SHARED_SOURCE_KEY,
                            &request_key,
                            meta,
                            "UKE BIP page parse failed",
                        )
                        .await?;
                        Err(error)
                    }
                }
            }
        }
    }
}

impl Default for UkeBipClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Client for the PLK network statement page.
#[derive(Debug, Clone)]
pub struct PlkClient {
    page_url: String,
}

impl PlkClient {
    /// Build a client using the public PLK regulations page.
    pub fn new() -> Self {
        Self::with_page_url(PLK_PAGE_URL)
    }

    /// Build a client against an alternative page (used by tests or proxies).
    pub fn with_page_url(page_url: impl Into<String>) -> Self {
        Self {
            page_url: page_url.into(),
        }
    }

    /// Discover the PKP lines and GSM-R snapshots.
    ///
    /// `PKP_LINES` is always returned before `PKP_GSM_R` so the segment rows
    /// can reference their line. Documents without a page date fall back to
    /// the current UTC date. When the landing page has no attachments, the
    /// client follows the newest year page once.
    pub async fn discover(&self, http: &HttpClient) -> Result<Vec<Snapshot>> {
        match self.discover_cached(http).await? {
            DiscoveryOutcome::Snapshots(snapshots) => Ok(snapshots),
            DiscoveryOutcome::NotModified => Ok(Vec::new()),
        }
    }

    /// Cache-aware PLK discovery: the index and the year page have separate
    /// stable keys (`plk:index` and `plk:year:YYYY`).
    pub async fn discover_cached(&self, http: &HttpClient) -> Result<DiscoveryOutcome> {
        self.discover_inner(http, true).await
    }

    /// Unconditional PLK discovery used as a recovery fallback.
    pub async fn discover_fresh(&self, http: &HttpClient) -> Result<Vec<Snapshot>> {
        match self.discover_inner(http, false).await? {
            DiscoveryOutcome::Snapshots(snapshots) => Ok(snapshots),
            DiscoveryOutcome::NotModified => Err(IngestError::Http(
                "PLK returned 304 to an unconditional request".to_string(),
            )),
        }
    }

    async fn discover_inner(
        &self,
        http: &HttpClient,
        conditional: bool,
    ) -> Result<DiscoveryOutcome> {
        const SOURCE_KEY: &str = "PKP";
        let today = Utc::now().date_naive();
        let index_key = plk_request_key("index");
        let html = match fetch_page_text(http, SOURCE_KEY, &index_key, &self.page_url, conditional)
            .await?
        {
            PageFetch::NotModified => return Ok(DiscoveryOutcome::NotModified),
            PageFetch::Body { html, meta } => {
                match discover_plk_from_html(&self.page_url, &html, today) {
                    Ok(snapshots) => {
                        commit_page(http, meta).await?;
                        if !snapshots.is_empty() {
                            return Ok(DiscoveryOutcome::Snapshots(snapshots));
                        }
                    }
                    Err(error) => {
                        record_page_parse_error(
                            http,
                            SOURCE_KEY,
                            &index_key,
                            meta,
                            "PLK index page parse failed",
                        )
                        .await?;
                        return Err(error);
                    }
                }
                html
            }
        };

        let Some(year_page_url) = newest_plk_year_page_url(&self.page_url, &html) else {
            return Ok(DiscoveryOutcome::Snapshots(Vec::new()));
        };
        if year_page_url == self.page_url {
            return Ok(DiscoveryOutcome::Snapshots(Vec::new()));
        }

        let page_key = plk_year_page_key(&year_page_url);
        let year_key = plk_request_key(&page_key);
        match fetch_page_text(http, SOURCE_KEY, &year_key, &year_page_url, conditional).await? {
            PageFetch::NotModified => Ok(DiscoveryOutcome::NotModified),
            PageFetch::Body { html, meta } => {
                match discover_plk_from_html(&year_page_url, &html, today) {
                    Ok(snapshots) => {
                        commit_page(http, meta).await?;
                        Ok(DiscoveryOutcome::Snapshots(snapshots))
                    }
                    Err(error) => {
                        record_page_parse_error(
                            http,
                            SOURCE_KEY,
                            &year_key,
                            meta,
                            "PLK year page parse failed",
                        )
                        .await?;
                        Err(error)
                    }
                }
            }
        }
    }
}

impl Default for PlkClient {
    fn default() -> Self {
        Self::new()
    }
}

enum PageFetch {
    Body {
        html: String,
        meta: Option<CacheMeta>,
    },
    NotModified,
}

async fn fetch_page_text(
    http: &HttpClient,
    source_key: &str,
    request_key: &str,
    url: &str,
    conditional: bool,
) -> Result<PageFetch> {
    match http
        .get_cached_bytes(source_key, request_key, url, conditional)
        .await?
    {
        CachedBytes::Modified { bytes, meta } => Ok(PageFetch::Body {
            html: decode_text(&bytes),
            meta,
        }),
        CachedBytes::NotModified { cached_body } => match cached_body {
            Some(bytes) => Ok(PageFetch::Body {
                html: decode_text(&bytes),
                meta: None,
            }),
            None => Ok(PageFetch::NotModified),
        },
    }
}

async fn commit_page(http: &HttpClient, meta: Option<CacheMeta>) -> Result<()> {
    if let Some(meta) = meta {
        http.commit_cached_success(&meta).await?;
    }
    Ok(())
}

async fn record_page_parse_error(
    http: &HttpClient,
    source_key: &str,
    request_key: &str,
    meta: Option<CacheMeta>,
    message: &str,
) -> Result<()> {
    match meta {
        Some(meta) => http.record_processing_error(&meta, message).await,
        None => {
            http.record_cache_error(
                source_key,
                request_key,
                ErrorStatus::Error,
                message,
                Some(Utc::now() + chrono::Duration::seconds(300)),
            )
            .await
        }
    }
}

fn plk_year_page_key(url: &str) -> String {
    if let Some(year) = year_page_of(url) {
        format!("year:{year}")
    } else {
        format!("page:{}", stable_short_hash(url))
    }
}

/// Select the UKE BIP snapshots from an already downloaded page.
///
/// `today` is the fallback date for documents whose link carries no date. The
/// real page does not expose its `Last-Modified` header through
/// [`HttpClient`], so [`UkeBipClient::discover`] passes the current UTC date.
pub fn discover_bip_from_html(
    page_url: &str,
    html: &str,
    today: NaiveDate,
) -> Result<Vec<Snapshot>> {
    let document = Html::parse_document(html);
    let selector = link_selector()?;
    let mut snapshots: [Option<Snapshot>; UKE_DATASETS.len()] = std::array::from_fn(|_| None);

    for element in document.select(&selector) {
        let Some(href) = element.value().attr("href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() {
            continue;
        }

        let resource_url = resolve_url(page_url, href);
        let filename = filename_of(&resource_url);
        let title = collapse_whitespace(&element.text().collect::<String>());
        let haystack = normalize(&format!("{title} {filename}"));

        let Some(index) = classify_uke(&haystack) else {
            continue;
        };
        if snapshots[index].is_some() {
            continue;
        }

        let snapshot_date = parse_snapshot_date(&haystack).unwrap_or(today);
        let format = extension_of(&filename).unwrap_or("pdf").to_string();
        let title = if title.is_empty() {
            filename.clone()
        } else {
            title
        };

        snapshots[index] = Some(Snapshot {
            source: UKE_DATASETS[index].1,
            dataset_id: UKE_DATASETS[index].0.to_string(),
            snapshot_date,
            resource_url,
            filename,
            format,
            title,
            license: UKE_BIP_LICENSE.to_string(),
        });
    }

    Ok(snapshots.into_iter().flatten().collect())
}

/// Select the PLK snapshots from an already downloaded page.
///
/// `today` is the fallback date when the page carries no print date and no
/// "Stan na dzień" date.
pub fn discover_plk_from_html(
    page_url: &str,
    html: &str,
    today: NaiveDate,
) -> Result<Vec<Snapshot>> {
    let document = Html::parse_document(html);
    let selector = link_selector()?;
    let snapshot_date = parse_plk_page_date(html).unwrap_or(today);
    let page_year = u32::try_from(today.year()).unwrap_or_default();
    let mut lines: Option<(u32, u32, Snapshot)> = None;
    let mut gsm_r: Option<(u32, u32, Snapshot)> = None;

    for element in document.select(&selector) {
        let Some(href) = element.value().attr("href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() {
            continue;
        }

        let resource_url = resolve_url(page_url, href);
        let filename = filename_of(&resource_url);
        let dataset_id = if filename.contains("ZAL_1_") {
            "PKP_LINES"
        } else if filename.contains("ZAL_2.3_") {
            "PKP_GSM_R"
        } else {
            continue;
        };

        let title = collapse_whitespace(&element.text().collect::<String>());
        let title = if title.is_empty() {
            filename.clone()
        } else {
            title
        };
        let format = extension_of(&filename).unwrap_or("xlsx").to_string();
        let snapshot = Snapshot {
            source: Source::Pkp,
            dataset_id: dataset_id.to_string(),
            snapshot_date,
            resource_url,
            filename,
            format,
            title,
            license: PLK_LICENSE.to_string(),
        };

        // Version numbers reset per year, so the newest year pair wins first.
        // A year-less link belongs to the page's publication year: it beats
        // older year-qualified attachments and competes by version with the
        // current-year attachment. `>=` keeps the last link on a version tie.
        let year = plk_attachment_year(&snapshot.resource_url).unwrap_or(page_year);
        let version = version_of(&snapshot.resource_url);
        let slot = if dataset_id == "PKP_LINES" {
            &mut lines
        } else {
            &mut gsm_r
        };
        let replace = match slot {
            None => true,
            Some((best_year, best_version, _)) => {
                year > *best_year || (year == *best_year && version >= *best_version)
            }
        };
        if replace {
            *slot = Some((year, version, snapshot));
        }
    }

    Ok([lines, gsm_r]
        .into_iter()
        .flatten()
        .map(|(_, _, snapshot)| snapshot)
        .collect())
}

/// Extracts the starting year of a PLK attachment's year pair.
///
/// Prefers the `Regulamin_sieci_YYYY-YYYY` directory. Falls back to the
/// abbreviated `..._Reg_YY-YY_...` filename used on older pages.
pub fn plk_attachment_year(url: &str) -> Option<u32> {
    let path = path_of(url);
    for segment in path.split('/') {
        let lower = segment.to_ascii_lowercase();
        let Some(rest) = lower.strip_prefix("regulamin_sieci_") else {
            continue;
        };
        let Some((start, end)) = rest.split_once('-') else {
            continue;
        };
        if is_four_digit_year(start) && is_four_digit_year(end) {
            return start.parse().ok();
        }
    }

    let filename = filename_of(url).to_ascii_lowercase();
    let (_, rest) = filename.split_once("_reg_")?;
    let pair = rest.get(..5)?;
    let (start, end) = pair.split_once('-')?;
    if start.len() == 2 && end.len() == 2 {
        let start: u32 = start.parse().ok()?;
        let end: u32 = end.parse().ok()?;
        if end == start + 1 {
            return Some(2000 + start);
        }
    }
    None
}

/// Returns the newest `regulamin-sieci-20XX/20XX` year-page URL.
///
/// The stable PLK index links to every year page, including archive years.
/// Following the highest starting year gives the newest network statement.
pub fn newest_plk_year_page_url(page_url: &str, html: &str) -> Option<String> {
    let document = Html::parse_document(html);
    let selector = link_selector().ok()?;
    let mut newest: Option<(u32, String)> = None;

    for element in document.select(&selector) {
        let Some(href) = element.value().attr("href") else {
            continue;
        };
        let href = href.trim();
        if href.is_empty() {
            continue;
        }

        let resource_url = resolve_url(page_url, href);
        let Some(year) = year_page_of(&resource_url) else {
            continue;
        };
        if newest.as_ref().is_none_or(|(best, _)| year > *best) {
            newest = Some((year, resource_url));
        }
    }

    newest.map(|(_, url)| url)
}

/// Extracts the first year from a `regulamin-sieci-20XX/20XX` URL path.
fn year_page_of(url: &str) -> Option<u32> {
    let path = path_of(url).to_ascii_lowercase();
    let marker = "regulamin-sieci-";
    let start = path.find(marker)? + marker.len();
    let digits: String = path[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    if digits.len() != 4 {
        return None;
    }
    digits.parse().ok()
}

fn link_selector() -> Result<Selector> {
    Selector::parse("a[href]")
        .map_err(|error| IngestError::Parse(format!("invalid link selector: {error:?}")))
}

/// Map a normalized link text/filename to its [`UKE_DATASETS`] index.
fn classify_uke(haystack: &str) -> Option<usize> {
    if haystack.contains("stacje lotniskowe") {
        Some(0)
    } else if haystack.contains("statkowe") {
        Some(1)
    } else if haystack.contains("nadbrzezne") {
        Some(2)
    } else if haystack.contains("stacje pokladowe") {
        Some(3)
    } else if haystack.contains("rlok") {
        Some(4)
    } else {
        None
    }
}

/// Parse a UKE document date from `stan na DD.MM.YYYY`, `MM YYYY`, or
/// `MM.YYYY`.
fn parse_snapshot_date(haystack: &str) -> Option<NaiveDate> {
    if let Some(position) = haystack.find("stan na") {
        let rest = &haystack[position + "stan na".len()..];
        if let Some(date) = find_date(rest) {
            return Some(date);
        }
    }
    find_date(haystack)
}

/// Parse the PLK page date: `Data wydruku`/`Print Date`, then `Stan na dzień`.
fn parse_plk_page_date(html: &str) -> Option<NaiveDate> {
    let text = normalize(html);
    for marker in ["data wydruku", "print date", "stan na dzien"] {
        if let Some(position) = text.find(marker)
            && let Some(date) = find_date(&text[position + marker.len()..])
        {
            return Some(date);
        }
    }
    None
}

/// Find the first date-like token in `text`.
fn find_date(text: &str) -> Option<NaiveDate> {
    let tokens: Vec<&str> = text
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.'))
        .filter(|token| !token.is_empty())
        .collect();

    for (index, token) in tokens.iter().enumerate() {
        if let Some(date) = parse_dotted_date(token) {
            return Some(date);
        }

        if is_four_digit_year(token)
            && let Some(previous) = index.checked_sub(1).and_then(|index| tokens.get(index))
            && let Some(date) = parse_month_year(previous, token)
        {
            return Some(date);
        }
    }

    None
}

/// Parse `DD.MM.YYYY` or `MM.YYYY`.
fn parse_dotted_date(token: &str) -> Option<NaiveDate> {
    if !token.contains('.') {
        return None;
    }

    let parts: Vec<&str> = token.split('.').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [day, month, year] => {
            NaiveDate::from_ymd_opt(parse_year(year)?, parse_number(month)?, parse_number(day)?)
        }
        [month, year] => parse_month_year(month, year),
        _ => None,
    }
}

/// Parse a separate `MM YYYY` token pair into the first day of the month.
fn parse_month_year(month: &str, year: &str) -> Option<NaiveDate> {
    let month = parse_number(month)?;
    let year = parse_year(year)?;
    if (1..=12).contains(&month) {
        NaiveDate::from_ymd_opt(year, month, 1)
    } else {
        None
    }
}

fn parse_year(raw: &str) -> Option<i32> {
    if !is_four_digit_year(raw) {
        return None;
    }
    raw.parse().ok().filter(|year| (1900..=9999).contains(year))
}

fn is_four_digit_year(raw: &str) -> bool {
    raw.len() == 4 && raw.chars().all(|ch| ch.is_ascii_digit())
}

fn parse_number(raw: &str) -> Option<u32> {
    raw.parse().ok()
}

/// Highest `v.N` version found in `text`, or zero when there is none.
fn version_of(text: &str) -> u32 {
    let bytes = text.as_bytes();
    let mut best = 0;
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'v' || bytes[index] == b'V' {
            let start = index + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > start {
                if let Ok(version) = text[start..end].parse::<u32>() {
                    best = best.max(version);
                }
                index = end;
                continue;
            }
        }
        index += 1;
    }

    best
}

/// Lowercase `text`, fold Polish diacritics to ASCII, and turn underscores
/// into spaces so filenames and link texts classify the same way.
fn normalize(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            'ą' | 'Ą' => 'a',
            'ć' | 'Ć' => 'c',
            'ę' | 'Ę' => 'e',
            'ł' | 'Ł' => 'l',
            'ń' | 'Ń' => 'n',
            'ó' | 'Ó' => 'o',
            'ś' | 'Ś' => 's',
            'ź' | 'Ź' => 'z',
            'ż' | 'Ż' => 'z',
            '_' => ' ',
            other => other,
        })
        .collect::<String>()
        .to_lowercase()
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Resolve `href` against `base`, which may be a full page URL.
fn resolve_url(base: &str, href: &str) -> String {
    let href = href.trim();
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    if let Some(rest) = href.strip_prefix("//") {
        return format!("https://{rest}");
    }

    let Some((scheme, rest)) = base.split_once("://") else {
        return href.to_string();
    };
    let (authority, base_path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };

    let (reference, suffix) = split_suffix(href);
    let path = if reference.starts_with('/') {
        reference.to_string()
    } else {
        let directory = base_path
            .rsplit_once('/')
            .map(|(directory, _)| format!("{directory}/"))
            .unwrap_or_else(|| "/".to_string());
        format!("{directory}{reference}")
    };

    format!("{scheme}://{authority}{}{suffix}", normalize_path(&path))
}

fn split_suffix(href: &str) -> (&str, &str) {
    match href.find(['?', '#']) {
        Some(index) => (&href[..index], &href[index..]),
        None => (href, ""),
    }
}

fn normalize_path(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }

    let mut normalized = String::from("/");
    normalized.push_str(&segments.join("/"));
    if path.ends_with('/') && !segments.is_empty() {
        normalized.push('/');
    }
    normalized
}

/// Path component of `url`, without query string or fragment.
fn path_of(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let path = match rest.find('/') {
        Some(index) => &rest[index..],
        None => "/",
    };
    path.split(['?', '#']).next().unwrap_or(path)
}

fn filename_of(url: &str) -> String {
    let path = path_of(url);
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn extension_of(filename: &str) -> Option<&str> {
    let (_, extension) = filename.rsplit_once('.')?;
    (!extension.is_empty()).then_some(extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
    }

    #[test]
    fn parses_supported_date_shapes() {
        assert_eq!(
            parse_snapshot_date("stacje lotniskowe stan na 24.08.2026 r."),
            Some(date(2026, 8, 24))
        );
        assert_eq!(
            parse_snapshot_date("statkowe 10 2026 pdf"),
            Some(date(2026, 10, 1))
        );
        assert_eq!(
            parse_snapshot_date("wykaz pozwolen rlok 09.2026 pdf"),
            Some(date(2026, 9, 1))
        );
        assert_eq!(parse_snapshot_date("wykaz pozwolen rlok pdf"), None);
    }

    #[test]
    fn resolves_relative_and_absolute_urls() {
        let base = "https://bip.uke.gov.pl/pozwolenia-radiowe/tresc,15.html";

        assert_eq!(
            resolve_url(base, "/pliki/statkowe_10_2026.pdf"),
            "https://bip.uke.gov.pl/pliki/statkowe_10_2026.pdf"
        );
        assert_eq!(
            resolve_url(base, "pliki/statkowe_10_2026.pdf"),
            "https://bip.uke.gov.pl/pozwolenia-radiowe/pliki/statkowe_10_2026.pdf"
        );
        assert_eq!(
            resolve_url(base, "../pliki/statkowe_10_2026.pdf"),
            "https://bip.uke.gov.pl/pliki/statkowe_10_2026.pdf"
        );
        assert_eq!(
            resolve_url(base, "//bip.uke.gov.pl/pliki/x.pdf"),
            "https://bip.uke.gov.pl/pliki/x.pdf"
        );
        assert_eq!(
            resolve_url(base, "https://example.com/x.pdf"),
            "https://example.com/x.pdf"
        );
    }

    #[test]
    fn reads_highest_version_from_a_path() {
        assert_eq!(version_of("ZAL_1_Reg_26-27_v22_publ.xlsx"), 22);
        assert_eq!(version_of("ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx"), 7);
        assert_eq!(version_of("Regulamin_sieci_2026-2027.pdf"), 0);
    }

    #[test]
    fn attachment_year_prefers_the_directory_then_the_filename() {
        assert_eq!(
            plk_attachment_year(
                "https://www.plk-sa.pl/fileadmin/Regulamin_sieci_2026-2027/v.22/\
                 ZAL_1_Reg_26-27_v22_publ.xlsx"
            ),
            Some(2026)
        );
        assert_eq!(
            plk_attachment_year("https://www.plk-sa.pl/files/ZAL_1_Reg_25-26_v30_publ.xlsx"),
            Some(2025)
        );
        assert_eq!(
            plk_attachment_year("https://www.plk-sa.pl/files/ZAL_1_Reg_v30_publ.xlsx"),
            None
        );
    }

    #[test]
    fn newest_year_page_chooses_the_highest_start_year() {
        let html = r#"
        <html><body>
        <a href="/udostepnianie/regulamin-sieci-2025/2026/">2025/2026</a>
        <a href="/udostepnianie/regulamin-sieci-2027/2028/">2027/2028</a>
        <a href="/udostepnianie/regulamin-sieci-2026/2027/">2026/2027</a>
        <a href="/fileadmin/ZAL_1_Reg_26-27_v22_publ.xlsx">ZAL_1</a>
        </body></html>
        "#;

        assert_eq!(
            newest_plk_year_page_url(PLK_PAGE_URL, html).as_deref(),
            Some("https://www.plk-sa.pl/udostepnianie/regulamin-sieci-2027/2028/")
        );
    }

    #[test]
    fn newest_year_page_accepts_a_single_year_and_ignores_attachments() {
        let html = r#"
        <html><body>
        <a href="/udostepnianie/regulamin-sieci-2025/2026/">2025/2026</a>
        <a href="/fileadmin/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx">ZAL_1</a>
        </body></html>
        "#;

        assert_eq!(
            newest_plk_year_page_url(PLK_PAGE_URL, html).as_deref(),
            Some("https://www.plk-sa.pl/udostepnianie/regulamin-sieci-2025/2026/")
        );
    }

    #[test]
    fn newest_year_page_is_none_without_year_links() {
        let html = r#"
        <html><body>
        <a href="/fileadmin/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx">ZAL_1</a>
        </body></html>
        "#;

        assert_eq!(newest_plk_year_page_url(PLK_PAGE_URL, html), None);
    }
}
