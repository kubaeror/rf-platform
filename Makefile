-include .env
export

.PHONY: up down ps logs migrate test lint fmt smoke api-test api-test-db seed-admin ingest ingest-dry ingest-test ingest-test-db ingest-smoke frontend-dev frontend-test frontend-build frontend-size frontend-e2e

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

ingest-smoke:
	./scripts/ingest-smoke.sh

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
