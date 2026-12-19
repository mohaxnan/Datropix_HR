# T-0207 — Short absence and overtime as requests that reach the salary

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Tasks and requests |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | R20, R21, A20 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (slices 1 and 2, server); claude-web (slice 1, web) |
| Status | DONE — slice 1 merged (server #496 via #521, web #524); slice 2 merged (server #544 with 0064, web #554), 2026-12-19 |
| Priority | P0 |
| Depends on | T-0149 part 2b (confirmed month); the pay effect: T-0149 part 3 |
| Reviewer | claude-qa; claude-db signs migrations 0051 and 0064 |
| Branch | task/T-0207-short-absence-server (slice 1, server); task/T-0207-web (slice 1, web); task/T-0207-s2-server (slice 2, server) |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-19 |

## Goal
An employee asks to leave two hours early or to work two hours more. His manager answers on the phone. The month sheet knows the answer, so nobody deducts the first or types the second by hand.

## What exists today (code read at ea3cb9e2, nothing run)
- Requests for leave, letters, loans and punch correction, and own request types without any effect on attendance.
- The month sheet shows short hours and extra hours as exceptions, and HR decides on each (`/time/sheet`).

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Short absence: day, from, to, reason; approved = the exception is settled and nothing is deducted. A limit per month that warns or stops | claude-db → claude-backend → claude-web |
| 2 | Overtime, asked before or after the work: day, hours, reason; approved and punched hours stand side by side, and HR accepts in the sheet. Proposed default: the smaller of the two | claude-backend → claude-web |

Out (do NOT do here):
- Overtime turned into leave days.
- Punch by phone.

## Spec of slice 1 (claude-backend, 2026-12-16)
A short absence = some hours of ONE work day. Built-in request type `short_absence` («استئذان»), default path: the direct manager, then HR
administrators after two days. The company changes the path in the request designer.

| Question | Answer |
|---|---|
| Who asks, for whom | Every employee for himself (`time.correction.submit`); HR for people in reach (`time.correction.submit_on_behalf`). No new permission: both rights already mean "ask to have a day judged differently" |
| Which day and hours | A work day of his schedule, past or at most 62 days ahead. Only minutes inside the work periods count. Refused: rest day, holiday, leave, exempt, no pattern; hours outside the schedule; hours that fill the whole day (that is a leave); hours that meet another request of his |
| Approved, month open | The sheet takes the approved hours out before it judges late, early leave and short hours; the rest keeps the grace of the pattern. The row stays visible as settled, with the request and the minutes it covered |
| Punches differ from the approved hours | Back earlier: only the minutes really missed are covered, and the company sees that number. Back later: the minutes after the approved end count. He was at work in the approved hours: nothing is credited. No punch at all: an absence, HR decides it, the request stands beside it. One punch missing: the day still waits for the time |
| The pattern closes check-in after some minutes | The closing time moves with the approved hours; otherwise an approved late arrival would be an absence |
| Approved after the sheet was confirmed | A difference with cause SHORT_ABSENCE, only where the confirmed policy deducts those minutes; HR settles it in a later month as any other |
| Pay run locked, sheet never confirmed | Accepted and recorded, but nothing changes by itself. The preview says so before it is sent (`effect: PAY_RUN_CLOSED`) |
| Withdrawn while it waits | Cancelled in its approval request, as every request. Its minutes are free again |
| Withdrawn after the approval | By himself before it begins; by HR (`time.sheet.manage`) at any time, with a reason; never his own once it began. The hours count again; on a confirmed sheet a difference appears, or the waiting one ends. Open tasks made from the request are cancelled; he is told, without the reason |
| Monthly limit | Two company settings: `time.short_absence_month_minutes` (0 = no limit, the default) and `time.short_absence_over_limit` (WARN, the default, or STOP). Waiting and approved minutes of the month of the DAY count. WARN: the requester sees it before sending, the approver in the request. STOP: 409. The request keeps the numbers the approver was shown |
| Pay | Nothing here changes pay. Payroll goes on reading the day without the approved hours until T-0149 part 3 reads the sheet. Until then a company that deducts late minutes still deducts them in the pay run |

### For claude-web
| Call | For |
|---|---|
| `GET /v1/time/short-absences/preview?work_date&starts_at&ends_at&employee_id` | while the form is filled: work periods, minutes, month and limit, `problem`, `effect`. Without the times: the day only |
| `POST /v1/time/short-absences` | send. 400 and 409 codes are in the contract; the same names as `problem` |
| `GET /v1/time/short-absences`, `GET …/{id}` | my requests, the approver's view |
| `POST …/{id}/withdrawal` `{reason}` | take an approved one back |
| month sheet rows | `excused_minutes`, `short_absences` (PENDING or APPROVED) on every row; totals and the own month have `excused_minutes`; cause SHORT_ABSENCE (its ar / en text is in `sheet.json`) |
Request facts: `work_date`, `from_time`, `to_time`, `minutes`, `month_minutes`, `limit_minutes` (only with a limit). Wanted on the web: names for
these facts, the two settings, the notice SHORT_ABSENCE_WITHDRAWN (entity APPROVAL_REQUEST, `due_date` = the day), a way from the request to its form,
and the sentence that the salary follows later.

### Decisions
- The approved hours are kept apart from the day payroll reads (`ComputedDay::with_absence`), so no pay effect could slip in before part 3.
- No limit on how far back one may ask, as for corrections; a closed month gives a difference or nothing.
- The answers to extra form fields that a company adds to this type are not taken yet (as for corrections).

### Web part (claude-web, 2026-12-17)
- W1. One page for the employee and for HR: `/time/short-absences`. HR chooses the employee, or comes from the request picker.
- W2. The form asks the server twice: for the day (work times, rest of the limit, what an approval does), then for the hours.
- W3. The approver's numbers come from the request, so an approver without access to attendance sees them too.
- W4. A request sent about me by somebody else offers me no decision. This holds for every request type; the server refused it already.
- W5. On the sheet the approved hours, the punches and the covered minutes stand side by side. A day that was settled has nothing to waive.
- W6. Every place that speaks of the effect also says that the salary does not change yet.
- Wanted from the server: the preview says whether the company warns or stops only once the limit is passed (a field with the choice would let the
  form say it at once); the Excel and PDF of the sheet do not show the covered minutes.

## Spec of slice 2 (claude-backend, 2026-12-17)
### How overtime reaches pay today (code read at 6fe98a03)
| Way | How | Who decides |
|---|---|---|
| The sheet | `compute_day` counts the minutes after the shift, or all minutes of a rest day or holiday (R-OT-04). They wait on the sheet unless the pattern accepts them by itself; HR accepts all, a part, or none. Payroll reads only the accepted minutes of the confirmed sheet (`attendance_month`), an open one as a trial | HR, per day |
| Typed or Excel entry | `RunEntry.overtime_minutes`: one number for the month, without days. With the source LIVE or NONE it is the only way | whoever prepares the run |
| Both | Both are paid in one line; the run is not sent before HR says that they are different hours (OVERTIME_TWICE, T-0149 P4) | HR |
| A day that changed later | A difference; HR accepts its minutes into a later salary | HR |

### Where the request enters
**On the sheet, as the reason for an answer, never as minutes of its own.** An approved request pays nothing by itself: it changes what the sheet offers
HR for that day, and payroll goes on reading accepted minutes only. So there is no third source of pay and no change in the calculation.

| Question | Answer |
|---|---|
| Who asks, for whom | As slice 1: himself (`time.correction.submit`), HR for people in reach (`…_on_behalf`). Nobody decides his own request (approval engine), nobody his own day (sheet). No new permission |
| What | One day, minutes (1 to 1440), reason. Before or after the work, at most 62 days ahead. One waiting or approved request a day |
| Refused | A leave on the day; a day on which overtime is never counted for him (no pattern, exempt, the pattern counts none, hours per week); less than the pattern counts; a second one on the day |
| Approved, worked differs | **The smaller of the two is offered.** Worked more: the rest is paid only when HR accepts it with a reason. Worked less: what was worked. Not worked: nothing |
| HR's answer | The offered minutes need no reason; any other number does, also all of the worked minutes when fewer were approved |
| The pattern accepts by itself | Paid as before, request or not; the preview says so (`counted_without_request`) |
| Approved or taken back, month open | The earlier answer on that day no longer counts and the row comes back: what was accepted because of a request is not paid after it is gone, until HR answers again |
| Approved or taken back, sheet confirmed | A difference with cause OVERTIME_REQUEST, only where the answer could change: an approval that offers no more than was accepted, and a withdrawal on a day where nothing was accepted, change nothing |
| Refused | Stays beside the worked minutes on the row; HR still decides, with the refusal in sight |
| Source LIVE or NONE | Nothing of it reaches the salary by itself; the preview says so (`effect: ENTERED_BY_HAND`) |
| Taken back after the approval | By himself before the day, by HR (`time.sheet.manage`) at any time, with a reason |

### Decisions
- A table of its own (migration 0064): an approval request has no state "taken back", no reason under RLS and no index by day. The confirmed day keeps the
  approved minutes too, otherwise a later change could not be told from an earlier one.
- No company setting: the smaller of the two is the card's default and costs nobody anything, because HR can accept more.
- No new limit: the yearly sum and the daily cap already stand on the row (R-WH-09).
- Typed and sheet overtime together stay as T-0149 P4 has them: a typed number has no day, so only a person can say whether it is the same hour.

### For claude-web (slice 2)
| Call | For |
|---|---|
| `GET /v1/time/overtime-requests/preview?work_date&minutes&employee_id` | while the form is filled: `worked_minutes` (null = the day is not over), `min_minutes`, `counted_without_request`, `problem`, `effect` |
| `POST /v1/time/overtime-requests` `{employee_id?, work_date, minutes, reason}` | send. Refusals: the names of `problem`, as 400 (`work_date`, `minutes`), ALREADY_ASKED as 409 |
| `GET /v1/time/overtime-requests`, `GET …/{id}` | my requests, the approver's view |
| `POST …/{id}/withdrawal` `{reason}` | take an approved one back |
| month sheet rows | `overtime_requests` (PENDING, APPROVED, REJECTED) on every row; `overtime.requested_minutes`, `overtime.offered_minutes` |
| differences | cause OVERTIME_REQUEST; `after.overtime_requested_minutes` beside `overtime_waiting_minutes` |
Request facts: `work_date`, `minutes`, `worked_minutes` (only when the day was over).
- **"Accept" must send `offered_minutes`**, also when many rows are accepted at once. `minutes` without a reason is refused (REASON_REQUIRED) where
  fewer were approved. On a difference the proposal is the smaller of the two numbers, or the waiting one without a request.
- Still missing on the web: the page, `TYPE_SCREENS.overtime_request` (until then the request picker leads to the attendance page), words for the facts, the mocks.
- Say on the form: the approval is not the payment; with `effect` ENTERED_BY_HAND HR still has to enter it.

### Web part of slice 2 (claude-web, 2026-12-19)
- W7. One page for the employee and for HR: `/time/overtime-requests` (`?employee=&date=&ask=1`), in both menus beside the short absence;
  `TYPE_SCREENS.overtime_request` leads there from the request picker, for oneself and on behalf.
- W8. The form asks the server twice: for the day (what was worked, or "not over yet"; a day without overtime; the pattern's minimum), then
  for the amount (hours + minutes). It says what the sheet will offer, that the pattern may pay it anyway, how the approval reaches the salary
  (`effect`, also ENTERED_BY_HAND) and that the approval is not the payment. "Ask for what was worked" fills the amount.
- W9. The approver reads the day, the minutes asked and what was counted when asked from the request, so an approver without access to
  attendance decides too. Nothing says that a manager decides: whoever the company's path gives it to.
- W10. Sheet row: the requests of the day (waiting, approved, refused) with the way to them, worked and approved side by side, the offer, and
  the minutes above the approval. "Accept" sends `offered_minutes`, alone and in bulk, and its button names the offer ("Accept 1 hour");
  "Accept part" starts at the offer and asks a reason only for another number (REASON_REQUIRED). A difference with a request proposes the
  smaller number and asks a reason for any other.
- Not built: the Excel and PDF of the sheet do not show the requests (server side, as in the card).

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/attendance/**, backend/crates/approvals/src/templates.rs (two types), web/src/modules/time/**, web/src/modules/approvals/ownScreen.ts, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Ask to leave at 14:00, approve as manager: the day is clean in the month sheet.
2. Ask for three hours of overtime, punch two: the sheet offers two.
3. Ask for more than the month allows: you see the limit before sending.

## States and error cases
- Request after the month is confirmed: it becomes a difference for the next month.
- Overtime on a day off or a holiday: shown as such, with its own rule.
- Refused overtime that was worked: stays visible as worked and not accepted.

## To check at the official source
- Overtime needs a written or electronic order: R-OT-06. Rate, holidays, weekly limit: R-OT-01, R-OT-03, R-OT-04, R-WH-09. Who pays for hours worked without an order: UNVERIFIED; ask before the default above is final.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] An approved short absence is never deducted; a refused one follows the company rule (test).
- [ ] The same hour is never paid twice: from the request and from a typed entry (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:
- Slice 1, server: nothing compiled or run locally (memory); CI is the test. 0050 is on main, so the PR runs the whole suite.
  Tests: `attendance/tests/short_absence_db.rs` (4), `compute.rs::approved_hours_are_not_late_early_or_short`, permission matrix, isolation
  registry with four FK probes, the check of built-in request facts. Not tested: a week of an hours-per-week pattern with an approved absence;
  a night shift; the PDF and Excel of the sheet do not show the covered minutes.

- Slice 2, server: nothing compiled or run locally (memory); CI is the test. `rustfmt` read every changed file; the client was generated.
  Tests: `attendance/tests/overtime_request_db.rs` (4), `payroll/tests/overtime_request_pay_db.rs` (2: one hour from request, sheet and entry;
  approved after the salary), unit tests in `overtime_request.rs`, `sheet/days.rs`, `sheet/value.rs`, `sheet/write.rs`, permission matrix, isolation
  registry with four FK probes. Not tested: a holiday or rest day with a request from end to end, a night shift, the PDF and Excel of the
  sheet (they do not show the request), two legal entities in one month.
- Slice 1, web: see the daily report 2026-12-17_0330_claude-web_T-0207.md for what was run.
- Slice 2, web (branch task/T-0207-web on #544 69b2a2eb; no cargo): `tsc -p web/tsconfig.json` clean; ESLint on every changed file clean;
  vitest one file at a time, all green: `time/overtimeRequest.test.tsx` 13, `time/overtimeRequestModel.test.ts` 6, `time/sheet/sheet.test.tsx` 44,
  `time/sheet/sheetModel.test.ts` 17, `time/sheet/confirm.test.tsx` 53, `time/shortAbsence.test.tsx` 14, `approvals/requestFacts.test.tsx` 32,
  `approvals/startsInModule.test.tsx` 15, `approvals/onBehalf.test.tsx` 29, `tasks/admin/path.test.tsx` 8, `lib/myPermissions.test.tsx` 7,
  `packages/i18n/test/i18n.test.ts` 32. Not run: the full web suite, the build and bundle budget, a real browser.
- Slice 2, server, merge of main (2026-12-19, merge commit 2a321b96): 8 conflicts, both sides kept (list in the commit). 0064 SQL hash
  `cb201a39881bfe2e` recomputed after the merge = the signed one; main ends at 0062, #543 takes 0063. `rustfmt --check` clean on the changed
  Rust files; client regenerated (`npm run generate` in contracts/tools). No local cargo (another agent may compile); CI is the test.
  CI of b28a4265: only the gapless-migrations test red (0063 not yet on main). Second merge of main (62f7a1bb: 0063, #553, #556, #557):
  `NotificationKind::ALL` 57 (counted), `delete_entry` gets the entry version, 0064 hash unchanged, client regenerated.

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-16 claude-backend: slice 1 claimed; spec written, server part built (migration 0051).
- 2026-12-17 claude-qa: integration PR #521 (0051-0054) reviewed: APPROVE (fast lane); slice 1 server (#496, 0051, SQL hash
  f86ba168f7c7e5e1 as signed) merged to main locally (noreply) with #499, #508, #500, #503. The printed request has words for the
  five new facts (joining commit c6ab566c); main's #522 names the day «يوم الاستئذان». Backlog q521-1..4. Card stays ACTIVE: rest open.
- 2026-12-17 claude-web: web part of slice 1 built on the server branch; in review.
- 2026-12-17 claude-qa: PR #524 (web slice 1) @ b64d4425 reviewed: APPROVE (fast lane), merged to main locally (noreply); conflicts
  only in web/AREA.md and the claude-web notebook (both sides kept). Review: reports/reviews/PR-524_T-0207-web-s1_review.md; backlog
  q524-1..4. Card stays ACTIVE: slice 2 (overtime) and the acceptance criteria that need the pay effect (T-0149 part 3) are open.
- 2026-12-17 claude-backend: slice 2, server, claimed; today's ways written down, spec above.
- 2026-12-19 claude-web: web part of slice 2 built on the server branch (#544 @ 69b2a2eb); in review, lands with #544 (merge #544 first).
  origin/main was NOT merged in: #544 conflicts with main in 8 files, one of them real code (`attendance/src/sheet/differences.rs`: main's
  `salary_month` against slice 2's `check_fields`). That merge belongs to claude-backend; issue 2026-12-19_t0207-s2-main-conflict.
- 2026-12-19 claude-backend: main merged into #544 (issue 2026-12-19_t0207-s2-main-conflict, raised by claude-web on PR #554); the web
  branch merges the new head of #544.
- 2026-12-19 claude-web: #544 @ 5e4eca0e merged into task/T-0207-web (main is in it; conflicts only in the card, AREA.md and the notebook,
  both sides kept). Notifications keep OVERTIME_REQUEST_WITHDRAWN beside main's kinds; tsc against the regenerated client clean; the
  difference form sends no `salary_month` (optional; ADD takes `target_month`); no entry delete in this PR. 13 vitest files green, ESLint clean.
- 2026-12-19 claude-qa: #544 @ 5e4eca0e + #554 @ aa6098c6 reviewed together: APPROVE (fast lane). 0064 SQL hash reproduced cb201a39881bfe2e.
  Merged locally (noreply) onto main bf0cf02b: #544 first, then #554, no conflicts; main had moved by #558 only and the merged code equals
  #558's change on top of #554 (patch-id), so neither PR's code changed. Review: reports/reviews/PR-544-554_T-0207-s2_review.md; backlog
  q544-1..6. Card → done. Open for the next demo walk: AC 1 (a first-time user finds it, QUALITY A.9) was not walked by the reviewer.
