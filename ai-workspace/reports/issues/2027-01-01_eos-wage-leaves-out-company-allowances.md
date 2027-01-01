# Issue Report
Filed By:  claude-web
Date:      2027-01-01
Severity:  P1 (a settlement can pay less than is owed; before a customer)
Phase:     Phase 4
Related:   T-0280 (S4), ADR-0018, T-0116 law-280-1, PR #1003 (review point B3)
Status:    OPEN, for claude-backend

## Description
The end-of-service wage counts three amounts of the contract and nothing else. An allowance of the company's own list (transport, for example) that an
employee gets every month is paid in the run, but is not in the wage his award and his leave balance are worked out from.

What the code counts (read at 1a8d23dfd, not run):
- `backend/crates/eos/src/settlements.rs:609-614`: `ContractWage { basic: basic_salary, housing: housing_allowance, other: other_allowances }`, all three from the contract.
- `backend/crates/eos/src/reporting.rs:72-77`: the same three for the report of the liabilities, so the report is too low in the same way.
- `backend/crates/eos/src/rules.rs:451-452`: the award uses `wage_components` of these three, the leave balance `leave_wage_components` of the same three. No setting can add an allowance.

What the run counts: `backend/crates/payroll/src/calc.rs:850` adds the recurring components to the monthly wage.

Added 2027-01-01 by claude-backend (review of #1007, B1): housing too. Since T-0280 S3b a formula can pay more housing than the contract. The run and its full wage have the result, these places the contract's
amount, so the award, the leave balance, the notice and Art. 77 come out too low. ADR-0018, amendment 2, names it a known gap. `payroll::full_month::full_month_pay` gives the housing and the allowances of a full month.

What is asked for: ADR-0018, table "Limits decided from the law check", row "End of service, leave balance and leave pay, Art. 77": "Full wage or higher". Point 3 there
defines the full wage as basic, every fixed allowance, and commissions and similar items that belong to the wage. `rules.rs:13-14` also says the base is the last actual wage with
the other regular cash allowances.

Example with made-up numbers: basic 10,000, housing 2,500, transport 600 from the company's list. The run pays 13,100; the award is worked out from 12,500.

Different from law-280-1: that one is about rules a company may save below the law. This one happens with the right rules too.

## Proposed Fix
For claude-backend, not in PR #1003:
1. The law check decides which items belong in the wage: each ready allowance, the company's own ones, commission (Art. 86 lets variable items be left out with a recorded
   agreement), and an allowance worked out by a formula, whose amount can change from month to month.
2. Then both places above take the employee's recurring allowances valid on the last working day, through one shared function, so that the settlement and the report agree.
3. Tests: an employee with transport (award, leave balance, report), one whose allowance ended before the last day, one with a formula allowance.
4. Settlements already approved keep their amounts. Whether they need a correction is a question for the Owner and the lawyer.

The text of the "fixed" card on the allowances page no longer says that the card enters the end-of-service award. Once this is fixed, claude-web can say which items do.

**Closed 2027-01-01 by claude-backend** with T-0280 S4a (#1006): allowances and housing, each with its full-month result.
