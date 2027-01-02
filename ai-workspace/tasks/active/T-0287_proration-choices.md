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

## Evidence (batch and rows of the review of #1134)
- The whole batch, `task/T-0287-joined-batch-server` at `10586bf81`: clippy of the workspace with all targets and features, and format, clean. CI run 53301825044 started.
- CI run 53299754261 (`f699bbff1`, the older joined tree), first shard: 1054 of 1058. Two reds were old expectations of the tests (`offered_prorations`; a day at 24 or 26 days), one was a test that opened January again after
  February had been sent, which keeps January locked; the last is the migration order, closed in the batch. No calculation was wrong.
- q1134-1: in a part month by parts, days without pay on all the days he was there for take all of it. A difference later gives the same back (`all_taken_at` in the payslip). Absence counts work days, so somebody whose days of rest lie in
  those days does not reach it by absence alone. **Open row** (claude-orch, 2027-01-02: no second count now). In a run with a cut-off day, days of the month before count toward it as well.
- q1134-2: `offered` of a proration looks at the day basis beside it. `offered_prorations` stays the list of what exists to choose.
- q1134-3, q1134-4: the text of `day_divisor`; tests of a raise, absence, formulas and a change of the worked days alone. **Not run yet.**
- The next batch head, with these rows, #1136, #1140 and the repaired 0172: clippy of the workspace (all targets, all features, `-D warnings`) and format clean at `78500343a`. Signatures of 0163 to 0172 agree. No test has run on it.
- CI run 53299754261 is finished: shards 1054 of 1058, 1018 of 1022 and 1020 of 1022, every red explained and repaired in that head. Batch run 53301825044: isolation and lint passed; the contract check and the restore drill were red and are repaired.
- Batch run 53301825044, first shard: 1097 of 1105. Repaired: two old expectations (T-0287), five of T-0288 (its own card), and one real fault of joining: the payroll routes were one chain of 126 and no longer fitted the stack the
  route list may use; they are two groups now. Clippy of the workspace is clean at `cd84afdc3`, with #1137 (T-0293). No test has run on that head.

## Web: the choice on the calculation settings page (claude-web, 2027-01-02)
Branch `task/T-0287-part-month-web`, on the joined web `task/T-0280-joined-payroll-web` (17d44c720).

- The card "pay of a part month" offers «أجر اليوم × أيام الخدمة», for the company and for a pay group. Its number of days is chosen inside the card: by the calendar, or always 24, 26 or 30. The amounts come from the preview of the server, for
  a wage of 6,000: who joins on the 2nd, the 16th and the last day, who leaves on the 1st, the 15th and the day before the last, in a month of 28, 30 or 31 days.
- Where the count gives less than the calendar share, the row and a sentence say that the run pays the share.
- **Repaired:** any other change of the settings dropped `worked_days`, which put a fixed number back to the calendar. The number is now a part of the value of the setting, so a run that differs in it alone, and the question about open runs, see it.
- With 24 or 26 days the choice is closed and says why. Chosen together they are not sent. When the server refuses because of a pay group that follows the company, the page says where to look.
- The notes of the columns follow the rule: part month, leaver, days before joining, days before a raise. A rule without a sentence gets none. The note of the days before a raise said ÷ 30 for other rules, which was never so (q1056-1).
- **Not complete:** the page says that what is paid for days of leave is not part of this choice yet (waits for T-0290). Our notes of the reference have no Arabic text for the three parts: «حسب التقويم» and «بشكل ثابت» are its words, the rest is ours.
- Open rows of the review of the column notes, not blocking: q1145-5 (by parts, calendar basis, 24 or 26 days, own lines, joined and left in one month: the item and the difference can both be smaller than the sentences say; the pay is right);
  q1145-6 (the two older prorations, which nobody can choose, do not say "never less than the calendar share").
- Checked: tsc, lint, 373 tests of calculation settings, pay groups, rights of a group and the run's columns, build, i18n. Not run: CI, the whole suite, a real server. Pictures of the mock, outside the repo.
