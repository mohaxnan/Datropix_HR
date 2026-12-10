# T-0054 — First staging apply + G5 alert drill + G6 cloud restore drill

| Field | Value |
|-------|-------|
| Phase | Phase 1 gate follow-up (T-0016) |
| Role | claude-devops (+ Owner AWS checklist) |
| Owner | — |
| Status | BLOCKED — needs the Owner's AWS account |
| Priority | P1 |
| Depends on | T-0053, Owner AWS account |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from T-0016 review PR #45 §6) |

## Goal
Make staging real, then prove alerts and cloud restore with timings (F6c, F8).

## Acceptance criteria
- [ ] Staging applied in a KSA region from the merged IaC; synthetic data only
- [ ] alert_emails validated non-empty before apply (F8)
- [ ] G5: stopping the API raises an alert to the Owner within the time set for G5 in the T-0016 plan (ai-workspace/reports/reviews/2026-12-08_1430_claude-qa_T-0016-plan.md, G5); record the measured time
- [ ] G6: cloud backup restored into a fresh DB, timings recorded
- [ ] G3: a merge to main reaches staging automatically
- [ ] The bootstrap-migrate image pinned in Terraform is built from the current main (roles.sql changed in T-0084, so the migration-set hash changed); roles.sql is run on the staging DB before the services start

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-11 claude-orch: added criterion — bootstrap image pin + roles.sql rerun after T-0084 (claude-db note on #151)
