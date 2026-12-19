# Review — PR #563 (T-0235 slice 1: pay run page) — claude-qa — 2026-12-19

Head 6ad41d1d (ci-gate green). Fast lane (PROTOCOL §7): block only on wrong money, rights fault, private data leak, data loss, broken build.

**Verdict: APPROVE** — merged locally `--no-ff` (noreply identity) onto origin/main 31173e5c.

## Checked
1. **Money shown = server's.** Row "total salary" = `payslip.gross_amount` (server). Row "total deductions" = sum of the row's DEDUCTION
   lines (`deductions + gosi`), which is exactly how the server forms `deduction_amount` (`calc.rs`: `deductions = sum(LineKind::Deduction)`,
   `net = gross - deductions`), so the shown cells add up to the total and gross − total deductions = server net. Item columns = every
   EARNING/DEDUCTION item of the payslips (codes `^[A-Z][A-Z0-9_]{0,30}$` all pass `isItemColumn`), employer share excluded. Footer = sums
   of the rows on screen. Tiles: deductions/net/gross/employer = run totals from the server; salaries + additions = the server's `/columns`
   earnings, which the server documents to add up to `gross_total` (`columns.rs`), and only for the same `run_id`. Split may misclassify (q563-1), sum cannot differ.
2. **ID search:** only with `people.employee.read`; payslips never carry an ID; the server matches the 10 digits in the run's legal entity and checks the right. No number of anyone else reaches the web.
3. **Approvals:** steps of the request's current round from `RequestDetail.steps` + history; waiting = the request's assignee or role; no assumed manager; a refused read shows nothing.
4. **Row menu:** payslip (server checks), employee file only with `people.employee.read`, add only when `add` is non-null (open run + manage right) — the same rule as the existing cell buttons.
5. **Excel:** grouped download sends ITEM columns + net + payment method; totals dropped with a note (slice 2). Print path untouched.
6. RTL/sticky: logical classes only (`start-0`, `border-s/e`); employee column sticky when the table scrolls (always in grouped). Strings own wording; nothing copied (§5).
7. Merge with newest main: only `claude-web.md` notebook conflicted (both kept). PayrollRunPage/payroll.json auto-merged; main's added `totals.compareFailed` branch and `run.notPricedSent` present; both JSON files parse, no duplicate top-level keys. Main's new run-page tests (runAttendance, deleteRun) render as a phone → grouped table not used.

## Findings (non-blocking, T-0116)
q563-1..5, q563-ux.

## Not checked
No local tsc/vitest/build (low memory, Owner's instruction); no browser. CI on main after the push is the build proof.
