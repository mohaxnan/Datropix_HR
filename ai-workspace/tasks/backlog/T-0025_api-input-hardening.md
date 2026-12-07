# T-0025 — API input hardening (follow-ups from T-0008 review)

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-backend |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0008 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-07 (from claude-qa T-0008 re-check) |

## Goal
No handler can accidentally echo user input in an error response.

## Scope
- In: (1) map-typed request fields: client-sent keys must not be returned in `details.field` (use a generic path or index); (2) make plain `axum::Json` extractor unusable in handlers (clippy `disallowed-types` / lint) so every endpoint uses `ApiJson`; same for Path/Query wrappers.
- Out: new endpoints.

## Files / areas locked
- backend/bins/api/** (extractors live here)
- backend/clippy.toml

## Acceptance criteria
- [ ] Test: map key containing a fake name is not in the response
- [ ] Lint fails the build if `axum::Json`/`Path`/`Query` is used directly in a handler
- [ ] fmt, clippy -D warnings, tests green

## Log
- 2026-12-07 claude-orch: card created
