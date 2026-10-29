# Step 6b — Watchdogs Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let each authenticated user create watchdogs over an area, TERYT code, or frequency range; match station/channel/repeater changes; deliver Discord/Telegram alerts through a deduped outbox; and send health notifications when the API or a worker stops reporting.

**Architecture:** A migration extends `watchdogs` and adds `alert_events` plus `alert_scan_state`. The API owns CRUD, validation, ownership, and a test-alert queue. The `watchdog-bot` binary runs a matcher, a delivery dispatcher, a health monitor, and retention. The frontend adds a `/watchdogs` page and deep links from alert messages.

**Tech Stack:** Rust 1.99.1, Axum 0.8.9, SQLx 0.9.0, PostgreSQL 18 + PostGIS 3.6, reqwest, Tokio; React 19, TypeScript 5.9, TanStack Query, Vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-10-29-step6-live-watchdog-design.md`

**Depends on:** Step 6a (`live_repeaters`, `live_repeater_history`, `worker_heartbeats`, live API, Live panel). Complete 6a before starting 6b.

## Global Constraints

- All watchdog routes require auth; admin routes require the `admin` role; unsafe methods require CSRF.
- JSON responses are `no-store`. `target_endpoint` is returned only to the owner; other admins see a mask. It is never logged.
- Discord targets are `https://discord.com/api/webhooks/...` or `https://discordapp.com/api/webhooks/...`. Telegram targets are a numeric chat id or `@channel`. WebPush is rejected with 422 in 6b.
- All specified watchdog filters are ANDed. TERYT matches UKE stations/channels only; live repeaters have no TERYT.
- Alerts are emitted only for meaningful changes. A migration seeds `alert_scan_state` to the current max id so the first run does not replay history.
- Channel expiry caused by a station expiry (same `snapshot_date`) is suppressed; independent channel expiry still alerts.
- Retry schedule: 1 min, 5 min, 15 min, 1 h, 6 h; after 5 attempts mark `FAILED`. Dedupe key `(watchdog_id, dedupe_key)` is unique.
- Health alerts fire on state transitions only; a quiet SondeHub stream must not look stale because keepalive updates `last_success_at`.
- All new UI copy is Polish. Keep the existing performance budgets and manual-deploy model.
- No new frontend dependency is required.

## Review Focus

1. **Deploy-time alert flood.** The first matcher run must not replay every historical station/channel/repeater row, and a pre-existing channel/repeater must not be labeled NEW on its next change. Pinned by `scan_state_seed_skips_history` and `channel_new_requires_no_earlier_row`.
2. **Expiry noise.** Expiring a station must produce one `STATION_EXPIRED`, not one `CHANNEL_EXPIRED` per channel; an independently expired channel still alerts. Pinned by `station_expiry_suppresses_channel_expiry_flood`.
3. **Duplicate or lost delivery.** A retried event must not send twice, a 429 must reschedule, and a 4xx must not retry forever. Pinned by `dispatcher_dedupes_and_retries_safely` and `dispatcher_honors_retry_after`.
4. **Secret leakage.** `target_endpoint` must never appear in another admin's response or in logs. Pinned by `admin_watchdog_list_masks_other_users_endpoints`.
5. **Health false positives.** A connected-but-quiet SondeHub stream must stay healthy; only a real transition sends an admin alert. Pinned by `quiet_sondehub_heartbeat_stays_healthy` and `health_alert_sends_only_on_transition`.

---

## File Structure

