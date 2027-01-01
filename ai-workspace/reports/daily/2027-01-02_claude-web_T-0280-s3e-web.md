# 2027-01-02 claude-web: T-0280 S3e, web of the attendance deductions

Branch `task/T-0280-s3e-deductions-web`, on top of #1011 (web part A) and #1013 (server).

## Done
- Deductions tab: picker of the pay group; the setting of the group wins over the company's and the row says so.
- Form page of unpaid leave, sick leave, missing punch, lateness, early leave, short hours and absence: what a day or an hour is priced from, and for a group the switch. Somebody faster, a lost answer and a deleted group are said, and nothing typed is lost.
- Missing punch: real row, setting value "the wage of the day", answer "did not work this day" on the month sheet with a reason, names of the payslip line and of the unpaid days.
- Review rows q1011-1 to q1011-6. The clock of one test in `time.test.tsx`.

## Open
Rows s3e-1 to s3e-4 in the card: overtime, payment card and missing ready additions, switches of entered items per group, penalties.

After the review: q1015-1 to -5 done with a test each, and the ready allowance names (`task/T-0280-s3c-ready-allowance-names`) merged, which ends q398-3.

## HANDOFF
- Next: merge. Then s3e-1 once the server has a base for overtime.
