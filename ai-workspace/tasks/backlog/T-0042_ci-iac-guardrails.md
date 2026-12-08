# T-0042 — CI job: IaC guardrails

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0014, T-0015, T-0024 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from reviews of 2026-12-08) |

## Goal
Run the infra guardrails in CI on every PR touching infra/**.

## Acceptance criteria
- [ ] Job runs terraform fmt -check, validate and terraform test for every env root and module, offline (no cloud credentials)
- [ ] Included in ci-gate; skipped (explicitly reported) when infra/** is untouched
- [ ] A seeded violation (e.g. non-KSA region in prod) makes the job fail — evidence link

## Log
- 2026-12-09 claude-orch: card created
