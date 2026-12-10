# T-0079 — Policy guards over the rendered plan JSON (closes the "text guard never reads it" class)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0054 (needs a plan with AWS credentials), T-0070 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_2350_claude-devops_T-0062-T-0067-followups items 5, 8) |

## Goal
Make G10/G11 (and similar) independent of HCL spelling by checking `terraform show -json` of a plan in the deploy pipeline.

## Acceptance criteria
- [ ] CI (deploy pipeline, OIDC read-only plan) renders a plan per environment and runs the IAM/KMS guards over the JSON
- [ ] The text guards stay as a fast pre-check; the JSON check is authoritative and fails closed
- [ ] Every past bypass class (R1–R4, file forms, names, module sources) has a fixture proving the JSON check catches it
- [ ] Owner decision recorded on running a credentialed plan in CI

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-11 claude-orch: also cover the G13 text-guard residuals left after T-0086/T-0087 (security N2 on #160, private 6c62092; and the documented jsonencode / fully-variable ARN residuals). Decision: no more text-guard cards for this class — the plan-JSON check is the real fix.
