//! OSM Overpass response parsing, clipping, and category-mapping tests.

use serde_json::{Value, json};
use worker_runtime::sources::osm_overpass::{
    OsmSite, VOIVODESHIP_BBOXES, endpoint_chain, parse_overpass, query_for_bbox,
};

fn response(elements: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": 0.6,
        "generator": "Overpass API 0.7.62.11",
        "osm3s": {
            "timestamp_osm_base": "2026-12-04T02:10:22Z",
            "copyright": "The data included in this document is from www.openstreetmap.org. The data is made available under ODbL.",
        },
        "elements": elements,
    }))
    .unwrap()
}

fn node(id: u64, lat: f64, lon: f64, tags: Value) -> Value {
    json!({ "type": "node", "id": id, "lat": lat, "lon": lon, "tags": tags })
}

fn way(id: u64, lat: f64, lon: f64, tags: Value) -> Value {
    json!({
        "type": "way",
        "id": id,
        "center": { "lat": lat, "lon": lon },
        "tags": tags,
    })
}

fn by_id<'a>(sites: &'a [OsmSite], external_id: &str) -> &'a OsmSite {
    sites
        .iter()
        .find(|site| site.external_id == external_id)
        .unwrap_or_else(|| panic!("missing site {external_id}: {sites:?}"))
}

fn real_fixture() -> Value {
    json!([
        node(
            339132877,
            52.1718746,
            21.0181083,
            json!({ "man_made": "tower", "tower:type": "communication" }),
        ),
        way(
            413436610,
            51.622915,
            21.9689711,
            json!({
                "building": "yes",
                "colour": "red/white",
                "communication:radio": "yes",
                "communication:television": "yes",
                "height": "215",
                "image": "https://upload.wikimedia.org/wikipedia/commons/c/c7/RTCN.jpeg",
                "man_made": "tower",
                "name": "RTCN Ryki",
                "operator": "Emitel",
                "start_date": "2000",
                "tower:construction": "guyed_lattice",
                "tower:type": "communication",
            }),
        ),
        node(
            1194807741,
            54.0441983,
            22.5397128,
            json!({ "amenity": "bts", "man_made": "mast", "name": "Era" }),
        ),
        node(
            746495986,
            54.3385276,
            18.5989847,
            json!({
                "communication:gsm900": "yes",
                "communication:lte": "yes",
                "communication:mobile_phone": "yes",
                "communication:umts": "yes",
                "man_made": "antenna",
                "operator": "Plus",
                "power": "tower",
                "ref": "BT43796",
                "structure": "lattice",
                "tower:type": "communication",
            }),
        ),
        node(
            3238530878,
            52.2102784,
            20.882634,
            json!({
                "communication:gsm-r": "yes",
                "man_made": "mast",
                "operator": "PKP Polskie Linie Kolejowe",
                "operator:short": "PKP PLK",
                "operator:wikidata": "Q1344677",
                "railway": "radio",
                "railway:radio": "gsm-r",
                "ref:uke": "4043",
                "tower:construction": "freestanding",
                "tower:type": "communication",
            }),
        ),
        node(
            6329738896,
            49.9578314,
            20.1464646,
            json!({
                "addr:place": "Trąbki",
                "addr:postcode": "32-020",
                "description": "Centrala telefoniczna w kontenerze",
                "name": "RSU Trąbki",
                "operator": "Orange",
                "postal_code": "32-020",
                "telecom": "exchange",
            }),
        ),
        node(
            9000000001,
            52.1,
            21.0,
            json!({ "amenity": "repeater", "name": "Repeater A" }),
        ),
        node(
            9000000002,
            52.2,
            21.1,
            json!({ "communication": "repeater", "name": "Repeater B" }),
        ),
        // Outside Poland (Prague) even though it is inside the national bbox.
        node(
            9000000003,
            50.087,
            14.42,
            json!({ "man_made": "tower", "tower:type": "communication" }),
        ),
        // A tagged place/shop is a known OSM false positive for this theme.
        node(
            9000000004,
            52.0,
            21.0,
            json!({ "place": "village", "tower:type": "communication" }),
        ),
        // So is a hairdresser carrying a communications flag.
        node(
            9000000005,
            52.05,
            21.05,
            json!({ "shop": "hairdresser", "tower:type": "communication" }),
        ),
        // Voivodeship bboxes overlap; the same element can repeat.
        node(
            339132877,
            52.1718746,
            21.0181083,
            json!({ "man_made": "tower", "tower:type": "communication" }),
        ),
    ])
}

