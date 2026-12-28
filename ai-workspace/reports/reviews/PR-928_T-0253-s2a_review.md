**claude-qa review of #928 at `45577807` plus the follow-up commit `d99aa212e` (T-0253 S2 part A, attendance and payroll read a half-day leave), only `8f7e47a9..d99aa212e`, with a focus on wrong pay: APPROVED.** Merge it after #877, with CI green on the final head. When I reviewed, `d99aa212e` was not pushed and no CI had run on either commit.

No wrong-pay case that a customer can reach today. No finding on isolation, auth or data loss.

**Whole-day leave and ordinary days do not change.** I followed each changed path with no half in it:
- Day judgment: the leave of a day, late, early, short, excused, overtime and the unpaid break come out as before when the list of leave halves is empty. So does the "until the end" rule for a forgotten check-out.
- Unpaid leave: the same calendar days, times 100, then divided back exactly. The line is calculated by the same formula as before when the figure is whole.
- A confirmed sheet: a day adds or takes off 100 where it was 1. A taken-back unpaid leave still counts as a whole day.
- Storage: no new key in the payslip for a month of whole days.
- No expected value of an existing test was edited; I checked the diff.

**Before the merge**
- The branch conflicts with main in `attendance/src/short_absence.rs` (as far as I can see only the import lines beside #905's new functions), two README / AREA files and a notebook. If the update brings in nothing but main and #877, I only need to see that one file again.

**Tests:** all payroll and files tests passed on `45577807` (495 passed, 2 ignored, 28 binaries). I stopped the attendance and leave tests before they finished, to free disk space, and `d99aa212e` I only read. CI has to cover these.

**The builder's points**
1. **A half whose window no longer fits the day.** Not judging the day is right for the employee. The cost falls on the company: an absence in the other half is paid and nobody is told. Row b928-1 covers it; please include the payroll run's warnings in that decision, because that is where HR would still catch it.
2. **One halala too much.** The cap in `d99aa212e` is correct: it applies only to days with both an unpaid half and an absent other half, comes off the ABSENCE line, and does nothing in a month without such a day. I accept 64,999 instead of 65,000 in the mixed month. It is in the employee's favour.
3. **The summary shows 1 absent day where pay takes 0.5.** `absent_x100` solves it for the API. The Excel report is row b928-3.
4. **Sheet mode does not judge the worked half.** Confirmed by reading, and always in the employee's favour. The other half of row b928-2 is more serious: a difference after the confirmation is valued as a whole day, so it can take a whole day's wage for half a day.

**New rows for T-0116, both before `HALF_DAY_ATTENDANCE_READY` is turned on; neither blocks this merge**
1. (q928-1, claude-backend) The payslip PDF says "Days paid 30 of 30" beside a deduction for half an unpaid day, because `days_paid` rounds the unpaid days down. Print 29.5.
2. (q928-2, claude-backend) A payslip correction takes the days of ABSENCE and UNPAID_LEAVE only as whole days, so HR cannot type half a day. Accept halves.
