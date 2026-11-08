# Snapshot the destructive-test override before `.env` is read. `.env` is a
# checked-out template, not an operator: it must never be able to enable remote
# tests on its own, and `override` keeps an included `.env` from replacing
# these snapshots with forged values.
override RF_ALLOW_REMOTE_TESTS_BEFORE_ENV := $(ALLOW_REMOTE_TESTS)
override RF_ALLOW_REMOTE_TESTS_ORIGIN := $(origin ALLOW_REMOTE_TESTS)

-include .env
export

# Restore an environment or command-line value that `.env` tried to shadow,
# and remove a file-only value from recipe environments. The scripts snapshot
# this value before sourcing `.env` and pass it to the database guard.
ifneq ($(filter $(RF_ALLOW_REMOTE_TESTS_ORIGIN),environment command line),)
override ALLOW_REMOTE_TESTS := $(RF_ALLOW_REMOTE_TESTS_BEFORE_ENV)
else ifeq ($(origin ALLOW_REMOTE_TESTS),file)
unexport ALLOW_REMOTE_TESTS
endif
unexport RF_ALLOW_REMOTE_TESTS_BEFORE_ENV RF_ALLOW_REMOTE_TESTS_ORIGIN

# These were internal to the previous guard implementation. Never let a
# checked-out `.env` pass them to a recipe.
unexport RF_TEST_DB_GUARD_ALLOW_REMOTE
unexport RF_TEST_DB_GUARD_CAPTURED

.PHONY: up down ps logs migrate test test-db-guard lint fmt smoke api-test api-test-db seed-admin ingest ingest-dry ingest-test ingest-test-db ingest-test-pdf ingest-smoke live-test live-once live-db-test watchdog-test watchdog-once watchdog-db-test frontend-dev frontend-test frontend-build frontend-size frontend-e2e

up:
	docker compose up -d --wait

down:
	docker compose down

ps:
	docker compose ps

logs:
	docker compose logs -f

migrate:
	cd backend && sqlx migrate run

test:
	cd backend && cargo test --workspace

# Regression test for the shared local-database guard; no database connection.
test-db-guard:
	./scripts/tests/test-db-guard.sh

lint:
	cd backend && cargo fmt --all --check
	cd backend && cargo clippy --workspace --all-targets -- -D warnings

fmt:
	cd backend && cargo fmt --all

smoke:
	./scripts/smoke.sh

api-test:
	cd backend && cargo test -p api-server

api-test-db:
	cd backend && cargo test -p api-server -- --ignored

seed-admin:
	./scripts/seed-admin.sh

ingest:
	cd backend && cargo run -p uke-ingestor -- run --all

ingest-dry:
	cd backend && cargo run -p uke-ingestor -- run --all --dry-run

ingest-test:
	cd backend && cargo test -p uke-ingestor

ingest-test-db:
	cd backend && cargo test -p uke-ingestor -- --ignored

ingest-test-pdf:
	@command -v pdftotext >/dev/null 2>&1 || { \
		echo "pdftotext is missing; install poppler-utils (CI installs it automatically)" >&2; \
		exit 1; \
	}
	cd backend && cargo test -p uke-ingestor --test common extracts_text_with_pdftotext -- --ignored

ingest-smoke:
	./scripts/ingest-smoke.sh

live-test:
	cd backend && cargo test -p live-workers

live-once:
	cd backend && cargo run -p live-workers -- run --once

live-db-test:
	cd backend && cargo test -p live-workers -- --ignored

watchdog-test:
	cd backend && cargo test -p watchdog-bot

watchdog-once:
	cd backend && cargo run -p watchdog-bot -- run --once

watchdog-db-test:
	cd backend && cargo test -p watchdog-bot -- --ignored

frontend-dev:
	cd frontend && npm run dev

frontend-test:
	cd frontend && npm test -- --run

frontend-build:
	cd frontend && npm run build

frontend-size:
	cd frontend && npm run size

frontend-e2e:
	./scripts/frontend-e2e.sh
