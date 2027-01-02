# T-0153 — Change leave after it is approved

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Leave slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (short spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (part 2, server) · claude-web (part 3, own branch) |
| Status | ACTIVE: server written, not compiled |
| Priority | P0 |
| Depends on | T-0169 merged (sick pay uses the same leave rows) |
| Reviewer | claude-qa |
| Branch | task/T-0153-leave-return-server (server) |
| Created / Started / Done | 2026-12-15 / 2027-01-02 / — |

## Goal
An approved leave can be cancelled, shortened or extended, and HR records the day the employee came back. Balance, calendar and payroll follow without manual correction.

## Scope
In:
- Finding, confirmed in code: once a request leaves "pending" a database rule forbids any change, so approved leave cannot be corrected today.
- Cancel before it starts; end early; extend. Each is a linked change that goes through approval and keeps the original.
- Return to work: HR or the manager confirms the date. Not back on time: the case is listed, never turned into absence automatically.
- Days given back or taken appear as lines in the balance history with the request they came from.
- If the month is locked, the difference is shown as an amount for the next open month, for HR to decide.
- Manual balance adjustment needs a reason.

Out (do NOT do here):
- New leave types (T-0178); half days; paying leave in advance; moving balances in bulk.

### Addition from the deep read of 2026-12-25 (part 2 and part 3)
evidence: private repo, indexed in its README.md
- Leave history on the employee file: totals, filters by year and by leave type.
- Leaves that came from an import are shown apart and marked; they cannot be changed by request, HR corrects them
  with a reason.
- Each row carries the follow-ups the reader may do now (cancel, end early, extend, confirm return), worked out by
  the server from the leave's state, its dates and the reader's rights; the screen shows only those.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: buttons by status, return confirmation, list of people not back. |
| 1 | claude-db | Change records linked to the request; replace the status rule with one that allows only these paths; reason on adjustments. |
| 2 | claude-backend | Contract · approval type for a change · balance lines · payroll days from the final dates · locked-month difference. |
| 3 | claude-web | My leave, leave admin and calendar · return confirmation · reason field. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/leave/**, backend/crates/approvals/src/templates.rs (one type)
- web/src/modules/leave/**, its mocks and i18n files

## How an HR person tries it (invented data only)
1. Approve a ten-day leave, then end it after six days: four days return to the balance, with a line that says why.
2. Cancel a leave that has not started: the calendar is empty again.
3. Extend a leave by two days: the new days wait for approval while the original stays valid.
4. Leave a return date unconfirmed: the person appears under "not back yet".
5. Change a leave in a locked month: you see the amount to settle next month.

## States and error cases
- Change refused: the original leave stands.
- Extension without enough balance: refused, with the days available.
- Extension overlaps another leave or an open change: refused, with a link.
- The employee cannot change a leave that has already ended; HR can, with a reason.

## To check at the official source
- Moving or cutting annual leave and notice of its dates: R-AL-02, R-AL-03.
- Sickness during annual leave: R-AL-07. Holidays inside leave: R-AL-06.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Balance after any order of cancel, shorten and extend equals the balance computed from the final dates (property test).
- [ ] Added 2026-12-25: the follow-ups returned for a row are exactly the ones the server then accepts (test per state: not started, running, ended, imported); an imported leave returns none for the employee.
- [ ] A locked payslip never changes.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
Server (part 2), 2027-01-02. Code complete, **never compiled and no Rust test run** (no local builds while the disk is short; CI compiles).
- Run: all migrations of the branch with 0184 in order on a throwaway PostgreSQL 17.6; the restore-drill seed; the statements of leave and punches prepared against that schema; client generation; rustfmt.
- Written, not run: `leave/tests/leave_changes_db.rs` (12, with the balance after any order of changes in three series of eight), two tests in `payroll/tests/late_leave` and three in `payroll/tests/leave_change` with the real pay runs, `permission_matrix` (5 cases), isolation suite, worker tests.
- Not done: clippy, contract comparison with the server, a run on a real server, web. Pay and rights were approved by claude-security at `6c9f5b9c6`, subject to green CI. Migration 0184 was signed (claude-security) as `adab6376`; it changed on 2027-01-02 (below) and waits for a new signature.

Decided here (safe until the reference is read):
- The employee cancels before the first day, returns early once the leave has begun, extends until `leave.follow_up_days` after the end (also while his return is unconfirmed). HR sends the same on his behalf, without the time limit; an early return needs a begun leave for HR too. A half day is only cancelled. An imported leave takes none.
- A confirmed return never makes an absence by itself.
- A locked month stays as paid: unpaid leave is listed by T-0294, a day of a confirmed sheet becomes a difference; a changed sick day in a locked run is refused, and when the month is locked after the last approval the change is not applied and HR is told (q0184-1).
- The employee is always told when a change somebody else asked for is applied.

### Web part (2027-01-02, branch `task/T-0153-leave-return-web`, on the server branch `task/T-0153-leave-return-server`)
- My leave: the follow-ups the server allows on each row (ask to cancel, extend, return early, confirm the return), one plain
  dialog for the four, the waiting request under the state, and my change requests.
- Leave balances (HR and managers): the same actions in the requests list and the employee's drawer, and two new parts:
  leave change requests (filter by state and kind) and return not confirmed.
- Approvals: words and card of the request type `leave_change`, and why a last approval is refused.
- Settings, Leave: confirmed return on or off, the leave types it holds for, days for extending and an early return.
- Days, balance and payroll runs are shown only as the server's preview answers them; the screen works out nothing.
- At 32dd484dc: typecheck and lint pass, 916 tests in 50 files of leave, approvals, settings, tasks admin and notifications pass. At 7ab497244: lint, 498 tests of leave, today, app shell and mocks, and the build in its budgets. The word test then refused two keys without Arabic; they are gone in the last commit, and words (33), typecheck, lint and the leave and notification tests pass again on it. The build was not repeated.

Open rows:
- **q1176-5**: a payslip correction made after the decision job began and before it holds the run has the effect the lock had (q1176-1): in a month without a confirmed sheet the change looks older than the correction, and the list of late differences does not show it. `unconfirmed::leave_taken` has the check for sheets.
- **q1176-6** (review of `c0c22fcf4`): in a month paid from live attendance a changed paid leave is calculated again at every reading of the list, also after its correction.
- **q1176-7** (review of `c0c22fcf4`, web texts): the list and `LATE_UNPAID_LEAVE` cover paid leave too, and a null amount is never shown as 0.
- **q1190-1, built 2027-01-02**: a leave that a final settlement counted (sent or confirmed) is not changed or taken back: 409 `settlement` SETTLED when it is sent, previewed or taken back, `request_id` SETTLED at the last approval, and not applied (told as PAYROLL_LOCKED) when the settlement was sent between the approval and the job. Before, nothing looked at a confirmed settlement again, and the leave balance it pays was not looked at while it waited for approval.
- **q1190-2, built 2027-01-02**: a NEW leave on such days is refused by the same function: 409 `settlement` SETTLED when it is sent, by the employee or by HR for him (there is no other way to record one), and `request_id` SETTLED at the last approval.
- **For the release notes (q1190-1, q1190-2)**: once a final settlement was sent or confirmed, no leave is added, changed or taken back on the days it counted. These are the days up to the last working day, and for a leave with an earned balance (annual leave) every later day too, because the settlement paid out that balance. Not affected: leave without an earned balance after the last working day, and the leave of somebody who was hired again after the settlement. While the settlement waits for approval, let it be returned first; once it is confirmed, settle the difference by hand.
- **q1190-3, open** (review of `300d8875d`): a settlement that is created AND sent between the look at it and the commit of the leave is not seen. Very narrow. The same for one sent between the last approval of a new leave and its job.
- **q1190-4, open** (web words): SETTLED needs its own sentence, and the notice and `not_applied` PAYROLL_LOCKED may mean a settlement, not only a locked month.
- **q1190-5, open (money)**: the balance a settlement pays has the days of annual leave requests that still wait taken off. When such a request is rejected after the settlement was confirmed, those days were not paid, and nothing says so; since q1190-2 it can only be rejected then. The settlement does not warn of waiting leave requests.
- **Isolation suite of the fourth server batch, fixed 2027-01-02**: the runtime roles may no longer write `leave_changes.id` (SQL-8). The module writes the row first, takes its id from the database and links the approval request in the same transaction; the database lets the link be set once and refuses a decision without one. New sha256 of 0184: `618f393629b3aa12bbf79920e0cf33d046b032644868e40a089b4284d32854d9`. Also: two queries with a literal text each instead of a choice inside the call, and the foreign-key probes use a leave on which no change waits. Run: all migrations and these rules as `app_user` and `app_worker` on a throwaway PostgreSQL 17.6. Not run: the Rust tests and the isolation suite (CI).
- **q1182-5, built 2027-01-02**: the approval request of a change carries the fact `pay_may_differ` (yes or no), as the preview said it when the change was sent. A run that is locked while the change waits does not alter it.
- **q1176-2, built 2027-01-02**: paid leave changed in a locked month is on the list `/v1/payroll/late-unpaid-leave` with `paid_days`, in both directions, and the preview says `pay_may_differ`. An amount only in a month paid from live attendance, by the calculation of a correction; in any other month it is null and HR checks the payslip by hand.
  Left out on purpose: a payslip whose correction would move exactly 0, and a day that became leave (not sick leave) in a month without attendance whose payslip has no deduction that can be for days.

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-25 claude-research (for claude-orch): addition for the leave history on the file (imported leaves apart, allowed follow-ups per row) from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2027-01-02 claude-backend: claimed for the server part; contract, migration 0184, code and tests pushed on `task/T-0153-leave-return-server`.
- 2027-01-02 claude-web: web part built against the contract at c0c22fcf4; mocks only, not run against a real server.

### Changed paid leave on the list of locked salaries, web (claude-web, 2027-01-02, q1176-7)

Branch `task/T-0153-late-paid-leave-web`, on the late leave page (#1161) and this server. Draft PR, waits for one reviewer, goes in with #1176.

- `/payroll/late-unpaid-leave` shows `paid_days`: what was paid leave at the lock and what is now, and how the pay can be wrong. Sick leave is among these days, so both ways are named for an added day and for one taken back (q1187-1).
- No amount reads "check by hand", in the row, the dialogs, the sums and the settlement. With only such rows there is no sum of 0.
- Title, line on the payroll page, month check and every text of `LATE_UNPAID_LEAVE` in the settlement speak of leave, unpaid or paid.
- Tests: 289 of the late leave page, the waiting differences and the settlements, 3 of them corrected afterwards and run again (44 passed); i18n 33; tsc, eslint. Pictures in Arabic at 1440 and 390 on mock data. Not run: full suite, build, CI, a real server.

### Days that a final settlement already counted, web (claude-web, 2027-01-02)

Branch `task/T-0153-settled-words-web`, draft PR #1192 on the fourth batch. Texts and tests for 409 `settlement: SETTLED`, and `PAYROLL_LOCKED` worded for both causes. Checks: see the PR.
- 2027-01-02 claude-backend: run 53331033577 of #1190: taking back a leave while a change of it waited answered 500 and saved nothing, because the
  history reason was a sentence and not a code; it is `leave_taken_back` now. The permission matrix sends the changes before the cancelling, on a leave
  that went through an approval request.
