//! Offline route/landing import for `network-route-import`.
//!
//! Parses JSON manifests, GeoJSON FeatureCollections, or CSV directories with
//! the Task 3 parsers, validates manifests, and persists allowlisted route,
//! landing point, segment and route-landing rows inside one transaction with
//! `network_import_runs` audit rows. A dry run parses and validates without
//! writing; non-dry runs require an approved+enabled source (plus recorded
//! consent when the source requires it).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};

use crate::network_geo::{
    curved_approximation, simplify_for_import, straight_approximation, validate_coordinates,
};
use crate::network_refs::{ImportIssue, ImportSummary};
use crate::network_routes::{
    EndpointKind, EndpointRef, ParsedLandingPoint, ParsedRoute, ParsedSegment, RouteImportFormat,
    RouteImportManifest, normalize_owners, parse_csv_dir, parse_manifest_json,
    parse_routes_geojson, validate_manifest,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceGateState {
    Approved,
    Pending,
    Disabled,
    Rejected,
    Missing,
}

#[derive(Debug, Clone, Copy)]
pub struct RouteImportOptions<'a> {
    pub source_key: &'a str,
    pub format: RouteImportFormat,
    pub path: &'a Path,
    pub dataset_name: &'a str,
    pub dataset_version: Option<&'a str>,
    pub dry_run: bool,
}

type RouteGateRow = (
    bool,
    String,
    bool,
    Option<String>,
    Option<chrono::NaiveDate>,
);

type LandingEndpointRow = (i64, Option<String>, Option<f64>, Option<f64>);

type SegmentGeometry = (Vec<(f64, f64)>, String, bool);

pub async fn check_route_source_gate(pool: &PgPool, source_key: &str) -> Result<SourceGateState> {
    let row: Option<RouteGateRow> = sqlx::query_as(
        "SELECT enabled, license_status, consent_required, consent_reference, consent_date
         FROM source_catalog
         WHERE key = $1",
    )
    .bind(source_key)
    .fetch_optional(pool)
    .await?;
    let Some((enabled, license_status, consent_required, consent_reference, consent_date)) = row
    else {
        return Ok(SourceGateState::Missing);
    };
    match license_status.as_str() {
        "approved" => {}
        "rejected" => return Ok(SourceGateState::Rejected),
        _ => return Ok(SourceGateState::Pending),
    }
    if !enabled {
        return Ok(SourceGateState::Disabled);
    }
    if consent_required {
        let has_reference = consent_reference
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty());
        if !has_reference || consent_date.is_none() {
            return Ok(SourceGateState::Pending);
        }
    }
    Ok(SourceGateState::Approved)
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn route_import_hash(format: RouteImportFormat, path: &Path, file_bytes: &[u8]) -> Result<String> {
    match format {
        RouteImportFormat::Json | RouteImportFormat::GeoJson => Ok(sha256_hex(file_bytes)),
        RouteImportFormat::CsvDir => {
            let entries =
                std::fs::read_dir(path).map_err(|_| anyhow!("cannot read csv-dir input"))?;
            let mut files: Vec<(String, PathBuf)> = Vec::new();
            for entry in entries {
                let entry = entry.map_err(|_| anyhow!("cannot read csv-dir entry"))?;
                let file_type = entry
                    .file_type()
                    .map_err(|_| anyhow!("cannot read csv-dir entry type"))?;
                if !file_type.is_file() {
                    continue;
                }
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow!("invalid csv-dir filename"))?;
                files.push((name, entry.path()));
            }
            files.sort_by(|left, right| left.0.cmp(&right.0));
            let mut hasher = Sha256::new();
            for (name, file_path) in files {
                hasher.update(name.as_bytes());
                let bytes =
                    std::fs::read(&file_path).map_err(|_| anyhow!("cannot read csv-dir file"))?;
                hasher.update(&bytes);
            }
            Ok(hex::encode(hasher.finalize()))
        }
    }
}

