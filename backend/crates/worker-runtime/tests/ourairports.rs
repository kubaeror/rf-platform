//! Unit tests for the OurAirports CSV adapter.
//!
//! These tests use the exact public CSV headers, Poland filters, and source
//! units (feet, kHz, MHz) documented by OurAirports. No network or database is
//! required.

use std::collections::HashSet;

use worker_runtime::sources::ourairports::{
    parse_airports, parse_frequencies, parse_navaids, parse_runways, parse_snapshot,
};

const AIRPORTS_HEADER: &str = "id,ident,type,name,latitude_deg,longitude_deg,elevation_ft,continent,iso_country,iso_region,municipality,scheduled_service,icao_code,iata_code,gps_code,local_code,home_link,wikipedia_link,keywords\n";
const RUNWAYS_HEADER: &str = "id,airport_ref,airport_ident,length_ft,width_ft,surface,lighted,closed,le_ident,le_latitude_deg,le_longitude_deg,le_elevation_ft,le_heading_degT,le_displaced_threshold_ft,he_ident,he_latitude_deg,he_longitude_deg,he_elevation_ft,he_heading_degT,he_displaced_threshold_ft\n";
const NAVAIDS_HEADER: &str = "id,filename,ident,name,type,frequency_khz,latitude_deg,longitude_deg,elevation_ft,iso_country,dme_frequency_khz,dme_channel,dme_latitude_deg,dme_longitude_deg,dme_elevation_ft,slaved_variation_deg,magnetic_variation_deg,usageType,power,associated_airport\n";
const FREQUENCIES_HEADER: &str = "id,airport_ref,airport_ident,type,description,frequency_mhz\n";

fn airports_csv(rows: &str) -> String {
    format!("{AIRPORTS_HEADER}{rows}")
}

fn runways_csv(rows: &str) -> String {
    format!("{RUNWAYS_HEADER}{rows}")
}

fn navaids_csv(rows: &str) -> String {
    format!("{NAVAIDS_HEADER}{rows}")
}

fn frequencies_csv(rows: &str) -> String {
    format!("{FREQUENCIES_HEADER}{rows}")
}

fn airport_ids(airports: &[worker_runtime::sources::ourairports::AirportRow]) -> HashSet<String> {
    airports
        .iter()
        .map(|airport| airport.external_id.clone())
        .collect()
}

#[test]
fn airports_use_the_published_headers_and_convert_feet_to_metres() {
    let body = airports_csv(
        "1001,EPWA,large_airport,Warsaw Chopin,52.1657,20.9671,362,EU,PL,PL-MZ,Warszawa,yes,EPWA,WAW,EPWA,,,,\n\
         1002,EPKK,medium_airport,Kraków John Paul II,50.0777,19.7848,791,EU,PL,PL-MA,Kraków,no,EPKK,KRK,EPKK,,,,\n",
    );

    let airports = parse_airports(&body).expect("airports parse");
    assert_eq!(airports.len(), 2, "both Polish airports are retained");

    let warsaw = &airports[0];
    assert_eq!(warsaw.external_id, "1001", "the stable integer id is used");
    assert_eq!(warsaw.ident.as_deref(), Some("EPWA"));
    assert_eq!(warsaw.icao.as_deref(), Some("EPWA"));
    assert_eq!(warsaw.iata.as_deref(), Some("WAW"));
    assert_eq!(warsaw.name, "Warsaw Chopin");
    assert_eq!(warsaw.airport_type.as_deref(), Some("large_airport"));
    assert_eq!(warsaw.municipality.as_deref(), Some("Warszawa"));
    assert_eq!(warsaw.iso_region.as_deref(), Some("PL-MZ"));
    assert_eq!(warsaw.country.as_deref(), Some("PL"));
    assert_eq!(warsaw.scheduled_service, Some(true));
    let elevation = warsaw.elevation_m.expect("elevation");
    assert!(
        (elevation - 110.3376).abs() < 0.001,
        "362 ft is 110.3376 m, got {elevation}"
    );
    assert_eq!(warsaw.latitude, Some(52.1657));
    assert_eq!(warsaw.longitude, Some(20.9671));
    assert_eq!(warsaw.raw["elevation_ft"], "362");
}

#[test]
fn airports_filter_to_poland_and_normalize_closed_types() {
    let body = airports_csv(
        "1001,EPWA,large_airport,Warsaw Chopin,52.1657,20.9671,362,EU,PL,PL-MZ,Warszawa,yes,EPWA,WAW,EPWA,,,,\n\
         1004,XCLS,closed,Closed Field,52.0,21.0,300,EU,PL,PL-MZ,,no,,,XCLS,,,,\n\
         9001,EGLL,large_airport,London Heathrow,51.47,-0.45,83,EU,GB,GB-ENG,London,yes,EGLL,LHR,EGLL,,,,\n",
    );

    let airports = parse_airports(&body).expect("airports parse");
    assert_eq!(airports.len(), 2, "non-Polish rows are filtered out");
    assert_eq!(airports[1].airport_type.as_deref(), Some("closed_airport"));
    assert_eq!(
        airports[1].icao, None,
        "a non-EP ident must not become an ICAO code"
    );
}