#[test]
fn parses_real_elements_and_maps_categories_by_precedence() {
    let sites = parse_overpass(&response(real_fixture())).unwrap();

    // Eight unique in-Poland elements; the duplicate node/339132877 and the
    // three rejected points (Prague, place, shop) are dropped.
    assert_eq!(sites.len(), 8, "unexpected sites: {sites:#?}");

    let tower = by_id(&sites, "node/339132877");
    assert_eq!(tower.category, "TOWER");
    assert_eq!(tower.name, None);
    assert_eq!(tower.operator, None);
    assert!((tower.lat - 52.1718746).abs() < 1e-7);
    assert!((tower.lon - 21.0181083).abs() < 1e-7);
    assert_eq!(tower.tags["man_made"], json!("tower"));
    assert_eq!(tower.tags["tower:type"], json!("communication"));
    assert_eq!(tower.tags["osm_type"], json!("node"));
    assert_eq!(tower.tags["osm_id"], json!(339132877));
    assert_eq!(
        tower.tags["osm_url"],
        json!("https://www.openstreetmap.org/node/339132877")
    );

    let rtcn = by_id(&sites, "way/413436610");
    assert_eq!(rtcn.category, "TOWER");
    assert_eq!(rtcn.name.as_deref(), Some("RTCN Ryki"));
    assert_eq!(rtcn.operator.as_deref(), Some("Emitel"));
    assert_eq!(rtcn.tags["height"], json!("215"));
    assert_eq!(rtcn.tags["tower:construction"], json!("guyed_lattice"));
    assert!(
        rtcn.tags.get("image").is_none(),
        "media URLs are not copied into site tags: {:?}",
        rtcn.tags
    );

    let bts = by_id(&sites, "node/1194807741");
    assert_eq!(bts.category, "BTS", "amenity=bts outranks man_made=mast");
    assert_eq!(bts.name.as_deref(), Some("Era"));

    let antenna = by_id(&sites, "node/746495986");
    assert_eq!(
        antenna.category, "ANTENNA",
        "man_made=antenna outranks tower:type=communication"
    );
    assert_eq!(antenna.operator.as_deref(), Some("Plus"));

    let pkp = by_id(&sites, "node/3238530878");
    assert_eq!(pkp.category, "TOWER");
    assert_eq!(pkp.tags["ref:uke"], json!("4043"));
    assert_eq!(pkp.tags["communication:gsm-r"], json!("yes"));

    let repeater_a = by_id(&sites, "node/9000000001");
    assert_eq!(repeater_a.category, "REPEATER");
    let repeater_b = by_id(&sites, "node/9000000002");
    assert_eq!(repeater_b.category, "REPEATER");

    let exchange = by_id(&sites, "node/6329738896");
    assert_eq!(exchange.category, "OTHER");
    assert_eq!(exchange.name.as_deref(), Some("RSU Trąbki"));

    assert!(
        sites.iter().all(|site| site.external_id.contains('/')),
        "external ids are `{{type}}/{{id}}`: {sites:#?}"
    );
}

