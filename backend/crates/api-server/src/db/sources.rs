//! Admin source-catalog queries.
//!
//! The catalog row is curated; freshness and budget are runtime state. This
//! module joins them for the admin list and exposes only the env-var name for a
//! source key, never its value.

use chrono::{DateTime, Utc};
use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::{like_pattern, query_error};
use crate::error::ApiError;
use crate::models::{SourceStatus, SourcesResponse};

const SOURCE_SELECT: &str = "\
    SELECT s.key, s.name, s.category, s.license, s.attribution, s.enabled,
           s.auth_mode, s.key_free, s.api_key_env, s.terms_url,
           s.license_status, s.privacy_review, s.data_freshness,
           s.refresh_interval_secs, s.daily_budget, s.bulk_source_url,
           s.stale_after_secs, s.confidence, s.acquisition_mode,
           s.manual_file_types, s.manual_max_bytes, s.updated_at,
           f.last_success_at, f.last_attempt_at, f.last_error,
           COALESCE(f.stale, false) AS stale, f.last_snapshot_key,
           COALESCE(b.used_today, 0) AS budget_used_today,
           b.daily_limit AS budget_daily_limit,
           b.next_allowed_at AS budget_next_allowed_at
    FROM source_catalog s
    LEFT JOIN source_freshness f ON f.source_key = s.key
    LEFT JOIN fetch_budget b ON b.source_key = s.key";

/// Categories accepted by `GET /api/v1/admin/sources?category=`.
pub const SOURCE_CATEGORIES: [&str; 14] = [
    "UKE_PL",
    "UKE_OPEN_DATA",
    "EXTERNAL_STATIC",
    "LIVE_RF",
    "MESH_LORA",
    "DMR_NETWORKS",
    "ENVIRONMENT",
    "GEOSPATIAL",
    "DERIVED",
    "AMATEUR",
    "MARITIME",
    "SPECTRUM",
    "CELLULAR",
    "NETWORK_INFRA",
];

/// Auth modes accepted by `GET /api/v1/admin/sources?auth_mode=`.
pub const SOURCE_AUTH_MODES: [&str; 8] = [
    "FREE_NO_KEY",
    "FREE_KEY",
    "FREE_ACCOUNT",
    "FREE_APPROVAL",
    "RECIPROCITY",
    "RESTRICTED",
    "NO_API",
    "PAID",
];

/// License statuses accepted by `GET /api/v1/admin/sources?license_status=`.
pub const SOURCE_LICENSE_STATUSES: [&str; 3] = ["pending", "approved", "rejected"];

/// Acquisition modes accepted by `GET /api/v1/admin/sources?acquisition_mode=`.
pub const SOURCE_ACQUISITION_MODES: [&str; 5] = [
    "AUTO_BULK",
    "AUTO_KEY",
    "SEMI_MANUAL",
    "MANUAL_ONLY",
    "DROP",
];

/// The allowlisted sort fields for the admin source list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceSort {
    Key,
    Name,
    Category,
    DataFreshness,
    LastSuccessAt,
    Enabled,
    UpdatedAt,
}

impl SourceSort {
    /// The accepted `sort` values, in the order shown to clients.
    pub const VALUES: &'static str = "key, name, category, data_freshness, \
         last_success_at, enabled, updated_at";

    /// Parses an allowlisted `sort` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "key" => Some(Self::Key),
            "name" => Some(Self::Name),
            "category" => Some(Self::Category),
            "data_freshness" => Some(Self::DataFreshness),
            "last_success_at" => Some(Self::LastSuccessAt),
            "enabled" => Some(Self::Enabled),
            "updated_at" => Some(Self::UpdatedAt),
            _ => None,
        }
    }

    fn column(self) -> &'static str {
        match self {
            Self::Key => "s.key",
            Self::Name => "s.name",
            Self::Category => "s.category",
            Self::DataFreshness => "s.data_freshness",
            Self::LastSuccessAt => "f.last_success_at",
            Self::Enabled => "s.enabled",
            Self::UpdatedAt => "s.updated_at",
        }
    }
}

/// A validated sort direction for the admin source list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceDirection {
    Asc,
    Desc,
}

impl SourceDirection {
    /// The accepted `order` values, in the order shown to clients.
    pub const VALUES: &'static str = "asc, desc";

