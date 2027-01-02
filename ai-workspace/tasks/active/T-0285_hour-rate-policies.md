# T-0285 — Hour rate policies: hours a day per group of employees

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | Named policies with the hours of a day, one of them the default |
| Role | claude-backend → claude-web |
| Owner | claude-backend |
| Status | IN PROGRESS (server) |
| Priority | P1 |
| Size | L |
| Depends on | T-0280 S3, ADR-0018 |
| Reviewer | claude-qa |
| Branch | `task/T-0285-hour-policies-server` (from #1048's head) |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |
| Source | Build sheet of the pay group settings (private, with claude-orch) |

## Goal
A company with more than one length of working day can price an hour for each group of employees. This is S5 of T-0280, written out as its own card because it changes pay.

**Today (corrected, s6b-4):** no number of hours holds for the company. The day is the contract's: weekly hours ÷ the work days of his week. `payroll.overtime_day_hours` is a choice, not a number: overtime counts at
most 8 of those hours (EIGHT_OR_CONTRACT, built in), or all of them (CONTRACT). That setting stays and holds for whoever has no policy.

## Scope
- In: policies with a name, hours a day, at most one default, and their employees. Without a default: as in the contract.
- In: the run, the estimate and the formula variable `hours_in_day` read the policy of the employee.
- In: web: first tab of the attendance policies page: table, form, employees of a policy, delete.
- Out: overtime rates by sort of day (T-0280 S3); working hours of the schedule (attendance).

## Contract (as built)
`HourPolicy { id, name_ar, name_en|null, hours, is_default, member_count, version }`; `hours` whole, 3 to 12. (Changed from `hours_minutes`: whole hours only, so the number says itself.)

| Call | What |
|---|---|
| `GET /v1/payroll/hour-policies` | `items` by hours, with `may_change`. Empty, or none the default = the contract decides; the web shows that as the first row |
| `POST /v1/payroll/hour-policies` | `name_ar`, `name_en`, `hours`, `is_default`, `employee_ids[]` or `all_employees: true` (everybody active now) |
| `PUT /v1/payroll/hour-policies/{id}` | names, hours, `is_default`, `add_employee_ids[]`, `remove_employee_ids[]` or `all_employees`, `expected_version`. Who is not named stays |
| `DELETE /v1/payroll/hour-policies/{id}?expected_version=` | its employees go to the default, else to their contract; 409 `policy_id` DEFAULT_POLICY for the default: take the default off it first |
| `GET /v1/payroll/hour-policies/employees?policy_id=&q=` | paged. Without `policy_id`: every active employee with the policy he was placed in, for choosing. With it: the employees of that policy |

POST and PUT answer `{ policy, moved[] }`; `moved` = who left another policy for this one, and which. 409 NAME_TAKEN (`name_ar`, `name_en`), HOURS_TAKEN, STALE_VERSION. Making one the default takes it off the other;
`is_default: false` on the default goes back to the contract. Read `payroll.run.read`, change `payroll.component.manage`.
On the payslip line: `overtime.policy_hours` and `overtime.raised_to`, only with a policy; `facts.attendance.rates.policy_hours`.

## Effect on pay
- **Nothing changes until the company adds a policy and gives it somebody.**
- Overtime: base ÷ 30 ÷ the hours of the policy, at most 8 of them, and never below what the law gives for his contract's day (at most 8 hours; 150 %). The company's choice of the overtime day does not count for him.
- Lateness, early leave and short hours: base ÷ days ÷ the hours of the policy **or of his real day, whichever is longer**: an hour late never costs more than an hour of his day. A shorter policy makes overtime dearer, never lateness.
- The formula variable `hours_in_day` is the hours of the policy.
- A change marks the calculated runs for a new calculation. A run that was sent, or was ever locked, keeps its hours, and so do its corrections and later differences.

Worked out by hand (7,200.00 a month, all basic, contract day 8 hours; 2 hours of overtime, 1 hour late):

| Policy | Overtime | Late |
|---|---|---|
| none, or 8 | 7,200 ÷ 30 ÷ 8 × 1.5 × 2 = 90.00 | 30.00 |
| 6 | 7,200 ÷ 30 ÷ 6 × 1.5 × 2 = 120.00 | 30.00 (÷ 8, his real day) |
| 12 | 90.00 (8 of 12 count) | 7,200 ÷ 30 ÷ 12 = 20.00 |
| 12, contract day 6 | 120.00 (raised to the law) | 20.00 |

## Files / areas
- backend: `payroll` (policies, run, estimate, formula variable), migration 0150, OpenAPI
- web: `modules/payroll/paySettings`, i18n

## Acceptance and tests
- [ ] One employee with a 6 hour policy and one with a 12 hour policy, same wage, two hours of overtime and one hour of lateness: amounts as worked out by hand in the test.
- [ ] With 12 hours the overtime equals that of 8 hours.
- [ ] Without a policy, and after the last one is taken away, a run gives the same payslips as before.
- [ ] Two requests that make a default at the same moment leave one default; the company can have none.
- [ ] An employee is never in two policies; deleting a policy moves its employees to the default, else to the contract.
- [ ] A locked and reopened run keeps the old hours.
- [ ] Tenant isolation on both tables; rights on every call.

## Decided, and open
- Decided (claude-orch, 2027-01-02): the default is "as in the contract"; overtime at most 8 and never below the law; lateness never more than by his real day.
- Built: the real day is the contract's (weekly hours ÷ work days), as every late minute is priced today. Open: the hours of his schedule on that very day would be exact for somebody with days of different length. That is a
  change for everybody, with or without a policy, so it is not part of this card.
- Built: a new employee is in no policy by himself; the default, else his contract, holds for him.
- Web (claude-web, 2027-01-02), branch `task/T-0285-hour-policies-web`:
  - [x] Top of the first tab of the attendance policies page: table, form, employees, delete; "as in the contract" is the first row while no policy is the default. The setting of the overtime day stays below it and says for whom it holds.
  - [x] Of the people only the changes are sent; who leaves another policy is said before and after. After a lost answer, a change of somebody else or a deleted policy, what was typed stays.
  - [x] q1060-1: the payslip explains the overtime hour by the hours of the policy (`policy_hours`), and says when the amount was raised to the law (`raised_to`).
  - [x] q1060-2, -3: the form and the page say that pay items whose formula uses the hours of a day change too, and that a move counts for every whole month not sent yet.
  - [x] q1048-3: a number of people the server does not say is shown as not counted.
  - [ ] A real server: nothing was run against one.
  - Checks on 51cc20d7f with the web: full web suite 283 files, 5,174 tests; i18n 32; typecheck, lint, build. Mock data only, CI not run. Pictures (ar/en, 1440/390) are with claude-web, taken before the two sentences of q1060-2 and -3 were added.

## Hand-off (always current)
Server, draft PR from `task/T-0285-hour-policies-server` on #1048. Migration 0150 (its row in the payroll AREA.md; the signature of claude-db is open).
- Ran here: clippy of the workspace, contract check, payroll `--lib` (291) and five database suites. Isolation, matrix and migrations: CI.
- Tests: `payroll/tests/hour_policies_db.rs` (3: the amounts of the table, the sent and the locked and reopened run, moves, default, delete, versions, two writers, another company), two unit tests in
  `calc.rs`, one in `attendance_difference.rs`; rows in the permission matrix and the isolation suite.
- With it, q1048-3: `people_count` of the months overview is null for a month after the one the group runs next, for a reader without `payroll.run.manage` or `people.employee.read`. The web takes it as a number in
  `payroll/landing/landingData.ts`: claude-web adapts it in the web part.
- With the editor of the overtime formula (T-0280 S3n): `hours_in_day` of a whole formula is the hours of the policy, at most 8, and the legal floor holds as for everybody.
- Merged with the joined branch of 0143 to 0147. Here as well: q1032-6, q1032-7, q1034-8 (card T-0284).
- Review of #1060: approved at 85883d855, 0150 signed. Rows: q1060-2 and -3 are in the text of the API (a policy also changes an allowance whose formula uses the hours of a day; a move counts for the whole of every month
  not yet sent), q1060-4 in `hour_policies_db` (changed between sending and lock) and `sheet_pay_db` (lateness through a run), q1060-5 in AREA.md.