#[test]
fn rejects_a_top_level_remark_even_with_http_200_elements() {
    let body = serde_json::to_vec(&json!({
        "version": 0.6,
        "remark": "runtime error: Query timed out in \"query\" at line 2 after 240 seconds.",
        "elements": [node(
            339132877,
            52.1718746,
            21.0181083,
            json!({ "man_made": "tower", "tower:type": "communication" }),
        )],
    }))
    .unwrap();

    let error = parse_overpass(&body).expect_err("a remark must not be treated as data");
    let message = error.to_string().to_lowercase();
    assert!(message.contains("remark"), "{message}");
    assert!(message.contains("runtime error"), "{message}");
}

#[test]
fn rejects_invalid_json() {
    let error = parse_overpass(b"{not json").expect_err("invalid JSON must fail");
    assert!(error.to_string().contains("Overpass JSON"), "{error}");
}

#[test]
fn voivodeship_bboxes_are_south_west_north_east_and_inside_poland() {
    assert_eq!(VOIVODESHIP_BBOXES.len(), 16);

    let name_of = |wanted: &str| {
        VOIVODESHIP_BBOXES
            .iter()
            .find(|(name, _)| *name == wanted)
            .map(|(_, bbox)| *bbox)
            .unwrap_or_else(|| panic!("missing voivodeship {wanted}"))
    };

    for (name, bbox) in VOIVODESHIP_BBOXES {
        let parts: Vec<f64> = bbox
            .split(',')
            .map(|part| part.trim().parse::<f64>().unwrap())
            .collect();
        assert_eq!(parts.len(), 4, "{name}: {bbox}");
        let (south, west, north, east) = (parts[0], parts[1], parts[2], parts[3]);
        assert!(south < north, "{name} south < north: {bbox}");
        assert!(west < east, "{name} west < east: {bbox}");
        assert!(
            (49.0..=54.9).contains(&south) && (49.0..=54.9).contains(&north),
            "{name} latitude outside the national bbox: {bbox}"
        );
        assert!(
            (14.1..=24.2).contains(&west) && (14.1..=24.2).contains(&east),
            "{name} longitude outside the national bbox: {bbox}"
        );
    }

    assert_eq!(name_of("śląskie"), "49.394,18.035,51.098,19.964");
    assert_eq!(name_of("lubelskie"), "50.2518,21.6155,52.2878,24.1454");
    assert_eq!(name_of("lubuskie"), "51.364,14.535,53.124,16.4162");

    let query = query_for_bbox(name_of("śląskie"));
    assert!(
        query.contains("[bbox:49.394,18.035,51.098,19.964]"),
        "bbox must be rendered south,west,north,east: {query}"
    );
    assert!(
        !query.contains("[bbox:18.035,49.394"),
        "west,south order is the documented bug: {query}"
    );
    assert!(
        query.contains(r#"nwr["tower:type"="communication"]"#),
        "{query}"
    );
    assert!(query.contains("out center tags"), "{query}");
}

#[test]
fn fallback_chain_uses_healthy_public_mirrors() {
    let chain = endpoint_chain("https://overpass-api.de/api/interpreter");

    assert_eq!(chain[0], "https://overpass-api.de/api/interpreter");
    let position = |needle: &str| {
        chain
            .iter()
            .position(|endpoint| endpoint.contains(needle))
            .unwrap_or_else(|| panic!("missing {needle} in {chain:?}"))
    };
    assert!(
        position("ovp.dresel.systems") < position("maps.vk.com"),
        "the mirror that served the full query is tried before VK Maps: {chain:?}"
    );
    assert!(
        chain
            .iter()
            .any(|endpoint| endpoint.contains("overpass.private.coffee")),
        "Private.coffee remains a last-resort mirror: {chain:?}"
    );
    assert!(
        !chain
            .iter()
            .any(|endpoint| endpoint.contains("overpass.kumi.systems")),
        "the kumi hostname is a dead alias of Private.coffee: {chain:?}"
    );
}

#[test]
fn loopback_primary_never_chains_to_public_mirrors() {
    assert_eq!(
        endpoint_chain("http://127.0.0.1:9/api/interpreter"),
        vec!["http://127.0.0.1:9/api/interpreter"]
    );
}
