//! Operational feature flags, cached snapshot, and access-mode middleware.
//!
//! The `feature_flags` table (migration 0058) has three allowlisted keys:
//! `maintenance_mode`, `read_only_mode`, and `experimental_map_layers`.
//! Reads flow through a per-`AppState` cache guarded by `RwLock` with a 5 s
//! TTL. `PATCH /api/v1/admin/flags/{key}` invalidates the local replica
//! immediately; other replicas observe the change within 5 seconds.
//!
//! Flag-load failures fail open to the all-disabled snapshot after logging the
//! error, so a database blip cannot lock users out or break the public login
//! page. The failure is cached for the same TTL window to avoid hammering an
//! unhealthy database on every request.
//!
//! [`feature_flag_middleware`] runs on the protected router after
//! `require_auth` and `require_csrf`, before handlers. Admins bypass both
//! modes. For regular users:
//!   * `maintenance_mode` blocks every protected path except the auth
//!     exceptions `/api/v1/auth/me`, `/api/v1/auth/logout`, and
//!     `/api/v1/auth/change-password` with 503 `maintenance_mode`.
//!   * `read_only_mode` blocks unsafe methods (`POST`/`PATCH`/`PUT`/`DELETE`)
//!     outside `/api/v1/auth/*` with 503 `read_only_mode`; reads and SSE stay
//!     available.
//!
//! Maintenance takes precedence when both modes are enabled.

use std::sync::Arc;
use std::sync::RwLock;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;

use crate::AppState;
use crate::error::ApiError;
use crate::models::{CurrentUser, FlagRow, PublicConfigResponse, PublicFeatures, Role};

pub const FLAG_MAINTENANCE_MODE: &str = "maintenance_mode";
pub const FLAG_READ_ONLY_MODE: &str = "read_only_mode";
pub const FLAG_EXPERIMENTAL_MAP_LAYERS: &str = "experimental_map_layers";

/// The only flag keys accepted by the admin API.
pub const KNOWN_FLAGS: [&str; 3] = [
    FLAG_MAINTENANCE_MODE,
    FLAG_READ_ONLY_MODE,
    FLAG_EXPERIMENTAL_MAP_LAYERS,
];

/// Per-replica snapshot cache lifetime. Other API replicas are at most this
/// stale after a PATCH on another replica.
pub const FLAG_CACHE_TTL: Duration = Duration::from_secs(5);

/// Whether `key` is one of the seeded, allowlisted flags.
pub fn is_known_flag(key: &str) -> bool {
    KNOWN_FLAGS.contains(&key)
}

/// Resolved boolean values used by the API and middleware.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FlagSnapshot {
    pub maintenance_mode: bool,
    pub read_only_mode: bool,
    pub experimental_map_layers: bool,
}

impl FlagSnapshot {
    pub fn into_public_config(self) -> PublicConfigResponse {
        PublicConfigResponse {
            maintenance_mode: self.maintenance_mode,
            read_only_mode: self.read_only_mode,
            features: PublicFeatures {
                experimental_map_layers: self.experimental_map_layers,
            },
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        }
    }
}

struct CacheEntry {
    snapshot: FlagSnapshot,
    fetched_at: DateTime<Utc>,
}

struct CacheState {
    entry: Option<CacheEntry>,
    generation: u64,
}

/// Per-instance flag cache wrapper stored in [`AppState`].
#[derive(Clone)]
pub struct FlagStore {
    state: Arc<RwLock<CacheState>>,
    refresh_lock: Arc<tokio::sync::Mutex<()>>,
    ttl: Duration,
}

impl Default for FlagStore {
    fn default() -> Self {
        Self::new()
    }
}

impl FlagStore {
    pub fn new() -> Self {
        Self::with_ttl(FLAG_CACHE_TTL)
    }

