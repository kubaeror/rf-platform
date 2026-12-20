//! Personal saved map views and user favorites queries.
//!
//! Every query is scoped by `user_id` from the authenticated session. Map view
//! writes take a per-user transaction advisory lock so the 50-view cap cannot
//! be bypassed by concurrent creates. Favorites resolve labels and
//! availability at read time; no raw source payload is ever selected.

use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::network_curation::{source_gate_condition, visible_clause};
use super::query_error;
use crate::error::ApiError;
use crate::models::{FavoriteItem, SavedMapView};

/// Per-user saved map view cap enforced by [`create_map_view`].
pub const MAX_MAP_VIEWS_PER_USER: i64 = 50;
/// Per-user favorite cap enforced by [`add_favorite`].
pub const MAX_FAVORITES_PER_USER: i64 = 200;

/// Allowlisted favorite entity types. Parsing is validated at the route layer
/// so database helpers receive only this exhaustive enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FavoriteEntityType {
    Station,
    BtsSite,
    Repeater,
    NetworkCity,
    NetworkRoute,
    NetworkIxp,
    NetworkAsn,
    NetworkLanding,
    NetworkFacility,
}

impl FavoriteEntityType {
    /// Parse an exact uppercase wire value.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "STATION" => Some(Self::Station),
            "BTS_SITE" => Some(Self::BtsSite),
            "REPEATER" => Some(Self::Repeater),
            "NETWORK_CITY" => Some(Self::NetworkCity),
            "NETWORK_ROUTE" => Some(Self::NetworkRoute),
            "NETWORK_IXP" => Some(Self::NetworkIxp),
            "NETWORK_ASN" => Some(Self::NetworkAsn),
            "NETWORK_LANDING" => Some(Self::NetworkLanding),
            "NETWORK_FACILITY" => Some(Self::NetworkFacility),
            _ => None,
        }
    }

    /// Database/wire representation.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Station => "STATION",
            Self::BtsSite => "BTS_SITE",
            Self::Repeater => "REPEATER",
            Self::NetworkCity => "NETWORK_CITY",
            Self::NetworkRoute => "NETWORK_ROUTE",
            Self::NetworkIxp => "NETWORK_IXP",
            Self::NetworkAsn => "NETWORK_ASN",
            Self::NetworkLanding => "NETWORK_LANDING",
            Self::NetworkFacility => "NETWORK_FACILITY",
        }
    }
}

const LIST_MAP_VIEWS_SQL: &str = "\
    SELECT id, name, query, created_at, updated_at \
    FROM saved_map_views \
    WHERE user_id = $1 \
    ORDER BY lower(name), id";

const INSERT_MAP_VIEW_SQL: &str = "\
    INSERT INTO saved_map_views (user_id, name, query) \
    VALUES ($1, $2, $3) \
    RETURNING id, name, query, created_at, updated_at";

const UPDATE_MAP_VIEW_SQL: &str = "\
    UPDATE saved_map_views \
    SET name = COALESCE($3, name), query = COALESCE($4, query) \
    WHERE id = $1 AND user_id = $2 \
    RETURNING id, name, query, created_at, updated_at";

/// Lists the current user's saved map views ordered by case-insensitive name.
pub async fn list_map_views(pool: &PgPool, user_id: Uuid) -> Result<Vec<SavedMapView>, ApiError> {
    sqlx::query_as::<_, SavedMapView>(LIST_MAP_VIEWS_SQL)
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|error| {
            query_error(
                "map view list",
                "map view list failed",
                "map views unavailable",
                error,
            )
        })
}

