# T-0286 — Day basis: calendar days, and 24 or 26 fixed days

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | A company, or one pay group, chooses by how many days the monthly wage is divided |
| Role | claude-backend → claude-web |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P2 |
| Size | L |
| Depends on | ADR-0018; slice B: T-0288 S1 (0154); T-0287 uses it |
| Reviewer | claude-qa |
| Branch | `task/T-0286-day-basis-server` (slice A) |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
A company can choose what the wage of one day is: the month divided by 30 (today, and the value a company starts with), by the real days of the month, or by 24 or 26
fixed days. The last three are options that somebody chooses; none of them is ever the value a company starts with or is moved to.

## Scope
- In: `CALENDAR_DAYS` offered once every place that prices a day outside the run follows the setting: corrections of an earlier payslip, the sick leave review, attendance differences of an earlier month, the days shown on the payslip.
- In: 24 and 26 fixed days, with the limit of ADR-0018 in place (claude-orch, 2027-01-02). Lifting the limit waits for the lawyer row below.
- In: web: the choice on the calculation settings page, for the company and for one group, with a worked example and the warning below.
- Out: how a part month is paid (T-0287); any other number of days.

## Contract draft
`day_basis` of the calculation settings gets `DAYS_24` and `DAYS_26` beside `DAYS_30` and `CALENDAR_DAYS`. The list of offered values comes from the server, as today;
a value that is not offered stays 400 `NOT_OFFERED`.

Each offered value carries `day_cost { deducted_above_thirtieth: boolean, months: int[] }`, worked out by the calculation itself and before the limit lowers it, so the
page does not guess. Same calls and rights as the calculation settings of today. The settings get a `version` and take an optional `expected_version` (409 `STALE_VERSION`).

**Runs (decided by claude-orch, 2027-01-02).** A run that was never sent takes the new choice, for the day basis and the part month only, and is marked for a new
calculation; the page asks before saving and names the open runs. A run that was sent or approved keeps its rules; one that was sent back before it was locked takes those in
force; one that was ever locked keeps its rules, also after a reopening. Corrections and later differences use the rules of the run of the month the day belongs to.

**One rule for the price of a day**

| What | Divided by |
|---|---|
| A day or a minute taken off | the larger of 30 and the chosen basis; with a base of the item's own: the chosen basis, then at most the full wage ÷ 30 |
| A day added, an hour of overtime | the smaller of 30 and the chosen basis (the hours of the day come from the hour policy, T-0285) |

**Lawyer row (must be answered before the limit of 1/30 is lifted)**

| Question | Why | Until then |
|---|---|---|
| May a day of absence or unpaid leave cost more than 1/30 of the monthly wage, when the company divides by 24 or 26 working days? | 1/26 is about 15 % and 1/24 is 25 % more than 1/30, and a month of absence would pass the month's wage | offered, and the limit of ADR-0018 holds |

**Warning on the page:** wherever a day's deduction under the chosen basis would be above 1/30 of the full wage, the page says so beside the choice, before saving, with the two
amounts for the example employee, and says what the run does about it.

## Effect on pay
- ADR-0018 as it stands: a deducted day is lowered to full wage ÷ 30 and a paid day is raised to it. So with 24, 26 or a February of 28 days the deduction does not get dearer than today unless the ADR is changed after the lawyer's answer. The page must say that too, or the choice looks broken.
- 24 or 26 days make a paid day and an hour of overtime dearer. That is allowed.
- With 31 calendar days an absence becomes cheaper than today.
- Nobody's pay changes on the day this arrives.

## Slices
| Slice | What | Migration | State |
|---|---|---|---|
| A | Repairs with nothing offered: the two divisors, overtime, the four places that did not read the run's rules (d868-1), q1056-1, and no part month below its calendar share. Amounts of the built-in rules saved before and compared after | none | built, draft PR; not reviewed, no CI run yet |
| B | Calendar days, 24 and 26 offered; open runs follow; the cap of all unpaid days of a month for runs with a chosen basis (q953-2 stays its own row for everybody else) | 0164 | written, not compiled; on T-0288 S1 |
| Web | The choice, the example, the warning, the question before saving | — | claude-web, after B |

The part month stays by calendar in B; T-0287 adds it. The setting is called complete only after that.

## For the web slice (goes out with B)
Everything comes from `GET` / `PUT` of the calculation settings, for the company and for one group; the page works nothing out itself.

**Offer**
- The day basis as a list of `offered_day_bases`: 30 days, calendar days, 24, 26. For a group also "as the company" (`day_basis` null; `day_basis_inherited` says so now).
- `calcSettingsModel.ts` lists only DAYS_30 and CALENDAR_DAYS today: add the other two, or they stay hidden.
- Beside each choice, from `day_basis_choices[].day_cost.by_month`, what one day costs in a month of 28, 30 and 31 days: full wage / `taken_off` for a day off, full wage / `added` for a day added, with an example wage.

**Say**
- When `deducted_above_thirtieth` is true: by this basis alone a day off would cost more than 1/30 of the wage in months of `months` days; the run lowers it to 1/30. Show both amounts (wage / `chosen` and wage / `taken_off`). True for 24 and 26 in every month and for calendar days in 28 and 29; never for 30.
- With 24, 26 and a short month a day added and an hour of overtime get dearer; with calendar days a day off in a month of 31 gets cheaper.
- Before saving a changed `day_basis` or `proration`: name the runs of `open_runs` whose `follows_day_basis` / `follows_proration` is true (month, group, trial or not), and ask. CALCULATED ones must be calculated again; DRAFT ones take it at once. No such run: no question. Sent and closed months never change.
- 409 `expected_version` STALE_VERSION: somebody changed it meanwhile; read again and show the new values, never save over them.

