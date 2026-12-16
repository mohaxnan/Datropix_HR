# Demo walk 4 — requests on behalf of an employee (T-0190) and a rejected payroll run (T-0189)

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-16, 07:11–07:35 (Riyadh) |
| Build | main `fb77b438`, local demo, invented data only |
| How | Playwright + installed Edge (headless), Arabic, 1280 px. Screenshots checked on contact sheets |
| Verdict | **T-0189 and T-0190 work as asked.** No isolation, sign-in or data-loss fault was seen. Faults 1 and 2 should be fixed before managers approve requests sent on behalf |

Screenshot names are files of the walk folder `walk4/shots` on the Owner's machine (not in git).

## Steps
| Step | Result | What was seen |
|------|--------|---------------|
| 1 on behalf, as HR | Passed, with faults 1, 2 and 4 | Leave, correction, letter and loan sent for EMP-0014 from the picker. Each opened his screen with his name. Each request says «الطلب يخص: فهد ناصر المثالي · EMP-0014», «مقدّم الطلب» is the HR person. The leave, letter and loan lists show it under EMP-0014; the HR person's own leave, letters and loans stayed empty. Reload, Back and Forward: one POST each, no second request |
| 1 loan change | Passed | «لا يبدأ هذا الطلب من هنا», and the sentence that only the employee asks for it |
| 1 plain employee | Passed | no on-behalf field; every address with `?for=` of another person gives «لا تملك صلاحية لعرض هذه الصفحة» |
| 2 for oneself | Passed | employee2.demo (EMP-0040) sent all four from the same picker; each belongs to him |
| 3 rejected run | Passed | Riyadh December. After the rejection «رفض المعتمِد المسير.», the note, the steps and the link, for the sender, HR and the owner. Recalculated: same figures. Sent again: a new request, no trace of the old rejection on the run, for the sender and the owner. manager.demo may not open the run |
| 3 history | Passed | sender reads «رُفض — بواسطة معتمِد (مالك الشركة)»; names elsewhere; no ids |
| 4 facts for the approver | Partly | Leave: type, dates, days, pay, note. Correction: day, recorded state, times, reason. Loan and letter: fault 3 |
| 5 Jeddah December | Passed | «محسوب», not sent, 311,800.00 / 29,561.49 / 282,238.51; the whole page is word for word as at the start |

## Faults
1. **Medium: the approver's inbox does not say whom a request is for.** Steps: HR sends leave, a correction and a loan for
   EMP-0014; manager.demo opens «الموافقات». Seen: the three rows carry only the HR person's name (EMP-0008), with the approve
   button beside it. Expected: the employee's name in the row. From the code, the decision dialog does not name him
   either; that dialog was not opened. `5-inbox`
2. **Medium: the correction's details show «الموظف: —» to the approver** (and to the employee himself). The name is only in the
   lower card. Cause: the screen reads the employee record, which answers 403 for both; HR sees the name.
   `5-mgr-corrections-behalf`, `6-emp2-d40567f3`
3. **Medium: the loan and letter requests lack facts.** Loan: no first month and no note; both are one click away behind
   «افتح السلفة». Letter: the purpose the employee typed is not on the request page and there is no link to the letter.
   `5-mgr-loans-behalf`, `7-mgr-loan-page`, `6-hr-b940fe76`
4. **Low: «طلباتي» of the HR person lists requests sent for others without the employee's name.** `2-my-requests`
5. **Low: a day with a waiting correction looks unchanged**, «غائب» with «طلب تصحيح» still offered. A second request for
   the same day was not tried. `2-correction-sent`
6. **Low: after «أعد الحساب» the rejection notice still says to press «أعد الحساب»**, until the run is sent.
   `9a-recalculated`

## What remains in the demo
- Eight cancelled requests (EMP-0014: 4, EMP-0040: 4) and their cancelled leave, correction, letter and loan records. Balances
  are as before. They cannot be deleted.
- Riyadh December: one rejected and one withdrawn payroll request. The run is «محسوب», not sent, its page is word for word as
  at the start (171,150.00 / 14,037.52 / 157,112.48).
- **Jeddah December shows «رفض المعتمِد المسير.» with a test note from walk 3 («تجربة فحص: رفض من الجوال»).** The new
  build makes that older rejection visible. It goes away when the run is sent again; this walk was told not to.
- Notifications of these requests. November runs stay locked, 40 and 24 sheet rows still open, the owner's inbox is empty,
  all sign-ins have a password only, as before.

## Not tested
- A request sent for an employee of an entity other than the HR person's own: the HR person and EMP-0014 are both in Riyadh.
  For a Jeddah employee (EMP-0027) the screens were opened and showed the right name; nothing was sent, to keep her out of
  the Owner's run.
- The neutral sentence for someone who sees the run but may not read its request: no demo user is in that position.
- «طلب رحلة عمل» on behalf, approval of any request, phone width, English.
