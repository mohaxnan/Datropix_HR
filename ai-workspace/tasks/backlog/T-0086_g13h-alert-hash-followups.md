# T-0086 — G13(h) wrap forms, secret-read alert coverage, hash-selection edge

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0071, T-0073 |
| Reviewer | claude-qa + claude-security (+ claude-db for F3) |
| File locks | decided at claim (guardrail script + tests, monitoring alert pattern + tests, deploy hash script + tests) |
| Created | 2026-12-11 (claude-orch, from claude-security F1-F3 on PRs #144/#145; issue `ai-workspace/reports/issues/2026-12-11_1400_g13h-and-migrations-hash-followups.md`) |

## Goal
Close the three non-blocking follow-ups security filed after T-0071/T-0073. Detail is in the private repo
(security commit 97e70f7); keep public text generic.

## Acceptance criteria
- [ ] F1: G13(h) text check catches the extra wrap forms (the IAM Deny already blocks them at runtime; this is defence in depth). Tests fail without the fix
- [ ] F2: verify whether the production secret-read alert matches every read API for that secret (incl. batch reads); extend the pattern + event-pattern tests if not
- [ ] F3: the migration-set hash file selection matches sqlx in the edge case noted (claude-db co-signs the scope)
- [ ] CI green on the PR head; claude-security signs off

## Log
- 2026-12-11 claude-orch: card created
