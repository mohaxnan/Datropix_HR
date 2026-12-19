# T-0235 — Pay run page a payroll officer recognises

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (Payroll, rows 2–3: the salary table is the place of work) |
| Deliverable | The run page after the Owner's comparison with the market leader ("ours is a quarter of it"): wide grouped table, totals, approval progress, ID search, row menu |
| Role | claude-web |
| Owner | claude-web |
| Status | ACTIVE (slice 1 merged; slice 2 open) |
| Priority | P1 |
| Depends on | T-0197, T-0201 (on main) |
| Reviewer | claude-qa |
| Branch | `task/T-0235-payrun-table` |
| Rows closed | Area 1 rows 2–3 extended (private row IDs: claude-orch to name them from the gap coverage plan) |
| Created / Started / Done | 2026-12-19 / 2026-12-19 / — |

## Goal
A payroll officer opens a run and finds the table he knows: one column per pay item of the company under four bands, the four
totals he checks first, who has approved and who still has to, search by ID number, and one menu per row. Own UI and own words
(CONSTRAINTS §5 rule 20): features learnt, nothing copied.

## Scope
- In (web): grouped wide table (default on a wide screen, compact one press away, remembered per membership), summary tiles,
  "approved by N of M" from the run's approval request, search by national ID / iqama number (only with `people.employee.read`),
  ⋮ row menu, download with the grouped columns.
- Out: server changes (none needed in slice 1), the totals and the bands in the Excel file (slice 2, server), mobile.

## Files / areas locked
- web/src/modules/payroll/PayrollRunPage.tsx, RunTableView.tsx, tableView.ts, payrollModel.ts, amountParts.ts, AmountPanel.tsx,
  ReturnedRun.tsx; new: groupedTable.ts, approvalSteps.ts, ApprovalProgress.tsx, RunRowMenu.tsx, useIdSearch.ts
- web/src/modules/payroll/payRunTable.test.tsx (new), tableView.test.tsx, runSelection.test.tsx, runTable.test.tsx,
  amountPanel.test.tsx, editEntry.test.tsx, freeNames.test.tsx (they choose the compact table where they test it)
- packages/i18n/locales/{ar,en}/payroll.json

## Decisions (claude-web, inside the card)
1. **Grouped is the default** on a wide screen for everybody, also for somebody who saved a compact choice before (the stored
   view had no layout). A phone keeps the stacked list: 20 columns cannot be read there.
