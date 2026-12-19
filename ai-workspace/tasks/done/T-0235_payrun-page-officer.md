# T-0235 — Pay run page a payroll officer recognises

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (Payroll, rows 2–3: the salary table is the place of work) |
| Deliverable | The run page after the Owner's comparison with the market leader ("ours is a quarter of it"): wide grouped table, totals, approval progress, ID search, row menu |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE — slices 1, 2 web (#565), 2 server (#564), 3 web (#566) merged; bank name per row deferred by orch decision (q564-3) |
| Priority | P1 |
| Depends on | T-0197, T-0201 (on main) |
| Reviewer | claude-qa |
| Branch | `task/T-0235-payrun-table` |
| Rows closed | Area 1 rows 2–3 extended (private row IDs: claude-orch to name them from the gap coverage plan) |
| Created / Started / Done | 2026-12-19 / 2026-12-19 / 2026-12-19 |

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
- Slice 3 adds: web/src/modules/payroll/payrollTypes.ts (two type aliases), web/src/mocks/payrollHandlers.ts (`/columns` groups,
  totals, rows like the server), ai-workspace/tasks/backlog/T-0116_hardening-backlog.md (q563/q564/q565 lines only)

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

## Slice 2 web (branch `task/T-0235-s2-web`, no server change; the server's totals/bands in the xlsx run in parallel)
Decisions (claude-web):
8. **Sticky head:** the grouped table's frame is at most one screen high (`max-h-dvh`) and scrolls both ways inside; one sticky
   `thead` (top-0, z-20) carries the band row and the column row together, the employee column stays `sticky start-0`. A frame
   that scrolls only sideways makes its own scroll box, so a sticky head inside it would never stick. Print: no height limit.
9. **Columns the reader adds** (grouped): the column chooser now works in the grouped table too, offering only what the run's rows
   already carry: department, job title, nationality (from `employees` of the payslip list), paid days (payslip), and last month's
   difference. Payment method is no choice (it is a column already). Facts stand under the band «بيانات الموظف»; remembered per
   membership as `extra` in the stored view (an older stored view gets the standard: the difference only).
10. **Last month in the wide view:** column «الفرق عن الشهر السابق» after the net, before the payment method, on by default. It
    keeps its place while the comparison loads or fails ("—"), and leaves only when the server says there is no month to compare.
11. **Tiles (q563-2):** while `/columns` loads, «الرواتب الثابتة» and «الإضافات هذا الشهر» stand with a placeholder (said to a
    screen reader) and the gross is in the small line; when the split is impossible the gross tile takes both places (`col-span-2`).
12. **Row ⋮ (q563-ux):** label stays «إجراءات أخرى»; `aria-describedby` points at the row's name and employee number, so a
    screen reader tells the rows apart, also for a reader who sees no names. No hidden copy of the name (old `getByText` stays unique).
13. **Approval request read (q563-3):** `requestPhase(run)`: none (draft, or never sent) | back (CALCULATED with a request: only the
    request says returned/rejected and the note) | waiting (REVIEWED) | decided (APPROVED, LOCKED). Read for every phase but none;
    read again when the phase changes, no longer when an approved run is locked. The set cannot shrink further without losing the
    return notice of T-0185. The 403-stays-silent check by claude-security is still open (not mine to do).

Evidence (slice 2):
- `tsc -p tsconfig.json` (web) → clean. ESLint `--max-warnings=0` on the 9 touched web files → clean.
- Vitest one file at a time: payRunTable 22 (new: sticky head, facts added + band + remembered, last month removable and absent
  without a month before, four tile places while `/columns` is held then gross over two, ⋮ description, `extraOffered`,
  `groupedColumns` with `diff`, `requestPhase` over all statuses), tableView 10, runSelection 17, runTable 13, amountPanel 11,
  editEntry 15, freeNames 15, returnedRun 19, payroll 21; then the other 11 files that render the run page (cellEntries,
  employeePanel, lateChanges, runAttendance, employeePay, entryFiles, sending, joinNames, handover, entryFile, deleteRun) → 149 passed.
- `packages/i18n` vitest (ar/en parity) → 32 passed.
- Not run here: the full web suite, the bundle budget (CI), a real browser (sticky behaviour is read from classes in jsdom only).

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

## Slice 3 web (branch `task/T-0235-s3-web` from origin/main 394110ff; no server change)
Decisions (claude-web):
14. **The server's groups, never a client split (q563-1):** `salaryAndAdditions` (the `lineSource` guess over the current entries)
    is gone. Tiles = `/columns` `totals` (fixed_pay, additions, deductions, net; gross and employer in the small line), all from that
    one answer. Without `totals` (loading: placeholders; failed or an older server: gross over two places) as in slice 2.
15. **Bands with the groups:** employee · «الراتب الثابت» (FIXED_PAY items + «إجمالي الراتب») · «الإضافات هذا الشهر» (ADDITION items +
    «إجمالي الإضافات») · «المجموع» («إجمالي الاستحقاقات» = gross, alone) · deductions (+ «إجمالي الحسميات») · payment. The split
    shows only when every earning has a group and the server sent `rows`; otherwise the one slice-1 band «الراتب والبدلات».
    `col.gross` is now «إجمالي الاستحقاقات» / "Total earnings" (as the tile); «إجمالي الراتب» / "Total salary" is the fixed pay.
