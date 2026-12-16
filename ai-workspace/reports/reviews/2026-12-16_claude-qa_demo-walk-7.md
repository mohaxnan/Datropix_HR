# Demo walk 7 — change an entry, work days, files, attendance sheet

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-16, 20:48–21:18 (Riyadh) |
| Build | `3d761151`, local demo, invented data only |
| How | Playwright + installed Edge (headless), Arabic, 1280 px. HR; manager and company owner only to approve one leave |
| Run used | Riyadh, December 2026. The Owner's run (Jeddah) was only read: 311,800.00 gross, 282,238.51 net, no entries, before and after |
| Verdict | **Changing entries and work days works, and every sum is exact.** The same day can still be taken twice with no warning in this build, and a leave approved after the calculation is not noticed |

## Walk 7

### Money first

**W3. The same two days were taken twice, without a word.** EMP-0028 (9,950.00 a month) had approved unpaid leave on 14 and 15 December. I also took
2 work days off by hand for the same dates. Both were deducted: 663.33 + 663.33 = **1,326.66**, net 8,623.34, "الأيام المدفوعة: 27 من 31". The dialog, the row and the
payslip gave no hint: only the two general warnings that everybody has. T-0216 (`DEDUCTED_DAYS_MAY_REPEAT`) is on main but not in this build. Its text
is a warning on the payslip after the calculation; it does not stop anything, and in the row it will be one more "تنبيه" among 20 people who have them.
Tested with unpaid leave, not with an absence from punches: the run has no punches.

**W4. A leave approved after the calculation does not mark the run.** The unpaid leave was approved, the run still said it was up to date and could be
sent. Only a recalculation that nobody asked for took the 663.33. Read in the code, not tried: the lock step checks again for changed penalties and
loan instalments only, so a late leave would be locked with the wrong pay.

**Correction to W2 of walk 6 (loan payout).** I wrote that the instalment can be missed in silence. That was too strong: I had read the send step but not
the lock step. `loans_changed` in `runs.rs` refuses the lock and sends the run back to be calculated and approved again (read, not tried). So the money is not lost;
the fault is that HR learns it only after the approval. W2 is a wasted approval, W4 is the wrong money.

All other sums were exact (halalas rounded once per line):

| Step | Expected = screen |
|------|-------------------|
| Start | deductions 14,370.85 · net 156,779.15 |
| 500 deduction, EMP-0010 | deductions 14,870.85 |
| changed to 350 | 14,720.85 |
| only the name changed | 14,720.85 |
| 350 changed to 2 days: 22,250 / 30 × 2 = 1,483.33 | 15,854.18 |
| back to 350 | 14,720.85 |
| EMP-0022: 2 days off (1,123.33) and 1 day added (561.67); EMP-0014: 1 day added (331.67) | gross 172,043.34 · deductions 15,844.18 |

### Step by step

| # | Step | Result |
|---|------|--------|
| 1 | Change an entry | Works: mark in the cell, "تعديل", save. The bar says "بند معدّل واحد". From amount to days the free name is dropped without saying so; on the way back it must be typed or chosen again |
| 2 | Work days | Works. Payslip and PDF say "حسم أيام عمل" and "إضافة أيام عمل" with the days and the amount. The note is required with days and stays off the payslip. Same day twice: W3 |
| 3 | Files | Attaching and removing work. **Opening could not be tested**: the demo has no virus scanner, so every file ends as "تعذّر فحصه" |
| 4 | Ticked people without a payslip | **Not reached.** It appears only when somebody leaves between the ticks and the calculation, and I could not end a contract only for this. A person with a 0.00 payslip is printed, not listed |
| 5 | Confirm the attendance sheet | **Understandable.** Opens at its top, and so does the page after confirming. "قراراتك وتأكيد الكشف لا تغيّر أي راتب الآن" stands above the work, and the same is said before and after confirming. Confirmed and reopened for October (no punches) |
| 6 | Payslip opens at its top | **Yes**, 5 of 5 |

### Faults, ranked by how much they would anger him

1. **W3**, then **W4**.
2. **An approved leave cannot be taken back.** If HR enters a wrong leave and it is approved, neither the employee's leave page nor the request offers a
   cancel, and the server refuses it for an approved request. HR can only leave the money wrong or add days by hand.
3. **A file that could not be scanned vanishes from the list.** The cell's list still says "أضف ملفًا", with no count, also after a reload. The user
   thinks the upload failed and attaches it again. The advice "أزله ثم أرفقه مرة أخرى" cannot help while there is no scanner.
4. **The last column is still cut at 1280 px**, "الفرق عن الشهر السابق" (walk 6, fault 5). The longer rows also make the table about a third longer.
5. "الأيام المدفوعة: 32 من 31" after adding one day: correct sum, strange words. Better "31 + 1".
6. The leave form on behalf says "تُحتسب 2 يوم من رصيدك" for unpaid leave: it is not a balance, and not HR's own.
7. After a change the cell shows three numbers: "350.00", "+2 يوم", "-350.00". The middle one is the new value, but nothing says "was / will be".
8. The payslip shows "أيام الاستحقاق 31 من 31" and further down "الأيام المدفوعة: 29 من 31".
9. Coming back from a payslip puts the table at its top; the user looks for the employee again.
10. The button "تأكيد بلا أثر على الرواتب" suggests that the normal "تأكيد الكشف" does have an effect. Today neither has.

**Demo machine:** free memory fell to 0.02 GB once. Several requests answered 500 or 503, and two saves needed a second look. Nothing was stored twice.

### What remains in the demo

- My 5 entries and the file are deleted; the October sheet is open again (its history keeps both steps).
- **One unpaid leave stays** on EMP-0028, 14–15 December, note "فحص تجريبي walk7" (fault 2). Riyadh December is now 171,150.00 gross, 15,034.18 deductions,
  **156,115.82** net; it was 156,779.15.
- Two more free names in the list: "حسم زي ٧", "حسم زي معدل ٧". The sign-in codes added by this walk were removed.

### Not tested

- Opening a file; the list of people without a payslip (step 4).
- An absence from punches next to days taken by hand; T-0216 itself.
- Confirming a month that has punches: Riyadh November needs 24 decisions, 3 of them on HR's own record. Its page was only read.
- Changing overtime hours; two people changing one entry at the same time; 375 px; English.
