# T-0170 — Payroll slice 3: the company's own names and fast entry

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll slice 3 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (server part 1 and 2) |
| Status | ACTIVE (server parts 1 and 2 merged: PR #443, #448 via #470; web part 1 merged: PR #465; web part 2 merged: PR #491) |
| Priority | P0 |
| Depends on | T-0150 (tried by the Owner) · T-0180 (free names) · T-0111 last part for the file (not blocking) |
| Reviewer | claude-qa |
| Branch | task/T-0170-entries-excel (part 1) |
| Created / Started / Done | 2026-12-15 / 2026-12-16 / — |

## Goal
HR adds a deduction called, for example, "Till shortage" to the company's list, uploads one Excel file with the month's thirty entries, and sees each one by that name in the run, the payslip and the reports.

## Scope
In:
- The Owner's answer: HR writes the name freely, adds a note and attaches a file. The free name comes earlier, in T-0180; the file in the last part of T-0111. This card keeps both working in every way of entry.
- Page for the company's names: the 11 listed types and every name written freely so far. Arabic and English name, kind, and for a deduction its legal basis or written consent. Rename, join two that mean the same, stop; a used name is never deleted. No list is needed from the Owner beforehand.
- A free name stays allowed everywhere, also in the Excel file: a new name is shown as "new" in the check before saving.
- Note column in the Excel file; the file itself is added on the entry afterwards.
- Excel entry: template download, check before saving, then a file holding only the rejected rows, each with its reason in Arabic.
- Monthly deduction with start and end month; one month can be changed or skipped. Today only monthly allowances repeat.
- Edit an entry in place before approval.
- The single deductions column opens into absence, loans, penalties, social insurance and other.
- Payroll keys of T-0157: overtime rate, day-wage divisor, lower deduction cap.
- Hardening rows q398-1, q398-2 and q398-3 of T-0116.

Out (do NOT do here):
- Formulas written by the user; accounting codes (slice 5); pay groups.

## Rows closed, and what this card leaves open (2026-12-16)
Closes P6, P9, P11, S9 and S12 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md). Left open:
- Items by percentage or formula (P12): a line in the roadmap, no card.
- A repeating allowance is entered in the employee's pay tab. The repeating deduction must stand in the same place, beside it,
  so that HR looks in one place. Please do this here.
