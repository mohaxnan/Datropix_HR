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
## S-B, server: the formulas per pay group (decided by claude-orch, 2027-01-02; built in two parts, see the end of this section)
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

**Built (claude-backend, 2027-01-02).** Two branches on top of each other, both on the joined tree.

| Part | Branch | What |
|---|---|---|
| S-B1 | `task/T-0290-settlement-formulas-server`, migration 0166 (signed) | Four formulas per pay group (award, award after a resignation, leave balance, Art. 77), saved as versions with a day. Checked on saving: known items, can be worked out, not below the law in fixed cases. Preview with an example |
| S-B2 | `task/T-0290-settlement-formulas-pay`, no migration | A settlement is calculated with the version of his pay group on his last working day; the liability report too |

- **Wage word**: each formula knows exactly one monthly wage, and the contract and the word itself say which: `AWARD_WAGE`, `LEAVE_WAGE`, `FULL_PACKAGE` (Art. 77).
- **Floor**: the check on saving is a guard only. At every calculation the larger of formula and rules is paid. When the formula is lower, the settlement says it (`raised`, warning `GROUP_FORMULA_RAISED`) and the approver reads both amounts.
- **Several versions of one day**: the newest counts.
- **Art. 77**: an amount typed from the contract stands before the formula; its legal minimum is checked against the law's amount as before.
- **From the review** (q1112-1 to -5, -7, -8): a reader without the right to settlements sees no amount of a formula in the request; while the
  amount of the contract is typed nobody is told what the formula of Art. 77 did; the approver reads how many formulas could not be worked
  out; the operator's check rebuilds these facts. q1112-6 is for the web: its words come before a company can save a formula.
- **Lines**: the lines of the rules stay, and one line more says what the formula gives above them, so the lines are the net.
- A settlement that was sent keeps what it used (`formulas`); a draft takes a new version at its next calculation.

## S-SHEET, server: the attendance sheet of a settlement (from claude-orch, 2027-01-02; migration 0170; agreed; code and tests written, see "Built" below)
- Somebody asks for a sheet of one leaver, up to his last working day; the reviewer confirms it or dismisses it with a reason. After a
  dismissal it can be asked for again.
- A switch of the company: a settlement is sent only with a confirmed sheet. Off = it only warns.
- A changed last working day voids the sheet. Nothing to review (0 days) = no sheet.
- Then the state of the sheet as a badge and a filter on the list of **settlements**: not asked for, pending, confirmed, dismissed.
- First read what T-0288 S2 (sheets of a group with its own period) leaves to reuse: today a sheet is one group and one month.

**Agreed with claude-orch on 2027-01-02.** T-0288 S2 leaves the calculation of the days to reuse; a sheet there stays one month of a group.
- **Own record** (`eos`): asked for, confirmed or dismissed with a reason, by whom, up to which last working day, and the key of the days that
  were confirmed. It is no second payroll sheet: the last salary takes its days from the monthly sheet, so no day is paid twice.
- **Which days**: those up to the last working day that stand on no confirmed monthly sheet, neither the group's nor the legal entity's.
  Somebody left out of a confirmed sheet, or on one without effect, stands there all the same (`time_sheet_people`, q0163-4): the function
  of the sheets answers it, no second one. No such day = no sheet needed, and the condition is met.
- **Who confirms**: `time.sheet.confirm` covering the person, never himself, except the account owner. Who manages settlements asks.
  When nobody else can confirm: a warning as NO_FREE_APPROVER, and it can be handed over, so no case gets stuck.
- **Void**: on a draft, when a day or the last working day changes. Once the settlement was sent or approved nothing is voided silently:
  the approver is shown the change. A paid settlement stays as it is.
- `eos` asks through `payroll`; it does not depend on `attendance`.

**Contract, outline.**

