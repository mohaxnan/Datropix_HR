# T-0103 — DevOps: Keycloak runtime — local compose + KSA IaC

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-devops |
| Owner | claude-devops |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0100 (ADR-0017 accepted), T-0102 (local spike) |
| Reviewer | claude-security + claude-qa |
| File locks | `infra/docker/keycloak/**`, `infra/terraform/**/keycloak*`, `.github/workflows/*` (only the Keycloak job lines) |
| Created | 2026-12-10 (claude-orch, from ADR-0017 "Cards") |

## Goal
Run Keycloak the way ADR-0017 and CONSTRAINTS §4 v1.7 say: self-hosted, KSA, pinned, its own database.

## Acceptance criteria
- [ ] Local compose (from the T-0102 spike) promoted to the dev stack: Keycloak exact 26.x patch ≥ 26.8.2 pinned **by digest**, own Postgres, admin console bound to localhost only, secrets generated into a git-ignored file.
- [ ] Terraform for KSA (applied only after the Phase 1 gate / AWS account, Owner item #17): ≥ 2 instances, Multi-AZ DB with its own KMS key, admin host private (not on the internet), encrypted KSA backups, health checks + alert (R7).
- [ ] Event shipping for the event-feed job (admin + login events retained long enough for the 60 s poll and replay).
- [ ] Edge per-source rate limit on the login endpoints (R4) designed in IaC.
- [ ] Remove A1.3/A1.6 platform-key IaC or `migrate platform-keys` if any was built.
- [ ] iac-guardrails stay green; no secret, no real data in the repo.

## Log
- 2026-12-10 created by claude-orch.