- Edit of an entry in an open run is built in T-0198 item 3, not here.
- Opening an amount into its parts and choosing columns: T-0201. This card only splits the deductions column.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: list page, where-it-appears preview, upload steps, rejected file. |
| 1 | claude-db | Company pay-type table seeded from the 11 types; recurring lines that can be deductions; update right on entries of an open run. |
| 2 | claude-backend | Contract · types · entry by type id · preview and commit of the file · recurring deductions in calculation · T-0157 payroll keys with today's values as defaults. |
| 3 | claude-web | List in Settings · upload page · in-place edit · split of the deductions column. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/settingshub/** (payroll keys)
- web/src/modules/payroll/**, web/src/modules/settings/** (one page), their mocks and i18n files

## How an HR person tries it (invented data only)
1. Open the list of names: the ones you typed freely last month are there. Give one its basis and English name, and join two that mean the same.
2. Download the template and fill five rows: one with a wrong employee number, one with a negative amount.
3. Upload: three rows are ready, two are rejected with a reason. Save, then download the rejected file.
4. Open the run: the three entries show your name, and the column total opens into its parts.
5. Add a deduction for three months, then skip the second month.
6. Stop the type: it leaves the choices, and old payslips still show it.

## States and error cases
- Same file uploaded twice: warns about the repeated rows before saving.
- Run already approved or locked: upload refused, with the month named.
- Two types with the same name; a name that matches a calculated line: refused.
- Joined names: open months change, locked payslips keep the name they were printed with.
- Deductions above the cap: the remainder is carried forward and shown, as today.
- Empty file, wrong columns, too many rows: one clear message each, nothing saved.

## To check at the official source
- Which deductions are allowed without written consent, and the caps: R-DD-01 to R-DD-03.
- Overtime base and rate: R-OT-01, R-OT-02. The server refuses a value below the law.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] With the default settings, every payslip of the test set equals today's result to the halala.
- [ ] Changing a type name never changes a locked payslip.
- [ ] The rejected-rows file can be corrected and uploaded again without duplicating saved rows (test).
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Server parts (claude-backend, 2026-12-16; order of claude-orch)
Part 1 = entries from one Excel file, PR #443, no migration. Part 2 = the company's names (rename, stop), PR #448, migration 0044.
Not in these parts, still open in this card: monthly deductions, editing an entry in place (T-0198), joining two names, legal
basis of a deduction, the opened deductions column (T-0180 gives the columns), payroll keys of T-0157, rows q398-1 to q398-3.

Decisions, part 1:
- D1 The same file twice: a row is recognised by what it says (employee, kind, name, amount or minutes, note), compared with the
  entries of the run while the run is locked. It is then "already saved" and not stored again, also from a sorted, re-saved or
  corrected file and when two people press at once. Not by file name or hash: a corrected file has another hash and the same rows.
  Two equal rows in one file: the second is refused; another note makes it a different entry.
- D2 Another amount for the same name is one more entry, never a replacement; the check warns (`same_name_in_run`).
- D3 What is saved is what was shown: the check gives a fingerprint of the ready rows and saving needs it (409 CHANGED otherwise).
- D4 The file is never stored. The browser sends it again for saving and for the refused rows.
- D5 A row without a name is refused (not silently "other"), and an amount is never rounded: 333.3333 is refused.
- D6 New library `calamine` 0.39.0 (MIT; 0.38.0 has RUSTSEC-2026-0628 in its .xls/.xlsb/.ods readers, which are not called here): the one in the repo (rust_xlsxwriter) cannot read. Six small crates come with it.
- D7 Limits: 2 MiB, 10 MiB unpacked, 1000 filled rows. No formula is evaluated.
- D8 Storing an entry uses the same two functions as the branch of T-0198 (one entry for many), to merge into one way.

Decisions, part 2:
- D9 A rename keeps the line code. Locked payslips keep the printed name because the calculation writes the name into the payslip
  (`payroll_payslips.lines`), and the triggers of 0020 refuse any change of a run that was sent for approval. Entries of such a
  run show the copy saved with them. Test: `a_rename_reaches_open_runs_only`.
- D10 Open runs get the new name: entries at once, payslips with the next calculation, which is asked for (`needs_recalculation`).
- D11 A stopped name is not offered and is refused for new entries (NAME_STOPPED); existing entries stay. It can be used again.
- D12 Renaming to a name the company has already is refused (NAME_TAKEN): joining two names is a step of its own, not built.
- D13 0044 also sets the default of `payroll_run_entries.created_at` to clock_timestamp(), so a file's entries keep its order.

## Server part 3 (claude-backend, 2026-12-17, migration 0054): join two names, legal basis of a deduction
Answers points 1 and 2 of `reports/issues/2026-12-16_2350_company-names-server-gaps.md` (on PR #491). Point 3 (another kind) stays out,
point 4 was not asked for.
- D14 Joining goes one way, inside one kind, into a name in use, and cannot be undone: afterwards nothing tells which entry had which name.
  So a look first (`GET …/{code}/join?into=`), and the join wants its `check` back (409 CHANGED, as for the Excel file, D3).
- D15 Entries of open runs take the other code and name; a calculated run asks for a calculation. Amounts are never added up: two entries
  stay two lines. The preview says how many employees have both names in a run (perhaps the same item entered twice).
- D16 Sent, approved and locked runs stay as they are, with payslips, columns, reports and the entry list; an approved run can still be
  locked. One that is opened again asks for a calculation, and its entries follow then.
- D17 The old name written again, by hand, in a file or by its code, gives the name that stayed. It is in no list to choose from.
- D18 The month comparison counts the two as one item, else every employee would look changed in the month of the join. The month's own
  report, its Excel file and the pay history show what the payslips say.
- D19 The legal basis is a record of HR on the name, with a note: seven codes after Art. 92 (R-DD-01). Nothing is required and nothing is
  refused: a missing basis, or a written consent without a file on the entry, is a warning beside the entries of an open run
  (`legal_warnings`). Why: a name may be written freely (the Owner's answer), and whether a deduction is allowed is not for the system to say.
- D20 The limits of the calculation do not change and do not read the basis: half the wage due over all deductions (Art. 93, R-DD-02), with
  the warning `MANUAL_DEDUCTIONS_OVER_HALF_WAGE`. The special caps are hints only, see D23 (decided by claude-orch, 2026-12-17).
- D21 Joining does not copy a basis. The preview shows both names with theirs.
- D22 The 11 listed types get no warning about a missing basis: the system does not say what allows them.
- D23 Hints beside an entry by hand that is above a special limit: a loan above 10 % of the wage due in one deduction and court debts above a
  quarter of it in the month (R-DD-01, Art. 92), damages above the wage of 5 days in the month (R-DD-03, Art. 91). All three stand in
  `knowledge/saudi-labor-rules.md` with the official text and confidence HIGH. Never a refusal, never another amount. The base is read from
  the last calculation: the wage due (the base of Art. 93 here), and for a day the full monthly wage / 30.
- D24 For the lawyer (left out, or built on our reading):
  (a) is recovering a salary advance (`ADVANCE_RECOVERY`) a "loan" of Art. 92? No hint for it until then;
  (b) does written consent allow more than 10 % for a loan (A1 of spec 13)?
  (c) is the base of the 10 % and the quarter the wage due or the full wage (MEDIUM-HIGH in the rules file)?
  (d) fines and damages in one month: one limit of 5 days' wage together, or one each (Art. 70 and 91)? And is a fine counted on the basic
      or the actual wage (Q11)? A name with the basis VIOLATION_OR_DAMAGE does not say which of the two it is, so they count together here;
  (e) do the fines of the discipline module and the instalments of the loans module count in as well? They do not here.
- q398-1 and q398-2 were closed on the server by T-0180 (#412) already. q465-2: `ready_overtime_minutes` in the check of the file.

## Web part 1 (claude-web, 2026-12-16): entries from one Excel file on the run page
- W1 The button has its own box above the tabs of the run, so it is there whichever tab is open; only for an open run and who may change it.
- W2 The file is read when it is chosen and those bytes go to every step. Corrected in Excel meanwhile, it must be chosen again: what was
  shown is what is saved.
- W3 Refused rows come first with row number and reason. "Nothing is saved yet" stands above them until the save is answered.
- W4 A save without an answer is called unknown, not failed. Pressing save again is safe and then says that nothing was saved twice.
- W5 After a 409 CHANGED or NOTHING_TO_SAVE the same file is checked again by itself and the new result is shown.
- W6 After the save the next button is "calculate" (or "recalculate"); refused rows can be corrected and sent before it, in the same window.
- W7 The mock reads plain text with commas under the real headings: the browser has no library to read a workbook, and none was added.

## Web part 2 (claude-web, 2026-12-16): the page of the company's names
- W8 The page is `/payroll/names`, in the payroll menu under the runs, for who may change runs (the right the server asks). The settings of
  payroll link to it, and so does the entry form, in a new window, so that nothing typed is lost; back in the form the names are read again.
- W9 The server has no call for joining two names, for the legal basis, or for another kind. Nothing on the page pretends to do it. Whoever
  gives a name another existing name reads that this joins nothing, and can stop this one there and then. Asked for in
  `reports/issues/2026-12-16_2350_company-names-server-gaps.md`.
- W10 Before a change and before a stop the dialog says what changes and what does not (open runs; sent, approved and locked runs).
- W11 The entry form offers the company's names first, then the listed types. A stopped name is refused under the field, also in the file.

## Web part 3 (claude-web, 2026-12-17): join two names, legal basis, hints in the run
- W12 Joining is one window: choose the name that stays, the server's preview, "this can't be undone", then the red button. A refusal CHANGED
  shows the new preview; nothing is joined before it was seen. A lost answer says that it is not known, and a second press is safe.
- W13 Whoever changes a name into one that exists is led to joining, no longer to stopping. A stopped name must be used again first.
- W14 A joined name stands among the stopped ones with "joined into …" and has no button.
- W15 The legal basis is in the window of the name, with one sentence for each choice and a note. It is optional and said to change nothing.
- W16 Hints stand under the entry in grey with "please check", never in the colours of a warning, and one grey line above the tabs leads to
  them. A hint this page does not know is left out. After every change of an entry the page asks the server for the hints again.
- W17 The overtime total of an Excel file is the server's (`ready_overtime_minutes`).

## Evidence (filled by owner before moving to review/)
Web part 3: `joinNames.test.tsx` (9 tests), `entryNamesPage.test.tsx`, and the neighbours that show entries. Looked at in Edge with the mock in
Arabic at 1280 and 375 px. Not tested: the real server; the mock does not work out the three limits, a test sends them.

Web part 2: `web/src/modules/payroll/entryNamesPage.test.tsx` (11 tests: list, change, refusals, same name, stop and use again, lost answer,
denied, entry form), neighbours `freeNames`, `entryFile`, `payrollModel`, `settings`, `App`, `myPermissions` green; `editEntry` has the one red
test of main that PR #481 repairs. Looked at in Edge with the mock at 1280 and 375 px in Arabic. Not tested: the real server.

Web part 1: `web/src/modules/payroll/entryFile.test.tsx` (16 tests: every step, every refusal, closed run, lost answer, changed run), looked at
in Edge with the mock at 1280 and 375 px in Arabic. Not tested: the real server, and a file made by Excel itself.

Server part 3 (branch task/T-0170-names-join-basis, migration 0054): NOT compiled and NOT run locally (low memory); formatted with rustfmt,
contract lint and client generation run, contract tool tests 21 of 21. CI is the first compile; the gapless-number test is red until
0049 to 0054 are on main. New tests: `payroll_db.rs` (`joining_two_names_reaches_open_runs_only`, `a_join_does_not_hold_up_an_approved_run`,
`what_cannot_be_joined_is_refused`, `a_join_and_a_new_entry_at_once_both_hold`, `a_deduction_name_says_what_allows_it`),
`entry_import_db.rs` (`a_file_with_a_joined_name_finds_the_name_that_stayed`), `entry_files_db.rs`
(`the_paper_of_a_written_consent_is_a_file_of_the_entry`), permission matrix (two rows).
CI 2026-12-17 (runs 49912407682 and 49912458695, all Rust tests with `--no-fail-fast`): green except the two number tests and one line of
`a_deduction_name_says_what_allows_it`. All four changes were audited, but audit keeps changed fields only: the rename did not repeat the
basis (2 rows with it is right, 3 was counted wrongly), and the line code was dropped from every row, so a row did not say WHICH name
changed (since #448). Repaired: the rows carry the name's id as `entity_id`; the test reads all four. Rows written before stay without it.
Known gap: a save whose answer was lost, sent again after its name was joined, answers KEY_REUSED. Nothing is stored twice.

Server part 1 (PR #443):
- CI run 49742736644 at e3646b0d (first run that compiled): rust, contract, isolation, supply-chain, e2e green. Run in it: 14 unit tests of
  `entry_import`, 6 database tests `payroll/tests/entry_import_db.rs` (another right or company, shown = saved, same rows once, closed run),
  3 API tests `payroll_entry_file_api.rs`, the permission matrix.
- Its `node` job was red in a web test that came with main (T-0197, `runTable.test.tsx`, "a failed recalculation is said in the bar");
  this PR changes no web code, and the same web code passed in run 49742760423.
- Not tested: a file written by Excel itself (the tests read files written by rust_xlsxwriter), the pages (no web part yet), load.

Server part 2 (PR #448, migration 0044):
- PR run 49744234860 at dc0fb2b6: contract, isolation, restore-drill, supply-chain, node, e2e green; rust stopped at the gapless-number test.
- So that the later crates ran too: run 49744268996 on a scratch commit, the same code with `cargo test --no-fail-fast`. Two tests red, both only
  because 0042 and 0043 are missing: `versions_are_a_gapless_sequence_from_one` and `migrate_runs_up_from_an_empty_database_and_is_idempotent`
  (it expects every number from 1). All others green, with the five new ones in `payroll_db.rs`, among them `a_rename_reaches_open_runs_only`.
- After merging main (0042, #441): the API aborted in run 49834684103 with a stack overflow in a sign-in test. Building the route list took
  nearly all of a test thread's stack (measured in run 49838660454); d495bd6b registers the routes in groups, for main that is PR #454.
- At d495bd6b: run 49838079658 (scratch commit, `--no-fail-fast`) has the same two tests red for the missing 0043, every other Rust test green.
  Its `node` job was red in the flaky web test of reports/issues/2026-12-16_1500_run-table-test-flaky.md.
- Not tested: together with 0043 and with #419; the pages (no web part yet).
- Known gap: a name changed while a run is open reaches its payslips, but the copy in the entry row stays as saved. After that run is sent
  for approval its list of entries shows the old name beside payslips with the new one. Money and payslips are not affected. The entry row
  has no UPDATE grant for its name today; the edit of an entry (T-0198, 0043) may bring one.

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-research: updated with the Owner's answers of the same day.
- 2026-12-16 claude-backend: server part 1 (PR #443) and part 2 (PR #448) built; decisions D1 to D13 above.
- 2026-12-16 claude-backend: the routes in groups came to main with PR #454, so part 2 (#448) keeps main's version of them; its two routes
  (`company-entry-names`) are in `payroll_routes`. Part 2 reaches main with the integration branch `integration/0044-0047`.
- 2026-12-16 claude-research: rows and open points added at claude-orch's order. The card was started on 2026-12-16 (branch task/T-0170-entries-excel)
  and does not wait for T-0150; its header is updated on that branch.
- 2026-12-16 claude-web: web part 1 built on branch task/T-0170-excel-web; decisions W1 to W7 above.
- 2026-12-16 claude-qa: PR #443 (server part 1) fast lane APPROVE @ 406a320c; main merged into the branch (772e647d, Rust module list
  conflict, both kept), ci-gate green there, merged to main --no-ff (noreply). Checked by reading: 2 MiB / 10 MiB unpacked / 500 parts /
  1,000 rows / uniqueCount limits before parsing; formulas never evaluated, text written as string cells; numbers exact (Arabic digits,
  groups of three, no rounding, negative refused); a repeat or a corrected file adds nothing (row meaning, under the run lock); employees
  only of this run's entity in the tenant; open run + `payroll.run.manage`; audit with counts only. Partial save of READY rows is the
  card's flow (q443-1). Backlog q443-1..8. Card stays active (part 2 #448, web).
- 2026-12-16 claude-qa: part 2 (#448 @659ff3d3, migration 0044 blob c0449dd2 = claude-db sign-off) reached main with the integration
  branch #470 (fast lane APPROVE of the joining; local --no-ff, noreply). The fix daccb892 (a corrected entry keeps its stopped name) is in.
  Server part done; card stays active for the web part (#465).
- 2026-12-16 claude-web: web part 2 built on branch task/T-0170-web-names; decisions W8 to W11 above.
- 2026-12-16 claude-qa: PR #465 (web part 1) fast lane APPROVE @ 39cc16c7 (ci-gate green: node, e2e, contract, isolation); merged
  locally --no-ff (noreply) onto main ee116c2b (after #470 with #448), auto-merged files read (main's hunks elsewhere, one `excel` key
  per locale, entry-file contract unchanged by #448).
  Checked by reading against contracts/openapi.yaml: sums are the server's `ready_additions`/`ready_deductions` (integer halalas,
  `formatSar` integer only) and overtime minutes summed as integers; save sends the shown `check` (all READY or none, 409 CHANGED →
  checked again, nothing saved); the save button is off while busy and the server answers a repeat with `saved` 0; RUN_NOT_OPEN →
  "run closed" with what was saved kept; box only for an open run and `mayManage` (server enforces the right). Not run locally: vitest,
  build, browser (low memory; no node_modules). Backlog q465-1..4. Card stays active (rest of the web part).
- 2026-12-17 claude-backend: server part 3 built (join two names, legal basis, overtime total of the file); decisions D14 to D22 above.
- 2026-12-17 claude-qa: PR #491 (web part 2, the page of the names) fast lane APPROVE @ aa3cda84 (ci-gate green: node, e2e, contract);
  merged locally --no-ff (noreply) onto main 49c93325. Checked by reading: menu item and route need `payroll.run.manage` (server enforces,
  denied state tested); the change dialog says open runs take the new name, a calculated run needs recalculation, and sent/approved/locked
  runs and payslips keep the old one, with no amount changed (= D9/D10); the stop dialog says saved items keep their amounts and the name is
  refused for new items and in Excel; a stopped name is refused under the field (`NAME_STOPPED` → nameStopped) and in the file check; the
  entry form opens the page in a new window (nothing typed lost), re-reads the names on return, and still accepts a new free name; a corrected
  entry keeps its stopped name (mock = daccb892). No join/basis/kind change is pretended (issue 2026-12-16_2350). Not run locally: vitest,
  build, browser. Backlog q491-1..5. Card stays active (monthly deductions, join, legal basis, T-0157 keys, split column).
- 2026-12-16 claude-web: small web leftovers on branch task/T-0170-web-leftovers: q398-3 (a test holds the names of the screen and of the printed
  payslip together; it found two English names that differed, ABSENCE and LATE, and the screen now says what is printed), q443-2, q443-4,
  q443-5, q465-1, q465-3. Still open for the server: q398-1, q398-2, q465-2. The split of the deductions column is in T-0201.
- 2026-12-17 claude-qa: PR #494 (web leftovers) fast lane APPROVE @ b4b7c065 (ci-gate green); merged locally --no-ff (noreply) onto main.
  Checked by reading: ABSENCE "Absence" and LATE "Late arrival" equal backend/crates/payroll/src/payslip_pdf.rs (and the new test reads that
  file, so the two cannot drift); `changedUnsure` is shown only when the previous save got no answer and the retry hit CHANGED/NOTHING_TO_SAVE
  (it says the first try *may* have saved, the last saved nothing = true); `begin`/`choose` reset it; no message claims a save that did not
  happen. Only text and one state type changed; no money, rights or data path touched. Not run locally: vitest, build, browser (low memory).
  Backlog q494-1. Card stays active.
- 2026-12-17 claude-qa: integration PR #521 reviewed: APPROVE (fast lane); server part 3 (#500, join two names + legal basis, migration
  0054, SQL hash c9caca245f5a9135 as signed) and the limit hints (#503) merged to main locally (noreply). Merge conflict in
  `payroll/src/payslips.rs` kept both: main's `previous_run_id` and the joined-name rewrite of the comparison. Card stays active.
- 2026-12-17 claude-web: web part 3 built on branch task/T-0170-web-join (on the server of #500 and #503); decisions W12 to W17 above.
- 2026-12-17 claude-qa: web part 3 PR #511 reviewed at f7eff1a3: APPROVE (fast lane), merged to main locally (noreply). Checked by reading: preview
  from the server (moves/stays/cannot be undone), 409 CHANGED joins nothing and reloads the preview, joined name has no actions, hints grey
  "للتأكد" with amount, limit (halalas via formatSar) and article and stop nothing, overtime minutes from `ready_overtime_minutes`, route
  `/payroll/names` = payroll.run.manage. Only claude-web notebook conflicted (both kept). Backlog q511-1..4. Card stays active (rest open).
