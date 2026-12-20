//! Wave 7 source-gated multi-hop network path search and logical resilience
//! simulation over the network routes/segments/landings/cities tables.
//!
//! Every city, landing point, route, segment and route-landing relation joins
//! `source_catalog` with `enabled AND license_status = 'approved'` plus the
//! written-consent clause when `consent_required` is true, and every row must be
//! active. Disabled, pending or rejected sources therefore contribute no
//! nodes, no edges and no graph counts.
//!
//! Only allowlisted public fields are selected: no raw payloads, contacts,
//! e-mail addresses, phone numbers, notes, addresses, IP addresses or consent
//! references. Path metrics are never partially fabricated: total length is
//! returned only when every segment has known route length, and bottleneck
//! capacity only when every segment has known route capacity. The exploration
//! is bounded by a deterministic state cap and no new dependency is used.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use chrono::Utc;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgPool};

use super::network_curation::{approximate_clause, resolve_public_id, visible_clause};
use super::query_error;
use crate::error::ApiError;
use crate::models::{
    NetworkIsolatedCity, NetworkPath, NetworkPathSearchResponse, NetworkPathSegment,
    NetworkResilienceAfter, NetworkResilienceBefore, NetworkResilienceRemoved,
    NetworkResilienceResponse, NetworkResilienceRoute,
};

/// Mandatory logical-path notice returned by the path search endpoint.
pub const PATH_LOGICAL_NOTICE: &str = "Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.";
/// Mandatory logical-simulation notice returned by the resilience endpoint.
pub const RESILIENCE_LOGICAL_NOTICE: &str =
    "To symulacja logiczna, nie przewidywanie rzeczywistej awarii.";

/// Maximum exploration states visited by the bounded simple-path search.
pub const MAX_EXPLORATION_STATES: usize = 50_000;
/// Maximum paths returned in one path-search response.
pub const MAX_PATHS_RESPONSE: usize = 10;
/// Maximum affected route details returned by resilience simulation.
pub const MAX_AFFECTED_ROUTES: usize = 200;
/// Maximum isolated cities returned by resilience simulation.
pub const MAX_ISOLATED_CITIES: usize = 50;

const MAX_GRAPH_ROWS: i64 = 50_000;

/// Shared source-catalog gate clause for an aliased catalog row.
fn source_gate(alias: &str) -> String {
    format!(
        "{alias}.enabled AND {alias}.license_status = 'approved' AND (NOT {alias}.consent_required OR ({alias}.consent_reference IS NOT NULL AND btrim({alias}.consent_reference) <> '' AND {alias}.consent_date IS NOT NULL))"
    )
}

fn cities_sql() -> String {
    format!(
        r#"
    SELECT c.id, c.name, c.country_code::text AS country_code, c.source_key
    FROM network_cities c
    JOIN source_catalog sc ON sc.key = c.source_key AND {gate}
    WHERE c.active
      AND {visible}
    ORDER BY c.id ASC
    LIMIT $1
"#,
        gate = source_gate("sc"),
        visible = visible_clause("CITY", "c.id"),
    )
}

fn landings_sql() -> String {
    format!(
        r#"
    SELECT lp.id, lp.name,
           lp.country_code::text AS country_code,
           lp.external_country_code::text AS external_country_code,
           lp.source_key
    FROM network_landing_points lp
    JOIN source_catalog sc ON sc.key = lp.source_key AND {gate}
    WHERE lp.active
      AND {visible}
    ORDER BY lp.id ASC
    LIMIT $1
"#,
        gate = source_gate("sc"),
        visible = visible_clause("LANDING", "lp.id"),
    )
}

fn routes_sql() -> String {
    format!(
        r#"
    SELECT r.id, r.name
    FROM network_routes r
    JOIN source_catalog sc ON sc.key = r.source_key AND {gate}
    WHERE r.active
      AND {visible}
    ORDER BY r.id ASC
    LIMIT $1
"#,
        gate = source_gate("sc"),
        visible = visible_clause("ROUTE", "r.id"),
    )
}

fn route_landings_sql() -> String {
    format!(
        r#"
    SELECT rl.route_id, rl.landing_id
    FROM network_route_landings rl
    JOIN network_routes r ON r.id = rl.route_id AND r.active
    JOIN source_catalog rsc ON rsc.key = r.source_key AND {route_gate}
    JOIN source_catalog rlsc ON rlsc.key = rl.source_key AND {route_landing_gate}
    JOIN network_landing_points lp ON lp.id = rl.landing_id AND lp.active
    JOIN source_catalog lsc ON lsc.key = lp.source_key AND {landing_gate}
    WHERE rl.active
      AND {route_visible}
      AND {landing_visible}
    ORDER BY rl.route_id ASC, rl.landing_id ASC
    LIMIT $1
"#,
        route_gate = source_gate("rsc"),
        route_landing_gate = source_gate("rlsc"),
        landing_gate = source_gate("lsc"),
        route_visible = visible_clause("ROUTE", "r.id"),
        landing_visible = visible_clause("LANDING", "lp.id"),
    )
}

fn edges_sql() -> String {
    format!(
        r#"
    SELECT s.id AS segment_id, s.route_id,
           r.name AS route_name, r.route_type,
           s.source_key AS segment_source_key,
           r.source_key AS route_source_key,
           r.length_km::float8 AS length_km,
           r.capacity_gbps::float8 AS capacity_gbps,
           r.fiber_pairs,
           s.from_city_id, s.to_city_id,
           s.from_landing_id, s.to_landing_id,
           s.from_country_code::text AS from_country_code,
           s.to_country_code::text AS to_country_code,
           s.geometry_kind, s.is_approximate,
           CASE WHEN {approximate} THEN 'null'::json
                ELSE ST_AsGeoJSON(ST_SimplifyPreserveTopology(s.geom, 0.005::float8))::json
           END AS geometry
    FROM network_route_segments s
    JOIN network_routes r ON r.id = s.route_id AND r.active
    JOIN source_catalog rsc ON rsc.key = r.source_key AND {route_gate}
    JOIN source_catalog ssc ON ssc.key = s.source_key AND {segment_gate}
    WHERE s.active
      AND {visible}
    ORDER BY s.id ASC
    LIMIT $1
"#,
        approximate = approximate_clause("ROUTE", "r.id"),
        route_gate = source_gate("rsc"),
        segment_gate = source_gate("ssc"),
        visible = visible_clause("ROUTE", "r.id"),
    )
}