/// Creates a saved map view under the per-user cap and unique-name index.
pub async fn create_map_view(
    pool: &PgPool,
    user_id: Uuid,
    name: &str,
    query: &str,
) -> Result<SavedMapView, ApiError> {
    let mut transaction = pool.begin().await.map_err(|error| {
        query_error(
            "map view create begin",
            "map view create begin failed",
            "map views unavailable",
            error,
        )
    })?;

    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(user_id.to_string())
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "map view create lock",
                "map view create lock failed",
                "map views unavailable",
                error,
            )
        })?;

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM saved_map_views WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "map view create count",
                "map view create count failed",
                "map views unavailable",
                error,
            )
        })?;

    if count >= MAX_MAP_VIEWS_PER_USER {
        transaction.rollback().await.map_err(|error| {
            query_error(
                "map view create rollback",
                "map view create rollback failed",
                "map views unavailable",
                error,
            )
        })?;
        return Err(ApiError::conflict_with_code(
            "map_view_limit_reached",
            format!("map view limit of {MAX_MAP_VIEWS_PER_USER} reached"),
        ));
    }

    let row = sqlx::query_as::<_, SavedMapView>(INSERT_MAP_VIEW_SQL)
        .bind(user_id)
        .bind(name)
        .bind(query)
        .fetch_one(&mut *transaction)
        .await
        .map_err(map_view_write_error)?;

    transaction.commit().await.map_err(|error| {
        query_error(
            "map view create commit",
            "map view create commit failed",
            "map views unavailable",
            error,
        )
    })?;

    Ok(row)
}

/// Updates one owned map view. Returns `None` when the id does not exist for
/// this user; a duplicate name returns `409 map_view_name_taken`.
pub async fn update_map_view(
    pool: &PgPool,
    user_id: Uuid,
    id: Uuid,
    name: Option<&str>,
    query: Option<&str>,
) -> Result<Option<SavedMapView>, ApiError> {
    sqlx::query_as::<_, SavedMapView>(UPDATE_MAP_VIEW_SQL)
        .bind(id)
        .bind(user_id)
        .bind(name)
        .bind(query)
        .fetch_optional(pool)
        .await
        .map_err(map_view_write_error)
}

/// Deletes one owned map view. Returns `false` when it does not exist for this
/// user.
pub async fn delete_map_view(pool: &PgPool, user_id: Uuid, id: Uuid) -> Result<bool, ApiError> {
    let deleted = sqlx::query("DELETE FROM saved_map_views WHERE id = $1 AND user_id = $2")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(|error| {
            query_error(
                "map view delete",
                "map view delete failed",
                "map views unavailable",
                error,
            )
        })?
        .rows_affected();

    Ok(deleted > 0)
}

fn map_view_write_error(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(database_error) = &error
        && database_error.is_unique_violation()
    {
        return ApiError::conflict_with_code(
            "map_view_name_taken",
            "a map view with this name already exists",
        );
    }

    query_error(
        "map view write",
        "map view write failed",
        "map views unavailable",
        error,
    )
}

