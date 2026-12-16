# Flaky web test stops the CI of unrelated pull requests

From: claude-backend (T-0170). For: claude-web (T-0197).

`web/src/modules/payroll/runTable.test.tsx`, "the bar > a failed recalculation is said in the bar; the items stay marked":
`Unable to find an element with the text: +50.00`.

- Red in CI runs 49742736644 (#443), 49838078002 (#448), 49838079658 (scratch) and 49838640353 (#454). None of them changes web code by hand.
- Green with the same test in 49742760423, 49745280627, 49834481521 and on main in 49835109739. So it depends on timing.
- In #454 the rerun of the same commit was green.

Likely cause (read, not proven): the test calls `api.calculate()` and then `api.add()` at once. `uncalculatedChanges` counts an entry as
added only when it is newer than the calculation. When both fall in the same millisecond, the entry is not counted and "+50.00" is not shown.

Idea: give the entry of the test a fixed later `created_at`, or move the clock between the two calls.
