//! UKE BIP and PLK page discovery tests.
//!
//! The fixtures mirror the link lists published on the UKE BIP page and the
//! PLK network statement page, so discovery is exercised without the network.

use chrono::NaiveDate;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uke_ingestor::bip::{
    PLK_PAGE_URL, PlkClient, UKE_BIP_PAGE_URL, discover_bip_from_html, discover_plk_from_html,
};
use uke_ingestor::{Config, HttpClient, Source};

const UKE_PAGE: &str = include_str!("fixtures/bip/uke_page.html");
const PLK_PAGE: &str = include_str!("fixtures/bip/plk_page.html");

fn date(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid test date")
}

fn today() -> NaiveDate {
    date(2026, 10, 26)
}

/// Serves an index page for `/index` and a year page for every other path.
async fn start_plk_server(
    index: &'static str,
    year_page: &'static str,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test listener");
    let address = listener.local_addr().expect("listener address");

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };

            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                match socket.read(&mut buffer).await {
                    Ok(0) => break,
                    Ok(read) => {
                        request.extend_from_slice(&buffer[..read]);
                        if request.windows(4).any(|window| window == b"\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }

            let request = String::from_utf8_lossy(&request);
            let body = if request.starts_with("GET /index ") {
                index
            } else {
                year_page
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\n",
                body.len()
            );
            if socket.write_all(head.as_bytes()).await.is_err() {
                continue;
            }
            let _ = socket.write_all(body.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });

    (format!("http://{address}/index"), handle)
}

fn http_config() -> Config {
    Config::from_lookup(|key| match key {
        "INGEST_MAX_RETRIES" => Some("0".to_string()),
        "INGEST_HTTP_TIMEOUT_SECS" => Some("5".to_string()),
        _ => None,
    })
    .expect("test configuration")
}

#[test]
fn uke_discovers_five_snapshots_in_canonical_order() {
    let snapshots = discover_bip_from_html(UKE_BIP_PAGE_URL, UKE_PAGE, today()).expect("discovery");

    let dataset_ids: Vec<&str> = snapshots
        .iter()
        .map(|snapshot| snapshot.dataset_id.as_str())
        .collect();
    assert_eq!(
        dataset_ids,
        [
            "BIP_AIRPORT",
            "BIP_SHIP",
            "BIP_COAST",
            "BIP_AIRCRAFT",
            "BIP_RLOC",
        ]
    );

    let dates: Vec<NaiveDate> = snapshots
        .iter()
        .map(|snapshot| snapshot.snapshot_date)
        .collect();
    assert_eq!(
        dates,
        [
            date(2026, 8, 24),
            date(2026, 10, 1),
            date(2026, 10, 1),
            date(2026, 8, 24),
            date(2026, 9, 1),
        ]
    );
}

#[test]
fn uke_snapshot_metadata_is_complete() {
    let snapshots = discover_bip_from_html(UKE_BIP_PAGE_URL, UKE_PAGE, today()).expect("discovery");

    let airport = &snapshots[0];
    assert_eq!(airport.source, Source::Airport);
    assert_eq!(
        airport.filename,
        "stacje_lotniskowe_stan_na_24.08.2026_r..pdf"
    );
    assert_eq!(
        airport.resource_url,
        "https://bip.uke.gov.pl/pliki/stacje_lotniskowe_stan_na_24.08.2026_r..pdf"
    );
    assert_eq!(airport.format, "pdf");
    assert_eq!(airport.license, "UKE BIP");
    assert!(airport.title.contains("lotniskowe"));

    let ship = &snapshots[1];
    assert_eq!(ship.source, Source::Registry);
    assert_eq!(ship.filename, "statkowe_10_2026.pdf");
    assert_eq!(
        ship.resource_url,
        "https://bip.uke.gov.pl/pliki/statkowe_10_2026.pdf"
    );

    let coast = &snapshots[2];
    assert_eq!(coast.source, Source::Registry);
    assert_eq!(coast.filename, "nadbrzezne_10_2026.pdf");
    assert_eq!(
        coast.resource_url,
        "https://bip.uke.gov.pl/pliki/nadbrzezne_10_2026.pdf"
    );

    let aircraft = &snapshots[3];
    assert_eq!(aircraft.source, Source::Registry);
    assert_eq!(
        aircraft.filename,
        "stacje_pokladowe_stan_na_24.08.2026_r..pdf"
    );
    assert_eq!(
        aircraft.resource_url,
        "https://bip.uke.gov.pl/pliki/stacje_pokladowe_stan_na_24.08.2026_r..pdf"
    );

    let rlok = &snapshots[4];
    assert_eq!(rlok.source, Source::Registry);
    assert_eq!(rlok.filename, "wykaz_pozwolen_rlok_09.2026.pdf");
    assert_eq!(
        rlok.resource_url,
        "https://bip.uke.gov.pl/pliki/wykaz_pozwolen_rlok_09.2026.pdf"
    );

    for snapshot in &snapshots {
        assert_eq!(snapshot.format, "pdf");
        assert_eq!(snapshot.license, "UKE BIP");
        assert!(!snapshot.title.is_empty());
        assert!(snapshot.resource_url.starts_with("https://bip.uke.gov.pl/"));
    }
}

#[test]
fn plk_discovers_lines_before_gsm_r() {
    let snapshots = discover_plk_from_html(PLK_PAGE_URL, PLK_PAGE, today()).expect("discovery");

    assert_eq!(snapshots.len(), 2);

    // The newest year directory wins before the highest `v.N`, so the older
    // 2025/2026 `v30` link does not beat the 2026/2027 `v22` link.
    let lines = &snapshots[0];
    assert_eq!(lines.dataset_id, "PKP_LINES");
    assert_eq!(lines.source, Source::Pkp);
    assert_eq!(lines.snapshot_date, date(2026, 10, 8));
    assert_eq!(lines.filename, "ZAL_1_Reg_26-27_v22_publ.xlsx");
    assert_eq!(
        lines.resource_url,
        "https://www.plk-sa.pl/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx"
    );
    assert_eq!(lines.format, "xlsx");
    assert_eq!(lines.license, "PLK");

    let gsm_r = &snapshots[1];
    assert_eq!(gsm_r.dataset_id, "PKP_GSM_R");
    assert_eq!(gsm_r.source, Source::Pkp);
    assert_eq!(gsm_r.snapshot_date, date(2026, 10, 8));
    assert_eq!(gsm_r.filename, "ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx");
    assert_eq!(
        gsm_r.resource_url,
        "https://www.plk-sa.pl/files/Regulamin_sieci_2026-2027/ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx"
    );
    assert_eq!(gsm_r.format, "xlsx");
    assert_eq!(gsm_r.license, "PLK");
}

#[test]
fn plk_accepts_2025_2026_directory_links() {
    let html = r#"
    <html><body>
    <a href="/files/Regulamin_sieci_2025-2026/ZAL_1_Reg_25-26_v3_publ.xlsx">ZAL_1</a>
    <a href="/files/Regulamin_sieci_2025-2026/ZAL_2.3_Reg_25-26_v3_POL-ANG.xlsx">ZAL_2.3</a>
    </body></html>
    "#;

    let snapshots = discover_plk_from_html(PLK_PAGE_URL, html, today()).expect("discovery");

    assert_eq!(snapshots.len(), 2);
    assert_eq!(snapshots[0].dataset_id, "PKP_LINES");
    assert_eq!(snapshots[0].filename, "ZAL_1_Reg_25-26_v3_publ.xlsx");
    assert_eq!(snapshots[1].dataset_id, "PKP_GSM_R");
    assert_eq!(snapshots[1].filename, "ZAL_2.3_Reg_25-26_v3_POL-ANG.xlsx");
}

#[test]
fn plk_newest_year_beats_a_higher_version_in_an_older_year() {
    let html = r#"
    <html><body>
    <a href="/files/Regulamin_sieci_2025-2026/ZAL_1_Reg_25-26_v30_publ.xlsx">ZAL_1 old</a>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx">ZAL_1 new</a>
    <a href="/files/Regulamin_sieci_2025-2026/ZAL_2.3_Reg_25-26_v40_POL-ANG.xlsx">ZAL_2.3 old</a>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx">ZAL_2.3 new</a>
    </body></html>
    "#;

    let snapshots = discover_plk_from_html(PLK_PAGE_URL, html, today()).expect("discovery");

    assert_eq!(snapshots.len(), 2);
    assert_eq!(snapshots[0].dataset_id, "PKP_LINES");
    assert_eq!(snapshots[0].filename, "ZAL_1_Reg_26-27_v22_publ.xlsx");
    assert_eq!(
        snapshots[0].resource_url,
        "https://www.plk-sa.pl/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx"
    );
    assert_eq!(snapshots[1].dataset_id, "PKP_GSM_R");
    assert_eq!(snapshots[1].filename, "ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx");
    assert_eq!(
        snapshots[1].resource_url,
        "https://www.plk-sa.pl/files/Regulamin_sieci_2026-2027/ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx"
    );
}

#[test]
fn plk_year_less_attachment_uses_the_page_year() {
    // The page date is 26.10.2026, so a year-less attachment is a 2026
    // candidate: it beats an older year pair, but a 2026/2027 attachment with
    // a higher version still wins the same-year tie.
    let older_year = r#"
    <html><body>
    <a href="/files/Regulamin_sieci_2024-2025/ZAL_1_Reg_24-25_v99_publ.xlsx">ZAL_1 2024</a>
    <a href="/files/ZAL_1_v1_publ.xlsx">ZAL_1 current</a>
    </body></html>
    "#;
    let snapshots = discover_plk_from_html(PLK_PAGE_URL, older_year, today()).expect("discovery");
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].filename, "ZAL_1_v1_publ.xlsx");

    let current_year = r#"
    <html><body>
    <a href="/files/ZAL_1_v1_publ.xlsx">ZAL_1 current</a>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v2_publ.xlsx">ZAL_1 2026</a>
    </body></html>
    "#;
    let snapshots = discover_plk_from_html(PLK_PAGE_URL, current_year, today()).expect("discovery");
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].filename, "ZAL_1_Reg_26-27_v2_publ.xlsx");
}