/// Shared favorite projection. Network favorites require an active entity
/// whose source passes the source gate and whose id is not hidden by an active
/// SUPPRESS/MERGE curation rule. Hidden/gated entities stay listed as stale
/// unavailable rows without exposing labels/subtitles.
fn favorite_projection() -> String {
    let city_source = source_gate_condition("ncs");
    let route_source = source_gate_condition("nrs");
    let ixp_source = source_gate_condition("nis");
    let asn_source = source_gate_condition("nas");
    let landing_source = source_gate_condition("nls");
    let facility_source = source_gate_condition("nfs");

    let city_ok = format!(
        "nc.id IS NOT NULL AND nc.active AND ncs.key IS NOT NULL AND {}",
        visible_clause("CITY", "nc.id")
    );
    let route_ok = format!(
        "nr.id IS NOT NULL AND nr.active AND nrs.key IS NOT NULL AND {}",
        visible_clause("ROUTE", "nr.id")
    );
    let ixp_ok = format!(
        "ni.id IS NOT NULL AND ni.active AND nis.key IS NOT NULL AND {}",
        visible_clause("IXP", "ni.id")
    );
    let asn_ok = format!(
        "na.id IS NOT NULL AND na.active AND nas.key IS NOT NULL AND {}",
        visible_clause("ASN", "na.id")
    );
    let landing_ok = format!(
        "nl.id IS NOT NULL AND nl.active AND nls.key IS NOT NULL AND {}",
        visible_clause("LANDING", "nl.id")
    );
    let facility_ok = format!(
        "nf.id IS NOT NULL AND nf.active AND nfs.key IS NOT NULL AND {}",
        visible_clause("FACILITY", "nf.id")
    );

    format!(
        "SELECT f.entity_type, \
                f.entity_key, \
                CASE f.entity_type \
                    WHEN 'STATION' THEN COALESCE(s.station_name, s.callsign, s.id::text) \
                    WHEN 'BTS_SITE' THEN b.site_key \
                    WHEN 'REPEATER' THEN COALESCE(r.callsign, r.name, r.id::text) \
                    WHEN 'NETWORK_CITY' THEN CASE WHEN {city_ok} THEN nc.name END \
                    WHEN 'NETWORK_ROUTE' THEN CASE WHEN {route_ok} THEN nr.name END \
                    WHEN 'NETWORK_IXP' THEN CASE WHEN {ixp_ok} THEN ni.name END \
                    WHEN 'NETWORK_ASN' THEN CASE WHEN {asn_ok} THEN na.name END \
                    WHEN 'NETWORK_LANDING' THEN CASE WHEN {landing_ok} THEN nl.name END \
                    WHEN 'NETWORK_FACILITY' THEN CASE WHEN {facility_ok} THEN nf.name END \
                END AS label, \
                CASE f.entity_type \
                    WHEN 'STATION' THEN s.location_name \
                    WHEN 'BTS_SITE' THEN b.operator_key \
                    WHEN 'REPEATER' THEN r.location_name \
                    WHEN 'NETWORK_CITY' THEN CASE WHEN {city_ok} THEN nc.country_code::text END \
                    WHEN 'NETWORK_ROUTE' THEN CASE WHEN {route_ok} THEN nr.route_type END \
                    WHEN 'NETWORK_IXP' THEN CASE WHEN {ixp_ok} THEN COALESCE(ni.city_name, ni.country_code::text) END \
                    WHEN 'NETWORK_ASN' THEN CASE WHEN {asn_ok} THEN 'AS' || na.asn::text END \
                    WHEN 'NETWORK_LANDING' THEN CASE WHEN {landing_ok} THEN COALESCE(nl.city_name, nl.country_code::text, nl.external_country_name) END \
                    WHEN 'NETWORK_FACILITY' THEN CASE WHEN {facility_ok} THEN COALESCE(nf.city_name, nf.country_code::text) END \
                END AS subtitle, \
                CASE f.entity_type \
                    WHEN 'STATION' THEN (s.id IS NOT NULL) \
                    WHEN 'BTS_SITE' THEN (b.site_key IS NOT NULL) \
                    WHEN 'REPEATER' THEN (r.id IS NOT NULL) \
                    WHEN 'NETWORK_CITY' THEN COALESCE({city_ok}, false) \
                    WHEN 'NETWORK_ROUTE' THEN COALESCE({route_ok}, false) \
                    WHEN 'NETWORK_IXP' THEN COALESCE({ixp_ok}, false) \
                    WHEN 'NETWORK_ASN' THEN COALESCE({asn_ok}, false) \
                    WHEN 'NETWORK_LANDING' THEN COALESCE({landing_ok}, false) \
                    WHEN 'NETWORK_FACILITY' THEN COALESCE({facility_ok}, false) \
                    ELSE false \
                END AS available, \
                f.created_at \
         FROM user_favorites f \
         LEFT JOIN stations s \
                ON f.entity_type = 'STATION' AND s.id::text = f.entity_key \
         LEFT JOIN bts_sites b \
                ON f.entity_type = 'BTS_SITE' AND b.site_key = f.entity_key \
         LEFT JOIN live_repeaters r \
                ON f.entity_type = 'REPEATER' AND r.id::text = f.entity_key \
         LEFT JOIN network_cities nc \
                ON f.entity_type = 'NETWORK_CITY' AND nc.id::text = f.entity_key \
         LEFT JOIN source_catalog ncs \
                ON ncs.key = nc.source_key AND {city_source} \
         LEFT JOIN network_routes nr \
                ON f.entity_type = 'NETWORK_ROUTE' AND nr.id::text = f.entity_key \
         LEFT JOIN source_catalog nrs \
                ON nrs.key = nr.source_key AND {route_source} \
         LEFT JOIN network_ixps ni \
                ON f.entity_type = 'NETWORK_IXP' AND ni.id::text = f.entity_key \
         LEFT JOIN source_catalog nis \
                ON nis.key = ni.source_key AND {ixp_source} \
         LEFT JOIN network_asns na \
                ON f.entity_type = 'NETWORK_ASN' AND na.id::text = f.entity_key \
         LEFT JOIN source_catalog nas \
                ON nas.key = na.source_key AND {asn_source} \
         LEFT JOIN network_landing_points nl \
                ON f.entity_type = 'NETWORK_LANDING' AND nl.id::text = f.entity_key \
         LEFT JOIN source_catalog nls \
                ON nls.key = nl.source_key AND {landing_source} \
         LEFT JOIN network_facilities nf \
                ON f.entity_type = 'NETWORK_FACILITY' AND nf.id::text = f.entity_key \
         LEFT JOIN source_catalog nfs \
                ON nfs.key = nf.source_key AND {facility_source}"
    )
}

