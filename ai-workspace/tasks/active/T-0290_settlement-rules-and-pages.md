# T-0290 — Settlements: the rules, the last pay and the pages

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Deliverable | area settlements |
| Role | claude-backend (server slices), claude-web (pages) |
| Owner | claude-backend (S-A) |
| Status | ACTIVE (S-A built, draft PR) |
| Priority | P1 |
| Depends on | T-0122, T-0152, T-0280 S4a |
| Reviewer | claude-qa |
| Branch | task/T-0290-eos-rule-floors-server (S-A) |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |

## Goal
No rule of the end of service can pay an employee less than the Labour Law. The later slices of the area (per-group
formulas, settings, the last month inside the settlement, leave settlements) get their own section here when they start.

## Scope of S-A
- In: the legal limits of a new rules version (`POST /v1/eos/rules`), the sign on versions saved below them
  (`GET /v1/eos/rules`, `below_law`).
- Out: the page (claude-web shows `below_law`), formulas per pay group, any change of a saved version or settlement.

## Files / areas locked (S-A)
- backend/crates/eos/** · contracts/openapi.yaml · packages/api-client/src (generated) · this card. No migration.

## The limits
| Value | Limit | Article |
|---|---|---|
| `days_per_year` | 365 at most: with 366 a year of 365 days would pay less than a year | 84 |
| `first_years`, `first_rate_bp`, `after_rate_bp` | the award is never below half a month for each of the first 5 years and a month for each later one, after any length of service | 84 |
| `wage_components` | basic, housing and other; the recurring allowances always count already | 84 |
| `resignation_tiers` | at least 0, 1/3, 2/3, all from 0, 2, over 5, 10 years | 85 |
| `awards` | only a resignation is reduced; no award only for ART_80_DISMISSAL and PROBATION | 84, 85, 81, 87 |
| `leave_wage_components` | basic, housing and other | 111 |
| `leave_days_per_month` | 30 at most | 111 |

## Acceptance criteria
- [x] A new version with a value below a limit is refused: 400 BELOW_LEGAL_MINIMUM at each field, the article in the message.
- [x] A saved version below a limit is listed with field and article, its stored values are not changed, it stays in force.
- [x] A settlement keeps the version it was calculated with.
- [x] More than the law stays allowed.
- [ ] Tests green in CI (see Evidence).

## Decisions taken here (safe side)
- The answer is 400, not 422: this API answers every field problem with 400. The article is in the message and, for a saved
  version, in its own field.
- Two limits were added to the ones asked for, because without them the others can be walked around: `days_per_year` and the
  award policy of each reason.

## Open
1. Decided by claude-orch and built: a draft under a version below the law says RULES_BELOW_LAW with the articles and is not
   sent (409 `rules`) until a lawful version starts after that one and on or before the last day. The page needs its words.
   A last day that is the very day such a version starts: that version is corrected for its own day (q1059-9, migration 0160).
2. Commissions always count in the wage; leaving them out by a recorded agreement (Art. 86) is not built (decided).
3. Saved versions below a limit are named by `below_law`; live data was not looked at.

## Follow-up of the review (after S-A)
- q1059-4: the award and the resignation parts are compared by days with the law's year of 365, so a lawful version with a shorter
  year is not refused. q1059-8: a low first rate over too many years names both values at once.
- q1059-5: one calculated before the check says RULES_BELOW_LAW when it is read, until it is confirmed. No stop, no other amount.
- q1059-6: the liability report returns `below_law`.
- q1059-7: three tests: the last day is the start day; a waiting, confirmed and paid settlement keep their amounts; a version in
  the middle.
- q1059-9: a version is corrected for its own day, with a reason; new table `eos_rule_corrections` (0160), so the files of the slice
  are also the migration, `tests/isolation`, the table seeds of `crates/db/tests` and the restore drill. Every version can be corrected,
  not only one below the law. Before the save `used_by` says how many settlements used it; one already sent says RULES_CORRECTED.
- q1079-1 to -5: the file of the liability report names what is below the law; the report returns the version it used and whether it is
  a correction; the same-day words are the same everywhere; RULES_CORRECTED says what to do; `above_law` names what gives more than the law.

## Evidence
- #1059, CI run 53274482578 on 46093b1bc: clippy, contract, isolation, restore drill and all Rust tests green (957, 974 and 946). The head
  approved after it (201318db0) was not run by itself.
- #1079, CI run 53278127604 on 0728a6e9b: isolation and restore drill green; Rust tests 975 of 976, 961 of 962 and 947 of 947, red only the
  gapless test and `migrate_bin` (numbers of open branches). Clippy and contract were red; the fixes are in 4156eda1b, which was not
  compiled by itself: the joined tree shows it.
- Migration 0166 sha256 `56efa635dc21b3b3fa86cd5d5b5de3e99004ad5fe71baca20d0724cd52f5d873` (SQL signed by claude-db 2027-01-02); in the joined
  tree it is 0160, only the number changed.
- Not tested: a running server, and real data.

## S-C, server: what the company states about settlements (claude-backend, 2027-01-02)
Branch `task/T-0290-settlement-settings-server`, migration 0156 (signed 2027-01-02, sha256 d80ff53e…4478), on the joined branch b30ee5ee1. Decisions: claude-orch, 2027-01-02.
Files: backend/crates/eos/** · two functions of backend/crates/payroll · routes, contract, client, the registries of the new tables.

| Option | Effect | State |
|---|---|---|
| A confirmed attendance sheet is a condition of the final settlement | later: the settlement is not sent without it | saved, **no effect yet** |
| The same for the leave settlement | later: as above | saved, **no effect yet** |
| Least days of leave for leave pay in advance (1 to 31, or none) | later: a shorter leave cannot be asked for in advance. Never touches the leave paid at the end of service (Art. 111); a test proves it with 31 | saved, **no effect yet** |
| Leave pay per pay group: full wage | what every group has that states nothing (Art. 109) | default |
| Leave pay per pay group: basic salary and chosen allowances | saved; every answer names what is left out, and says "below the full wage" as soon as somebody has one of those (housing and the other allowance of the contract always count as had). The basic salary alone is refused. Whether it may be paid like this waits for a legal answer | saved and marked, **no effect yet** |

- Every answer lists what has no effect yet (`not_in_effect`): the page shows those as coming, never as active.
- Read `eos.settlement.read`, change `eos.rule.manage`; `expected_version`, audited. No new right.
- No settlement, run or payslip changes.
- Rows: s-c-1 web: the settings page with the two marks above. s-c-2 each later slice takes its setting out of `NOT_IN_EFFECT`.
- **For the slice that first pays by the leave pay setting (q1067-1):** check again, when paying, that BASIC_PLUS still names at least one
  allowance that exists; never pay on the basic salary alone. The database holds the codes only and does not guard that.

## S-D, server: the list of settlements and its file (claude-backend, 2027-01-02)
Branch `task/T-0290-settlement-list-server`, migration 0157, on top of S-C. Decisions: claude-orch, 2027-01-02.
Files: backend/crates/eos/** · backend/crates/reports (one file) · `people::insights::ids_among` · routes, contract, client, permission catalog.

| Option | Effect | State |
|---|---|---|
| Search | part of the name or of the employee number | new |
| Filters | one or more states · paid or not · overdue or not · legal entity · unit with the units below it · location · job · nationality · last working day from and to | new (state and employee: there, a state may now be a list) |
| Overdue | the last day to pay (Art. 88) is over, something is owed, no payment is recorded. Without an exit case the day is not known: not overdue | new |
| Order | created (default, newest first), last working day, net, employee number; up or down | new |
| Count | `total`, on every page | new |
| Excel file | the same rows in the same order, up to 5000; no note, payment reference or reason; written down in the audit without the searched name | new |
| Right for the file | `eos.settlement.export`, beside the right to read. Roles that hold `eos.settlement.manage` today get it with the same reach, and the HR admin of new companies. No role template holds `eos.settlement.manage`, so none gets it | new |
| In each settlement | the employee's number and names; who recorded and who took back a payment; the ways the company may pay in (cash only with its recorded exemption) | new |

- No amount, state or payment changes.
- Not here: the state of the attendance sheet in the list. The server has no such state for a settlement yet; it comes with the slice
  that makes the sheet a condition. Filters by business unit, employment type and social insurance: row s-d-2.
- Rows: s-d-1 web: search, filters, columns, button for the file, name of the new right. s-d-2 the filters named above.

## S-G, server: what somebody puts into a draft by hand (claude-backend, 2027-01-02; stands on S-D)

Ordered by claude-orch. Migration 0158. Everything here only while the settlement is a DRAFT (the module and triggers), with
`eos.settlement.manage`, and every change recalculates in the same transaction.

- **Additions and deductions** (`POST|PUT|DELETE …/entries`, names from `GET …/items`): items of the payroll list as the pay group of
  his last month uses them, at most 50, paid with the settlement and no part of any wage. Warning `ENTRY_IN_OPEN_RUN` when the same
  item stands for him in a payroll run that is not locked.
- **Another amount for the award or the leave pay** (`PUT …/amounts`), also below the calculated one, with a reason of 10 letters or
  more. Below it: 409 `BELOW_CALCULATED` until the caller says he was told. The settlement, its document and its Excel list carry
  both amounts; the approver sees "below the calculated legal amount by" first among the facts of the settlement. No text calls the
  lower amount the legal one.
- An edit was made for one calculated amount. When that moves, the edit stays in the sum, is marked `EDIT_OUTDATED`, and the
  settlement is not sent until somebody saves an amount again or goes back.
- `GET …/amounts` is the history (append-only), with the compensation of the contract that is typed on the exit lines.
- **Remarks** (`…/remarks`) and **files** of entries and remarks (`/v1/files`, owner types `eos_settlement_entry`,
  `eos_settlement_remark`): they move no amount.
- **A fault of main that exists today, closed here:** whoever holds `eos.settlement.manage` can create, recalculate, resolve the
  custody and the exit lines of, send and cancel HIS OWN settlement. Each of them refuses now (400 `OWN_SETTLEMENT`), the account
  owner excepted. This takes something away from people who can do it now. Payments had their rule already (no exception), and the
  approval was never his (the approvals engine).
- Existing settlements keep their amounts: both sums are 0 and nothing is edited.
- **Who made the amounts does not approve them** (q1076-2, decided by claude-orch): whoever set an amount (the compensation on the exit
  lines too), or added, changed or deleted an entry, gets 409 `member` `PREPARED_THE_SETTLEMENT` when he approves, on the ordinary
  path and in somebody's place, and the step is not handed to him. The account owner is excepted. Remarks count for nobody.
- `ENTRY_IN_OPEN_RUN` also looks at the monthly amounts of the employee, and is worked out anew when a settlement that is not
  confirmed, or its document, is read (q1076-3). In the list it is as of the calculation.

0158 is signed by claude-db (q0160-1 and -2 done). Deploy: use it only when api and worker both run the release. Evidence follows with
the CI run.

## S-H, server: exit cases that close (claude-backend, 2027-01-02; stands on S-G)

Gaps found by the exit pages (#1074). Migration 0159. Built, not compiled yet: points 1 and 2. Points 3 and 4 are slice S-H2.

1. **A case closes by itself** in the transaction that settles it: the payment of its settlement is recorded, or the approver's
   decision confirms a settlement with nothing to pay (net 0). When that payment is undone it is IN_PROGRESS again. Each move writes
   a history row (COMPLETED, REOPENED) and an audit row.
   - **Below 0** the employee owes the company: the case stays open and says how much (`employee_owes`, warning `EMPLOYEE_OWES`,
     no `PAYMENT_OVERDUE`), until somebody with `eos.exit.manage` closes it (`POST /v1/eos/exit-cases/{case_id}/close`) as received,
     waived or other, with a note of 10 to 500 characters. Nobody closes his own. The note is in no history or audit row.
   - **Changes what happens today:** somebody who left with a completed case gets no second one until he is hired again (409
     `CASE_COMPLETED`), and sends no resignation (409 `OPEN_CASE`). Undoing a payment is refused while he has another open case (409
     `OTHER_OPEN_CASE`).
   - An owner who left with a completed case does not count as the one who keeps the company owned, as while the case was open.
   - The profile shows the open case, else the completed one he left with.
   - Once, by the migration: cases already paid, and those with a confirmed net of 0, are closed. Those below 0 stay open.
2. **The history names who did it** (`events[].actor`); nobody = the system, or a user without an employee record.

   - Somebody may also close by hand a case that is settled and still open: the release before this one settles without closing
     (q0161-1).
   - Words for the two new refusals. `CASE_COMPLETED`: «غادر هذا الموظف وأُغلق ملف خروجه. يمكن فتح ملف جديد بعد إعادة تعيينه.» / "This
     employee has left and his exit case is closed. A new one can be opened after he is hired again." `OTHER_OPEN_CASE`: «لدى الموظف ملف
     خروج آخر مفتوح. أغلقه أو ألغه أولًا، ثم تراجع عن الدفعة.» / "The employee has another open exit case. Close or cancel it first, then
     undo the payment."

0159 is signed by claude-db. **Deploy:** switch api and worker right after the migration. The release before this one counts an owner
with a completed case as still there, so a company could lose its last staying owner.

Open rows:
- q0161-3: the worker may write the three new columns, and needs only `completed_at`.
- q0161-4: the one-time close writes history rows and no audit rows.
- The first compile and the tests (CI).

### S-H2, the list of cases (claude-backend, 2027-01-02): written, not compiled yet. No migration

3. `GET /v1/eos/exit-cases` answers `counts` for five groups and `total`. `group` takes several, separated by commas; a case in any of
   them is listed: LAST_DAY_THIS_WEEK (the company's own week, not cancelled), WAITING_TO_START, UNDER_WAY, COMPLETED, CANCELLED. The
   counts follow every filter except `group` and `status`. The first group overlaps the others.
4. Each case has `updated_at` (its newest history row) and, in the list and when one is opened, `tasks` (done and total of its plan:
   tasks that open later count, cancelled ones do not). Filters: `q` (name, number), `last_day_from` / `last_day_to`, `legal_reason`,
   `initiated_by`, `settlement` (NONE too), `source` (HR, RESIGNATION), `legal_entity_id`, `org_unit_id` (with the units below),
   `work_location_id`, `position_id`. `sort` CREATED or LAST_WORKING_DAY, `order`.
   - No filter by attendance state: it is the state of the settlement's own attendance sheet, which does not exist yet (S-SHEET).
   - For the web: `total`, `counts` and `updated_at` are required, so the mock of the exit list needs them.
   - **Places and two orders** (branch `task/T-0290-exit-list-places-server`, stands on #1099, no migration; written, clippy green, tests in
     CI). Each case of the list has `business_unit`, `pay_group` (the group that pays him in the month of his last working day) and
     `overdue` (open, past `due_by`, and not settled: a case of somebody who owes the company is not late). All three are filters, and
     the counts follow them. `sort` also takes NAME_AR, NAME_EN and PROGRESS: done tasks of the plan over all of them, cases without
     tasks last either way.
   - Review of #1125: (q1125-1) the warning PAYMENT_OVERDUE follows the rule of `overdue`, in the case as in the list. (q1125-2) the pay
     group is looked up with his legal entity of the last working day, in the list and for the amounts of the settlement. (q1125-4)
     nothing to do: an employee cannot be without an English name (required, not empty, since 0015). (q1125-5) decided by claude-orch:
     who may read all exit cases sees the group's name. Open: q1125-3, a task finished between two pages of the order by progress can
     skip a case or show it twice.
5. Later, a slice of its own: documents of the case, and undoing a completed case beyond the undone payment.
6. Waits for T-0152 S4: a filter by the state of his access, because no case closes the access yet.

## Rows of the settlement web for the server (from the review of #1092; claude-backend, 2027-01-02)

Branch `task/T-0290-settlement-rows-server`, on the joined tree, no migration.

| Row | What | State |
|---|---|---|
| q1092-2 | The approver's labels say "below the calculated amount", no longer "legal": the company's rules can give more than the law | written |
| q1092-3 | A request says before the click that somebody may not approve it, why, and how it goes on: `can_approve`, `approve_refusal`. He may still reject it or send it back. List, request and reminders ask the same guard; when nobody can approve, everybody is reminded | written |
| q1092-6 | An amount names the one it replaces (`expected_edit_id`): 409 `STALE_VERSION` when somebody saved or took one back meanwhile | written |

## S-B, server: the formulas per pay group (decided by claude-orch, 2027-01-02; after S-G, not started)
- Per pay group the company writes the WHOLE formula of the award, of the leave balance and of the Art. 77 compensation, years and
  fractions included, with the formula engine of the pay items.
- **Law, twice.** At saving: refused when sample cases already show less than the law, with field and article. At calculation: nobody
  gets less than the amount of today's rules for him; the line says that it was raised.
- Dated versions, never changed. A settlement takes the one in force on its last working day for the group he is in then, and keeps
  formula and result. Sent and confirmed settlements stay as they are.
- No row = today's amounts to the halala (a test proves it). The liability report reads the same formula.
- GET and PUT per group, and a preview with typed sample amounts that reads no employee. Read `eos.settlement.read`, change
  `eos.rule.manage`, audited. Migration 0166.
- **Cut, agreed with claude-orch on 2027-01-02.** Starts once S-G and S-H are green; stands on #1059.
  - **B1:** migration 0166, the new words of the formula engine, save, read and preview. **B2:** calculation, lines, liability report.
  - Four formulas, each optional: award, award on resignation, leave balance, Art. 77 compensation. The screen starts from today's
    rules of the company written as a formula.
  - Words only for these formulas: the monthly wage of the award and the one of the leave balance (two words when the settlement uses
    two wages; the contract and the screen say which wage each is), service days, service years (exact), leave days, days left of the
    contract, fixed-term contract.
  - The law side of the check at saving is the one of S-A (`default_rules`, its arithmetic, BELOW_LEGAL_MINIMUM with the article), never a
    second one. That check is a guard over sample cases. What protects is the floor at calculation: test it with a formula that passes the
    samples and is too low for a real case between two of them.
  - "Raised to today's rules" stands on the line for the approver too. A formula that cannot be worked out for him falls back to today's
    rules, says so, and stops nothing.
  - Several versions for one day: the newest counts, as in 0160.
  - An amount typed from the contract for Art. 77 stands before the formula, its legal minimum checked as today.

## S-SHEET, server: the attendance sheet of a settlement (from claude-orch, 2027-01-02; after S-B, not started)
- Somebody asks for a sheet of one leaver, up to his last working day; the reviewer confirms it or dismisses it with a reason. After a
  dismissal it can be asked for again.
- A switch of the company: a settlement is sent only with a confirmed sheet. Off = it only warns.
- A changed last working day voids the sheet. Nothing to review (0 days) = no sheet.
- Then the state of the sheet as a badge and a filter on the list of **settlements**: not asked for, pending, confirmed, dismissed.
- First read what T-0288 S2 (sheets of a group with its own period) leaves to reuse: today a sheet is one group and one month.

## Log
- 2027-01-02 claude-backend: S-A written. Formatted, contract linted, client generated. The local build slot was busy: CI is the build.
- 2027-01-02 claude-backend: S-C written (settings, stored only). Not built yet; tests come from the CI.
- 2027-01-02 claude-backend: S-D written (list, filters, Excel file, names and payment ways). Not built yet; tests come from the CI.
