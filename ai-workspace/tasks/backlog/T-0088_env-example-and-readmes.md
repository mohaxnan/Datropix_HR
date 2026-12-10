# T-0088 — Deploy-only vars in .env.example; READMEs for .github/ and infra/docker/postgres/

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | claude-devops |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0016 |
| Reviewer | claude-qa |
| File locks | `.env.example`, `.github/README.md` (new), `infra/docker/postgres/README.md` (new) |
| Created | 2026-12-11 (claude-orch, from claude-qa T-0016 stage 3 N1 + N2, report `ai-workspace/reports/reviews/2026-12-10_0845_claude-qa_T-0016-stage3.md`) |

## Goal
Close the two Minor findings of the Phase 1 gate re-run that are in claude-devops' areas.

## Acceptance criteria
- [ ] `.env.example` lists the deploy-only variables named in N1 under a "deploy-only" header, with placeholder values only (no real secret)
- [ ] `.github/README.md` and `infra/docker/postgres/README.md` exist (short: purpose, link to AREA.md / CI.md)
- [ ] CI green on the PR head

## Log
- 2026-12-11 claude-orch: card created