#[test]
fn blank_icao_code_falls_back_only_to_a_guarded_ident() {
    let body = airports_csv(
        "1003,EPBA,small_airport,Bielsko-Biała Aleksandrowice Airfield,49.805,19.0019,1319,EU,PL,PL-SL,Bielsko-Biała,no,,,EPBA,,,,\n\
         1005,LOCAL1,small_airport,Not An Icao,52.0,21.0,,EU,PL,PL-MZ,,no,,,LOCAL1,,,,\n\
         1006,epxx,small_airport,Lowercase Ident,52.0,21.0,,EU,PL,PL-MZ,,no,,,epxx,,,,\n",
    );

    let airports = parse_airports(&body).expect("airports parse");
    assert_eq!(airports.len(), 3);
    assert_eq!(
        airports[0].icao.as_deref(),
        Some("EPBA"),
        "blank icao_code falls back to an EP[A-Z]{{2}} ident"
    );
    assert_eq!(airports[1].icao, None, "a local ident is not an ICAO code");
    assert_eq!(
        airports[2].icao, None,
        "the guarded fallback is uppercase-only"
    );
}

#[test]
fn runways_join_selected_polish_airports_and_convert_feet() {
    let airports = parse_airports(&airports_csv(
        "1001,EPWA,large_airport,Warsaw Chopin,52.1657,20.9671,362,EU,PL,PL-MZ,Warszawa,yes,EPWA,WAW,EPWA,,,,\n\
         1002,EPKK,medium_airport,Kraków John Paul II,50.0777,19.7848,791,EU,PL,PL-MA,Kraków,no,EPKK,KRK,EPKK,,,,\n",
    ))
    .expect("airports parse");
    let ids = airport_ids(&airports);

    let body = runways_csv(
        "249997,1001,EPWA,9843,197,ASP,1,0,11,52.17,20.96,362,169,,29,52.16,20.97,362,349,\n\
         249998,1002,EPKK,8360,148,Grass,0,1,07,,,791,74,,25,,,791,254,\n\
         249999,9001,EGLL,12799,164,ASP,1,0,09L,,,,90,,27R,,,,270,\n",
    );

    let runways = parse_runways(&body, &ids).expect("runways parse");
    assert_eq!(
        runways.len(),
        2,
        "runways of non-Polish airports are skipped"
    );
    let warsaw = &runways[0];
    assert_eq!(warsaw.external_id, "249997");
    assert_eq!(warsaw.airport_external_id, "1001");
    assert_eq!(warsaw.airport_ident.as_deref(), Some("EPWA"));
    let length = warsaw.length_m.expect("length");
    assert!((length - 3000.1464).abs() < 0.001, "9843 ft: {length}");
    let width = warsaw.width_m.expect("width");
    assert!((width - 60.0456).abs() < 0.001, "197 ft: {width}");
    assert_eq!(warsaw.surface.as_deref(), Some("ASP"));
    assert_eq!(warsaw.lighted, Some(true));
    assert_eq!(warsaw.closed, Some(false));
    assert_eq!(warsaw.le_ident.as_deref(), Some("11"));
    assert_eq!(warsaw.le_heading, Some(169.0));
    assert_eq!(warsaw.he_ident.as_deref(), Some("29"));
    assert_eq!(warsaw.he_heading, Some(349.0));
    assert_eq!(runways[1].lighted, Some(false));
    assert_eq!(runways[1].closed, Some(true));
    assert_eq!(runways[1].le_ident.as_deref(), Some("07"));
    assert_eq!(runways[1].le_lat, None);
}

#[test]
fn navaids_filter_to_poland_and_convert_khz_to_hz() {
    let body = navaids_csv(
        "85729,Warszawa_NDB_PL,AY,Warszawa,NDB,375,52.17539978027344,20.9325008392334,,PL,,,,,,,4.177,TERMINAL,LOW,\n\
         85847,Babimost_NDB_PL,BBM,Babimost,NDB,390,52.14039993286133,15.796199798583984,,PL,,,,,,,2.526,TERMINAL,LOW,EPZG\n\
         85848,Heathrow_VOR_EG,OCK,Heathrow,VOR-DME,115100,51.3,-0.4,80,GB,,,,,,,0,HI,HIGH,\n",
    );

    let navaids = parse_navaids(&body).expect("navaids parse");
    assert_eq!(navaids.len(), 2, "non-Polish navaids are filtered out");
    assert_eq!(navaids[0].external_id, "85729");
    assert_eq!(navaids[0].ident.as_deref(), Some("AY"));
    assert_eq!(navaids[0].frequency_hz, 375_000, "375 kHz is 375000 Hz");
    assert_eq!(navaids[0].elevation_m, None);
    assert_eq!(navaids[0].associated_airport, None);
    assert_eq!(navaids[1].frequency_hz, 390_000);
    assert_eq!(navaids[1].associated_airport.as_deref(), Some("EPZG"));
    assert_eq!(navaids[1].usage_type.as_deref(), Some("TERMINAL"));
    assert_eq!(navaids[1].power.as_deref(), Some("LOW"));
}

