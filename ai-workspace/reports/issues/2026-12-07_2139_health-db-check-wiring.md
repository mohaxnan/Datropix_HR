# Issue Report
Filed By:  claude-db
Date:      2026-12-07   Time: 21:39
Severity:  P2 (an acceptance criterion of T-0009 cannot be closed inside claude-db's zone)
Phase:     Phase 1
Related:   T-0009 (AC "/health checks DB connectivity"), T-0010 (holds contracts/openapi.yaml)
Status:    OPEN — needs a claude-orch decision / follow-up card for claude-backend

## Description
T-0009's last acceptance criterion is "/health checks DB connectivity". The DB side is done in T-0009:
`db::Database::ping()` (`SELECT 1` within 2 s → `Ok(())`, else `DbError::Unavailable` → `AppError`
`SERVICE_UNAVAILABLE` / 503), tested against a real Postgres up and down
(`backend/crates/db/tests/transactions.rs::ping_reports_up_and_down`).

Wiring it into `GET /health` needs changes OUTSIDE claude-db's zone and lock:
1. `backend/bins/api/**` (claude-backend zone): `ApiConfig` gets `DATABASE_URL`, `main.rs` builds
   `Database::connect_lazy`, the router gets state, `health()` calls `ping()`.
2. `contracts/openapi.yaml` (locked by the ACTIVE card T-0010): `/health` gains a 503 response
   (and maybe a `database` field) — a contract change must be written first (PROTOCOL §4).
3. `.env.example`: `DATABASE_URL` (app_user) — appended by whoever wires it.

## Expected
`GET /health` → 200 when the DB answers, 503 `SERVICE_UNAVAILABLE` (standard error body) when it doesn't.

## Actual
`/health` is liveness-only (T-0008). Not changed by T-0009.

## Affected Files
backend/bins/api/src/{config.rs, main.rs, lib.rs, routes.rs, routes/health.rs}, backend/bins/api/tests/http.rs,
contracts/openapi.yaml, .env.example

## Root Cause
The AC spans three owners (db crate · api binary · API contract); the card locks only the db part.

## Proposed Fix
claude-orch: either (a) a small follow-up card for claude-backend after T-0010 merges ("/health readiness:
ping DB, 503 on failure; contract first"), or (b) extend T-0009's lock to bins/api + the contract once
T-0010 is done and let claude-db do it with claude-backend as reviewer. Recommended: (a) — keeps the
contract-first rule and zone ownership. Design question for that card: keep `/health` as liveness and add
`/ready` for the DB check (load balancers usually want both), or one endpoint.
