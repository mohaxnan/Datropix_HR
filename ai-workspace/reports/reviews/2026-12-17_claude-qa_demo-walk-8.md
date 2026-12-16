# Demo walk 8 — money, employee panel, Excel entries, late changes, lock

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-16 23:38 to 2026-12-17 01:38 (Riyadh) |
| Build | `b8fb9ba5`, local demo, migration 48, invented data only |
| How | Playwright headless (Edge, later its own Chromium), Arabic, 1280 px. HR; manager and company owner only to approve |
| Runs used | Riyadh December 2026 and, for the lock, Riyadh August 2026. The Owner's run (Jeddah December) was only read: 311,800.00 gross, 282,238.51 net, no entries, same calculation time before and after |
| Verdict | **Every calculated amount was exact. The faults of walks 6 and 7 that I tried again (overtime, late leave, same day twice) are handled. One refusal is missing: the bank file can be downloaded with old amounts** |

The walk was cut short by the coordinator (a newer build waits): steps 7, 8 and 9 were not done.

## Money first

**M1. The bank file (WPS) of an approved run goes out with old amounts, without a word.** Riyadh December was approved at 157,300.48. I then gave EMP-0018
a monthly allowance of 100.00 (his December net became 10,045.00 instead of 9,948.33). «تحميل ملف حماية الأجور» still gave a file with 157,300.48 and 9,948.33. The right
total was 157,397.15. Only the lock found the change, and it put the run back to "محسوب". After that the page still said "حُمّل ملف حماية الأجور: 12 موظف،
بإجمالي 157,300.48", also after the recalculation, with nothing that says "do not send this file". HR who sends the file to the bank before the lock pays
the wrong amount. Proposal: give the file only after the lock, or run the same check as the lock before the download. The pay hand-over sheet
(«كشف تسليم الرواتب») is offered at the same moment; I did not open it.

No wrong calculated amount was found. All sums by hand:

| Step | Expected = screen |
|------|-------------------|
| Recalculated, nothing entered | 171,150.00 gross, 15,034.18 deductions, 156,115.82 net |
| Overtime EMP-0022, 2:00: (16,850 + 6,000) / 240 × 2 | **190.42** (walk 6: 158.68) |
| Overtime EMP-0014, 2:30: (9,950 + 3,500) / 240 × 2.5 | 140.10 |
| Overtime EMP-0016 from Excel, 90 minutes: (15,350 + 5,500) / 240 × 1.5 | 130.31 |
| After the Excel file (+1,250.50, −150.00, overtime) | 172,861.33 gross, 15,184.18 deductions |
| Unpaid leave EMP-0018, 1 day: 11,300 / 30 | 376.67; net 157,300.48 |
| One more day by hand | 376.67; deductions 15,937.52 |
| Allowance +100, so the unpaid day is 380.00 | net +96.67, 157,397.15 |
| One day added, EMP-0014: 9,950 / 30 | 331.67; net 9,481.14 |
| All entries deleted | 171,150.00 gross, 15,410.85 deductions, 155,739.15 net |

## Step by step

