# `.env` is deliberately not loaded as Make syntax. A checked-out `.env` must
# never be able to run `$(shell ...)`/`override` directives or enable remote
# destructive tests on its own. Recipes that need the file source it as shell
# environment; scripts that already source `.env` keep doing so, and Docker
# Compose reads `.env` itself.

.PHONY: up down ps logs migrate test test-db-guard check-source-catalog lint fmt smoke api-test api-test-db seed-admin ingest ingest-dry ingest-test ingest-test-db ingest-test-pdf ingest-smoke live-test live-once live-db-test watchdog-test watchdog-once watchdog-db-test frontend-dev frontend-test frontend-build frontend-size frontend-e2e worker-fleet-status worker-fleet-dry-run

up:
	docker compose up -d --wait

down:
	docker compose down

ps:
	docker compose ps

logs:
	docker compose logs -f

migrate:
	set -a; . ./.env; set +a; cd backend && sqlx migrate run

test:
	cd backend && cargo test --workspace

# Regression test for the shared local-database guard; no database connection.
test-db-guard:
	./scripts/tests/test-db-guard.sh

# Check source_catalog onboarding gates (OWNER_DATABASE_URL preferred, then DATABASE_URL).
check-source-catalog:
	set -a; . ./.env; set +a; ./scripts/check-source-catalog.sh

worker-fleet-status:
	./scripts/coolify-worker-fleet.sh --status

worker-fleet-dry-run:
	./scripts/coolify-worker-fleet.sh --dry-run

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
	set -a; . ./.env; set +a; cd backend && cargo test -p api-server -- --ignored

seed-admin:
	./scripts/seed-admin.sh

ingest:
	set -a; . ./.env; set +a; cd backend && cargo run -p uke-ingestor -- run --all

ingest-dry:
	set -a; . ./.env; set +a; cd backend && cargo run -p uke-ingestor -- run --all --dry-run

ingest-test:
	cd backend && cargo test -p uke-ingestor

ingest-test-db:
	set -a; . ./.env; set +a; cd backend && cargo test -p uke-ingestor -- --ignored

ingest-test-pdf:
	@command -v pdftotext >/dev/null 2>&1 || { \
		echo "pdftotext is missing; install poppler-utils (CI installs it automatically)" >&2; \
		exit 1; \
	}
	set -a; . ./.env; set +a; cd backend && cargo test -p uke-ingestor --test common extracts_text_with_pdftotext -- --ignored

ingest-smoke:
	./scripts/ingest-smoke.sh

live-test:
	cd backend && cargo test -p live-workers

live-once:
	set -a; . ./.env; set +a; cd backend && cargo run -p live-workers -- run --once

live-db-test:
	set -a; . ./.env; set +a; cd backend && cargo test -p live-workers -- --ignored

watchdog-test:
	cd backend && cargo test -p watchdog-bot

watchdog-once:
	set -a; . ./.env; set +a; cd backend && cargo run -p watchdog-bot -- run --once

watchdog-db-test:
	set -a; . ./.env; set +a; cd backend && cargo test -p watchdog-bot -- --ignored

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