- **Deploy note and step for the release list (q1060-6), T-0285 (0150).** 1. Replace every api and worker, 2. see that none of the release before runs, 3. only then may any company add an hour policy, and the web part of T-0285 is
  live by then (today's page explains the overtime hour from `day_rule`, which is false for somebody with a policy, q1060-1). The release before prices a run without policies. Nothing in the program enforces it.
- Next: CI on the merged head; web part.
- 2027-01-02 claude-web (branch `task/T-0285-hour-rate-and-exempt-words-web`, on the web of T-0286): the page says what the hour rate prices, and shows an example that follows the days of the chosen pay group; the names of the
  button and the columns; on the exemption tab the number in the title, the counter of the chosen and the order of the columns. Web only, mock data.
- 2027-01-02 claude-web (branch `task/T-0285-fifth-web-batch`): web tests no longer go red by timing. `findBy…`/`waitFor` wait 5 s (was 1 s), a test may take 20 s (was 5 s), and shorter limits of single tests are gone.
  `payoutWay.test.tsx:61` had another cause: it read a sentence that comes only once it is known who reads the loan. Proved by answering `/v1/leave/me` 300 ms late; the same in 9 more tests of loans, repaired.
  Whole web suite on this Mac, two workers: 752 s before (main 96ddad4d1, 6443 tests), 743 s after (29c553cd4 with this, 6482 tests), all green.

## Related
T-0280 S5, T-0251, ADR-0018
