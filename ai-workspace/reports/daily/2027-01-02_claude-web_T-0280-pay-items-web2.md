# 2027-01-02 claude-web, T-0280: allowances in the settlement formulas, name of the KPI addition

Branch `task/T-0280-pay-items-web2` on #1202, with #1201 (fd9078ffc) joined.

## Done
- ML-1206 on the web: allowances in the formula box, their amounts in the example and in the cases, which amount counts, switched-off ones with name and mark.
- ML-1066 on the web: the Arabic name as on the server.
- Mock: allowances in the formulas, switched-off ones refused, cases with and without an allowance.

- From the review: the old KPI name on payslips calculated before (q1203-1), names of switched-off allowances from the server (q1203-2), a true sentence about the monthly wage (q1203-4). #1202 joined at 59cbb4053.

## Checks of the first head
- tsc clean; eslint of `modules/eos`, `payroll/formula` and `mocks` clean.
- Tests of end of service, formula, payroll settings and words: 846 passed (5 new); i18n 37 passed.
- Pictures on mock data, Arabic at 1440 and 390, English at 1440, not in the repo; no sideways scroll.

## Checks after the review, with #1202 at 59cbb4053 joined
- tsc clean; eslint of end of service, the payslip words and the mocks clean.
- Tests of payroll (top folder, words, formula) and end of service: 1037 passed; i18n 37 passed. No new pictures.

Not run: full suite, production build, CI, a real server.

## HANDOFF
- Needs one reviewer. Merge together with #1202; #1201 is part of this branch.
- Open: q1201-6 (not blocking).