| # | Step | Result |
|---|------|--------|
| 1 | Recalculate, overtime | **Right, 8 hours a day.** The table shows "2:00 ساعة × 95.21", the panel explains the rule in words |
| 2 | Employee panel | **Works.** Every item has its source: العقد، بند ثابت، الإجازات، السلف، التأمينات with the rate, أُدخل هذا الشهر. Add 250, change to 300, delete: all there. From the payslip, both the browser's "back" and the link return to the same row, with the focus on the name |
| 3 | Excel entries | **Best part of the walk.** 12 rows: 5 ready, 7 refused, each with a clear reason (unknown number, negative, text, missing name, wrong kind, row twice, amount beside minutes). Arabic digits work in amounts, minutes and in the employee number. The refused rows come as a file with the reason in a last column. The same file again: "5 صفوف محفوظة من قبل", nothing doubled |
| 4 | Pay changed after the calculation | **Sending refused**, with name and reason: "سارة أحمد الاختباري (EMP-0018): تغيّرت إجازة بلا راتب أو مرضية". After the recalculation it says what changed: 10,325.00 → 9,948.33. Approved by the owner, pay changed again: **the lock is refused** in the same way and the run goes back to "محسوب" |
| 4 | Lock | Riyadh December was not locked. **Riyadh August 2026** had no run, so I made, calculated, sent, approved and locked it: 158,112.48 net, no loans, no penalties |
| 5 | Same day twice | **The warning appears**, only after the calculation, in the panel and the list of warnings. In the row only the count changes ("3 تنبيهات" instead of "تنبيهان"). Nothing in the form before saving |
| 6 | Leftover leave of EMP-0028 | Server preview only: 200, unpaid, 2 days, no balance, Riyadh December named with its state, no refusal. So it can be taken back. The preview does not say how much the pay changes. Not cancelled |
| 10 | Payslip PDF, one day added | One page, Arabic joined and readable. Both day lines are there: "أيام الخدمة في الشهر 31 من 31 يوم" and "الأيام المدفوعة". "31 + 1" is drawn from left to right, on paper and on screen. Who reads the line from the right gets "1 + 31 من 31". The sum is right, the order is not natural |

## Faults, ranked by how much they would anger him

1. **M1**, the bank file.
2. **A late change is found only when HR presses send or lock.** After the leave was approved the run still looked up to date, also after a reload.
   For the lock this costs a second approval by the owner. Better a mark on the run as soon as it is opened.
3. **The warning "same day twice" is easy to miss.** All 20 employees carry at least one warning, so "3" instead of "2" says nothing, and the question before sending
   does not name it. 376.67 would have been deducted twice with one more press.
4. **A new monthly allowance asks HR for a code in English** ("رمز بالإنجليزية، مثل TRANSPORT") and for an English name. Both are required.
5. **«مسير جديد» opens with Jeddah already chosen**, and I saw no way to delete a draft run made by mistake.
6. **Excel and screen differ for overtime**: minutes in the file, hours ("2:30") on the screen; "وقت إضافي" in the file, "عمل إضافي" on the screen. Days cannot be
   entered by Excel.
7. "31 + 1", see step 10. Better in words: "31 يومًا ويوم مضاف".
8. A refused row with a negative or unreadable amount does not show what was typed; a row with a wrong kind does not say that its amount is wrong too.
9. The panel cannot calculate: HR closes it first. The text says so.
10. Words: "12 موظف", "8 موظف"; in the PDF "31 يوم", "1 يوم", "150 دقيقة". The list of people left out of the bank file has numbers, no names. Every payslip file
    is still called `payslip-2026-12.pdf`.

**Demo machine, not the product:** free memory fell to 0.01 GB while other work ran. Saves took up to 23 s, several pages answered 500 or 503, and one approval ended in
500 after 65 s. It had stored nothing and worked the second time. The Owner would take this for a broken product.

## What remains in the demo

- **Riyadh August 2026, locked**, 158,112.48 net. It cannot be removed. It shows in the list of runs, in the payslips and in the totals of 2026.
- **An approved unpaid leave on EMP-0018, 21 December**, note "فحص تجريبي walk8". Like the one of walk 7 on EMP-0028, 14–15 December, it can be cancelled on
  the new build. I tried once to cancel it through the server; the request was refused (403) and I left it.
- Riyadh December is calculated, not sent: 171,150.00 gross, 15,410.85 deductions, **155,739.15** net (was 156,115.82). It has no entries. Its first approval is in the history.
- Free names in the list: "مكافأة إكسل ٨", "حسم إكسل ٨", "حسم لوحة ٨".
- All entries and the test allowance are deleted. The sign-in codes added by this walk are removed; all six users have a password only.

## Not tested

- **Step 7** (employee file; only its first page was read: it lists what is missing with a link to add each), **step 8** (tasks after approval), **step 9**
  (correct a payout record). Left for the walk on the new build.
- The lock by the payroll officer: HR sent and locked, the owner approved.
- Saving a corrected file of refused rows; files on entries; 375 px; English; paper.
- The hand-over sheet after a late change; a change while the run waits for approval.
