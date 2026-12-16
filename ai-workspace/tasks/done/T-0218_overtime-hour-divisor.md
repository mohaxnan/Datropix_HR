# T-0218 — Overtime hour: divide by 8 hours a day, not 9.6

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal |
| Role | claude-backend → claude-web |
| Owner | claude-backend (server); claude-web (web part) |
| Status | DONE: server PR #467, payslip PDF PR #498, web PR #495 (merged 2026-12-17) |
| Priority | P1 |
| Depends on | — (T-0170 holds the same payroll files and settings: one at a time) |
| Reviewer | claude-qa |
| Branch | task/T-0218-overtime-hour |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-17 |

## Goal
Two hours of overtime on a basic of 12,000 and a total wage of 16,850 pay 190.42, as in the ministry's example, not 158.68. The company sees and can change the rule.

## Scope
In:
- Overtime hour = (total wage + half of basic) / (30 × H). H = 8, or the contract's daily hours when shorter.
- Company setting "Hours in a day for the overtime rate": the default above, or the contract's daily hours. A day longer than 8 hours shows a notice and needs confirmation.
- Work days per week come from the employee's work pattern; the company weekend is used only when there is no pattern. Today `runs.rs` always uses the company weekend.
- Late minutes keep the real length of the day. The late deduction of one day never exceeds that day's wage.
- The payslip line explains itself: hours, hourly wage, divisor.

Out (do NOT do here):
- Overtime rate, calendar-month divisor and deduction cap: T-0170. This card takes only the hours-in-a-day part of its "day-wage divisor" key.
- Storing the daily or weekly standard and counting overtime by it: needs its own card.
- Ramadan divisor: no official source yet.

## Rows closed, and what this card leaves open
Closes none of the gap-list rows; it corrects a calculation. Left open: daily or weekly standard (no card), Ramadan divisor (Q4 in `saudi-labor-rules.md`).

## Files / areas locked
- backend/crates/payroll/**, backend/crates/tenancy/src/settings.rs, backend/crates/settingshub/**
- contracts/openapi.yaml, packages/api-client/src/** (hot spots, one card at a time)
- web/src/modules/settings/**, web/src/modules/payroll/** (payslip line), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Employee with basic 12,000 and total 16,850, 48 hours over five days. Enter 2 hours of overtime and calculate: 190.42.
2. Change the setting to the contract's hours: a notice appears. Confirm and recalculate: 158.68.
3. Enter 30 late minutes with the late deduction on: 29.25 under both choices.
4. Open last month's locked payslip: unchanged.

## To check at the official source
- `ai-workspace/knowledge/overtime-hourly-wage.md`, sections 1 to 3. The second choice needs a labour lawyer's confirmation before customers get it.

## Acceptance criteria
- [x] The four steps above pass, each also as a test.
- [x] The ministry's example as a test: total 6,000, basic 4,000, 3 hours → 100.00.
- [x] 48 hours over six days and 40 over five give the same overtime as before; 35 hours over five days uses 7 hours.
- [x] An employee on a six-day pattern in a five-day company is divided by his own days.
- [x] Open runs show "recalculate" after the setting changes; locked runs never change. The change is in the audit log.
- [x] Contract first, client regenerated, ar / en in step, phone width works.

## Evidence (filled by owner before moving to review/)
- Ticks above = the server part is written and has a test. Proof is the CI of the PR; nothing was built or run locally.
- Step 1-3: `calc.rs` unit tests (190.42, 158.68, 29.25 under both) and `payroll_db.rs`
  `the_overtime_hour_follows_the_company_rule_until_the_run_is_sent` (also step 4: approved and locked runs unchanged).
- Own pattern: `an_employee_is_divided_by_the_days_of_his_own_pattern`. Runs from before this card:
  `an_open_run_from_before_the_overtime_rule_asks_for_a_calculation`.
- No migration: the setting is a row of `tenant_settings`; changes are audited there as for every setting.
- Web: `settings.test.tsx` (setting, example, notice, confirmation, read only, Arabic), `overtimeExplanation.test.tsx` (190.42 and 158.68 line by line),
  `lateChanges.test.tsx` (`run: PAYROLL_BUSY` at sending and locking). Seen with the mock, Arabic, 1280 and 375 px.
- The server sends every figure the explanation needs (`PayLine.overtime`); the web calculates none. A payslip from before this card has none and shows none.
- The payslip PDF shows the calculation too (PR #498).

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Code read at origin/main; nothing built or run.
- 2026-12-16 claude-backend: server part written (setting, calculation, own work days, recalculate flag, contract, client). Card copied from PR #460, which holds it under backlog/: keep this copy.
- 2026-12-16 claude-qa: fast-lane review of #467 (diff origin/main...74843539 after #470 landed = the T-0218 part only, patch-id
  checked) → APPROVE, merged locally --no-ff (noreply). Sums checked by hand: 190.42 / 158.68 / 100.00 / 217.62 / late 29.25 and
  43.88; one rounding (half away from zero) on the exact fraction; only CALCULATED runs flagged, sent/approved/locked untouched;
  the setting is a Payroll-group tenant setting (existing right + audit). Nothing built or run (low memory): CI is the proof.
  q467-1..6 in T-0116. Report: `reports/reviews/2026-12-16_claude-qa_PR-467_T-0218.md`.
- 2026-12-17 claude-qa: fast-lane review of #498 (payslip PDF explains the overtime line) → APPROVE, merged locally --no-ff (noreply).
  Only stored figures printed, no amount changes, old payslips unchanged, figures LTR-isolated, size fallback keeps every payslip
  and amount, words = #495. Nothing built or run (low memory): CI ci-gate at f95fa3f4 is the proof. q498-1..4 in T-0116.
  Report: `reports/reviews/2026-12-17_claude-qa_PR-498_T-0218-pdf.md`. Web part = PR #495 (still open).
- 2026-12-16 claude-web: web part built, in review. Setting under Settings › Payroll with one example (190.42 / 158.68), a notice that the contract's day
  above 8 hours awaits a labour lawyer, and a confirmation that names calculated, sent and locked runs. The payslip and the employee's panel explain the
  overtime line. At claude-orch's order also the words for 409 `run: PAYROLL_BUSY` (T-0223, PR #480). The stale copy of this card in backlog/ is removed.
- 2026-12-17 claude-qa: fast-lane review of #495 (web part) → APPROVE, merged locally --no-ff (noreply). Change right = server `can_change`
  (read-only: no radio, no save); confirmation names calculated / sent-or-approved (refused at lock, calculated again) / locked runs, as the
  server does; the four steps print only `PayLine.overtime` figures and end in the line's amount; example sums 190.42 / 158.68 checked by hand;
  lawyer notice plain; PAYROLL_BUSY says nothing was done. Only the card conflicted. Tests not run locally (low memory): PR CI green
  (node, e2e, contract) is the proof. q495-1..3 in T-0116. Report: `reports/reviews/2026-12-17_claude-qa_PR-495_T-0218-web.md`.
