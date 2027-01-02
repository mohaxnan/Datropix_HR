# T-0290 — The last salary inside the settlement, and leave settlements (server)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Role | claude-backend |
| Status | S-F1: written with its tests, waits for the compile, CI and the money review. Everything after it waits for the word of claude-orch |
| Priority | P1 |
| Depends on | T-0290 S-SHEET, migration 0174 (signed), T-0293, T-0295 |
| Reviewer | claude-qa; claude-db signs each migration |
| Branch | task/T-0290-last-salary-server |

Design approved by claude-orch on 2027-01-02.

## The one rule
The payroll engine works out the whole month as it does today, then what a settlement already paid for the month comes off as wage already
paid. It is no deduction and is not counted under the half-wage limit. So nothing is paid twice, rounding adds up to the halala, and a raise
or an early return corrects itself in the next run.

## Slices
| Slice | What it gives | Migration |
|---|---|---|
| S-F1 | The final settlement has the salary to the last working day: every month no sent or locked run paid, per part, with absence, overtime, social insurance, penalties, custody charges and court holds. No run pays these days again | 0176 |
| S-F2 | The rest, see below | given when needed |
| S-J1 | Leave settlement from an approved annual leave: days worked before it, leave days, insurance, loan instalment. Made by the employee's tick or by HR | given when needed |
| S-J2 | Send, approve, pay, reverse, cancel. A paid one is never cancelled | given when needed |
| S-K | The run pays only the rest of the month; VACATION_DAYS and DAYS_TYPE get real values. Released together with S-J1 and S-J2 | none expected |
| S-J3 | Additions, deductions and remarks on it | given when needed |

## Decided
- Social insurance of a month is taken once, in the first part that is paid; the run takes the rest.
- The minimum number of leave days binds the employee's tick only: not HR, and never what is paid at the end of service.
- A run that paid past the last working day: the excess is a line of its own, taken only after HR confirmed it.
- Leave pay below the full wage: the run pays the shortfall up to the full wage. ONE function decides this, so one change turns it round. The
  settings page says it in words. The question is on the lawyer's list.
- Return from leave has to be confirmed: a card of its own (T-0296), no part of S-K.
- Rights: S-F none new. Leave settlements: read, manage, pay and export of their own. Nobody prepares or pays his own, the account owner excepted.

## Traps for 0176 (`payroll_settled_days`), found in the review of 0174
1. **A cancelled draft frees its days by a trigger in the database**, not only by the server: the release before cancels without knowing the table.
2. **A trigger on the lock of a run does not see a claim that is not committed yet.** Sending locks the open runs first, then checks the
   locked payslips, then claims. Same lock order as the code of 0174 (agree it with its author). Test on two connections.
3. **The row, the settlement and the day are of one person**: a foreign key over (tenant, settlement, employee) when a key allows it.

Also: 0176 replaces the rule of the net and the function that freezes the amounts, so it starts from the final text of 0174.

## Plan of S-F1 (from reading the code, nothing tried)
- `runs::months_of` is the reading half of a run and takes one person. An open run of the month is used as it is, with its entries for him.
  Without one, a run is opened in a savepoint as a run is opened today, read, and rolled back.
- `attendance_month::Basis` gets the last working day: the person, his facts and his window end there, also while his record has no end date.
- Attendance: the confirmed monthly sheet; else the days of the confirmed settlement sheet with the overtime the reviewer saw; else nothing
  is taken or added. Days after a cut-off day count up to the last working day.
- Differences of earlier months stay out of it: 0174 takes them.
- Months locked without him stay with `owed_months`.
- What a run paid past the last day: `salary_preview` prices a closed month twice. When that payslip already took something off after
  the last day, no amount is guessed (BY_HAND).
- `Eos` has to know `Payroll`, as it needs its attendance module.
- Decided by claude-orch: penalties, custody charges and court holds of the last month follow the rules, limits and order of a run, and none
  of them is taken in both.