#[test]
fn plk_year_less_attachments_still_rank_by_version() {
    let html = r#"
    <html><body>
    <a href="/files/ZAL_1_v3_publ.xlsx">ZAL_1 v3</a>
    <a href="/files/ZAL_1_v9_publ.xlsx">ZAL_1 v9</a>
    <a href="/files/ZAL_1_v5_publ.xlsx">ZAL_1 v5</a>
    </body></html>
    "#;

    let snapshots = discover_plk_from_html(PLK_PAGE_URL, html, today()).expect("discovery");

    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].filename, "ZAL_1_v9_publ.xlsx");
}

#[tokio::test]
async fn plk_client_follows_the_newest_year_page_when_the_index_has_no_attachments() {
    const INDEX: &str = r#"
    <html><body>
    <a href="/regulamin-sieci-2025/2026/">2025/2026</a>
    <a href="/regulamin-sieci-2026/2027/">2026/2027</a>
    </body></html>
    "#;
    const YEAR_PAGE: &str = r#"
    <html><body>
    <p>Data wydruku / Print Date: 08.10.2026</p>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx">ZAL_1</a>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx">ZAL_2.3</a>
    </body></html>
    "#;

    let (page_url, server) = start_plk_server(INDEX, YEAR_PAGE).await;
    let http = HttpClient::new(&http_config()).expect("HTTP client");
    let snapshots = PlkClient::with_page_url(page_url)
        .discover(&http)
        .await
        .expect("PLK discovery");
    server.abort();

    assert_eq!(snapshots.len(), 2);
    assert_eq!(snapshots[0].dataset_id, "PKP_LINES");
    assert!(
        snapshots[0]
            .filename
            .ends_with("ZAL_1_Reg_26-27_v22_publ.xlsx")
    );
    assert!(
        snapshots[0]
            .resource_url
            .contains("/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v22_publ.xlsx")
    );
    assert_eq!(snapshots[1].dataset_id, "PKP_GSM_R");
    assert!(
        snapshots[1]
            .filename
            .ends_with("ZAL_2.3_Reg_26-27_v7_POL-ANG.xlsx")
    );
    assert_eq!(snapshots[0].snapshot_date, date(2026, 10, 8));
    assert_eq!(snapshots[1].snapshot_date, date(2026, 10, 8));
}

