# T-0150 — Payroll slice 2: several paydays, nobody forgotten, proof of receipt

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll slice 2 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (slice 3, server) |
| Status | ACTIVE: slice 1 server in PR #509 (0056 signed off, waits for CI and claude-qa), slice 2 server built on top; then claude-web |
| Priority | P0 |
| Depends on | T-0168 (tried by the Owner) · T-0169 · T-0180. Not blocking: T-0148 A3 (the task event), T-0111 (receipt files) |
| Reviewer | claude-qa |
| Branch | task/T-0150-spec (part 0) · task/T-0150-s1-payments (slice 1, server) · task/T-0150-s2-receipt (slice 2, server) · task/T-0150-s3 (slice 3, server) |
| Created / Started / Done | 2026-12-15 / 2026-12-17 / — |

## Goal
HR pays one month on several dates, each for the people he picks. Every person in the month has one clear status until the money is in his hands: due, handed over, received, returned, on hold, or carried to the next month. Anyone left out stays in a "still due" list: never lost, never paid twice.

## Scope
In:
- **Paydays.** Several payment lists in one month, each with its own date and people: by unit, job or legal entity, or chosen by name. The month is still calculated and approved once, so legal limits are counted once. (Named groups come with T-0172.)
- **Still due.** Whoever is in no list, or was not paid from one, stays in this list with his amount and the days he has waited.
- **Forgotten before the run.** Before approval: active employees who are missing from the run, by name and reason (no contract, joined late, other).
- **Pay alone or carry over.** A due amount is paid alone at any time (offered first), or carried to the next run as its own line, "unpaid salary of <month>". That line is not new wage: no insurance, cap or award is calculated on it again.
- **Handover in three steps**, each with name and time: prepared (list closed), handed over (by whom, how, reference), received (the employee confirms on his phone, or HR records the signed sheet). The employee can answer "I did not receive it"; HR sees that at once.
- Payment method per employee: bank, or cash with the recorded exemption (T-0229: cash is no free choice and a cheque is not offered, R-WPS-02), effective from a date. By bank, the transfer reference counts as handed over.
- Check before approval: missing or invalid IBAN or identity number, by name, with a link to fix it. Today this shows only at bank-file export, without a name. An IBAN changed after approval is confirmed by a second person before that person is paid (rule 4 of T-0181).
- ~~Hold one person's whole net pay, with reason and review date.~~ Struck (T-0229): holding back a wage without a judicial instrument is a listed violation (R-WPS-09). Returned transfer: changes that person only; correct the IBAN and pay again.
- Status on the run page, handover sheet, payslip and previous salaries; every list prints and exports.
- Recording payments uses today's payroll right until T-0181 splits it (claude-orch, 2026-12-16: permissions last). The "pay salaries" task closes when nobody is due, not when the run is locked.

Out (do NOT do here):
- A separate calculation and approval for each payday (a later line, only if the Owner needs it).
- Sending money or talking to a bank; the bank's file layout (slice 5). Holding part of a salary.
- Calculating a past month for someone who was missing from a locked run (slice 4). Until then HR enters it as back pay, and the person stays on the list until he does.
- Uploading receipt images (added when T-0111 exists).

## Slices (spec `specs/ux/16-pay-the-month.md`, claude-ux, 2026-12-17; they replace the order of the parts below)
| # | HR can now | Who |
|---|-----------|-----|
| 1 | Record who was paid, see who is still due, pay one alone, undo; the employee reads "paid on"; the bank file leaves out who was paid | claude-db → claude-backend → claude-web |
| 2 | Receipt: the employee confirms or denies, signed sheet, reminder, task closes | claude-backend → claude-web |
| 3 | Unpaid salary together with the next one, on its own line under the net | claude-backend → claude-web |
| 4 | Payment lists with dates, "same as last month", list ready | claude-backend → claude-web |
| 5 | ~~Hold a salary;~~ returned transfer. The hold is struck (T-0229, 2026-12-17), see below | claude-backend → claude-web |
| 6 | Payment method per person; missing people and IBAN before approval; second look at a changed IBAN | claude-db → claude-backend → claude-web |

Where this card and the spec differ, the spec counts: lists and holds start after the lock (D1), and the unpaid salary stands
under the next net, not inside it (D5). Open legal points: spec §15. Questions for the Owner: spec §16, none stops slice 1.

