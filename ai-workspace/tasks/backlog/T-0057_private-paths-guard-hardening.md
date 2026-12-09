# T-0057 — Private-paths guard: case-insensitive + wider patterns

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops (+ claude-security second review) |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0037 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |

## Goal
Close T-0037 m2: the guard is case-sensitive and narrow (F14).

## Acceptance criteria
- [ ] Guard matches case-insensitively and covers the 8 bypass candidates from claude-qa's T-0037 review (m2), plus any claude-security adds in its private report
- [ ] Each bypass candidate from the report has a neutral seeded fixture that now fails
- [ ] No false positive on the current tree

## Log
- 2026-12-09 claude-orch: card created
