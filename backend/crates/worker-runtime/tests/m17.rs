//! M17 Project `M17Hosts.json` parser tests. The fixture mirrors the real
//! GitHub host file: `_metadata` with the Creative Commons licence URL and the
//! DVRef attribution, plus three reflectors (one Polish, one DNS+IPv4, one
//! IPv4-only with no modules). The real file mixes module strings with module
//! objects, so both shapes are covered here.

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use worker_runtime::sources::m17::{M17Snapshot, MIN_REFLECTORS, ensure_complete, parse};

const FIXTURE: &[u8] = include_bytes!("fixtures/c8a/m17_hosts.json");

fn metadata(overrides: Value) -> Value {
    let mut base = json!({
        "filename": "M17Hosts.json",
        "generated": "2026-12-05 07:38:31 UTC",
        "source_url": "https://github.com/M17-Project/hostfiles",
        "attribution": "Reflector data provided by DVRef — https://dvref.com/",
        "license": "https://creativecommons.org/licenses/by/4.0/",
        "modified": "test fixture",
    });
    let object = base.as_object_mut().expect("metadata is an object");
    for (key, value) in overrides.as_object().expect("overrides are an object") {
        object.insert(key.clone(), value.clone());
    }
    base
}

fn reflector(designator: &str, overrides: Value) -> Value {
    let mut base = json!({
        "designator": designator,
        "name": format!("Reflector {designator}"),
        "slug": designator.to_ascii_lowercase(),
        "url": "https://example.test",
        "dns": "xlx.example.org",
        "ipv4": "192.0.2.10",
        "ipv6": null,
        "modules": ["A"],
        "encrypted": [],
        "port": 17000,
        "sponsor": "SP9TST",
        "country": "PL",
        "ip_source": "dns",
        "dns_cache_updated_at": "2026-12-05T07:18:38.220649Z",
        "last_verified_at": "2026-11-21T10:13:51.457424Z",
        "network_type": "hosting",
        "source": "mrefd",
    });
    let object = base.as_object_mut().expect("reflector is an object");
    for (key, value) in overrides.as_object().expect("overrides are an object") {
        object.insert(key.clone(), value.clone());
    }
    base
}

fn body(metadata: Value, reflectors: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "_metadata": metadata,
        "reflectors": reflectors,
    }))
    .unwrap()
}

fn one(metadata: Value, overrides: Value) -> Vec<u8> {
    body(metadata, json!([reflector("M17-001", overrides)]))
}

fn snapshot(count: usize) -> M17Snapshot {
    let reflectors: Vec<Value> = (1..=count)
        .map(|id| reflector(&format!("M17-{id:03}"), json!({})))
        .collect();
    parse(&body(metadata(json!({})), json!(reflectors))).expect("generated host file parses")
}

fn timestamp(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .expect("valid RFC 3339")
        .with_timezone(&Utc)
}

#[test]
fn fixture_parses_metadata_and_three_reflectors_with_one_polish() {
    let parsed = parse(FIXTURE).expect("the M17 fixture parses");

    assert_eq!(parsed.reflectors.len(), 3);
    assert_eq!(parsed.source_rows, 3);
    assert_eq!(parsed.skipped, 0);
    assert_eq!(parsed.metadata.generated, "2026-12-05 07:38:31 UTC");
    assert_eq!(
        parsed.metadata.license,
        "https://creativecommons.org/licenses/by/4.0/"
    );
    assert!(parsed.metadata.attribution.contains("DVRef"));
    assert_eq!(
        parsed.metadata.source_url.as_deref(),
        Some("https://github.com/M17-Project/hostfiles")
    );

    let polish: Vec<&str> = parsed
        .reflectors
        .iter()
        .filter(|reflector| reflector.country_code.as_deref() == Some("PL"))
        .map(|reflector| reflector.designator.as_str())
        .collect();
    assert_eq!(polish, ["M17-512"]);
}

#[test]
fn parses_designator_host_port_modules_country_sponsor_and_timestamp() {
    let parsed = parse(FIXTURE).unwrap();
    let reflector = parsed
        .reflectors
        .iter()
        .find(|reflector| reflector.designator == "M17-512")
        .expect("M17-512 is in the fixture");

    assert_eq!(reflector.external_id, "M17-512");
    assert_eq!(
        reflector.name.as_deref(),
        Some("M17-512 Warszawa Poland (26512)")
    );
    assert_eq!(
        reflector.host.as_deref(),
        Some("94.177.202.207"),
        "dns is null, so ipv4 is the host"
    );
    assert_eq!(reflector.port, Some(17000));
    assert_eq!(reflector.modules, ["A"]);
    assert_eq!(reflector.country_code.as_deref(), Some("PL"));
    assert_eq!(reflector.sponsor.as_deref(), Some("SQ5AC"));
    assert_eq!(
        reflector.last_verified_at,
        Some(timestamp("2026-11-21T10:13:51.457424Z"))
    );
}

