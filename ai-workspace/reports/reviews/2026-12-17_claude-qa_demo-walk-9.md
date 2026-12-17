# Demo walk 9 — salary table, payroll month, custody, requests, tasks, leave taken back

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-17 04:05 to 05:20 (Riyadh) |
| Build | `7e8da0d7`, local demo, migration 54, invented data only |
| How | Playwright headless Chromium, Arabic, 1280 px and 375 px. HR, manager, two employees, payroll officer, company owner (home page only) |
| Runs used | Riyadh December 2026. The Owner's run (Jeddah December) was only read: 311,800.00 gross, 282,238.51 net, no entries, same calculation time before and after |
| Verdict | **No wrong amount and no leak found. The fault he will meet first: any file he attaches himself is refused by the demo** |

## Money first

All sums checked by hand:

| Step | Expected = screen |
|------|-------------------|
| Run at the start | 171,150.00 gross, 15,410.85 deductions, 155,739.15 net |
| Parts of each pressed amount (EMP-0018, EMP-0038, net of EMP-0026, all five totals) | each adds up; insurance 9.75 % of basic + housing |
| Excel of those shown (3 of 20, operations, Saudi) | right people, chosen columns, numbers as numbers, total 28,896.87 |
| Excel of all, after the overtime of EMP-0022 | 20 rows; every column adds up to its total, net 155,977.17 |
| Overtime EMP-0022, 2:30: (16,850 + 6,000) / 240 × 2.5 | 238.02, explained in four lines on the payslip and in the PDF |
| Overtime from Excel: 26:30, 2:30, 1:15, 2:30 | 1,382.97 · 140.10 · 108.59 · 197.92; gross 173,217.60 |
| Entries deleted, leave of EMP-0018 taken back (+376.67) | 156,115.82 net |
| Leave of EMP-0028 taken back (+663.33) | 14,370.85 deductions, **156,779.15** net |
| Loan payout corrected | no amount changed, the run needs no new calculation |

## Faults, ranked by how much they would annoy him

1. **No file of his own can be attached.** The demo has only the test scanner, which accepts three built-in sample files. Any other file ends in "تعذّر فحصه",
   "أعد الفحص" gives the same, and the leave request cannot be sent until the file is removed. This touches every place with a file. The real scanner is still an
   open Owner decision (T-0111). I went on with the built-in sample picture. He should be told before he tries.
2. **The printed leave request has no dates.** The paper shows "إجازة مرضية" and "عدد الأيام 1", not from when to when. It has no company name either.
3. **A leave that was taken back still says "معتمد"** at the top of its request page and in "كل الطلبات". Only the line inside the page says "ملغاة".
4. **A new monthly allowance still asks for an English name.** It is required; saving with the Arabic name only is refused ("هذا الحقل مطلوب"). The code is no longer asked.
   The same holds for a custody type, a request type, a question in a form and a question in a task.
5. **Overtime file: the text contradicts the template.** The window says: choose «وقت إضافي» and write minutes only (150). The template has «عمل إضافي» and a column "2:30".
   For a duration it refuses (2:75, or 2.5) the screen says only "في الصف خطأ. راجعه في إكسل"; the clear reason is only in the file of refused rows.
6. **On the phone the payslip cannot be downloaded without dragging the table sideways**: the PDF button lies outside the screen at 375 px. In «إجازاتي» the state of each leave is outside too.
7. **After a change the run still shows the old totals and a green "أرسل للاعتماد" at the top.** The notice with "أعد الحساب" sticks to the bottom edge. Sending is refused, so nothing wrong goes out.
8. **"The step now" is to confirm the attendance sheet**, yet that sheet says confirming changes no salary. It can be skipped, and the page says so.
9. **The manager must answer a task without seeing the request behind it** ("السجل المرتبط خارج صلاحياتك"): asked whether the equipment is available, he cannot see which equipment.
10. **Old notices on the owner's home page**: "بانتظار قرارك" for runs and a leave decided long ago, beside "بانتظاري: 0". Task notices carry a number only (TSK-…), no title.
11. **"كل الطلبات" does not say which month or entity** a payroll approval is for; about ten rows look the same.
12. **Custody: all nine types come without an undertaking**, while the page says the employee reads it before he confirms. HR must switch it on for each type.
13. The department filter of the employee list includes sub-departments (operations brings sales) without saying so; the same filter in the salary table does not.
14. Excel of employees: nationality as code (SAU, JOR), and it opens on the information sheet. The list shows no number of people, and "EMP-0001" breaks over two lines.
15. English or codes on Arabic screens: "Fallback" in the approval paths, roles as "employee، hr_officer", the source of the insurance rates, "c_0e09571d" in a task.
16. Words: the person who only receives a result is told "أُنجزت مهمة أسندتها", which he did not assign; "31 يوم", "150 دقيقة" in the payslip PDF (2:30 on the screen); "تنتهي خلال 6 يوم"; "1 يوم بأجر 100٪".
17. The difference from last month lists the items that changed, without amounts. The note on a damaged return is not on its paper (by design: notes are not printed).

