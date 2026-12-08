# T-0046 — Production first apply + post-apply ACs of T-0024

| Field | Value |
|-------|-------|
| Phase | Phase 3 gate (must be DONE before Phase 3 starts) |
| Role | claude-devops (+ claude-security review) |
| Owner | — |
| Status | BLOCKED — needs the Owner's AWS account (KSA region) |
| Priority | P1 |
| Depends on | T-0024 (IaC merged), Owner AWS account |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-09 (claude-orch, from claude-qa review of PR #36 finding 2 and PR #39 follow-ups) |

## Goal
Turn the T-0024 IaC into a real production environment and confirm the ACs that could only be checked after apply.

## Acceptance criteria
- [ ] Step 1: break-glass access tested with MFA through IAM Identity Center sessions before anything else
- [ ] Apply done by the Owner (or with the Owner present); plan output reviewed first; no secrets in logs
- [ ] All resources listed and confirmed in a KSA region (verify-region.sh output attached, no account IDs in the public repo)
- [ ] Alerts reach the Owner (SNS e-mail confirmed); break-glass use raises an alert
- [ ] Backup restore into a fresh DB performed in the cloud and documented
- [ ] T-0024 `[~]` items ticked with evidence links

## Log
- 2026-12-09 claude-orch: card created (blocked on Owner cloud account)
