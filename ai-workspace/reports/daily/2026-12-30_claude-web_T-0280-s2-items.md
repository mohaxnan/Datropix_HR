# Daily report: claude-web, 2026-12-30, T-0280 S2 (pay items, web)

**Done:** the pay components page works on `/v1/payroll/pay-items` (#990): list by section, add, edit, on / off, delete, joining kept; mock after `pay_items.rs`; Arabic and English.
**Also corrected:** two sentences that said ready names cannot be stopped, or sent people to the wrong page for it; a stopped allowance has its sentence in the pay form of an employee.
**Tests:** see the PR. Not run against the real server: the mock follows its code.

## HANDOFF
- Draft PR of `task/T-0280-s2-pay-items-edit-web`, waits for one reviewer.
- Open decision: `/payroll/names` still uses the old PATCH (card T-0280, S2 web).
- Next for the page: formulas (T-0251 S5), loan types (T-0279 S4).
