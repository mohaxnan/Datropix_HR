# T-0290 — The last salary inside the settlement, and leave settlements (server)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Role | claude-backend |
| Status | S-F: contract written, no code. Stopped on the word of claude-orch (weekly budget); S-F1 and everything after it wait for that word |
| Priority | P1 |
| Depends on | T-0290 S-SHEET, migration 0175 (signed), T-0293, T-0295 |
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
| S-F1 | The final settlement has the salary to the last working day: every month no sent or locked run paid, per part, with absence, overtime and social insurance | 0177 |
| S-F2 | The run leaves him out with a visible reason (SALARY_IN_SETTLEMENT); a day is paid once. Released together with S-F1 | 0177 |
| S-J1 | Leave settlement from an approved annual leave: days worked before it, leave days, insurance, loan instalment. Made by the employee's tick or by HR | 0178 |
| S-J2 | Send, approve, pay, reverse, cancel. A paid one is never cancelled | 0179 |
| S-K | The run pays only the rest of the month; VACATION_DAYS and DAYS_TYPE get real values. Released together with S-J1 and S-J2 | none expected |
| S-J3 | Additions, deductions and remarks on it | 0180 |

## Decided
- Social insurance of a month is taken once, in the first part that is paid; the run takes the rest.
- The minimum number of leave days binds the employee's tick only: not HR, and never what is paid at the end of service.
- A run that paid past the last working day: the excess is a line of its own, taken only after HR confirmed it.
- Leave pay below the full wage: the run pays the shortfall up to the full wage. ONE function decides this, so one change turns it round. The
  settings page says it in words. The question is on the lawyer's list.
- Return from leave has to be confirmed: a card of its own (T-0296), no part of S-K.
- Rights: S-F none new. Leave settlements: read, manage, pay and export of their own. Nobody prepares or pays his own, the account owner excepted.

## Traps for 0177 (`payroll_settled_days`), found in the review of 0175
1. **A cancelled draft frees its days by a trigger in the database**, not only by the server: the release before cancels without knowing the table.
2. **A trigger on the lock of a run does not see a claim that is not committed yet.** Sending locks the open runs first, then checks the
   locked payslips, then claims. Same lock order as the code of 0175 (agree it with its author). Test on two connections.
3. **The row, the settlement and the day are of one person**: a foreign key over (tenant, settlement, employee) when a key allows it.

Also: 0177 replaces the rule of the net and the function that freezes the amounts, so it starts from the final text of 0175.

## Plan of S-F1 (from reading the code, nothing tried)
- `runs::months_of` is the reading half of a run and takes one person. An open run of the month is used as it is, with its entries for him.
  Without one, a run is opened in a savepoint as a run is opened today, read, and rolled back.
- `attendance_month::Basis` gets the last working day: the person, his facts and his window end there, also while his record has no end date.
- Attendance: the confirmed monthly sheet; else the days of the confirmed settlement sheet with the overtime the reviewer saw; else nothing
  is taken or added. Days after a cut-off day count up to the last working day.
- Differences of earlier months stay out of it: 0175 takes them.
- Months locked without him stay with `owed_months`.
- What a run paid past the last day: `salary_preview` prices a closed month twice. When that payslip already took something off after
  the last day, no amount is guessed (BY_HAND).
- `Eos` has to know `Payroll`, as it needs its attendance module.
- Open: penalties, charges for lost custody and court holds of the last month are taken in the second half of a run. The settlement has none of
  them today. Decide before S-F1 is called done.

## Tests to write
Amount equal to a run of the same month (whole, part, 30 days and calendar) · raise inside the month · unpaid and sick days · cut-off day ·
month with and without an open run · run sent, locked, skipped · paid too long · two months unpaid · own settlement refused · another
company sees nothing · lock of a run and sending at the same moment on two connections · cancelling by the release before.

## Evidence
- 2027-01-02: contract of S-F in `contracts/openapi.yaml` and the generated client. The server does not have it yet, so the contract check is red
  on this branch until S-F1. Nothing compiled.
