//! Parser, CLI, and database tests for the offline `network-routing-import` CLI.
//!
//! Run database tests with a local PostGIS database:
//! `set -a; . ./.env; set +a; cargo test -p worker-runtime --test network_routing_import -- --ignored`

use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use worker_runtime::network_refs::ImportIssue;
use worker_runtime::network_routing::{
    MIN_EDGE_COLLECTORS, RoutingAsnRow, RoutingImportBatch, RoutingImportFormat,
    RoutingImportOptions, import_routing, import_routing_with_bytes,
    import_routing_with_source_bytes, parse_routing_csv, parse_routing_json,
    record_failed_routing_run,
};

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/routing")
        .join(name)
}

fn fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn csv_source_sha256(obs: &[u8], edges: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(obs);
    hasher.update([0u8]);
    hasher.update(edges);
    hex::encode(hasher.finalize())
}

fn codes(issues: &[ImportIssue]) -> Vec<&str> {
    issues.iter().map(|issue| issue.code.as_str()).collect()
}

fn assert_no_secret_text(text: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(
            !text.contains(secret),
            "sensitive/raw input leaked into output: {secret}"
        );
    }
}

#[test]
fn parses_routeviews_csv_fixture_with_optional_edges() {
    let observations = fixture("routeviews_observations.csv");
    let edges = fixture("routeviews_edges.csv");

    let (batch, issues) = parse_routing_csv(&observations, Some(&edges)).expect("csv fixture");
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    assert!(
        batch.asns.is_empty(),
        "CSV import must not invent ASN names"
    );
    assert_eq!(batch.observations.len(), 2);
    assert_eq!(batch.edges.len(), 2);
    assert_eq!(MIN_EDGE_COLLECTORS, 1);

    let first = &batch.observations[0];
    assert_eq!(first.collector, "route-views2");
    assert_eq!(first.peer_asn, 64500);
    assert_eq!(first.prefix, "203.0.113.0/24");
    assert_eq!(first.origin_asn, Some(64501));
    assert_eq!(first.as_path, vec![64500, 64501]);
    assert_eq!(
        first.observed_at,
        DateTime::parse_from_rfc3339("2026-12-18T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    );

    let second = &batch.observations[1];
    assert_eq!(second.collector, "rrc00");
    assert_eq!(second.peer_asn, 64502);
    assert_eq!(second.prefix, "2001:db8::/32");
    assert_eq!(second.origin_asn, Some(64502));
    assert_eq!(second.as_path, vec![64502]);

    let first_edge = &batch.edges[0];
    assert_eq!(first_edge.from_asn, 64500);
    assert_eq!(first_edge.to_asn, 64501);
    assert_eq!(first_edge.relationship, "PEER");
    assert_eq!(first_edge.collectors_count, 2);
    assert_eq!(
        first_edge.observed_at,
        NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
    );
    assert_eq!(batch.edges[1].relationship, "UPSTREAM");
    assert_eq!(batch.edges[1].collectors_count, 3);

    let (without_edges, issues) =
        parse_routing_csv(&observations, None).expect("csv without edges");
    assert!(issues.is_empty());
    assert_eq!(without_edges.observations.len(), 2);
    assert!(without_edges.edges.is_empty());
}

#[test]
fn parses_routeviews_json_fixture_and_ignores_unknown_fields() {
    let bytes = fixture("routeviews_import.json");
    let (batch, issues) = parse_routing_json(&bytes).expect("json fixture");
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    assert_eq!(batch.asns.len(), 2);
    assert_eq!(
        batch.asns[0],
        RoutingAsnRow {
            asn: 64500,
            name: "Synthetic Transit Alpha".to_string(),
            country_code: Some("PL".to_string()),
        }
    );
    assert_eq!(batch.asns[1].country_code.as_deref(), Some("DE"));
    assert_eq!(batch.observations.len(), 2);
    assert_eq!(batch.observations[0].as_path, vec![64500, 64501]);
    assert_eq!(batch.edges.len(), 1);
    assert_eq!(batch.edges[0].relationship, "PEER");

    let inline = json!({
        "asns": [{
            "asn": 64500,
            "name": "Synthetic",
            "country_code": "pl",
            "contact_email": "ignored@example.invalid",
            "raw": "IGNORED_RAW_ASN"
        }],
        "observations": [{
            "collector": "route-views2",
            "peer_asn": 64500,
            "prefix": "2001:0DB8:0:0::/32",
            "origin_asn": 64500,
            "as_path": [64500],
            "observed_at": "2026-12-18T12:00:00+00:00",
            "peer_ip": "192.0.2.123",
            "next_hop": "192.0.2.1",
            "raw": "IGNORED_RAW_OBS",
            "contact": "IGNORED_CONTACT"
        }],
        "edges": [{
            "from_asn": 64500,
            "to_asn": 64501,
            "relationship": "peer",
            "collectors_count": 4,
            "observed_at": "2026-12-18T12:00:00Z"
        }]
    });
    let (batch, issues) =
        parse_routing_json(&serde_json::to_vec(&inline).unwrap()).expect("inline json");
    assert!(issues.is_empty(), "unexpected issues: {issues:?}");
    assert_eq!(batch.asns[0].country_code.as_deref(), Some("PL"));
    assert_eq!(batch.observations[0].prefix, "2001:db8::/32");
    assert_eq!(batch.edges[0].relationship, "PEER");
    assert_eq!(
        batch.edges[0].observed_at,
        NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
    );
    let debug = format!("{batch:?}");
    assert_no_secret_text(
        &debug,
        &[
            "192.0.2.123",
            "192.0.2.1",
            "IGNORED_RAW_ASN",
            "IGNORED_RAW_OBS",
            "IGNORED_CONTACT",
            "ignored@example.invalid",
        ],
    );
}

#[test]
fn csv_rejects_forbidden_columns_and_file_errors_without_values() {
    for forbidden in ["peer_ip", "next_hop", "raw"] {
        let header =
            format!("collector,peer_asn,prefix,origin_asn,as_path,observed_at,{forbidden}\n");
        let body = format!(
            "route-views2,64500,203.0.113.0/24,64500,64500,2026-12-18T12:00:00Z,SECRET-{forbidden}-VALUE\n"
        );
        let error = parse_routing_csv(format!("{header}{body}").as_bytes(), None)
            .expect_err("forbidden observation column must reject file");
        let message = error.to_string();
        assert!(
            message.contains("forbidden_field"),
            "missing forbidden_field code: {message}"
        );
        assert_no_secret_text(&message, &[&format!("SECRET-{forbidden}-VALUE")]);

        let edges_header =
            format!("from_asn,to_asn,relationship,collectors_count,observed_at,{forbidden}\n");
        let edges_body = format!("64500,64501,PEER,1,2026-12-18,SECRET-EDGE-{forbidden}\n");
        let obs = b"collector,peer_asn,prefix,origin_asn,as_path,observed_at\nroute-views2,64500,203.0.113.0/24,64500,64500,2026-12-18T12:00:00Z\n";
        let error = parse_routing_csv(obs, Some(format!("{edges_header}{edges_body}").as_bytes()))
            .expect_err("forbidden edge column must reject file");
        let message = error.to_string();
        assert!(message.contains("forbidden_field"), "{message}");
        assert_no_secret_text(&message, &[&format!("SECRET-EDGE-{forbidden}")]);
    }

    let missing = b"collector,peer_asn,prefix\nroute-views2,64500,203.0.113.0/24\n";
    let error = parse_routing_csv(missing, None).expect_err("missing columns");
    assert!(error.to_string().contains("missing"), "{error}");
    let error = parse_routing_csv(b"", None).expect_err("empty input");
    assert!(!error.to_string().is_empty());
    let error = parse_routing_json(b"not json SECRET_JSON_RAW").expect_err("malformed json");
    assert_no_secret_text(&error.to_string(), &["SECRET_JSON_RAW"]);
    let error = parse_routing_json(b"{\"observations\":[]}").expect_err("missing edges array");
    assert!(!error.to_string().is_empty());
}

#[test]
fn csv_validates_asn_prefix_path_origin_collector_time_and_edges() {
    let header = "collector,peer_asn,prefix,origin_asn,as_path,observed_at\n";
    let row = |collector: &str, peer: &str, prefix: &str, origin: &str, path: &str, ts: &str| {
        format!("{header}{collector},{peer},{prefix},{origin},{path},{ts}\n")
    };

    for bad_prefix in [
        "203.0.113.1/24",
        "203.0.113.0/33",
        "not-a-prefix",
        "2001:db8::1/32",
    ] {
        let csv = row(
            "route-views2",
            "64500",
            bad_prefix,
            "64500",
            "64500",
            "2026-12-18T12:00:00Z",
        );
        let (batch, issues) = parse_routing_csv(csv.as_bytes(), None).unwrap();
        assert!(batch.observations.is_empty(), "{bad_prefix}");
        assert_eq!(codes(&issues), vec!["invalid_prefix"], "{bad_prefix}");
        assert!(!issues[0].message.contains(bad_prefix));
    }

    for bad_asn in ["0", "4294967296", "-1", "not-an-asn", ""] {
        let csv = row(
            "route-views2",
            bad_asn,
            "203.0.113.0/24",
            "64500",
            "64500",
            "2026-12-18T12:00:00Z",
        );
        let (batch, issues) = parse_routing_csv(csv.as_bytes(), None).unwrap();
        assert!(batch.observations.is_empty(), "{bad_asn}");
        assert!(
            codes(&issues).contains(&"invalid_asn"),
            "{bad_asn}: {issues:?}"
        );
    }

    let long_path = vec!["64500"; 65].join(" ");
    for (path, code) in [
        (long_path.as_str(), "invalid_as_path"),
        ("64500 0", "invalid_as_path"),
        ("64500 nope", "invalid_as_path"),
    ] {
        let csv = row(
            "route-views2",
            "64500",
            "203.0.113.0/24",
            "64500",
            path,
            "2026-12-18T12:00:00Z",
        );
        let (batch, issues) = parse_routing_csv(csv.as_bytes(), None).unwrap();
        assert!(batch.observations.is_empty(), "{path}");
        assert!(codes(&issues).contains(&code), "{path}: {issues:?}");
    }

    let exact_64_path = vec!["64500"; 64].join(" ");
    let accepted_csv = format!(
        "{header}route-views2,64500,203.0.113.0/24,64599,,2026-12-18T12:00:00Z\nroute-views2,64500,198.51.100.0/24,64500,{exact_64_path},2026-12-18T12:05:00Z\n"
    );
    let (batch, issues) = parse_routing_csv(accepted_csv.as_bytes(), None).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(batch.observations.len(), 2);
    assert!(batch.observations[0].as_path.is_empty());
    assert_eq!(batch.observations[0].origin_asn, Some(64599));
    assert_eq!(batch.observations[1].as_path.len(), 64);
    assert_eq!(batch.observations[1].origin_asn, Some(64500));

    let bad_collector = "a".repeat(33);
    for collector in [bad_collector.as_str(), "", "rrc00 bad", "rrc00;drop"] {
        let csv = row(
            collector,
            "64500",
            "203.0.113.0/24",
            "64500",
            "64500",
            "2026-12-18T12:00:00Z",
        );
        let (batch, issues) = parse_routing_csv(csv.as_bytes(), None).unwrap();
        assert!(batch.observations.is_empty(), "{collector}");
        assert!(codes(&issues).contains(&"invalid_collector"));
        if !collector.is_empty() {
            assert!(!issues[0].message.contains(collector));
        }
    }

    for ts in ["2026-12-18", "yesterday", "2026-12-18T12:00:00"] {
        let csv = row(
            "route-views2",
            "64500",
            "203.0.113.0/24",
            "64500",
            "64500",
            ts,
        );
        let (batch, issues) = parse_routing_csv(csv.as_bytes(), None).unwrap();
        assert!(batch.observations.is_empty(), "{ts}");
        assert_eq!(codes(&issues), vec!["invalid_observed_at"]);
    }

    let obs = row(
        "route-views2",
        "64500",
        "203.0.113.0/24",
        "64500",
        "64500",
        "2026-12-18T12:00:00Z",
    );
    let edges_header = "from_asn,to_asn,relationship,collectors_count,observed_at\n";
    for (line, code) in [
        ("64500,64500,PEER,1,2026-12-18", "invalid_edge"),
        ("64500,64501,CUSTOMER,1,2026-12-18", "invalid_relationship"),
        ("64500,64501,PEER,0,2026-12-18", "invalid_collectors_count"),
        ("64500,64501,PEER,-1,2026-12-18", "invalid_collectors_count"),
        ("64500,64501,PEER,1,bad-date", "invalid_observed_at"),
        ("0,64501,PEER,1,2026-12-18", "invalid_asn"),
    ] {
        let edges = format!("{edges_header}{line}\n");
        let (batch, issues) = parse_routing_csv(obs.as_bytes(), Some(edges.as_bytes())).unwrap();
        assert!(batch.edges.is_empty(), "{line}");
        assert!(codes(&issues).contains(&code), "{line}: {issues:?}");
        assert!(!issues[0].message.contains(line));
    }
}

#[test]
fn json_validates_rows_and_shapes_without_leaking_values() {
    let bad = json!({
        "asns": [
            {"asn": 0, "name": "SECRET_ASN_NAME", "country_code": "P1"},
            {"asn": 64500, "country_code": "PL"}
        ],
        "observations": [
            {
                "collector": "bad collector!",
                "peer_asn": 4294967296i64,
                "prefix": "203.0.113.1/24",
                "origin_asn": 64500,
                "as_path": [64500],
                "observed_at": "bad-time"
            }
        ],
        "edges": [
            {
                "from_asn": 64500,
                "to_asn": 64500,
                "relationship": "PEER",
                "collectors_count": 1,
                "observed_at": "2026-12-18"
            },
            {
                "from_asn": 64500,
                "to_asn": 64501,
                "relationship": "BOGUS",
                "collectors_count": 0,
                "observed_at": "bad"
            }
        ]
    });
    let (batch, issues) =
        parse_routing_json(&serde_json::to_vec(&bad).unwrap()).expect("per-row issues");
    assert_eq!(batch.asns.len(), 1);
    assert_eq!(batch.asns[0].asn, 64500);
    assert!(batch.observations.is_empty());
    assert!(batch.edges.is_empty());
    let found = codes(&issues);
    for expected in [
        "invalid_asn",
        "invalid_country_code",
        "invalid_collector",
        "invalid_prefix",
        "invalid_observed_at",
        "invalid_edge",
        "invalid_relationship",
        "invalid_collectors_count",
    ] {
        assert!(
            found.contains(&expected),
            "missing issue {expected}: {issues:?}"
        );
    }
    let text = serde_json::to_string(&issues).unwrap();
    assert_no_secret_text(
        &text,
        &[
            "SECRET_ASN_NAME",
            "bad collector!",
            "203.0.113.1/24",
            "2026-12-18T12:00:00Z",
            "bad-time",
        ],
    );

    let (with_fallback, issues) =
        parse_routing_json(br#"{"asns":[{"asn":64500}],"observations":[],"edges":[]}"#)
            .expect("missing name allowed");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(with_fallback.asns[0].name, "AS64500");
}

#[test]
fn json_allows_empty_and_exact_64_as_paths_and_off_path_origin() {
    let exact_64 = vec![64500; 64];
    let payload = json!({
        "observations": [
            {
                "collector": "rrc00",
                "peer_asn": 64500,
                "prefix": "203.0.113.0/24",
                "origin_asn": 64599,
                "as_path": [],
                "observed_at": "2026-12-18T12:00:00Z"
            },
            {
                "collector": "rrc00",
                "peer_asn": 64500,
                "prefix": "198.51.100.0/24",
                "origin_asn": 64500,
                "as_path": exact_64,
                "observed_at": "2026-12-18T12:05:00Z"
            }
        ],
        "edges": []
    });
    let (batch, issues) =
        parse_routing_json(&serde_json::to_vec(&payload).unwrap()).expect("valid paths");
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(batch.observations.len(), 2);
    assert!(batch.observations[0].as_path.is_empty());
    assert_eq!(batch.observations[0].origin_asn, Some(64599));
    assert_eq!(batch.observations[1].as_path.len(), 64);
    assert!(
        batch.observations[1]
            .as_path
            .iter()
            .all(|asn| *asn == 64500)
    );
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    let query = match table {
        "network_asns" => "SELECT count(*) FROM network_asns",
        "network_prefixes" => "SELECT count(*) FROM network_prefixes",
        "network_peering_edges" => "SELECT count(*) FROM network_peering_edges",
        "network_routing_observations" => "SELECT count(*) FROM network_routing_observations",
        "network_import_runs" => "SELECT count(*) FROM network_import_runs",
        "network_sites" => "SELECT count(*) FROM network_sites",
        "stations" => "SELECT count(*) FROM stations",
        "network_routes" => "SELECT count(*) FROM network_routes",
        "network_route_segments" => "SELECT count(*) FROM network_route_segments",
        "network_landing_points" => "SELECT count(*) FROM network_landing_points",
        "network_facilities" => "SELECT count(*) FROM network_facilities",
        other => panic!("unexpected table in test helper: {other}"),
    };
    sqlx::query_scalar(query)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("count {table}: {error}"))
}

async fn routing_counts(pool: &PgPool) -> [i64; 5] {
    [
        count(pool, "network_asns").await,
        count(pool, "network_prefixes").await,
        count(pool, "network_peering_edges").await,
        count(pool, "network_routing_observations").await,
        count(pool, "network_import_runs").await,
    ]
}

async fn untouched_counts(pool: &PgPool) -> [i64; 6] {
    [
        count(pool, "network_sites").await,
        count(pool, "stations").await,
        count(pool, "network_routes").await,
        count(pool, "network_route_segments").await,
        count(pool, "network_landing_points").await,
        count(pool, "network_facilities").await,
    ]
}

fn json_options<'a>(
    source_key: &'a str,
    dataset_name: &'a str,
    dataset_version: Option<&'a str>,
    dry_run: bool,
) -> RoutingImportOptions<'a> {
    RoutingImportOptions {
        source_key,
        format: RoutingImportFormat::Json,
        dataset_name,
        dataset_version,
        dry_run,
    }
}

