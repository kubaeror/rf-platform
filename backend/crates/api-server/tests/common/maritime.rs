//! Shared Phase C12a maritime fixtures for the JSON and MVT tests.
//!
//! The rows are inserted directly into the three external maritime tables.
//! They cover every routable feature type, both sources of the generic table,
//! bathymetry contours, seabed habitats, a disabled foreign-source row, and a
//! retired row. Every SIPAM wreck carries the four CC BY-NC-SA free-text
//! sentinels plus a `raw` sentinel in `attributes`; no API response or vector
//! tile may contain them.
//!
//! The tests never contact SIPAM or EMODnet.

use serde_json::{Value, json};
use sqlx::PgPool;

use worker_runtime::sources::{emodnet_bathymetry, emodnet_ha, emodnet_habitats, sipam};

/// Marker stored in the four SIPAM CC BY-NC-SA free-text attributes.
pub const NC_SA_SENTINEL: &str = "NC_SA_TEXT_MUST_NOT_LEAK";
/// Marker stored in an `attributes.raw` key.
pub const RAW_SENTINEL: &str = "RAW_SECRET_MARITIME";
/// Marker used by the disabled EFIS/GFW rows.
pub const FOREIGN_SENTINEL: &str = "EFIS_GFW_MUST_NOT_LEAK";

pub struct MaritimeFixtures {
    pub zone_rows: i64,
    pub port_rows: i64,
    pub feature_rows: i64,
    pub activity_rows: i64,
    pub contour_rows: i64,
    pub habitat_rows: i64,
}

