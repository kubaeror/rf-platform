//! Admin writes for the derived BTS layer.
//!
//! The first surface is the MNC -> operator alias map used by the matcher
//! before its built-in Polish MNC constants. `rf_api` owns the CRUD; the
//! matcher role has SELECT only. These queries never touch raw
//! `network_sites`/`cell_sites` rows.
//!
//! `DELETE` is a hard delete by contract: the primary key is the operator
//! identity `(mcc, mnc)`, and the next rebuild immediately falls back to the
//! built-in map. Inactive rows are kept for admins to re-enable.

use sqlx::postgres::Postgres;
use sqlx::{PgPool, QueryBuilder};

use super::query_error;
use crate::error::ApiError;
use crate::models::BtsOperatorAlias;

/// The only operator keys the matcher knows. `unknown` is deliberately absent:
/// an alias must never turn an unknown MNC into an automatic match.
pub const OPERATOR_KEYS: [&str; 4] = ["plus", "t-mobile", "orange", "play"];

const ALIAS_COLUMNS: &str = "mcc, mnc, operator_key, operator_name, source_key, \
     is_active, created_by, created_at, updated_at";

/// A validated create/upsert payload.
pub struct NewOperatorAlias {
    pub mcc: i16,
    pub mnc: i16,
    pub operator_key: String,
    pub operator_name: Option<String>,
    pub is_active: bool,
    pub created_by: Option<uuid::Uuid>,
}

/// A partial update. `None` leaves a field unchanged; a nested `None` clears
/// the nullable operator name.
#[derive(Default)]
pub struct OperatorAliasChanges {
    pub operator_key: Option<String>,
    pub operator_name: Option<Option<String>>,
    pub is_active: Option<bool>,
}

impl OperatorAliasChanges {
    pub fn is_empty(&self) -> bool {
        self.operator_key.is_none() && self.operator_name.is_none() && self.is_active.is_none()
    }
}

/// Every alias, active or inactive, ordered by the `(mcc, mnc)` identity.
pub async fn list_operator_aliases(pool: &PgPool) -> Result<Vec<BtsOperatorAlias>, ApiError> {
    sqlx::query_as::<_, BtsOperatorAlias>(
        "SELECT mcc, mnc, operator_key, operator_name, source_key, is_active,
                created_by, created_at, updated_at
           FROM bts_operator_mnc_aliases
          ORDER BY mcc, mnc",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts operator alias list",
            "BTS operator alias list failed",
            "nie udało się pobrać aliasów MNC",
            error,
        )
    })
}

/// Create a new alias or replace the existing `(mcc, mnc)` row.
///
/// Upsert is intentional: the primary key is the operator identity, and an
/// admin correcting a mapping should not have to delete the old row first.
pub async fn upsert_operator_alias(
    pool: &PgPool,
    alias: &NewOperatorAlias,
) -> Result<BtsOperatorAlias, ApiError> {
    sqlx::query_as::<_, BtsOperatorAlias>(
        "INSERT INTO bts_operator_mnc_aliases
             (mcc, mnc, operator_key, operator_name, source_key, is_active,
              created_by)
         VALUES ($1, $2, $3, $4, 'ADMIN', $5, $6)
         ON CONFLICT (mcc, mnc) DO UPDATE SET
             operator_key = EXCLUDED.operator_key,
             operator_name = EXCLUDED.operator_name,
             source_key = 'ADMIN',
             is_active = EXCLUDED.is_active,
             updated_at = now()
         RETURNING mcc, mnc, operator_key, operator_name, source_key, is_active,
                   created_by, created_at, updated_at",
    )
    .bind(alias.mcc)
    .bind(alias.mnc)
    .bind(&alias.operator_key)
    .bind(alias.operator_name.as_deref())
    .bind(alias.is_active)
    .bind(alias.created_by)
    .fetch_one(pool)
    .await
    .map_err(|error| {
        query_error(
            "admin bts operator alias upsert",
            "BTS operator alias upsert failed",
            "nie udało się zapisać aliasu MNC",
            error,
        )
    })
}

/// Apply a partial update and return the refreshed alias.
pub async fn update_operator_alias(
    pool: &PgPool,
    mcc: i16,
    mnc: i16,
    changes: &OperatorAliasChanges,
) -> Result<Option<BtsOperatorAlias>, ApiError> {
    let mut query = QueryBuilder::<Postgres>::new("UPDATE bts_operator_mnc_aliases SET ");
    let mut comma = false;

    if let Some(operator_key) = changes.operator_key.as_deref() {
        if comma {
            query.push(", ");
        }
        query.push("operator_key = ");
        query.push_bind(operator_key);
        comma = true;
    }

    if let Some(operator_name) = changes.operator_name.as_ref().map(Option::as_deref) {
        if comma {
            query.push(", ");
        }
        query.push("operator_name = ");
        match operator_name {
            Some(value) => {
                query.push_bind(value);
            }
            None => {
                query.push("NULL");
            }
        }
        comma = true;
    }

    if let Some(is_active) = changes.is_active {
        if comma {
            query.push(", ");
        }
        query.push("is_active = ");
        query.push_bind(is_active);
        comma = true;
    }

    if comma {
        query.push(", ");
    }
    query.push("updated_at = now()");
    query.push(" WHERE mcc = ");
    query.push_bind(mcc);
    query.push(" AND mnc = ");
    query.push_bind(mnc);
    query.push(" RETURNING ");
    query.push(ALIAS_COLUMNS);

    query
        .build_query_as::<BtsOperatorAlias>()
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "admin bts operator alias update",
                "BTS operator alias update failed",
                "nie udało się zapisać aliasu MNC",
                error,
            )
        })
}

/// Hard-delete one alias. Returns `false` when it does not exist.
pub async fn delete_operator_alias(pool: &PgPool, mcc: i16, mnc: i16) -> Result<bool, ApiError> {
    let deleted = sqlx::query("DELETE FROM bts_operator_mnc_aliases WHERE mcc = $1 AND mnc = $2")
        .bind(mcc)
        .bind(mnc)
        .execute(pool)
        .await
        .map_err(|error| {
            query_error(
                "admin bts operator alias delete",
                "BTS operator alias delete failed",
                "nie udało się usunąć aliasu MNC",
                error,
            )
        })?
        .rows_affected();

    Ok(deleted > 0)
}
