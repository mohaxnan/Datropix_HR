# Demo walk 6 — a first-time HR user does payroll: add, deduct, undo, print, loan

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-16, 10:56–11:07 (build `a33e733e`) and 19:24–19:48 (build `63b3bb4b`), Riyadh time |
| Build | local demo, invented data only. Goals 1–3 were entered on the first build and calculated on the second |
| How | Playwright + installed Edge (headless), Arabic, 1280 px, then 375 px. Signed in as HR; manager and company owner only to approve the loan |
| Run used | Riyadh, December 2026 (existing, not the Owner's). January 2027 was tried first and is refused: "لا يمكن إنشاء مسير لشهر لم يبدأ بعد." |
| Verdict | **At 1280 px the Owner would succeed now.** On a phone he would not reach payroll at all. One likely wrong amount (overtime) and one way to lose a loan instalment without notice |

The Owner's run (Jeddah, December) was only read: 311,800.00 gross, 282,238.51 net, no entries, same calculation time before and
after. Screenshots and PDFs are in the walk folder `walk6` on the Owner's machine (not in git).

## Money first

**W1. Overtime is paid lower than the project's own rule file expects (probable wrong money).**
EMP-0022: basic 12,000.00, full wage 16,850.00, 2 hours.

| Way | Arithmetic | Result |
|-----|-----------|--------|
| System | (16,850 + 6,000) / 288 × 2 | **158.68** |
| `knowledge/saudi-labor-rules.md` TC-OT-01 (divisor 240) | (16,850 + 6,000) / 240 × 2 | **190.42** |

The divisor is 30 × daily hours, and daily hours = weekly hours / work days (`calc.rs`, `runs.rs` line 1177). The result fits 48 weekly hours
over a 5-day week, 9.6 hours a day, more than the 8-hour day. It affects every employee with such a contract; the late-minute deduction
uses the same divisor. The divisor is marked as practice, MEDIUM confidence, in the rules file (R-OT-02), so this
needs a decision (cap the day at 8 hours, or refuse 48 hours with two rest days), not only a code fix. The screen does not show how the value was made.

> Correction, walk 7: the lock step checks the loan instalments again and refuses the lock, so W2 is found late, not lost. See the walk 7 report.

**W2. A loan paid out after the calculation is missed in silence.** The payout was recorded while the December run was already
calculated and the first instalment is December. The run showed no mark, `needs_recalculation` stayed false, and "تمت المراجعة، أرسل للاعتماد"
was still offered. Only a recalculation that nobody asks for took the 333.33. In the code only entries raise that flag, and the send step checks only
that flag (read, not tried: I did not send the run).

Everything else was exact by hand:

| Step | Gross | Deductions | Net |
|------|------:|-----------:|----:|
| Start | 171,150.00 | 14,037.52 | 157,112.48 |
| +300 addition, +158.68 overtime; −500, −3 × 200 | +458.68 | +1,100.00 | −641.32 |
| Expected = screen | 171,608.68 | 15,137.52 | 156,471.16 |
| Loan instalment 333.33, expected = screen | 171,608.68 | 15,470.85 | 156,137.83 |

## Goals

Clicks are counted from the main menu; typing is not counted.

| # | Goal | Result | Clicks | Hesitation, words |
|---|------|--------|-------:|-------------------|
| 1 | Take 500 off, with a note | Found | 4 (+1 recalculate) | The buttons start at 979 px, below the first screen. The sentence above the table, "اضغط الزر «+» في سطره", leads there. Arabic digits ٥٠٠ are accepted |
| 2 | Add 300, free name, note | Found | 4 | "قبل الحفظ" says what will happen. Clear |
| 3 | 2 hours overtime | Found | 4 | No value before the calculation, no formula after it |
| 4, 10 | Take a wrong 5,000 back | Found (new undo) | 3 from the table | On the first build the row offered nothing. Now the mark opens the list. The mark says only "لم يُحسب بعد", not that it can be deleted. Works before and after the calculation |
| 5 | Recalculate and compare | Correct | 1 | The bar that follows the page is good. The payslip shows the names "حسم تلف جهاز" and "مكافأة معرض الرياض", not the internal note |
| 6 | Payslip of one employee | Found | 2 from the run | Opens scrolled to its end (fault 4) |
| 7 | Loan: create, approve, pay out, deduct | Works, see W2 | 3 to send; 3 for each of 2 approvers; 4 to record the payout | The yellow text on the approved loan tells exactly what to do |
| 8 | 200 off three people with one note | Found | 5 (3 ticks, حسم, save) | Best screen of the walk: "لكل واحد من 3 موظفين. المجموع 600.00" |
| 9 | Print two, then all | Found | 3, then 1 | "طباعة" downloads a file; the message then says to open and print it |

PDFs opened and looked at: 1, 2 and 20 pages, one page each, right people in the order of the table, Arabic joined and readable, every net equal
to its row. All are marked as draft, which is right for a run that is not locked.

Loan by hand: 1,000.00 in 3 = 333.33 + 333.33 + 333.34, shown before sending. EMP-0038: 20,150.00 − 333.33 = 19,816.67, same on screen and payslip.

**375 px:** goal 1 from the menu: **no** (fault 1). With the address typed in, yes: search, حسم, form and save all fit; no sideways scrolling of the page.

## Faults, ranked by how much they would anger a first-time user

1. **The phone menu does not scroll.** The drawer is 740 px high, its content 1,810 px, overflow `visible`. Everything below "المخالفات والجزاءات" is
   out of reach: requests, leave, attendance, payroll, loans, reports, settings. Check any short window too.
2. **W2**, the missed instalment.
3. **W1**, the overtime value, with no explanation on screen.
4. **The payslip opens at its bottom.** The scroll place of the table is kept (930 px, seen twice): the user lands on the employer share and
   an empty page, not on the name and the net.
5. **The last column is cut at 1280 px.** The table needs 1,001 px and has 974, so "الفرق عن الشهر السابق" is hidden. It fitted on the first build.
6. **A field appears while typing.** A free name makes "الاسم بالإنجليزية" appear between name and amount. Someone who types name, Tab, amount
   puts the amount in the English name. The save is refused, so no wrong money. Better below the note.
7. **All 20 employees carry a warning**, mostly "the month has not ended" and "no punches". The 8 with no valid contract and zero pay are marked
   the same way, so the real problem is hidden. Their payslips are printed as 0.00 without the reason.
8. A deduction is shown as "+500.00" in the deductions column before the calculation and "500.00" after it.
9. Overtime is "2:00 ساعة" on screen and "120 دقيقة" in the PDF.
10. The payout date is empty instead of today. For a moment the new loan's title reads "موظف غير معروف", and the list still said
    "بانتظار الاعتماد" right after the approval.
11. Text copied from the payslip PDF has doubled letters, so search and copy do not work. Printing is fine.
12. The file of one payslip is `payslip-2026-12.pdf` for every employee: two downloads look the same.

**Demo machine, not the product:** with 0.2–0.5 GB of free memory, database statements timed out. Saves took 8–16 s in the morning; in the evening one
recalculation answered 500 after 33 s. The Owner would see this as a broken product. Both unfinished writes were checked and had stored nothing.

## What remains in the demo

- All 8 entries of this walk are deleted. Riyadh December is calculated again.
- **One loan remains** (EMP-0038, 1,000.00, note "فحص تجريبي walk6"): a recorded payout cannot be taken back. 666.67 was settled early; the
  December instalment can be neither settled nor postponed while it is in a calculated run. Riyadh December is therefore 171,150.00 gross, 14,370.85
  deductions, **156,779.15** net; it was 157,112.48.
- Free names stay in the company list: "حسم تلف جهاز", "مكافأة معرض الرياض", "حسم زي العمل", "حسم هاتف 375".
- The sign-in codes added by this walk were removed; all six users have a password only, as before.

## Not tested

- Sending, approving or locking a run; W2 past the send step; a January run with the next instalment.
- The browser print dialog ("طباعة" on one payslip) and paper. English screens. A real phone: only a 375 px window.
- A deduction above the legal limit: the wrong 5,000 was deleted before the calculation.
- Undo and print at 375 px; "الأعمدة"; early settlement of a part; rescheduling.
- Editing an entry, work days and files on entries: not in this build.
- How long a person would really hesitate: the hesitations are those of a tester who knows such systems.