#[test]
fn airport_frequencies_join_selected_airports_and_preserve_833_channels() {
    let airports = parse_airports(&airports_csv(
        "1001,EPWA,large_airport,Warsaw Chopin,52.1657,20.9671,362,EU,PL,PL-MZ,Warszawa,yes,EPWA,WAW,EPWA,,,,\n",
    ))
    .expect("airports parse");
    let ids = airport_ids(&airports);

    let body = frequencies_csv(
        "4001,1001,EPWA,TWR,Warsaw Tower,118.3\n\
         4002,1001,EPWA,CTAF 10L/28R,Warsaw Radio,126.555\n\
         4003,1001,EPWA,ATIS,Warsaw ATIS,118.025\n\
         4004,9001,EGLL,TWR,Heathrow Tower,118.5\n",
    );

    let frequencies = parse_frequencies(&body, &ids).expect("frequencies parse");
    assert_eq!(
        frequencies.len(),
        3,
        "frequencies of non-Polish airports are skipped"
    );
    assert_eq!(frequencies[0].frequency_hz, 118_300_000);
    assert_eq!(frequencies[0].frequency_type.as_deref(), Some("TWR"));
    assert_eq!(frequencies[1].frequency_hz, 126_555_000);
    assert_eq!(frequencies[2].frequency_hz, 118_025_000, "8.33 kHz channel");
    assert_eq!(
        frequencies[0].airport_external_id, "1001",
        "join is on airport_ref, not the text ident"
    );
}

#[test]
fn parse_snapshot_combines_all_four_files_and_filters_children() {
    let airports = airports_csv(
        "1001,EPWA,large_airport,Warsaw Chopin,52.1657,20.9671,362,EU,PL,PL-MZ,Warszawa,yes,EPWA,WAW,EPWA,,,,\n\
         9001,EGLL,large_airport,London Heathrow,51.47,-0.45,83,EU,GB,GB-ENG,London,yes,EGLL,LHR,EGLL,,,,\n",
    );
    let runways = runways_csv(
        "249997,1001,EPWA,9843,197,ASP,1,0,11,52.17,20.96,362,169,,29,52.16,20.97,362,349,\n\
         249999,9001,EGLL,12799,164,ASP,1,0,09L,,,,90,,27R,,,,270,\n",
    );
    let navaids = navaids_csv(
        "85729,Warszawa_NDB_PL,AY,Warszawa,NDB,375,52.17539978027344,20.9325008392334,,PL,,,,,,,4.177,TERMINAL,LOW,\n",
    );
    let frequencies = frequencies_csv(
        "4001,1001,EPWA,TWR,Warsaw Tower,118.3\n\
         4004,9001,EGLL,TWR,Heathrow Tower,118.5\n",
    );

    let snapshot = parse_snapshot(&airports, &runways, &navaids, &frequencies)
        .expect("complete snapshot parses");
    assert_eq!(snapshot.airports.len(), 1);
    assert_eq!(snapshot.runways.len(), 1);
    assert_eq!(snapshot.navaids.len(), 1);
    assert_eq!(snapshot.frequencies.len(), 1);
    assert_eq!(snapshot.runways[0].airport_external_id, "1001");
    assert_eq!(snapshot.frequencies[0].airport_external_id, "1001");
}

#[test]
fn parse_snapshot_rejects_an_empty_airport_snapshot() {
    let airports = airports_csv(
        "9001,EGLL,large_airport,London Heathrow,51.47,-0.45,83,EU,GB,GB-ENG,London,yes,EGLL,LHR,EGLL,,,,\n",
    );
    let error = parse_snapshot(
        &airports,
        &runways_csv(""),
        &navaids_csv(""),
        &frequencies_csv(""),
    )
    .expect_err("an empty Poland airport snapshot must not be treated as complete");
    assert!(
        error.to_string().contains("no PL airports"),
        "unexpected error: {error}"
    );
}

#[test]
fn a_missing_required_header_is_rejected() {
    let body = "id,ident,type,name\n1001,EPWA,large_airport,Warsaw Chopin\n";
    let error = parse_airports(body).expect_err("short header must fail");
    assert!(
        error.to_string().contains("missing column"),
        "unexpected error: {error}"
    );
}
