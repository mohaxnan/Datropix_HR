# T-0203 — After the month: correct, second run, one payment outside the run, close

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | P32, P33, P37, P49 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (slice 1, server: merged); claude-web (slice 1, screens) |
| Status | ACTIVE: slice 1, server merged (#528), joined with T-0149 in #525/#527; screens merged (#537, 2026-12-17); slices 2 to 4 wait for T-0150 |
| Priority | P1 |
| Depends on | Slice 1: T-0198d (merged). "Paid now" of slice 1, and slices 2 to 4: T-0150 |
| Reviewer | claude-qa |
| Branch | task/T-0203-after-the-pay-month-s1 (slice 1) |
| Created / Started / Done | 2026-12-16 / 2026-12-17 / — |

## Goal
A mistake found after the lock is corrected with a paper that shows wrong, right and the difference. Somebody forgotten is paid now. Then HR closes the month, and nothing in it moves any more.

## What exists today (code read at ea3cb9e2, nothing run)
- A locked run and its payslips never change, and this stays so.
- One run per legal entity and month; a second one is refused.
- Legal limits are counted per run, not per month (T-0116, q311-2).
- Attendance of a paid month stays open until the month sheet is confirmed (T-0149); leave has no such closing.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | Correction of one locked payslip: wrong, right, difference, reason, printed paper; paid now or in the next open run. Work days added later say which month they belong to | claude-db → claude-backend → claude-web |
| 2 | A second run in the same month for chosen people; limits counted over the month | claude-backend → claude-web |
| 3 | One payment to one person outside any run, followed until paid, counted in his month | claude-backend → claude-web |
| 4 | Close the month: a check of what is open, then no change to pay, attendance or leave in it; reopen with a reason by a named right | claude-backend → claude-web |

Out (do NOT do here):
- Changing a locked payslip.
- Accounting entry (T-0204).
- Final settlement of a leaver (T-0152).

## Missing in cards that are being built (their card files are on open branches)
- **T-0198d**: as its migration stands, an entry in days does not say which month the days belong to; slice 1 here adds it.

## Slice 1: how a correction works (spec, claude-backend, 2026-12-17)
**In one line:** the locked payslip stays as it is; beside it stands a correction with what was paid, what is right, the difference and the reason; the
difference is one line of the next run that is still open, and that line names the month it belongs to.

| Question | Answer |
|----------|--------|
| How is "right" found? | Both ways, together. **Default: the month is calculated again with today's data** (contract, leave, punches, rates valid in that month, the entries of that run). On top of it HR may type the right value of a line (days, minutes or an amount). HR may also start from the paid payslip and only type, and may keep single lines as they were paid. Nothing is stored until HR has seen the three figures: the save sends the key of the preview back, and is refused when anything moved since. |
| Why is the calculation the default? | It uses the same rules as the run, so a repaired contract or leave needs no typing. It is only an offer: HR sees every line that moved. |
| What is never calculated again? | **Loans, advances, penalties and penalty refunds:** they are taken or given back in their own modules, and the locked line is the proof. **Late minutes:** the company rule of that day is not kept, and today's rule must not reach back; HR types the right amount. Lines of earlier corrections. |
| What can be typed? | Days of ABSENCE, UNPAID_LEAVE, WORK_DAYS_ADDED, WORK_DAYS_DEDUCTED; minutes of OVERTIME; the amount of LATE, of an entry of that run, and of a listed entry type. Wage, allowances, sick tiers and social insurance are not typed: the contract, the leave or the rate is repaired and the month calculated again. |
| Social insurance | The right month has its own contribution (its wage, its rate). The employee's share is inside the difference. The difference itself is no wage of the month that pays it: no contribution, cap or award is calculated on it again. The employer's share is shown on the correction and the paper, and changes no total of the paying run. Reporting it to the social insurance is done by HR; how is UNVERIFIED. |
| In favour of the employee | Paid in full in one run, whatever the caps say. |
| Against the employee | (1) Recovering overpaid wage is not in the list of deductions allowed without consent (R-DD-01), so HR must give the date of his written consent; without it the correction is refused. The paper has a place for his signature. Whether the law really asks for it here: question for counsel. (2) R-DD-02: it takes what is left of half the wage due after social insurance, the run's own entries, loans and penalties, so it moves none of them. What does not fit stays owed and goes into the next run. |
| Two corrections of one payslip | The second starts from the right values of the first. What HR typed or kept in the first stays unless typed again. Only the last one can be taken back. |
| No later run yet | The correction waits and stands in the list of open corrections. The first calculation of a later month that covers him takes it by itself. |
| A later run was already sent or approved | It is not disturbed: a correction made after the run was sent goes into the run after it. |
| A later run is calculated, not sent | It is marked "calculate again", as after a changed entry. |
| Employee has left | No later run covers him: the correction waits with `FINAL_SETTLEMENT` and stays in the open list. Putting it into the settlement by itself is T-0152. Until then HR enters it there by hand **and closes the correction** with the reason `FINAL_SETTLEMENT`: it then counts as settled, and no run pays it again if he ever comes back. While it is not closed, a later run that covers him again would pay it a second time (d516-5). |
| Moved to another legal entity | The next run that covers him pays, as for a loan. The old month cannot be calculated again for him; HR types. |
| Who makes it | `payroll.run.manage` (HR admin, owner). Never for oneself. A person does it: nothing creates, or pays, a correction by itself. |
| Who approves it | The approver of the run that pays it. No money moves before that run is approved and locked, and the one who sends a run never approves it. A second approval for the same amount would be a click without a new question. |
| Taking it back | A mistake: with `payroll.run.manage`, while no sent, approved or locked run holds a part of it. It stays in the list as cancelled. |
| Never twice | What is still owed = the difference less what stands on the payslips of other runs. There is no second counter that could disagree. The correction row is locked while a run takes it. |
| The paper | PDF, Arabic or English: the changed lines with paid, right and difference, the three totals, the reason, the run that pays, signatures. It says when the amount is not paid yet. Every download is audited. |

**Closing a correction by hand** (`POST …/payslip-corrections/{id}/cancel` with `reason`): `MISTAKE` = it never counted, status CANCELLED;
`FINAL_SETTLEMENT` = it is right and HR settled the rest, status SETTLED, only for somebody who left. The next correction of the same payslip
starts from the second kind, never from the first.

**Words for the web (d516-5), ar / en:**
| Where | Arabic | English |
|-------|--------|---------|
| Correction with `waits_for` FINAL_SETTLEMENT | انتهت خدمة الموظف، فلن يدخل هذا الفرق في مسير قادم. أدخله في مخالصته النهائية، ثم سجّل هنا أنه سُوّي. إن لم تسجّله فقد يُصرف مرة ثانية إذا عاد الموظف إلى مسير لاحق. | This employee has left, so no coming payroll run settles this difference. Enter it in the final settlement, then record here that it is settled. If you do not, it may be paid a second time when the employee is in a later run again. |
| Its button | سُوّي في المخالصة النهائية | Settled in the final settlement |
| Question before it | هل أدخلت {المبلغ} ريال في المخالصة النهائية؟ بعد التسجيل لن يصرفه أو يحسمه أي مسير. | Did you enter SAR {amount} in the final settlement? After this no payroll run pays or deducts it. |
| Button for a mistake | إلغاء التصحيح | Cancel the correction |
| `reason` NOT_LEFT | الموظف ما زال على رأس العمل: يُسوّى الفرق في المسير القادم. | The employee has not left: the next payroll run settles the difference. |
| `reason` NOTHING_OWED | لا يوجد مبلغ متبقٍ لتسويته. | Nothing is left to settle. |

**For whoever builds "paid now" (T-0150):** an amount paid that way must count in `corrections::settlements_of`, like a line of a locked run.
Otherwise the next run pays the same difference again. The test for it belongs in `corrections_db.rs`.

**Not in slice 1:** "paid now" (waits for T-0150); the employee's own view of the paper (he sees the line with its month on his next payslip); an
extra fact about corrections in the approver's request.
**Together with T-0149 part 3 (branch task/T-0203-basis, on top of #525): one changed day is settled once.**
| The locked payslip took attendance from | A day that changed after the lock | What HR sees in the correction |
|---|---|---|
| the confirmed sheet | **The sheet's difference wins.** The month is calculated again from that sheet, so the day is no part of the correction. Absence, unpaid leave, overtime and late minutes cannot be typed (`USE_SHEET`). | `attendance.from_sheet` true, with `differences_waiting` and `differences_added` |
| live attendance, or before T-0149 | **The correction wins.** A difference pays nothing against such a payslip, and the run says so (`ATTENDANCE_DIFFERENCE_NOT_PAID`). | `attendance.from_sheet` false; the changed day is a line of the correction |

Words for the web: `differences_waiting` > 0: "في هذا الشهر {العدد} يوم تغيّر حضوره بعد التأكيد. يُسوّى من كشف الحضور، وليس من هذا التصحيح." /
"{count} days of this month changed after the attendance was confirmed. They are settled on the attendance sheet, not in this correction."
`USE_SHEET`: "هذا البند محسوب من كشف الحضور المؤكد: صحّح اليوم نفسه في الحضور." / "This line comes from the confirmed attendance sheet: correct the day itself in attendance."

Known limits: (1) A difference is priced with the wage stored on the payslip. When the wage of that month is corrected as well, a day given
back is worth the old daily wage; HR types the rest. (2) Days added by hand (`WORK_DAYS_ADDED`) can still repeat a changed day; the counts above are
the warning.

## Slice 1 on the screen (claude-web, 2026-12-17)
| Where | What |
|---|---|
| Payslip of a locked run | Part "تصحيح هذه القسيمة": the corrections of this payslip and the button to a new one |
| `/payroll/runs/<run>/payslips/<employee>/correct` | Start (month calculated again, or the payslip) · on the payslip, right, difference per line · type the right value, keep a line as on the payslip, add a line · result and who settles it · reason, date of consent when money is taken back |
| `/payroll/corrections` (menu "تصحيحات القسائم") | Every open difference; those of people who left can be shown alone, because HR must settle them |
| Next run | The line names its month and has the paper beside it |

Decisions:
- **One address for the form**, not a dialog: it has a table, and HR goes to the contract or the sheet and comes back.
- The screen says "في القسيمة", not "paid": a locked salary may still wait for its payment (T-0150).
- **Right value, never the difference**, is typed; 0 removes the line. Lines that are repaired elsewhere have no field, and a sentence says where.
- **From a confirmed sheet:** absence, unpaid leave, overtime and late arrival have no field (the server would answer USE_SHEET); the page names how many changed days wait on the sheet and how many were added already, with the link.
- **A lost answer** while saving: the list is read, and a new correction with the same reason counts as saved. Otherwise HR is told to look first.
- `seq LATER_CORRECTION`, `IN_SENT_RUN` and the others: sentences under `fix.refused`; after a refusal the list is read again.
- The text on a locked run and in the question before the lock no longer says "record it in next month's run" but points to this function.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/reports/** (paper), backend/crates/{attendance,leave}/** (closed month, slice 4), web/src/modules/payroll/**, its mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Correct one locked payslip by two days: the paper shows the three figures, and the other payslips did not move.
2. Pay it now; next month does not pay it again.
3. Make a second run for two people: the month limit of deductions counts both runs.
4. Close the month and try to change a leave in it: refused, with the reason.

## States and error cases
- Two corrections of one payslip: the second starts from the first.
- Difference against the employee: the deduction limits apply, the rest is carried on.
- Employee already left: the difference goes to his settlement.

## To check at the official source
- Limits of deductions and late wages: R-DD-01, R-DD-02, R-DD-04. How a correction is reported to social insurance and the wage file: UNVERIFIED.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] No correction, second run or outside payment is ever paid twice (test).
- [ ] The limits of a month hold over all its runs (test, closes q311-2).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result: slice 1, server: full CI on a throwaway branch with migration 0055 as 0051 (run 49930882817, code of c262ad81 on main of 2026-12-17):
  `rust` green, in it `corrections_db.rs` 9 of 9 (also two runs and two saves at the same moment), `payroll_db.rs` 61, `permission_matrix.rs` 8;
  `isolation`, `contract`, `restore-drill`, `e2e` green. `node` red: one test asks for the names of the two new lines in `packages/i18n` (issue 2026-12-17_correction-line-names).
- Slice 1, screens (one file at a time): `corrections` 18, `payroll` 20, `payments` 16, `deleteRun` 6, i18n 32 passed; `tsc` and `eslint` clean. Looked at with the mock, Arabic, 1280 and 375 px.
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-17 claude-security: integration PR #528 (0055-0058) reviewed (joining code cb3d42f4, 4383b85c, d48ee6e4, 7f150761, run_table
  fixture): APPROVE (fast lane), merged --no-ff into main (noreply) with main's #520. Slice 1 server (#516, 0055) is on main. Review
  `reports/security/2026-12-17_claude-security_PR-528_integration-0055-0058.md`; q528-1..5 in T-0116.
- 2026-12-17 claude-web: screens of slice 1 built on main with #529 and #518, and on #533; in review. "Paid now" still waits for T-0150.
- 2026-12-17 claude-security: #527 (T-0203 basis: a correction reads attendance as the corrected payslip did; one changed day is settled
  once) merged to main inside #529 (APPROVE, fast lane, noreply merge). Every order of difference / correction / run deletion / ignore /
  setting change checked by reading: paid once (ignore = never, by HR's decision). Review
  `reports/security/2026-12-17_claude-security_PR-529_525_527_payroll-from-sheet.md`.
- 2026-12-17 claude-qa: #537 (slice 1 screens, head d0d90d17; #533 was already on main) reviewed: APPROVE (fast lane), merged --no-ff
  into main (noreply). Figures are the server's; no money computed on the web. Review
  `reports/reviews/2026-12-17_claude-qa_PR-537_T-0203-web.md`; q537-1..5 in T-0116.
- 2026-12-28 claude-backend (order decided by claude-orch): slice 3, the single payment outside the run, is NOT built here. It
  is built once, under T-0261 S2, and that closes this slice too. Order of the payroll work after the settlement items of
  T-0152: T-0261 S1, T-0250 S2 (cut-off and pay day), T-0261 S2, T-0204 S1 (why the total changed), then slice 4 of this card.