16. **Every total cell is a server amount:** a row's four totals = its `rows[]` sums (before: deductions were `deductions + gosi`
    added on the page); the total row = the run's `totals` when the whole run shows, else the server's row amounts of the rows on
    screen added (whole halalas). Without groups: the payslip's own gross / deductions, salary and additions «—».
    Sort by any total uses the same amounts. The add-addition/overtime buttons move to «إجمالي الإضافات» (the gross without groups).
17. **Excel:** `fileColumns` sends the four totals as FIXED_PAY_TOTAL / ADDITIONS_TOTAL / GROSS / DEDUCTIONS_TOTAL in their places;
    the band row is the server's. The note "the file lacks the totals" is removed (ar + en).
18. **Employee attributes:** department, job title, nationality, payment method already come from `GET …/payslips` `employees[]`
    (slice 2); new test: a reader with `payroll.run.read` only adds three facts and sees them (and the payment column).
19. **Panels:** the parts of «إجمالي الراتب» / «إجمالي الإضافات» are the lines of the server's group (`linesOf(…, groups)`).

**Orch decision (claude-orch, 2026-12-19, q564-3):** bank name per row is NOT built now. Later the bank code (not secret) is stored
when the IBAN is written; an IBAN is never decrypted per read.

Evidence (slice 3):
- `npm --prefix web run typecheck` → clean. ESLint `--max-warnings=0` (cwd web) on the 8 touched web files → clean.
- Vitest, one file at a time: payRunTable 26 (new/changed: bands from the server's groups with a total each; row totals =
  `rows[]`, add buttons in «إجمالي الإضافات»; **tiles, row totals and the total row equal the server's numbers exactly** — an override
  sends sums no page could compute from the payslips; reader with `payroll.run.read` only adds department/job title/nationality;
  `groupedItems.split` null without a group; `totalAmount`/`groupTotal`/`runGroupTotals`/`rowGroupTotals`; file columns with the four
  totals). Then tableView 10, runSelection 17, runTable 13, amountPanel 11, editEntry 15, freeNames 15, returnedRun 19, payroll 21,
  cellEntries 7, payrollModel 60, employeePanel 5, lateChanges 10, runAttendance 27, employeePay 19, entryFiles 18, joinNames 9,
  handover 11, entryFile 19, deleteRun 7, corrections 18 → all green. `packages/i18n` parity → 32 passed.
- The full web suite also ran once (by accident: `npm --prefix packages/i18n exec vitest run` from `web/`) → 2269 passed.
- Not run here: the bundle budget (CI), a real browser, the real xlsx (server side, #564).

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
- 2026-12-19 claude-web: slice 2 web on claude-orch's order (worktree `web-t0235b`, branch `task/T-0235-s2-web` from origin/main
  3854e93c): sticky head, added columns, last month, tile places, ⋮ description, request phases. Card stays ACTIVE: the server part
  (xlsx totals + band row) is another agent's, and the web sends them after it lands. Approver avatar: no picture in the people module yet.
- 2026-12-19 claude-qa: PR #565 @ 810a765f reviewed (fast lane) → APPROVE; merged locally `--no-ff` (noreply) onto origin/main 3854e93c
  (unmoved). Money as slice 1 (tiles from run totals and `/columns`; last month from the server comparison via `DiffCell`); added columns
  only from facts the server sent; ⋮ described by the row's own visible name/number. q565-1..4 in T-0116. Review
  `reports/reviews/PR-565_T-0235-s2-web_review.md`. Card stays ACTIVE: slice 2 server (xlsx totals + band row) is open.
- 2026-12-19 claude-backend: slice 2 server on `task/T-0235-s2-server` (worktree `be-t0235`, from origin/main 3854e93c): groups + totals in
  `/columns`, bands + total columns in `/table/xlsx`. Bank name per row not built (needs decryption or a migration). Waiting for review (claude-qa).
- 2026-12-19 claude-qa: PR #564 @ 01fd9ffa reviewed (fast lane) → APPROVE; merged locally `--no-ff` (noreply) onto origin/main c0a2c22c
  (#565 web landed; only this card conflicted, both sides kept). Money: fixed_pay + additions = Σ EARNING lines = stored gross (every
  earning in exactly one group); deductions/net/employer copied from the stored payslip; run totals = Σ rows. Group by kind first (an
  earning is never DEDUCTION). Rights unchanged (`payroll.run.read`; rows expose no more than `/payslips` already does); component query
  tenant-bound + RLS. #565's web uses only the optional new fields → no TS break. q564-1..4 in T-0116. Review
  `reports/reviews/PR-564_T-0235-s2-server_review.md`. Card stays ACTIVE: the web must now use `group`/`totals`/`rows` and the 4 new
  xlsx columns; bank name per row is for claude-orch.
- 2026-12-19 claude-web: slice 3 web on claude-orch's order (worktree `web-t0235c`, branch `task/T-0235-s3-web` from origin/main
  394110ff): tiles/bands/totals/Excel from the server's groups and sums; client split removed; q563-1, q563-4, q565-2, q565-3 closed,
  q565-1 part; orch decision on the bank name recorded. Card → IN REVIEW (claude-qa).
- 2026-12-19 claude-qa: PR #566 @ 92e97cb9 reviewed (fast lane) → APPROVE; merged locally `--no-ff` (noreply) onto origin/main 394110ff.
  Money: tiles, row totals and total row are the server's `/columns` `totals`/`rows` (test overrides them with sums the page cannot
  reach); no client split left; Excel sends the 4 total columns; attribute columns only from `/payslips` `employees[]`. q566-1..3 in
  T-0116. Review `reports/reviews/PR-566_T-0235-s3-web_review.md`. Card → DONE (only the deferred bank-name decision remains).