#[test]
fn pages_without_matching_links_return_empty_vectors() {
    let uke = r#"<html><body><a href="/pliki/inny.pdf">Inny dokument</a></body></html>"#;
    assert!(
        discover_bip_from_html(UKE_BIP_PAGE_URL, uke, today())
            .expect("discovery")
            .is_empty()
    );

    let plk = r#"<html><body><a href="/files/Regulamin_sieci_2026-2027/inny.xlsx">Inny</a></body></html>"#;
    assert!(
        discover_plk_from_html(PLK_PAGE_URL, plk, today())
            .expect("discovery")
            .is_empty()
    );
}

#[test]
fn uke_undated_link_falls_back_to_today() {
    let html = r#"<html><body><a href="/pliki/rlok.pdf">Wykaz pozwolen rlok</a></body></html>"#;

    let snapshots = discover_bip_from_html(UKE_BIP_PAGE_URL, html, today()).expect("discovery");

    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].dataset_id, "BIP_RLOC");
    assert_eq!(snapshots[0].snapshot_date, today());
}

#[test]
fn plk_date_falls_back_to_stan_na_dzien() {
    let html = r#"
    <html><body>
    <p>Stan na dzień: 02.09.2026</p>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v3_publ.xlsx">ZAL_1</a>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_2.3_Reg_26-27_v3_POL-ANG.xlsx">ZAL_2.3</a>
    </body></html>
    "#;

    let snapshots = discover_plk_from_html(PLK_PAGE_URL, html, today()).expect("discovery");

    assert_eq!(snapshots.len(), 2);
    for snapshot in &snapshots {
        assert_eq!(snapshot.snapshot_date, date(2026, 9, 2));
    }
}

#[test]
fn plk_date_falls_back_to_today_when_the_page_has_no_date() {
    let html = r#"
    <html><body>
    <a href="/files/Regulamin_sieci_2026-2027/ZAL_1_Reg_26-27_v3_publ.xlsx">ZAL_1</a>
    </body></html>
    "#;

    let snapshots = discover_plk_from_html(PLK_PAGE_URL, html, today()).expect("discovery");

    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].snapshot_date, today());
}
