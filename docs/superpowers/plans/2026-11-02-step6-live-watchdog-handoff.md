# Step 6 Live Feeds + Watchdogs Handoff — merged to Master

## Current state

- **Repository:** `/home/ubuntu/rf-platform`
- **Branch:** `Master`
- **HEAD:** `4ea27e8` — `test: stabilize cold lazy-route tests`
- **Merge commit:** `18e6cb9` — `merge: add live feeds and watchdogs`
- **Feature branch:** `step6-live-watchdog` (was `2598e7a`), merged and deleted
- **Worktree:** removed
- **Working tree:** clean
- **Plans:** `docs/superpowers/plans/2026-10-29-step6a-live-feeds.md`, `2026-10-29-step6b-watchdogs.md`
- **Spec:** `docs/superpowers/specs/2026-10-29-step6-live-watchdog-design.md`
- **SDD artifacts:** `/tmp/opencode/step6a-sdd-artifacts/2026-10-29-step6a-live-feeds/`, `/tmp/opencode/step6b-sdd-artifacts/2026-10-29-step6b-watchdogs/`

## What shipped

### Live feeds (6a)

- Migration `0008_live.sql`: `live_repeaters`, `live_repeater_history`, `live_sondes`, `sonde_positions`, `web_sdr_receivers`, `web_sdr_checks`, `worker_heartbeats`.
- `live-workers` binary:
  - BrandMeister `GET /v2/device?repeater=true`, 15 min, Polish callsign/bbox filter, tx/rx mapping, status from `last_seen`, safe reconciliation.
  - FM Poland `reflector.fm-poland.pl/api/`, 10 min, coordinates/CTCSS/type mapping, safe reconciliation.
  - SondeHub MQTT-over-WebSocket (`/sondes/websocket` presigned), `sondes/#`, 24 h age guard, bbox acceptance + 6 h tracking, 7-day retention.
  - WebSDR admin-curated health checks every 5 min, SSRF guard (private/CGNAT/NAT64/6to4/Teredo/userinfo/redirects), 512 KB cap.
  - Advisory locks, heartbeats, daily live retention in `live-workers`.
- API: `/api/v1/live/repeaters`, `/live/sondes`, `/live/web-sdrs`, `/live/summary`; MVT layers `live_repeaters`, `live_sondes`, `web_sdrs`; admin workers and WebSDR CRUD.
- Frontend: live types/hooks, live map layers, Live panel (Przemienniki/Sondy/WebSDR), detail popover, sonde track, historical-mode hiding, live layer toggles, admin workers/WebSDR pages.
- Deployment: `backend/Dockerfile.live-workers`, Makefile/CI/env/docs, Playwright live spec.

### Watchdogs (6b)

- Migration `0009_watchdogs.sql`: `watchdogs` extended with owner/name/event_types/last_fired_at; `alert_events` outbox; `alert_scan_state` seeded to history max ids. Migration `0010_watchdog_indexes.sql` adds the admin/retention index.
- API: watchdog CRUD/ownership/masking, validation, 20/user limit, 10/hour create limit (atomic Lua), 1/min test alert, test queue, event lists, admin alert-events.
- `watchdog-bot`:
  - Matcher over `station_history`, `station_channel_state_history`, `live_repeater_history`; NEW/CHANGED/EXPIRED mapping, channel-expiry suppression, area/TERYT/frequency AND semantics, repeater history values, dedupe, scan cursor, backfill cursor reset.
  - Dispatcher: per-row transaction, `FOR UPDATE SKIP LOCKED`, Discord/Telegram, 429/5xx retry, 1m/5m/15m/1h/6h (5 retries then FAILED), UTF-16 truncation, body cap, redacted errors.
  - Health: API `/health` + `/ready`, worker heartbeats, first-run FAILED/DEGRADED alerting, transition-only admin notifications, optional Telegram.
  - Alert retention: SENT >30 days, FAILED/SKIPPED >90 days.
- Frontend: `/watchdogs` page (create/edit/delete/test/recent alerts), `/admin/alerts`, `?station=`/`?live=` deep links, admin owner view.
- Deployment: `backend/Dockerfile.watchdog`, Makefile/CI/env/docs, Playwright watchdog spec.