| Operation | Who | Answers |
|---|---|---|
| `GET /v1/eos/settlements/{id}/attendance-sheet` | `eos.settlement.read`, or who may confirm it | `state`, days to review with their rows, `days_key`, earlier requests, `may_ask`, `may_decide`, who it waits for |
| `POST …/attendance-sheet` | `eos.settlement.manage` | asks for it. 409 `SHEET_PENDING`, `NOTHING_TO_REVIEW`, `NOT_A_DRAFT` |
| `POST …/attendance-sheet/confirm` | who may confirm | with the `days_key` he saw: 409 `DAYS_CHANGED` when it is not today's; `OWN_RECORD` |
| `POST …/attendance-sheet/dismiss` | who may confirm | a reason is required; it can be asked for again |
| `POST …/attendance-sheet/hand-over` | `eos.settlement.manage` | to one member who may read the person's attendance; not the person himself |

- On the settlement: `attendance_sheet` (state, last day, changed since), warning `ATTENDANCE_SHEET_MISSING` (blocks sending only while the
  company's condition is on), `ATTENDANCE_SHEET_CHANGED`. The list: the state per row and a filter. States: not asked for, PENDING,
  CONFIRMED, DISMISSED.
- `final_needs_sheet` leaves `not_in_effect`. `leave_needs_sheet` stays there: there is no leave settlement yet.

**Tests.**
1. Ask, dismiss with a reason, ask again, confirm; the history names all four.
2. Condition on: sending is refused without a confirmed sheet, when dismissed and while pending; off: it warns only.
3. No day left to review: nothing to ask for, and sending goes through with the condition on. Also for somebody left out of the confirmed sheet and for one without effect.
4. A group with its own cut-off: only the days after its confirmed sheet stand there, each once.
5. A punch changed after the confirmation: a draft asks again; a sent one keeps its state and its approver reads the change; a paid one is unchanged.
6. Another last working day voids it.
7. He cannot confirm his own; the account owner can. Nobody else can confirm: the warning, then the handing over, then it is confirmed.
8. Two confirmations at once: one wins. A punch saved during the confirmation is in the key or refuses it.
9. Another company and a manager without reach see nothing; permission matrix and isolation registry rows.

**Built** (branch `task/T-0290-settlement-sheet-server`, on S-B2, the review rows and T-0288 S2; not compiled when this was written).
Choices taken inside the agreed points, each one line to change:
- Nobody confirms what he asked for, the account owner excepted (decided by claude-orch, q1113-6); nor is it handed to the caller or to whoever asked.
- The days start at the month before the one of the last working day, after the last locked run that paid him. A pay group without
  attendance source has nothing to review, so the condition is met.
- It can be confirmed once the last working day is over. With the condition on, a settlement is therefore not sent on the last day itself.
- Handing over is possible only while nobody but the leaver and whoever asked can confirm.
- From the review (q1113-1 to -5): a monthly sheet that waits for its approval confirms nothing; a sheet that did not know him, or wrote him down without days (q1113-8), covers nothing of his;
  a run locked before its last day paid only the days before the lock; `days_key` holds everything that is shown; the right to confirm attendance
  does not open his own sheet.
- What was recorded counts (punches, leave, corrections, schedule), not what somebody decided on the monthly sheet: a decision there does not
  send a confirmed review back.
- With the condition off, every settlement with unreviewed days still says so; nothing stops.
- The list marks a confirmed sheet as changed only when the last working day is another one; a changed day is said on the settlement and on
  its document. The Excel file has no column of it.
- Whoever decides the settlement and may not read settlements does not see the warning in the facts of the request. Open: say it there too.

Needs the web with it: a new kind of notice (`SETTLEMENT_SHEET_WAITING`, entity `SETTLEMENT`) has to be named there, then the state on the
settlement and in the list, the filter and the page of the days.

### After #1106, #1111 and #1113, server (branch `task/T-0290-open-sheet-warning-server`, 2027-01-02, no migration)

| # | What | State |
|---|---|---|
| q1111-5 | `decision_id` in `owed_months`; an answer names it in `replaces`, so a decision that a run pays is not taken back unseen | written |
| q1106-6 | PAID_WITHOUT_SHEET with `unconfirmed_sheets`, read anew until the settlement is paid | written |
| q1106-6 | ATTENDANCE_DIFFERENCES_OPEN names the amount (`attendance_differences`) and is read anew | written |
| Words | The request says "to be paid" of the months an addition pays, as the web does | written |
| Later | The settlement takes the differences as lines HR sees and can leave out with a reason (decided by claude-orch) | next section |

### The settlement takes the attendance differences (branch `task/T-0290-differences-in-the-settlement`, migration 0174, 2027-01-02)

Design approved by claude-orch on 2027-01-02. For a leaver no later run covers.

| Point | Rule |
|---|---|
| Lines | `attendance_lines`: day, month, cause, signed amount, state. Both directions. Taken unless HR leaves one out with a reason |
| Price | The arithmetic of a run; the days of a month one after another, so they add up to the line of a run |
| Once | `payroll_settlement_differences`: claimed from the sending on, no run takes it, nobody decides it on its sheet. The final decision stays in `time_sheet_differences` (agreed with T-0293 / T-0294) |
| Against him | Without a consent and without the half-wage limit, as loans and custody in the same document (claude-orch). Own lines with day and cause before sending, and in the facts of the approval. The net rule stays as it is (warning NET_NEGATIVE) |
| "Do not take back" | The setting holds here too: shown, not taken, HR cannot override it |
| Changed while it waits | The decision job prices again; something moved: back to DRAFT |
| Not taken | No price, overtime without an answer, overtime paid by hand (`by_hand`): a warning |

| State | |
|---|---|
| Contract, client, migration, fixtures | written; contract tests 21 of 21; 0174 SIGNED by claude-db 2027-01-02, sha256 `ad857591…` |
| Server and tests | written; clippy clean with the second server batch (`task/T-0290-second-server-batch`, 2b00a0b9e, 2027-01-02); **no Rust or database test run yet** |
| q0175-2 (run and settlement at once) | sending holds sheets, then the runs that are not locked, reads the payslips, claims; test on two connections `a_run_and_a_settlement_never_take_one_day_both` |
| q0175-3 (one employee) | the choice takes only a difference of the employee of the settlement, another one is 404; test `who_chooses_about_which_day` |
| q0175-4 (deploy order) | row "Release" below, AREA.md, the header of 0174, README of eos |
| q1139-1 | both attendance warnings are worked out at each reading in every state, also once it is paid; test in `both_directions_are_taken_and_settled_once` |
| q1139-3 | `attendance_differences.overtime_waiting_minutes`: overtime that waits is in no amount and is said in minutes |
| q1142-1, -2, -3 (money review) | fixed, one test each: days HR added and days nobody decided are priced in two steps; accepted minutes are written only while overtime waits; with "do not take back" a day that costs something only beside the others is not taken, and what is due to him is paid beside a part by hand |
| q1142-5 | sheets (and runs) are held before the loans, in the sending and in the decision job |
| Money review of #1142 | e3bdfea65 approved for the money path by a3a1e17eb54315f79, subject to green CI |
| q1142-8 | written on `task/T-0290-settlement-only-what-was-taken`, clippy clean, tests not run: a later change of a day is measured only against what was taken; tests for left out and for not taken back |
| q1142-4 | test `the_settlement_gives_back_a_day_that_a_correction_took` written, not run |
| q1142-6, -7 | open: a left-out day whose overtime waited is only in the count; the web shows the lines before sending |
| q1137-1 | one day is taken by one of run, difference, correction: a day with a difference that is not VOID belongs to it (agreed with T-0293, #1137 at 924c2ab4b); the claim needs nothing more. Both branches join without a conflict of text |
| Added here | warning ATTENDANCE_OVERTIME_BY_HAND: overtime of a taken day that its month paid by hand is in no amount |
| Known limit | a raise for the past entered after the confirmation does not price a settled day again |
| Web, from the server | five new facts in `requestFacts` and i18n: `attendance_to_pay`, `attendance_to_take`, `attendance_days_left_out`, `attendance_left_out_to_pay`, `attendance_left_out_to_take`; two columns more in the Excel file |
| Web: list, choice, warnings, five facts | open (claude-web; the list was handed over 2027-01-02) |
| q1128-3 (from #1128) | written there, clippy clean, tests not run: `unpaid_trips` with BUSINESS_TRIPS_UNPAID, and BUSINESS_TRIP_BY_HAND (rest of q1128-4). Warnings only, no line; a trip that still waits for its decision is not named |
| q1150-1 (from #1150) | repaired, clippy clean, tests not run: once the trip item is typed in a settlement that is not cancelled, no run takes a trip that began up to the last working day (`Leavers::settled_by_hand`, by item code, so tickets can use it). `unpaid_trips` names each trip with its days and `by_hand`; BUSINESS_TRIPS_UNPAID stays while the item is less. A run that carries the trip is neither sent nor locked until it is calculated again (409 `run` INPUTS_CHANGED, SETTLED_BY_HAND). Known limit: a run that was locked before keeps it, and BUSINESS_TRIP_BY_HAND warns |
| q1150-2 (from #1150) | repaired: BUSINESS_TRIPS_UNPAID while the typed sum is not exactly that of the unpaid trips, BUSINESS_TRIP_BY_HAND also when it is more, so also when a locked run has paid the trip |
| q1150-3 (from #1150) | written, migration 0181 (branch task/T-0290-settlement-pays-requests): `POST …/requests` makes an addition of each approved trip and ticket request, named and paid once; a typed addition keeps its payout way (point 18). Waits for lint, CI, SQL sign-off and the money review. Left: an approved trip without an amount is not named yet (with 0180); that an amount outside was handed over is recorded nowhere |
| q1150-4 (from #1150) | written with q1150-3: a request that a settlement pays no longer keeps the item on, and is not cancelled (409 IN_SETTLEMENT; he himself gets a neutral 403) |
| q1138-9 (from #1138) | written on the join of the last salary (branch task/T-0290-settlement-pays-requests): a salary month of the settlement is calculated without trips and tickets; the settlement names them, also one the open run carries, and HR takes them with q1150-3; the sending frees what the runs carry. Their item typed by hand into the run is paid with the month and warned of. No SQL change. Waits for lint, CI and the money review |
| q1181-1 (review of 56a820923) | repaired: a reopened run that carries his trip or tickets keeps them and its month (OTHER_AMOUNTS; left out, that run pays both). Waits for lint, CI and the second look |
| q1181-2 | README corrected: HR takes requests only while it is a draft. Left for claude-web: show the warning BUSINESS_TRIPS_UNPAID / FLIGHT_TICKETS_UNPAID before the sending |
| q1181-3 (claude-web) | page and server go out together: an addition with `payment_way` OUTSIDE_RUN says "paid by hand outside" and is in no total; trips and tickets start so |
| q1181-4 | open, direct call only: `take` does not look at an item typed by hand in an earlier settlement |
| q1181-5 | with #1156 (the join of a1bf1543b8a5661fe): `free`, `on_a_run` and `take` leave out trips marked as paid outside payroll; `set_amount` refuses a trip a settlement has |
| q0181-1 | the header of 0181 says the worker cancels the draft of a cancelled exit case: it does not. The signed file stays; a later migration only if the worker ever has to |
| q1144-9 | written there, clippy clean, tests not run: state AFTER_SETTLEMENT of an open difference (`Leavers::settled_to`). A day nobody decided stays UNDECIDED |
| s8c-1 (review) | fixed: the open list also counts a day that a payslip took; test written, not run. s8c-3 fixed, s8c-5 (the text of AFTER_SETTLEMENT) corrected. Money path approved, subject to green CI |
| s8c-4 | open: a day the company does not take back stays in the open list for good |
| s8c-2 | open, worded in LEFT_OUT: a day settled by hand and left out counts as nothing when it changes again. Keeping an unpriced one unpriced has to hold at the approval too, where only the claim is known, or the settlement goes back to DRAFT each time |
| Not in it | Months without a sheet and days nobody judged have no difference: T-0294 shows them by itself |
| For the lawyer (Q26, Art. 88) | **open**: may money paid by mistake for changed attendance days be taken from the last dues without his written consent, and does the half of Art. 93 hold for them? On claude-orch's list |
| Release | api and worker both on this release before a settlement with differences is sent |

Web of q1150-1 to q1150-4 (claude-web, second web batch): the settlement names every unpaid trip by its days and amount, says what its own additions hold, and gives the advice of its state: a draft adds or corrects the item, one that waits can become a draft again, a confirmed one is settled outside and the note stays, a cancelled one pays nothing. The entry form of the settlement says what the trip item does here. A refused run has words for SETTLED_BY_HAND. The trip card says «in the settlement» to HR and promises the employee no run. The page table has its own file for the settings pages (`web/src/app/settingsPages.ts`): 39.3 of 45 kB. Checked: typecheck, lint, tests of settlement, trips, run changes, payslip names, app, i18n, build. Not run: full suite, real server.

## Server faults of the demo test (claude-backend, 2027-01-02; branch `task/T-0290-demo-night-server`; migration 0192)

Written, not compiled, no test run: CI is the build.

| Point | State |
|---|---|
| Actions of an approval path never ran | repaired (6f675f52f): the job read `request_id` at the top, the relay writes it under `event`. Test over the whole way: approval, outbox, relay, worker, notice and mail. The other handlers fed by an event were read one by one: all correct |
| Jobs that are dead already | stay dead (decided by claude-orch). Sent late, a notice about an old approval confuses more than it helps; the dedupe key would stop a second one; but no runtime role can put a dead job back, so it would need a migration |
| A calculated run does not say that a penalty was approved after it | repaired: read time check `payroll::changed_since` for penalties, objections, leaves, custody charges, loans, contracts and new pay items. Sending still asks the second calculation, which names the people (409 `run` INPUTS_CHANGED). It may say it once too often (a contract edited without a change of pay); sending is then not refused |
| Inputs that still show no banner, refused only on sending | punches (a running month gets them all day), corrections of attendance, work patterns, a pay item that was ended or removed, a withdrawn custody objection, a schedule of a loan changed outside the service |
| Two violation categories with one name | refused: 409 `name_ar`, `name_en` DUPLICATE on create and update, whatever the capital letters. Two that are the same already can be renamed one at a time |
| Approver of a leave change that closed by itself | opens the request and reads `leave_taken_back`. For every request its module closed, for the step that was waiting |
| A ticket cost is emptied | `amount: null`, migration 0192 (DELETE for app_user). The audit has the old amount. An approved request keeps its amount; a waiting one never had a fixed amount and cannot be approved until a cost is written |
| A planned transfer day in the past | 400 `planned_on` PAST_DATE, not for a transfer recorded as paid |
| A trip policy that pays only zero | not refused, it can be meant; the page warns (web) |
| `settlement_additions_outside` | the fact list leaves the names of fixed facts to the page; the printed request has the words already (web) |
| Settlement whose sheet was confirmed after the calculation | not here: with the owner of T-0326 after #1199 |
| Gaps in the report numbers | left as it is (decided by claude-orch). A reported HR administrator who sees 1 and 3 learns that some report exists, not about whom. Random steps would hide it, but people expect 1, 2, 3; hiding or renumbering for him alone would tell him more than the gap |

Rows of the review of #1207 (approved at b39b23609 on condition of a green CI build); q1207-1 and q1207-3 repaired after it, not compiled yet:

| Row | What |
|---|---|
| q1207-1 | who may open a request that its module closed is looked up as of today: after a change of manager or role the new one gets in and the one who was asked does not. Repaired: only who got the notice of the last activation opens it (`notices::was_asked`), no new column. Who holds the role for a part of the company only gets no notice and so does not open it |
| q1207-2 | a delegate whose turn it was does not get in. Open: no notice goes to a delegate, so the data does not show that he was asked |
| q1207-3 | any edit of a contract marks every calculated run since its start, trial runs too. The server still sends, but the group menu of the page hides "send", so HR calculates again. Repaired on the server: `recalculation` of the run is NEEDED (sending is refused) or POSSIBLE (checked when it is sent), null when nothing; `needs_recalculation` is true for both, as before. The page follows in the web part |
| q1207-4 (web) | a planned transfer day in the past needs its own sentence |

## Log
- 2027-01-02 claude-backend: q1207-1 and q1207-3 repaired, migration 0192 accepted by claude-orch. Not compiled.
- 2027-01-02 claude-backend: the server faults of the demo test written with tests and migration 0192 (sign-off pending). Not compiled.
- 2027-01-02 claude-backend: second server batch with the head of #1139 (56133a923), #1148 (be1ff2ad9) and the settlement follow-ups; clippy clean for the whole workspace. Run 53307004615 on c975795b2: the contract red and the four test reds are repaired here.
- 2027-01-02 claude-backend: second server batch joined (443bde866 with #1137, #1128, #1142), clippy clean at 2b00a0b9e. Trips now ask payroll which leave it took, as every other late fact.
- 2027-01-02 claude-backend: server and tests of the attendance differences in the settlement written; not compiled, no test run.
- 2027-01-02 claude-backend: contract and migration 0174 of the attendance differences in the settlement written, nothing compiled.
- 2027-01-02 claude-backend: S-A written. Formatted, contract linted, client generated. The local build slot was busy: CI is the build.
- 2027-01-02 claude-backend: S-C written (settings, stored only). Not built yet; tests come from the CI.
- 2027-01-02 claude-backend: S-D written (list, filters, Excel file, names and payment ways). Not built yet; tests come from the CI.
- 2027-01-02 claude-backend: S-B1 and S-B2 written with tests. Not compiled when this line was written; results go to the pull requests.
- 2027-01-02 claude-backend: S-SHEET written with tests and migration 0170 (claude-db's sign-off asked for). Not compiled yet.

## Web of S-F1, the last salary in the settlement (claude-web, 2027-01-02)
Branch `task/T-0290-last-salary-web` on the second web batch, with the contract of the server branch at 8addce396.
- The settlement shows each month no run has paid: days, amount, lines under the names of then, where the attendance comes from, what is paid by hand, kept back or held, and a warning when the bank file was exported before. HR pays a month or leaves it out with a reason.
- A month of a sent run and days paid after the last one are only said. A month that cannot be calculated says why and how to repair it, and stops the sending.
- The paper the employee signs lists the months it pays with their lines, and names the months it does not pay.
- The sentence "the last salary is not part of this settlement" is gone. The review of the last days no longer says that it counts for no pay.
- The approval request names the salary paid, the deductions above it and the months left out (the last one in the line of the list too).
- A busy payroll run is said as such when a settlement is calculated; the page said "there is an open settlement" before.
- Checked: typecheck, lint, tests of settlement, request facts, i18n, build; pictures in Arabic and English, 1440 and 390, no sideways scrolling. Not run: full suite, real server.

| Row | What |
|---|---|
| w-sf1-1, for the lawyer | Decided by claude-orch: when the whole salary is in the settlement, the receipt stays as it was. Else he confirms only the dues listed in it, and what is not in it is named as an exception: each missing month with where it is paid, all of the salary when no month is there, and overtime and additions paid by hand. To confirm: the wording of `doc.ackListed`, `ackMonths`, `ackNoSalary` and `ackByHand` in Arabic, and whether attendance differences that were left out have to be an exception too; today they are listed on the paper only |
| w-0181-1, for the lawyer | New exception of the same receipt: an addition that HR pays by hand outside the settlement is named with its amount as not covered (`doc.ackOutside`), because he has not received it with this payment. To confirm: the wording in Arabic. |
| q1163-1, 2, 5, 6 | repaired: a month with nothing left is on the paper; a month left out is paid only if a run includes him; the fourth cause of an empty salary; the review counts only for a group paid by the sheet. |
| q1163-3, 4 | the server (8addce396) has a state of its own for a sent run that goes past the last day, and a fact for skipped months nobody decided about; the page says both. Such a run also pays the month he leaves, so the receipt names that month |

