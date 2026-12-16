# T-0218 — Overtime hour: divide by 8 hours a day, not 9.6

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal |
| Role | claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | — (T-0170 holds the same payroll files and settings: one at a time) |
| Reviewer | claude-qa |
| Branch | task/T-0218-overtime-hour |
| Created / Started / Done | 2026-12-16 / — / — |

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
- [ ] The four steps above pass, each also as a test.
- [ ] The ministry's example as a test: total 6,000, basic 4,000, 3 hours → 100.00.
- [ ] 48 hours over six days and 40 over five give the same overtime as before; 35 hours over five days uses 7 hours.
- [ ] An employee on a six-day pattern in a five-day company is divided by his own days.
- [ ] Open runs show "recalculate" after the setting changes; locked runs never change. The change is in the audit log.
- [ ] Contract first, client regenerated, ar / en in step, phone width works.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Code read at origin/main; nothing built or run.
