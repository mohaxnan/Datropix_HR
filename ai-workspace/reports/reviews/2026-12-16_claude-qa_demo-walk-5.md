# Demo walk 5 — report filters, Excel files and the payroll notice (T-0191, T-0191w)

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-16, 08:15–08:30 (Riyadh) |
| Build | main `ce1244c6`, local demo, invented data only |
| How | Playwright + installed Edge (headless), Arabic, 1280 px, as hr.demo, payroll.demo and tenant.admin. Excel read with openpyxl and compared with the screen's tables by a script |
| Verdict | **Names, figures and the notice are right. One part of step 1 could not be shown with the demo's data.** 2 medium and 4 low faults; none about isolation, sign-in or data loss |

Screenshot names are files of `walk5/shots`, the workbooks of `walk5/files`, on the Owner's machine (not in git).

## Steps
| Step | Result | What was seen |
|------|--------|---------------|
| 1 departments of the entity | **Not shown by the demo** | The form asks the server again for each entity. Both entities use all five departments under «الإدارة العامة», so both lists equal the full list. Nobody in Riyadh is in «الإدارة العامة»; it is offered as the parent, as designed |
| 1 chosen department removed | Passed, but only with a stand-in | (a) an address with Jeddah and a department id that does not exist: it leaves the form and the address, and the message is shown. (b) the browser was given a Riyadh list without «تقنية المعلومات»: after Jeddah → Riyadh the department was removed with the message «الإدارة التي اخترتها ليست من إدارات هذا الكيان، فأُزيلت من المرشحات…». A department that both entities have stays |
| 1 figures | Passed | Headcount 20 and 20 of 40. Attendance, leave, end of service, documents, loans and discipline for Jeddah list only Jeddah people; payroll for Riyadh only Riyadh people |
| 2 Excel | Passed, with faults 1, 2, 4 and 5 | 18 files. The catalogue has **eight** reports, not seven; each was exported with and without entity and department. Loans and discipline are empty for Jeddah «تقنية المعلومات», so they were exported again with «العمليات». «الكيان النظامي» and the department by name, «جميع الكيانات ضمن صلاحيتك» without a choice, no id in any cell. Every table row on the screen has the same figures in the file |
| 3 notice | Passed, with fault 3 | Riyadh December sent. The owner reads «مسير رواتب ديسمبر 2026 لـداتروبكس التجريبية - الرياض بانتظار قرارك.» in the bell and on the page; it opens the request. Withdrawn; the run page is word for word as before |
| 4 Jeddah December | Passed | «محسوب», not sent, 311,800.00 / 29,561.49 / 282,238.51; the page is word for word as at the start |

The payroll report always needs a run, so "without entity" there means no entity chosen; the file then names the run's entity.

## Faults
1. **Medium: the Excel of a payroll run that is not approved does not say so.** The screen warns «هذا المسير لم يُعتمد بعد، والأرقام
   قد تتغير.» The file has neither this nor the run's status. Expected: the status on the information sheet. `2-payroll-none`
2. **Medium: the end-of-service Excel leaves out the warning of the screen** that the rules await legal review and the figures are
   an estimate only. `2-eos-liability-both`
3. **Low: a notice stays «بانتظار قرارك» and unread after its request is withdrawn or decided.** The owner has nine or more such
   payroll notices and an empty inbox. `3-notifications`, `3-notifications-after`
4. **Low: codes in words' place.** End-of-service Excel, notes column: `NO_CONTRACT`. Discipline report on the screen: `absence_day`,
   `late_15_no_impact` after the sentence. `2-discipline-ops`
5. **Low: the Excel and the screen use different words**: «القسم» / «الإدارة», «قرض» / «سلفة», «سلفة راتب» / «سلفة على الراتب»,
   «حصة المنشأة» / «حصة الشركة».
6. **Low: the information sheet leaves out the period when the date fields are empty** (leave, discipline, end of service, headcount).
   The screen states it. In the documents file the column «تاريخ الانتهاء (هجري)» is empty in every row, while the
   screen shows the Hijri date.

## What remains in the demo
- One more withdrawn payroll request on Riyadh December, and its notice (read). Both December runs are calculated and not sent.
- Older notices written before this build still name the sender, as designed. Several come from walks 2 to 4.
- The walk-3 rejection note is still on the Jeddah run.
- Sign-ins have a password only, as before; the owner's inbox is empty.

## Not tested
- The server's narrowing of departments with real data: it needs a department that one entity does not use. None was created, because
  the product cannot delete a department.
- The notices of an approved, rejected or long-waiting run; phone width, English, print, the files in Excel itself.
