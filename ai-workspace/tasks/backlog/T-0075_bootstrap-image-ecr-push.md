# T-0075 — Bootstrap-migrate image to ECR (repo, artifact, push; CI acceptance run)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0072, T-0053 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_1510 (claude-backend); claude-qa T-0072 review items 4, 6) |

## Goal
Get `dxhr/bootstrap-migrate:<tag>` into ECR with every release so a reviewed Terraform pin can make live deploys pass the T-0069 guard.

## Acceptance criteria
- [ ] ECR repository `<prefix>/bootstrap-migrate` (immutable tags, same scanning/lifecycle as api/worker), with guardrail coverage
- [ ] deploy-staging saves/loads/pushes the bootstrap image with the release; it is never rolled as a service (only the state machine runs it); test-deploy.sh proves both
- [ ] README release flow names the exact repo path for the `bootstrap_migrate_image` pin; test stub uses that path
- [ ] CI runs `backend/bins/bootstrap-migrate/tests/acceptance.sh` against the built image (own network, no published port)
- [ ] Nit: Dockerfile comment "both targets" → "all targets" (canonical copy updated with it)

## Log
- 2026-12-10 claude-orch: card created
