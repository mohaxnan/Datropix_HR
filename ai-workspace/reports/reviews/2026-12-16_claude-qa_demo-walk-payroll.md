# Demo walk — payroll slice 1 (spec 14 §8) and department head (T-0171)

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-16, 01:14–01:45 (Riyadh) |
| Build | `6b619e78`, local demo, invented data only |
| How | Playwright + installed Edge (headless), Arabic, 1280 px; steps 1, 2, 7 and the org chart again at 390 px. PDFs looked at as images, Excel files read cell by cell |
| Verdict | **CHANGES REQUESTED before the Owner tries it: faults 1 and 2.** The flow works end to end and every total agrees. No data-isolation, sign-in or data-loss fault was seen |

Main walk: Jeddah, December 2026, EMP-0027 (the employee behind `employee.demo`). Riyadh, November (locked) was used for
people without pay. Screenshot names below are files of the walk folder on the Owner's machine (not in git).

## Steps of spec 14 §8
| Step | Result | What was seen |
|------|--------|---------------|
| 1 history in the file | Passed | run → payslip → «ملف الموظف» opens the pay tab. November 9,425.00 / 1,106.36 / 8,318.64, year total, "locked does not mean paid" |
| 2 deduction | Passed, with fault 7 | sentence before saving names 150.00, «مخالفة مرورية» and December; the row appears under December |
| 3 recalculate, payslip | Passed, with faults 2 and 4 | «مخالفة مرورية 150.00» on screen and in the PDF |
| 4 bonus, refused send | Passed, with faults 3 and 8 | net marked as before the last change; server answers 409; after recalculation «مكافأة 200.00», net 8,682.81; sent |
| 5 dialog after sending | Passed | says December was sent for approval and offers January 2027 |
| 6 approval, review copy | Passed, with **fault 1** | approved; handover sheet is a review copy on screen, PDF and Excel, no signature column |
| 7 lock, print | Passed | PDF 2 pages: header and page number repeated, signature and date columns, three boxes, count 20. Printing on paper: not tested |
| 8 department, two people | Passed | 6 people 87,290.61; 2 people 29,046.87; only those chosen, in PDF and Excel. Nothing chosen: a clear message |
| 9 month in history | Passed | December + November = 19,050.00 / 2,048.55 / 17,001.45 |
| 10 report Excel | Passed | «حسب المكون»: 11 Arabic names, no codes |
| 11 employee | Passed | only his own payslips. Handover, run, own and other pay tab: denied. Server: 403 on pay history, another payslip, payroll report |
| 12 phone (1, 2, 7) | Passed, with fault 10 | pay tab, dialog, handover fit; no page is wider than the screen. A real phone was not used |

## Steps of T-0171
The demo has no warehouse unit: «العمليات» was used, head = EMP-0040 (`employee2.demo`), parent head = EMP-0001.
| Step | Result | What was seen |
|------|--------|---------------|
| 1 set the head | Passed | name and date on the chart; warning count goes 6 → 4 |
| 2 chain + request of a worker | Passed, with fault 6 | letter request waits for EMP-0040 by name; he approved it and the letter was issued |
| 3 request of the head | Passed | goes to EMP-0001, not to himself |
| 4 clear the head | Passed | chart and designer warn (6 units, nobody covers them). A new request went to the HR manager and its history says why |

## Totals compared (Jeddah, December, locked)
| Source | Gross | Deductions | Net |
|--------|-------|------------|-----|
| Run page, handover page, handover PDF, handover Excel, report page, report Excel | 312,000.00 | 29,711.49 | 282,288.51 |

Riyadh November: run page and handover page agree on all three; the list of runs shows the same gross and net (171,248.96 / 15,100.03 / 156,148.93). One page per employee:
20 pages for Jeddah, 12 for Riyadh (8 without an amount are left out and the screen says so).

## Faults, most important first
1. **The approval page shows raw data to the person who approves the payroll.** It reads `employee_count 20`,
   `month 2026-12`, `net_total 28228851`: the net is in halalas, so 282,288.51 SAR looks like 28 million. The step says
   «الدور: owner». There is no legal entity and no link to the run; the inbox row shows neither month nor amount. Letters
   have the same fault (`letter_type SALARY_CERTIFICATE`). Shots `06c-request`, `06b-inbox`, `23e-request-employee.demo`.
   Likely: `web/src/modules/approvals/RequestDetailPage.tsx` (the `facts` list, and `useStepActorLabel()` called without
   the roles); facts written in `backend/crates/payroll/src/runs.rs`.