fn network_favorite_exists_sql(entity_type: &str, table: &str) -> String {
    format!(
        "SELECT EXISTS (SELECT 1 FROM {table} e \
         JOIN source_catalog sc ON sc.key = e.source_key AND {} \
         WHERE e.id::text = $1 AND e.active AND {})",
        source_gate_condition("sc"),
        visible_clause(entity_type, "e.id")
    )
}

/// Lists the current user's favorites, optionally narrowed to one entity type.
pub async fn list_favorites(
    pool: &PgPool,
    user_id: Uuid,
    entity_type: Option<FavoriteEntityType>,
) -> Result<Vec<FavoriteItem>, ApiError> {
    let projection = favorite_projection();
    let rows = match entity_type {
        Some(entity_type) => {
            let sql = format!(
                "{projection} WHERE f.user_id = $1 AND f.entity_type = $2 \
                 ORDER BY f.created_at DESC, f.entity_type, f.entity_key"
            );
            sqlx::query_as::<_, FavoriteItem>(AssertSqlSafe(sql))
                .bind(user_id)
                .bind(entity_type.as_str())
                .fetch_all(pool)
                .await
        }
        None => {
            let sql = format!(
                "{projection} WHERE f.user_id = $1 \
                 ORDER BY f.created_at DESC, f.entity_type, f.entity_key"
            );
            sqlx::query_as::<_, FavoriteItem>(AssertSqlSafe(sql))
                .bind(user_id)
                .fetch_all(pool)
                .await
        }
    }
    .map_err(|error| {
        query_error(
            "favorites list",
            "favorites list failed",
            "favorites unavailable",
            error,
        )
    })?;

    Ok(rows)
}

