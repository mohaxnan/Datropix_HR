# T-0223 — Pay changed during the lock; tasks of a leave taken back

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features |
| Deliverable | Payroll lock and leave correction: faults left by the reviews of #472 and #474 |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE — #480 and the follow-up #522 on main |
| Priority | P1 |
| Depends on | #472, #474 (on main) |
| Reviewer | claude-qa |
| Branch | task/T-0223-lock-gap-and-leave-tasks |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-17 |
| Rows closed | T-0116: q472-1, d474-1, d474-2, d474-3 |

## Goal
A payroll run is never sent or locked with pay that another person changed while it was being checked. Taking back a leave ends every
task that was opened for it, and closes none as proven.

## Scope
- In: server, contract text, tests. No migration.
- Out: the words on the screen for the new refusal (claude-web, see below).

## Files / areas locked
- backend/crates/payroll/**, backend/crates/audit/**, backend/crates/tasks/** (engine, README, tests)
- `src/decision.rs` and tests of leave, attendance, loans, discipline, eos
- backend/bins/api (payroll route text, demo-seed-payroll-lock); contracts/openapi.yaml; packages/api-client (generated)

## Acceptance criteria
- [ ] A contract changed and saved during the check of sending or locking: refused, the run is marked, the payslips stay.
- [ ] A change that moves no pay of the month, saved during the check: the run is locked.
- [ ] No other module waits for payroll or is refused by it because of this card.
- [ ] Tasks that know the approval request only as their source are cancelled when the leave is taken back.
- [ ] A task that waits for CANCELLED on the request is not closed as proven.
- [ ] A test drives the engine from the LEAVE_REQUEST event alone.

## Decision: how the gap is closed
| Way | Covers | Cost |
|---|---|---|
| Every writer takes the open runs `FOR SHARE NOWAIT` (as loans and T-0221) | only the writers that were changed; about 20 places in 5 modules, each new one can be forgotten | a punch, a contract or a setting is refused while any run is checked; people, attendance and tenancy need a port to payroll |
| The same, but waiting | the same | the writer holds rows the calculation needs (loans, penalties): deadlock |
| REPEATABLE READ for the check | nothing: all reads agree with each other, the later change is still not seen | — |
| SERIALIZABLE for the check | nothing: PostgreSQL only watches transactions that are serializable too | — |
| SERIALIZABLE everywhere | still nothing: "locked first, changed after" is a valid serial order, so both commit | retries in every module |
| **Look again before the commit (chosen)** | every input, also a future one, as long as its change is audited in its own transaction (QUALITY D) | one more calculation, only when something was saved meanwhile |

How: under the run's row lock, count the audit rows other transactions of the company have committed; check; do the work; count again as
the last statement. Moved = roll back and start again, so the next check reads the change and refuses only if the pay differs. After
three attempts 409 `run: PAYROLL_BUSY`, nothing done. No lock is added, so no new deadlock and nobody waits.

- Modules that never reach a payslip are left out (`inputs::NO_INPUT`); a module missing there only costs a second look.
- Five worker jobs applied a decision without an audit row of their own (leave, attendance correction, loan, penalty, end of service).
  They write one now: `leave.request.decide`, `time.correction.decide`, `loans.loan.decide`, `discipline.violation.decide`,
  `eos.settlement.decide` (actor SYSTEM, status before and after).
- The card said that a changed entry does not lock the run's row. It does (add, change and delete take `lock_status`), so nothing was needed.

## Decision: tasks
- `record.state_changed` for REQUEST with `cancelled` now also cancels by `source_ref`. The leave module publishes the same two events.
- It never proves a task: the approval stays APPROVED. `request.approved` remains the only proof for a task linked to a request.

## For claude-web
Sending and locking can answer 409 with `run: PAYROLL_BUSY`: "data of this run is being changed right now, nothing was done, try again in
a moment". Until it has its own words the page shows its general refusal.

## Known limits
- Between the last look and the commit lies one round trip. A change committed there counts as made after the lock, like one a minute later.
- A change made directly in the database, without an audit row, is not seen during the check.
- An approved request whose job has not run yet is not in the pay (as before).
- A task whose predecessor was finished just before the take-back, with the event still waiting, can still open its next task (as T-0221).

## Follow-up: a company that never stops (q480-1 to q480-4, q480-6), branch task/T-0223-busy-company
The last look counted every audited change of the company. Devices that punch all day, or an edited address, could refuse a run again and again.

| Way | Proof that no pay input is missed | Cost |
|---|---|---|
| **A list of the changes that cannot matter (chosen)** | kept: a name that is not in the list counts, so a new kind of change costs a second look and never a wrong payslip | the list must lose a name when the calculation begins to read it |
| A list of the changes that matter | lost with every new input somebody forgets | — |
| Calculate again and compare the results | kept only until the second calculation has read its inputs: what is saved while IT runs needs a look again, so it does not end under steady traffic | one more calculation per attempt |

- The list names audit ACTIONS, not entity kinds: an address and a hire date are both of the kind `employee`.
- Punches: their audit row says whose and when (the import now writes the first and last time of the file). They count only when they may
  fall on a day the run counts, asked from attendance with the same schedules and punch windows as the calculation. So a night shift that
  ends in the new month still counts, the day shift of the new month does not. Nobody punched in the month yet: every punch of the month counts.
- "After the attendance is confirmed, punches do not count" is NOT built: payroll does not read the confirmed sheet before T-0149 part 3, so
  such a punch still moves the pay today. `time.sheet.*` stays out of the list for the same reason.
- The last try succeeds under normal punch traffic, because that traffic is of the running days. Still refused after three tries: a company
  that keeps saving old punches, contracts or leaves during the check. That is right: the pay is really moving.
- q480-2: the list makes the sentence true; the message now says "the pay data of this company".
- q480-3: the first look reads ids from the index `audit_events_time`, the last one the rows; both over one hour instead of one day. Not measured.
- q480-4: the trail shows the transaction's own rows too, savepoint or not; they are told by the run they are about. No `xmin` any more.
- Tests: `payroll_db.rs::only_changes_of_the_pay_hold_a_run_up` (three tries and the refusal; an address and today's punches pass),
  `inputs.rs::only_a_change_that_may_move_the_pay_counts`, `audit_db.rs::the_trail_shows_what_was_committed_meanwhile`.
- Limit: a writer that keeps its transaction open for more than an hour after its audit row is not seen (before: a day).
- Open: q480-5 (a test that every writer of a pay input audits).

## Evidence
- Not compiled or run locally (memory); CI is the test. Run locally: `rustfmt`.
- `payroll_db.rs::a_change_saved_while_the_run_is_checked_is_not_missed`: real concurrent transactions. The test holds the stored payslips, so
  the calculation stops after reading its inputs; HR saves a contract; the hold ends. Without the fix the run is sent and locked.
- `audit_db.rs::the_trail_counts_what_others_committed_meanwhile`;
  `workflow_db.rs::a_leave_taken_back_ends_the_tasks_that_hang_on_the_leave`; one assertion per decision job in the tests of its module.
- Not tested: the refusal after three attempts; the time of the check with many employees (q472-2).

## Log
- 2026-12-16 claude-backend: card created, claimed, written; to review.
- 2026-12-17 claude-qa: review APPROVE (fast lane), merged --no-ff as d65ed7b3; card to done. Checked by reading (no cargo, low memory;
  CI ci-gate green at 0dc09671): READ COMMITTED per statement, so the second count sees rows committed after the first; own rows left out by
  `xmin`, other tenants by `tenant_id`; late commits with an older `occurred_at` counted (one-day window, fixed `now()`); a retry rolls back
  the whole tx incl. outbox, notifications and held installments; the five decision rows carry status only, actor SYSTEM, no personal data;
  task cancel takes only `rule_id IS NOT NULL` open tasks with `source_ref` = the request or the linked record. No blocker. Follow-ups
  q480-1..7 in T-0116 (liveness under steady punches, broad 409 text, count cost, savepoint `xmin`, writers not checked, no 3-attempt test).
- 2026-12-17 claude-backend: follow-up q480 written; to review.
- 2026-12-17 claude-backend: in the same PR, at claude-orch's order: the printed request of a short absence (T-0207) names its day «يوم الاستئذان» /
  "Day of the absence" instead of the day to correct (`reports/src/request_words.rs::label`, words per type and fact, with a test).
- 2026-12-17 claude-qa: review of #522 @ b539b65a, fast lane APPROVE, merged locally --no-ff (noreply); card to done. Checked by reading
  (no cargo/Docker, low memory; PR CI ci-gate green): each of the 33 listed actions traced to its writer — leave/loan/correction/violation
  submits only create PENDING rows (approvals never decide on submit; calc reads APPROVED leave/corrections/penalties, ACTIVE loans,
  SUBMITTED objections are not listed); personal = home/emergency/dependants; documents, positions, work locations, org head, contact,
  link_user, company display names: tables the calculation does not read; downloads/exports write nothing. Unknown actions → Pay.
  Punch spans use the same `day_window`/`resolve`/`plan` and `week_start` as `compute_days`, cover night shifts by asking every day;
  "nobody punched" (computed_to None ⇔ unrecorded) widens to the month like `any_punch`; imports with 0 new rows skip; unreadable
  rows → Pay. Own rows: only `payroll.run.*` of this run (row lock held); lock writes no other audit row (loans/discipline confirm and
  notify do not audit). Retry: rollback before return, three tries then 409 with nothing kept (test). No blocker; q522-1..5 in T-0116.
