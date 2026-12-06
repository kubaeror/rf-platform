//! Offline RIPE Atlas probe parser tests. No network and no database.

use chrono::DateTime;
use serde_json::{Value, json};
use worker_runtime::sources::atlas;

fn page(bytes: &[u8]) -> atlas::ProbePage {
    atlas::parse_page(bytes).expect("fixture is a valid Atlas probe page")
}

fn probe(page: &atlas::ProbePage, id: i64) -> &atlas::AtlasProbe {
    page.probes
        .iter()
        .find(|probe| probe.probe_id == id)
        .unwrap_or_else(|| panic!("probe {id} is present"))
}

fn one_row(row: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "count": 1,
        "next": null,
        "previous": null,
        "results": [row],
    }))
    .unwrap()
}

#[test]
fn constants_match_the_c13a_contract() {
    assert_eq!(atlas::SOURCE, "RIPE_ATLAS");
    assert_eq!(
        atlas::DEFAULT_ENDPOINT,
        "https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500"
    );
    assert_eq!(atlas::USER_AGENT_VALUE, "rf-platform-atlas/0.1");
    assert_eq!(atlas::LICENSE, "RIPE Atlas Service Terms v3.5");
    assert_eq!(atlas::ATTRIBUTION, "RIPE Atlas, RIPE NCC");
    assert_eq!(atlas::MIN_RESULTS, 500);
}

#[test]
fn page_one_fixture_parses_connected_disconnected_and_abandoned_probes() {
    let page = page(include_bytes!("fixtures/c13/atlas/probes-pl-page1.json"));
    assert_eq!(page.count, 830);
    assert_eq!(page.probes.len(), 3);

    let connected = probe(&page, 630);
    assert_eq!(connected.status_id, Some(1));
    assert_eq!(connected.status_name.as_deref(), Some("Connected"));
    assert_eq!(connected.country_code.as_deref(), Some("PL"));
    assert_eq!(connected.asn_v4, Some(42_643));
    assert_eq!(connected.asn_v6, None);
    assert_eq!(connected.is_anchor, Some(false));
    assert_eq!(connected.is_public, Some(false));
    assert_eq!(connected.description.as_deref(), Some("orz"));
    assert_eq!(connected.prefix_v4.as_deref(), Some("193.200.46.0/23"));
    assert_eq!(connected.prefix_v6, None);
    assert_eq!(connected.total_uptime, Some(189_099_056));
    assert_eq!(connected.geometry, Some((20.0085, 50.0775)));
    assert_eq!(
        connected.first_connected,
        DateTime::from_timestamp(1_309_182_356, 0)
    );
    assert_eq!(
        connected.last_connected,
        DateTime::from_timestamp(1_796_556_444, 0)
    );

    let tags = connected.tags.as_ref().expect("connected probe has tags");
    assert_eq!(
        tags.first(),
        Some(&atlas::AtlasTag {
            name: Some("Fibre".to_string()),
            slug: Some("fibre".to_string()),
        })
    );
    let encoded = serde_json::to_value(tags).unwrap();
    for tag in encoded.as_array().unwrap() {
        let object = tag.as_object().unwrap();
        assert!(
            object.keys().all(|key| key == "name" || key == "slug"),
            "only name/slug are stored, got {object:?}"
        );
        assert!(object.contains_key("name") || object.contains_key("slug"));
    }

    let disconnected = probe(&page, 4480);
    assert_eq!(disconnected.status_id, Some(2));
    assert_eq!(disconnected.status_name.as_deref(), Some("Disconnected"));
    assert_eq!(disconnected.asn_v4, Some(51_648));
    assert_eq!(disconnected.is_public, Some(true));
    assert_eq!(
        disconnected.tags.as_ref().unwrap()[0],
        atlas::AtlasTag {
            name: Some("NAT".to_string()),
            slug: Some("nat".to_string()),
        }
    );

    let abandoned = probe(&page, 150);
    assert_eq!(abandoned.status_id, Some(3));
    assert_eq!(abandoned.status_name.as_deref(), Some("Abandoned"));
    assert_eq!(abandoned.asn_v4, Some(3_333));
    assert_eq!(abandoned.asn_v6, Some(3_333));
    assert_eq!(abandoned.prefix_v6.as_deref(), Some("2001:67c:2e8::/48"));
    assert!(
        abandoned
            .tags
            .as_ref()
            .unwrap()
            .iter()
            .any(|tag| tag.slug.as_deref() == Some("broken"))
    );
}

#[test]
fn page_two_fixture_parses_the_remaining_recorded_probes() {
    let page = page(include_bytes!("fixtures/c13/atlas/probes-pl-page2.json"));
    assert_eq!(page.count, 830);
    assert_eq!(page.probes.len(), 3);

    assert_eq!(probe(&page, 651).status_name.as_deref(), Some("Connected"));
    assert_eq!(
        probe(&page, 10087).status_name.as_deref(),
        Some("Disconnected")
    );
    assert_eq!(probe(&page, 519).status_name.as_deref(), Some("Abandoned"));
}