    /// Parses an allowlisted `order` value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "asc" => Some(Self::Asc),
            "desc" => Some(Self::Desc),
            _ => None,
        }
    }

    fn as_sql(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
        }
    }
}

/// The validated ordering for the admin source list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceOrder {
    pub sort: Option<SourceSort>,
    pub direction: SourceDirection,
}

impl SourceOrder {
    /// Builds an ordering from a parsed sort and an optional direction.
    ///
    /// The default (no `sort`) is `category ASC, key ASC`. Explicit sorts
    /// append `key ASC` as the stable tie-breaker.
    pub fn new(sort: Option<SourceSort>, direction: Option<SourceDirection>) -> Self {
        Self {
            sort,
            direction: direction.unwrap_or(SourceDirection::Asc),
        }
    }

    fn push(self, builder: &mut QueryBuilder<Postgres>) {
        builder.push(" ORDER BY ");

        let Some(sort) = self.sort else {
            builder.push("s.category ASC, s.key ASC");
            return;
        };

        builder.push(sort.column());
        builder.push(" ");
        builder.push(self.direction.as_sql());

        if sort == SourceSort::LastSuccessAt {
            builder.push(" NULLS LAST");
        }
        if sort != SourceSort::Key {
            builder.push(", s.key ASC");
        }
    }
}

impl Default for SourceOrder {
    fn default() -> Self {
        Self {
            sort: None,
            direction: SourceDirection::Asc,
        }
    }
}

/// Filters for the admin source list.
#[derive(Debug, Clone, Default)]
pub struct SourceFilters {
    pub category: Option<String>,
    pub auth_mode: Option<String>,
    pub acquisition_mode: Option<String>,
    pub key_free: Option<bool>,
    pub license_status: Option<String>,
    pub enabled: Option<bool>,
    pub stale: Option<bool>,
    pub q: Option<String>,
    pub order: SourceOrder,
}

#[derive(Debug, sqlx::FromRow)]
struct SourceRow {
    key: String,
    name: String,
    category: String,
    license: Option<String>,
    attribution: Option<String>,
    enabled: bool,
    auth_mode: String,
    key_free: bool,
    api_key_env: Option<String>,
    terms_url: Option<String>,
    license_status: String,
    privacy_review: Option<String>,
    data_freshness: String,
    refresh_interval_secs: Option<i32>,
    daily_budget: Option<i32>,
    bulk_source_url: Option<String>,
    stale_after_secs: Option<i32>,
    confidence: String,
    acquisition_mode: String,
    manual_file_types: Option<Vec<String>>,
    manual_max_bytes: Option<i64>,
    updated_at: DateTime<Utc>,
    last_success_at: Option<DateTime<Utc>>,
    last_attempt_at: Option<DateTime<Utc>>,
    last_error: Option<String>,
    stale: bool,
    last_snapshot_key: Option<String>,
    budget_used_today: i64,
    budget_daily_limit: Option<i64>,
    budget_next_allowed_at: Option<DateTime<Utc>>,
}

impl From<SourceRow> for SourceStatus {
    fn from(row: SourceRow) -> Self {
        Self {
            key: row.key,
            name: row.name,
            category: row.category,
            license: row.license,
            attribution: row.attribution,
            enabled: row.enabled,
            auth_mode: row.auth_mode,
            key_free: row.key_free,
            api_key_env: row.api_key_env,
            terms_url: row.terms_url,
            license_status: row.license_status,
            privacy_review: row.privacy_review,
            data_freshness: row.data_freshness,
            refresh_interval_secs: row.refresh_interval_secs,
            daily_budget: row.daily_budget,
            bulk_source_url: row.bulk_source_url,
            stale_after_secs: row.stale_after_secs,
            confidence: row.confidence,
            acquisition_mode: row.acquisition_mode,
            manual_file_types: row.manual_file_types,
            manual_max_bytes: row.manual_max_bytes,
            updated_at: row.updated_at,
            last_success_at: row.last_success_at,
            last_attempt_at: row.last_attempt_at,
            last_error: row.last_error,
            stale: row.stale,
            last_snapshot_key: row.last_snapshot_key,
            budget_used_today: row.budget_used_today,
            budget_daily_limit: row.budget_daily_limit,
            budget_next_allowed_at: row.budget_next_allowed_at,
        }
    }
}