2. **Bands:** salary and allowances = every EARNING item (basic, housing, components, overtime, entries, differences,
   corrections) + total salary (= gross); deductions = every DEDUCTION item (loans, penalties, custody, GOSI, entries) + total
   deductions (= deduction amount); payment = net + payment method (only when the server sends the people's facts). The
   employer's GOSI share is no column: it is not the employee's pay (it stays in the tiles and the payslip).
3. **Tiles:** fixed salaries | additions this month | total deductions | net; then employees, gross, employer's share in a
   smaller line. Salaries = earnings whose source is the contract or a recurring component (`lineSource`), additions = the
   rest. Read from `/columns`, whose earnings add up to the run's gross; without them the tiles show gross as before.
4. **Approvals:** the steps of the request's current round, as the chain stands (`RequestDetail.steps`), each with who decided
   it or who/which role it waits for. A skipped step is no approval. A reader the server does not let read the request sees no
   progress and no error. Never an assumed approver.
5. **ID search:** the run's payslips never carry an ID number. A 10-digit search asks `/v1/people/employees?q=` of the run's
   legal entity (exact match on the server, `people.employee.read`); readers without that right get the old label and search.
6. **Row menu:** open this month's pay, payslip, employee file (with `people.employee.read`), add addition / deduction /
   overtime (only while the run is open and the reader may manage it). The add buttons stay in the two total cells too: the row
   is still the place to work (T-0197).
7. **Excel:** the grouped download sends every item as ITEM, net, payment method. The server has no column for the two totals
   and no band row → said under the table; slice 2.

## Acceptance criteria
- [x] Wide screen: band row (scope colgroup, colSpan = its columns) over one column per item; employee column sticky, rowSpan 2; totals last in their band
- [x] Compact view is one press away and remembered per membership; a phone never shows bands
- [x] Tiles: salaries + additions = gross; deductions; net; second line employees/gross/employer
- [x] "Approved by N of M" with initials and state per step; resubmitted request counts its own round only; refused read → nothing
- [x] Search by ID number for readers with `people.employee.read` only
- [x] ⋮ menu by rights
- [x] Download works in the grouped view (items, net, payment method)
- [x] ar + en strings; RTL logical classes only; tokens only

## Slice 2 (left)
- Server: `GROSS` and `TOTAL_DEDUCTIONS` columns and a band header row in `/table/xlsx` (`run_table.rs`), then the web sends them.
- Employee facts (department, job title…) as columns of the employee band in the grouped view (the chooser is compact-only now).
- Sticky header row while scrolling down a long run; the approver's avatar picture when the people module has one.
- The comparison with last month (`diff`) has no place in the grouped view yet (compact keeps it).

## Slice 2, server (claude-backend, branch `task/T-0235-s2-server`, no migration)
- `GET /v1/payroll/runs/{id}/columns`: every column has `group` (`RunColumnGroup`: FIXED_PAY | ADDITION | DEDUCTION | EMPLOYER; PAYMENT is
  only a band). Earnings are sorted FIXED_PAY before ADDITION. New `totals` (run) and `rows[]` (`employee_id` + `totals`, by employee code),
  `RunGroupTotals` = `fixed_pay`, `additions`, `gross`, `deductions`, `net`, `employer` (halalas). `fixed_pay + additions = gross`,
  `gross − deductions = net`, exactly (sums of the same stored lines). All three new fields optional in the contract, always sent.
- Rule (`payroll::columns::Groups`, the one place): FIXED_PAY = BASIC/HOUSING/OTHER, or an earning code that only a recurring component can
  carry (not a calculation code, not `NAME_…`) which the company has in `payroll_pay_components` or which the payslip paid for the days
  (`quantity` + DAYS; a component deleted since keeps its group). Everything else earned = ADDITION. Known limit: a component given the
  code of a listed entry type (BONUS…) makes the whole column FIXED_PAY (columns are per code).
- `/table/xlsx`: a band row above the header (employee · fixed pay · additions · earnings for ALLOWANCES/GROSS · deductions · payment), one
  merged cell per run of columns of a band; new column names `FIXED_PAY_TOTAL`, `ADDITIONS_TOTAL`, `GROSS`, `DEDUCTIONS_TOTAL`. Rights as before.
- Employee attributes: already on every row of `GET …/payslips` (`employees[]`: department, job title, nationality, payment method), for
  every reader with `payroll.run.read`. **Bank name: not built** — the IBAN is only stored encrypted; a bank per row means decrypting every
  IBAN on each page read, or a stored bank code (migration). Stopped there, for claude-orch to decide.

## Evidence
- Slice 2 server: not compiled locally (rule: CI is the test); `rustfmt --check` on the three Rust files clean; `npm run generate` (contracts/tools)
  rewrote `packages/api-client/src/schema.d.ts`. New tests: `columns.rs` (group rule table, groups add up to the stored payslip incl. a negative
  net, column order), `run_table.rs` (group totals per row and total row, band spans = header width, merged band cell in the workbook),
  `payroll_db.rs::columns_carry_their_group_and_the_groups_add_up` (component, deleted component, entries, run totals = run summary, another
  company's component under our code changes nothing, the other company gets 404), and the Excel DB test reads the band row and the totals.
- CI of bfc35711: red in one place only — the Excel DB test counted ONE audit row, my second download made two (all new checks passed);
  fixed in the test (two files made, refused ones none).
- `npm --prefix web run typecheck` → clean. ESLint `--max-warnings=0` on all 19 touched web files → clean.
- Vitest, one file at a time (`--no-file-parallelism`): payRunTable (new, 16), tableView, runSelection (17), runTable (13),
  cellEntries, amountPanel (11), employeePanel, freeNames (15), editEntry (15), returnedRun, corrections → all green
  (first pass 17 failures, all in tests of the compact table that now open grouped by default; those files store
  `layout: 'compact'` for a mocked member, or press «المجاميع فقط»; runTable's read-only rows ignore the ⋮ trigger).
- `packages/i18n` vitest (key parity ar/en) → 32 passed.
- Not run here: the full web suite and the bundle budget (CI), a real browser.
- New tests: grouped header (band row `scope=colgroup`, colSpans = column heads, employee rowSpan 2, totals last, every row
  as wide as the heads), tiles (salaries + additions = gross), layout remembered per member, phone without bands, ⋮ by rights,
  ID search only with `people.employee.read`, approvals N of M (model: waiting / role / returned / new round / skipped;
  page: 0 of 1 waiting for «مالك الشركة», then 1 of 1; 403 → nothing), file columns without the totals.

## Log
- 2026-12-19 claude-web: card created on claude-orch's order (T-0232 reserved, T-0234 taken); worktree `web-t0235` from origin/main c77a7a6a.
- 2026-12-19 claude-qa: PR #563 @ 6ad41d1d reviewed (fast lane) → APPROVE; merged locally `--no-ff` (noreply) onto origin/main 31173e5c
  (only the claude-web notebook conflicted, both entries kept). Money: row totals = server gross / sum of DEDUCTION lines (= server
  `deduction_amount`), tiles from run totals and `/columns`. q563-1..5 + q563-ux in T-0116. Review `reports/reviews/PR-563_T-0235-s1_review.md`.
  Card → active: slice 2 (server totals + band row in xlsx, employee facts in the grouped view, sticky header, `diff` place) is open.
- 2026-12-19 claude-backend: slice 2 server on `task/T-0235-s2-server` (worktree `be-t0235`, from origin/main 3854e93c): groups + totals in
  `/columns`, bands + total columns in `/table/xlsx`. Bank name per row not built (needs decryption or a migration). Waiting for review (claude-qa).