#[test]
fn fixture_uses_dns_for_the_reflector_that_has_no_ipv4_and_keeps_empty_modules() {
    let parsed = parse(FIXTURE).unwrap();
    let reflector = parsed
        .reflectors
        .iter()
        .find(|reflector| reflector.designator == "URFXYZ")
        .expect("URFXYZ is in the fixture");

    assert_eq!(reflector.host.as_deref(), Some("xlx.example.org"));
    assert_eq!(reflector.modules, Vec::<String>::new());
    assert_eq!(reflector.country_code.as_deref(), Some("DE"));
    assert_eq!(reflector.sponsor, None);
    assert_eq!(reflector.last_verified_at, None);
}

#[test]
fn accepts_only_exact_cc_by_4_license_url_or_literal_forms() {
    for license in [
        "https://creativecommons.org/licenses/by/4.0/",
        "https://creativecommons.org/licenses/by/4.0",
        "http://creativecommons.org/licenses/by/4.0/",
        "CC BY 4.0",
        "cc-by-4.0",
        "  CC BY 4.0  ",
    ] {
        let payload = one(metadata(json!({"license": license})), json!({}));
        parse(&payload).unwrap_or_else(|error| panic!("{license} must be accepted: {error}"));
    }
}

#[test]
fn rejects_missing_or_wrong_licenses() {
    for license in [
        json!(null),
        json!(""),
        json!("CC BY-SA 4.0"),
        json!("CC BY-NC 4.0"),
        json!("CC BY 4.0 NC"),
        json!("CC BY 4.0 SA"),
        json!("Not CC BY 4.0"),
        json!("Licensed under CC BY 4.0"),
        json!("All rights reserved"),
    ] {
        let error = parse(&one(metadata(json!({"license": license})), json!({})))
            .expect_err("licence must be an exact CC BY 4.0 form");
        assert!(
            error.to_string().contains("CC BY 4.0"),
            "unexpected error for {license}: {error}"
        );
    }
}

#[test]
fn requires_the_exact_dvref_attribution() {
    for attribution in [
        json!(null),
        json!(""),
        json!("Reflector data provided by M17 Project"),
        json!("Reflector data NOT provided by DVRef"),
        json!("Reflector data provided by DVRef — https://evil.example/"),
    ] {
        let error = parse(&one(
            metadata(json!({"attribution": attribution})),
            json!({}),
        ))
        .expect_err("the exact DVRef attribution is required");
        assert!(
            error.to_string().contains("DVRef"),
            "unexpected error: {error}"
        );
    }
}

#[test]
fn accepts_the_explicit_dvref_attribution_allowlist() {
    for attribution in [
        "Reflector data provided by DVRef — https://dvref.com/",
        "Reflector data provided by DVRef - https://dvref.com/",
        "Reflector data provided by DVRef",
        "Data provided by DVRef",
    ] {
        parse(&one(
            metadata(json!({"attribution": attribution})),
            json!({}),
        ))
        .unwrap_or_else(|error| panic!("{attribution} must be accepted: {error}"));
    }
}

#[test]
fn requires_metadata_generated_and_a_reflectors_array() {
    let cases = [
        json!({"reflectors": []}),
        json!({"_metadata": [], "reflectors": []}),
        json!({"_metadata": {}, "reflectors": []}),
        json!({
            "_metadata": metadata(json!({"generated": ""})),
            "reflectors": []
        }),
        json!({"_metadata": metadata(json!({}))}),
        json!({"_metadata": metadata(json!({})), "reflectors": {}}),
    ];

    for payload in cases {
        assert!(
            parse(&serde_json::to_vec(&payload).unwrap()).is_err(),
            "payload must be rejected: {payload}"
        );
    }
}

#[test]
fn host_prefers_dns_and_falls_back_to_ipv4() {
    let parsed = parse(&body(
        metadata(json!({})),
        json!([
            reflector("A", json!({"dns": "dns.example.org", "ipv4": "192.0.2.1"})),
            reflector("B", json!({"dns": null, "ipv4": "192.0.2.2"})),
            reflector("C", json!({"dns": "  ", "ipv4": "192.0.2.3"})),
            reflector("D", json!({"dns": null, "ipv4": null})),
        ]),
    ))
    .unwrap();

    let hosts: Vec<Option<&str>> = parsed
        .reflectors
        .iter()
        .map(|reflector| reflector.host.as_deref())
        .collect();
    assert_eq!(
        hosts,
        [
            Some("dns.example.org"),
            Some("192.0.2.2"),
            Some("192.0.2.3"),
            None
        ]
    );
}

#[test]
fn modules_accept_strings_and_module_objects_and_drop_duplicates() {
    let parsed = parse(&one(
        metadata(json!({})),
        json!({
            "modules": [
                {"module": "A", "slug": "a"},
                "B",
                {"module": " A "},
                "",
                42,
                {"module": null},
                "C",
                " C "
            ]
        }),
    ))
    .unwrap();

    assert_eq!(parsed.reflectors[0].modules, ["A", "B", "C"]);
}