fn sanitize_error(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let redacted = cleaned
        .split_whitespace()
        .map(|token| {
            let lower = token.to_ascii_lowercase();
            let sensitive = token.contains('@')
                || lower.contains("://")
                || lower.contains("password=")
                || lower.contains("passwd=")
                || lower.contains("secret=")
                || lower.contains("token=")
                || lower.contains("apikey=");
            if sensitive { "[redacted]" } else { token }
        })
        .collect::<Vec<_>>()
        .join(" ");
    redacted.chars().take(500).collect()
}

pub async fn import_routes(
    pool: &PgPool,
    options: RouteImportOptions<'_>,
    file_bytes: &[u8],
) -> Result<ImportSummary> {
    if options.dataset_name.trim().is_empty() {
        bail!("dataset_name must not be empty");
    }
    let gate = check_route_source_gate(pool, options.source_key).await?;
    if !options.dry_run && gate != SourceGateState::Approved {
        bail!("source gate blocked: {}", options.source_key);
    }
    if gate == SourceGateState::Missing {
        bail!("source not found: {}", options.source_key);
    }

    let manifest = match options.format {
        RouteImportFormat::Json => parse_manifest_json(file_bytes)?,
        RouteImportFormat::GeoJson => parse_routes_geojson(file_bytes)?,
        RouteImportFormat::CsvDir => parse_csv_dir(options.path)?,
    };

    let mut issues: Vec<ImportIssue> = validate_manifest(&manifest)
        .into_iter()
        .filter(|issue| {
            // Manifest-absent landing references are validated against active
            // DB landing points for the same source below (dry run) or inside
            // the import transaction (non-dry run).
            issue.code != "unknown_landing"
        })
        .collect();
    if options.dry_run {
        let mut connection = pool.acquire().await?;
        issues
            .extend(dry_run_endpoint_issues(&mut connection, options.source_key, &manifest).await?);
        if issues.is_empty() {
            return Ok(ImportSummary {
                accepted: manifest.routes.len(),
                ..Default::default()
            });
        }
        return Ok(ImportSummary {
            rejected: issues.len(),
            errors: issues,
            ..Default::default()
        });
    }
    if !issues.is_empty() {
        let details = issues
            .iter()
            .map(|issue| format!("{}: {}", issue.code, issue.message))
            .collect::<Vec<_>>()
            .join("; ");
        bail!("route manifest validation failed: {details}");
    }

    let file_sha256 = route_import_hash(options.format, options.path, file_bytes)?;
    let mut tx = pool.begin().await?;
    let run_id: i64 = sqlx::query_scalar(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, started_at)
         VALUES ($1, 'ROUTES', $2, $3, $4, '{}'::jsonb, 'RUNNING', now())
         RETURNING id",
    )
    .bind(options.source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(file_sha256.as_str())
    .fetch_one(&mut *tx)
    .await?;

    let result = import_manifest_in_tx(&mut tx, options.source_key, &manifest).await;
    match result {
        Ok((summary, record_counts)) => {
            sqlx::query(
                "UPDATE network_import_runs
                 SET status = 'SUCCEEDED', record_counts = $2, finished_at = now()
                 WHERE id = $1",
            )
            .bind(run_id)
            .bind(record_counts)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(summary)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

pub async fn record_failed_route_run(
    pool: &PgPool,
    options: RouteImportOptions<'_>,
    file_bytes: &[u8],
    error: &str,
) -> Result<()> {
    let file_sha256 = route_import_hash(options.format, options.path, file_bytes).ok();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO network_import_runs
             (source_key, import_kind, dataset_name, dataset_version,
              file_sha256, record_counts, status, error, started_at, finished_at)
         VALUES ($1, 'ROUTES', $2, $3, $4, '{}'::jsonb, 'FAILED', $5, now(), now())",
    )
    .bind(options.source_key)
    .bind(options.dataset_name)
    .bind(options.dataset_version)
    .bind(file_sha256.as_deref())
    .bind(sanitize_error(error))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

fn push_dry_issue(issues: &mut Vec<ImportIssue>, row: usize, code: &str, message: String) {
    issues.push(ImportIssue {
        row: Some(row),
        code: code.to_string(),
        message,
    });
}

async fn dry_run_endpoint_issues(
    conn: &mut PgConnection,
    source_key: &str,
    manifest: &RouteImportManifest,
) -> Result<Vec<ImportIssue>> {
    let manifest_landings: HashMap<&str, &ParsedLandingPoint> = manifest
        .landing_points
        .iter()
        .map(|landing| (landing.external_id.as_str(), landing))
        .collect();
    let mut issues = Vec::new();
    for (route_index, route) in manifest.routes.iter().enumerate() {
        let route_number = route_index + 1;
        for landing_ref in &route.landings {
            if manifest_landings.contains_key(landing_ref.as_str()) {
                continue;
            }
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(
                     SELECT 1 FROM network_landing_points
                     WHERE source_key = $1 AND external_id = $2 AND active
                 )",
            )
            .bind(source_key)
            .bind(landing_ref)
            .fetch_one(&mut *conn)
            .await?;
            if !exists {
                push_dry_issue(
                    &mut issues,
                    route_number,
                    "unknown_landing",
                    format!("route {route_number}: unknown_landing"),
                );
            }
        }
        for (segment_index, segment) in route.segments.iter().enumerate() {
            let segment_number = segment_index + 1;
            let base = format!("route {route_number} segment {segment_number}");
            let from = dry_run_endpoint(
                conn,
                source_key,
                &manifest_landings,
                &segment.from,
                &format!("{base} from"),
                route_number,
                &mut issues,
            )
            .await?;
            let to = dry_run_endpoint(
                conn,
                source_key,
                &manifest_landings,
                &segment.to,
                &format!("{base} to"),
                route_number,
                &mut issues,
            )
            .await?;
            if let (Some(from), Some(to)) = (from, to)
                && let Err(error) = segment_geometry(segment, &from, &to, &base)
            {
                let message = error.to_string();
                let code = message
                    .split(':')
                    .next()
                    .unwrap_or("invalid_geometry")
                    .trim()
                    .to_string();
                push_dry_issue(&mut issues, route_number, &code, message);
            }
        }
    }
    Ok(issues)
}

async fn dry_run_endpoint(
    conn: &mut PgConnection,
    source_key: &str,
    manifest_landings: &HashMap<&str, &ParsedLandingPoint>,
    reference: &EndpointRef,
    context: &str,
    row: usize,
    issues: &mut Vec<ImportIssue>,
) -> Result<Option<EndpointData>> {
    match reference.kind {
        EndpointKind::City => {
            let Some(endpoint) =
                lookup_city_endpoint(&mut *conn, source_key, &reference.reference).await?
            else {
                push_dry_issue(
                    issues,
                    row,
                    "unknown_city",
                    format!("unknown_city: {context}"),
                );
                return Ok(None);
            };
            Ok(Some(endpoint))
        }
        EndpointKind::Landing => {
            if let Some(landing) = manifest_landings.get(reference.reference.as_str()) {
                return Ok(Some(EndpointData {
                    is_city: false,
                    id: 0,
                    country_code: if landing.scope == "EUROPE" {
                        landing.country_code.clone()
                    } else {
                        None
                    },
                    location: landing.longitude.zip(landing.latitude),
                }));
            }
            let Some(endpoint) =
                lookup_landing_endpoint(&mut *conn, source_key, &reference.reference).await?
            else {
                push_dry_issue(
                    issues,
                    row,
                    "unknown_landing",
                    format!("unknown_landing: {context}"),
                );
                return Ok(None);
            };
            Ok(Some(endpoint))
        }
    }
}

async fn import_manifest_in_tx(
    conn: &mut PgConnection,
    source_key: &str,
    manifest: &RouteImportManifest,
) -> Result<(ImportSummary, Value)> {
    let fetched_at: DateTime<Utc> = sqlx::query_scalar(
        "SELECT GREATEST(
             now(),
             COALESCE((SELECT max(fetched_at) FROM network_landing_points WHERE source_key = $1), now()),
             COALESCE((SELECT max(fetched_at) FROM network_routes WHERE source_key = $1), now()),
             COALESCE((SELECT max(fetched_at) FROM network_route_segments WHERE source_key = $1), now())
         ) + interval '1 microsecond'",
    )
    .bind(source_key)
    .fetch_one(&mut *conn)
    .await?;

    for (index, landing) in manifest.landing_points.iter().enumerate() {
        upsert_landing_point(&mut *conn, source_key, landing, index + 1, fetched_at).await?;
    }

    let mut segments_written = 0usize;
    let mut route_landings_written = 0usize;
    let mut routes_with_capacity = 0usize;

    for (route_index, route) in manifest.routes.iter().enumerate() {
        let route_context = format!("route {}", route_index + 1);
        let owners = normalize_owners(route.owners.clone())
            .map_err(|_| anyhow!("invalid_owners: {route_context}"))?;

        let mut landing_ids: Vec<i64> = Vec::new();
        let mut seen_landings: HashSet<i64> = HashSet::new();
        for landing_ref in &route.landings {
            let landing_id =
                resolve_landing_id(&mut *conn, source_key, landing_ref, &route_context).await?;
            if seen_landings.insert(landing_id) {
                landing_ids.push(landing_id);
            }
        }

        let route_id = upsert_route(&mut *conn, source_key, route, &owners, fetched_at).await?;

        let mut endpoint_landing_ids: Vec<i64> = Vec::new();
        for (segment_index, segment) in route.segments.iter().enumerate() {
            let segment_context = format!("{route_context} segment {}", segment_index + 1);
            let from = resolve_endpoint(
                &mut *conn,
                source_key,
                &segment.from,
                &format!("{segment_context} from"),
            )
            .await?;
            let to = resolve_endpoint(
                &mut *conn,
                source_key,
                &segment.to,
                &format!("{segment_context} to"),
            )
            .await?;
            let (points, geometry_kind, is_approximate) =
                segment_geometry(segment, &from, &to, &segment_context)?;
            let wkt = line_string_wkt(&points);
            let external_id = segment
                .external_id
                .clone()
                .unwrap_or_else(|| format!("{}:{}", route.external_id, segment_index));
            let from_city_id = from.is_city.then_some(from.id);
            let to_city_id = to.is_city.then_some(to.id);
            let from_landing_id = (!from.is_city).then_some(from.id);
            let to_landing_id = (!to.is_city).then_some(to.id);
            upsert_segment(
                &mut *conn,
                SegmentWrite {
                    route_id,
                    source_key,
                    external_id: &external_id,
                    from_city_id,
                    to_city_id,
                    from_landing_id,
                    to_landing_id,
                    from_country_code: from.country_code.as_deref(),
                    to_country_code: to.country_code.as_deref(),
                    geometry_kind: &geometry_kind,
                    is_approximate,
                    wkt: &wkt,
                    confidence: &segment.confidence,
                    fetched_at,
                },
            )
            .await?;
            segments_written += 1;
            if !from.is_city {
                endpoint_landing_ids.push(from.id);
            }
            if !to.is_city {
                endpoint_landing_ids.push(to.id);
            }
        }

        for landing_id in endpoint_landing_ids {
            if seen_landings.insert(landing_id) {
                landing_ids.push(landing_id);
            }
        }

        if route.cross_border.is_none() {
            sqlx::query(
                "UPDATE network_routes
                 SET cross_border = EXISTS (
                         SELECT 1
                         FROM network_route_segments s
                         WHERE s.route_id = $1 AND s.active
                           AND s.from_country_code IS NOT NULL
                           AND s.to_country_code IS NOT NULL
                           AND s.from_country_code <> s.to_country_code
                     ),
                     updated_at = now()
                 WHERE id = $1",
            )
            .bind(route_id)
            .execute(&mut *conn)
            .await?;
        }

        sqlx::query("DELETE FROM network_route_landings WHERE route_id = $1 AND source_key = $2")
            .bind(route_id)
            .bind(source_key)
            .execute(&mut *conn)
            .await?;
        for (sequence, landing_id) in landing_ids.iter().enumerate() {
            let sequence = i16::try_from(sequence)
                .map_err(|_| anyhow!("too_many_route_landings: {route_context}"))?;
            sqlx::query(
                "INSERT INTO network_route_landings
                     (route_id, landing_id, source_key, sequence, active, fetched_at)
                 VALUES ($1, $2, $3, $4, true, $5)",
            )
            .bind(route_id)
            .bind(*landing_id)
            .bind(source_key)
            .bind(sequence)
            .bind(fetched_at)
            .execute(&mut *conn)
            .await?;
            route_landings_written += 1;
        }

        if route.capacity_gbps.is_some() || route.fiber_pairs.is_some() {
            routes_with_capacity += 1;
        }
    }

    let route_deactivated = sqlx::query(
        "UPDATE network_routes
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let segment_deactivated = sqlx::query(
        "UPDATE network_route_segments
         SET active = false, updated_at = now()
         WHERE source_key = $1 AND active AND fetched_at < $2",
    )
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let route_landings_deactivated = sqlx::query(
        "UPDATE network_route_landings rl
         SET active = false
         WHERE rl.source_key = $1 AND rl.active
           AND EXISTS (
               SELECT 1 FROM network_routes r
               WHERE r.id = rl.route_id AND r.source_key = $1 AND NOT r.active
           )",
    )
    .bind(source_key)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let landing_deactivated = sqlx::query(
        "UPDATE network_landing_points lp
         SET active = false, updated_at = now()
         WHERE lp.source_key = $1 AND lp.active AND lp.fetched_at < $2
           AND NOT EXISTS (
               SELECT 1
               FROM network_route_landings rl
               JOIN network_routes r ON r.id = rl.route_id
               WHERE rl.source_key = $1 AND rl.active
                 AND r.active AND r.source_key = $1
                 AND rl.landing_id = lp.id
           )
           AND NOT EXISTS (
               SELECT 1
               FROM network_route_segments s
               JOIN network_routes r ON r.id = s.route_id
               WHERE s.source_key = $1 AND s.active
                 AND r.active AND r.source_key = $1
                 AND (s.from_landing_id = lp.id OR s.to_landing_id = lp.id)
           )",
    )
    .bind(source_key)
    .bind(fetched_at)
    .execute(&mut *conn)
    .await?
    .rows_affected();

    let summary = ImportSummary {
        accepted: manifest.routes.len(),
        deactivated: (landing_deactivated
            + route_deactivated
            + segment_deactivated
            + route_landings_deactivated) as usize,
        ..Default::default()
    };

    let record_counts = json!({
        "landing_points": manifest.landing_points.len(),
        "routes": manifest.routes.len(),
        "segments": segments_written,
        "route_landings": route_landings_written,
        "routes_with_capacity": routes_with_capacity,
    });
    Ok((summary, record_counts))
}

async fn upsert_landing_point(
    conn: &mut PgConnection,
    source_key: &str,
    landing: &ParsedLandingPoint,
    index: usize,
    fetched_at: DateTime<Utc>,
) -> Result<i64> {
    let label = format!("landing point {index}");
    let has_coords = landing.latitude.is_some() && landing.longitude.is_some();
    if has_coords {
        if !matches!(landing.precision.as_str(), "EXACT_PUBLIC" | "APPROXIMATE") {
            bail!("invalid_precision: {label}");
        }
    } else if landing.latitude.is_some() || landing.longitude.is_some() {
        bail!("invalid_coordinates: {label}");
    }

    let (country_code, external_country_code, external_country_name) =
        if landing.scope == "EXTERNAL" {
            if landing.city_ref.is_some() {
                bail!("invalid_scope: {label}");
            }
            (
                None,
                landing.external_country_code.as_deref(),
                landing.external_country_name.as_deref(),
            )
        } else if landing.scope == "EUROPE" {
            let Some(country) = landing.country_code.as_deref() else {
                bail!("invalid_country_code: {label}");
            };
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM geo_countries WHERE code = $1)")
                    .bind(country)
                    .fetch_one(&mut *conn)
                    .await?;
            if !exists {
                bail!("invalid_country_code: {label}");
            }
            (Some(country), None, None)
        } else {
            bail!("invalid_scope: {label}");
        };

    let city_id = if landing.scope == "EXTERNAL" {
        None
    } else {
        resolve_landing_city(&mut *conn, source_key, landing).await?
    };

    let location_precision = if has_coords {
        landing.precision.as_str()
    } else if city_id.is_some() {
        "CITY"
    } else {
        "UNKNOWN"
    };

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO network_landing_points
             (source_key, external_id, name, city_id, country_code, scope,
              external_country_code, external_country_name, location,
              location_precision, status, fetched_at, active)
         VALUES ($1, $2, $3, $4, $5::char(2), $6, $7::char(2), $8,
                 CASE WHEN $9::double precision IS NOT NULL AND $10::double precision IS NOT NULL
                      THEN ST_SetSRID(ST_MakePoint($9, $10), 4326)::geography
                      ELSE NULL END,
                 $11, $12, $13, true)
         ON CONFLICT (source_key, external_id) DO UPDATE SET
             name = EXCLUDED.name,
             city_id = EXCLUDED.city_id,
             country_code = EXCLUDED.country_code,
             scope = EXCLUDED.scope,
             external_country_code = EXCLUDED.external_country_code,
             external_country_name = EXCLUDED.external_country_name,
             location = EXCLUDED.location,
             location_precision = EXCLUDED.location_precision,
             status = EXCLUDED.status,
             fetched_at = EXCLUDED.fetched_at,
             active = true,
             updated_at = now()
         RETURNING id",
    )
    .bind(source_key)
    .bind(&landing.external_id)
    .bind(&landing.name)
    .bind(city_id)
    .bind(country_code)
    .bind(&landing.scope)
    .bind(external_country_code)
    .bind(external_country_name)
    .bind(landing.longitude)
    .bind(landing.latitude)
    .bind(location_precision)
    .bind(&landing.status)
    .bind(fetched_at)
    .fetch_one(&mut *conn)
    .await?;
    Ok(id)
}

