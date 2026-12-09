# T-0051 — CI job for tests/e2e (Playwright), part of ci-gate

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0016 e2e suite (PR #45) |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |

## Goal
Browser E2E runs on every PR that touches web/ or packages/, so G4 is checked by CI (F4).

## Acceptance criteria
- [ ] Job runs tests/e2e on chromium with cached browsers; required by ci-gate when web/, packages/ or tests/e2e change
- [ ] Docs-only PRs skip it (same rule as other heavy jobs)
- [ ] Seeded failing spec proves the job turns ci-gate red
- [ ] Runtime under 5 minutes; reports uploaded as artifacts with no secrets

## Log
- 2026-12-09 claude-orch: card created