```
backend/migrations/0009_watchdogs.sql
backend/crates/watchdog-bot/
  Cargo.toml
  src/main.rs
  src/lib.rs
  src/cli.rs
  src/config.rs
  src/matcher.rs
  src/db.rs
  src/delivery.rs
  src/dispatcher.rs
  src/health.rs
  src/maintenance.rs
backend/crates/api-server/src/db/watchdogs.rs
backend/crates/api-server/src/routes/watchdogs.rs
backend/crates/api-server/src/routes/admin_alerts.rs
backend/crates/api-server/tests/watchdogs.rs
backend/Dockerfile.watchdog
frontend/src/features/watchdogs/
  useWatchdogs.tsx
  WatchdogsPage.tsx
  WatchdogDialog.tsx
  WatchdogEvents.tsx
  watchdogs.test.tsx
frontend/src/features/time/useDeepLink.ts
frontend/src/routes/WatchdogsPage.tsx
frontend/src/routes/AdminAlertEventsPage.tsx
frontend/src/features/admin/alerts/
  useAlertEvents.tsx
  AlertEventsPage.tsx
  alerts.test.tsx
frontend/e2e/watchdogs.spec.ts
```

Modified: `backend/crates/api-server/src/{lib.rs,models.rs,routes/mod.rs,db/mod.rs}`, `frontend/src/{App.tsx,features/shell/{UserMenu.tsx,AppShell.tsx},features/map/MapView.tsx,features/live/LivePanel.tsx,features/stations/StationPanel.tsx,stores/ui.ts}`, `Makefile`, `.github/workflows/ci.yml`, `.env.example`, `README.md`, `deploy/coolify.md`, `scripts/check-docs.sh`, `scripts/frontend-e2e.sh`.

---

### Task 1: Watchdog schema

**Files:**
- Create: `backend/migrations/0009_watchdogs.sql`
- Modify: `scripts/check-schema.sql`
- Test: `scripts/check-schema.sql`

**Interfaces:**
- Extends `watchdogs` with `user_id`, `name`, `event_types`, `last_fired_at`.
- Produces `alert_events` and `alert_scan_state`.

- [ ] **Step 1: Write the migration**

Alter `watchdogs` exactly as the design says:

```sql
ALTER TABLE watchdogs
    ADD COLUMN user_id uuid REFERENCES users (id) ON DELETE CASCADE,
    ADD COLUMN name varchar(100) NOT NULL DEFAULT 'Watchdog',
    ADD COLUMN event_types text[] NOT NULL DEFAULT ARRAY[
        'STATION_NEW','STATION_CHANGED','STATION_EXPIRED',
        'CHANNEL_NEW','CHANNEL_CHANGED','CHANNEL_EXPIRED',
        'REPEATER_NEW','REPEATER_CHANGED','REPEATER_STATUS'
    ],
    ADD COLUMN last_fired_at timestamptz;
CREATE INDEX watchdogs_user_idx ON watchdogs (user_id);
```

Create `alert_events` with the design's columns, `alert_events_status_chk`, `alert_events_entity_chk`, `alert_events_dedupe_uq UNIQUE (watchdog_id, dedupe_key)`, the partial pending index, and the user/watchdog indexes. Create `alert_scan_state` and seed it with the current max id from each stream:

```sql
INSERT INTO alert_scan_state (stream, last_id)
SELECT 'station_history', COALESCE(MAX(id), 0) FROM station_history
UNION ALL
SELECT 'station_channel_state_history', COALESCE(MAX(id), 0) FROM station_channel_state_history
UNION ALL
SELECT 'live_repeater_history', COALESCE(MAX(id), 0) FROM live_repeater_history;
```

- [ ] **Step 2: Apply the migration twice**

```bash
cd backend && sqlx migrate run && sqlx migrate run
```

Expected: applied once; second run no-op.

- [ ] **Step 3: Extend and run the schema check**

Add assertions for the new columns, constraints, indexes, and the seeded `alert_scan_state` rows. Run:

```bash
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f scripts/check-schema.sql
```

Expected: `schema checks passed`.

- [ ] **Step 4: Commit**

```bash
git add backend/migrations/0009_watchdogs.sql scripts/check-schema.sql
git commit -m "feat: add watchdog alert schema"
```

---

### Task 2: Watchdog API

**Files:**
- Create: `backend/crates/api-server/src/db/watchdogs.rs`
- Create: `backend/crates/api-server/src/routes/watchdogs.rs`
- Modify: `backend/crates/api-server/src/{lib.rs,models.rs,routes/mod.rs,db/mod.rs}`
- Test: `backend/crates/api-server/tests/watchdogs.rs`