async fn resolve_landing_city(
    conn: &mut PgConnection,
    source_key: &str,
    landing: &ParsedLandingPoint,
) -> Result<Option<i64>> {
    if let Some(city_ref) = landing.city_ref.as_deref()
        && let Some(city_id) = find_city_by_ref(&mut *conn, source_key, city_ref).await?
    {
        return Ok(Some(city_id));
    }
    if let (Some(longitude), Some(latitude)) = (landing.longitude, landing.latitude)
        && let Some(country_code) = landing.country_code.as_deref()
    {
        return nearest_city_within(&mut *conn, longitude, latitude, country_code, 25_000.0).await;
    }
    Ok(None)
}

async fn find_city_by_ref(
    conn: &mut PgConnection,
    source_key: &str,
    reference: &str,
) -> Result<Option<i64>> {
    let by_key: Option<i64> =
        sqlx::query_scalar("SELECT id FROM network_cities WHERE active AND city_key = $1 LIMIT 1")
            .bind(reference)
            .fetch_optional(&mut *conn)
            .await?;
    if by_key.is_some() {
        return Ok(by_key);
    }
    let by_ref: Option<i64> = sqlx::query_scalar(
        "SELECT r.city_id
         FROM network_city_external_refs r
         JOIN network_cities c ON c.id = r.city_id AND c.active
         WHERE r.active AND r.ref_type = 'CITY' AND r.external_id = $1
         ORDER BY (r.source_key = $2) DESC, r.source_key, r.city_id
         LIMIT 1",
    )
    .bind(reference)
    .bind(source_key)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(by_ref)
}