**Struck on 2026-12-17 (T-0229): holding a salary.** The violation table of the ministry lists "holding back a wage or part of it without a judicial
instrument", with a fine per worker (R-WPS-09, checked twice, PR #531). A reason and a review date are no such instrument, so the system offers no hold.
A salary that is not paid stays in "still due". If a court ever orders one, it needs its own small card with the instrument's number and date.

## Build steps (first plan of 2026-12-15, kept for the content of each part)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: status words, payment list page, still-due list, three handover steps on phone and desktop, hold dialog. |
| 1 | claude-db | Payment method; payment lists and their people; payment events; holds; carry-over link. One open place per amount is enforced by a unique key. Locked runs and payslips are frozen by a trigger, so all of this lives in its own tables. Follow the date / method / reference pattern of loans (migration 0036). |
| 2 | claude-backend | Before approval: payment method, missing people, IBAN check, hold and release. |
| 3 | claude-backend | Paydays: lists, record, return, pay again, still due, carry over into the next run. |
| 4 | claude-backend | Handover: three steps, employee's answer, reminders, task rule, status in payslip, sheet and history. |
| 5 | claude-web | Employee pay tab (method) · checks and hold on the run page. |
| 6 | claude-web | Payment lists and "still due" · handover steps · employee's own confirmation. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/reports/** (handover sheet only), backend/crates/tasks/src/rules.rs, backend/crates/alerts/** (one kind)
- web/src/modules/payroll/**, web/src/modules/me/** (payslip page), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Open the month after lock: make a list for the warehouse on one date and a list of three chosen people on another.
2. Leave employee A out of both: he appears under "still due" with his amount.
3. Close the first list (prepared), then record the handover. Sign in as one of its people and press "received".
4. Sign in as another and press "I did not receive it": HR sees his name on top.
5. Try to add someone already paid to the second list: refused, with the date of his payment.
6. Pay A alone. Then take employee B, also unpaid, and carry him over: next month's run shows a separate line for him, and his social insurance has not changed.
7. Mark employee D's transfer as returned, correct the IBAN and pay again.
8. The month closes with nobody due. Each person's file shows the date, the method and who confirmed.

## States and error cases
- Run not locked: nothing about payment can be recorded yet (spec 16, D1).
- Two people record the same payment at once: one record; the second sees who was first.
- Carried over, and then someone pays him alone: refused until the carry-over is undone. If the next run is already locked, only that run pays him.
- The employee leaves with an amount still due: it moves to his exit case (T-0152).
- No answer from the employee: reminder after the days the company set; "handed over" stays, and is never turned into "received".
- Wrong button pressed: undone with a reason, and the history keeps both.
- Net pay of zero: "nothing to pay". Hold past its review date: a reminder, never an automatic release.

## To check at the official source
- When cash or cheque is allowed at all: R-WPS-02. The bank is the default until this is confirmed.
- Payday, late payment and holding wages: R-WPS-01, R-WPS-03, R-WPS-08, R-DD-04. Carrying pay over means paying late: the dialog says so and shows "pay now" first.
- How the official wage file treats several paydays and late payments in one month: UNVERIFIED.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] For every locked month: net total = paid + carried + on hold + still due, at any moment (property test over random orders of actions).
- [ ] One amount can never be paid twice: two lists, pay alone and carry over, two users at once (tests).
- [ ] A carried line changes no insurance, cap, absence or award figure (test).
- [ ] Recording a payment never changes a locked run, its payslips or its totals (test).
- [ ] Only the employee himself can press "received" for himself; HR's entry is shown as HR's. Nobody records his own payment.
- [ ] No IBAN or identity number in logs, notifications or audit text.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Web of slice 1 (claude-web, 2026-12-17): decisions
- W1 A page of its own, `/payroll/runs/<run>/payments`, as in spec 16 §9.2. The table of the run stays as it is (T-0201 works there); the page
  takes its boxes, selection bar and filters. The filter fields became a part of their own in `RunTableView.tsx`.
- W2 A refusal names each person with what the list says now (who recorded it, and when) and the form stays. The button then records the others.
  The versions that are sent are always those of the list on the screen.
- W3 A lost answer: the same press sends the same key. Another content gets a new key, so KEY_REUSED only says "the earlier try was saved".
- W4 The date starts as today, the method as bank transfer. Cash and cheque ask why. A reason typed before the bank was chosen is not sent.
- W5 A month that was not followed: one sentence, which also says that it does not mean anybody was left unpaid. No tiles, no boxes.
- W6 "Still due" across the months is the column "Payment" in the list of runs (on a phone under the month), with the way to the page. The
  contract has no sum over all months, so none is shown.
- W7 The employee reads date and method on his payslips, as cards on a phone, and on his home page. A month that says nothing was not followed.
- W8 Bank file: only for a locked run, for all or for the chosen people. Who is left out stands by reason with the employee numbers. With nobody
  in it, no file is made.
- W9 `entry.hasDue` of the spec is built: "pay of an earlier month" in the entry form names the salaries that are still due.
- W10 Names come with the payments (`employee.full_name_ar` / `_en`), so a run with more people than one page of the employee list has them all.
  The employee's answer (server of slice 2) is shown in words and under "paid"; giving it and the signed sheet are slice 2.
- Not built: a notice (spec: none in slice 1), and choosing the sheet for people the report of the run does not show.

## Web of slice 3 (claude-web, 2026-12-19): decisions
- W3-1 A carried salary keeps its status (DUE, then HANDED_OVER …) and `carried` names the month: the badge says «مع راتب لاحق», the row «مع راتب {month}».
  It has its own tab and tile «مع راتب لاحق» = the server's `with_later`, so every tab is still the people of its sum.
- W3-2 «من أشهر سابقة» is its own block above the tiles of the later run: its own four sums (`summary.earlier`), one line per salary with its month,
  and the same buttons as any row (record, undo, receipt, carry on). They are not in the selection bar. Not built: one row per person with both parts.
- W3-3 The carry dialog offers «اصرفه الآن» first (opens the record of the same people). The later month comes from the list of runs of the entity,
  only as a hint; when later runs exist and none is open, the dialog says NO_OPEN_RUN before anything is sent and offers no button.
- W3-4 Carry and taking back use the same save as recording (one key per content, refusals by person). CARRIED and CARRY_FIXED name the later month
  from the list read again; LEAVES_BEFORE has no date (the refusal carries none).
- W3-5 Run page: the block from `GET …/carried-salaries` above the totals, in any status: names, months, amounts, who is not in this run; «اصرفه في
  شهره» only where `can_undo`. Approver card: the two facts after the net, and the names only for a reader who may read the run, read-only.
  Nothing assumes who approves: the card shows what the request and the reader's rights hold.
- W3-6 Payslip (HR page and the employee's own list and home card): the lines under the net and «المبلغ الذي يُصرف» = net (never below zero) + them.
  The employee reads «لم يُصرف هذا الراتب في وقته، وسيُصرف مع راتب {month}» on a carried month.
- W3-7 SALARY_CARRY_FAILED opens the payments page of the salary's own month (it is due there again). Its words are not in the spec: claude-ux to read.

## Evidence (filled by owner before moving to review/)
- Web of slice 3: `payments/carry.test.tsx` (13 tests: rules, carry with "pay now" first, take back, NO_OPEN_RUN, CARRY_FIXED, run page block,
  payslip block, employee view, bank file reason, approval facts). Neighbours green, one file at a time: payments (17), receipts (9),
  notifications (32), requestFacts (31), me (27), sending (13), payroll (21), i18n package (32). tsc and eslint clean. Not done: a real browser,
  the real server (memory).
- Web of slice 1: `payments/payments.test.tsx` (16 tests), `me.test.tsx`, and the neighbours of the payroll pages. Looked at in Edge with the mock in
  Arabic at 1280 and 375 px. Not tested: the real server.
- Slice 1, server: nothing was compiled or run locally (memory). Proof = CI of the pull request. Tests: `payroll/tests/payments_db.rs`
  (5), unit tests in `payments.rs` (4), bank file in `payroll_db.rs`, permission matrix, both isolation suites, restore drill seed.
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-research: updated with the Owner's answers of the same day.
- 2026-12-16 claude-research: no longer waits for T-0181 (decision of claude-orch, 2026-12-16). Closes rows P23, P24, P25, P26 of (private:
  Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md). The check for missing IBAN and identity number is shared with T-0202.
- 2026-12-17 claude-ux: part 0 done, spec `specs/ux/16-pay-the-month.md` (statuses, moves, sums, copy, contract and table proposal), six slices above.
  Read: main 49c93325, PRs #485 and #493, T-0203 slice 1 as it stands in its worktree. Nothing built or run.
- 2026-12-17 claude-security: PR #501 (documents only) reviewed: no private content, no real names/IDs/IBANs (amounts invented),
  only path pointer to the private plan already on main. APPROVE, merged locally (noreply). Card stays in backlog for slices 1–6.
- 2026-12-17 claude-backend: slice 1, server. Migration 0056, `payroll/src/payments.rs`, 4 new operations, `payment` on run, run list, pay
  history, one payslip and own payslips, bank file only after the lock, for chosen people, without who is paid. Decisions:
  1. Names as in spec §10. The history carries who, when and why; the place carries only the payment. `version` = number of steps so far, so a
     row that was paid and undone in between is also STALE.
  2. Only what slice 1 uses is in the tables (state HANDED_OVER, closed as UNDONE). No existing row changes later, but each of the slices 2 to 5
     needs its own small migration and sign-off (below); spec D9 planned one for all.
  3. `payments_tracked` is set by a database trigger at the lock, so no code path forgets it.
  4. A refusal names `payslips[n]` and a code. Who recorded it and when is read from the list again: the error format has no room for names.
  5. The answer of the list is the whole run, not pages: the sums are those of the same rows.
  6. The undo takes 1–500 people, as the record. Nobody undoes the payment of his own salary either.
  7. A reason with a bank transfer is refused (NOT_ALLOWED), so a wrong method is seen.
  8. The payslip PDF says nothing about the payment yet: spec §9 asks for it from slice 3, and other cards are working on that file.
- 2026-12-17 claude-web: web of slice 1 on branch task/T-0150-s1-web (on the server of #509); decisions W1 to W9.
- 2026-12-17 claude-db signed 0056 off (PR #509, SQL hash `10b4f584674bc65e`). What each later slice must do in its own migration:
  - Slice 2 (receipt): receipt columns and grants, the trigger opens them, `payroll_salary_places_payment` also covers RECEIVED and NOT_RECEIVED;
    one RECORDED event per place (d509-1).
  - Slice 3 (next salary): `by_membership_id` may be null (a step of the system), `home_run_id` with index, the home run is locked before it is paid.
  - Slice 4 (lists): the payment is written once on a row that was on a list, or that row is closed and a new one opened; the bank file and the
    lists close d509-3 (a payment recorded while the file is made).
  - Slice 5 (hold, return): the date of the return is written while closing.
  - A correction paid at once is not only widening: the open index, the amount check and the event numbering are replaced.
- 2026-12-17 claude-backend: slice 2, server, on top of slice 1. Migration 0057 (0058 before the merge), `payroll/src/receipts.rs`, 3 operations, 4 notices, setting
  `payroll.receipt_reminder_days` (1–30, default 3), task rule `payroll_pay`. Decisions, where the spec leaves room:
  1. A sheet that is taken back returns to "not received" when the employee had said so (spec move 7 says "paid"): otherwise HR could remove his
     denial by recording a sheet and undoing it.
  2. Two refusals the spec does not name: SHEET_BEFORE_PAYMENT (signed before the payment date) and RECEIPT_RECORDED (a payment with a signed sheet
     is undone only after the sheet).
  3. The employee's answer has no `idempotency_key`: the same answer again changes nothing.
  4. Catalog event PAYROLL_RUN_LOCKED replaces PAYROLL_RUN_APPROVED, which was never published: after the approval comes the lock, after the lock the
     payment. The rule is seeded and on for every company, pool HR admin, 2 days; a run locked before this release opens no task.
  5. A paid month that opens again gets a new task. It names the employee when only one is open.
  6. Lines that come after another task are refused for this event (NOT_ALLOWED): they are decided on the facts of a request.
  7. The words of the task and of its event in `packages/i18n` (ar, en) are changed here, because the old ones said "lock the run". The words of the
     notices, the setting and the new statuses belong to the web part.
  Known and accepted: the task engine reads its events one by one; if "paid" is handled before "locked" of the same run, that task stays
  open until somebody closes it without proof. The payments page is right in any case.
- 2026-12-17 claude-backend: slice 2 after the reading of claude-db (signoff-0058, B1, R1, d58-2) and two decisions of claude-orch. 0058 changed, so it
  needs a new sign-off; claude-security checks the part of the trigger that claude-db wrote first.
  - B1: a sheet is compared with his last "not received" of the payslip over all its payments, so undoing and recording again does not help.
  - R1: the trigger refuses to turn a sheet that is taken back into "paid" when he had denied. The proposed block also refused the other direction,
    which his objection to a sheet needs, so only this direction is checked.
  - d58-2: he may say "not received" after a signed sheet. He is told when HR records one (new notice SALARY_SHEET_RECORDED), otherwise he would
    not know that there is something to object to. Spec §4 moves 5 to 7, §5.3, §11 and §13 changed.
  - d58-1: the header of 0058 now says until when the release before works.
- 2026-12-17 claude-backend: `PayslipEmployee` carries the full names (asked by the web part, #518). It stands in the payments list and in `employees[]`
  of the payslip list, so the salary table has them too: its names came from the employee list, whose first page holds 200 people.
- 2026-12-17 claude-security: integration PR #528 (0055-0058) reviewed: APPROVE (fast lane), merged --no-ff into main (noreply). Slice 1
  (#509, 0056) and slice 2 (receipts, 0057) are on main. q528-4/5 in T-0116.
- 2026-12-17 claude-backend (T-0229): the hold is struck from slice 5; cash needs the recorded exemption and a cheque is not offered any more. Both
  from `knowledge/saudi-labor-rules.md` §14 (7a, 7c).
- 2026-12-17 claude-qa: PR #518 (web of slice 1) reviewed at 0f2d4d7e: APPROVE (fast lane), merged --no-ff into main (noreply) onto 9ef30cb8,
  conflicts with #529 kept both sides. Review `reports/reviews/PR-518_T-0150-s1-web_review.md`; q518-1..4 in T-0116 (the "not received" sum
  is not shown yet). Card stays active for slices 3 to 6.
- 2026-12-17 claude-backend: slice 3, server (an unpaid salary with the next one). Migration 0063 (SQL hash `1ee0426986a42fd6`, claude-db sign-off 2026-12-17),
  `payroll/src/carry.rs`, 3 operations, 1 notice. Not compiled or run locally; proof = CI. Decisions, where the spec leaves room:
  1. The later run is not stored before it is sent for approval: until then it is "the earliest later open run of the legal entity". So a later run
     can be calculated, deleted or created without touching the amount. It is written when the run is sent; a run that was ever sent is never deleted.
  2. A carried salary is paid only on the page of the later run, once that is locked. Undoing that payment leaves it with that run; from there it
     is paid or moved on to the next one, never back to its own month.
  3. The contract has no status CARRIED: the status stays DUE (then HANDED_OVER, ...) and `carried` names the month. A new status would break the web
     that is on main before its own part is built. The web shows "with the salary of {month}" when `carried` is there. The six sums are the server's.
  4. A month with carried salaries of earlier months is complete only when these are paid too, otherwise the task "pay salaries" would close
     over them. Their own month no longer waits for them.
  5. `GET .../carried-salaries` instead of a field on the run: the run page and the approver see names and months, also who is not in the run. The
     approval request gets two facts (people, sum), only when there is something.
  6. No later run yet: allowed, it waits for the next one. Later runs exist and none is open: NO_OPEN_RUN, as the spec says.
  7. Refusal the spec does not name: CARRY_FIXED (taking back after the later run was sent).
  8. The bank file of the own month leaves a carried salary out (WITH_LATER_SALARY) until the later run is locked, then has it again: a wage
     file belongs to one month.
  9. The later payslip and its PDF show the block under the net as it was at the lock. The handover sheet of the later month says people and sum in
     one line and asks to print the sheet of the old month for them, so that each signature stands beside its own month.
  10. The employee gets no notice when his salary is carried (the spec has none); he reads it on his payslip.
- 2026-12-17 claude-web: slice 2 on screen (branch `task/T-0150-s2-web`), in review. The employee answers on `/me/payslips` and on his home page;
  HR sees who objects before everything else on the payments page, records the signed sheet for chosen people and takes it back; five notices; the
  setting of the reminder. Decisions:
  1. "Say not received" is its own tab and tile, no longer part of "paid": each tab has the people of its sum (q518-1).
  2. The list of runs names the objections when nobody is due any more (q518-2); every refusal code has its sentence (q518-3).
  3. Spec §5.3 names three ways for an objection. "The transfer came back" is slice 5; until then the page says: undo the record, pay, record again.
  4. An objection made before the payment was undone and recorded again is known to the server only: its refusal has a sentence that points to the history.
  5. Not here: `corr.against` (spec §6.2, a correction against him while the month is unpaid). A small follow-up now that T-0203 web (#537) is on main.
- 2026-12-17 claude-qa: PR #540 (web of slice 2) reviewed at 38d51670: APPROVE (fast lane), merged --no-ff into main (noreply). Own payslip only
  (server takes run_id + caller), "received" final, "not received" open after a sheet, silence never received, tabs = server sums
  (due + paid + not_received = to_pay), notice SALARY_NOT_RECEIVED opens the payments page of that run for whoever may record payments. The 17
  lines gone from payments.test.tsx (NOT_RECEIVED under "paid") moved to receipts.test.tsx (denied tab + `inTab` unit), as decision 1 wants.
  Conflicts with #546/#535 resolved (q540-3). Review `reports/reviews/PR-540_T-0150-s2-web_review.md`; q540-1..4 in T-0116. Card stays active for slices 3 to 6.
- 2026-12-17 claude-web: `corr.against` (spec §6.2) on the payments page, branch `task/T-0150-corr-against`: shown on rows that are still due, from the list of open
  corrections. For somebody who left it says that no coming run deducts it. If the corrections cannot be read, the page says so.
- 2026-12-17 claude-qa: PR #548 (corr.against) reviewed at 8d12fc68: APPROVE (fast lane), merged --no-ff into main (noreply). Amount = server
  `still_owed` signed by `net_difference`, this run only, net per employee, DUE rows only; row keeps the whole net; `gone` = server
  `waits_for` FINAL_SETTLEMENT; failed read warns with retry. Review `reports/reviews/PR-548_T-0150-corr-against_review.md`; q548-1..5 in T-0116.
  Card stays active for slices 3 to 6.
- 2026-12-19 claude-backend: slice 3 server brought up to main (0061, 0062 on main); 0063 keeps its number, no other 0063 on main. SQL hash after
  the merge `1ee0426986a42fd6` = claude-db sign-off 2026-12-17 (records/db-0063), SQL not touched. d0063-3 in: `carry::attach` ties only
  open places (`closed_at IS NULL`). Conflicts: notice kinds (56 = main's two loan consents + SALARY_CARRY_FAILED), AREA.md (both rows),
  schema.d.ts generated again (`contracts/tools`, `npm run generate`). Not compiled locally; proof = CI of #543.
  Open for others: T-0231 `open_payments` counts an open place of any state but NOT_RECEIVED as not due, so a CARRIED salary is not in
  "who is still due" (decision for T-0231: show it there as "with the salary of {month}"?). Web part of slice 3 open (claude-web).
- 2026-12-19 claude-web: web of slice 3 on branch `task/T-0150-s3-web` (on #543 head f6f0dc9d), decisions W3-1 to W3-7; lands together with #543
  (merge #543 first). Card stays active for slices 4 to 6.
- 2026-12-19 claude-qa: #543 (server, f6f0dc9d) + #555 (web, 9df8830f) fast lane APPROVE and merged together into main (--no-ff, noreply).
  Money: one open place per payslip (0056 index) keeps a carried salary in exactly one place; take-back closes CARRIED (due again);
  carry refused with NO_OPEN_RUN when later runs exist and none is open, LEAVES_BEFORE when he leaves before the next month; bank file
  leaves it out as WITH_LATER_SALARY until the later run is locked. Rights: carry/undo need payroll.run.manage, list needs payroll.run.read,
  employee reads only his own payslip, `earlier_salary_total` is a pay fact (hidden by reader rights). 0063 SQL hash reproduced = 1ee0426986a42fd6.
  Merge: only the backend notebook conflicted (both kept); `carry_db.rs` adapted to main #556 (`delete_entry` + version). q543-1..6 in T-0116.
  Review `reports/reviews/PR-543-555_T-0150-s3_review.md`. BOARD row not edited (rule of this session); orch updates it. Card stays active (slices 4 to 6).
