# T-0169 — Sick leave is paid by its legal tiers in payroll, and payroll never hides attendance it did not price

| Field | Value |
|-------|-------|
| Phase | Phase 3 — Payroll follow-up |
| Deliverable | Bug fix (T-0116 b121-3) + attendance warning |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P0 |
| Depends on | T-0121 (DONE), T-0118 (DONE) |
| Reviewer | claude-qa (never the owner) |
| Branch | task/T-0169-sick-pay-in-payroll |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / 2026-12-15 |

T-0168 is on another open branch, so the board has a gap here; Next free ID is T-0170.

## Goal
Sick days at 75 % or at zero (Labour Law Art. 117) were paid in full: payroll deducted only leave types that
pay nothing. After this card each approved sick day is paid by its own tier, once. Early leave, short hours
and missing punches, which attendance counts and payroll does not deduct, are shown to HR before approval.

## Scope
- In: tier of each sick day per month, payslip line `SICK_LEAVE_REDUCED`, its names (PDF, screen), the reserved
  code, the warning `ATTENDANCE_NOT_PRICED` with its counts, contract text + three optional facts, tests.
- Out: deducting early leave / short hours / missing punches (policy and legal check open), the leave
  request's own breakdown, corrections of locked months, migrations.

## Files / areas locked
- backend/crates/leave/src/{law,payroll}.rs, backend/crates/leave/README.md
- backend/crates/payroll/** , backend/crates/reports/src/payroll.rs (test literal only)
- contracts/openapi.yaml, packages/api-client/src/schema.d.ts (contract lock)
- packages/i18n/locales/{ar,en}/payroll.json, web/src/modules/payroll/** (orch-approved for this card)
- ai-workspace: this card, BOARD row + Next free ID (orch-approved), T-0116, my notebook, daily report

## Decisions
- D1 How a day gets its tier: place = days of the approved sick leaves that started earlier inside the 365-day
  window ending on this leave's start (the window leave requests use) + the days of this leave before that day.
  `allocate_tiers` turns the place into a rate. The place does not depend on the month asked for, so a leave over
  two months is split without loss or overlap.
- D2 Worked out again from APPROVED requests, not read from `pay_breakdown` (that also counted requests still
  pending at submission; see b169-3).
- D3 One line per tier: quantity = days, `rate_bp` = the share deducted (2500 or 10000). Amount = monthly wage / 30
  × days × share, one rounding, as UNPAID_LEAVE. An unpaid sick day costs exactly an unpaid leave day.
- D4 In `NOT_EARNED` (Art. 93 base): yes. Art. 117 itself sets the wage of the day at 75 % or zero, so the rest was
  never due; it is not an Art. 92 deduction from a wage. The half-wage room for loans and penalties is therefore
  measured on the wage really due, as with UNPAID_LEAVE.
- D5 An official holiday inside a sick leave keeps its place in the tiers but is not reduced (R-SL-05, regulations
  Art. 24: full wage whatever the tier). Not in the order I was given; leaving it out would deduct too much.
- D6 No double deduction: a tiered type is never read by `unpaid_days`; a leave day is never ABSENT in
  attendance; overlapping leave is refused at submission. Sick days are cut at the hire / end date.
- D7 A day beyond the last tier (an older leave approved later) takes the last tier's rate (unpaid).
- D8 The warning is raised only on payslips with a contract; counts are new optional facts (0 on older payslips).
  Late minutes are not part of it: the company setting already decides them.
- D9 No migration. Locked months are not touched; a calculated run changes only when calculated again.

## Acceptance criteria
- [x] A sick leave over two months gives each month its own days and tiers; boundaries at days 30 / 90; window.
- [x] Payslip with 75 % days, unpaid sick days, unpaid leave and an absence: exact amounts, no day twice.
- [x] A fully paid sick leave changes no line; a calculated run changes only on recalculation.
- [x] Early leave + missing punch: warning with counts, no deduction.
- [x] Arabic and English names and warning text; the code is reserved.
- [x] CI green (nothing was compiled locally): ci-gate green on 979488fd; the 9 new Rust tests and both web suites ran.

## Evidence (filled by owner before moving to review/)
- Unit (leave `law.rs`): `a_long_sick_leave_is_split_between_the_months_once`,
  `the_tier_boundaries_fall_on_day_30_and_day_90`, `separate_sick_leaves_add_up_inside_the_window_only`,
  `a_holiday_inside_a_sick_leave_is_paid_in_full_but_keeps_its_place`,
  `days_beyond_the_tiers_and_working_day_types`.
- Unit (payroll): `sick_days_lose_the_unpaid_share_of_the_same_daily_wage`; PDF label and detail.
- DB (`payroll_db.rs`): `sick_days_are_paid_by_their_legal_tier_once`, `a_fully_paid_sick_leave_changes_nothing`,
  `attendance_that_is_not_priced_is_a_warning_not_a_deduction`.
- Web: `payrollModel.test.ts` (name, reserved code, run totals), `payroll.test.tsx` (payslip lines + warning, run page).
- `cargo fmt -- --check` on leave, payroll, reports: clean.
- NOT run: cargo build / check / clippy / test, DB tests (low memory, Owner's demo running); web tests, type check
  and lint (no node_modules in the worktree); contract drift check (needs cargo; openapi.yaml and schema.d.ts were
  edited by hand). All of them first run in CI.

## Log
- 2026-12-15 claude-backend: card written and claimed; built; moved to review.
- 2026-12-15 claude-qa: fast-lane review APPROVE @ 979488fd (hand-traced tier boundaries, month split, window, holiday,
  hire/end cut, unpaid leave + absence + GOSI + Art. 93 room, tenant filter, labels, contract). Merged locally as #399;
  card done. Non-blocking notes q399-1..3 in T-0116.
