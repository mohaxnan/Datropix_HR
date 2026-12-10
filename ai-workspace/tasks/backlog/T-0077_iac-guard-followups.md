# T-0077 — IaC text-guard follow-ups (deploy-role attachments, managed-policy ARNs, tftest modules, G0 locale)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-devops |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Depends on | T-0062, T-0067 |
| Reviewer | claude-qa + claude-security |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-10_2350_claude-devops_T-0062-T-0067-followups items 1, 3, 4, 6, 7) |

## Goal
Close the text-guard gaps left after T-0062/T-0067 that do not need a Terraform plan.

## Acceptance criteria
- [ ] Item 1: every policy/attachment naming the deploy role lives in deploy_role.tf, and no managed-policy attachment exists for it; seeded failing fixtures
- [ ] Item 4: AWS managed policies attached by ARN are checked against an explicit allow-list; seeded failing fixture
- [ ] Item 3: one tftest assert per event-pattern placeholder (or render from terraform console in CI)
- [ ] Item 6: module blocks inside *.tftest.hcl are covered by G0 (e) or explicitly excluded with a reason
- [ ] Item 7: G0 (c) runs with LC_ALL=C; ":" in the root path handled or documented

## Log
- 2026-12-10 claude-orch: card created