**Interfaces:**
- Produces `WatchdogSummary { id, name, channel_type, target_endpoint: Option<String>, target_masked: bool, center: Option<GeoPoint>, radius_meters: Option<i32>, teryt_code: Option<String>, freq_min_hz: Option<i64>, freq_max_hz: Option<i64>, event_types: Vec<String>, is_active: bool, last_fired_at: Option<DateTime<Utc>>, created_at, updated_at }`.
- Produces `WatchdogCreateRequest`, `WatchdogUpdateRequest`, `AlertEventSummary { id, watchdog_id, event_type, entity_type, entity_id, title, body, status, attempts, sent_at, error, created_at }`, `WatchdogQuery`, `AlertEventQuery`.
- Produces routes `GET/POST /api/v1/watchdogs`, `PATCH/DELETE /api/v1/watchdogs/{id}`, `POST /api/v1/watchdogs/{id}/test`, `GET /api/v1/watchdogs/{id}/events`, `GET /api/v1/watchdogs/events`.

- [ ] **Step 1: Write the failing API tests**

Add `tests/watchdogs.rs` with the existing `common` helpers. Tests:

```rust
watchdog_routes_require_auth
create_list_update_delete_watchdog
watchdog_requires_at_least_one_target_filter
watchdog_rejects_webpush
watchdog_rejects_invalid_discord_and_telegram_targets
user_cannot_read_or_modify_another_users_watchdog
admin_watchdog_list_masks_other_users_endpoints
watchdog_events_are_owner_scoped
test_alert_queues_one_pending_event
test_alert_is_rate_limited
watchdog_limit_is_twenty
```

Run with the local DB. Expected: FAIL because the routes do not exist.

- [ ] **Step 2: Implement validation and CRUD**

Use `CurrentUser` from request extensions. `GET /api/v1/watchdogs` returns the caller's watchdogs; an admin may pass `?all=true` to list every watchdog. Validation rules from the design: name 1–100; `channel_type` only `DISCORD_WEBHOOK`/`TELEGRAM` (WebPush → 422); Discord URL regex; Telegram numeric/`@channel`; at least one of center/teryt/freq_min; radius 100–500,000; TERYT 2–7 digits; frequencies positive and ordered; event types a subset of the nine known types; max 20 watchdogs per user. Use the existing Redis pool for the test-alert rate limit (1/minute/watchdog).

`target_endpoint` is returned only to the owner; for an admin viewing another user's watchdog, return `None` and a `target_masked: true` flag (add this field to `WatchdogSummary`). Never log it.

- [ ] **Step 3: Implement the test-alert queue**

Insert into `alert_events` with `event_type='TEST'`, `entity_type='TEST'`, `entity_id=watchdog.id`, a Polish title/body, `dedupe_key = sha256(random uuid)`, `status='PENDING'`. Return 202 with `{ "queued": true }`.

- [ ] **Step 4: Wire the routes and run the tests**

Mount under the protected router. Run:

```bash
cd backend
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
REDIS_URL=redis://127.0.0.1:6379 \
  cargo test -p api-server --test watchdogs -- --ignored
```

Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add backend/crates/api-server
git commit -m "feat: add watchdog api"
```

---

### Task 3: Watchdog-bot foundation and matcher

**Files:**
- Modify: `backend/crates/watchdog-bot/Cargo.toml`
- Create: `backend/crates/watchdog-bot/src/{main.rs,lib.rs,cli.rs,config.rs,matcher.rs,db.rs}`
- Test: unit tests in `matcher.rs`; ignored DB tests in `db.rs`

**Interfaces:**
- Produces `Config` with `database_url`, `api_base_url`, `public_base_url`, `telegram_bot_token: Option<String>`, `admin_discord_webhook: Option<String>`, `admin_telegram_chat_id: Option<String>`, `poll_interval`, `dispatch_interval`, `health_interval`, `max_attempts`.
- Produces `EventKind` with the nine event types plus `Test`; `as_str()`, `from_str()`, `is_channel()`, `is_repeater()`.
- Produces `GeoPoint { lat: f64, lon: f64 }`.
- Produces `WatchdogRow { id: Uuid, user_id: Option<Uuid>, name: String, channel_type: String, target_endpoint: String, center: Option<GeoPoint>, radius_meters: Option<i32>, teryt_code: Option<String>, freq_min_hz: Option<i64>, freq_max_hz: Option<i64>, event_types: Vec<String>, is_active: bool }`.
- Produces `AlertCandidate { event_kind: EventKind, entity_type: &'static str, entity_id: String, title: String, body: String, payload: serde_json::Value, location: Option<GeoPoint>, teryt_code: Option<String>, frequencies: Vec<i64>, change_id: i64 }`.
- Produces `matches(watchdog: &WatchdogRow, candidate: &AlertCandidate) -> bool`.
- Produces `run_matcher(pool: &PgPool, config: &Config) -> anyhow::Result<usize>`; it updates `watchdogs.last_fired_at` when it inserts an event.

- [ ] **Step 1: Write the failing matcher tests**

```rust
#[test]
fn matcher_requires_all_specified_filters() {
    let watchdog = watchdog_with(Some(warsaw()), Some(50_000), None, Some(145_000_000), Some(146_000_000));
    assert!(matches(&watchdog, &candidate_at(warsaw(), 145_500_000)));
    assert!(!matches(&watchdog, &candidate_at(krakow(), 145_500_000)));
    assert!(!matches(&watchdog, &candidate_at(warsaw(), 430_000_000)));
}

#[test]
fn teryt_matches_only_uke_entities() {
    let watchdog = watchdog_with(None, None, Some("1465"), None, None);
    assert!(matches(&watchdog, &uke_candidate_with_teryt("146501")));
    assert!(!matches(&watchdog, &repeater_candidate_without_teryt()));
}
```

Add `event_type_must_be_enabled` and `open_ended_frequency_range_matches`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd backend && cargo test -p watchdog-bot matcher`

Expected: FAIL because the crate is empty.

- [ ] **Step 3: Implement the matcher and event loading**

Use `core-models::geo::haversine_km` for area matching (the pure `matches` function), prefix matching for TERYT, and inclusive frequency ranges with open ends. `matches` returns false when a specified filter has no entity value. The matcher loads new rows from `alert_scan_state`:

- `station_history` → `CREATED`/`MODIFIED`/`REACTIVATED`/`EXPIRED` mapping; use `after->'location'`, `after->>'teryt_code'`, and every `after->'channels'[*].freq_tx_hz` for matching.
- `station_channel_state_history` → first row per `(station_id, channel_key)` (no earlier `id`) is `CHANNEL_NEW`; changed fields are `CHANNEL_CHANGED`; `status='EXPIRED'` is `CHANNEL_EXPIRED`, suppressed when the parent station has `station_history.action='EXPIRED'` for the same `snapshot_date`.
- `live_repeater_history` → `change_kind` mapping (`NEW`, `CHANGED`, `STATUS`/`OFFLINE`).

For each candidate, load active watchdogs with `user_id IS NOT NULL` and `event_kind = ANY(event_types)`, evaluate `matches`, insert `alert_events` with `dedupe_key = sha256(format!("{watchdog_id}:{event_kind}:{entity_type}:{entity_id}:{change_id}"))`, update `watchdogs.last_fired_at`, and advance `alert_scan_state.last_id` in the same transaction. Build the Polish title/body and deep link (`PUBLIC_BASE_URL/map?station=<uuid>` or `?live=repeater:<id>`).

- [ ] **Step 4: Write and run the DB tests**

Add ignored tests:

```rust
scan_state_seed_skips_history
channel_new_requires_no_earlier_row
station_expiry_suppresses_channel_expiry_flood
repeater_new_uses_change_kind
matcher_inserts_one_event_per_watchdog_and_dedupes
matcher_sets_last_fired_at
```

Run with the local DB. Expected: PASS.

- [ ] **Step 5: Add the CLI/loop and commit**

`watchdog-bot run [--once]` runs the matcher every `poll_interval`; `--once` runs one matcher pass and exits (dispatcher/health tasks are added in later tasks). Add tracing and graceful shutdown on Ctrl-C.

```bash
git add backend/crates/watchdog-bot
git commit -m "feat: match watchdog events"
```

---

### Task 4: Alert dispatcher

**Files:**
- Create: `backend/crates/watchdog-bot/src/{delivery.rs,dispatcher.rs}`
- Modify: `backend/crates/watchdog-bot/src/{main.rs,lib.rs,config.rs}`
- Test: unit tests in `delivery.rs`; ignored DB test in `dispatcher.rs`

**Interfaces:**
- Produces `DeliveryTarget` (`Discord { webhook_url }`, `Telegram { chat_id }`), `DeliveryOutcome { Sent, Retry { after: Duration }, Permanent(String) }`.
- Produces `AlertEventRow { id: Uuid, watchdog_id: Uuid, user_id: Uuid, event_type: String, entity_type: String, entity_id: String, title: String, body: String, payload: serde_json::Value, status: String, attempts: i32, next_attempt_at: DateTime<Utc>, sent_at: Option<DateTime<Utc>>, error: Option<String>, created_at: DateTime<Utc> }`.
- Produces `target_from_watchdog(watchdog: &WatchdogRow) -> Option<DeliveryTarget>`.
- Produces `deliver(client: &reqwest::Client, target: &DeliveryTarget, event: &AlertEventRow, config: &Config) -> DeliveryOutcome`.
- Produces `run_dispatcher(pool: &PgPool, config: &Config) -> anyhow::Result<usize>`.

- [ ] **Step 1: Write the failing delivery tests**

Use a local `tokio::net::TcpListener` mock server. Assert:

```rust
discord_payload_has_content_and_no_mentions
telegram_uses_send_message_with_chat_id
dispatcher_honors_retry_after
permanent_4xx_does_not_retry
missing_telegram_token_is_permanent
```

Run: `cd backend && cargo test -p watchdog-bot delivery`. Expected: FAIL.

- [ ] **Step 2: Implement delivery**

Discord: POST `{"content": ..., "allowed_mentions": {"parse": []}}`; 2xx sent; 429 parse `retry_after` (seconds or ms) and return `Retry`; other 4xx permanent; 5xx retry. Telegram: POST `https://api.telegram.org/bot{token}/sendMessage` with `chat_id`, `text`, `disable_web_page_preview: true`; missing token permanent. Truncate to 2000/4096 chars. Never log the target endpoint or token.

- [ ] **Step 3: Implement the outbox dispatcher**

Select up to 50 `PENDING` rows with `next_attempt_at <= now()` `FOR UPDATE SKIP LOCKED`, joining `watchdogs` to load `channel_type`/`target_endpoint`; skip rows whose watchdog is inactive or deleted. Mark `SENT` with `sent_at`, or increment `attempts`, set `next_attempt_at` per the retry schedule, and mark `FAILED` after `max_attempts`. Use the unique `(watchdog_id, dedupe_key)` constraint to ignore duplicate inserts.

- [ ] **Step 4: Write and run the DB test**

Add `dispatcher_dedupes_and_retries_safely` (ignored): insert one PENDING event, run the dispatcher twice against a mock server, assert one delivery and no duplicate send; then a 500 response increments attempts and schedules a retry. Run with the local DB.

- [ ] **Step 5: Wire the dispatcher loop and commit**

Run the dispatcher every `dispatch_interval` in `main.rs`; `--once` runs one matcher pass and one dispatcher pass.

```bash
git add backend/crates/watchdog-bot
git commit -m "feat: deliver watchdog alerts"
```

---

### Task 5: Health monitor and maintenance

**Files:**
- Create: `backend/crates/watchdog-bot/src/{health.rs,maintenance.rs}`
- Modify: `backend/crates/watchdog-bot/src/{main.rs,lib.rs}`
- Test: unit tests in `health.rs`; ignored DB test in `maintenance.rs`

**Interfaces:**
- Produces `HealthState { api_ok: bool, workers: HashMap<String, bool> }` and `run_health(pool, client, config, state: &mut HealthState) -> anyhow::Result<()>`.
- Produces `run_maintenance(pool: &PgPool) -> anyhow::Result<()>`.

- [ ] **Step 1: Write the failing health tests**

```rust
#[test]
fn quiet_sondehub_heartbeat_stays_healthy() {
    // last_success_at 30 s ago, expected_interval_secs 120 -> healthy
    assert!(worker_is_healthy(30, 120));
}

#[test]
fn health_alert_sends_only_on_transition() {
    let mut state = HealthState::default();
    assert!(should_alert(&mut state, "api", false));
    assert!(!should_alert(&mut state, "api", false));
    assert!(should_alert(&mut state, "api", true));
}
```

Run: `cd backend && cargo test -p watchdog-bot health`. Expected: FAIL.

- [ ] **Step 2: Implement health**

Every `health_interval`, GET `API_BASE_URL/health` and `/ready` with a 5 s timeout; read `worker_heartbeats`; a worker is stale when `last_success_at` is older than `expected_interval_secs * 2 + 60`. Send transition alerts to `WATCHDOG_ADMIN_DISCORD_WEBHOOK` (and optionally `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID`) with a Polish message. If no admin channel is configured, log a warning and continue. Keep the state in memory.

- [ ] **Step 3: Implement maintenance**

Delete `alert_events` with `status='SENT'` older than 30 days and `status IN ('FAILED','SKIPPED')` older than 90 days. Live-source retention (`sonde_positions`, `live_sondes`, `web_sdr_checks`, `live_repeater_history`) belongs to `live-workers` Task 2, not this binary. Run once per day.

- [ ] **Step 4: Write and run the maintenance test**

Add `maintenance_prunes_only_old_alert_events` (ignored): insert old/new SENT and FAILED events and assert only the expired ones are removed. Run with the local DB.

- [ ] **Step 5: Wire the loops and commit**

Run health every `health_interval` and maintenance daily in `main.rs`; `--once` runs one health check and one maintenance pass.

```bash
git add backend/crates/watchdog-bot
git commit -m "feat: monitor live workers"
```

---

### Task 6: Watchdog UI

**Files:**
- Create: `frontend/src/features/watchdogs/{useWatchdogs.tsx,WatchdogsPage.tsx,WatchdogDialog.tsx,WatchdogEvents.tsx}`
- Create: `frontend/src/routes/WatchdogsPage.tsx`
- Modify: `frontend/src/{App.tsx,features/shell/UserMenu.tsx,types/api.ts}`
- Test: `frontend/src/features/watchdogs/watchdogs.test.tsx`

**Interfaces:**
- Produces types `WatchdogSummary` (mirrors the backend, including `target_masked`), `WatchdogCreateInput`, `WatchdogUpdateInput`, `AlertEventSummary`, `WatchdogsResponse`, `AlertEventsResponse`.
- Produces `useWatchdogs()`, `useCreateWatchdog()`, `useUpdateWatchdog()`, `useDeleteWatchdog()`, `useTestWatchdog()`, `useWatchdogEvents(id?)`.

- [ ] **Step 1: Write the failing UI tests**

Render `WatchdogsPage` with MSW handlers. Assert the empty state, create dialog validation (no target filter, invalid Discord URL, WebPush hidden), create/list/edit/delete, test button shows `Testowy alert zakolejkowany.`, recent events table, and access for a normal user (no admin requirement). Run: `cd frontend && npm test -- --run src/features/watchdogs/watchdogs.test.tsx`. Expected: FAIL.

- [ ] **Step 2: Implement the hooks and page**

Use `apiFetch` with query keys `['watchdogs']`, `['watchdog-events', id]`. Invalidate the list and events after mutations. The page has a table/cards list, create/edit dialog, delete confirmation, and recent alerts. All copy Polish; use the existing `table`, `dialog`, `input`, `label`, `select`, `checkbox`, `button` components.

- [ ] **Step 3: Wire the route and menu**

Add the lazy `/watchdogs` route and the `UserMenu` link `Watchdogi` (icon `Bell`). Keep the page accessible to all authenticated users.

- [ ] **Step 4: Run the tests and commit**

```bash
cd frontend && npm test -- --run src/features/watchdogs/watchdogs.test.tsx
git add frontend/src
git commit -m "feat: add watchdog management ui"
```

---

### Task 7: Alert deep links

**Files:**
- Create: `frontend/src/features/time/useDeepLink.ts`
- Modify: `frontend/src/features/shell/AppShell.tsx`
- Modify: `frontend/src/features/map/{MapView.tsx,MapPage.tsx}`
- Modify: `frontend/src/features/live/LivePanel.tsx`
- Modify: `frontend/src/features/stations/StationPanel.tsx`
- Modify: `frontend/src/stores/ui.ts`
- Test: `frontend/src/features/time/time.test.tsx`, `frontend/src/features/live/live.test.tsx`

**Interfaces:**
- Produces `useDeepLink()` that reads/writes `station` and `live` query params.
- `live` format: `repeater:<id>`, `sonde:<serial>`, `websdr:<id>`.
- Produces `parseLiveParam(value: string | null): LiveSelection | null`.

- [ ] **Step 1: Write the failing tests**

```ts
it('selects a station from ?station=', async () => {
  renderWithProviders(<App />, { route: '/map?station=station-1' })
  await waitFor(() => expect(useUiStore.getState().selectedStationId).toBe('station-1'))
})

it('opens the live panel and selects a repeater from ?live=', async () => {
  renderWithProviders(<App />, { route: '/map?live=repeater:rep-1' })
  await waitFor(() => expect(useUiStore.getState().panel).toBe('live'))
  expect(useUiStore.getState().liveSelection).toEqual({ kind: 'repeater', id: 'rep-1' })
})
```

Add `clearing_selection_removes_the_param` and `invalid_live_param_is_ignored`. Run: `cd frontend && npm test -- --run src/features/time/time.test.tsx src/features/live/live.test.tsx`. Expected: FAIL.

- [ ] **Step 2: Implement the hook and wire it**

Use `history.replaceState` like `useAsOfUrl`; read on mount and `popstate`; write on store changes without polluting the back button. In `AppShell`, call `useDeepLink()`. When `station` is set, set `selectedStationId` and open the stations tab. When `live` is set, set `panel='live'`, `liveSelection`, and fly to the item once its data is available. Clear the param when the selection clears.

- [ ] **Step 3: Run the tests and commit**

```bash
cd frontend && npm test -- --run src/features/time/time.test.tsx src/features/live/live.test.tsx
git add frontend/src
git commit -m "feat: add alert deep links"
```

---

### Task 8: Admin alert events

**Files:**
- Create: `backend/crates/api-server/src/routes/admin_alerts.rs`
- Modify: `backend/crates/api-server/src/{lib.rs,models.rs,routes/mod.rs,db/watchdogs.rs}`
- Create: `frontend/src/features/admin/alerts/{useAlertEvents.tsx,AlertEventsPage.tsx}`
- Create: `frontend/src/routes/AdminAlertEventsPage.tsx`
- Modify: `frontend/src/{App.tsx,features/shell/UserMenu.tsx}`
- Test: `backend/crates/api-server/tests/watchdogs.rs`, `frontend/src/features/admin/alerts/alerts.test.tsx`

**Interfaces:**
- Produces `GET /api/v1/admin/alert-events?status=&limit=&offset=` → `Page<AlertEventSummary>`.
- Produces `useAlertEvents(params)` and `AlertEventsPage`.

- [ ] **Step 1: Write the failing backend test**

Add `admin_alert_events_requires_admin` and `admin_alert_events_filters_status_and_omits_endpoints`. Seed a PENDING and a SENT event; assert the admin sees both, the normal user gets 403, and no `target_endpoint`/token appears. Run the watchdog test suite; expected FAIL.

- [ ] **Step 2: Implement the endpoint**

Query `alert_events` with optional `status`; select `id, watchdog_id, user_id, event_type, entity_type, entity_id, title, body, status, attempts, sent_at, error, created_at`. Never join `watchdogs.target_endpoint`. Mount under the admin router.

- [ ] **Step 3: Write the failing frontend test**

Render `AlertEventsPage` as admin and normal user; assert the table, status filter, attempts/error columns, and access denied. Run; expected FAIL.

- [ ] **Step 4: Implement the page and route**

Add the lazy `/admin/alerts` route and the `UserMenu` link `Alerty` in the admin section. Read-only table with a status filter and 15 s refresh. Polish copy.

- [ ] **Step 5: Run the tests and commit**

```bash
cd backend && DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server --test watchdogs -- --ignored
cd ../frontend && npm test -- --run src/features/admin/alerts/alerts.test.tsx
git add backend/crates/api-server frontend/src
git commit -m "feat: add alert delivery admin"
```

---

### Task 9: Deployment, docs, smoke, and E2E

**Files:**
- Create: `backend/Dockerfile.watchdog`
- Modify: `Makefile`, `.github/workflows/ci.yml`, `.env.example`, `README.md`, `deploy/coolify.md`, `scripts/check-docs.sh`, `scripts/frontend-e2e.sh`
- Create: `frontend/e2e/watchdogs.spec.ts`
- Test: `docker build`, `shellcheck`, `check-docs.sh`, `make frontend-e2e`

**Interfaces:**
- Produces a production image for `watchdog-bot` and a documented Coolify resource with no public domain.
- Produces E2E seed rows for a watchdog and a queued test alert.

- [ ] **Step 1: Add the Dockerfile and Makefile targets**

`backend/Dockerfile.watchdog` mirrors `Dockerfile.ingestor`: build `-p watchdog-bot`, runtime `debian:trixie-slim` with `ca-certificates` and non-root `rf`, entrypoint `/app/watchdog-bot`, default command `run`. Add `watchdog-test`, `watchdog-once`, `watchdog-db-test` targets and `.PHONY`.

- [ ] **Step 2: Update CI, env, docs, and check-docs**

Add `TELEGRAM_BOT_TOKEN`, `WATCHDOG_ADMIN_DISCORD_WEBHOOK`, `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID`, `API_BASE_URL`, `PUBLIC_BASE_URL`, and the polling intervals to `.env.example` with empty secrets. Update README with watchdog behavior, retry schedule, ownership, and local commands. Update `deploy/coolify.md` with the resource row, env, no public port, manual deploy, and post-deploy checks. Add required strings to `scripts/check-docs.sh`.

- [ ] **Step 3: Extend the E2E seed and spec**

In `scripts/frontend-e2e.sh`, seed a watchdog owned by the E2E admin with a test Discord URL and a queued `TEST` alert. Clean both up in the trap. Add `frontend/e2e/watchdogs.spec.ts`: log in, open `/watchdogs`, assert the seeded watchdog, open the create dialog, validate an empty target, and assert the recent alerts table shows the queued test event. No external network.

- [ ] **Step 4: Run the deployment and E2E checks**

```bash
docker build -f backend/Dockerfile.watchdog -t rf-watchdog backend
bash -n scripts/frontend-e2e.sh
shellcheck scripts/frontend-e2e.sh
./scripts/check-docs.sh
make frontend-e2e
```

Expected: image builds; shellcheck clean; `docs ok`; `frontend e2e ok`.

- [ ] **Step 5: Run the full gates**

```bash
cd backend && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd ../frontend && npm test -- --run && npm run lint && npm run typecheck && npm run build && npm run size
```

Expected: all green; budgets unchanged or better.

- [ ] **Step 6: Commit**

```bash
git add backend/Dockerfile.watchdog Makefile .github/workflows/ci.yml .env.example README.md deploy/coolify.md scripts/check-docs.sh scripts/frontend-e2e.sh frontend/e2e/watchdogs.spec.ts
git commit -m "chore: deploy and document watchdogs"
```
