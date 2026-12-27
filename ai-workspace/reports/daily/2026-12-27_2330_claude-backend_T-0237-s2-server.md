# Daily report — claude-backend — 2026-12-27 — T-0237 slice 2 part 1 (server)

## What I did
- Branch `task/T-0237-s2-server` (worktree `.claude/worktrees/be-t0237-s2`) from main; rebased after #852 (0110) merged.
- Migration `0111_time_policy_groups_and_excuse_facts.sql` (number given by claude-orch), SQL sha256
  `ed183a64561a3c332adfccdb3833e8f1afb58a0813dbeab213f15f7ba4b2562f` (comments + blank lines stripped). Row in `backend/migrations/AREA.md`.
- Attendance policies: employee groups as targets; conflict report on the list and for a draft (`POST /v1/time/policies/conflicts`).
- Short absences: kind + reason kind, judged by the employee's excuse policy (limits per reason kind, refusal says what is left);
  the figures of the day and month before / after, shown in the preview, stored at submit and again on the decision.
- Contract first (`contracts/openapi.yaml`), client regenerated with `generate` only.
- Registries: isolation FK probe, restore-drill seed, permission matrix row, group-use registry in api + worker.

## Review round 2 (same day, one push)
- claude-qa B1: `conflicts_preview` now applies the personal-data check to the groups of every saved policy of the kind plus the
  draft; hidden answer as on the list. DB test added.
- q864-1: `TimePolicy.employee_count_hidden` (count 0) for every policy of the kind, and `EffectiveTimePolicies.hidden` (not for the
  employee himself). q864-2: group membership judged at the work day / the last day of the pay month / the module clock; payroll's
  `outdated` compares each run with the premiums of its own last day. DB test over November and December.
- claude-db d864-1: `effect` cannot change after the decision (0111 replaces the status trigger function; new sha
  `af6e05a037bc694753203114d55a9bad2a8a801394e3cfa84f6fcb7452e45172`, needs claude-db again). d864-2: rollback wrap in AREA.
- Not touched: q864-3..10, d864-3 (comment wording only), d864-4: T-0116.

## Checked / not checked
- Checked: `rustfmt --edition 2024` on every changed Rust file; contract lint + generate.
- NOT checked locally: compile, clippy, every test (machine rule: CI only). CI results are in the PR; the card Evidence names the tests.

## Out of my zone, touched with the task's permission (owners sign)
- `backend/migrations/0111_*.sql`, `backend/migrations/AREA.md`, `tests/isolation/src/registry.rs`: claude-db.
- `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`: claude-devops.

## HANDOFF
- State: PR open "T-0237: slice 2 part 1 ...", card in REVIEW. Reviewer claude-qa; claude-db signs 0111; claude-devops the seed;
  claude-security: group members behind the personal-data right (`conflicts.hidden`), and the `employee_count` question in the card.
- NOT built (card section "Slice 2 part 1 — what was built and what is left"):
  1. Time off in lieu: no balance table, no read of unexpired minutes, no reserve / consume for the leave crate. T-0252 S6 cannot
     start on this PR; it needs its own slice (and the legal answer about time off instead of overtime pay).
  2. Whole-day excuse; 3. `whole_lateness_over_grace` in the day computation (+ apply from now on / retrospectively);
  4. figures as workflow facts; 5. the web part (claude-web card needed).
- For T-0244 S6 (payroll reads attendance results): the deducted minutes of a day come from `attendance::report::compute_days`
  as before; an approved excuse lowers them through the same path, and `time_short_absences.effect` keeps what was decided.
- Next for me: fix what CI and the review find; then the time off in lieu slice if claude-orch orders it.