async fn nearest_city_within(
    conn: &mut PgConnection,
    longitude: f64,
    latitude: f64,
    country_code: &str,
    radius_meters: f64,
) -> Result<Option<i64>> {
    let id: Option<i64> = sqlx::query_scalar(
        "SELECT id
         FROM network_cities
         WHERE active AND country_code = $3::char(2)
           AND ST_DWithin(
                   location,
                   ST_SetSRID(ST_MakePoint($1::double precision, $2::double precision), 4326)::geography,
                   $4::double precision
               )
         ORDER BY ST_Distance(
                      location,
                      ST_SetSRID(ST_MakePoint($1::double precision, $2::double precision), 4326)::geography
                  ),
                  id
         LIMIT 1",
    )
    .bind(longitude)
    .bind(latitude)
    .bind(country_code)
    .bind(radius_meters)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(id)
}

async fn resolve_landing_id(
    conn: &mut PgConnection,
    source_key: &str,
    reference: &str,
    context: &str,
) -> Result<i64> {
    let id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM network_landing_points
         WHERE source_key = $1 AND external_id = $2 AND active
         LIMIT 1",
    )
    .bind(source_key)
    .bind(reference)
    .fetch_optional(&mut *conn)
    .await?;
    id.ok_or_else(|| anyhow!("unknown_landing: {context}"))
}

