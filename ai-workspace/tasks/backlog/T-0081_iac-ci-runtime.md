# T-0081 — CI iac job runtime (8m20s of a 10 min limit; one run already timed out)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0077 |
| Reviewer | claude-qa + claude-security (.github/**) |
| Created | 2026-12-10 (claude-orch, from claude-qa review of #132/#133) |

## Goal
Keep the iac job well under its time limit so CI is not flaky as the guard suite grows.

## Acceptance criteria
- [ ] iac runtime measured per step; the slowest parts identified in the card
- [ ] Job split into parallel jobs (e.g. guardrail tests / tftest / event-pattern tests) or otherwise made faster; each still required by ci-gate
- [ ] Typical runtime under 50% of its timeout on three consecutive runs; timeout values documented in .github/CI.md
- [ ] No test is dropped or weakened (same pass counts before and after)

## Log
- 2026-12-10 claude-orch: card created
