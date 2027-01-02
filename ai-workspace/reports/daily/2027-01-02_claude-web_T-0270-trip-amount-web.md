# 2027-01-02 — claude-web — T-0270 and T-0290, the amount of a trip and unpaid requests in a settlement

**Done:** HR types the amount of a trip the policy does not price; an approver confirms the amount that was on the screen (trips and tickets);
a settlement names unpaid trips and tickets, takes them, and pays an addition with the run or outside it; the words for a month whose sent
run also carries the days before the last one (q1138-10); the three points of q1165-1. Branch `task/T-0270-trip-amount-web`, on the third
server batch with #1163 joined.

**After the review:** the sentence of the trip policies says how the amount is worked out; an earlier month paid by an addition outside the
settlement says that HR pays it by hand; what an amount typed by hand may pay already is not ticked from the start; additions of a request
are not offered for an earlier month; four texts are exact now.

**Money review, q1138-13 to q1138-15:** the salary card and the payment window say that a run closed after the settlement was sent
(`SALARY_RUN_CLOSED`); a month whose run closed without the employee names both ways out.

**Checked:** typecheck, lint of trips, eos and the expense policies, and all 388 tests of these folders, on the batch with main joined.
The tests of tickets, approvals and the payroll model passed on the head before. Same keys in Arabic and English, private paths. Mock data only.

**Not run (disk full):** build, pictures, a real server.

## HANDOFF
- The web of the trip amount and its server ship together: merge this branch into `task/T-0290-third-server-batch`.
- Take pictures (Arabic 1440 and 390, English 1440) and run the build for its CSS and size checks.
- Our choice for now, asked and not confirmed: one ticket request per calendar year, full cost for a family member, no waiting time,
  and the three trip allowances. The web only shows them; the server decides.
- For the lawyer: row w-0181-1 in the card T-0290.