    /// Test/construction hook with an explicit cache TTL.
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            state: Arc::new(RwLock::new(CacheState {
                entry: None,
                generation: 0,
            })),
            refresh_lock: Arc::new(tokio::sync::Mutex::new(())),
            ttl,
        }
    }

    /// Whether the cached snapshot is still fresh at `now`. A clock rollback
    /// is treated as stale rather than pinning the cache indefinitely.
    #[cfg(test)]
    fn is_fresh_at(&self, now: DateTime<Utc>) -> bool {
        let Ok(state) = self.state.read() else {
            return false;
        };
        state.entry.as_ref().is_some_and(|entry| {
            now.signed_duration_since(entry.fetched_at)
                .to_std()
                .is_ok_and(|elapsed| elapsed < self.ttl)
        })
    }

    /// Cached snapshot if still within the TTL.
    pub fn cached_at(&self, now: DateTime<Utc>) -> Option<FlagSnapshot> {
        let state = self.state.read().ok()?;
        let entry = state.entry.as_ref()?;
        let elapsed = now.signed_duration_since(entry.fetched_at).to_std().ok()?;
        (elapsed < self.ttl).then_some(entry.snapshot)
    }

    /// Store a snapshot at `now` unless an invalidate or newer store happened
    /// in between. A successful write also advances the generation so an
    /// older in-flight load cannot overwrite this newer snapshot.
    pub fn store_at(&self, snapshot: FlagSnapshot, now: DateTime<Utc>, generation: u64) {
        if let Ok(mut state) = self.state.write()
            && state.generation == generation
        {
            state.entry = Some(CacheEntry {
                snapshot,
                fetched_at: now,
            });
            state.generation = state.generation.wrapping_add(1);
        }
    }

    /// Invalidate the local snapshot and bump the generation so an in-flight
    /// load cannot reinsert a stale snapshot after this call.
    pub fn invalidate(&self) {
        if let Ok(mut state) = self.state.write() {
            state.entry = None;
            state.generation = state.generation.wrapping_add(1);
        }
    }

    fn current_generation(&self) -> u64 {
        self.state.read().map(|state| state.generation).unwrap_or(0)
    }

    /// Return the current flags, refreshing from the database when the cache is
    /// stale. Database failures fail open to all-disabled defaults and are
    /// logged without sensitive data; the fallback is cached for the TTL too.
    pub async fn snapshot(&self, pool: &PgPool) -> FlagSnapshot {
        self.snapshot_with(|| load_snapshot(pool)).await
    }

    /// Cache-refresh seam: capture the generation before loading and the
    /// cache timestamp only after the load (or fallback) completes, so a slow
    /// database query does not immediately expire the freshly stored snapshot.
    /// Concurrent cold/expired loads are serialized so only one query runs
    /// and waiters reuse the fresh snapshot (or fail-open fallback) instead of
    /// racing to overwrite newer state.
    async fn snapshot_with<F, Fut>(&self, load: F) -> FlagSnapshot
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<FlagSnapshot, sqlx::Error>>,
    {
        let now = Utc::now();
        if let Some(snapshot) = self.cached_at(now) {
            return snapshot;
        }

        let _refresh_guard = self.refresh_lock.lock().await;
        let now = Utc::now();
        if let Some(snapshot) = self.cached_at(now) {
            return snapshot;
        }

        let generation = self.current_generation();
        let snapshot = match load().await {
            Ok(snapshot) => snapshot,
            Err(error) => {
                tracing::error!(
                    %error,
                    "feature flag load failed; falling back to disabled flags"
                );
                FlagSnapshot::default()
            }
        };
        let fetched_at = Utc::now();
        self.store_at(snapshot, fetched_at, generation);
        snapshot
    }
}

/// Load the known flag values from `feature_flags`. Missing rows default to
/// disabled; unknown keys are ignored.
pub async fn load_snapshot(pool: &PgPool) -> Result<FlagSnapshot, sqlx::Error> {
    let rows: Vec<(String, bool)> =
        sqlx::query_as("SELECT key, enabled FROM feature_flags WHERE key = ANY($1)")
            .bind(KNOWN_FLAGS.to_vec())
            .fetch_all(pool)
            .await?;

    let mut snapshot = FlagSnapshot::default();
    for (key, enabled) in rows {
        match key.as_str() {
            FLAG_MAINTENANCE_MODE => snapshot.maintenance_mode = enabled,
            FLAG_READ_ONLY_MODE => snapshot.read_only_mode = enabled,
            FLAG_EXPERIMENTAL_MAP_LAYERS => snapshot.experimental_map_layers = enabled,
            _ => {}
        }
    }
    Ok(snapshot)
}

/// List every allowlisted flag row (newest state) for the admin API, sorted by
/// key. Extra non-allowlisted rows are hidden from the admin surface.
pub async fn list_flags(pool: &PgPool) -> Result<Vec<FlagRow>, sqlx::Error> {
    sqlx::query_as::<_, FlagRow>(
        "SELECT f.key, f.enabled, f.description,
                u.username AS updated_by_username, f.updated_at
         FROM feature_flags f
         LEFT JOIN users u ON u.id = f.updated_by
         WHERE f.key = ANY($1)
         ORDER BY f.key ASC",
    )
    .bind(KNOWN_FLAGS.to_vec())
    .fetch_all(pool)
    .await
}