async fn upsert_route(
    conn: &mut PgConnection,
    source_key: &str,
    route: &ParsedRoute,
    owners: &[String],
    fetched_at: DateTime<Utc>,
) -> Result<i64> {
    let cross_border = route.cross_border.unwrap_or(false);
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO network_routes
             (source_key, external_id, name, normalized_name, route_type, status,
              cross_border, owners, length_km, capacity_gbps, fiber_pairs, rfs_year,
              confidence, fetched_at, active)
         VALUES ($1, $2, $3, rf_unaccent(lower($3)), $4, $5, $6, $7::text[],
                 $8, $9, $10, $11, $12, $13, true)
         ON CONFLICT (source_key, external_id) DO UPDATE SET
             name = EXCLUDED.name,
             normalized_name = EXCLUDED.normalized_name,
             route_type = EXCLUDED.route_type,
             status = EXCLUDED.status,
             cross_border = EXCLUDED.cross_border,
             owners = EXCLUDED.owners,
             length_km = EXCLUDED.length_km,
             capacity_gbps = EXCLUDED.capacity_gbps,
             fiber_pairs = EXCLUDED.fiber_pairs,
             rfs_year = EXCLUDED.rfs_year,
             confidence = EXCLUDED.confidence,
             fetched_at = EXCLUDED.fetched_at,
             active = true,
             updated_at = now()
         RETURNING id",
    )
    .bind(source_key)
    .bind(&route.external_id)
    .bind(&route.name)
    .bind(&route.route_type)
    .bind(&route.status)
    .bind(cross_border)
    .bind(owners)
    .bind(route.length_km)
    .bind(route.capacity_gbps)
    .bind(route.fiber_pairs)
    .bind(route.rfs_year)
    .bind(&route.confidence)
    .bind(fetched_at)
    .fetch_one(&mut *conn)
    .await?;
    Ok(id)
}

