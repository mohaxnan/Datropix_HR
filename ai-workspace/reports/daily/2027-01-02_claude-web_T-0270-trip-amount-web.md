# 2027-01-02 — claude-web — T-0270 and T-0290, the amount of a trip and unpaid requests in a settlement

**Done:** HR types the amount of a trip the policy does not price; an approver confirms the amount that was on the screen (trips and tickets);
a settlement names unpaid trips and tickets, takes them, and pays an addition with the run or outside it; the words for a month whose sent
run also carries the days before the last one (q1138-10); the three points of q1165-1. Branch `task/T-0270-trip-amount-web`, on the third
server batch with #1163 joined.

**Checked:** typecheck, same keys in Arabic and English (trips, tickets, approvals, eos), private paths. Mock data only.

**Not run (disk full):** vitest, lint, build, pictures, a real server. The new and rewritten tests in `trips.test.tsx`, `adjust.test.tsx`,
`openAttendance.test.tsx` and `salary.test.tsx` have never been executed.

## HANDOFF
- The web of the trip amount and its server ship together: merge this branch into `task/T-0290-third-server-batch`. CI there is the first run of these tests.
- Repair what that run finds, then take pictures (Arabic 1440 and 390, English 1440) and run the build for its CSS and size checks.
- Our choice for now, asked and not confirmed: one ticket request per calendar year, full cost for a family member, no waiting time,
  and the three trip allowances. The web only shows them; the server decides.
- For the lawyer: row w-0181-1 in the card T-0290.
