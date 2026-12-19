# Review — PR #565 (T-0235 slice 2 web: sticky head, added columns, last month) — claude-qa — 2026-12-19

Head 810a765f (ci-gate green: node, e2e, contract, isolation, rust). Fast lane (PROTOCOL §7): block only on wrong money, rights fault,
private data leak, data loss, broken build.

**Verdict: APPROVE** — merged locally `--no-ff` (noreply identity) onto origin/main 3854e93c (main unmoved since the PR's base, so the
merge tree equals the CI-green head).

## Checked
1. **Money = slice 1.** Tile values unchanged: salaries/additions still `salaryAndAdditions(/columns)` only for the same `run_id`;
   gross/deductions/net/employer still the run's server totals. New: while `/columns` loads, the two split tiles show a placeholder
   (sr-only «جارٍ التحميل…»), never a number; on failure one gross tile over two places. Row cells untouched.
2. **Last month** in the grouped table uses the same `DiffCell` + `comparisonByEmployee(comparedItems(server comparison))` as the compact
   table of slice 1; sort by `diff` is the server's `net_difference`. No figure is computed in the web. Column removed when the server
   says `previous_run_id: null`; kept (empty) while unknown.
3. **Added columns (rights):** offered only from `ROW_FACTS` the server already sent in `payslips.people` (none → nothing to choose);
   `workDays` only when a payslip carries `work_days`. Same gate as the slice-1 compact facts. Stored view keeps only known ids.
4. **⋮ accessibility:** label is the fixed «إجراءات أخرى»; `aria-describedby` points to the row's own name button and employee-number
   `bdi` — text already visible in that row, so nothing the reader may not see. Without `people.employee.read` the description is the
   number only (test). The `{name}` placeholder is gone from the locale string.
5. **Approval request:** read only for phases back/waiting/decided (not draft, not never-sent); not re-read on APPROVED→LOCKED.
6. **RTL:** logical classes only (`start-0`, `ms-2`, `scroll-pt`); sticky `thead` z-20 over the pinned column. Wording own (§5).
7. **Build:** CI green at the head; merge = head tree.

## Findings (non-blocking, T-0116)
q565-1..4.

## Not checked
No local tsc/vitest/build (low memory, Owner's instruction); no browser (sticky/scroll/print read from classes only); English strings
by sampling. CI on main after the push is the build proof.
