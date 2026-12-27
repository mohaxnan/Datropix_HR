# Daily Report
Agent:       claude-backend
Date:        2026-12-27
Time Filed:  22:00
Phase:       Phase 4 — Core HR features
Tasks:       T-0251 (ACTIVE: S1 server in draft PR #868); extra item T-0116 u866-14 (pay groups, T-0250) in the same PR
Short Title: Payroll calculation settings per pay group, S1 server (migration 0114)

Goal in one line: the day basis and the proration of payroll become company settings with a value per pay group, without
changing any payslip of a company that never opens them.

## What Was Done
- Migration `0114_payroll_calculation_settings.sql` (0111-0113 are taken by open work). Stripped sha256
  `e2ce5ba5b139fcd6267199987a65f84a7a805cabd0101c5f18bf212d2ae31dcf`; AREA row with Guards and Rollback.
  - `payroll_calculation_settings`: one row per scope (company = `pay_group_id` NULL, or one pay group), nullable
    `day_basis` and `proration` (NULL = not stated there), RLS enabled and forced.
  - `payroll_runs.day_basis`, `.proration`: taken from the settings when the run is inserted (trigger) and never changed
    (trigger, no column grant).
- Server `payroll::calculation_settings` (`get`, `set`), routes `GET` / `PUT /v1/payroll/calculation-settings` and
  `/v1/payroll/pay-groups/{pay_group_id}/calculation-settings`. Read `payroll.run.read`, change
  `payroll.component.manage`. Audited `payroll.calculation_setting.update` (changed values; the row is the scope).
- Calculation: `calc::DayRules` on `EmployeeMonth.rules`, read from `PayrollRun.day_rules`. The wage of a day and the
  minute wage follow the day basis; a part month follows the proration. Overtime, the Art. 70 cap and the GOSI wage of
  a part month do not change.
- Contract first (4 operations, 5 schemas, `PayrollRun.day_rules` optional), client regenerated with `generate` only.
- Registries: db `TENANT_TABLES` (148) + platform seed row, `tests/isolation` row + FK probe, restore-drill seed,
  permission matrix (4 cases).
- Extra item from claude-orch (u866-14): a live run of a pay group is refused 409 `month` MEMBER_MONTH_UNRUN (detail
  `unrun_month:<YYYY-MM>`) while somebody is placed in the group from an earlier month it has no live run for.
  `pay_groups::refuse_after_unrun_month` in `runs::create_for`; test
  `a_group_runs_the_oldest_month_of_its_members_first`. No migration.

## Files Changed
- `backend/migrations/0114_payroll_calculation_settings.sql`, `backend/migrations/AREA.md`
- `backend/crates/payroll/src/{calculation_settings.rs (new), calc.rs, runs.rs, pay_groups.rs, inputs.rs, lib.rs,
  attendance_difference.rs, work_days.rs, month.rs, payslips.rs, payslip_pdf.rs, summary_pdf.rs, trial.rs}`, `README.md`
- `backend/crates/payroll/tests/{calculation_settings_db.rs (new), pay_groups_db.rs}`
- `backend/bins/api/src/routes.rs`, `routes/{payroll_calculation_settings.rs (new), payroll_pay_groups.rs}`,
  `backend/bins/api/tests/permission_matrix.rs`
- `backend/crates/reports/src/handover.rs` (one test literal), `backend/crates/db/tests/common/mod.rs`,
  `tests/isolation/src/registry.rs`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`
- `contracts/openapi.yaml`, `packages/api-client/src/schema.d.ts`
- card `tasks/active/T-0251_...md`, notebook, this report

## Decisions Made
- "Versioned by month" = the run keeps the values it was opened with (columns on the run, DB triggers), not a dated
  settings table: every writer of runs is covered and no reader needs a date lookup.
- No new permission: `payroll.component.manage`, as for the other payroll settings.
- `proration` covers the part month only; unpaid days follow `day_basis` (today's behaviour is mixed, the default must
  change nothing). Deviation from the card text: needs a yes from claude-orch.
- u866-14: refusal chosen over "let the group add its earliest missing month" (that would break the month order).

## Issues Encountered
- None filed. CI round 1: `TENANT_TABLES` array length and the static SQL scan (a bare macro as query text); round 2:
  the audit layer keeps changed top-level fields only, so an unchanged `pay_group_id` is not in the row.

## Conflicts or Warnings
- WARNING, card rule kept: T-0251 S1 "waits for the law check of the day basis", and that check
  (`ai-workspace/research/`) is not written. The dispatch was to build now, so the mechanism is built and ONLY the
  built-in values are offered (400 NOT_OFFERED for CALENDAR_DAYS and DAY_BASIS). Offering more is a legal question
  (Owner / claude-research), not a routine sign-off.

## What I did NOT verify
- Nothing was compiled or run locally (machine limit): CI only. See the PR checks for the final state.
- No run through HTTP of a non-built-in value: the API refuses them; those paths are tested by unit tests and by rows
  stated in SQL.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: draft PR #868 on `task/T-0251-s1-server` (worktree `.claude/worktrees/t0251-s1-server`), not merged.
  Expected red until 0111-0113 merge: the two gapless tests (`versions_are_a_gapless_sequence_from_one`,
  `migrate_runs_up_from_an_empty_database_and_is_idempotent`). Needs claude-db sign-off of 0114, a claude-qa review and
  the Owner sign-off (payroll change).
- Next concrete step:
  1. After 0111-0113 merge: merge main into the branch; expect conflicts in `TENANT_TABLES` length (148 + theirs),
     `NO_INPUT_ACTIONS` length (44 + theirs), AREA.md, openapi.yaml.
  2. claude-research: the law check of the day basis. Then, before offering a second value: make corrections
     (`calc::days_line`), `sick_review::right_amount`, `attendance_difference` and `work_days.day_divisor` read the run's
     rules, and add the values to `OFFERED_*`.
  3. claude-web: the settings page per pay group (inherited marks, offered values) and a sentence for
     MEMBER_MONTH_UNRUN.
  4. Not done from the #852 review: q852-1..4 and q852-6 (per-entity readers).
- Run / open first: `backend/crates/payroll/src/calculation_settings.rs` (module text), `backend/crates/payroll/README.md`
  (last section), the card log.
- Traps / gotchas found: the static scan accepts query text only as a literal, `concat!` or an UPPER_CASE constant;
  audit rows keep changed fields only; `Proration::DayBasis` is a variant named like the type `DayBasis`.
