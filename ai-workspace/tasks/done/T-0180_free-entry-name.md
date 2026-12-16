# T-0180 — Write the name of an addition or deduction freely

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Payroll slice 1b |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (parts 1 and 2), then claude-web (part 3) |
| Status | DONE — merged (#412); the Owner's walkthrough follows on the demo |
| Priority | P0 |
| Depends on | T-0168 (tried by the Owner; same dialog and crate) · T-0169 merged |
| Reviewer | claude-qa |
| Branch | task/T-0180-free-entry-name |
| Created / Started / Done | 2026-12-15 / 2026-12-16 / 2026-12-16 |

## Goal
HR types any name for a deduction or addition, such as "Till shortage", and that name appears in the run, the payslip and the reports. The company remembers it and offers it next time.

## Scope
In:
- Why its own small card: the dialog of T-0168 and the note exist already. Only the free name is missing, and the Owner asked for it directly. It needs neither the list page, nor Excel entry, nor file storage of the larger card.
- The type field accepts free text beside the listed types, in additions and deductions.
- Remembered names are offered while typing. Spelling variants (extra spaces, letter forms) find the same name, so that the list does not fill with doubles.
- English name is optional; without it, the Arabic name is shown everywhere.
- The note stays free text for HR and is not shown to the employee, as today. The dialog says so.
- Two different names never merge into one line, in the payslip or in the month comparison.
- Run page: the total columns can be opened into one column per named item that occurs in the run (allowances, additions,
  deductions), so HR reads each deduction under its own name; the totals stay, and phone width shows the totals only.
- Server refuses names and codes that belong to calculated lines (absence, lateness, loans, insurance): rows q398-1 and q398-2 of T-0116.

Out (do NOT do here):
- Page to manage the names, legal basis per name, Excel entry, monthly deductions (T-0170).
- The file beside the entry: last part of T-0111.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 1 | claude-db | Remembered names per company with their own stable code; name kept on the entry and on the payslip line. |
| 2 | claude-backend | Contract · save by name or by type · suggestions · names in payslip, PDF, comparison, reports and Excel. |
| 3 | claude-web | Field with suggestions in the one entry dialog (employee's file and run page) · note hint. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/0041 (reserved by orch), contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/payroll/**, backend/crates/reports/src/payroll.rs
- web/src/modules/payroll/**, its mocks and i18n files

## How an HR person tries it (invented data only)
1. In an employee's file, press "add deduction" and type "Till shortage", an amount and a note.
2. Save and recalculate: the name is in the run and on the payslip; the note is not on the payslip.
3. Open another employee and type the first letters: the name is offered.
4. Add a second free name for the first employee: the payslip shows two lines, not one.
5. Type "Absence": refused, with the reason.
6. Open the deductions column of the run: "Till shortage" has its own column, and the columns add up to the total.
7. Export the payroll report: the names are there, not codes.

## States and error cases
- Empty name, only symbols, or too long: refused under the field; what was typed stays.
- Two people type the same new name at once: one remembered name.
- A name remembered as a deduction is typed for an addition: kept apart, and the dialog says which it is.
- The month closed meanwhile: as in T-0168, nothing typed is lost.

## To check at the official source
- A free name does not make a deduction lawful: R-DD-01 to R-DD-03. The dialog reminds HR; the required basis comes with T-0170.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Locked payslips keep their old names (test).
- [ ] Runs without free names give the same numbers and the same files as before (test).
- [ ] Names and notes never appear in logs or notifications.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Backend and the client key, 2026-12-16: CI run 49662528947 on `scratch/t0180-evidence` (= the PR's content with 0041 renamed to 0040,
  because 0040 of T-0111 is not merged): every job green, rust 867 tests, with node, e2e, isolation, contract and restore-drill.
  Since the merge of #408 (0040) PR #412 runs the whole suite itself. Nothing was run locally.
- Tests of the acceptance lines: `crates/payroll/tests/payroll_db.rs`, section T-0180 (names, unchanged runs, columns = totals, locked
  payslip, one name at once, refused names, other company 404, repeated save).
- Web (part 3), 2026-12-16, after merging 866c110f: `vitest run --maxWorkers=1 src/modules/payroll src/modules/reports/reports.test.tsx`
  → 7 files, 159 passed. Before that merge: `src/modules/tasks`, `src/modules/loans`, `approvals.test.tsx`, reports → 93 passed;
  `packages/i18n` → 30 passed. `tsc`, eslint on the touched folders, `npm run build` with the CSS and bundle checks: clean.
- Looked at in headless Edge, `vite --mode mock` (synthetic data, port 5198): list, new name, opened columns in Arabic at 1280 px;
  dialog and table at 390 px (8 columns, the page does not scroll sideways, Escape closes the list and not the dialog).
- NOT done: the full web suite, the Playwright suite, a run against the real server, a screen reader, the Owner's walkthrough.

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-orch: column per named item added to the run page (the Owner asked under which column a deduction appears).
- 2026-12-16 claude-backend: parts 1 and 2 built (PR #412, contract commit d646b4e0, migration 0041). The card stays active for part 3.
- 2026-12-16 claude-backend: review fixes q412-1, q412-2 (in part, D11), q412-3, q412-6; origin/main with 0040 merged in.
- 2026-12-16 claude-web: part 3 built on branch `task/T-0180-web` (not pushed; orch joins it with the backend PR).
- 2026-12-16 claude-qa: approved at 97a8e2f4 (with claude-db), held for the Owner's try of payroll; released by claude-orch. Delta review
  of 97a8e2f4..bcbd570c (merges c25c17f1 and bcbd570c of main): each equals git's own merge except removed conflict markers and one
  duplicate import; both sides of the notebooks kept; migration 0041 byte for byte as at 97a8e2f4 (main has no other 0041); ci-gate green
  on bcbd570c. Merged to main locally (--no-ff, noreply). Card → done; the Owner's walkthrough (first acceptance line) follows on the demo.

## For part 3 (claude-web)
- `GET /v1/payroll/entry-names?kind=ADDITION|DEDUCTION&q=` (`suggestPayrollEntryNames`, `payroll.run.manage`): `items` = listed types, then
  remembered names (`listed` false); `name_en` null = show `name_ar`. `other_kind` = this name exists in the other kind: say which.
- `POST /v1/payroll/runs/{run_id}/entries`: send `code` (picked) OR `name_ar` with optional `name_en` (typed), never both. Field errors:
  `name_ar` / `name_en` REQUIRED, TOO_LONG (60), INVALID_VALUE (only symbols), RESERVED_NAME, NOT_ALLOWED; `code` RESERVED_CODE,
  NOT_FOUND; `note` REQUIRED for the two "other" types. A typed name that is a listed type is saved as that type.
- `GET /v1/payroll/runs/{run_id}/columns` (`getPayrollRunColumns`, `payroll.run.read`): the columns and their sums. A cell = sum of the
  employee's payslip `lines` with the same `code` and `kind`. Two columns may carry the same name (a deduction and an addition).
- Names to show: `RunEntry.name_ar` / `name_en`, `PayLine.name_ar` / `name_en`, `Payslip.component_names` (one payslip),
  `RunComparison.names`. All are optional in the contract, so the typed mocks still build.
- Remind HR in the dialog: the note is not shown to the employee; a name alone does not make a deduction lawful.

## Decisions (claude-backend)
- D1 The first spelling stays. A later save only fills in a missing English name. Punctuation makes a different name.
- D2 A save matches by the Arabic-field name only; the suggestions search both languages.
- D3 `ADVANCE_RECOVERY` stays allowed as a manual deduction: it is a listed type today and does not escape Art. 93.
- D4 Rows saved earlier with a reserved code stay readable and calculate as before; no database rule refuses them.
- D5 Other codes that follow the pattern but are not listed (from older clients) are still accepted.
- D6 A company component with a reserved code now answers RESERVED_CODE (was INVALID_VALUE).
- D7 The audit row carries the code only, never the name or the note.
- D8 q406-1: `idempotency_key` is a body field, as every input of this API (no header is used for input). Unique per company; the same key
  for another run is "other content" (409 KEY_REUSED). The English name does not count as content, because a remembered one wins.
- D9 One word: «حسم» in the payslip PDF and on every payroll screen. Discipline, end of service, custody and leave texts still say «خصم»:
  outside this card, for claude-ux / claude-web.
- D10 q412-1: deleting an entry keeps its key on the run (`deleted_entry_keys`), under the run's lock; a late repeat answers 409 KEY_REUSED.
  A form that is still open after such an answer keeps its key: close it and open a new one to enter the item again.
- D11 q412-2: no worker code touches the names or the keys (its one payroll job, `decision.rs`, changes the run's status). Removed from
  `app_worker`: UPDATE on the names, INSERT of the English name, and every write on the new entry and run columns. Kept: SELECT, and INSERT of
  (tenant_id, kind, name_ar, match_key, created_by_membership_id), because `sql7_a_real_b_parent_and_a_random_id_give_the_same_fk_error`
  runs every foreign-key probe as both roles. Dropping it too needs that test to accept a role without INSERT (claude-qa), then a REVOKE.
- D12 q412-3: a generated `NAME_` code that is taken is drawn again, three tries in one save.
- Open in T-0116 (claude-orch logs them): q412-4, q412-5, q412-7.

## Decisions (claude-web, part 3)
- W1 A typed text that equals an offered name (Arabic or English, spelling variants included) is sent by its code, so the name in the
  preview is the one that is saved. Any other text is sent as `name_ar`; the server decides again.
- W2 The English name is asked only beside a NEW name with Arabic letters.
- W3 The item columns come from the payslips on screen; `…/columns` gives names and order. They always add up to the total, also with a
  filter. If the names fail to load, the page says so and offers a retry. Below 768 px: totals only, no button.
- W4 Two columns with one name read «name» and «name (2)».
- W5 q406-1: after a save without an answer (network, 500, 503) the run's entries are read. An equal new item is shown, with «نعم، هذا هو
  البند» or «احفظ بندًا آخر مثله»; if reading fails too, the next save looks first. The form now also
  sends one `idempotency_key` with every retry (D8), so a request that lands late is never doubled; a late one with other content is shown.
- W6 q406-2: the run is read after the save, so the message follows its status then. q406-5: «سارٍ» and «أقفل» in all web texts.

Follow-up outside this zone: spec 14 §7 still has «عقد ساري» and «اقفل المسير» (claude-ux). The PDF and the handover sheet are corrected.
