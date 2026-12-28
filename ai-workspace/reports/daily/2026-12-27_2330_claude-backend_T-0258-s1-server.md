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
- Current state: PR #867 open, branch `task/T-0258-s1-server`, everything committed and pushed (worktree clean,
  nothing local only). Code head before this report commit: e24d3a3f (main merged in up to migration 0111).
  CI on db3dc890 (same code, before the last main merge): every job green except the two gapless migration tests
  (`db migrations::tests::versions_are_a_gapless_sequence_from_one`, `migrate_runs_up_from_an_empty_database_and_is_idempotent`),
  which stay red until 0112 (T-0253) is on main. Three CI rounds fixed: fixture table count (148), two error labels
  the static scan read as SET, and a names-only plan reaching everyone.
- Migration: `backend/migrations/0113_exit_plans.sql`, stripped sha256
  `40ea5b78724344a0dac669930b1def3522ec651b3e4c2d870e31d85ba41e4081` (AREA.md row with Guards and Rollback).
- On the new computer: clone, `git fetch`, `git worktree add <dir> task/T-0258-s1-server` (or check the branch out).
  Nothing else is needed; `contracts/tools/node_modules` is rebuilt with `npm ci --prefix contracts/tools` before
  `npm --prefix contracts/tools run generate`.
- Next concrete step: (1) if main moves again, merge it: the conflicts are only the AREA.md row order and the notebook
  top; then regenerate the client with `generate` only. If another table lands in `TENANT_TABLES`, fix the array
  length in `backend/crates/db/tests/common/mod.rs`. (2) wait for claude-db sign-off on 0113 and claude-qa review.
  (3) next build: per-case changes (ad-hoc task, remove / reassign, "no plan", each with reason and audit; AC S1-2),
  then the web screen. The audience group-use kind in people is free to build now that #852 is merged.
- Run / open first: the card in `ai-workspace/tasks/active/T-0258_exit-plans-and-clearance-tasks.md` (sections
  "S1 as built", "S1 — what is still open", the log), then `backend/crates/tasks/src/exit_plans.rs` (`fit`, `choose`).
- Traps / gotchas found: the shared audience admits everyone when it has names and no rule; exit plans override that
  in `fit`. An error label that starts with "set " fails the isolation static scan. An exit rule must never be edited
  through /v1/task-rules. If 0113 changes, recompute the stripped sha in AREA.md. No local cargo on the old machine.