#[test]
fn null_geometry_is_kept_as_null_and_never_fabricated() {
    let body = serde_json::to_vec(&json!({
        "count": 3,
        "next": null,
        "previous": null,
        "results": [
            {
                "id": 42,
                "status": {"id": 1, "name": "Connected"},
                "geometry": null,
                "tags": [],
                "first_connected": null,
                "last_connected": null,
            },
            {
                "id": 43,
                "status": {"id": 2, "name": "Disconnected"},
                "tags": null,
            },
            {
                "id": 44,
                "status": {"id": 3, "name": "Abandoned"},
                "geometry": {"type": "Point", "coordinates": [18.5, 52.0]},
            }
        ],
    }))
    .unwrap();
    let page = page(&body);
    assert_eq!(page.probes.len(), 3);
    assert_eq!(probe(&page, 42).geometry, None);
    assert_eq!(probe(&page, 43).geometry, None);
    assert_eq!(probe(&page, 44).geometry, Some((18.5, 52.0)));
    assert_eq!(probe(&page, 42).tags, Some(Vec::new()));
    assert_eq!(probe(&page, 43).tags, None);
    assert_eq!(probe(&page, 42).first_connected, None);
    assert_eq!(probe(&page, 42).last_connected, None);
}

#[test]
fn malformed_geometry_is_rejected_instead_of_being_invented() {
    for geometry in [
        json!({"type": "LineString", "coordinates": [[20.0, 50.0], [21.0, 51.0]]}),
        json!({"type": "Point", "coordinates": [20.0]}),
        json!({"type": "Point", "coordinates": [200.0, 50.0]}),
        json!({"type": "Point", "coordinates": [20.0, 95.0]}),
        json!("20.0,50.0"),
    ] {
        let body = one_row(json!({
            "id": 630,
            "status": {"id": 1, "name": "Connected"},
            "geometry": geometry,
        }));
        let error = atlas::parse_page(&body).expect_err("invalid geometry must be rejected");
        let message = format!("{error:#}");
        assert!(
            message.contains("geometry") || message.contains("coordinates"),
            "unexpected error: {message}"
        );
    }
}

#[test]
fn schema_drift_fixture_with_a_missing_id_is_rejected() {
    let error = atlas::parse_page(include_bytes!(
        "fixtures/c13/atlas/probes-schema-drift.json"
    ))
    .expect_err("a row without an id is schema drift");
    assert!(
        format!("{error:#}").contains("id"),
        "unexpected error: {error:#}"
    );
}

#[test]
fn missing_or_invalid_identity_is_rejected() {
    for id in [json!(null), json!(0), json!(-1), json!("630"), json!(1.5)] {
        let body = one_row(json!({
            "id": id,
            "status": {"id": 1, "name": "Connected"},
            "geometry": null,
        }));
        let error = atlas::parse_page(&body).expect_err("invalid id must be rejected");
        assert!(format!("{error:#}").contains("id"));
    }
}

#[test]
fn duplicate_ids_within_a_page_are_rejected() {
    let body = serde_json::to_vec(&json!({
        "count": 2,
        "results": [
            {"id": 630, "status": {"id": 1, "name": "Connected"}},
            {"id": 630, "status": {"id": 1, "name": "Connected"}},
        ],
    }))
    .unwrap();
    let error = atlas::parse_page(&body).expect_err("duplicate ids are schema drift");
    assert!(format!("{error:#}").contains("duplicate"));
}

#[test]
fn invalid_envelopes_are_rejected() {
    for body in [
        br#"not json"#.to_vec(),
        json!({"results": []}).to_string().into_bytes(),
        json!({"count": 830, "results": {}})
            .to_string()
            .into_bytes(),
        json!({"count": 1, "results": [{"id": 630}, {"id": 631}]})
            .to_string()
            .into_bytes(),
        json!({"count": "830", "results": []})
            .to_string()
            .into_bytes(),
    ] {
        assert!(
            atlas::parse_page(&body).is_err(),
            "invalid envelope must be rejected: {}",
            String::from_utf8_lossy(&body)
        );
    }
}

#[test]
fn optional_field_types_degrade_to_null_instead_of_writing_junk() {
    let body = one_row(json!({
        "id": 630,
        "status": {"id": "one", "name": 7},
        "country_code": "pl",
        "asn_v4": "42643",
        "asn_v6": 4.5,
        "is_anchor": "true",
        "is_public": null,
        "description": "  ",
        "prefix_v4": 123,
        "prefix_v6": "",
        "first_connected": "not-a-timestamp",
        "last_connected": null,
        "total_uptime": -5,
        "geometry": null,
    }));
    let page = page(&body);
    let probe = &page.probes[0];
    assert_eq!(probe.status_id, None);
    assert_eq!(probe.status_name, None);
    assert_eq!(probe.country_code.as_deref(), Some("PL"));
    assert_eq!(probe.asn_v4, None);
    assert_eq!(probe.asn_v6, None);
    assert_eq!(probe.is_anchor, None);
    assert_eq!(probe.is_public, None);
    assert_eq!(probe.description, None);
    assert_eq!(probe.prefix_v4, None);
    assert_eq!(probe.prefix_v6, None);
    assert_eq!(probe.first_connected, None);
    assert_eq!(probe.last_connected, None);
    assert_eq!(probe.total_uptime, None, "a negative uptime is junk");
    assert_eq!(probe.geometry, None);
}

#[test]
fn completeness_requires_five_hundred_probes_and_half_of_the_current_catalog() {
    assert!(atlas::ensure_complete(500, 0).is_ok());
    assert!(atlas::ensure_complete(830, 0).is_ok());

    let error = atlas::ensure_complete(499, 0).expect_err("499 is below the hard floor");
    assert!(format!("{error:#}").contains("500"));

    assert!(
        atlas::ensure_complete(600, 1200).is_ok(),
        "600 is exactly half of 1200 and is accepted"
    );
    let error = atlas::ensure_complete(599, 1200).expect_err("below half of the current catalog");
    assert!(format!("{error:#}").contains("half"));

    assert!(atlas::ensure_complete(500, 1000).is_ok());
    assert!(atlas::ensure_complete(500, 1001).is_err());
}
