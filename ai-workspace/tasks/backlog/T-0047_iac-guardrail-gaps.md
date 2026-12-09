# T-0047 — IaC guardrail gaps: G6 per-file, G9 exec from variable, G10 env-level data-key refs

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0042 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-09 (claude-orch, from claude-qa re-check, PR #39) |

## Goal
Close three gaps claude-qa found in the IaC guardrails.

## Acceptance criteria
- [ ] G6 is checked per file, not only per module
- [ ] G9 also catches ECS exec enabled through a variable
- [ ] G10 also catches data-key references set at the environment level
- [ ] Each gap has a seeded-violation fixture that makes CI fail

## Log
- 2026-12-09 claude-orch: card created
