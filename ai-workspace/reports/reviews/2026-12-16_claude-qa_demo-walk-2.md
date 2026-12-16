# Demo walk 2 — after T-0184 / T-0185, and the attendance sheet

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-16, 04:27–04:51 (Riyadh) |
| Build | main `1712494e`, local demo, invented data only |
| How | Playwright + installed Edge (headless), Arabic, 1280 px and 375 px. Screenshots, PDF and Excel files looked at one by one |
| Verdict | **Payroll screens: ready for the Owner. Reports: CHANGES REQUESTED (fault 1).** No data-isolation, sign-in or data-loss fault was seen |

Screenshot names are files of the walk folder `walk2/shots` on the Owner's machine (not in git).

## Jeddah December, recalculated once
| | Gross | Deductions | Net |
|---|---|---|---|
| Before | 311,800.00 | 112,599.76 | 199,200.24 |
| After | 311,800.00 | 29,561.49 | 282,238.51 |
| With the test deduction of 150.00 | 311,800.00 | 29,711.49 | 282,088.51 |
| At the end (deduction removed, recalculated) | 311,800.00 | 29,561.49 | 282,238.51 |

Before, 8 days of absence were deducted from everybody although December has no punches. Now the run says there are none
and deducts nothing for it.

## Steps
| Step | Result | What was seen |
|------|--------|---------------|
| 1 deduction, EMP-0027 | Passed | 150.00 «مخالفة مرورية» in the run and the payslip, net 8,632.81 → 8,482.81. Saved with the amount empty, then typed at once: «150» stayed in the amount, the note in the note (6 tries, with and without Tab). The red text goes when the field is filled. Removed at the end |
| 2 confirmation | Passed | entity, month, 20 employees, net 282,088.51. Cancel: no call left the browser, still «محسوب» after a reload. Then sent |
| 3 approval | Passed, with faults 3 and 4 | inbox row, page and both dialogs in words and riyals; gross, deductions and net equal the run. «مالك الشركة», no codes. Refused send: red box «لم يُرسل المسير للاعتماد» with the reason and what to do |
| 4 reject | Passed, with fault 2 | a reason is required; the run is «محسوب» and its entries can be changed again |
| 5 payslips | Passed | both warnings in words. Payslip screen = PDF (9,425.00 / 942.19 / 8,482.81). Run page = report page = report Excel. Handover sheet: not tested, it needs an approved run |
| 6 department head | Passed | no «الموافقات» without a head, nor as head with nothing waiting; there with one letter waiting; gone after it was withdrawn |
| 7 attendance sheet | Passed, with faults 1 and 5 | see below |
| 8 phone 375 px | Passed, with fault 6 | net under each name in the runs list and the run; approval page reads in one column; sheet rows and people are cards with large buttons. No page is wider than the screen |

## Attendance sheet
- November has data: Jeddah 40 rows to decide (29 absences, 11 missing punches), Riyadh 24. October and December say there
  are no punches and show nobody as absent.
- «تأكيد الغياب» on one row: 40 → 39, also after a reload; the decided list names who decided and when. Undo: back to 40 with
  the same row. The page says decisions change no salary yet.
- Load time until the rows are visible: 1.2 to 2.1 s (four loads), 3.1 s the first time. Slowest call 0.9 s.
- Totals against the attendance report's Excel, Jeddah, November: **equal for all 20 people** in work days, present, absent, leave, late
  minutes and early-leave minutes (440 / 411 / 29 / 0 / 2,308 / 1,154). For this the entity had to be written in the address: fault 1.
  The sheet itself has no total row.

## Faults, most important first
1. **MAJOR — reports ignore the chosen legal entity.** Steps: التقارير → الحضور → dates of November, «الكيان النظامي» = Jeddah →
   «عرض التقرير». Seen: 40 people (both companies), on the page and in the Excel; the Excel does not name the entity. Expected: 20.
   In the same moment a **second filter form appears** under the first: the upper says Jeddah, the lower «كل الكيانات». Shot
   `07l-report-shown`. Choosing only the entity does nothing in all seven reports that have this filter: headcount, leave, attendance,
   expiring documents, loans, discipline, end of service. The payroll report is right. Cause (read in the code): `reportsUi.tsx`, `submit()`
   spreads `kept` after the filters, and its `legal_entity_id: undefined` removes the chosen one; `FilterForm` and `ReportBody` are
   siblings with the same `key={search}`. Not new with this build, but the attendance sheet now sends people there for its Excel.
2. **MEDIUM — the run page does not say that it was rejected, or why.** Back to «محسوب» with no trace; the person who sent it finds
   the reason only through the notification. Shot `04e-run-after-reject`.
3. **MEDIUM — the inbox row and the decision dialogs do not name the legal entity.** Two companies have a December run; the approver can
   approve from the row with month and net only. The request page names it. Shots `03d-inbox`, `03f-approve-dialog`.
