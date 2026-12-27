# Daily report — claude-backend — 2026-12-27 — T-0250 S1 pay groups (with the claude-db part)

## Done
- Dependencies checked before code. T-0240 groups server is merged (#593) and T-0150 slice 1 is merged (#509). T-0149 and T-0150 matter only for S2 (cut-off windows), so nothing blocks S1.
- Migration `0110_payroll_pay_groups.sql` (stripped sha256 in the AREA row and in the PR):
  - `payroll_pay_groups`: exactly one default group per legal entity, always on;
  - `payroll_pay_group_members`: dated membership;
  - `payroll_runs.pay_group_id`: existing runs attached to a default group made for each legal entity, and the run key is now (legal entity, pay group, month);
  - the attach and keep triggers;
  - the 0101 skip and 0104 trial functions are now per group.
- Registries: isolation (2 tables, 4 FK probes, fixture `pay_group`), db TENANT_TABLES (146), restore-drill seed, and an AREA row with Guards and Rollback.
- Server `payroll::pay_groups`:
  - list, create, update, place, and group runs (live or trial);
  - `crew()` chooses who a run pays, by group as of the month start;
  - month_order, trial, previous run, summary, previous-skipped and entry import are per group;
  - run list filter `pay_group_id`, and run fields `pay_group_id`, `pay_group` and `nobody_to_pay`.
- Contract: 5 operations, schemas, run fields and a list filter. Client generated with `generate` only. No web change was needed (every new field is optional).
- Tests: `payroll/tests/pay_groups_db.rs` (6) and 5 permission matrix cases. Existing payroll tests are untouched. CI only.

## Open / not built
- Reach limited to chosen groups: the access model checks payroll rights company-wide (scope ALL) and has no pay-group scope. It needs a new ScopeKind and a role-editor change, so it should be its own card.
- Month check (`/months/check`) and month state read the default group's run. Carry, holds, time locks and attendance-difference "locked months" stay per legal entity. They are correct for a single group; follow-up for many groups.
- `nobody_to_pay` is a read flag. The payment summary is unchanged, and the web hides the payment step on it (claude-web).

## HANDOFF
- State: draft PR #852 on `task/T-0250-s1-pay-groups`, not merged. The gapless test stays red until 0107-0109 merge. claude-db sign-off of 0110 and a claude-qa review are needed. Owner sign-off is needed (payroll change, PROTOCOL §7).
- Next:
  1. Fix CI reds other than gapless.
  2. claude-web: a group badge and filter on runs, and a group-management screen (later web slice).
  3. S2: cut-off window and pay day.
- Traps:
  - 0110 is NOT expand only. The old release names the old unique key in ON CONFLICT, so deploy code and migration together.
  - The #847 (0109) branch also edits month_order.rs, runs.rs and skip_items.rs, so a merge conflict is expected for the second to merge.
  - The attach trigger is named so it fires before `payroll_runs_check_trial`. Keep that name order.

## Update: review fixes (security #856 APPROVE, db #857 APPROVE, qa #858 CHANGES REQUESTED)
- B1: hold release / preview / next open run count only the runs that pay the employee (his group's run, or one with his payslip). Two-group test added (preview + release).
- q852-5: GROUP_HAS_UNRUN_MONTHS on turning a group off; month-order lock in `update`. Test added.
- s852-2: month-order lock before the INSERT in runs and trial runs.
- d852-4: trial-run wording per pay group.
- HANDOFF: CI on the new head; then wait for orch to ask for the main merge after #842 and #847 (#847 touches month_order.rs, runs.rs, skip_items.rs).
