# Demo walk 10 — the money path: attendance sheet, run, lock, payment

| Field | Value |
|-------|-------|
| Reviewer | claude-qa |
| Date | 2026-12-17 06:15 to 06:58 (Riyadh) |
| Build | `d3269a97`, local demo, migration 58, invented data only |
| How | Playwright headless Chromium, Arabic, 1280 px. HR, payroll officer, manager, company owner (approval only). Forbidden payments and the bank file before the lock were also sent straight to the server |
| Runs used | Riyadh December, September and October 2026. The Owner's run (Jeddah December) was only read: 311,800.00 gross, 282,238.51 net, no entries, same calculation time before and after |
| Settings | None changed. Attendance source (confirmed sheet) and the late policy (no deduction) were only read |
| Verdict | **No wrong amount and no missing refusal found. One sum can be forgotten without a warning (fault 1)** |

**September was made new.** The empty September draft in the demo belongs to Jeddah, not Riyadh. I left it alone, because a later change there could reach
the Owner's December run, and made a September run for Riyadh. Riyadh had no punches in September: I imported 825 invented ones through the screen.

## Money first

All by hand, all equal to the screen:

| Step | Expected = screen |
|------|-------------------|
| Riyadh December, calculated before the release, calculated again | 20 of 20 people unchanged: 171,150.00 gross, 14,370.85 deductions, **156,779.15** net. Right: there is no punch in that month, so attendance touches nobody |
| September: absence EMP-0018, 9 September, 11,300 / 30 | −376.67 |
| September: excused absence EMP-0018, 8 September | 0.00 |
| September: accepted overtime EMP-0022, 2:30, (16,850 + 6,000) / 240 × 2.5 | +238.02 |
| September: refused overtime EMP-0014, 2:00 | 0.00 |
| September: two hours late with an approved short absence, EMP-0002 | 0 late minutes, 120 excused (but see "Not tested") |
| September totals | 171,388.02 gross, 13,414.19 deductions, **157,973.83** net |
| The same 2:30 typed by hand as well | overtime 476.04, net 158,211.85; after deleting it again 157,973.83 |
| Punches for 9 September arrive after the lock | one line "فرق حضور سبتمبر 2026" **+376.67** in October; still one after a second calculation; insurance stays 975.00; September unchanged; not in December |
| Group payment of three | 8,482.81 + 20,300.00 + 9,009.37 = 37,792.18 |
| One more (9,948.33), then one undone (20,300.00) | paid 27,440.51, still due 130,533.32; together 157,973.83 |
| Bank file at that moment | 9 people, **130,533.32**; the three paid ones are missing from it and named |

## Faults, ranked

1. **A difference can be put on a month that never gets a run, and nobody says so.** The change of 9 September can only be recorded for October, and the decision is
   final. After I deleted my October run the 376.67 still waits for October. The December sheet and the December check ("شهر الرواتب") do not mention it, so the
   employee is owed money that no screen of the current month shows. Rare for a company that runs every month. Proposal: a line in the month check for
   differences waiting on a month without a run, or a way to move them.
2. **The payroll officer signs in with a password only.** HR and the owner must set up a second code, he need not (the server says `mfa_required: false` for
   `payroll_officer`). He can lock a run, download the bank file with account numbers and record payments. It may be a choice for the demo; for claude-security.
3. **"Who is still due in all months" is not one list.** The list of runs shows per month "باقٍ 9 · 130,533.32"; names only appear after opening each month.
4. **December, before I calculated it again**: the notice that something changed stood only at the bottom edge, while "تمت المراجعة، أرسل للاعتماد" stayed at the top
   (known from walk 9). The notice did not say that the new source of attendance is the reason. That sentence came only after the calculation.
5. **The window for overtime by hand does not say that 2:30 already come from the sheet.** The row says it after saving ("من الكشف: 2:30"), and sending is refused.
6. **The new-run window still says "لا يُحذف المسير بعد إنشائه".** The server can delete a run that was never sent; I found no button for it.
7. The payslip line of the difference names the month, not the day or the reason.
8. A locked run still says "راجعه قبل إرسال المسير للاعتماد" beside the missing punch.
9. The sheet counts "5 أسطر تحتاج قرارًا", but the missing punch does not stop the confirmation; the window then says so.
10. Words: "9 موظف", "11 موظف" after the bank file. People left out of it are shown by number, without names.
11. One comparison request of the new run ended in 500 and worked at once the second time (machine short of memory).

## Step by step

| # | Question | Answer |
|---|----------|--------|
| 1 | What does the release do to an older run? | It is marked as out of date. The page says the December sheet is not confirmed, that a trial is possible and that sending is not. After the calculation it adds that attendance now comes from another source than in the last locked run. No amount changed |
| 2 | Does the run take exactly the sheet? | **Yes**, person by person. The confirmation window listed the same figures beforehand |
| 2 | Overtime typed twice | **Refused**, with name, 2:30 and 2:30, and 476.04. "الاثنان صحيحان" opens a second window that repeats the name and says it is written in the audit log; only "نعم، ادفع الاثنين وأرسل للاعتماد" sends. I went back. The first button leads to the entry |
| 2 | Run with an open sheet (October) | Sending refused, with the three steps and a link to the sheet |
| 3 | Send, approve, lock | HR sent, the owner approved, the payroll officer locked. The approval now names month, entity and net |
| 3 | Change after the confirmation | One line, once, right amount and sign, at the wage of September. The sheet cannot be reopened after the lock and says why |
| 4 | Group, single, undo | **Work.** Reference is required. The undo asks for a reason and says that it brings no money back |
| 4 | Own salary | No button and no box, with "راتبك أنت: يسجّله شخص آخر". Server: OWN_SALARY. HR recorded it instead |
| 4 | Other refusals (server) | Already paid, nothing to pay, date in the future, cash without a reason: all refused, sums unchanged. The manager gets 403 |
| 4 | Employee | "سُجّل صرف راتبك في … 17 ديسمبر 2026، تحويل بنكي." without reference or note. August and November say nothing |
| 4 | Runs locked before the release | August and November: "لم يُتابَع صرفه", and the page adds that this does not mean nobody was paid |
| 5 | Bank file of an approved, not locked run | **Refused now** (RUN_NOT_LOCKED, for all and for chosen people), and there is no button. M1 of walk 8 is closed |

## What remains in the demo

- **Riyadh September 2026, locked**, 157,973.83 net, with its confirmed sheet. It cannot be removed. Paid: EMP-0002, 0006, 0014, 0018 (41,312.38). Still due: 8 people, 116,661.45.
- 827 punches in September; one approved short absence of EMP-0002 (10 September).
- One difference of EMP-0018 (+376.67), recorded for October and waiting (fault 1).
- Riyadh December: calculated again, same amounts, not sent. My October run is deleted (through the server).
- Notices to the demo users. The sign-in codes added by this walk are removed; all six users have a password only.

## Not tested

- **The pay effect of a short absence.** The company deducts nothing for lateness, and that setting is company-wide, so it was not switched. Only the minutes were checked.
- A difference against the employee (minus), and a difference in a run that is sent and locked.
- The effect of the release on a month with punches that was calculated before: in this demo only Jeddah could show it.
- Really sending with "both are right"; the other attendance sources.
- The payslip PDF after payment, the hand-over sheet, the employee's answer "received", 375 px, English.
