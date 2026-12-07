# T-0014 — Staging environment + auto-deploy

| Field | Value |
|-------|-------|
| Phase | Phase 1 — Foundation |
| Deliverable | D1.8 |
| Role | claude-devops |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0013, ADR-0004 ACCEPTED |
| Reviewer | claude-qa |
| Branch | task/T-0014-staging-env |
| Created / Started / Done | 2026-12-07 / — / — |

## Goal
Every merge to main is running in staging within minutes (region per ADR-0004).

## Scope
- In: Infrastructure as code, managed Postgres, object storage bucket, container deploy of API, static hosting of web, secrets management, HTTPS.
- Out (do NOT do here): Production (separate card, entry gate of Phase 3 — see PHASE3).

## Files / areas locked
- infra/**
- .github/workflows/deploy*

## Acceptance criteria
- [ ] All resources in ONE region: AWS KSA if live with RDS Multi-AZ, S3, KMS, Fargate, Secrets Manager, CloudWatch; else me-central-1 (ADR-0004 §3)
- [ ] Moving to KSA = one IaC parameter change (documented)
- [ ] Staging holds NO real Jisr/ClickUp/Drive secrets; seed data synthetic only (seed-source test)
- [ ] Encryption at rest with KMS keys (DB, S3, backups); secrets only in Secrets Manager
- [ ] Merge → deployed automatically
- [ ] No secrets in repo

## Evidence (filled by owner before moving to review/)
-

## Log
- 2026-12-07 claude-orch: card created
