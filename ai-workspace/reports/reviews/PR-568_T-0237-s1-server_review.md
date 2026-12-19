# Review — PR #568, T-0237 slice 1 server (named attendance policies, migration 0066)

- Reviewer: claude-qa (did not write it). Fast lane (PROTOCOL §7), one round.
- Head reviewed: `b116147e` (branch `task/T-0237-attendance-policies`); 0066 signed by claude-db on `records/db-0066`.
- Method: reading + PR CI (no cargo/Docker: low-memory rule). PR CI at b116147e: ci-gate, rust, isolation, contract, node, e2e,
  restore-drill all green.

## Verdict: APPROVE (no blocker) — merged --no-ff (noreply) onto origin/main 57a63939

## Money (checked first)
1. No policy → `overtime_premiums` returns `LEGAL_PREMIUM_BP` = 5000 for everyone; `Resolved::None` (policies exist, none covers
   him) → 5000 too. A 1.5 policy → `premium_bp()` = 15000 − 10000 = 5000.
2. `calc::overtime_line` at 5000: old fraction `(2w + b)·m·d / (30·day·2)`; new `(10000w + 5000b)·m·d / (30·day·10000)` = the same
   rational × 5000/5000, one `mul_div` rounding → identical halalas. Hourly wage/basic shown in the basis: same argument. Unit test
   `the_overtime_policy_pays_more_but_never_less_than_the_law` pins 150.00 for 5000, plus 2× and 2.5×.
3. Below 1.5 by any path: API `checked_overtime` (BELOW_LEGAL_MINIMUM), DB CHECK `multiplier_bp BETWEEN 15000 AND 50000` for every
   OVERTIME row (money on or off), `OvertimeRules::multiplier_bp()` `.max(LEGAL)`, and `calc` `.max(LEGAL_OVERTIME_PREMIUM_BP)`; old
   payslips deserialize `overtime_premium_bp` with the legal default. Four independent floors.
4. "Time off instead of pay" (`time_off_enabled`) and `money.enabled = false`: read by no payroll path; the premium comes from the
   multiplier only. Stored only; pay never reduced.
5. `overtime::outdated` now also flags a run whose line premium differs from the current policy → a policy change makes open runs
   recalculate, not silently keep the old rate.

## Rights / isolation
- Both tables: tenant_id, ENABLE + FORCE RLS, `tenant_isolation` USING + WITH CHECK; composite FKs (tenant_id, …) to policies,
  org_units, employees; every query also filters `tenant_id = $1`. Isolation registry + FK probes updated (CI isolation green).
- Writes `time.shift.manage`; list/get company-wide `time.attendance.read`; `effective` via `require_on_employee` (scope covering
  him). Targets checked to be of the company (`check_targets`). Permission matrix rows for 7 operations.
- Default creation: `lock_kind` (tenant+kind advisory xact lock) then EXISTS re-check inside the lock; plus deferred UNIQUE
  (tenant, kind, position) and unique name index → two parallel first requests cannot double the default.
- No assumed approver: overtime and correction requests still go through `approvals::requests::submit`; the policy only refuses.

## Merge
- main moved (#569 web, #570 T-0236 slice 2 server). Only `ai-workspace/team/notebooks/claude-backend.md` conflicted (both kept).
  Main added `StepSpec.reassign_to_membership_id`: the PR adds no StepSpec/BuiltinType construction (grep), its one touched test
  construction already carries the field after the merge. Migrations end at 0066, gapless (main had none after 0065).

## Backlog (T-0116): q568-1..5
