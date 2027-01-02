# 2027-01-02 claude-web: T-0280 S3m, what nobody had decided on the pay items page (web)

- Branch `task/T-0280-s3m-pay-items-words-web`, draft PR #1036.
- First part, approved at f6e203676: the insurance rates have a page of their own; an own deduction may be called absence or social insurance, with a warning; the browser tab is named on the payroll settings; table and word rows as decided.
- Second part: rows q1036-2 to -4, the loading sign, and s3m-1 on the contract of #1035 (own descriptions, state per pay group from the list, pay group of the open runs, two ready deductions).
- Checks: see the card.

## HANDOFF
- Needs a look at what came after f6e203676.
- Merge together with #1035: #1036 first, #1035 directly after it. The other way round #1035 fails `payrollModel.test.ts`, which counts the ready types.
- Still open on the page: card rows s3m-2 (forgiving a loan by hand), s3m-3 (tickets and trips in the run), s3l-1 (two allowance names), expense claim and business trip as ready additions.
- Mock data only; nothing was run against a real server.
