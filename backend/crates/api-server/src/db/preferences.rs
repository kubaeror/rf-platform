//! Per-user notification and map/measurement preferences.
//!
//! `user_preferences` has one row per user. `GET` never writes: a missing row
//! returns synthetic defaults with `updated_at = now()`. `PATCH` validates and
//! upserts in one statement; the `user_preferences_set_updated_at` trigger
//! advances `updated_at` on conflict updates.

use chrono::Utc;
use sqlx::PgPool;
use uuid::Uuid;

use super::query_error;
use crate::error::ApiError;
use crate::models::UserPreferences;

/// Validated partial changes applied by [`update_preferences`].
#[derive(Debug, Clone, Default)]
pub struct PreferencesChanges {
    pub toast_enabled: Option<bool>,
    pub sound_enabled: Option<bool>,
    /// `Some(None)` explicitly clears `default_map_query`; `None` leaves it.
    pub default_map_query: Option<Option<String>>,
    pub frequency_unit: Option<String>,
    pub distance_unit: Option<String>,
}

impl PreferencesChanges {
    pub fn is_empty(&self) -> bool {
        self.toast_enabled.is_none()
            && self.sound_enabled.is_none()
            && self.default_map_query.is_none()
            && self.frequency_unit.is_none()
            && self.distance_unit.is_none()
    }
}

const PREFERENCES_SELECT: &str = "\
    SELECT toast_enabled, sound_enabled, default_map_query, frequency_unit, \
           distance_unit, updated_at \
    FROM user_preferences WHERE user_id = $1";

const PREFERENCES_UPSERT: &str = "\
    INSERT INTO user_preferences \
        (user_id, toast_enabled, sound_enabled, default_map_query, \
         frequency_unit, distance_unit) \
    VALUES ( \
        $1, \
        COALESCE($2::boolean, true), \
        COALESCE($3::boolean, false), \
        $4::text, \
        COALESCE($5::varchar(10), 'auto'), \
        COALESCE($6::varchar(5), 'km') \
    ) \
    ON CONFLICT (user_id) DO UPDATE SET \
        toast_enabled = CASE WHEN $7::boolean THEN $2::boolean \
                             ELSE user_preferences.toast_enabled END, \
        sound_enabled = CASE WHEN $8::boolean THEN $3::boolean \
                             ELSE user_preferences.sound_enabled END, \
        default_map_query = CASE WHEN $9::boolean THEN $4::text \
                                 ELSE user_preferences.default_map_query END, \
        frequency_unit = CASE WHEN $10::boolean THEN $5::varchar(10) \
                              ELSE user_preferences.frequency_unit END, \
        distance_unit = CASE WHEN $11::boolean THEN $6::varchar(5) \
                             ELSE user_preferences.distance_unit END \
    RETURNING toast_enabled, sound_enabled, default_map_query, frequency_unit, \
              distance_unit, updated_at";

/// Synthetic defaults returned when the user has no preferences row. No row is
/// written by GET. Documented defaults: toast on, sound off, no map query,
/// auto frequency unit, km distance unit. `updated_at` is the response time.
pub fn default_preferences() -> UserPreferences {
    UserPreferences {
        toast_enabled: true,
        sound_enabled: false,
        default_map_query: None,
        frequency_unit: "auto".to_string(),
        distance_unit: "km".to_string(),
        updated_at: Utc::now(),
    }
}

/// Fetch the current user's preferences, or defaults without writing if the
/// user has no row yet.
pub async fn get_preferences(pool: &PgPool, user_id: Uuid) -> Result<UserPreferences, ApiError> {
    let row = sqlx::query_as::<_, UserPreferences>(PREFERENCES_SELECT)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|error| {
            query_error(
                "preferences get",
                "preferences get failed",
                "preferences unavailable",
                error,
            )
        })?;

    Ok(row.unwrap_or_else(default_preferences))
}

/// Upsert validated partial preferences and return the full row.
pub async fn update_preferences(
    pool: &PgPool,
    user_id: Uuid,
    changes: &PreferencesChanges,
) -> Result<UserPreferences, ApiError> {
    let default_map_query: Option<&str> = changes
        .default_map_query
        .as_ref()
        .and_then(|value| value.as_deref());

    sqlx::query_as::<_, UserPreferences>(PREFERENCES_UPSERT)
        .bind(user_id)
        .bind(changes.toast_enabled)
        .bind(changes.sound_enabled)
        .bind(default_map_query)
        .bind(changes.frequency_unit.as_deref())
        .bind(changes.distance_unit.as_deref())
        .bind(changes.toast_enabled.is_some())
        .bind(changes.sound_enabled.is_some())
        .bind(changes.default_map_query.is_some())
        .bind(changes.frequency_unit.is_some())
        .bind(changes.distance_unit.is_some())
        .fetch_one(pool)
        .await
        .map_err(|error| {
            query_error(
                "preferences update",
                "preferences update failed",
                "preferences unavailable",
                error,
            )
        })
}