2. **English codes on every December payslip**: `ATTENDANCE_PARTIAL`, and `NO_ATTENDANCE_RECORDED` after a
   recalculation. `NET_NEGATIVE` has no text either (found in the files, not seen). Not in the PDF. Shot `03d-payslip`.
   Likely: `warning` block of `packages/i18n/locales/{ar,en}/payroll.json`.
3. **«أرسل للاعتماد» looks dead when entries changed.** The server refuses, but nothing visible changes: the yellow note was
   already there. Shot `04c-send-refused`. Likely: `act()` in `web/src/modules/payroll/PayrollRunPage.tsx`.
4. **Jeddah December starts with old figures and an untrue note.** It says entries changed; none did (migration 0037 marks
   every calculated run). Every employee has 8 absent days. The first recalculation moves the net from 199,200.24 to
   282,088.51 for one deduction of 150, and nothing explains it. Shots `03a-run-dec-jeddah`, `03c-run-recalculated`.
   Demo data: recalculating Jeddah once beforehand would avoid it. The step text also says "draft"; both runs are «محسوب».
5. **8 of 20 people in Riyadh have no contract**, so payslip and history are all zeros. Riyadh is the first run in the list and
   EMP-0004 is its second name. Shot `01c-payslip`. Demo data (`demo-seed-*`), not a product fault.
6. **A department head who is an ordinary employee has no «الموافقات» in his menu.** He can reach the request from the
   notification, or by typing the address. Shot `24a-head-home`. Likely: `SELF_SERVICE_NAV` in
   `web/src/app/layout/NavLinks.tsx`.
7. **«هذا الحقل مطلوب» stays red under a filled field** until the next save. Shot `02c-dialog-filled`. Likely:
   `EntryDialog.tsx` / `EmployeeEntryDialog.tsx`.
8. **Sending for approval has no confirmation**, although the page says it cannot be edited afterwards and 20 warnings are open.
9. **Notes that do not fit the state**: a locked run still says «راجع الموظفين المعلَّمين قبل الإرسال»; with no earlier month all
   20 people are «جديد هذا الشهر». Shot `01b-run-locked`.
10. **Phone**: in the list of runs and in the run table the net is outside the screen until you swipe; text links are 22 px high.
    Shots `12-1a-runs`, `12-1b-run`.
11. **Words**: «مستقطعات» is still in the payroll report description (spec 14 §5 asks for «الحسميات»); the legal entity has three
    names (المنشأة، الكيان النظامي، الكيان القانوني); «الإدارة» and «القسم» for the same thing; path name `Default`; codes
    `PHONE` / `TRANSPORT` in the allowances table; «8 تنبيه», «2 يوم»; «لديك إشعار جديد» says nothing; every handover file of
    a month has the same file name.

## Not tested
Printing on paper, a real phone, the English interface, `hr.demo`, the 60-person PDF, the bank file.

## Restore
- Before the walk: `pg_dump` of both databases into the demo's `.state/` (git-ignored): `app-before-walk-20261216.dump`
  (1,135,941 bytes, 88 tables), `keycloak-before-walk-20261216.dump` (286,959 bytes, 101 tables). Both listed by
  `pg_restore` and restored once into a scratch database: contents identical.
- After the walk: restored beside the live databases, compared (88 and 101 tables identical, same owner and grants), then
  swapped by name. Keycloak was restarted; api, worker and web were not. The walked databases were dropped, the dumps kept.
- After the swap, before any sign-in: Keycloak identical; the app differed only in the worker's `jobs`, `job_claims`,
  `job_schedules`.
- State now: both December runs «محسوب» (Jeddah again with its recalculation note), both November runs locked, no unit
  has a head, the letter path is the old one. `payroll.demo` and `employee.demo` signed in through the browser.
  `tenant.admin` has a password only and is asked to set up the authenticator, as before; the set-up was not completed.
- Left behind by the proof: sign-in rows (sessions, audit, sign-in events). File storage was not backed up or restored: files of
  letters issued in the walk may remain there, and no row points to them.
- The walk removed `tenant.admin`'s authenticator several times on the local demo realm, as `smoke-login.mjs` does, to sign in again.
- At about 01:32 the demo stopped answering for a short time while other builds used the memory. It recovered by itself.
