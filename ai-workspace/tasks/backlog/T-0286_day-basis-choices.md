# T-0286 — Day basis: calendar days, and 24 or 26 fixed days

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | A company, or one pay group, chooses by how many days the monthly wage is divided |
| Role | claude-backend → claude-web |
| Owner | — |
| Status | BACKLOG |
| Priority | P2 |
| Size | L |
| Depends on | ADR-0018; the answer of a lawyer for 24 and 26 days; T-0287 uses it |
| Reviewer | claude-qa |
| Branch | — |
| Created / Started / Done | 2027-01-02 / — / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
A company can choose what the wage of one day is: the month divided by 30 (today, and the value a company starts with), by the real days of the month, or by 24 or 26
fixed days. The last three are options that somebody chooses; none of them is ever the value a company starts with or is moved to.

## Scope
- In: `CALENDAR_DAYS` offered once every place that prices a day outside the run follows the setting: corrections of an earlier payslip, the sick leave review, attendance differences of an earlier month, the days shown on the payslip.
- In: 24 and 26 fixed days, after the lawyer row below is answered.
- In: web: the choice on the calculation settings page, for the company and for one group, with a worked example and the warning below.
- Out: how a part month is paid (T-0287); any other number of days.

## Contract draft
`day_basis` of the calculation settings gets `DAYS_24` and `DAYS_26` beside `DAYS_30` and `CALENDAR_DAYS`. The list of offered values comes from the server, as today;
a value that is not offered stays 400 `NOT_OFFERED`.

Each offered value carries `day_cost { deducted_above_thirtieth: boolean, months: int[] }`, worked out by the calculation itself, so the page does not
guess. Same calls, rights and versions as the calculation settings of today. A run keeps the basis it was opened with.

**Lawyer row (must be answered before 24 or 26 is offered)**

| Question | Why | Until then |
|---|---|---|
| May a day of absence or unpaid leave cost more than 1/30 of the monthly wage, when the company divides by 24 or 26 working days? | 1/26 is about 15 % and 1/24 is 25 % more than 1/30, and a month of absence would pass the month's wage | not offered; the limit of ADR-0018 holds |

**Warning on the page:** wherever a day's deduction under the chosen basis would be above 1/30 of the full wage, the page says so beside the choice, before saving, with the two
amounts for the example employee, and says what the run does about it.

## Effect on pay
- ADR-0018 as it stands: a deducted day is lowered to full wage ÷ 30 and a paid day is raised to it. So with 24, 26 or a February of 28 days the deduction does not get dearer than today unless the ADR is changed after the lawyer's answer. The page must say that too, or the choice looks broken.
- 24 or 26 days make a paid day and an hour of overtime dearer. That is allowed.
- With 31 calendar days an absence becomes cheaper than today.
- Nobody's pay changes on the day this arrives.

## Files / areas
- backend: `payroll` (calculation settings, run, corrections, settlement check), `leave` (sick leave review), migration for the allowed values, OpenAPI
- web: `modules/payroll/paySettings`, i18n

## Acceptance and tests
- [ ] A month of 28, 30 and 31 days with one day of absence, one of unpaid leave and one hour of overtime, for each basis: amounts as worked out by hand.
- [ ] All days of a month absent never cost more than the month's wage, for each basis.
- [ ] A deducted day is never above full wage ÷ 30, and the line of the run says when it was lowered.
- [ ] A correction of an earlier month uses the basis that month's run had.
- [ ] A company that never opens the page keeps 30 days; the start value is 30 for a new company too.
- [ ] Web: the warning appears for 24 and 26 and for calendar days in a February, and not for 30.

## Open questions
- The lawyer row above.
- Do 24 and 26 also count for the value of a leave day at the end of service? Proposal: no, the settlement keeps its own rules (Arts. 77, 84, 111).

## Related
T-0251 S1, T-0280, T-0287, ADR-0018
