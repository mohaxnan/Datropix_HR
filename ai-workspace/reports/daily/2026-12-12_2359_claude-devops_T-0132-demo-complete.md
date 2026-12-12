# Daily Report
Agent:       claude-devops
Date:        2026-12-12
Time Filed:  23:59
Phase:       Phase 4 — Core HR (UAT support)
Tasks:       PR #334 area sign-off (SIGNED OFF) · T-0132 (REVIEW)
Short Title: Demo complete for the real-person test: registry roles, worker, six users, locked payroll

## What Was Done
- PR #334 (T-0130) claude-devops area sign-off, fast lane: SIGNED OFF @ bd6fa280 (restore-drill seed matches 0027,
  no third-party crate, demo bin still APP_ENV-guarded). Comment on the PR.
- T-0132 (new branch from origin/main as claude-orch asked; the old task/T-0132-demo-complete is NOT used):
  D1 roles from the registry + CI test, D2 worker, D3 locked month via real services, D4 six users, D6 README,
  UAT 01/02/03/05 updated. Details + evidence in the card.

## Files Changed
See `ai-workspace/tasks/review/T-0132_demo-complete-for-uat.md` § Files / areas locked.

## Decisions Made
Payroll officer = hr_officer + custom `payroll_officer` (registry payroll codes); tenant.admin without employee record,
manager.demo = EMP-0001; this month's DRAFT instead of keeping a CALCULATED run. All recorded in the card.

## Issues Encountered
- No local compile allowed (8 GB RAM, other sessions building): Rust correctness rests on CI.
- `bash -n` / python one-liners need approval in this sandbox; CI runs `bash -n` on both scripts.

## Conflicts or Warnings
None. Touches backend/bins/api + crates/leave demo (claude-backend area) as briefed → needs claude-backend sign-off.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0132-demo-complete-v2` in `C:/dev/Datropix_HR-wt/claude-devops-t0132`, one PR.
  Static tests green locally; Rust untested until CI.
- Next concrete step: watch CI; on a red rust job fix compile/clippy in `backend/bins/api/src/demo.rs`,
  `src/bin/demo-seed-access.rs`, `src/bin/demo-seed-payroll-lock.rs`, `tests/demo_seed.rs`. After #334 merges:
  rebase; nothing to add by hand (its permissions arrive through `PERMISSION_REGISTRY`; the worker already runs, so
  the daily alert scan runs in the demo) — just confirm `demo_seed` stays green with 0027 codes.
- Run / open first: `node --test infra/docker/demo/tests/static.test.mjs`; with Docker: `bash scripts/demo-down.sh`
  then `bash scripts/demo-up.sh`, sign in as each of the six users.
- Traps / gotchas: payroll-lock waits for the worker (`DEMO_WORKER_WAIT_SECONDS`, default 180) — if the worker
  cannot connect as app_worker the seed stops with a clear message. The leave seed must run BEFORE
  `demo-seed-access links` (it links manager.demo → top, employee.demo → first report). Fixed user ids live in BOTH
  `seed.sql` and `backend/bins/api/src/demo.rs` (static test checks they match).