/// Validated path-search request parameters from the route layer.
#[derive(Debug, Clone)]
pub struct PathSearchRequest {
    pub from_city_id: i64,
    pub to_city_id: i64,
    pub max_hops: i64,
    pub avoid_countries: BTreeSet<String>,
    pub avoid_route_ids: BTreeSet<i64>,
    pub avoid_landing_ids: BTreeSet<i64>,
    pub limit: usize,
    pub offset: usize,
}

/// Validated resilience simulation target from the route layer.
#[derive(Debug, Clone)]
pub enum ResilienceFailure {
    City(i64),
    Landing(i64),
    Route(i64),
    Country(String),
}

impl ResilienceFailure {
    const fn reason(&self) -> &'static str {
        match self {
            Self::City(_) => "CITY_REMOVED",
            Self::Landing(_) => "LANDING_REMOVED",
            Self::Route(_) => "ROUTE_REMOVED",
            Self::Country(_) => "COUNTRY_REMOVED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum NodeKey {
    City(i64),
    Landing(i64),
}

#[derive(Debug, Clone)]
struct CityNode {
    name: String,
    country_code: String,
    source_key: String,
}

#[derive(Debug, Clone)]
struct LandingNode {
    name: String,
    country_code: Option<String>,
    external_country_code: Option<String>,
    source_key: String,
}

impl LandingNode {
    fn country(&self) -> Option<&str> {
        self.country_code
            .as_deref()
            .or(self.external_country_code.as_deref())
    }
}

#[derive(Debug, Clone)]
struct RouteNode {
    name: String,
}

#[derive(Debug, Clone)]
struct EdgeNode {
    key: NodeKey,
    name: String,
    country_code: Option<String>,
    source_key: String,
}

#[derive(Debug, Clone)]
struct GraphEdge {
    segment_id: i64,
    route_id: i64,
    route_name: String,
    route_type: String,
    segment_source_key: String,
    route_source_key: String,
    from: EdgeNode,
    to: EdgeNode,
    from_country_code: Option<String>,
    to_country_code: Option<String>,
    length_km: Option<f64>,
    capacity_gbps: Option<f64>,
    fiber_pairs: Option<i16>,
    is_approximate: bool,
    geometry_kind: String,
    geometry: Value,
}

struct Graph {
    cities: BTreeMap<i64, CityNode>,
    landings: BTreeMap<i64, LandingNode>,
    routes: BTreeMap<i64, RouteNode>,
    edges: Vec<GraphEdge>,
    route_landings: BTreeMap<i64, BTreeSet<i64>>,
}

impl Graph {
    fn gated(&self) -> bool {
        self.routes.is_empty() && self.landings.is_empty() && self.edges.is_empty()
    }
}

#[derive(Debug, sqlx::FromRow)]
struct CityRow {
    id: i64,
    name: String,
    country_code: String,
    source_key: String,
}

#[derive(Debug, sqlx::FromRow)]
struct LandingRow {
    id: i64,
    name: String,
    country_code: Option<String>,
    external_country_code: Option<String>,
    source_key: String,
}

#[derive(Debug, sqlx::FromRow)]
struct RouteRow {
    id: i64,
    name: String,
}

#[derive(Debug, sqlx::FromRow)]
struct RouteLandingRow {
    route_id: i64,
    landing_id: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct EdgeRow {
    segment_id: i64,
    route_id: i64,
    route_name: String,
    route_type: String,
    segment_source_key: String,
    route_source_key: String,
    from_city_id: Option<i64>,
    to_city_id: Option<i64>,
    from_landing_id: Option<i64>,
    to_landing_id: Option<i64>,
    from_country_code: Option<String>,
    to_country_code: Option<String>,
    length_km: Option<f64>,
    capacity_gbps: Option<f64>,
    fiber_pairs: Option<i16>,
    geometry_kind: String,
    is_approximate: bool,
    geometry: Value,
}

fn graph_error(context: &'static str, error: sqlx::Error) -> ApiError {
    query_error(
        context,
        "network graph query failed",
        "network graph data unavailable",
        error,
    )
}

/// Resolves a segment endpoint preferring a gated active city when `city_id`
/// is present. If the city row is missing or gated, it falls back to the gated
/// active landing when one is referenced; an endpoint with neither resolvable
/// reference returns `None` so the segment is omitted.
fn resolve_endpoint(
    city_id: Option<i64>,
    landing_id: Option<i64>,
    cities: &BTreeMap<i64, CityNode>,
    landings: &BTreeMap<i64, LandingNode>,
) -> Option<EdgeNode> {
    if let Some(id) = city_id
        && let Some(city) = cities.get(&id)
    {
        return Some(EdgeNode {
            key: NodeKey::City(id),
            name: city.name.clone(),
            country_code: Some(city.country_code.clone()),
            source_key: city.source_key.clone(),
        });
    }
    if let Some(id) = landing_id
        && let Some(landing) = landings.get(&id)
    {
        return Some(EdgeNode {
            key: NodeKey::Landing(id),
            name: landing.name.clone(),
            country_code: landing.country().map(str::to_string),
            source_key: landing.source_key.clone(),
        });
    }
    None
}

async fn load_graph(pool: &PgPool) -> Result<Graph, ApiError> {
    // Read the whole graph from one REPEATABLE READ snapshot so cities,
    // landings, routes, relations and segments cannot observe half-applied
    // concurrent writes between the five queries.
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| graph_error("network graph transaction", error))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await
        .map_err(|error| graph_error("network graph snapshot", error))?;