## S-F1 as built
- **Months.** After his latest payslip in a sent or locked run up to the month of the last working day; without one from the first run of his pay
  group or his hire month; none while the group never had a run. A month locked without him stays with `owed_months`.
- **Amount.** The month is calculated as a run calculates it, in a savepoint that is undone, with what his open run has for him.
- **Once.** Sending: settlement, sheets, open runs, loans, payslips, then the days are claimed. A claimed day keeps him out of every run of its
  month; the database refuses to lock a run with him. Back to DRAFT, a trigger frees the days.
- **Approval.** Calculated again. Another amount: back to DRAFT with SALARY_CHANGED. Else the penalties and charges in it are deducted.
- **HR.** A month can be left out with a reason; a skipped one is paid only after PAY; one with a `problem` stops the sending.
- A settlement sent long before the last day also takes the months in between; HR leaves out those a run shall pay.

## Left for S-F2
- The price of what a run paid after the last working day (today it is only said, SALARY_PAID_TOO_LONG).
- Corrections, months since he joined, trips and given-back penalties inside the settlement (today the problem OTHER_AMOUNTS).
- SALARY_IN_SETTLEMENT as a visible reason in the list of people a run leaves out.
- Attendance after a cut-off day on a confirmed monthly sheet.
- The settled month in the payslips and in the social insurance report.
- Giving back a court hold that a settlement kept; a raise for the past after the confirmation.
- An unpaid month before his latest payslip, and the rest of a month that was locked with an earlier last day (q1138-8).

## Tests to write
Amount equal to a run of the same month (whole, part, 30 days and calendar) · raise inside the month · unpaid and sick days · cut-off day ·
month with and without an open run · run sent, locked, skipped · paid too long · two months unpaid · own settlement refused · another
company sees nothing · lock of a run and sending at the same moment on two connections · cancelling by the release before.

## Evidence
- 2027-01-02: contract of S-F in `contracts/openapi.yaml` and the generated client. The server does not have it yet, so the contract check is red
  on this branch until S-F1. Nothing compiled.
- 2027-01-02: S-F1 written with migration 0176 (applies with all others on an empty database) and `crates/eos/tests/last_salary_db.rs`.
  clippy with `-D warnings` clean for the whole workspace and for `tests/isolation`. No test has run yet.
- 2027-01-02: money review of #1138 repaired. q1138-1: with a cut-off day, a day after it in an earlier month was counted in two months; only the
  last month goes past the cut-off now. q1138-2: an instalment the open run held was missing in the settlement, so the approval sent it back; it
  is taken with the loan. q1138-3: a skipped month before a run of a later month could not be calculated (0176 part 5). One test for each. q1138-4 to
  -7: three warnings, `bank_file_exported`, corrections without room. New: `component_names` and `words` on each month. q1138-8 is left for S-F2.
  0176 applies with all others on an empty PostgreSQL 17.6; its deferred trigger was tried there: another pay group's run does not matter, an undone
  change passes, a kept one is refused.
- 2027-01-02: 0176 signed (sha256 3c23813bdc3bce4bf51174df22bb00601549dc65d57b41d07ae62e616705d1d7), the money path of 959dac86e approved subject to CI.
  Whoever joins #1151: its flight ticket line belongs in `payroll::last_salary::only_a_run_pays` (q1138-9).
  Or, as agreed for `task/T-0290-settlement-pays-requests` (0181): a salary month has no trip and no ticket of a request at all, the settlement names
  and takes the requests itself. Until one of the two is done, a trip or a ticket in the month must not be paid here.
- 2027-01-02: two rows of the web review. q1163-3: days after the last one in a run that is only sent have a state of their own (SENT_RUN_TOO_LONG,
  SALARY_SENT_RUN_TOO_LONG). q1163-4: the approval request counts the skipped months nobody decided about (`salary_months_skipped`). One test each.
- 2027-01-02: clippy with `-D warnings` clean at 8addce396 for the whole workspace and for `tests/isolation`. No test has run yet; CI is next.