**Send**
- `expected_version` = the `version` that was read, and every other value that was stated (null = inherited), because PUT replaces all.

**Refusals of a payslip correction** (the correction form of a closed month; each names the other run as `<name>:<YYYY-MM>`)
- 409 `draft.lines` DAYS_BESIDE_SETTLED_DAY (`settled_month`): another salary already settled a day of this month, and that day is worth another amount once the days taken off by hand change. Way on: correct the whole month at the pay of today without keeping or typing a part of the pay, or leave those days and type the amount that is still owed; when that run is not locked yet, send it back first.
- 409 `draft.start_from` DAY_IN_SENT_RUN (`sent_month`): a salary run that is sent or approved pays a changed day of this month at the price from before this correction. Way on: lock that run first, or send it back, then correct this month.
- 409 `status` DAY_PRICED (`priced_month`, when a correction is taken back): a salary run already paid a changed day of this month at the price of this correction, so taking it back would leave that day wrong. Way on: send that run back if it is not locked; after its lock make a new correction instead.
- 400 `draft.keep[n]` MOVES_WITH_DAYS_BY_HAND: a line of absence, missing punch, unpaid or sick leave cannot stay as it was paid while the days taken off by hand change. Way on: do not keep that line.

**Hide**
- The part month as a choice: only the calendar is offered (`offered_prorations`), T-0287 adds the rest.
- Nothing may say that overtime is as in the reference: it is not confirmed.

## Files / areas
- backend: `payroll` (calculation settings, run, corrections, settlement check), `leave` (sick leave review), migration for the allowed values, OpenAPI
- web: `modules/payroll/paySettings`, i18n

## Acceptance and tests
- [ ] A month of 28, 30 and 31 days with one day of absence, one of unpaid leave and one hour of overtime, for each basis: amounts as worked out by hand.
- [ ] All days of a month absent never cost more than the month's wage, for each basis.
- [ ] A deducted day is never above full wage ÷ 30, and the line of the run says when it was lowered.
- [ ] A correction of an earlier month uses the basis that month's run had.
- [ ] A company that never opens the page keeps 30 days; the start value is 30 for a new company too.
- [x] Web: the warning appears for 24 and 26 and for calendar days in a February, and not for 30.

## Open questions
- **Overtime is not confirmed:** it follows the chosen basis, at most 30 (claude-orch, 2027-01-02). The reference's own figure is not known yet; if it is another, one line changes, `DayPrice::added` where the hour is priced.
- The lawyer row above.
- Do 24 and 26 also count for the value of a leave day at the end of service? Proposal: no, the settlement keeps its own rules (Arts. 77, 84, 111).

## Related
T-0251 S1, T-0280, T-0287, ADR-0018

## Log
- 2027-01-02 claude-backend: claimed; cut approved by claude-orch; slice A started on `8e629e9f4`.
- 2027-01-02 claude-backend: slice A built on `task/T-0286-day-basis-server`.
- 2027-01-02 claude-backend: slice B written on `task/T-0286-day-basis-choices-server`; rows of the review of slice A: q1085-1, -2, -4 and -5 go with it, q1085-3 is a pull request of its own.
- 2027-01-02 claude-web: claimed the web slice; built on `task/T-0286-day-basis-choices-web`, on top of #1100.

## Evidence (slice A)
- 674 months saved with the code of `e34a789e4` (`payroll/tests/saved_amounts/built_in_rules.txt`), compared after the change: equal to the halala.
- Local: 129 tests of the touched payroll modules pass; clippy of payroll, reports and files with `-D warnings` is clean.
- **Not run:** database tests (two in `calculation_settings_db.rs` have new expected amounts), the contract check, isolation, the whole workspace, CI.
- For slice B: the texts of `proration` in the contract still describe the plain counts and do not say that the calendar share is the least; change them when the values are offered.

## Evidence (q1085-3 and slice B)
- q1085-3, #1094: two saved rows moved on purpose, 676 equal; 11 tests and clippy of payroll and files pass. No database tests, no CI run.
- Slice B, draft PR #1100: format and clippy of the workspace passed in CI run 53286025448 at `fb180df97`. Rows q1094-5 and -6 of the last look at #1094 are done here.
- CI run 53287422356 at `f19306387`, with the database: shards 1019 of 1021, 990 of 995 and 990 of 990; the reds are repaired in `46ae98203`, but for the migration order test, which waits for 0163.
- `46ae98203`: approved subject to CI. Its own tree has had no run; it was linted inside `task/T-0287-joined-check-server`, clean.
- Rows q1100-1 to -4 of that review are in the branch of T-0287.

## Evidence (web slice)
- `payroll/calcSettings`: two cards, the calendar first, then a fixed number of days with a small list (30, 24, 26) inside; an example for a salary of 6,000 from the divisors the server sends; the warning; the question with the open runs, only when the change reaches one; after the save, links to the runs to calculate again. `expected_version` goes with every save, also from the table drawer of the run.
- Somebody else saved first: nothing is saved over it, the page shows what holds now.
- Corrections: the four refusals above and CHANGED_DAY_UNKNOWN have their sentence with the month and the status of the run, and a button that takes the refused part out of the draft where that helps.
- "By parts" (slice C) is not offered and not named; it gets a card of its own in `DayBasisChoice.tsx`.
- Local: typecheck, lint, build, 32 word tests; 268 tests of the settings, corrections, pay groups and settings pages, and the run tools and column rules. Pictures of the mock in Arabic, English and on a phone.
- **Not run:** a real server, CI, the whole web suite.