#[test]
fn port_is_validated_and_country_is_normalised() {
    let parsed = parse(&body(
        metadata(json!({})),
        json!([
            reflector("A", json!({"port": 17000, "country": "pl"})),
            reflector("B", json!({"port": "17001", "country": " gb "})),
            reflector("C", json!({"port": 0, "country": ""})),
            reflector("D", json!({"port": 65536, "country": null})),
            reflector("E", json!({"port": -1, "country": "de"})),
            reflector("F", json!({"port": "abc"})),
            reflector("G", json!({"port": null})),
        ]),
    ))
    .unwrap();

    let ports: Vec<Option<i32>> = parsed
        .reflectors
        .iter()
        .map(|reflector| reflector.port)
        .collect();
    assert_eq!(
        ports,
        [Some(17000), Some(17001), None, None, None, None, None]
    );
    assert_eq!(parsed.reflectors[0].country_code.as_deref(), Some("PL"));
    assert_eq!(parsed.reflectors[1].country_code.as_deref(), Some("GB"));
    assert_eq!(parsed.reflectors[2].country_code, None);
    assert_eq!(parsed.reflectors[3].country_code, None);
    assert_eq!(parsed.reflectors[4].country_code.as_deref(), Some("DE"));
}

#[test]
fn invalid_timestamps_are_ignored() {
    let parsed = parse(&one(
        metadata(json!({})),
        json!({"last_verified_at": "yesterday"}),
    ))
    .unwrap();
    assert_eq!(parsed.reflectors[0].last_verified_at, None);
}

#[test]
fn blank_designators_are_skipped_and_duplicates_collapse_to_the_last_row() {
    let parsed = parse(&body(
        metadata(json!({})),
        json!([
            reflector("M17-001", json!({"name": "First"})),
            reflector("M17-001", json!({"name": "Second"})),
            reflector("", json!({})),
            reflector("M17-003", json!({"designator": null})),
            reflector("M17-004", json!({"designator": 42})),
        ]),
    ))
    .unwrap();

    assert_eq!(parsed.reflectors.len(), 1);
    assert_eq!(parsed.reflectors[0].name.as_deref(), Some("Second"));
    assert_eq!(parsed.source_rows, 5);
    assert_eq!(parsed.skipped, 4);
}

#[test]
fn raw_is_a_technical_whitelist_without_coordinates_or_transient_ip_metadata() {
    let parsed = parse(FIXTURE).unwrap();
    let raw = parsed.reflectors[0]
        .raw
        .as_object()
        .expect("raw is an object");

    for key in [
        "lat",
        "lon",
        "latitude",
        "longitude",
        "coordinates",
        "ipv6",
        "encrypted",
        "dns_cache_updated_at",
    ] {
        assert!(!raw.contains_key(key), "raw must not contain {key}");
    }
    assert_eq!(raw["designator"], "M17-002");
    assert_eq!(raw["network_type"], "business");
    assert_eq!(raw["source"], "mrefd");
}

#[test]
fn non_object_bodies_are_rejected() {
    for payload in [
        &br#"[]"#[..],
        &br#"["M17-002"]"#[..],
        &br#""M17""#[..],
        &b"not json"[..],
    ] {
        assert!(
            parse(payload).is_err(),
            "payload must be rejected: {}",
            String::from_utf8_lossy(payload)
        );
    }
}

#[test]
fn an_empty_reflector_array_parses_but_is_not_complete() {
    let parsed = parse(&body(metadata(json!({})), json!([]))).unwrap();
    assert!(parsed.reflectors.is_empty());
    assert_eq!(parsed.source_rows, 0);
    assert_eq!(parsed.skipped, 0);

    let error = ensure_complete(&parsed, 0).expect_err("an empty host file is incomplete");
    assert!(
        error
            .to_string()
            .contains("below the 100-reflector minimum"),
        "unexpected error: {error}"
    );
}

#[test]
fn ensure_complete_requires_one_hundred_reflectors() {
    assert_eq!(MIN_REFLECTORS, 100);

    let short = snapshot(MIN_REFLECTORS - 1);
    let error = ensure_complete(&short, 0).expect_err("99 reflectors are incomplete");
    assert!(
        error
            .to_string()
            .contains("below the 100-reflector minimum"),
        "unexpected error: {error}"
    );

    ensure_complete(&snapshot(MIN_REFLECTORS), 0).expect("100 reflectors are complete");
}

#[test]
fn ensure_complete_rejects_snapshots_below_half_of_current() {
    let error = ensure_complete(&snapshot(110), 234).expect_err("110 is below half of 234");
    assert!(
        error.to_string().contains("below half of the current 234"),
        "unexpected error: {error}"
    );

    ensure_complete(&snapshot(117), 234).expect("exactly half is still complete");
    ensure_complete(&snapshot(234), 234).expect("the full catalog is complete");
}
