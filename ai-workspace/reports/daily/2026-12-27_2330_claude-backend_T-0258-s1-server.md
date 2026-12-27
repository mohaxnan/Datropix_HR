# Daily Report
Agent:       claude-backend
Date:        2026-12-27
Time Filed:  23:30
Phase:       Jisr parity (slices)
Tasks:       T-0258 (ACTIVE; S1 server in review, PR #867)
Short Title: Exit plans, server slice 1 (migration 0113)

## What Was Done
- Claimed T-0258 (card moved to active/). No earlier PR built it.
- Migration 0113 `exit_plans`; `tasks::exit_plans` (list, get, create, update, status, default, duplicate, match);
  8 operations under `/v1/exit-plans` and `/v1/exit-plan-match`; engine opens the plan of a leaver when his exit case is
  confirmed and ends its tasks when the case is cancelled; `eos::exit_cases` publishes the two events.
- Contract first, client regenerated with `generate` only. Isolation registry, TENANT_TABLES, restore-drill seed,
  permission matrix, AREA.md row.

## Files Changed
- backend/migrations/0113_exit_plans.sql, backend/migrations/AREA.md
- backend/crates/tasks/src/{exit_plans.rs,rules.rs,engine.rs,lib.rs}, tests/exit_plans_db.rs, README.md
- backend/crates/eos/src/exit_cases.rs, tests/exit_cases_db.rs, README.md
- backend/bins/api/src/routes.rs, routes/exit_plans.rs, tests/permission_matrix.rs
- contracts/openapi.yaml, packages/api-client/src/schema.d.ts
- tests/isolation/src/registry.rs, backend/crates/db/tests/common/mod.rs,
  infra/monitoring/restore-drill/synthetic-seed-tenant.sql
- the card, this report, my notebook

## Decisions Made
- A plan reuses the task rule (lines, frozen runs, audit) and adds only audience, state and default. Easy to change:
  the choice lives in one function.
- No new permission: `tasks.rule.manage`.
- Nothing seeded: a company starts with no exit plan.
- Plan lines refuse what the exit event cannot run (condition, termination reasons, contract types, LAST_APPROVER,
  REQUESTER, result_to, after).

## Issues Encountered
- The card says one seeded exit plan exists; it does not in code. Recorded in the card.
- Files outside my usual zone were touched under orch's brief (migration, db test seed, isolation registry, restore-drill
  seed): claude-db sign-off is needed.

## Conflicts or Warnings
- None. Nothing depends on a lawyer answer.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #867 open on branch task/T-0258-s1-server. Never compiled locally; CI results are in the card log.
- Next concrete step: per-case changes (ad-hoc task, remove / reassign, "no plan", each with reason and audit), then the
  web screen. The audience group-use kind in people waits for T-0240 / #852.
- Run / open first: the card in tasks/active/, then backend/crates/tasks/src/exit_plans.rs (`choose`).
- Traps / gotchas found: gapless migration check is red until 0110-0112 merge; if 0113 changes, recompute the stripped
  sha in AREA.md; an exit rule must never be edited through /v1/task-rules.