    let city_rows = sqlx::query_as::<_, CityRow>(AssertSqlSafe(cities_sql()))
        .bind(MAX_GRAPH_ROWS)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| graph_error("network graph cities", error))?;
    let landing_rows = sqlx::query_as::<_, LandingRow>(AssertSqlSafe(landings_sql()))
        .bind(MAX_GRAPH_ROWS)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| graph_error("network graph landings", error))?;
    let route_rows = sqlx::query_as::<_, RouteRow>(AssertSqlSafe(routes_sql()))
        .bind(MAX_GRAPH_ROWS)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| graph_error("network graph routes", error))?;
    let route_landing_rows =
        sqlx::query_as::<_, RouteLandingRow>(AssertSqlSafe(route_landings_sql()))
            .bind(MAX_GRAPH_ROWS)
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| graph_error("network graph route landings", error))?;
    let edge_rows = sqlx::query_as::<_, EdgeRow>(AssertSqlSafe(edges_sql()))
        .bind(MAX_GRAPH_ROWS)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| graph_error("network graph edges", error))?;
    tx.commit()
        .await
        .map_err(|error| graph_error("network graph commit", error))?;

    let cities: BTreeMap<i64, CityNode> = city_rows
        .into_iter()
        .map(|row| {
            (
                row.id,
                CityNode {
                    name: row.name,
                    country_code: row.country_code,
                    source_key: row.source_key,
                },
            )
        })
        .collect();
    let landings: BTreeMap<i64, LandingNode> = landing_rows
        .into_iter()
        .map(|row| {
            (
                row.id,
                LandingNode {
                    name: row.name,
                    country_code: row.country_code,
                    external_country_code: row.external_country_code,
                    source_key: row.source_key,
                },
            )
        })
        .collect();
    let routes: BTreeMap<i64, RouteNode> = route_rows
        .into_iter()
        .map(|row| (row.id, RouteNode { name: row.name }))
        .collect();

    let mut route_landings: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    for row in route_landing_rows {
        if landings.contains_key(&row.landing_id) && routes.contains_key(&row.route_id) {
            route_landings
                .entry(row.route_id)
                .or_default()
                .insert(row.landing_id);
        }
    }

    let mut edges = Vec::new();
    for row in edge_rows {
        let Some(from) =
            resolve_endpoint(row.from_city_id, row.from_landing_id, &cities, &landings)
        else {
            continue;
        };
        let Some(to) = resolve_endpoint(row.to_city_id, row.to_landing_id, &cities, &landings)
        else {
            continue;
        };
        if from.key == to.key {
            continue;
        }
        edges.push(GraphEdge {
            segment_id: row.segment_id,
            route_id: row.route_id,
            route_name: row.route_name,
            route_type: row.route_type,
            segment_source_key: row.segment_source_key,
            route_source_key: row.route_source_key,
            from,
            to,
            from_country_code: row.from_country_code,
            to_country_code: row.to_country_code,
            length_km: row.length_km,
            capacity_gbps: row.capacity_gbps,
            fiber_pairs: row.fiber_pairs,
            is_approximate: row.is_approximate,
            geometry_kind: row.geometry_kind,
            geometry: row.geometry,
        });
    }

    Ok(Graph {
        cities,
        landings,
        routes,
        edges,
        route_landings,
    })
}

