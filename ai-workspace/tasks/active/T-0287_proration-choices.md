# T-0287 — Part months: daily rate, worked days and leave days chosen apart

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | Three settings for the pay of a part month, with a preview before saving |
| Role | claude-backend → claude-web |
| Owner | claude-backend |
| Status | ACTIVE (waits for T-0286 slice B) |
| Priority | P3 |
| Size | L |
| Depends on | T-0286 |
| Reviewer | claude-qa |
| Branch | — |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
When an employee joins, leaves or takes leave inside a month, a company can choose how the daily rate, the worked days and the leave days are counted, and see
examples before it saves. Today one rule holds: the calendar days of the month.

## Scope
- In: three parts, each by calendar days or by a fixed number of days: daily rate, worked days, leave days.
- In: the part month never above the monthly wage.
- In: a preview of the examples with the values on the page, worked out by the server, and a question before saving.
- In: behind a switch of the company, off at the start.
- Out: the pay of leave itself (leave policies); the first and last day of a cut-off window (T-0288).

## Contract draft
`GET` and `PUT /v1/payroll/proration` for the company, and the same under `/v1/payroll/pay-groups/{id}` where the group wins:
`{ daily_rate, worked_days, leave_days, version }`, each part `{ by: "CALENDAR" | "FIXED", days: 1-31 | null }`, plus `may_change` and `inherited`.

`POST /v1/payroll/proration/preview` with the three parts → examples `{ case: JOINER | LEAVER | UNPAID_LEAVE | FULL_MONTH, month_days, wage, paid, by_calendar, raised }`. It saves nothing.

400 `NOT_OFFERED` for a set that ADR-0018 does not allow, with the rule. 409 `STALE_VERSION`. Read `payroll.run.read`, change `payroll.component.manage`.
It replaces the single `proration` of the calculation settings; `CALENDAR_DAYS` of today becomes the three parts by calendar.

**Decided by claude-orch, 2027-01-02 (where it differs from the draft above, this holds)**
- No second address: the calculation settings get `proration` `BY_PARTS` with `worked_days { by: CALENDAR | FIXED, days: 24 | 26 | 30 }`, and a preview call beside them. The daily rate is the day
  basis of T-0286. Migration 0165.
- Counted days: fixed 30 takes 30 less the days before he joined (at least 1), and for a leaver his days, at most 30; another fixed number is the real days, at most that number. Daily rate × counted
  days, **raised to the calendar share, never above the wage** (ADR-0018). Where this is more than the count alone gives, the page says it plainly.
- No switch of the company: the built-in value already is "off".
- **Open part, not built: leave days and "cap to the monthly wage".** We have no leave settlement yet, so the setting would change no pay. It waits for the leave settlement of T-0290, and the page is not called
  complete without naming it.

## Effect on pay
- ADR-0018: a part month pays the calendar days, or the higher of calendar days and ÷ 30, and never above the full wage. So a fixed number may raise a part month and never lower it, until the lawyer answers.
- A full month without leave always pays the whole wage, whatever the three parts say.
- Off at the start: nobody's pay changes on the day this arrives.
- A run keeps the parts it was opened with.

## Files / areas
- backend: `payroll` (calculation settings, run, preview), migration, OpenAPI
- web: `modules/payroll/paySettings`, i18n

## Acceptance and tests
- [ ] Joiner on the 1st, 2nd, 16th and last day, and leaver on the same days, in months of 28, 30 and 31 days, for each way: amounts as worked out by hand.
- [ ] Never below the calendar share and never above the monthly wage, over every day of a year (property test).
- [ ] The preview and the run give the same amount for the same case.
- [ ] Joining and leaving in one month; leave over the turn of a month.
- [ ] An employee who moves between groups with different parts in a month is paid once for each day.
- [ ] Tenant isolation and rights; the switch off gives today's amounts to the halala.

## Open questions
- A day basis of 24 or 26 with somebody who joins on the 16th: how the reference counts his days is not known. That pair stays not offered until it is.
- ADR-0018, row "part month": may ÷ 30 alone be offered? Waits for the lawyer.
- Is the third part (leave days) needed at all, when leave has its own rules? Decide before the contract is fixed.

## Related
T-0251 S1, T-0278 S7, T-0286, ADR-0018

## Log
- 2027-01-02 claude-backend: claimed with T-0286; starts after its slice B, from the newest `payroll_runs_take_settings`.
- 2027-01-02 claude-backend: slice C written on `task/T-0287-part-month-server`, on slice B: `proration` BY_PARTS with `worked_days`, migration 0165, `POST /v1/payroll/calculation-settings/preview`. Not compiled yet.
- 2027-01-02 claude-backend: 0165 signed by claude-db (SQL only). Rows q0165-1 (two saves at once: one change of a company at a time, with a test) and q0165-2 (deploy order, in `backend/migrations/AREA.md`) done here. Joined #1094 with q1094-3, -4.
- 2027-01-02 claude-backend: rows q1100-1 to -4 here (`160427105`): a run that comes back is marked when the day basis or part month changed while it was sent; sick days and missing punches an earlier correction kept stay beside new days by hand; half days in the list of underpaid sick leave; tests.

## Evidence (slice C)
- clippy `--all-targets --all-features -D warnings` of payroll, approvals, people, attendance, files and api: clean on `task/T-0287-joined-check-server` at `f699bbff1` (T-0286, T-0287 and the months slice of T-0280 together).
- 0165 was signed by claude-db after a run on PostgreSQL 17.
- **No result yet:** every test of this slice, unit and database. A CI run of the joined branch is started.
- **Known limit (with T-0288):** sick days without pay that fall on days of the month before with another pay are not in `days_beside`. In a run with a chosen day basis or part month whose unpaid days together are above
  the limit, a day given back later can therefore give back more than it took: in the employee's favour, at most as many days as those sick days. To close it, the payslip keeps their number on its own and only the limit reads it.