4. **LOW — notification text**: «مسير الرواتب لـمحمد سعود المثالي بانتظار قرارك» reads as one person's salary. He is the sender; no month, no entity.
5. **LOW — «تقرير الحضور» on the sheet opens the report without the entity and month** of the sheet, so both must be chosen again.
6. **LOW — phone**: in the inbox the decision buttons are outside the screen until you swipe (they are visible on the request page). Shot `08a-phone-inbox`.
7. **LOW — warning count**: «20 تنبيهًا» although each of the 20 people has two; the number counts people.
8. **LOW — words**: «إجمالي الحسميات» 29,561.49 in the card but 1,108.33 under «الحسميات» in the table (insurance is a separate column);
   «المنشأة» / «الكيان النظامي» / «الكيان القانوني» still mixed; «صلاحياتي» shows the role as `employee`; withdrawing a request offers «إلغاء» beside
   «إلغاء الطلب»; the request page opened from «الموافقات» marks «طلباتي» in the menu.

Faults of the first walk seen fixed: 1, 2, 3, 6, 7, 8 and the net on the phone (10). Fault 4 is gone for Jeddah after the recalculation.
Fault 5 (Riyadh people without a contract) is still in the data.

## Not tested
«إعادة للتعديل» (not pressed, as asked), approving, locking, handover sheet, bank file, bulk decisions, completing a time or recording a leave
from the sheet, the manager's view of the sheet, whether the second form also comes up in reports other than attendance, English, a real
phone, printing.

## State left, read back at 04:48
- Jeddah December «محسوب», not sent, no entries, no recalculation note; the page text is the same as after the first recalculation.
  Riyadh December not touched. Both November runs «مقفل», same figures.
- Sheets: 40 and 24 rows open, none decided. No unit has a head; the letter path is as before. Owner's inbox empty.
- `tenant.admin` and `hr.demo` have a password only again, as before: the first sign-in asks to set up the authenticator.
- **Cannot be removed from the screens**: one rejected payroll request (`#525EB942`) and one withdrawn letter (`#0C6CB8E8`) in the history, with
  their notifications; audit rows of the entry, the undone decision, the head and the path. No database was edited or restored.

---

# Walk 3 — after #418, #421, #425

2026-12-16, 05:57–06:04, main `8c4727da` (new bundle served, new wording seen). Same method and rules; screenshots in `walk3/shots`.
Verdict: **all points passed. The Owner can press «إعادة للتعديل».**

| Point | Result | What was seen |
|-------|--------|---------------|
| 1 return for changes | Passed | a note is required. The run page says «أعاد المعتمِد المسير للتعديل», shows the note, the next steps and a link to the request; the run is «محسوب». A deduction of 150.00 was added, calculated and sent as a **new request** with 29,711.49 / 282,088.51 |
| 1 the old request | Passed | after the recalculation it still shows 29,561.49 / 282,238.51 and says the run changed. The owner has no buttons on it and only the new one in the inbox. Checked on the screens; no direct call to the server was made |
| 1 reject the new one | Passed, with walk-2 fault 2 | run «محسوب» and editable; deduction removed and recalculated |
| 2 seven reports | Passed | entity Jeddah: one form, the entity in the address, only Jeddah's people (headcount 20, leave 20, attendance 20, documents 6, loans 1, discipline 2, end of service 20). «مسح المرشحات» brings both entities back |
| 2 Excel | Passed | attendance: 20 people, total row 440 / 411 / 29 / 2,308; headcount: 20 |
| 2 payroll report | Passed | Jeddah December 311,800.00 / 29,561.49 / 282,238.51, one form |
| 3 warning text | Passed | «في المسير 20 موظفًا لديهم تنبيهات», and the list column «موظفون لديهم تنبيهات» |
| 3 link from the sheet | Passed | Jeddah with 1–30 November, and with 1–31 October |
| 3 phone inbox, 375 px | Passed | a card; the three buttons are inside the screen, 44 px high. Rejecting from there works |

Walk-2 faults fixed: 1, 3 (row and dialogs name the entity), 5, 6, 7. Not looked at again: 4 and 8.

## Faults
1. **MEDIUM, still open (walk 2, fault 2)** — after a *rejection* the run page says nothing; after a *return* it does. The reason is only in the request.
2. **LOW, new** — HR reads «أُعيد للتعديل — بواسطة المستخدم #A684FD2F» in the request's history: a code instead of the owner, whose account has no
   employee. Shot `1h-request1-after-recalc`.
3. **LOW, new** — the Excel names the entity by its internal id («الكيان القانوني (المعرف)», a UUID) instead of its name.

Not tested: «إلغاء الطلب», which HR still has on a returned request. Read in the code only: the decision reaches a run only through the request it belongs to
now (`payroll/src/decision.rs`), so cancelling an old one should not touch a run sent again.

## State left, read back at 06:03
Jeddah December «محسوب», not sent, no entries, 311,800.00 / 29,561.49 / 282,238.51; the page is identical to the start of this walk, and its table to
the one after the first recalculation of walk 2. Riyadh and both November runs unchanged, sheets 40 and 24 rows open, owner's inbox empty,
`tenant.admin` with a password only, browser closed. In the history for good: one returned request (`#12A86E5F`), two rejected ones (`#BA0F4DC0`, `#53A4F9BD`),
their notifications and audit rows.
