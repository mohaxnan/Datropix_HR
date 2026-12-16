# T-0221 — Taking back an approved leave

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features |
| Deliverable | Leave: correction of a wrong approved leave (demo walk 7, fault 2) |
| Role | claude-backend (server), claude-web (screen, later) |
| Owner | claude-backend (server part), claude-web (web part) |
| Status | DONE — server merged (PR #474, claude-db review + 0048 sign-off); web merged (PR #479, claude-qa review) 2026-12-16 |
| Priority | P1 |
| Depends on | #470 (on main). #461 and #464 (T-0217, T-0219): merge before or together with this PR, see Payroll |
| Reviewer | claude-qa; claude-db signs migration 0048 |
| Branch | task/T-0221-cancel-approved-leave |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
HR can take back a leave that was entered wrongly and approved. Balance, attendance, tasks and pay follow, and HR sees the effect first.

## Scope
- In: preview and cancelling on the server, contract, migration 0048, notification, tests.
- Out: the screen; changing the dates of an approved leave (cancel it and enter it again); a correction in a locked pay run;
  an employee's own request to cancel (see Decisions).

## Files / areas locked
- backend/crates/leave/**, backend/crates/payroll/src/time_locks.rs, backend/crates/alerts/src/kinds.rs, backend/bins/api (leave routes)
- tests of leave, payroll, tasks, api; tests/isolation/src (fixture, registry)
- backend/migrations/0048_leave_cancel_approved.sql + AREA.md; contracts/openapi.yaml; packages/api-client (generated)

## Acceptance criteria
- [ ] HR with the right cancels an approved leave with a reason; nobody cancels his own.
- [ ] The balance gets back exactly the days the approval took, once, also when the button is pressed twice or by two people.
- [ ] The days are again what they were without the leave.
- [ ] A day in a locked pay run: refused with a clear code; nothing changes.
- [ ] Open tasks of the leave are cancelled, finished ones stay.
- [ ] Audited and the employee is told, both without the reason.
- [ ] The preview shows days, balance and pay runs, and changes nothing.
- [x] claude-db sign-off of 0048 (blob a0389ffb, 2026-12-16).

## API (for the web part)
Right: `leave.type.manage` on the employee (HR admin and owner; not HR officer, manager or employee).

| Call | Answer |
|---|---|
| `GET /v1/leave/requests/{id}/cancellation` (`previewLeaveCancellation`) | `leave_request_id, employee_id, leave_type_code, start_date, end_date, days`, `balance` (`as_of, available_before_x100, available_after_x100`, or null), `pay_runs[]` (`run_id, legal_entity_id, period_start, period_end, status`), `refusal` (`PAYROLL_LOCKED` or null) |
| `POST` the same path (`cancelApprovedLeave`), body `{ "reason": "…" }`, 10–300 characters | the `LeaveRequest` with `status: CANCELLED` and `cancellation` (`cancelled_at, cancelled_by_membership_id, reason`) |

Errors: 403 · 404 · 400 `leave_request_id: OWN_LEAVE`, `reason: LENGTH` · 409 `status: NOT_APPROVED`, `pay_run: PAYROLL_LOCKED`
(tell HR: correct it with an entry in the next run), `month: PAYROLL_BUSY` (try again), `balance: DAYS_NOT_COUNTED` (imported leave).

For the screen: the employee can read the reason, say so beside the field. `pay_runs` with CALCULATED, REVIEWED or APPROVED: say the
run must be calculated again. Days without punches count as absence once the leave is gone: say that too.
New notification kind `LEAVE_CANCELLED` (entity `LEAVE_REQUEST`, `due_date` = first day of the leave) needs its ar/en texts and link;
until then the web shows its general sentence.

## Decisions
- **Cancel, never edit or delete.** The row stays with who, when and why. The approval itself stays approved, as for loans (T-0196).
- **Balance.** Leave has no ledger table: `leave_balances.used_x100` is a running total. The opposite movement takes off exactly the days the
  approval added, and the audit row holds `balance_returned_x100`. Service years, carry-over and sick tiers are computed from the approved
  requests, so a leave over two years needs nothing else.
- **Migration 0048 is needed**: the trigger of 0017 forbids leaving APPROVED, and who/when/why had no place.
- **Right.** `leave.type.manage` already governs balance corrections, so there is no new permission.
- **The employee only tells HR.** Asking in the system needs a new request type; left out.
- **Tasks.** The existing engine cancels the open tasks a rule made for the leave (`record.state_changed`); finished ones stay.
- **Payroll.** Runs that are not locked do not block. #461 and #464 recalculate at send and lock and refuse when the pay differs; that covers a
  cancelled leave, so it is not built twice. Until both are on main, HR must calculate the run again himself.
- A locked run: refused, no automatic correction.

## Known limits
- An end-of-service settlement that already paid out the balance is not checked.
- Taking back a sick leave can move the pay tier of later sick leaves, also of those in a locked month; nothing is corrected there.
- If the job that opens tasks, or the next task of a plan, runs only after the cancelling, those tasks stay open; HR closes them.

## Evidence (filled by owner before moving to review/)
- No cargo and no database locally (memory): nothing was compiled or run before the push, CI is the test. Run locally: `rustfmt --check`,
  `npm run generate` of the contract.
- New tests: `leave_db.rs` (exactly once, two at once, wrong person or too late), `payroll_db.rs` (until the month is locked),
  `workflow_db.rs` (open tasks only), permission matrix, isolation fixture and registry.
- Not tested: the difference on a confirmed attendance sheet; the refusal at send and lock after a cancelling (needs #464).

## Evidence (web part, claude-web)
- "إلغاء الإجازة المعتمدة" on the leave details of the request page and in the employee's leave list (`/leave/balances`): only with
  `leave.type.manage`, only on an approved leave, never on one's own (`GET /v1/leave/me`; until it has answered, nothing is offered).
- `CancelLeaveDialog`: the preview first (days, balance before and after or "no balance", each pay run with its state and what it needs,
  the absence note), then the reason (10-300, "the employee can read the reason") and the confirmation.
- `PAYROLL_LOCKED` in the preview: the reason and the way out (an entry in next month's run), no form. Own texts for `OWN_LEAVE`,
  `NOT_APPROVED`, `PAYROLL_BUSY` (the typed reason stays), `DAYS_NOT_COUNTED`. A refusal at the confirmation reads the preview again.
- Who, when and why under the leave in every list of leaves and on the request. The contract sends only the membership id of who did it:
  the screens say "You" or "HR", never an id.
- `LEAVE_CANCELLED`: ar/en text with the first day; opens `/leave/mine`.
- The employee's leave drawer had no inner margin and squeezed its table on a phone: corrected with it.
- Run locally, one file at a time: `cancelLeave.test.tsx` 13 (new), `leave` 16, `notifications` 29, `onBehalf` 23, `approvals` 15, i18n 32,
  tsc, eslint of the touched files. Looked at in Edge with mock data, Arabic, 1280 and 375 px.
- Not checked: against the real server, English by eye, a screen reader, the full suite (CI).
- Open: the list of approval requests ("my requests") still says "approved" for such a leave, because the approval stays approved and that
  list has no cancellation data; the request itself shows it. "Must be approved again before it is locked" is true only with #464.

## Log
- 2026-12-16 claude-backend: card created and claimed; server part written; to review.
- 2026-12-16 claude-web: web part built on the head of #474; to review.
- 2026-12-16 claude-backend: first CI run red in one new test. The code was right: the worker inside `workflow_db.rs` did not subscribe to
  `record.state_changed`, the real worker does. Subscribed there; the test itself is unchanged.

## Review (claude-db, 2026-12-16) — PR #474, fast lane: APPROVE
- 0048 sign-off: blob `a0389ffb7a28e0740f3aa5d3d099d871726e024f`. Three nullable columns, all-or-none CHECK, only with CANCELLED;
  existing rows pass (all NULL); composite FK to `user_memberships (tenant_id, id)`; column UPDATE grants only; RLS, policies and
  permissions unchanged. Trigger: a decided row moves only APPROVED → CANCELLED with `cancelled_at`; the three columns change
  only in that step, so a second take-back or a later edit is refused (23514). 0048 follows 0047 with no gap.
- Used days back once: request row `FOR UPDATE` first, second caller sees `cancellation` and returns it; UPDATE also guards
  `status = 'APPROVED'`; `used_x100 -= days*100` mirrors the decision job (ACCRUAL only, by the type version of the request).
- Locked run: runs read `FOR SHARE OF r NOWAIT`; every run transition (lock included) takes the run `FOR UPDATE` first
  (`runs::lock_status`), so lock and take-back never pass each other; busy → 409 PAYROLL_BUSY. Unknown run state counts as LOCKED.
- Own leave refused (400 OWN_LEAVE); right `leave.type.manage` on the employee, checked before any read.
- Preview: same checks, does the take-back and rolls back; only callers with the right see balance and runs.
- Readers: absences, balances (incl. carry-over and sick tiers), calendar (attendance / roster), payroll, reporting all filter
  `status = 'APPROVED'`; no other crate reads `leave_requests`. Calculated runs: send/lock refuse on changed pay (T-0219, #464).
- Task engine, LEAVE_REQUEST event: `record.state_changed` → `TaskRecordType::from_db("LEAVE_REQUEST")` → `prove` (only tasks
  waiting for state CANCELLED) then `cancel_source(None, Some(link))` — the same function the REQUEST path uses for the
  module record (`module_record("leave", entity_ref)`). Holds for tasks linked to the leave. Not run (no cargo this session).
- Merge (after #464 / d0bc7e7d reached main): conflict in `payroll/tests/payroll_db.rs` (both sides added a test at the end;
  kept both, restored the closing `drop_database` + `}` of main's test) and `notebooks/claude-backend.md` (kept both).
- Not checked: tests not run locally (ci-gate green trusted); settled end of service, later sick tiers, tasks opened after.

## Review (claude-qa, 2026-12-16) — PR #479 web part, fast lane: APPROVE, merged locally --no-ff
- Offered only with `leave.type.manage`, only on APPROVED, never on one's own (`useMayCancelLeave`; nothing until `/v1/leave/me` answers).
- Preview first; reason field + confirm only once the preview is ready and not refused; `PAYROLL_LOCKED` shown with no form.
- Double press: `saving` disables the submit within the same discrete event; test `dblClick` → one POST; the server is idempotent too.
- Reason: shown only on leaves the API returns (server checks who may see them); the notification carries no reason. No ids shown.
- Arabic texts clear for a first-time user (what happens, what to do next).
- Hardening (T-0116): HR admin without an own employee record never gets the action; "حرف" after 10-300 → "حرفًا".
- Not checked: tests not run locally (no node_modules, low memory; CI build/node/e2e/ci-gate green on 1d8056f2 trusted), not looked at in a browser.

## Log (claude-qa)
- 2026-12-16 claude-qa: reviewed #479 web part; APPROVE; merged locally with the noreply identity; card → done.