## Verification (merged Master)

- `cd backend && cargo test --workspace` — green.
- Ignored DB/Redis suites for `api-server`, `watchdog-bot`, `live-workers` — green.
- `cd frontend && npm ci && npm test -- --run` — **271/271**.
- `npm run lint`, `npm run typecheck`, `npm run build` — green.
- `npm run size` — entry **109.2 KB**, map **288.7 KB**, CSS **22.0 KB**, total **515.6 KB** gzip — PASS.
- `make frontend-e2e` — **3/3** (live, smoke, watchdogs).
- `./scripts/check-docs.sh` — green.
- Cold lazy-route Vitest run (after removing `node_modules/.vite`) — 271/271.

## Environment notes

- Local PostGIS is on `localhost:5433` (`rf-postgis-test`); port 5432 is an unrelated listener. The main repo `.env` was updated locally to 5433; it is gitignored.
- Redis: `redis://127.0.0.1:6379`.
- E2E first run can fail transiently if OpenFreeMap style load fails (`Nie udało się załadować mapy`); retry. The test does not run a watchdog-bot against the seeded fake Discord URL.
- `psql` is absent on the host; use the pinned PostGIS container or Docker as a client.
- Playwright Chromium installed; Docker available; no sudo.

## Migrations / deploy order

1. Apply migrations `0008`–`0010`.
2. Run `api-server admin backfill-state` if the state-history tables need rebuilding. The backfill now resets the `station_channel_state_history` alert cursor, so it does not flood watchdogs. It requires migration 0009.
3. Deploy `api-server`, `live-workers`, `watchdog-bot`, and the frontend as separate Coolify resources (manual deploys only; workers/watchdog have no public domain).
4. Configure `DATABASE_URL`, `REDIS_URL`, `LIVE_USER_AGENT` (contact URL), `PUBLIC_BASE_URL`, `API_BASE_URL`, `TELEGRAM_BOT_TOKEN`, `WATCHDOG_ADMIN_DISCORD_WEBHOOK`, `WATCHDOG_ADMIN_TELEGRAM_CHAT_ID`.
5. Seed WebSDR receivers (`live-workers seed-websdr --file <csv>` or admin UI); do not scrape websdr.org.
6. Verify `/admin/workers`, Live tab, a test watchdog, and delivery.

## Remaining deferred minors

Status source: `docs/superpowers/plans/2026-11-03-deferred-register.md` (see
the Step 6 minors table). The list below is a historical summary only.

None are load-bearing; the full per-task list is in the archived ledgers. Highest-value follow-ups:

- Partial-retention edge in `check-schema` for a non-zero `live_repeater_history` max below the cursor.
- Live page dedupe `hasMore` count after page shifts.
- Shared coordinate error clears early in the watchdog dialog.
- Admin `/workers` NULL-interval SQL vs health-loop fallback alignment.
- `0010` indexes are non-concurrent; note for large `alert_events`.
- DNS rebinding remains a documented residual for admin-curated WebSDR URLs.
- No `run_health` HTTP/DB integration test.
- WebSDR admin frontend test gaps from 6a Task 12.
- Global Vitest timeouts 20s/30s are a cold-lazy-route accommodation; keep or scope later.

## Useful commands

```bash
cd /home/ubuntu/rf-platform

# Backend
cd backend && cargo test --workspace
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
REDIS_URL=redis://127.0.0.1:6379 \
  cargo test -p api-server -p watchdog-bot -p live-workers -- --ignored

# Frontend
cd frontend && npm ci && npm test -- --run
npm run lint && npm run typecheck && npm run build && npm run size

# E2E / docs
cd /home/ubuntu/rf-platform && make frontend-e2e
./scripts/check-docs.sh
```

## Next

Step 6 is merged. The next work is production rollout/monitoring: deploy the workers/watchdog, configure alert channels, seed WebSDRs, and watch `/admin/workers` plus the first ingest/alert cycles. No Step 7 is defined in the foundation roadmap yet.