struct EndpointData {
    is_city: bool,
    id: i64,
    country_code: Option<String>,
    location: Option<(f64, f64)>,
}

async fn lookup_city_endpoint(
    conn: &mut PgConnection,
    source_key: &str,
    reference: &str,
) -> Result<Option<EndpointData>> {
    let Some(city_id) = find_city_by_ref(&mut *conn, source_key, reference).await? else {
        return Ok(None);
    };
    let row: (String, f64, f64) = sqlx::query_as(
        "SELECT country_code::text, ST_X(location::geometry), ST_Y(location::geometry)
         FROM network_cities
         WHERE id = $1",
    )
    .bind(city_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(Some(EndpointData {
        is_city: true,
        id: city_id,
        country_code: Some(row.0),
        location: Some((row.1, row.2)),
    }))
}

async fn lookup_landing_endpoint(
    conn: &mut PgConnection,
    source_key: &str,
    reference: &str,
) -> Result<Option<EndpointData>> {
    let row: Option<LandingEndpointRow> = sqlx::query_as(
        "SELECT id, country_code::text,
                ST_X(location::geometry), ST_Y(location::geometry)
         FROM network_landing_points
         WHERE source_key = $1 AND external_id = $2 AND active
         LIMIT 1",
    )
    .bind(source_key)
    .bind(reference)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((id, country_code, longitude, latitude)) = row else {
        return Ok(None);
    };
    Ok(Some(EndpointData {
        is_city: false,
        id,
        country_code,
        location: longitude.zip(latitude),
    }))
}

async fn resolve_endpoint(
    conn: &mut PgConnection,
    source_key: &str,
    reference: &EndpointRef,
    context: &str,
) -> Result<EndpointData> {
    match reference.kind {
        EndpointKind::City => lookup_city_endpoint(&mut *conn, source_key, &reference.reference)
            .await?
            .ok_or_else(|| anyhow!("unknown_city: {context}")),
        EndpointKind::Landing => {
            lookup_landing_endpoint(&mut *conn, source_key, &reference.reference)
                .await?
                .ok_or_else(|| anyhow!("unknown_landing: {context}"))
        }
    }
}

fn segment_geometry(
    segment: &ParsedSegment,
    from: &EndpointData,
    to: &EndpointData,
    context: &str,
) -> Result<SegmentGeometry> {
    if let Some(points) = segment.geometry.as_deref() {
        validate_coordinates(points)
            .map_err(|message| anyhow!("invalid_geometry: {context}: {message}"))?;
        let (simplified, geometry_kind) = simplify_for_import(points);
        if validate_coordinates(&simplified).is_err() {
            bail!("invalid_geometry: {context}");
        }
        if simplified.len() > 5000 {
            bail!("geometry_too_large: {context}");
        }
        Ok((simplified, geometry_kind, false))
    } else {
        let geometry_kind = segment
            .geometry_kind
            .as_deref()
            .ok_or_else(|| anyhow!("invalid_geometry_kind: {context}"))?;
        if !matches!(geometry_kind, "STRAIGHT_APPROX" | "CURVED_APPROX") {
            bail!("invalid_geometry_kind: {context}");
        }
        if segment.is_approximate != Some(true) {
            bail!("invalid_approximate_flag: {context}");
        }
        let from_point = from
            .location
            .ok_or_else(|| anyhow!("missing_endpoint_geometry: {context} from"))?;
        let to_point = to
            .location
            .ok_or_else(|| anyhow!("missing_endpoint_geometry: {context} to"))?;
        let points = if geometry_kind == "STRAIGHT_APPROX" {
            straight_approximation(from_point, to_point)
        } else {
            curved_approximation(from_point, to_point)
        };
        Ok((points, geometry_kind.to_string(), true))
    }
}

fn line_string_wkt(points: &[(f64, f64)]) -> String {
    use std::fmt::Write as _;

    let mut wkt = String::from("LINESTRING(");
    for (index, (longitude, latitude)) in points.iter().enumerate() {
        if index > 0 {
            wkt.push(',');
        }
        let _ = write!(wkt, "{longitude} {latitude}");
    }
    wkt.push(')');
    wkt
}

struct SegmentWrite<'a> {
    route_id: i64,
    source_key: &'a str,
    external_id: &'a str,
    from_city_id: Option<i64>,
    to_city_id: Option<i64>,
    from_landing_id: Option<i64>,
    to_landing_id: Option<i64>,
    from_country_code: Option<&'a str>,
    to_country_code: Option<&'a str>,
    geometry_kind: &'a str,
    is_approximate: bool,
    wkt: &'a str,
    confidence: &'a str,
    fetched_at: DateTime<Utc>,
}