/// Every curated source with its runtime freshness and budget state.
pub async fn list_sources(
    pool: &PgPool,
    filters: &SourceFilters,
) -> Result<SourcesResponse, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(SOURCE_SELECT);
    query.push(" WHERE TRUE");
    push_source_filters(&mut query, filters);
    filters.order.push(&mut query);

    let rows = query
        .build_query_as::<SourceRow>()
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "source list",
                "admin source list failed",
                "źródła niedostępne",
                error,
            )
        })?;

    Ok(SourcesResponse {
        sources: rows.into_iter().map(SourceStatus::from).collect(),
    })
}

/// Fetch one curated source by key. Returns `None` for an unknown key.
pub async fn get_source(pool: &PgPool, key: &str) -> Result<Option<SourceStatus>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new(SOURCE_SELECT);
    query.push(" WHERE s.key = ").push_bind(key);

    let row = query
        .build_query_as::<SourceRow>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "source detail",
                "admin source detail failed",
                "źródło niedostępne",
                error,
            )
        })?;

    Ok(row.map(SourceStatus::from))
}

/// The result of an admin source enable/disable request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceEnableOutcome {
    /// The requested state was stored.
    Updated,
    /// No catalog row has this source key.
    NotFound,
    /// Enabling was refused because the source is not license-clear.
    NotApproved,
}

/// Enable or disable one curated source.
///
/// Disabling is always accepted for an existing row. Enabling is accepted only
/// when the source is licensed, key-free, and uses a free auth mode.
pub async fn set_source_enabled(
    pool: &PgPool,
    key: &str,
    enabled: bool,
) -> Result<SourceEnableOutcome, ApiError> {
    let (found, updated): (bool, bool) = sqlx::query_as(
        "WITH target AS ( \
             SELECT key, license_status, key_free, auth_mode \
             FROM source_catalog \
             WHERE key = $1 \
         ), updated AS ( \
             UPDATE source_catalog s \
             SET enabled = $2 \
             FROM target t \
             WHERE s.key = t.key \
               AND ( \
                   NOT $2 \
                   OR ( \
                       t.license_status = 'approved' \
                       AND t.key_free \
                       AND t.auth_mode IN ( \
                           'FREE_NO_KEY', 'FREE_KEY', 'FREE_ACCOUNT', \
                           'FREE_APPROVAL', 'RECIPROCITY' \
                       ) \
                   ) \
               ) \
             RETURNING s.key \
         ) \
         SELECT EXISTS (SELECT 1 FROM target), EXISTS (SELECT 1 FROM updated)",
    )
    .bind(key)
    .bind(enabled)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "source update",
            "admin source update failed",
            "nie udało się zmienić źródła",
            error,
        )
    })?;

    Ok(match (found, updated) {
        (false, _) => SourceEnableOutcome::NotFound,
        (true, true) => SourceEnableOutcome::Updated,
        (true, false) => SourceEnableOutcome::NotApproved,
    })
}

fn push_source_filters(query: &mut QueryBuilder<Postgres>, filters: &SourceFilters) {
    if let Some(category) = &filters.category {
        query.push(" AND s.category = ");
        query.push_bind(category);
    }
    if let Some(auth_mode) = &filters.auth_mode {
        query.push(" AND s.auth_mode = ");
        query.push_bind(auth_mode);
    }
    if let Some(acquisition_mode) = &filters.acquisition_mode {
        query.push(" AND s.acquisition_mode = ");
        query.push_bind(acquisition_mode);
    }
    if let Some(license_status) = &filters.license_status {
        query.push(" AND s.license_status = ");
        query.push_bind(license_status);
    }
    if let Some(key_free) = filters.key_free {
        query.push(" AND s.key_free = ");
        query.push_bind(key_free);
    }
    if let Some(enabled) = filters.enabled {
        query.push(" AND s.enabled = ");
        query.push_bind(enabled);
    }
    if let Some(stale) = filters.stale {
        query.push(" AND COALESCE(f.stale, false) = ");
        query.push_bind(stale);
    }
    if let Some(pattern) = filters.q.as_deref().map(like_pattern) {
        query.push(" AND (s.key ILIKE ");
        query.push_bind(pattern.clone());
        query.push(" ESCAPE '\\' OR s.name ILIKE ");
        query.push_bind(pattern);
        query.push(" ESCAPE '\\')");
    }
}
