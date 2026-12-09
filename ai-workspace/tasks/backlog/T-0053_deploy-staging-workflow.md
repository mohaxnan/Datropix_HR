# T-0053 — deploy-staging workflow on merge to main

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0052, T-0049, T-0014 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |

## Goal
Every merge to main builds the images and deploys staging, so G3 can pass (F6b).

## Acceptance criteria
- [ ] Workflow builds api/worker images from T-0052, pushes to ECR via OIDC (no long-lived keys)
- [ ] Runs bootstrap-migrate (T-0049) then updates ECS services; deployed SHA is checked via a `version` field in /health (added by claude-backend as part of this card, backend sign-off)
- [ ] No secrets in logs; manual approval not needed for staging; production is not touched
- [ ] Dry-run mode works without an AWS account (plan/validate only) and runs in CI

## Log
- 2026-12-09 claude-orch: card created
