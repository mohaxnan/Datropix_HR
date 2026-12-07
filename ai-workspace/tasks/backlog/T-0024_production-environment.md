# T-0024 — Production environment (KSA)

| Field | Value |
|-------|-------|
| Phase | Phase 1→3 (must be DONE before Phase 3 starts) |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0014, T-0015, AWS KSA live (ADR-0004), else the Azure KSA fallback |
| Reviewer | claude-qa + Owner |
| Created | 2026-12-07 (from claude-qa review M3) |

## Goal
A real production environment in a Saudi region, so the Owner can use real pilot data from Phase 3, and native history starts accumulating early.

## Scope
- In: IaC environment separate from staging (separate account or project, separate KMS keys), RDS PostgreSQL Multi-AZ, S3, Secrets Manager, Fargate (api, worker, browser-runner), monitoring and alerts, encrypted backups, restore test, access limited to the Owner plus break-glass.
- Out: pilot onboarding of other companies (Phase 6).

## Files / areas locked
- infra/envs/production/**

## Acceptance criteria
- [ ] All resources in a KSA region, verified by listing them
- [ ] Backups encrypted, restore into a fresh DB performed and documented
- [ ] Alerts reach the Owner
- [ ] No human has standing DB access; break-glass is documented and audited
- [ ] Deploy to production is a manual, approved step (not on every merge)

## Log
- 2026-12-07 claude-orch: card created