## Step by step

| # | Step | Result |
|---|------|--------|
| 1 | Salary table | **Works.** Filter, columns, order, parts, Excel, print of those shown (3 slips, marked as draft). The choice of columns is kept after a reload |
| 2 | Payroll month | **Works.** 8 expired contracts, each true in the run; one over half the wage; a new leave request appeared at once with a link. The links I followed (a contract, the row in the run) lead to the right place; the attendance sheet opened by its address |
| 3 | Company names | Double name refused with advice; stopping a name works, and a stopped name is refused in Excel |
| 3 | Overtime setting | The page explains both choices with an example. **Not switched**: the setting is for the whole company and would touch the Owner's run |
| 3 | Allowance, Arabic name only | **Cannot be done** (fault 4) |
| 4 | Employee file, list | First page answers: where is he, what is missing, what ends soon. Filters, columns and Excel work (faults 13, 14) |
| 4 | Change from 1 January | Saved, shown as coming, cancelled; the old position stays |
| 5 | Custody | **Works from both sides**: hand-over, undertaking with a tick, objection with reason, correction, transfer, damaged return with a missing charger. HR is not in his own list, and the server refuses him too (tried). The three papers (hand-over, return, clearance) are clean, one page each |
| 5 | Damage to pay | Nothing is deducted by itself; HR enters the amount by hand in the run. The window says so |
| 6 | Requests | **"Where is it?" is answered in under ten seconds**: name of the person, since when, due date, step 1 of 2. Remind works. Print: fault 2 |
| 6 | Medical paper | The manager sees only "مستند مرفق": no name, no button; the server's answer to him carries no file name either. HR has the button |
| 6 | Form with a file field | Made, published, sent, approved. The field itself warns not to ask for medical papers there |
| 7 | Tasks after approval | **Works.** Answer "no" opened the purchase task for the payroll officer, with the answer on it; the "yes" task stayed closed: "لم تُفتح: لم يتحقق شرطها". The applicant sees the result only. The log tells all of it |
| 8 | Leave taken back | Both done. The window shows the runs concerned and that this kind has no balance; balances unchanged. The run asks for a new calculation and refuses sending before it |
| 9 | Loan payout corrected | Cash to bank transfer. Reference is required, a date before the approval is refused, first record and reason are kept |
| 10 | 375 px | Payslips (fault 6), custody receipt, leave request, menu: readable, no page wider than the screen |

Faults of walk 8 I saw mended: the run says by itself that something changed; overtime in hours in Excel; no code for an allowance; leave can be taken back on the screen.

**Demo machine, not the product:** for some minutes free memory was near zero; pages answered 500 and 503 and a sign-in took over two minutes.

## What remains in the demo

- Riyadh December: calculated, not sent, no entries, 171,150.00 / 14,370.85 / **156,779.15**. Riyadh August stays locked (walk 8).
- Both test leaves are cancelled, with reason, and stay in the history. New in the history: one rejected sick leave of EMP-0040 (22 December), one approved equipment request with two finished tasks.
- Stopped: request type "طلب معدات (فحص walk9)" and its task rule. Retired: assets W9-0001 and W9-0002. Cancelled: one job change of EMP-0014.
- Six names left by earlier walks are now stopped ("إكسل ٨", "لوحة ٨", "زي ٧" and the like); they can be used again with one press.
- Loan of EMP-0038 (1,000.00): the payout now reads bank transfer, TRF-W9-01. It was cash. The correction cannot be deleted, only corrected again.
- Notices to the demo users from all of this. The sign-in codes added by this walk are removed; all six users have a password only.

## Not tested

- The other choice of the overtime setting; an allowance saved with an Arabic name only.
- **M1 of walk 8** (bank file of an approved run with old amounts): not in this walk, so not known whether it is mended.
- Opening the medical paper as HR (only the button was seen); real files; more than one file.
- The transfer confirmed by the new holder, a lost item, the custody request of an employee.
- Excel of "كل الطلبات", the English print, paper, English screens.
- The finish of an employee entry in steps (#526): not in this build.
