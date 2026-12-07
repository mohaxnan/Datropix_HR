# T-0026 — Web calls /health through the generated API client

| Field | Value |
|-------|-------|
| Phase | Phase 1 |
| Role | claude-web |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0010 (contract + generated client), T-0011; coordinate with T-0035 (changes the /health response shape — whichever lands second adapts) |
| Reviewer | claude-qa |
| Created | 2026-12-07 (deferred from T-0011) |

## Goal
Prove the end-to-end path web → generated client → api, and show API status in the shell.

## Scope
- In: one shell status indicator using the generated client's health call.
- Out: any other endpoint; shared state components (separate card).

## Files / areas locked
- web/src/** (shell status component + its test only)

## Acceptance criteria
- [ ] Uses packages/api-client only (no hand-written fetch)
- [ ] Shows connected / unreachable state using the shared state patterns
- [ ] Test with a mocked client; manual run against the local api documented

## Log
- 2026-12-07 claude-orch: card created
