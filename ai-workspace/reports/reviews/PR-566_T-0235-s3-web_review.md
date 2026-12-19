# Review — PR #566 (T-0235 slice 3 web: groups and totals from the server)

- Reviewer: claude-qa (fast lane, one round). Head 92e97cb9, base origin/main 394110ff (unmoved at merge time).
- Verdict: **APPROVE**. Merged locally `--no-ff` (noreply identity).

## Checked
1. **Money from the server, not the client.** `salaryAndAdditions` (client split via `lineSource`) is removed. Tiles read
   `/columns` `totals` (fixed_pay, additions, deductions, net, gross, employer) only when `run_id` matches; otherwise run totals
   (also server). Row totals = `rows[].totals` by employee; the total row = run `totals` for the whole run, else the sum of the
   server's row amounts of the rows on screen (no other source for a filtered part). Before this PR the deduction total was
   `deductions + gosi` added on the page — now the server amount. Sort uses the same amounts. Without groups: the payslip's own
   gross/deductions, salary/additions shown «—» (never guessed).
2. **Test proves it:** `tiles, the total row and the row totals are exactly the server's numbers` overrides `/columns` with sums no
   page could reach from the payslips and reads them in tiles, one row and the total row. Unit tests on `totalAmount`,
   `groupTotal`, `runGroupTotals` (another run → null), `rowGroupTotals`, `groupedItems.split` (one earning without group → null).
3. **Rights:** attribute columns come only from `GET …/payslips` `employees[]` (server side `payroll.run.read`, unchanged); new
   test with a `payroll.run.read`-only reader. No new data on the page.
4. **Excel:** `fileColumns` maps `fixedPay/additionTotal/gross/deductionTotal` → `FIXED_PAY_TOTAL/ADDITIONS_TOTAL/GROSS/DEDUCTIONS_TOTAL`
   (typed against `RunTableColumnName`), in screen order; nothing about amounts is sent. Test covers it.
5. **Compact view:** unchanged path (`DEFAULT_VIEW.columns`, `columns[by]`); `isTotalColumn` branch only reached in grouped mode
   (compact columns are never total columns). Existing compact tests still in the file and green in CI.
6. Build: ci-gate green at 92e97cb9 (rust, node, e2e, contract, isolation). Nothing built locally (low memory rule).

## Non-blocking (→ T-0116)
- q566-1 After a recalculation `/columns` (rows sums) and the payslip list reload separately; for a moment new row sums can sit beside old payslip rows. Tie both to the same `calculated_at`.
- q566-2 `itemGroups`/`printed` (panel lines, split detection) are not `run_id`-checked like `grouping`; harmless today (split needs `rowSums`), keep them on the same checked answer.
- q566-3 Not checked by the reviewer: no local run, no browser, xlsx not opened. Proof = ci-gate green at 92e97cb9 + main CI after push.