async fn seed_operator(pool: &PgPool, asn: i64) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO network_operators
             (source_key, external_id, name, normalized_name, asn, operator_type)
         VALUES ('ROUTEVIEWS', $1, 'Synthetic Operator', rf_unaccent(lower('Synthetic Operator')),
                 $2, 'NETWORK')
         RETURNING id",
    )
    .bind(format!("op-syn-{asn}"))
    .bind(asn)
    .fetch_one(pool)
    .await
    .expect("insert synthetic operator")
}

async fn seed_other_source_rows(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO network_asns (asn, name, normalized_name, source_key, fetched_at, active)
         VALUES
             (64598, 'Other Source Alpha', 'other source alpha', 'RIPE_RIS',
              now() - interval '1 day', true),
             (64599, 'Other Source Beta', 'other source beta', 'RIPE_RIS',
              now() - interval '1 day', true)",
    )
    .execute(pool)
    .await
    .expect("seed other-source ASNs");
    sqlx::query(
        "INSERT INTO network_prefixes
             (prefix, af, origin_asn, origin_asn_id, rpki_status, source_key,
              observed_at, fetched_at, active)
         VALUES ('198.51.100.0/24', 4, 64598,
                 (SELECT id FROM network_asns WHERE asn = 64598), 'UNKNOWN', 'RIPE_RIS',
                 '2026-12-17', now() - interval '1 day', true)",
    )
    .execute(pool)
    .await
    .expect("seed other-source prefix");
    sqlx::query(
        "INSERT INTO network_peering_edges
             (from_asn_id, to_asn_id, relationship, source_key, observed_at,
              collectors_count, fetched_at, active)
         VALUES ((SELECT id FROM network_asns WHERE asn = 64598),
                 (SELECT id FROM network_asns WHERE asn = 64599),
                 'PEER', 'RIPE_RIS', '2026-12-17', 1, now() - interval '1 day', true)",
    )
    .execute(pool)
    .await
    .expect("seed other-source edge");
    sqlx::query(
        "INSERT INTO network_routing_observations
             (source_key, collector, peer_asn, prefix, as_path, origin_asn,
              observed_at, fetched_at, active)
         VALUES ('RIPE_RIS', 'rrc00', 64598, '198.51.100.0/24', ARRAY[64598, 64599],
                 64599, '2026-12-17T00:00:00Z', now() - interval '1 day', true)",
    )
    .execute(pool)
    .await
    .expect("seed other-source observation");
}