fn edge_is_avoided(edge: &GraphEdge, request: &PathSearchRequest, graph: &Graph) -> bool {
    if request.avoid_route_ids.contains(&edge.route_id) {
        return true;
    }
    for endpoint in [&edge.from, &edge.to] {
        if let NodeKey::Landing(id) = endpoint.key
            && request.avoid_landing_ids.contains(&id)
        {
            return true;
        }
        if endpoint
            .country_code
            .as_deref()
            .is_some_and(|country| request.avoid_countries.contains(country))
        {
            return true;
        }
    }
    if edge
        .from_country_code
        .as_deref()
        .is_some_and(|country| request.avoid_countries.contains(country))
        || edge
            .to_country_code
            .as_deref()
            .is_some_and(|country| request.avoid_countries.contains(country))
    {
        return true;
    }
    if let Some(landing_ids) = graph.route_landings.get(&edge.route_id) {
        if landing_ids
            .iter()
            .any(|id| request.avoid_landing_ids.contains(id))
        {
            return true;
        }
        if landing_ids.iter().any(|id| {
            graph
                .landings
                .get(id)
                .and_then(LandingNode::country)
                .is_some_and(|country| request.avoid_countries.contains(country))
        }) {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Copy)]
struct AdjEntry {
    edge_index: usize,
    neighbor: NodeKey,
}

fn build_adjacency(graph: &Graph, request: &PathSearchRequest) -> BTreeMap<NodeKey, Vec<AdjEntry>> {
    let mut adjacency: BTreeMap<NodeKey, Vec<AdjEntry>> = BTreeMap::new();
    for (edge_index, edge) in graph.edges.iter().enumerate() {
        if edge_is_avoided(edge, request, graph) {
            continue;
        }
        adjacency.entry(edge.from.key).or_default().push(AdjEntry {
            edge_index,
            neighbor: edge.to.key,
        });
        adjacency.entry(edge.to.key).or_default().push(AdjEntry {
            edge_index,
            neighbor: edge.from.key,
        });
    }
    for entries in adjacency.values_mut() {
        entries.sort_by(|left, right| {
            left.neighbor.cmp(&right.neighbor).then_with(|| {
                let left_edge = &graph.edges[left.edge_index];
                let right_edge = &graph.edges[right.edge_index];
                left_edge
                    .segment_id
                    .cmp(&right_edge.segment_id)
                    .then_with(|| left_edge.route_id.cmp(&right_edge.route_id))
            })
        });
    }
    adjacency
}

struct SearchState {
    visited: HashSet<NodeKey>,
    stack: Vec<usize>,
    results: Vec<Vec<usize>>,
    explored: usize,
    max_depth: usize,
    cap: usize,
}

fn dfs_search(
    current: NodeKey,
    target: NodeKey,
    adjacency: &BTreeMap<NodeKey, Vec<AdjEntry>>,
    state: &mut SearchState,
) {
    if current == target {
        state.results.push(state.stack.clone());
        return;
    }
    if state.stack.len() >= state.max_depth || state.explored >= state.cap {
        return;
    }
    let Some(entries) = adjacency.get(&current) else {
        return;
    };
    for entry in entries {
        if state.explored >= state.cap {
            return;
        }
        if state.visited.contains(&entry.neighbor) {
            continue;
        }
        state.explored += 1;
        state.visited.insert(entry.neighbor);
        state.stack.push(entry.edge_index);
        dfs_search(entry.neighbor, target, adjacency, state);
        state.stack.pop();
        state.visited.remove(&entry.neighbor);
    }
}

struct PathCandidate {
    edge_indices: Vec<usize>,
    hops: i64,
    total_length_km: Option<f64>,
    bottleneck_capacity_gbps: Option<f64>,
    has_approximate_segment: bool,
    complete_capacity: bool,
    source_keys: Vec<String>,
}

fn edge_is_approximate(edge: &GraphEdge) -> bool {
    edge.is_approximate
        || matches!(
            edge.geometry_kind.as_str(),
            "STRAIGHT_APPROX" | "CURVED_APPROX"
        )
}

fn candidate_from_indices(graph: &Graph, edge_indices: &[usize]) -> PathCandidate {
    let mut total_length_km = Some(0.0_f64);
    let mut bottleneck_capacity_gbps: Option<f64> = None;
    let mut complete_capacity = !edge_indices.is_empty();
    let mut has_approximate_segment = false;
    let mut source_keys = BTreeSet::new();
    for &edge_index in edge_indices {
        let edge = &graph.edges[edge_index];
        match edge.length_km {
            Some(length) => {
                if let Some(total) = total_length_km {
                    total_length_km = Some(total + length);
                }
            }
            None => total_length_km = None,
        }
        match edge.capacity_gbps {
            Some(capacity) => {
                bottleneck_capacity_gbps = Some(
                    bottleneck_capacity_gbps.map_or(capacity, |current| current.min(capacity)),
                );
            }
            None => complete_capacity = false,
        }
        if edge_is_approximate(edge) {
            has_approximate_segment = true;
        }
        source_keys.insert(edge.route_source_key.clone());
        source_keys.insert(edge.segment_source_key.clone());
        source_keys.insert(edge.from.source_key.clone());
        source_keys.insert(edge.to.source_key.clone());
    }
    if !complete_capacity {
        bottleneck_capacity_gbps = None;
    }
    PathCandidate {
        edge_indices: edge_indices.to_vec(),
        hops: edge_indices.len() as i64,
        total_length_km,
        bottleneck_capacity_gbps,
        has_approximate_segment,
        complete_capacity,
        source_keys: source_keys.into_iter().collect(),
    }
}

fn compare_option_f64_asc(left: Option<f64>, right: Option<f64>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.total_cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_option_f64_desc(left: Option<f64>, right: Option<f64>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => right.total_cmp(&left),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_candidates(left: &PathCandidate, right: &PathCandidate, graph: &Graph) -> Ordering {
    left.hops
        .cmp(&right.hops)
        .then_with(|| compare_option_f64_asc(left.total_length_km, right.total_length_km))
        .then_with(|| {
            compare_option_f64_desc(
                left.bottleneck_capacity_gbps,
                right.bottleneck_capacity_gbps,
            )
        })
        .then_with(|| {
            left.edge_indices
                .iter()
                .map(|&index| graph.edges[index].segment_id)
                .cmp(
                    right
                        .edge_indices
                        .iter()
                        .map(|&index| graph.edges[index].segment_id),
                )
                .then_with(|| {
                    left.edge_indices
                        .iter()
                        .map(|&index| graph.edges[index].route_id)
                        .cmp(
                            right
                                .edge_indices
                                .iter()
                                .map(|&index| graph.edges[index].route_id),
                        )
                })
        })
}

fn segment_from_edge(edge: &GraphEdge) -> NetworkPathSegment {
    let (from_city_id, from_landing_id) = match edge.from.key {
        NodeKey::City(id) => (Some(id), None),
        NodeKey::Landing(id) => (None, Some(id)),
    };
    let (to_city_id, to_landing_id) = match edge.to.key {
        NodeKey::City(id) => (Some(id), None),
        NodeKey::Landing(id) => (None, Some(id)),
    };
    NetworkPathSegment {
        segment_id: edge.segment_id,
        route_id: edge.route_id,
        route_name: edge.route_name.clone(),
        route_type: edge.route_type.clone(),
        from_city_id,
        from_landing_id,
        from_name: edge.from.name.clone(),
        to_city_id,
        to_landing_id,
        to_name: edge.to.name.clone(),
        from_country_code: edge.from_country_code.clone(),
        to_country_code: edge.to_country_code.clone(),
        length_km: edge.length_km,
        capacity_gbps: edge.capacity_gbps,
        fiber_pairs: edge.fiber_pairs,
        is_approximate: edge.is_approximate,
        geometry_kind: edge.geometry_kind.clone(),
        geometry: edge.geometry.clone(),
    }
}

fn materialize_path(graph: &Graph, candidate: PathCandidate) -> NetworkPath {
    let segments = candidate
        .edge_indices
        .iter()
        .map(|&index| segment_from_edge(&graph.edges[index]))
        .collect();
    NetworkPath {
        hops: candidate.hops,
        segments,
        total_length_km: candidate.total_length_km,
        bottleneck_capacity_gbps: candidate.bottleneck_capacity_gbps,
        has_approximate_segment: candidate.has_approximate_segment,
        complete_capacity: candidate.complete_capacity,
        source_keys: candidate.source_keys,
    }
}

/// Searches source-gated, active, simple paths between two gated active cities
/// (max 6 hops, bounded exploration, deterministic sorting/pagination).
pub async fn search_paths(
    pool: &PgPool,
    request: &PathSearchRequest,
) -> Result<NetworkPathSearchResponse, ApiError> {
    let generated_at = Utc::now();
    let from_city_id = resolve_public_id(pool, "CITY", request.from_city_id)
        .await?
        .unwrap_or(request.from_city_id);
    let to_city_id = resolve_public_id(pool, "CITY", request.to_city_id)
        .await?
        .unwrap_or(request.to_city_id);
    if from_city_id == to_city_id {
        return Err(ApiError::bad_request(
            "from_city_id and to_city_id must be different",
        ));
    }
    let graph = load_graph(pool).await?;
    if graph.gated() {
        return Ok(NetworkPathSearchResponse {
            generated_at,
            gated: true,
            from_city_id,
            to_city_id,
            max_hops: request.max_hops,
            logical_notice: PATH_LOGICAL_NOTICE.to_string(),
            paths: Vec::new(),
        });
    }
    if !graph.cities.contains_key(&from_city_id) {
        return Err(ApiError::bad_request(
            "from_city_id must reference an active gated city",
        ));
    }
    if !graph.cities.contains_key(&to_city_id) {
        return Err(ApiError::bad_request(
            "to_city_id must reference an active gated city",
        ));
    }

    let adjacency = build_adjacency(&graph, request);
    let from = NodeKey::City(from_city_id);
    let target = NodeKey::City(to_city_id);
    let mut state = SearchState {
        visited: HashSet::new(),
        stack: Vec::new(),
        results: Vec::new(),
        explored: 0,
        max_depth: request.max_hops.max(0) as usize,
        cap: MAX_EXPLORATION_STATES,
    };
    state.visited.insert(from);
    dfs_search(from, target, &adjacency, &mut state);

    let mut candidates: Vec<PathCandidate> = state
        .results
        .iter()
        .map(|edge_indices| candidate_from_indices(&graph, edge_indices))
        .collect();
    candidates.sort_by(|left, right| compare_candidates(left, right, &graph));

    let offset = request.offset.min(candidates.len());
    let limit = request.limit.min(MAX_PATHS_RESPONSE);
    let paths = candidates
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|candidate| materialize_path(&graph, candidate))
        .collect();

    Ok(NetworkPathSearchResponse {
        generated_at,
        gated: false,
        from_city_id,
        to_city_id,
        max_hops: request.max_hops,
        logical_notice: PATH_LOGICAL_NOTICE.to_string(),
        paths,
    })
}

async fn resolve_removed(
    pool: &PgPool,
    graph: &Graph,
    failure: &ResilienceFailure,
) -> Result<NetworkResilienceRemoved, ApiError> {
    match failure {
        ResilienceFailure::City(id) => {
            let city = graph
                .cities
                .get(id)
                .ok_or_else(|| ApiError::not_found("city not found"))?;
            Ok(NetworkResilienceRemoved {
                kind: "CITY".to_string(),
                id_code: id.to_string(),
                name: city.name.clone(),
            })
        }
        ResilienceFailure::Landing(id) => {
            let landing = graph
                .landings
                .get(id)
                .ok_or_else(|| ApiError::not_found("landing not found"))?;
            Ok(NetworkResilienceRemoved {
                kind: "LANDING".to_string(),
                id_code: id.to_string(),
                name: landing.name.clone(),
            })
        }
        ResilienceFailure::Route(id) => {
            let route = graph
                .routes
                .get(id)
                .ok_or_else(|| ApiError::not_found("route not found"))?;
            Ok(NetworkResilienceRemoved {
                kind: "ROUTE".to_string(),
                id_code: id.to_string(),
                name: route.name.clone(),
            })
        }
        ResilienceFailure::Country(code) => {
            let name: Option<String> = sqlx::query_scalar(
                "SELECT gc.name_pl FROM geo_countries gc
                 WHERE gc.code::text = $1
                 LIMIT 1",
            )
            .bind(code)
            .fetch_optional(pool)
            .await
            .map_err(|error| graph_error("network graph country", error))?;
            let name = name.ok_or_else(|| ApiError::not_found("country not found"))?;
            Ok(NetworkResilienceRemoved {
                kind: "COUNTRY".to_string(),
                id_code: code.clone(),
                name,
            })
        }
    }
}

struct Components {
    city_count_by_node: HashMap<NodeKey, usize>,
    connected_pairs: i64,
}

fn compute_components<'a>(
    graph: &Graph,
    edges: impl IntoIterator<Item = &'a GraphEdge>,
    removed_nodes: &BTreeSet<NodeKey>,
) -> Components {
    let mut adjacency: HashMap<NodeKey, Vec<NodeKey>> = HashMap::new();
    for edge in edges {
        if removed_nodes.contains(&edge.from.key) || removed_nodes.contains(&edge.to.key) {
            continue;
        }
        adjacency
            .entry(edge.from.key)
            .or_default()
            .push(edge.to.key);
        adjacency
            .entry(edge.to.key)
            .or_default()
            .push(edge.from.key);
    }

    let mut visited: HashSet<NodeKey> = HashSet::new();
    let mut city_count_by_node: HashMap<NodeKey, usize> = HashMap::new();
    let mut connected_pairs = 0_i64;
    let all_nodes = graph
        .cities
        .keys()
        .map(|id| NodeKey::City(*id))
        .chain(graph.landings.keys().map(|id| NodeKey::Landing(*id)));
    for node in all_nodes {
        if removed_nodes.contains(&node) || !visited.insert(node) {
            continue;
        }
        let mut queue = VecDeque::new();
        queue.push_back(node);
        let mut component_nodes = Vec::new();
        let mut city_count = 0_usize;
        while let Some(current) = queue.pop_front() {
            component_nodes.push(current);
            if matches!(current, NodeKey::City(_)) {
                city_count += 1;
            }
            if let Some(neighbors) = adjacency.get(&current) {
                for neighbor in neighbors {
                    if visited.insert(*neighbor) {
                        queue.push_back(*neighbor);
                    }
                }
            }
        }
        connected_pairs += (city_count as i64) * (city_count.saturating_sub(1) as i64) / 2;
        for component_node in component_nodes {
            city_count_by_node.insert(component_node, city_count);
        }
    }
    Components {
        city_count_by_node,
        connected_pairs,
    }
}

struct SimulationOutcome {
    before: NetworkResilienceBefore,
    after: NetworkResilienceAfter,
    affected_routes: Vec<NetworkResilienceRoute>,
    isolated_cities: Vec<NetworkIsolatedCity>,
}

fn simulate_graph(graph: &Graph, failure: &ResilienceFailure) -> SimulationOutcome {
    let mut removed_nodes: BTreeSet<NodeKey> = BTreeSet::new();
    match failure {
        ResilienceFailure::City(id) => {
            removed_nodes.insert(NodeKey::City(*id));
        }
        ResilienceFailure::Landing(id) => {
            removed_nodes.insert(NodeKey::Landing(*id));
        }
        ResilienceFailure::Route(_) => {}
        ResilienceFailure::Country(code) => {
            for (id, city) in &graph.cities {
                if city.country_code == *code {
                    removed_nodes.insert(NodeKey::City(*id));
                }
            }
            for (id, landing) in &graph.landings {
                if landing.country() == Some(code.as_str()) {
                    removed_nodes.insert(NodeKey::Landing(*id));
                }
            }
        }
    }

    let route_relation_touched =
        |route_id: i64| -> bool {
            match failure {
                ResilienceFailure::Landing(id) => graph
                    .route_landings
                    .get(&route_id)
                    .is_some_and(|landing_ids| landing_ids.contains(id)),
                ResilienceFailure::Country(code) => graph
                    .route_landings
                    .get(&route_id)
                    .is_some_and(|landing_ids| {
                        landing_ids.iter().any(|landing_id| {
                            graph
                                .landings
                                .get(landing_id)
                                .and_then(LandingNode::country)
                                == Some(code.as_str())
                        })
                    }),
                ResilienceFailure::City(_) | ResilienceFailure::Route(_) => false,
            }
        };

    let reason = failure.reason().to_string();
    let mut affected_routes: BTreeMap<i64, String> = BTreeMap::new();
    for edge in &graph.edges {
        let endpoint_removed =
            removed_nodes.contains(&edge.from.key) || removed_nodes.contains(&edge.to.key);
        let segment_country_removed = match failure {
            ResilienceFailure::Country(code) => {
                edge.from_country_code.as_deref() == Some(code.as_str())
                    || edge.to_country_code.as_deref() == Some(code.as_str())
            }
            _ => false,
        };
        let route_removed = matches!(failure, ResilienceFailure::Route(id) if edge.route_id == *id);
        if endpoint_removed
            || segment_country_removed
            || route_removed
            || route_relation_touched(edge.route_id)
        {
            affected_routes
                .entry(edge.route_id)
                .or_insert_with(|| reason.clone());
        }
    }
    if let ResilienceFailure::Route(id) = failure {
        affected_routes.entry(*id).or_insert_with(|| reason.clone());
    }
    for route_id in graph.routes.keys() {
        if route_relation_touched(*route_id) {
            affected_routes
                .entry(*route_id)
                .or_insert_with(|| reason.clone());
        }
    }

    let kept_edges: Vec<&GraphEdge> = graph
        .edges
        .iter()
        .filter(|edge| {
            if affected_routes.contains_key(&edge.route_id) {
                return false;
            }
            if removed_nodes.contains(&edge.from.key) || removed_nodes.contains(&edge.to.key) {
                return false;
            }
            if let ResilienceFailure::Country(code) = failure
                && (edge.from_country_code.as_deref() == Some(code.as_str())
                    || edge.to_country_code.as_deref() == Some(code.as_str()))
            {
                return false;
            }
            true
        })
        .collect();

    let mut affected_landings: BTreeSet<i64> = BTreeSet::new();
    for node in &removed_nodes {
        if let NodeKey::Landing(id) = node {
            affected_landings.insert(*id);
        }
    }
    if let ResilienceFailure::Landing(id) = failure {
        affected_landings.insert(*id);
    }
    for edge in &graph.edges {
        if affected_routes.contains_key(&edge.route_id) {
            if let NodeKey::Landing(id) = edge.from.key {
                affected_landings.insert(id);
            }
            if let NodeKey::Landing(id) = edge.to.key {
                affected_landings.insert(id);
            }
        }
    }
    for (route_id, landing_ids) in &graph.route_landings {
        if affected_routes.contains_key(route_id) {
            affected_landings.extend(landing_ids.iter().copied());
        }
    }
    // For a route-only failure, `route_landings` marks which routes touch a
    // landing but does not mean the landing itself is disconnected: another
    // active route may still connect it. Narrow `affected_landings` to
    // landings that lost all incident edges (endpoint or relation-touched
    // routes), so a landing connected elsewhere stays counted as active.
    if matches!(failure, ResilienceFailure::Route(_)) {
        let mut before_incident = BTreeSet::new();
        let mut after_incident = BTreeSet::new();
        for edge in &graph.edges {
            for node in [edge.from.key, edge.to.key] {
                if let NodeKey::Landing(id) = node {
                    before_incident.insert(id);
                    if kept_edges
                        .iter()
                        .any(|kept| kept.segment_id == edge.segment_id)
                    {
                        after_incident.insert(id);
                    }
                }
            }
        }
        affected_landings = before_incident
            .difference(&after_incident)
            .copied()
            .collect();
    }

    let before_components = compute_components(graph, graph.edges.iter(), &BTreeSet::new());
    let after_components = compute_components(graph, kept_edges.iter().copied(), &removed_nodes);

    let mut isolated_cities = Vec::new();
    for (id, city) in &graph.cities {
        let key = NodeKey::City(*id);
        if removed_nodes.contains(&key) {
            continue;
        }
        let before_city_count = before_components
            .city_count_by_node
            .get(&key)
            .copied()
            .unwrap_or(0);
        let after_city_count = after_components
            .city_count_by_node
            .get(&key)
            .copied()
            .unwrap_or(0);
        if before_city_count >= 2 && after_city_count == 1 {
            isolated_cities.push(NetworkIsolatedCity {
                city_id: *id,
                city_name: city.name.clone(),
                country_code: city.country_code.clone(),
            });
        }
    }
    isolated_cities.sort_by(|left, right| {
        left.city_name
            .cmp(&right.city_name)
            .then_with(|| left.city_id.cmp(&right.city_id))
    });
    isolated_cities.truncate(MAX_ISOLATED_CITIES);

    let before_routes = graph.routes.len() as i64;
    let before_landings = graph.landings.len() as i64;
    let affected_routes_count = affected_routes.len() as i64;
    let affected_landings_count = affected_landings.len() as i64;
    let mut affected_route_rows: Vec<NetworkResilienceRoute> = affected_routes
        .into_iter()
        .map(|(route_id, reason)| NetworkResilienceRoute {
            route_id,
            name: graph
                .routes
                .get(&route_id)
                .map(|route| route.name.clone())
                .unwrap_or_default(),
            reason,
        })
        .collect();
    affected_route_rows.sort_by_key(|route| route.route_id);
    affected_route_rows.truncate(MAX_AFFECTED_ROUTES);

    SimulationOutcome {
        before: NetworkResilienceBefore {
            routes: before_routes,
            landings: before_landings,
            connected_pairs: before_components.connected_pairs,
        },
        after: NetworkResilienceAfter {
            routes: (before_routes - affected_routes_count).max(0),
            landings: (before_landings - affected_landings_count).max(0),
            affected_routes: affected_routes_count,
            affected_landings: affected_landings_count,
        },
        affected_routes: affected_route_rows,
        isolated_cities,
    }
}

/// Runs a logical failure simulation over the source-gated graph. Returns a
/// `gated=true` empty simulation when no active gated routes/landings/segments
/// exist, and 404 for missing/inactive/gated target entities.
pub async fn simulate_resilience(
    pool: &PgPool,
    failure: &ResilienceFailure,
) -> Result<NetworkResilienceResponse, ApiError> {
    let generated_at = Utc::now();
    let failure = match failure {
        ResilienceFailure::City(id) => {
            ResilienceFailure::City(resolve_public_id(pool, "CITY", *id).await?.unwrap_or(*id))
        }
        ResilienceFailure::Landing(id) => ResilienceFailure::Landing(
            resolve_public_id(pool, "LANDING", *id)
                .await?
                .unwrap_or(*id),
        ),
        ResilienceFailure::Route(id) => {
            ResilienceFailure::Route(resolve_public_id(pool, "ROUTE", *id).await?.unwrap_or(*id))
        }
        ResilienceFailure::Country(code) => ResilienceFailure::Country(code.clone()),
    };
    let graph = load_graph(pool).await?;
    let removed = resolve_removed(pool, &graph, &failure).await?;
    if graph.gated() {
        return Ok(NetworkResilienceResponse {
            generated_at,
            gated: true,
            removed,
            before: NetworkResilienceBefore::default(),
            after: NetworkResilienceAfter::default(),
            affected_routes: Vec::new(),
            isolated_cities: Vec::new(),
            logical_notice: RESILIENCE_LOGICAL_NOTICE.to_string(),
        });
    }
    let outcome = simulate_graph(&graph, &failure);
    Ok(NetworkResilienceResponse {
        generated_at,
        gated: false,
        removed,
        before: outcome.before,
        after: outcome.after,
        affected_routes: outcome.affected_routes,
        isolated_cities: outcome.isolated_cities,
        logical_notice: RESILIENCE_LOGICAL_NOTICE.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        Graph, GraphEdge, MAX_AFFECTED_ROUTES, MAX_EXPLORATION_STATES, MAX_ISOLATED_CITIES,
        NodeKey, PathCandidate, PathSearchRequest, ResilienceFailure, SearchState, build_adjacency,
        compare_candidates, dfs_search, simulate_graph,
    };
    use std::collections::{BTreeMap, BTreeSet, HashSet};

    fn unit_edge(
        segment_id: i64,
        route_id: i64,
        from: NodeKey,
        to: NodeKey,
        length_km: Option<f64>,
        capacity_gbps: Option<f64>,
    ) -> GraphEdge {
        GraphEdge {
            segment_id,
            route_id,
            route_name: format!("Route {route_id}"),
            route_type: "TERRESTRIAL_FIBER".to_string(),
            segment_source_key: "OSM".to_string(),
            route_source_key: "OSM".to_string(),
            from: super::EdgeNode {
                key: from,
                name: format!("Node {from:?}"),
                country_code: Some("PL".to_string()),
                source_key: "GEONAMES".to_string(),
            },
            to: super::EdgeNode {
                key: to,
                name: format!("Node {to:?}"),
                country_code: Some("PL".to_string()),
                source_key: "GEONAMES".to_string(),
            },
            from_country_code: Some("PL".to_string()),
            to_country_code: Some("PL".to_string()),
            length_km,
            capacity_gbps,
            fiber_pairs: Some(8),
            is_approximate: false,
            geometry_kind: "SOURCE_GEOMETRY".to_string(),
            geometry: json!({"type": "LineString", "coordinates": [[0.0, 0.0], [1.0, 1.0]]}),
        }
    }

    fn empty_graph(edges: Vec<GraphEdge>) -> Graph {
        let mut cities = BTreeMap::new();
        for node in edges.iter().flat_map(|edge| [edge.from.key, edge.to.key]) {
            if let NodeKey::City(id) = node {
                cities.entry(id).or_insert_with(|| super::CityNode {
                    name: format!("City {id}"),
                    country_code: "PL".to_string(),
                    source_key: "GEONAMES".to_string(),
                });
            }
        }
        Graph {
            cities,
            landings: BTreeMap::new(),
            routes: BTreeMap::new(),
            edges,
            route_landings: BTreeMap::new(),
        }
    }

    fn candidate(
        edge_indices: Vec<usize>,
        hops: i64,
        length: Option<f64>,
        cap: Option<f64>,
    ) -> PathCandidate {
        PathCandidate {
            edge_indices,
            hops,
            total_length_km: length,
            bottleneck_capacity_gbps: cap,
            has_approximate_segment: false,
            complete_capacity: cap.is_some(),
            source_keys: Vec::new(),
        }
    }

    #[test]
    fn candidate_sort_orders_hops_length_asc_nulls_last_and_capacity_desc_nulls_last() {
        let graph = empty_graph(vec![
            unit_edge(
                1,
                1,
                NodeKey::City(1),
                NodeKey::City(2),
                Some(1.0),
                Some(1.0),
            ),
            unit_edge(
                2,
                2,
                NodeKey::City(1),
                NodeKey::City(2),
                Some(1.0),
                Some(1.0),
            ),
        ]);
        let mut candidates = [
            candidate(vec![1], 1, Some(50.0), None),
            candidate(vec![0], 1, Some(50.0), Some(10.0)),
            candidate(vec![1], 1, None, Some(10.0)),
            candidate(vec![0], 1, Some(50.0), Some(20.0)),
            candidate(vec![0], 1, Some(10.0), Some(20.0)),
            candidate(vec![0], 2, Some(1.0), Some(100.0)),
        ];
        candidates.sort_by(|left, right| compare_candidates(left, right, &graph));
        assert_eq!(candidates[0].hops, 1);
        assert_eq!(candidates[0].total_length_km, Some(10.0));
        assert_eq!(candidates[1].edge_indices, vec![0]);
        assert_eq!(candidates[1].total_length_km, Some(50.0));
        assert_eq!(candidates[1].bottleneck_capacity_gbps, Some(20.0));
        assert_eq!(candidates[2].edge_indices, vec![0]);
        assert_eq!(candidates[2].total_length_km, Some(50.0));
        assert_eq!(candidates[2].bottleneck_capacity_gbps, Some(10.0));
        assert_eq!(candidates[3].edge_indices, vec![1]);
        assert_eq!(candidates[3].total_length_km, Some(50.0));
        assert_eq!(candidates[3].bottleneck_capacity_gbps, None);
        assert_eq!(candidates[4].edge_indices, vec![1]);
        assert_eq!(candidates[4].total_length_km, None);
        assert_eq!(candidates[4].bottleneck_capacity_gbps, Some(10.0));
        assert_eq!(candidates[5].hops, 2);
    }

    #[test]
    fn exploration_cap_stops_dense_simple_path_search() {
        let node_count = 16_i64;
        let mut edges = Vec::new();
        let mut segment_id = 0_i64;
        for left in 1..=node_count {
            for right in (left + 1)..=node_count {
                segment_id += 1;
                edges.push(unit_edge(
                    segment_id,
                    segment_id,
                    NodeKey::City(left),
                    NodeKey::City(right),
                    Some(1.0),
                    Some(10.0),
                ));
            }
        }
        let graph = empty_graph(edges);
        let request = PathSearchRequest {
            from_city_id: 1,
            to_city_id: node_count,
            max_hops: 6,
            avoid_countries: BTreeSet::new(),
            avoid_route_ids: BTreeSet::new(),
            avoid_landing_ids: BTreeSet::new(),
            limit: 10,
            offset: 0,
        };
        let adjacency = build_adjacency(&graph, &request);
        let mut state = SearchState {
            visited: HashSet::new(),
            stack: Vec::new(),
            results: Vec::new(),
            explored: 0,
            max_depth: 6,
            cap: MAX_EXPLORATION_STATES,
        };
        state.visited.insert(NodeKey::City(1));
        dfs_search(
            NodeKey::City(1),
            NodeKey::City(node_count),
            &adjacency,
            &mut state,
        );
        assert_eq!(state.explored, MAX_EXPLORATION_STATES);
        assert!(!state.results.is_empty());
    }

    #[test]
    fn resilience_caps_affected_routes_and_isolated_cities_but_reports_full_counts() {
        let mut graph = Graph {
            cities: BTreeMap::new(),
            landings: BTreeMap::new(),
            routes: BTreeMap::new(),
            edges: Vec::new(),
            route_landings: BTreeMap::new(),
        };
        for id in 1..=56_i64 {
            graph.cities.insert(
                id,
                super::CityNode {
                    name: format!("City {id:02}"),
                    country_code: "PL".to_string(),
                    source_key: "GEONAMES".to_string(),
                },
            );
        }
        let total_routes = 260_i64;
        for route_id in 1..=total_routes {
            let leaf_city = 2 + ((route_id - 2).rem_euclid(55));
            graph.routes.insert(
                route_id,
                super::RouteNode {
                    name: format!("Route {route_id:03}"),
                },
            );
            graph.edges.push(unit_edge(
                route_id,
                route_id,
                NodeKey::City(1),
                NodeKey::City(leaf_city),
                Some(1.0),
                Some(10.0),
            ));
        }
        let outcome = simulate_graph(&graph, &ResilienceFailure::City(1));
        assert_eq!(outcome.before.routes, total_routes);
        assert_eq!(outcome.before.connected_pairs, 56 * 55 / 2);
        assert_eq!(outcome.after.routes, 0);
        assert_eq!(outcome.after.affected_routes, total_routes);
        assert_eq!(outcome.affected_routes.len(), MAX_AFFECTED_ROUTES);
        assert_eq!(outcome.isolated_cities.len(), MAX_ISOLATED_CITIES);
        assert_eq!(outcome.isolated_cities[0].city_name, "City 02");
    }

    #[test]
    fn resolve_endpoint_prefers_city_and_falls_back_to_landing_when_city_missing() {
        let mut cities = BTreeMap::new();
        cities.insert(
            1,
            super::CityNode {
                name: "Warszawa".to_string(),
                country_code: "PL".to_string(),
                source_key: "GEONAMES".to_string(),
            },
        );
        let mut landings = BTreeMap::new();
        landings.insert(
            2,
            super::LandingNode {
                name: "Landing L".to_string(),
                country_code: Some("PL".to_string()),
                external_country_code: None,
                source_key: "EMODNET_HA".to_string(),
            },
        );
        let city =
            super::resolve_endpoint(Some(1), Some(2), &cities, &landings).expect("city preferred");
        assert_eq!(city.key, NodeKey::City(1));
        assert_eq!(city.name, "Warszawa");
        let fallback = super::resolve_endpoint(Some(999), Some(2), &cities, &landings)
            .expect("landing fallback when city id is missing/gated");
        assert_eq!(fallback.key, NodeKey::Landing(2));
        assert_eq!(fallback.name, "Landing L");
        assert!(
            super::resolve_endpoint(Some(999), None, &cities, &landings).is_none(),
            "unresolvable endpoint omits the segment"
        );
    }
}