/// Adds an idempotent favorite for a current entity.
///
/// Returns the resolved item plus `true` when a new row was created and
/// `false` when the favorite already existed. A missing entity returns
/// `404 favorite_entity_not_found` before the idempotency check, and reaching
/// the per-user cap returns `409 favorite_limit_reached`.
pub async fn add_favorite(
    pool: &PgPool,
    user_id: Uuid,
    entity_type: FavoriteEntityType,
    entity_key: &str,
) -> Result<(FavoriteItem, bool), ApiError> {
    let mut transaction = pool.begin().await.map_err(|error| {
        query_error(
            "favorite add begin",
            "favorite add begin failed",
            "favorites unavailable",
            error,
        )
    })?;

    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(user_id.to_string())
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "favorite add lock",
                "favorite add lock failed",
                "favorites unavailable",
                error,
            )
        })?;

    let exists_query = match entity_type {
        FavoriteEntityType::Station => {
            "SELECT EXISTS (SELECT 1 FROM stations WHERE id::text = $1)".to_string()
        }
        FavoriteEntityType::BtsSite => {
            "SELECT EXISTS (SELECT 1 FROM bts_sites WHERE site_key = $1)".to_string()
        }
        FavoriteEntityType::Repeater => {
            "SELECT EXISTS (SELECT 1 FROM live_repeaters WHERE id::text = $1)".to_string()
        }
        FavoriteEntityType::NetworkCity => network_favorite_exists_sql("CITY", "network_cities"),
        FavoriteEntityType::NetworkRoute => network_favorite_exists_sql("ROUTE", "network_routes"),
        FavoriteEntityType::NetworkIxp => network_favorite_exists_sql("IXP", "network_ixps"),
        FavoriteEntityType::NetworkAsn => network_favorite_exists_sql("ASN", "network_asns"),
        FavoriteEntityType::NetworkLanding => {
            network_favorite_exists_sql("LANDING", "network_landing_points")
        }
        FavoriteEntityType::NetworkFacility => {
            network_favorite_exists_sql("FACILITY", "network_facilities")
        }
    };

    let exists: bool = sqlx::query_scalar(AssertSqlSafe(exists_query))
        .bind(entity_key)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "favorite entity lookup",
                "favorite entity lookup failed",
                "favorites unavailable",
                error,
            )
        })?;

    if !exists {
        transaction.rollback().await.map_err(|error| {
            query_error(
                "favorite add rollback",
                "favorite add rollback failed",
                "favorites unavailable",
                error,
            )
        })?;
        return Err(ApiError::not_found_with_code(
            "favorite_entity_not_found",
            "favorite entity not found",
        ));
    }

    let already_exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (\
             SELECT 1 FROM user_favorites \
             WHERE user_id = $1 AND entity_type = $2 AND entity_key = $3\
         )",
    )
    .bind(user_id)
    .bind(entity_type.as_str())
    .bind(entity_key)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| {
        query_error(
            "favorite existence lookup",
            "favorite existence lookup failed",
            "favorites unavailable",
            error,
        )
    })?;

    let created = if already_exists {
        false
    } else {
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM user_favorites WHERE user_id = $1")
                .bind(user_id)
                .fetch_one(&mut *transaction)
                .await
                .map_err(|error| {
                    query_error(
                        "favorite add count",
                        "favorite add count failed",
                        "favorites unavailable",
                        error,
                    )
                })?;

        if count >= MAX_FAVORITES_PER_USER {
            transaction.rollback().await.map_err(|error| {
                query_error(
                    "favorite add rollback",
                    "favorite add rollback failed",
                    "favorites unavailable",
                    error,
                )
            })?;
            return Err(ApiError::conflict_with_code(
                "favorite_limit_reached",
                format!("favorite limit of {MAX_FAVORITES_PER_USER} reached"),
            ));
        }

        sqlx::query(
            "INSERT INTO user_favorites (user_id, entity_type, entity_key) \
             VALUES ($1, $2, $3)",
        )
        .bind(user_id)
        .bind(entity_type.as_str())
        .bind(entity_key)
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "favorite insert",
                "favorite insert failed",
                "favorites unavailable",
                error,
            )
        })?;

        true
    };

    // Project the favorite inside the same transaction so a concurrent DELETE
    // cannot remove it between commit and response construction.
    let fetch_sql = format!(
        "{} WHERE f.user_id = $1 AND f.entity_type = $2 AND f.entity_key = $3",
        favorite_projection()
    );
    let item = sqlx::query_as::<_, FavoriteItem>(AssertSqlSafe(fetch_sql))
        .bind(user_id)
        .bind(entity_type.as_str())
        .bind(entity_key)
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| {
            query_error(
                "favorite fetch",
                "favorite fetch failed",
                "favorites unavailable",
                error,
            )
        })?
        .ok_or_else(|| ApiError::internal("favorites unavailable"))?;

    transaction.commit().await.map_err(|error| {
        query_error(
            "favorite add commit",
            "favorite add commit failed",
            "favorites unavailable",
            error,
        )
    })?;

    Ok((item, created))
}

/// Removes one owned favorite. The delete is idempotent: a missing row is not
/// an error.
pub async fn remove_favorite(
    pool: &PgPool,
    user_id: Uuid,
    entity_type: FavoriteEntityType,
    entity_key: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "DELETE FROM user_favorites \
         WHERE user_id = $1 AND entity_type = $2 AND entity_key = $3",
    )
    .bind(user_id)
    .bind(entity_type.as_str())
    .bind(entity_key)
    .execute(pool)
    .await
    .map_err(|error| {
        query_error(
            "favorite delete",
            "favorite delete failed",
            "favorites unavailable",
            error,
        )
    })?;

    Ok(())
}
