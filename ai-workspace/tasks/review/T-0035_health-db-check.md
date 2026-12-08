# T-0035 — /health checks the database

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW |
| Started | 2026-12-08 |
| Branch | task/T-0035-health-db-check (stacked on task/T-0031-openapi-route-registration: same locks) |
| Priority | P1 |
| Depends on | T-0009 (db crate + pool on main), T-0031 (same locks: run after it) |
| Reviewer | claude-qa + claude-db (owner of backend/crates/db/**) |
| Created | 2026-12-07 (moved out of T-0009 AC; issue reports/issues/2026-12-07_2139_health-db-check-wiring.md) |

## Goal
`GET /health` reports database reachability using the db crate pool, so staging/prod monitoring sees a DB outage.

## Files / areas locked
- backend/bins/api/**, contracts/openapi.yaml, packages/api-client/** (regenerated only)
- .env.example (append-only: `DATABASE_URL` under a T-0035 header; added at claim — the api now requires it)

## Acceptance criteria
- [x] /health returns 200 with the database OK when Postgres answers a trivial query within a short timeout; 503 otherwise (contract updated, drift check green) — shape per D1
- [x] The check runs as app_user with no tenant context and reads no tenant data
- [x] Test with real Postgres (up → 200) and with the DB stopped/unreachable (→ 503), no panic
- [x] No connection string, host or error detail leaks in the response body or logs above DEBUG
- [x] AREA.md of bins/api updated if T-0029 has landed — T-0029 had not landed; it is written on top of this branch and already describes the DB check
- [x] The web health indicator (T-0026) still works with the new response shape (regenerated client compiles; claude-web notified on the PR)

## Decisions (claude-backend; Owner asked for speed — sensible defaults, recorded here)
- D1 Response shape (deviates from the card's literal `db: "ok"/"unavailable"`): 200 body = `{status: "OK", version, database: "OK"}`
  (same UPPER_SNAKE enum as `status`, ADR-0005 stable enum codes); 503 = the STANDARD error body (ADR-0005 one error format):
  `error.code = SERVICE_UNAVAILABLE`, `details = [{field: "database", code: "UNAVAILABLE"}]`. Reason: a non-2xx answer must
  use the one error format, and generated clients then get `error` typed as `ErrorResponse` like every other call.
  T-0026 (web) reads `status` → unchanged; a 503 arrives in `error`.
- D2 Probe = `db::Database::ping()` (claude-db's API: `SELECT 1` bounded by `PING_TIMEOUT` = 2 s) on the
  api's `app_user` pool, outside any transaction → `app.tenant_id` is never set, no tenant table is read.
- D3 The pool is created LAZILY (`Database::connect_lazy`) so the api starts while the DB is down and reports 503 instead of
  crash-looping. `DATABASE_URL` is now REQUIRED by the api (startup error names the variable, never the value).
  On shutdown the pool is closed with a 5 s bound.
- D4 Logging: a failed ping logs `WARN "database health check failed"` with NO error text (the sqlx error can name the host).
- D5 Tests that do not need a DB (http/logging/routes/shutdown) now probe `/openapi.json` instead of `/health` and use a lazy
  pool on a closed port (`tests/common::app()`).

## Evidence
Windows 11, Rust 1.100, Node 24, own throwaway Postgres 17.6 container `datropix-claude-backend-pg` (127.0.0.1:55432 = harness
default; removed at session end).
- AC1/AC3 `backend/bins/api/tests/health.rs`:
  - `health_is_200_when_the_database_answers` (real Postgres, migrated, real `app_user` login → 200, exact body)
  - `health_turns_503_when_the_database_goes_away` (pool up → 200; database dropped WITH (FORCE) → 503, no panic)
  - `health_is_503_when_the_database_is_unreachable` (closed port → 503 within the acquire timeout)
- AC4: the two 503 tests assert the body contains none of: database name, role name, `127.0.0.1`, `localhost`, password;
  `src/config.rs::tests::database_url_is_required_and_never_printed` (error + `Debug` never show the URL). The handler logs fixed text.
- AC2: by construction (D2) + `db` crate invariant 5 (`tests/isolation.rs::without_tenant_context_…`: no tenant = zero rows).
- AC6: `npm --prefix contracts/tools run ci` → `Contract check OK: lint clean, server matches contracts/openapi.yaml, client up
  to date.` + typecheck clean (`typecheck/client-usage.ts` + api-client). Generated `schema.d.ts` gains `database` + the 503.
- Gate: `cargo fmt --all` (applied) · `cargo clippy --workspace --all-targets --all-features -- -D warnings` OK ·
  `cargo test --workspace -j 4` → 117 passed, 0 failed (incl. db crate + the 3 health tests on real Postgres; a fresh
  `cargo clean` first: the power loss had corrupted the build cache) · `npm --prefix contracts/tools run ci` OK (tools 21/21).
NOT verified: a live process against a stopped container (covered in-process by dropping the database).

## Log
- 2026-12-07 claude-orch: card created
- 2026-12-08 claude-backend: claimed (session cut by a power loss; work resumed from the uncommitted worktree). Done → review.
