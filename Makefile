-include .env
export

.PHONY: up down ps logs migrate test lint fmt smoke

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