async fn upsert_segment(conn: &mut PgConnection, segment: SegmentWrite<'_>) -> Result<()> {
    sqlx::query(
        "INSERT INTO network_route_segments
             (route_id, source_key, external_id, from_city_id, to_city_id,
              from_landing_id, to_landing_id, from_country_code, to_country_code,
              geometry_kind, is_approximate, geom, confidence, fetched_at, active)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::char(2), $9::char(2),
                 $10, $11, ST_GeomFromText($12, 4326), $13, $14, true)
         ON CONFLICT (route_id, source_key, external_id) DO UPDATE SET
             from_city_id = EXCLUDED.from_city_id,
             to_city_id = EXCLUDED.to_city_id,
             from_landing_id = EXCLUDED.from_landing_id,
             to_landing_id = EXCLUDED.to_landing_id,
             from_country_code = EXCLUDED.from_country_code,
             to_country_code = EXCLUDED.to_country_code,
             geometry_kind = EXCLUDED.geometry_kind,
             is_approximate = EXCLUDED.is_approximate,
             geom = EXCLUDED.geom,
             confidence = EXCLUDED.confidence,
             fetched_at = EXCLUDED.fetched_at,
             active = true,
             updated_at = now()",
    )
    .bind(segment.route_id)
    .bind(segment.source_key)
    .bind(segment.external_id)
    .bind(segment.from_city_id)
    .bind(segment.to_city_id)
    .bind(segment.from_landing_id)
    .bind(segment.to_landing_id)
    .bind(segment.from_country_code)
    .bind(segment.to_country_code)
    .bind(segment.geometry_kind)
    .bind(segment.is_approximate)
    .bind(segment.wkt)
    .bind(segment.confidence)
    .bind(segment.fetched_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