/// Update one flag and return the joined row, or `None` when the row is gone.
pub async fn update_flag(
    pool: &PgPool,
    key: &str,
    enabled: bool,
    actor_id: uuid::Uuid,
) -> Result<Option<FlagRow>, sqlx::Error> {
    sqlx::query_as::<_, FlagRow>(
        "WITH updated AS (
             UPDATE feature_flags
             SET enabled = $2, updated_by = $3
             WHERE key = $1
             RETURNING key, enabled, description, updated_by, updated_at
         )
         SELECT u.key, u.enabled, u.description,
                usr.username AS updated_by_username, u.updated_at
         FROM updated u
         LEFT JOIN users usr ON usr.id = u.updated_by",
    )
    .bind(key)
    .bind(enabled)
    .bind(actor_id)
    .fetch_optional(pool)
    .await
}

/// Exact auth paths that stay available to regular users during maintenance.
pub fn is_maintenance_exempt_path(path: &str) -> bool {
    matches!(
        path,
        "/api/v1/auth/me" | "/api/v1/auth/logout" | "/api/v1/auth/change-password"
    )
}

/// Auth routes excluded from read-only mutation blocking.
pub fn is_auth_path(path: &str) -> bool {
    path == "/api/v1/auth" || path.starts_with("/api/v1/auth/")
}

/// Unsafe HTTP methods that read-only mode blocks for non-admins.
pub fn is_unsafe_method(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PATCH | Method::PUT | Method::DELETE
    )
}

/// Pure access-mode decision used by the middleware and unit tests.
pub fn block_reason(
    flags: FlagSnapshot,
    role: Role,
    method: &Method,
    path: &str,
) -> Option<(&'static str, &'static str)> {
    if role == Role::Admin {
        return None;
    }

    if flags.maintenance_mode && !is_maintenance_exempt_path(path) {
        return Some(("maintenance_mode", "service is under maintenance"));
    }

    if flags.read_only_mode && is_unsafe_method(method) && !is_auth_path(path) {
        return Some(("read_only_mode", "service is in read-only mode"));
    }

    None
}

