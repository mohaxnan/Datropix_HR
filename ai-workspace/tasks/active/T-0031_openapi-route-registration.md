# T-0031 — OpenAPI follow-ups from the T-0010 review

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 (must land before the first `/v1` endpoint) |
| Depends on | T-0010 |
| Reviewer | claude-qa · claude-web (contract consumer) |
| Created | 2026-12-07 (from reports/reviews/2026-12-07_T-0010_review.md) |

## Goal
Close the drift-check hole found by claude-qa: a route added to the router but not to the server OpenAPI doc passes the check today.

## Files / areas locked
- backend/bins/api/**, contracts/**, packages/api-client/**

## Acceptance criteria
- [ ] Routes are registered through `utoipa_axum::router::OpenApiRouter` (or equivalent) so a route cannot exist without being in /openapi.json; a test proves an undocumented route fails CI
- [ ] Hijri pattern in the contract matches the server's range (no 1601–1699 mismatch)
- [ ] Contract lint catches enum without `type` and `integer` with `format: double` (tests)
- [ ] Server rejects a missing required `hijri` key; `PageInfo` cannot be built with `has_more: true` and an empty `next_cursor` (constructor + test)
- [ ] T-0010 card text about root package.json corrected

## Log
- 2026-12-07 claude-orch: card created
