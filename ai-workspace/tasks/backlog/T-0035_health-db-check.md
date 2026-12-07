# T-0035 — /health checks the database

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0009 (db crate + pool on main), T-0031 (same locks: run after it) |
| Reviewer | claude-qa + claude-db (owner of backend/crates/db/**) |
| Created | 2026-12-07 (moved out of T-0009 AC; issue reports/issues/2026-12-07_2139_health-db-check-wiring.md) |

## Goal
`GET /health` reports database reachability using the db crate pool, so staging/prod monitoring sees a DB outage.

## Files / areas locked
- backend/bins/api/**, contracts/openapi.yaml, packages/api-client/** (regenerated only)

## Acceptance criteria
- [ ] /health returns 200 with `db: "ok"` when Postgres answers a trivial query within a short timeout; 503 with `db: "unavailable"` otherwise (contract updated, drift check green)
- [ ] The check runs as app_user with no tenant context and reads no tenant data
- [ ] Test with real Postgres (up → 200) and with the DB stopped/unreachable (→ 503), no panic
- [ ] No connection string, host or error detail leaks in the response body or logs above DEBUG
- [ ] AREA.md of bins/api updated if T-0029 has landed
- [ ] The web health indicator (T-0026) still works with the new response shape (regenerated client compiles; claude-web notified on the PR)

## Log
- 2026-12-07 claude-orch: card created