async fn assert_other_source_rows_active(pool: &PgPool) {
    for (table, predicate) in [
        ("network_asns", "source_key = 'RIPE_RIS'"),
        ("network_prefixes", "source_key = 'RIPE_RIS'"),
        ("network_peering_edges", "source_key = 'RIPE_RIS'"),
        ("network_routing_observations", "source_key = 'RIPE_RIS'"),
    ] {
        let query = format!("SELECT count(*) FROM {table} WHERE {predicate}");
        let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_one(pool)
            .await
            .unwrap();
        let active: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE {predicate} AND active"
        )))
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(total >= 1, "{table} other-source rows missing");
        assert_eq!(active, total, "{table} other-source rows must stay active");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routeviews_json_import_writes_tables_audit_and_soft_deletes_only_own_rows(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let operator_id = seed_operator(&pool, 64500).await;
    let bytes = fixture("routeviews_import.json");
    let (batch, issues) = parse_routing_json(&bytes).expect("parse fixture");
    assert!(issues.is_empty());

    let error = import_routing(
        &pool,
        json_options(
            "ROUTEVIEWS",
            "routeviews-synthetic",
            Some("2026-12-18"),
            false,
        ),
        &batch,
    )
    .await
    .expect_err("write without explicit source bytes must fail closed");
    assert!(
        error.to_string().contains("source bytes required"),
        "{error}"
    );
    assert_eq!(
        routing_counts(&pool).await,
        [0, 0, 0, 0, 0],
        "fail-closed write path must not create rows or audit records"
    );

    let summary = import_routing_with_bytes(
        &pool,
        json_options(
            "ROUTEVIEWS",
            "routeviews-synthetic",
            Some("2026-12-18"),
            false,
        ),
        &batch,
        &bytes,
    )
    .await
    .expect("ROUTEVIEWS import");
    assert_eq!(summary.accepted, 5);
    assert_eq!(summary.rejected, 0);
    assert_eq!(summary.skipped, 0);
    assert!(summary.errors.is_empty());

    type AsnRow = (
        i64,
        String,
        String,
        Option<String>,
        Option<i64>,
        bool,
        String,
    );
    let asns: Vec<AsnRow> = sqlx::query_as(
        "SELECT asn, name, normalized_name, country_code::text, operator_id, active, source_key
         FROM network_asns WHERE source_key = 'ROUTEVIEWS' ORDER BY asn",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(asns.len(), 3);
    assert_eq!(asns[0].0, 64500);
    assert_eq!(asns[0].1, "Synthetic Transit Alpha");
    assert_eq!(asns[0].2, "synthetic transit alpha");
    assert_eq!(asns[0].3.as_deref(), Some("PL"));
    assert_eq!(asns[0].4, Some(operator_id));
    assert!(asns[0].5);
    assert_eq!(asns[0].6, "ROUTEVIEWS");
    assert_eq!(asns[1].0, 64501);
    assert_eq!(asns[1].3.as_deref(), Some("DE"));
    assert_eq!(asns[1].4, None);
    assert_eq!(asns[2].0, 64502);
    assert_eq!(asns[2].1, "AS64502");
    assert_eq!(asns[2].2, "as64502");
    assert_eq!(asns[2].3, None);
    assert!(asns[2].5);

    type PrefixRow = (
        String,
        i16,
        Option<i64>,
        Option<i64>,
        String,
        NaiveDate,
        bool,
    );
    let prefixes: Vec<PrefixRow> = sqlx::query_as(
        "SELECT prefix::text, af, origin_asn, origin_asn_id, rpki_status, observed_at, active
         FROM network_prefixes WHERE source_key = 'ROUTEVIEWS' ORDER BY af",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(prefixes.len(), 2);
    assert_eq!(prefixes[0].0, "203.0.113.0/24");
    assert_eq!(prefixes[0].1, 4);
    assert_eq!(prefixes[0].2, Some(64501));
    assert!(prefixes[0].3.is_some());
    assert_eq!(prefixes[0].4, "UNKNOWN");
    assert_eq!(
        prefixes[0].5,
        NaiveDate::from_ymd_opt(2026, 12, 18).unwrap()
    );
    assert!(prefixes[0].6);
    assert_eq!(prefixes[1].0, "2001:db8::/32");
    assert_eq!(prefixes[1].1, 6);
    assert_eq!(prefixes[1].2, Some(64502));
    assert_eq!(prefixes[1].4, "UNKNOWN");
    assert!(prefixes[1].6);

    type EdgeRow = (i64, i64, String, i32, NaiveDate, bool);
    let edges: Vec<EdgeRow> = sqlx::query_as(
        "SELECT fa.asn, ta.asn, e.relationship, e.collectors_count, e.observed_at, e.active
         FROM network_peering_edges e
         JOIN network_asns fa ON fa.id = e.from_asn_id
         JOIN network_asns ta ON ta.id = e.to_asn_id
         WHERE e.source_key = 'ROUTEVIEWS'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].0, 64500);
    assert_eq!(edges[0].1, 64501);
    assert_eq!(edges[0].2, "PEER");
    assert_eq!(edges[0].3, 2);
    assert_eq!(edges[0].4, NaiveDate::from_ymd_opt(2026, 12, 18).unwrap());
    assert!(edges[0].5);

    type ObsRow = (
        String,
        i64,
        String,
        Option<i64>,
        Vec<i64>,
        DateTime<Utc>,
        bool,
    );
    let observations: Vec<ObsRow> = sqlx::query_as(
        "SELECT collector, peer_asn, prefix::text, origin_asn, as_path, observed_at, active
         FROM network_routing_observations
         WHERE source_key = 'ROUTEVIEWS' ORDER BY observed_at",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(observations.len(), 2);
    assert_eq!(observations[0].0, "route-views2");
    assert_eq!(observations[0].1, 64500);
    assert_eq!(observations[0].2, "203.0.113.0/24");
    assert_eq!(observations[0].3, Some(64501));
    assert_eq!(observations[0].4, vec![64500, 64501]);
    assert_eq!(
        observations[0].5,
        DateTime::parse_from_rfc3339("2026-12-18T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    );
    assert!(observations[0].6);
    assert_eq!(observations[1].0, "rrc00");
    assert_eq!(observations[1].2, "2001:db8::/32");
    assert_eq!(observations[1].4, vec![64502]);

    type RunRow = (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Value,
        String,
        Option<String>,
        Option<DateTime<Utc>>,
    );
    let run: RunRow = sqlx::query_as(
        "SELECT source_key, import_kind, dataset_name, dataset_version,
                file_sha256::text, record_counts, status, error, finished_at
         FROM network_import_runs WHERE source_key = 'ROUTEVIEWS' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "ROUTEVIEWS");
    assert_eq!(run.1, "ROUTING");
    assert_eq!(run.2, "routeviews-synthetic");
    assert_eq!(run.3.as_deref(), Some("2026-12-18"));
    assert_eq!(run.4.as_deref(), Some(sha256_hex(&bytes).as_str()));
    assert_eq!(run.5, json!({"asns": 3, "observations": 2, "edges": 1}));
    assert_eq!(run.6, "SUCCEEDED");
    assert_eq!(run.7, None);
    assert!(run.8.is_some());
    let (started_at, finished_at): (DateTime<Utc>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT started_at, finished_at FROM network_import_runs
         WHERE source_key = 'ROUTEVIEWS' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let finished_at = finished_at.expect("successful run has finished_at");
    assert!(
        finished_at >= started_at,
        "audit finished_at {finished_at} must not precede started_at {started_at}"
    );
    assert_eq!(routing_counts(&pool).await, [3, 2, 1, 2, 1]);
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    seed_other_source_rows(&pool).await;
    for table in [
        "network_asns",
        "network_prefixes",
        "network_peering_edges",
        "network_routing_observations",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET fetched_at = now() + interval '1 hour'
             WHERE source_key = 'ROUTEVIEWS'"
        )))
        .execute(&pool)
        .await
        .unwrap();
    }
    let second = json!({
        "asns": [
            {"asn": 64500, "name": "Synthetic Transit Alpha", "country_code": "PL"},
            {"asn": 64501, "name": "Synthetic Eyeball Beta", "country_code": "DE"}
        ],
        "observations": [{
            "collector": "route-views2",
            "peer_asn": 64500,
            "prefix": "203.0.113.0/24",
            "origin_asn": 64501,
            "as_path": [64500, 64501],
            "observed_at": "2026-12-18T12:00:00Z"
        }],
        "edges": []
    });
    let second_bytes = serde_json::to_vec(&second).unwrap();
    let (second_batch, issues) = parse_routing_json(&second_bytes).expect("parse second");
    assert!(issues.is_empty());
    let summary2 = import_routing_with_bytes(
        &pool,
        json_options(
            "ROUTEVIEWS",
            "routeviews-synthetic",
            Some("2026-12-19"),
            false,
        ),
        &second_batch,
        &second_bytes,
    )
    .await
    .expect("second ROUTEVIEWS import");
    assert_eq!(summary2.accepted, 3);
    assert!(
        summary2.deactivated >= 4,
        "old rows should be soft-deleted: {summary2:?}"
    );

    let asn_state: Vec<(i64, bool)> = sqlx::query_as(
        "SELECT asn, active FROM network_asns WHERE source_key = 'ROUTEVIEWS' ORDER BY asn",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        asn_state,
        vec![(64500, true), (64501, true), (64502, false)]
    );
    let prefix_state: Vec<(i16, bool)> = sqlx::query_as(
        "SELECT af, active FROM network_prefixes WHERE source_key = 'ROUTEVIEWS' ORDER BY af",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(prefix_state, vec![(4, true), (6, false)]);
    let edge_state: Vec<(bool,)> =
        sqlx::query_as("SELECT active FROM network_peering_edges WHERE source_key = 'ROUTEVIEWS'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(edge_state, vec![(false,)]);
    let obs_state: Vec<(String, bool)> = sqlx::query_as(
        "SELECT prefix::text, active FROM network_routing_observations
         WHERE source_key = 'ROUTEVIEWS' ORDER BY observed_at",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        obs_state,
        vec![
            ("203.0.113.0/24".to_string(), true),
            ("2001:db8::/32".to_string(), false)
        ]
    );
    assert_other_source_rows_active(&pool).await;

    let run2: (Option<String>, Value, String) = sqlx::query_as(
        "SELECT file_sha256::text, record_counts, status
         FROM network_import_runs WHERE source_key = 'ROUTEVIEWS' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run2.0.as_deref(), Some(sha256_hex(&second_bytes).as_str()));
    assert_eq!(run2.1, json!({"asns": 2, "observations": 1, "edges": 0}));
    assert_eq!(run2.2, "SUCCEEDED");
    let (run2_started, run2_finished): (DateTime<Utc>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT started_at, finished_at FROM network_import_runs
         WHERE source_key = 'ROUTEVIEWS' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let run2_finished = run2_finished.expect("second run finished_at");
    assert!(
        run2_finished >= run2_started,
        "second audit finished_at {run2_finished} must not precede started_at {run2_started}"
    );
    let total_runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM network_import_runs WHERE source_key='ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(total_runs, 2);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routeviews_csv_import_with_edges_records_sha_and_counts(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let obs = fixture("routeviews_observations.csv");
    let edges = fixture("routeviews_edges.csv");
    let (batch, issues) = parse_routing_csv(&obs, Some(&edges)).expect("parse csv");
    assert!(issues.is_empty());
    let summary = import_routing_with_source_bytes(
        &pool,
        RoutingImportOptions {
            source_key: "ROUTEVIEWS",
            format: RoutingImportFormat::Csv,
            dataset_name: "routeviews-csv",
            dataset_version: None,
            dry_run: false,
        },
        &batch,
        &obs,
        Some(&edges),
    )
    .await
    .expect("csv import");
    assert_eq!(summary.accepted, 4);
    assert_eq!(summary.rejected, 0);

    let asn_names: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT asn, name, normalized_name FROM network_asns
         WHERE source_key = 'ROUTEVIEWS' ORDER BY asn",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        asn_names,
        vec![
            (64500, "AS64500".to_string(), "as64500".to_string()),
            (64501, "AS64501".to_string(), "as64501".to_string()),
            (64502, "AS64502".to_string(), "as64502".to_string()),
        ]
    );
    let edge_rows: Vec<(i64, i64, String, i32, bool)> = sqlx::query_as(
        "SELECT fa.asn, ta.asn, e.relationship, e.collectors_count, e.active
         FROM network_peering_edges e
         JOIN network_asns fa ON fa.id = e.from_asn_id
         JOIN network_asns ta ON ta.id = e.to_asn_id
         WHERE e.source_key = 'ROUTEVIEWS' ORDER BY fa.asn",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        edge_rows,
        vec![
            (64500, 64501, "PEER".to_string(), 2, true),
            (64501, 64502, "UPSTREAM".to_string(), 3, true),
        ]
    );
    let run: (Option<String>, Value, String, String) = sqlx::query_as(
        "SELECT file_sha256::text, record_counts, status, import_kind
         FROM network_import_runs WHERE source_key = 'ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let expected_sha = csv_source_sha256(&obs, &edges);
    assert_ne!(expected_sha, sha256_hex(&obs));
    assert_eq!(run.0.as_deref(), Some(expected_sha.as_str()));
    assert_eq!(run.1, json!({"asns": 3, "observations": 2, "edges": 2}));
    assert_eq!(run.2, "SUCCEEDED");
    assert_eq!(run.3, "ROUTING");
    assert_eq!(routing_counts(&pool).await, [3, 2, 2, 2, 1]);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fallback_asn_name_preserves_curated_name(pool: PgPool) {
    sqlx::query(
        "INSERT INTO network_asns
             (asn, name, normalized_name, country_code, source_key, fetched_at, active)
         VALUES (64500, 'Curated Network Operator', 'curated network operator', 'PL',
                 'ROUTEVIEWS', now() - interval '1 day', true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let obs = fixture("routeviews_observations.csv");
    let (batch, issues) = parse_routing_csv(&obs, None).expect("parse csv");
    assert!(issues.is_empty());
    let summary = import_routing_with_bytes(
        &pool,
        RoutingImportOptions {
            source_key: "ROUTEVIEWS",
            format: RoutingImportFormat::Csv,
            dataset_name: "curated-asn-name",
            dataset_version: None,
            dry_run: false,
        },
        &batch,
        &obs,
    )
    .await
    .expect("csv import");
    assert_eq!(summary.accepted, 2);
    let rows: Vec<(i64, String, String, bool)> = sqlx::query_as(
        "SELECT asn, name, normalized_name, active FROM network_asns
         WHERE source_key = 'ROUTEVIEWS' ORDER BY asn",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            (
                64500,
                "Curated Network Operator".to_string(),
                "curated network operator".to_string(),
                true
            ),
            (64501, "AS64501".to_string(), "as64501".to_string(), true),
            (64502, "AS64502".to_string(), "as64502".to_string(), true),
        ]
    );
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn failed_routing_audit_redacts_urls_emails_and_secrets(pool: PgPool) {
    let sha = "a".repeat(64);
    record_failed_routing_run(
        &pool,
        json_options("ROUTEVIEWS", "redact-audit", None, false),
        Some(&sha),
        "failed at https://secret.example/path mail leak@example.invalid password=hunter2 token=tok123 apikey=key987 secret=s3cr3t ok",
    )
    .await
    .expect("record failed run");
    let (error, started_at, finished_at): (Option<String>, DateTime<Utc>, Option<DateTime<Utc>>) =
        sqlx::query_as(
            "SELECT error, started_at, finished_at FROM network_import_runs
             WHERE source_key = 'ROUTEVIEWS'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
    let error = error.expect("failed run error");
    assert!(error.contains("[redacted]"), "{error}");
    assert!(error.contains("ok"), "{error}");
    for forbidden in [
        "https://secret.example/path",
        "leak@example.invalid",
        "hunter2",
        "tok123",
        "key987",
        "s3cr3t",
    ] {
        assert!(!error.contains(forbidden), "leaked {forbidden}: {error}");
    }
    assert!(finished_at.is_some_and(|finished| finished >= started_at));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_gate_blocks_pending_disabled_and_missing_consent_but_allows_dry_run(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let bytes = fixture("routeviews_import.json");
    let (batch, issues) = parse_routing_json(&bytes).expect("parse fixture");
    assert!(issues.is_empty());

    let dry = import_routing(
        &pool,
        json_options("RIPE_RIS", "dry-pending", None, true),
        &batch,
    )
    .await
    .expect("dry run on pending source");
    assert_eq!(dry.accepted, 5);
    assert_eq!(dry.rejected, 0);
    assert_eq!(routing_counts(&pool).await, [0, 0, 0, 0, 0]);
    assert_eq!(untouched_counts(&pool).await, untouched_before);

    for key in ["RIPE_RIS", "RIPESTAT"] {
        let error = import_routing(&pool, json_options(key, "blocked", None, false), &batch)
            .await
            .expect_err("pending source write must be blocked");
        assert_eq!(error.to_string(), format!("source gate blocked: {key}"));
    }
    assert_eq!(routing_counts(&pool).await, [0, 0, 0, 0, 0]);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'ROUTEVIEWS'")
        .execute(&pool)
        .await
        .unwrap();
    let error = import_routing(
        &pool,
        json_options("ROUTEVIEWS", "disabled", None, false),
        &batch,
    )
    .await
    .expect_err("disabled source write must be blocked");
    assert_eq!(error.to_string(), "source gate blocked: ROUTEVIEWS");
    assert_eq!(routing_counts(&pool).await, [0, 0, 0, 0, 0]);

    sqlx::query(
        "INSERT INTO source_catalog
             (key, name, category, license, attribution, enabled, auth_mode, key_free,
              terms_url, license_status, privacy_review, data_freshness,
              refresh_interval_secs, daily_budget, stale_after_secs, confidence,
              consent_required)
         VALUES ('TEST_CONSENT_ROUTING', 'Synthetic Consent Routing', 'NETWORK_INFRA',
                 'Synthetic test licence', 'Synthetic test attribution', true,
                 'FREE_NO_KEY', true, 'https://example.invalid/terms', 'pending',
                 'Synthetic test privacy review', 'WEEKLY', 3600, 1, 86400, 'MEDIUM',
                 true)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let error = import_routing(
        &pool,
        json_options("TEST_CONSENT_ROUTING", "consent-missing", None, false),
        &batch,
    )
    .await
    .expect_err("missing consent must block");
    assert_eq!(
        error.to_string(),
        "source gate blocked: TEST_CONSENT_ROUTING"
    );
    assert_eq!(routing_counts(&pool).await, [0, 0, 0, 0, 0]);

    let missing = import_routing(
        &pool,
        json_options("NO_SUCH_ROUTING", "x", None, true),
        &batch,
    )
    .await
    .expect_err("missing source");
    assert!(missing.to_string().contains("NO_SUCH_ROUTING"), "{missing}");

    sqlx::query(
        "UPDATE source_catalog
         SET license_status = 'approved', consent_reference = 'synthetic-consent',
             consent_date = '2026-12-01'
         WHERE key = 'TEST_CONSENT_ROUTING'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let ok = import_routing_with_bytes(
        &pool,
        json_options("TEST_CONSENT_ROUTING", "consent-recorded", None, false),
        &batch,
        &bytes,
    )
    .await
    .expect("consent recorded allows import");
    assert_eq!(ok.accepted, 5);
    let run: (String, String) = sqlx::query_as(
        "SELECT import_kind, status FROM network_import_runs
         WHERE source_key = 'TEST_CONSENT_ROUTING'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run, ("ROUTING".to_string(), "SUCCEEDED".to_string()));
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_import_rolls_back_and_records_failed_audit_on_write_error(pool: PgPool) {
    let untouched_before = untouched_counts(&pool).await;
    let batch = RoutingImportBatch {
        asns: vec![RoutingAsnRow {
            asn: 64500,
            name: "Synthetic Country Failure".to_string(),
            country_code: Some("ZZ".to_string()),
        }],
        observations: Vec::new(),
        edges: Vec::new(),
    };
    let error = import_routing_with_bytes(
        &pool,
        json_options("ROUTEVIEWS", "rollback-test", None, false),
        &batch,
        b"synthetic-rollback-source",
    )
    .await
    .expect_err("unsupported country FK must fail import");
    assert!(!error.to_string().is_empty());
    let counts = routing_counts(&pool).await;
    assert_eq!(&counts[0..4], &[0, 0, 0, 0], "data tables must roll back");
    assert_eq!(counts[4], 1, "failed audit run must be recorded");
    let run: (String, String, String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT import_kind, status, dataset_name, error, file_sha256::text
         FROM network_import_runs WHERE source_key = 'ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, "ROUTING");
    assert_eq!(run.1, "FAILED");
    assert_eq!(run.2, "rollback-test");
    assert!(
        run.3.as_deref().is_some_and(|text| !text.is_empty()),
        "failed run needs sanitized error"
    );
    assert!(
        run.4.as_deref().is_some_and(|hash| hash.len() == 64),
        "failed run still records sha256"
    );
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn routing_import_ignores_unknown_fields_and_never_stores_peer_ip_raw_or_contacts(
    pool: PgPool,
) {
    let payload = json!({
        "asns": [{
            "asn": 64500,
            "name": "Synthetic Transit",
            "country_code": "PL",
            "contact_email": "person@example.invalid",
            "phone": "+48111222333",
            "raw": "raw-secret-asn"
        }],
        "observations": [{
            "collector": "route-views2",
            "peer_asn": 64500,
            "prefix": "203.0.113.0/24",
            "origin_asn": 64500,
            "as_path": [64500],
            "observed_at": "2026-12-18T12:00:00Z",
            "peer_ip": "192.0.2.77",
            "next_hop": "192.0.2.1",
            "raw": "raw-secret-observation",
            "contact": "secret-contact-value"
        }],
        "edges": [{
            "from_asn": 64500,
            "to_asn": 64501,
            "relationship": "PEER",
            "collectors_count": 1,
            "observed_at": "2026-12-18",
            "peer_ip": "192.0.2.88",
            "raw": "raw-secret-edge"
        }]
    });
    let bytes = serde_json::to_vec(&payload).unwrap();
    let (batch, issues) = parse_routing_json(&bytes).expect("parse with unknown fields");
    assert!(issues.is_empty(), "{issues:?}");
    let summary = import_routing_with_bytes(
        &pool,
        json_options("ROUTEVIEWS", "redaction-test", None, false),
        &batch,
        &bytes,
    )
    .await
    .expect("import succeeds while ignoring unknown fields");

    let summary_json = serde_json::to_string(&summary).unwrap();
    let secrets = [
        "192.0.2.77",
        "192.0.2.1",
        "192.0.2.88",
        "raw-secret-asn",
        "raw-secret-observation",
        "raw-secret-edge",
        "secret-contact-value",
        "person@example.invalid",
        "+48111222333",
    ];
    assert_no_secret_text(&summary_json, &secrets);
    for table in [
        "network_asns",
        "network_prefixes",
        "network_peering_edges",
        "network_routing_observations",
        "network_import_runs",
    ] {
        let query =
            format!("SELECT COALESCE(string_agg(row_to_json(t)::text, ' '), '') FROM {table} t");
        let text: String = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_no_secret_text(&text, &secrets);
        let columns: Vec<String> = sqlx::query_scalar(
            "SELECT column_name FROM information_schema.columns
             WHERE table_schema = 'public' AND table_name = $1",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .unwrap();
        for column in columns {
            for forbidden in ["peer_ip", "next_hop", "raw", "contact", "email", "phone"] {
                assert!(
                    !column.to_ascii_lowercase().contains(forbidden),
                    "{table}.{column} exposes forbidden {forbidden}"
                );
            }
        }
    }
    let run: (Option<String>, Value) = sqlx::query_as(
        "SELECT error, record_counts FROM network_import_runs WHERE source_key='ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(run.0, None);
    assert_eq!(run.1, json!({"asns": 2, "observations": 1, "edges": 1}));
}

async fn test_database_url(pool: &PgPool) -> String {
    let database: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await
        .unwrap();
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let prefix = base
        .rsplit_once('/')
        .map(|(prefix, _)| prefix)
        .expect("DATABASE_URL must contain a database path");
    format!("{prefix}/{database}")
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cli_csv_with_edges_file_imports_and_hashes_primary_and_edges(pool: PgPool) {
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-routing-import");
    let obs_path = fixture_path("routeviews_observations.csv");
    let edges_path = fixture_path("routeviews_edges.csv");
    let obs = fixture("routeviews_observations.csv");
    let edges = fixture("routeviews_edges.csv");
    let output = std::process::Command::new(binary)
        .args([
            "--source",
            "ROUTEVIEWS",
            "--format",
            "csv",
            "--file",
            obs_path.to_str().unwrap(),
            "--edges-file",
            edges_path.to_str().unwrap(),
            "--dataset-name",
            "cli-csv-edges",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let summary: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(summary["accepted"], 4);
    assert_eq!(summary["rejected"], 0);
    let run: (
        Option<String>,
        Value,
        String,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
    ) = sqlx::query_as(
        "SELECT file_sha256::text, record_counts, status, started_at, finished_at
         FROM network_import_runs WHERE source_key = 'ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let expected = csv_source_sha256(&obs, &edges);
    assert_eq!(run.0.as_deref(), Some(expected.as_str()));
    assert_ne!(run.0.as_deref(), Some(sha256_hex(&obs).as_str()));
    assert_eq!(run.1, json!({"asns": 3, "observations": 2, "edges": 2}));
    assert_eq!(run.2, "SUCCEEDED");
    assert!(run.4.is_some_and(|finished| finished >= run.3));
    assert_eq!(routing_counts(&pool).await, [3, 2, 2, 2, 1]);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn cli_validation_failure_budget_and_gate_exit_codes_without_sensitive_leaks(pool: PgPool) {
    let database_url = test_database_url(&pool).await;
    let binary = env!("CARGO_BIN_EXE_network-routing-import");
    let untouched_before = untouched_counts(&pool).await;

    let dir = tempfile::tempdir().unwrap();
    let failing = json!({
        "asns": [{
            "asn": 64500,
            "name": "Synthetic Failing ASN",
            "country_code": "PL",
            "contact_email": "leak@example.invalid",
            "raw": "CLI_RAW_SECRET"
        }],
        "observations": [{
            "collector": "route-views2",
            "peer_asn": 64500,
            "prefix": "203.0.113.1/24",
            "origin_asn": 64500,
            "as_path": [64500],
            "observed_at": "2026-12-18T12:00:00Z",
            "peer_ip": "192.0.2.123",
            "next_hop": "192.0.2.1",
            "raw": "CLI_RAW_SECRET",
            "contact": "CLI_CONTACT_SECRET"
        }],
        "edges": []
    });
    let failing_path = dir.path().join("failing.json");
    let failing_bytes = serde_json::to_vec(&failing).unwrap();
    std::fs::write(&failing_path, &failing_bytes).unwrap();

    let output = std::process::Command::new(binary)
        .args([
            "--source",
            "ROUTEVIEWS",
            "--format",
            "json",
            "--file",
            failing_path.to_str().unwrap(),
            "--dataset-name",
            "cli-failure",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("invalid_prefix"), "{stderr}");
    let secrets = [
        "192.0.2.123",
        "192.0.2.1",
        "CLI_RAW_SECRET",
        "CLI_CONTACT_SECRET",
        "leak@example.invalid",
        "203.0.113.1/24",
    ];
    assert_no_secret_text(&stderr, &secrets);

    let counts = routing_counts(&pool).await;
    assert_eq!(&counts[0..4], &[0, 0, 0, 0]);
    assert_eq!(counts[4], 1);
    let failed: (String, String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT import_kind, status, file_sha256::text, error
         FROM network_import_runs WHERE source_key = 'ROUTEVIEWS'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(failed.0, "ROUTING");
    assert_eq!(failed.1, "FAILED");
    assert_eq!(
        failed.2.as_deref(),
        Some(sha256_hex(&failing_bytes).as_str())
    );
    let error_text = failed.3.unwrap();
    assert!(error_text.contains("invalid_prefix"), "{error_text}");
    assert_no_secret_text(&error_text, &secrets);

    let valid_path = fixture_path("routeviews_import.json");
    let counts_before_dry = routing_counts(&pool).await;
    let dry = std::process::Command::new(binary)
        .args([
            "--source",
            "RIPE_RIS",
            "--format",
            "json",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-dry",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(
        dry.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let summary: Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(summary["accepted"], 5);
    assert_eq!(summary["rejected"], 0);
    assert_eq!(routing_counts(&pool).await, counts_before_dry);

    let missing_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "NO_SUCH_ROUTING",
            "--format",
            "json",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-dry-missing",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(missing_dry.status.code(), Some(1));
    let missing_stderr = String::from_utf8_lossy(&missing_dry.stderr);
    assert!(
        missing_stderr.contains("source not found: NO_SUCH_ROUTING"),
        "{missing_stderr}"
    );
    assert_eq!(routing_counts(&pool).await, counts_before_dry);

    let empty_dataset = std::process::Command::new(binary)
        .args([
            "--source",
            "RIPE_RIS",
            "--format",
            "json",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "   ",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(empty_dataset.status.code(), Some(1));
    let dataset_stderr = String::from_utf8_lossy(&empty_dataset.stderr);
    assert!(
        dataset_stderr.contains("dataset_name must not be empty"),
        "{dataset_stderr}"
    );
    assert_eq!(routing_counts(&pool).await, counts_before_dry);

    let invalid_rows_path = dir.path().join("invalid-rows.csv");
    std::fs::write(
        &invalid_rows_path,
        "collector,peer_asn,prefix,origin_asn,as_path,observed_at\n\
         route-views2,64500,203.0.113.1/24,64500,64500,2026-12-18T12:00:00Z\n",
    )
    .unwrap();
    let invalid_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "RIPE_RIS",
            "--format",
            "csv",
            "--file",
            invalid_rows_path.to_str().unwrap(),
            "--dataset-name",
            "cli-dry-invalid-row",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert!(invalid_dry.status.success());
    let invalid_summary: Value = serde_json::from_slice(&invalid_dry.stdout).unwrap();
    assert_eq!(invalid_summary["rejected"], 1);
    assert_eq!(invalid_summary["errors"][0]["code"], "invalid_prefix");
    assert_eq!(routing_counts(&pool).await, counts_before_dry);

    let forbidden_path = dir.path().join("forbidden.csv");
    std::fs::write(
        &forbidden_path,
        "collector,peer_asn,prefix,origin_asn,as_path,observed_at,peer_ip\n\
         route-views2,64500,203.0.113.0/24,64500,64500,2026-12-18T12:00:00Z,192.0.2.99\n",
    )
    .unwrap();
    let forbidden_dry = std::process::Command::new(binary)
        .args([
            "--source",
            "RIPE_RIS",
            "--format",
            "csv",
            "--file",
            forbidden_path.to_str().unwrap(),
            "--dataset-name",
            "cli-dry-forbidden",
            "--dry-run",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(forbidden_dry.status.code(), Some(1));
    let forbidden_stderr = String::from_utf8_lossy(&forbidden_dry.stderr);
    assert!(
        forbidden_stderr.contains("forbidden_field"),
        "{forbidden_stderr}"
    );
    assert!(
        !forbidden_stderr.contains("192.0.2.99"),
        "{forbidden_stderr}"
    );
    assert_eq!(routing_counts(&pool).await, counts_before_dry);

    let blocked = std::process::Command::new(binary)
        .args([
            "--source",
            "RIPE_RIS",
            "--format",
            "json",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-blocked",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(blocked.status.code(), Some(1));
    assert!(blocked.stdout.is_empty());
    let blocked_stderr = String::from_utf8_lossy(&blocked.stderr);
    assert!(
        blocked_stderr.contains("source gate blocked: RIPE_RIS"),
        "{blocked_stderr}"
    );
    assert_eq!(routing_counts(&pool).await, counts_before_dry);

    sqlx::query("UPDATE source_catalog SET enabled = false WHERE key = 'ROUTEVIEWS'")
        .execute(&pool)
        .await
        .unwrap();
    let disabled = std::process::Command::new(binary)
        .args([
            "--source",
            "ROUTEVIEWS",
            "--format",
            "json",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "cli-disabled",
        ])
        .env("DATABASE_URL", &database_url)
        .output()
        .unwrap();
    assert_eq!(disabled.status.code(), Some(1));
    let disabled_stderr = String::from_utf8_lossy(&disabled.stderr);
    assert!(
        disabled_stderr.contains("source gate blocked: ROUTEVIEWS"),
        "{disabled_stderr}"
    );
    assert_eq!(routing_counts(&pool).await, counts_before_dry);
    assert_eq!(untouched_counts(&pool).await, untouched_before);
}

#[test]
fn cli_binary_help_version_and_dry_run_validates_dataset_name_without_database() {
    let binary = env!("CARGO_BIN_EXE_network-routing-import");
    let version = std::process::Command::new(binary)
        .arg("--version")
        .output()
        .unwrap();
    assert!(version.status.success());
    let help = std::process::Command::new(binary)
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    for expected in [
        "--source",
        "--format",
        "--file",
        "--edges-file",
        "--dataset-name",
        "--dataset-version",
        "--dry-run",
    ] {
        assert!(stdout.contains(expected), "missing {expected} in help");
    }

    for args in [
        vec![
            "--source",
            "ROUTEVIEWS",
            "--format",
            "xml",
            "--file",
            "/tmp/x",
            "--dataset-name",
            "x",
        ],
        vec![
            "--source",
            "ROUTEVIEWS",
            "--file",
            "/tmp/x",
            "--dataset-name",
            "x",
        ],
        vec![
            "--source",
            "ROUTEVIEWS",
            "--format",
            "json",
            "--file",
            "/tmp/x",
        ],
    ] {
        let output = std::process::Command::new(binary)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
    }

    let valid_path = fixture_path("routeviews_import.json");
    let empty_dataset = std::process::Command::new(binary)
        .args([
            "--source",
            "RIPE_RIS",
            "--format",
            "json",
            "--file",
            valid_path.to_str().unwrap(),
            "--dataset-name",
            "   ",
            "--dry-run",
        ])
        .env_remove("DATABASE_URL")
        .output()
        .unwrap();
    assert_eq!(empty_dataset.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&empty_dataset.stderr);
    assert!(
        stderr.contains("dataset_name must not be empty"),
        "{stderr}"
    );
}