/// Enforce maintenance/read-only modes on the protected router.
///
/// Runs after `require_auth` and `require_csrf`: unauthenticated requests are
/// still 401 and a missing CSRF on a mutation is still 403 before a 503 mode
/// response. Admins bypass both modes; auth routes are skipped before reading
/// flags so users can always inspect their session or log out.
pub async fn feature_flag_middleware(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(user) = request.extensions().get::<CurrentUser>().cloned() else {
        return next.run(request).await;
    };

    if user.role == Role::Admin {
        return next.run(request).await;
    }

    let path = request.uri().path().to_string();
    let method = request.method().clone();

    // Both modes exempt the auth session routes; skip the flag lookup so
    // /auth/me, logout, and change-password never depend on the flags cache.
    if is_maintenance_exempt_path(&path) && is_auth_path(&path) {
        return next.run(request).await;
    }

    let flags = state.flags.snapshot(&state.db).await;
    if let Some((code, message)) = block_reason(flags, user.role, &method, &path) {
        // Expected operational blocks are not server failures; keep the 503
        // envelope/codes without flooding error logs on every request.
        return ApiError::service_unavailable_with_code(code, message)
            .into_response_without_error_log();
    }

    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn snapshot(maintenance_mode: bool, read_only_mode: bool) -> FlagSnapshot {
        FlagSnapshot {
            maintenance_mode,
            read_only_mode,
            experimental_map_layers: false,
        }
    }

    #[test]
    fn allowlist_contains_exactly_the_three_seeded_flags() {
        assert_eq!(
            KNOWN_FLAGS,
            [
                "maintenance_mode",
                "read_only_mode",
                "experimental_map_layers"
            ]
        );
        for key in KNOWN_FLAGS {
            assert!(is_known_flag(key));
        }
        for unknown in ["unknown", "Maintenance_mode", "", "maintenance-mode"] {
            assert!(!is_known_flag(unknown));
        }
    }

    #[test]
    fn default_snapshot_disables_all_modes() {
        let snapshot = FlagSnapshot::default();
        assert!(!snapshot.maintenance_mode);
        assert!(!snapshot.read_only_mode);
        assert!(!snapshot.experimental_map_layers);
    }

    #[test]
    fn cache_ttl_is_five_seconds_with_injected_clock_and_fails_closed_on_rollback() {
        assert_eq!(FLAG_CACHE_TTL, Duration::from_secs(5));
        let store = FlagStore::new();
        let start = Utc.with_ymd_and_hms(2026, 12, 18, 12, 0, 0).unwrap();
        assert_eq!(store.cached_at(start), None);
        assert!(!store.is_fresh_at(start));

        store.store_at(snapshot(true, false), start, store.current_generation());
        assert_eq!(store.cached_at(start), Some(snapshot(true, false)));
        assert_eq!(
            store.cached_at(start + chrono::Duration::milliseconds(4_999)),
            Some(snapshot(true, false))
        );
        assert_eq!(store.cached_at(start + chrono::Duration::seconds(5)), None);
        assert!(!store.is_fresh_at(start + chrono::Duration::seconds(5)));

        // Clock rollback is stale, not indefinitely fresh.
        assert_eq!(store.cached_at(start - chrono::Duration::seconds(1)), None);
        assert!(!store.is_fresh_at(start - chrono::Duration::seconds(1)));
    }

    #[tokio::test]
    async fn snapshot_captures_cache_timestamp_after_slow_load() {
        let store = FlagStore::new();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let task_store = store.clone();
        let load = tokio::spawn(async move {
            task_store
                .snapshot_with(|| async move {
                    let _ = started_tx.send(());
                    let _ = release_rx.await;
                    Ok(snapshot(true, false))
                })
                .await
        });
        started_rx.await.expect("slow load started");
        let before_completion = Utc::now();
        tokio::time::sleep(Duration::from_millis(10)).await;
        release_tx.send(()).expect("release slow load");
        assert_eq!(load.await.expect("load task"), snapshot(true, false));

        let fetched_at = store
            .state
            .read()
            .expect("cache state")
            .entry
            .as_ref()
            .expect("cached entry")
            .fetched_at;
        assert!(
            fetched_at >= before_completion,
            "cache timestamp must be captured after the load completes: {fetched_at} < {before_completion}"
        );
        assert_eq!(store.cached_at(Utc::now()), Some(snapshot(true, false)));
    }

    #[tokio::test]
    async fn slow_load_does_not_resurrect_after_invalidate() {
        let store = FlagStore::new();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let task_store = store.clone();
        let load = tokio::spawn(async move {
            task_store
                .snapshot_with(|| async move {
                    let _ = started_tx.send(());
                    let _ = release_rx.await;
                    Ok(snapshot(true, false))
                })
                .await
        });
        started_rx.await.expect("slow load started");
        store.invalidate();
        release_tx.send(()).expect("release slow load");
        assert_eq!(load.await.expect("load task"), snapshot(true, false));
        assert_eq!(
            store.cached_at(Utc::now()),
            None,
            "generation guard must drop an in-flight load that crossed invalidation"
        );
    }

    #[tokio::test]
    async fn concurrent_cold_loads_coalesce_and_reuse_the_fresh_snapshot() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let store = FlagStore::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();

        let first_store = store.clone();
        let first_calls = Arc::clone(&calls);
        let first = tokio::spawn(async move {
            first_store
                .snapshot_with(|| async move {
                    first_calls.fetch_add(1, Ordering::SeqCst);
                    let _ = started_tx.send(());
                    let _ = release_rx.await;
                    Ok(snapshot(true, false))
                })
                .await
        });
        started_rx.await.expect("first cold load started");

        let second_store = store.clone();
        let second_calls = Arc::clone(&calls);
        let second = tokio::spawn(async move {
            second_store
                .snapshot_with(|| async move {
                    second_calls.fetch_add(1, Ordering::SeqCst);
                    Ok(snapshot(false, true))
                })
                .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "second cold caller must wait for the in-flight load"
        );
        assert!(
            !second.is_finished(),
            "waiting caller must not return before the load completes"
        );

        release_tx.send(()).expect("release first cold load");
        assert_eq!(first.await.expect("first load"), snapshot(true, false));
        assert_eq!(
            second.await.expect("second load"),
            snapshot(true, false),
            "waiter must reuse the freshly cached snapshot"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "coalesced waiters must not run a second load"
        );
    }

    #[tokio::test]
    async fn slow_fallback_load_cannot_overwrite_a_newer_snapshot() {
        let store = FlagStore::new();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel();
        let task_store = store.clone();
        let load = tokio::spawn(async move {
            task_store
                .snapshot_with(|| async move {
                    let _ = started_tx.send(());
                    let _ = release_rx.await;
                    Err(sqlx::Error::RowNotFound)
                })
                .await
        });
        started_rx.await.expect("slow fallback load started");

        let newer = Utc::now();
        store.store_at(snapshot(false, true), newer, store.current_generation());
        release_tx.send(()).expect("release slow fallback load");
        assert_eq!(
            load.await.expect("fallback load task"),
            FlagSnapshot::default()
        );
        assert_eq!(
            store.cached_at(newer),
            Some(snapshot(false, true)),
            "older fallback load must not overwrite a newer stored snapshot"
        );
    }

    #[test]
    fn invalidate_clears_cache_and_prevents_stale_inflight_store() {
        let store = FlagStore::new();
        let now = Utc.with_ymd_and_hms(2026, 12, 18, 12, 0, 0).unwrap();
        let generation_before = store.current_generation();
        store.store_at(snapshot(true, false), now, generation_before);
        assert!(store.cached_at(now).is_some());

        store.invalidate();
        assert_eq!(store.cached_at(now), None);

        // A slow load that captured the old generation must not repopulate stale data.
        store.store_at(snapshot(true, false), now, generation_before);
        assert_eq!(store.cached_at(now), None);

        let fresh_generation = store.current_generation();
        store.store_at(snapshot(false, true), now, fresh_generation);
        assert_eq!(store.cached_at(now), Some(snapshot(false, true)));
    }

    #[test]
    fn middleware_blocking_matrix_covers_roles_exceptions_and_methods() {
        let both = snapshot(true, true);
        let maintenance = snapshot(true, false);
        let read_only = snapshot(false, true);
        let off = FlagSnapshot::default();

        // Admin bypasses both modes everywhere.
        for flags in [both, maintenance, read_only] {
            for path in ["/api/v1/me/preferences", "/api/v1/admin/flags"] {
                for method in [Method::GET, Method::POST, Method::PATCH, Method::DELETE] {
                    assert_eq!(block_reason(flags, Role::Admin, &method, path), None);
                }
            }
        }

        // Maintenance blocks regular user reads, writes, and SSE except auth exceptions.
        for method in [Method::GET, Method::POST, Method::PATCH, Method::DELETE] {
            assert_eq!(
                block_reason(maintenance, Role::User, &method, "/api/v1/me/preferences"),
                Some(("maintenance_mode", "service is under maintenance"))
            );
            assert_eq!(
                block_reason(maintenance, Role::User, &method, "/api/v1/events/stream"),
                Some(("maintenance_mode", "service is under maintenance"))
            );
        }
        for path in [
            "/api/v1/auth/me",
            "/api/v1/auth/logout",
            "/api/v1/auth/change-password",
        ] {
            assert_eq!(
                block_reason(maintenance, Role::User, &Method::POST, path),
                None,
                "{path} stays available during maintenance"
            );
        }

        // Read-only allows safe methods and auth routes; blocks unsafe mutations.
        for path in [
            "/api/v1/auth/me",
            "/api/v1/auth/logout",
            "/api/v1/auth/change-password",
        ] {
            assert_eq!(
                block_reason(read_only, Role::User, &Method::POST, path),
                None,
                "{path} is exempt from read-only mode"
            );
        }
        for method in [Method::GET, Method::HEAD, Method::OPTIONS] {
            assert_eq!(
                block_reason(read_only, Role::User, &method, "/api/v1/me/preferences"),
                None
            );
        }
        for method in [Method::POST, Method::PATCH, Method::PUT, Method::DELETE] {
            assert_eq!(
                block_reason(read_only, Role::User, &method, "/api/v1/me/preferences"),
                Some(("read_only_mode", "service is in read-only mode"))
            );
        }

        // Maintenance takes precedence when both flags are on.
        assert_eq!(
            block_reason(both, Role::User, &Method::PATCH, "/api/v1/me/preferences"),
            Some(("maintenance_mode", "service is under maintenance"))
        );
        assert_eq!(
            block_reason(off, Role::User, &Method::PATCH, "/api/v1/me/preferences"),
            None
        );

        // Path helper boundaries.
        assert!(is_maintenance_exempt_path("/api/v1/auth/me"));
        assert!(!is_maintenance_exempt_path("/api/v1/auth/me/extra"));
        assert!(!is_maintenance_exempt_path("/api/v1/me/preferences"));
        assert!(is_auth_path("/api/v1/auth/login"));
        assert!(!is_auth_path("/api/v1/authz"));
    }
}