/// Seeds every maritime fixture row. Source gates stay as migrated:
/// SIPAM/EMODNET_* enabled+approved, EFIS/GFW disabled+pending.
pub async fn seed(pool: &PgPool) -> MaritimeFixtures {
    // SIPAM zones.
    insert_feature(
        pool,
        "SIPAM",
        "a_view_eez",
        "eez-test-1",
        "EEZ",
        Some("Polska Wyłączna Strefa Ekonomiczna"),
        None,
        None,
        "MULTIPOLYGON(((18.5 54.9,19.0 54.9,19.0 55.2,18.5 55.2,18.5 54.9)))",
        json!({"eez_id": "mgm.eez.0000001", "area_calculated": 12345.6}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_territorial_sea",
        "territorial-test-1",
        "TERRITORIAL_SEA",
        Some("Morze Terytorialne RP"),
        None,
        Some("legal_force"),
        "MULTIPOLYGON(((18.3 54.6,18.9 54.6,18.9 54.9,18.3 54.9,18.3 54.6)))",
        json!({"legal_status": "legal_force"}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_contiguous_zone",
        "contiguous-test-1",
        "CONTIGUOUS_ZONE",
        Some("Strefa Przyległa"),
        None,
        Some("legal_force"),
        "MULTIPOLYGON(((18.0 54.4,18.8 54.4,18.8 54.6,18.0 54.6,18.0 54.4)))",
        json!({"legal_status": "legal_force"}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_baseline",
        "baseline-test-1",
        "BASELINE",
        Some("Linia podstawowa"),
        None,
        None,
        "MULTILINESTRING((18.2 54.5,18.5 54.7,18.8 54.9))",
        json!({"baseline_id": "mgm.bas.0000001"}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_coastline",
        "coastline-test-1",
        "COASTLINE",
        Some("Linia brzegowa"),
        None,
        None,
        "MULTILINESTRING((18.1 54.6,18.3 54.7,18.5 54.85))",
        json!({"coastline_id": "mgm.coa.0000001"}),
    )
    .await;

    // SIPAM ports.
    insert_feature(
        pool,
        "SIPAM",
        "a_view_port",
        "port-test-1",
        "PORT",
        Some("Port Morski w Gdańsku"),
        Some("Port Gdańsk"),
        Some("legal_force"),
        "MULTIPOLYGON(((18.63 54.36,18.68 54.36,18.68 54.40,18.63 54.40,18.63 54.36)))",
        json!({
            "port_id": "mgm.por.0000058",
            "port_type_code": "P",
            "area_official": 1.2,
            "area_calculated": 1.1
        }),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_roadstead",
        "roadstead-test-1",
        "ROADSTEAD",
        Some("Reda Gdańska"),
        None,
        Some("legal_force"),
        "MULTIPOLYGON(((18.66 54.43,18.74 54.43,18.74 54.47,18.66 54.47,18.66 54.43)))",
        json!({"length_m": 3200}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_marina",
        "marina-test-1",
        "MARINA",
        Some("Marina Gdynia"),
        None,
        Some("active"),
        "POINT(18.5 54.52)",
        json!({"area_calculated": 0.4}),
    )
    .await;

    // SIPAM safety/infrastructure features. The wreck carries every NC-SA
    // free-text key plus a raw sentinel that the API must strip.
    insert_feature(
        pool,
        "SIPAM",
        "a_view_wreck",
        "wreck-test-1",
        "WRECK",
        Some("BROK"),
        Some("BRK"),
        None,
        "POINT(18.55 54.6)",
        json!({
            "wreck_id": "mgm.wre.0000260",
            "min_wreck_depth": 14.2,
            "depth_m": 12.5,
            "length": 45,
            "width": 12,
            "height": 8,
            "area_official": 900,
            "area_calculated": 880.5,
            "draft_m": 6,
            "description": NC_SA_SENTINEL,
            "comments": NC_SA_SENTINEL,
            "notes": NC_SA_SENTINEL,
            "additional_description": NC_SA_SENTINEL,
            "raw": RAW_SENTINEL
        }),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_restricted_zone",
        "restricted-test-1",
        "RESTRICTED_ZONE",
        Some("Zakaz żeglugi"),
        None,
        Some("legal_force"),
        "MULTIPOLYGON(((18.6 54.55,18.7 54.55,18.7 54.65,18.6 54.65,18.6 54.55)))",
        json!({"restricted_zone_id": "mgm.res.0000001"}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_traffic_route",
        "traffic-test-1",
        "TRAFFIC_ROUTE",
        Some("Tor wodny"),
        None,
        Some("active"),
        "MULTILINESTRING((18.4 54.4,18.8 54.8))",
        json!({"length_m": 21000, "width_m": 500}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_cable_pipeline_permit",
        "cable-test-1",
        "CABLE_PIPELINE",
        Some("Kabel podmorski"),
        None,
        Some("legal_force"),
        "MULTILINESTRING((18.2 54.7,18.4 54.9))",
        json!({"length_m": 18000, "document_id": "mgm.doc.0000001"}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_construction_safety_zone",
        "safety-test-1",
        "SAFETY_ZONE",
        Some("Strefa bezpieczeństwa"),
        None,
        Some("active"),
        "MULTIPOLYGON(((17.9 54.9,18.0 54.9,18.0 55.0,17.9 55.0,17.9 54.9)))",
        json!({"area_calculated": 12.5}),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "Morskie_farmy_wiatrowe",
        "windfarm-test-1",
        "WIND_FARM",
        Some("Morska Farma Wiatrowa"),
        Some("MFW"),
        Some("planned"),
        "MULTIPOLYGON(((17.2 54.9,17.4 54.9,17.4 55.0,17.2 55.0,17.2 54.9)))",
        json!({
            "target_mw": 900,
            "turbine_count": 60,
            "area": 12.5
        }),
    )
    .await;
    insert_feature(
        pool,
        "SIPAM",
        "a_view_investment_permit",
        "investment-test-1",
        "INVESTMENT_PERMIT",
        Some("Pozwolenie inwestycyjne"),
        None,
        Some("pending"),
        "MULTIPOLYGON(((18.1 54.2,18.2 54.2,18.2 54.3,18.1 54.3,18.1 54.2)))",
        json!({"document_id": "mgm.doc.0000002"}),
    )
    .await;

    // A retired SIPAM row must stay hidden on every current-only surface.
    insert_feature(
        pool,
        "SIPAM",
        "a_view_wreck",
        "wreck-retired-1",
        "WRECK",
        Some("Retired wreck"),
        None,
        None,
        "POINT(18.45 54.75)",
        json!({"wreck_id": "mgm.wre.retired"}),
    )
    .await;
    sqlx::query("UPDATE external_maritime_features SET retired_at = now() WHERE external_id = $1")
        .bind("wreck-retired-1")
        .execute(pool)
        .await
        .expect("retire wreck");

    // Disabled EFIS/GFW rows must never surface: no route or tile selects
    // those sources.
    insert_feature(
        pool,
        "EFIS",
        "efis-test",
        "efis-test-1",
        "WRECK",
        Some(FOREIGN_SENTINEL),
        None,
        None,
        "POINT(18.1 54.1)",
        json!({"marker": FOREIGN_SENTINEL}),
    )
    .await;
    insert_feature(
        pool,
        "GFW",
        "gfw-test",
        "gfw-test-1",
        "TRAFFIC_ROUTE",
        Some(FOREIGN_SENTINEL),
        None,
        None,
        "MULTILINESTRING((18.1 54.1,18.2 54.2))",
        json!({"marker": FOREIGN_SENTINEL}),
    )
    .await;

    // EMODnet Human Activities.
    insert_feature(
        pool,
        "EMODNET_HA",
        "windfarms",
        "windfarms:windfarms.268",
        "WIND_FARM_POINT",
        Some("Baltic Power"),
        None,
        Some("Construction"),
        "POINT(17.65 55.05)",
        json!({"power_mw": 1140.0, "n_turbines": 76, "status": "Construction"}),
    )
    .await;
    insert_feature(
        pool,
        "EMODNET_HA",
        "windfarmspoly",
        "windfarmspoly:windfarmspoly.368",
        "WIND_FARM_AREA",
        Some("PZP_43 (Baltex 2)"),
        None,
        Some("Planned"),
        "MULTIPOLYGON(((16.1 54.85,16.3 54.85,16.3 54.95,16.1 54.95,16.1 54.85)))",
        json!({"power_mw": 560.0, "area_sqkm": 118.382820648}),
    )
    .await;
    insert_feature(
        pool,
        "EMODNET_HA",
        "pipelines",
        "pipelines:pipelines.614",
        "PIPELINE",
        None,
        None,
        Some("Active"),
        "MULTILINESTRING((18.40 54.50,18.60 54.70))",
        json!({"length_m": 102.419998169, "year": "2006"}),
    )
    .await;
    insert_feature(
        pool,
        "EMODNET_HA",
        "portlocations",
        "PLGDN",
        "PORT_POINT",
        Some("Gdańsk"),
        None,
        None,
        "POINT(18.65 54.37)",
        json!({}),
    )
    .await;

    // EMODnet bathymetry contours: two in the north, one near the coast.
    insert_contour(
        pool,
        "DTM_2024:contours.19107",
        -20,
        "LINESTRING(15.25 55.15,15.30 55.20)",
    )
    .await;
    insert_contour(
        pool,
        "DTM_2024:contours.19108",
        -10,
        "LINESTRING(15.15 55.30,15.20 55.35)",
    )
    .await;
    insert_contour(
        pool,
        "DTM_2024:contours.36951",
        50,
        "LINESTRING(18.50 54.80,18.60 54.90)",
    )
    .await;

    // EUSeaMap 2025 habitats.
    insert_habitat(
        pool,
        "EUSeaMap_2025:eusm2025_eunis2019_800.2765385",
        Some("MB33"),
        Some("MB3: Infralittoral coarse sediment"),
        Some("Coarse substrate"),
        Some("Infralittoral"),
        "MULTIPOLYGON(((17.70 54.80,17.75 54.80,17.75 54.83,17.70 54.83,17.70 54.80)))",
    )
    .await;
    insert_habitat(
        pool,
        "EUSeaMap_2025:eusm2025_eunis2019_800.2765550",
        Some("MC33"),
        Some("MC3: Circalittoral coarse sediment"),
        Some("Coarse substrate"),
        Some("Shallow circalittoral"),
        "MULTIPOLYGON(((18.30 54.85,18.40 54.85,18.40 54.88,18.30 54.88,18.30 54.85)))",
    )
    .await;

    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = now(), last_attempt_at = now(), stale = false,
             last_error = NULL
         WHERE source_key IN ('SIPAM', 'EMODNET_BATHY', 'EMODNET_HABITATS', 'EMODNET_HA')",
    )
    .execute(pool)
    .await
    .expect("maritime freshness");

    MaritimeFixtures {
        zone_rows: 5,
        port_rows: 3,
        feature_rows: 7,
        activity_rows: 4,
        contour_rows: 3,
        habitat_rows: 2,
    }
}

/// Inserts a no-geometry SIPAM wreck and a habitat with null optional
/// EUNIS/substrate/biozone fields. Both are valid partial rows: the API must
/// still answer 200 and expose null fields rather than failing.
pub async fn seed_partial_rows(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO external_maritime_features
             (source, dataset, external_id, feature_type, name, country, geom,
              attributes, license, attribution, source_url, confidence, fetched_at)
         VALUES ('SIPAM', 'a_view_wreck', 'wreck-no-geom-1', 'WRECK',
                 'No geometry wreck', 'PL', NULL, '{}'::jsonb, $1, $2, $3,
                 'LOW', now())",
    )
    .bind(sipam::LICENSE)
    .bind(sipam::ATTRIBUTION)
    .bind(sipam::DEFAULT_ENDPOINT)
    .execute(pool)
    .await
    .expect("no-geometry wreck");

    insert_habitat(
        pool,
        "EUSeaMap_2025:partial-habitat-1",
        None,
        None,
        None,
        None,
        "MULTIPOLYGON(((18.10 54.60,18.15 54.60,18.15 54.65,18.10 54.65,18.10 54.60)))",
    )
    .await;
}

/// Opens or closes a source catalogue gate.
pub async fn set_source_gate(pool: &PgPool, source_key: &str, enabled: bool, license_status: &str) {
    sqlx::query(
        "UPDATE source_catalog
         SET enabled = $2, license_status = $3
         WHERE key = $1",
    )
    .bind(source_key)
    .bind(enabled)
    .bind(license_status)
    .execute(pool)
    .await
    .expect("source gate");
}

#[allow(clippy::too_many_arguments)]
async fn insert_feature(
    pool: &PgPool,
    source: &str,
    dataset: &str,
    external_id: &str,
    feature_type: &str,
    name: Option<&str>,
    name_short: Option<&str>,
    status: Option<&str>,
    wkt: &str,
    attributes: Value,
) {
    let (license, attribution, source_url, confidence) = match source {
        "SIPAM" => (
            sipam::LICENSE,
            sipam::ATTRIBUTION,
            sipam::DEFAULT_ENDPOINT,
            sipam::CONFIDENCE,
        ),
        "EMODNET_HA" => (
            emodnet_ha::LICENSE,
            emodnet_ha::ATTRIBUTION,
            emodnet_ha::DEFAULT_ENDPOINT,
            emodnet_ha::CONFIDENCE,
        ),
        _ => (
            "CC BY 4.0",
            "Foreign test data",
            "https://example.test",
            "UNKNOWN",
        ),
    };

    sqlx::query(
        "INSERT INTO external_maritime_features
             (source, dataset, external_id, feature_type, name, name_short, status,
              country, geom, attributes, license, attribution, source_url,
              confidence, fetched_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'PL',
                 ST_SetSRID(ST_GeomFromText($8), 4326), $9, $10, $11, $12,
                 $13, now())",
    )
    .bind(source)
    .bind(dataset)
    .bind(external_id)
    .bind(feature_type)
    .bind(name)
    .bind(name_short)
    .bind(status)
    .bind(wkt)
    .bind(attributes)
    .bind(license)
    .bind(attribution)
    .bind(source_url)
    .bind(confidence)
    .execute(pool)
    .await
    .unwrap_or_else(|error| panic!("insert maritime feature {external_id}: {error}"));
}

async fn insert_contour(pool: &PgPool, external_id: &str, elevation_m: i32, wkt: &str) {
    sqlx::query(
        "INSERT INTO external_bathymetry_contours
             (source, dataset_version, external_id, elevation_m, geom, license,
              attribution, source_url, fetched_at)
         VALUES ('EMODNET_BATHY', $1, $2, $3,
                 ST_SetSRID(ST_GeomFromText($4), 4326), $5, $6, $7, now())",
    )
    .bind(emodnet_bathymetry::DATASET_VERSION)
    .bind(external_id)
    .bind(elevation_m)
    .bind(wkt)
    .bind(emodnet_bathymetry::LICENSE)
    .bind(emodnet_bathymetry::ATTRIBUTION)
    .bind(emodnet_bathymetry::DEFAULT_ENDPOINT)
    .execute(pool)
    .await
    .unwrap_or_else(|error| panic!("insert contour {external_id}: {error}"));
}

async fn insert_habitat(
    pool: &PgPool,
    external_id: &str,
    eunis2019_code: Option<&str>,
    eunis_level2: Option<&str>,
    substrate: Option<&str>,
    biozone: Option<&str>,
    wkt: &str,
) {
    sqlx::query(
        "INSERT INTO external_seabed_habitats
             (source, dataset_version, external_id, eunis2019_code,
              eunis2019_description, eunis_level2, substrate, biozone,
              energy_class, salinity, oxygen, msfd_bbht, geom, license,
              attribution, source_url, confidence, fetched_at)
         VALUES ('EMODNET_HABITATS', $1, $2, $3, $4, $5, $6, $7,
                 'Moderate', 'Euhaline', 'Well oxygenated', 'MB6', $8, $9,
                 $10, $11, $12, now())",
    )
    .bind(emodnet_habitats::DATASET_VERSION)
    .bind(external_id)
    .bind(eunis2019_code)
    .bind(eunis2019_code.map(|code| format!("EUNIS {code}")))
    .bind(eunis_level2)
    .bind(substrate)
    .bind(biozone)
    .bind(wkt)
    .bind(emodnet_habitats::LICENSE)
    .bind(emodnet_habitats::ATTRIBUTION)
    .bind(emodnet_habitats::DEFAULT_ENDPOINT)
    .bind(emodnet_habitats::CONFIDENCE)
    .execute(pool)
    .await
    .unwrap_or_else(|error| panic!("insert habitat {external_id}: {error}"));
}
