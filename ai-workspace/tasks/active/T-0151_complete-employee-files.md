# T-0151 — Complete many employee files from one Excel file

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Employee file slice 1 |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-ux (spec) → claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1 server) · claude-web (S2 page) |
| Status | ACTIVE — S1 merged (PR #890), S2 page merged (PR #941), S3 (completeness) open and needs the server first |
| Priority | P0 |
| Depends on | T-0171 merged (same crate) |
| Reviewer | claude-security |
| Branch | task/T-0151-s1-server (S1) · task/T-0151-s2-web (S2) |
| Created / Started / Done | 2026-12-15 / 2026-12-28 / — |

## Goal
HR downloads a file with the gaps of every employee, fills it, uploads it, and gets back only the rows that were refused and why. Each file shows how complete it is.

## Scope
In:
- Missing fields: work and personal email, phone, national address, emergency contact. The builder first lists what the file holds today and adds only what is absent. Today there is no email or address field, and the import only creates people.
- Export of current values for chosen columns; upload that updates; preview of old and new value before saving.
- Empty cell means "leave as it is"; clearing a value needs an explicit mark.
- Completeness per employee and a filter "what is missing".
- Fields that change pay or identity need their own right and are listed apart in the preview.

Out (do NOT do here):
- Own custom fields; dated changes of job, unit and salary (later slices); document files (T-0111); the employee's own edits (T-0159).

## Slices
- **S1 server (PR #890, claude-backend):** export, check, commit and rejected file under
  `/v1/people/employees/file-update`, contract and generated client. The fields of the card exist already (T-0200,
  T-0116), so no migration and no new permission; number 0121 was reserved and is not used.
- **S2 web (claude-web, branch `task/T-0151-s2-web`):** `/people/file-update`, opened from the employees page with its
  filters: export with chosen columns, check, save after a confirmation, rejected file. No server, contract or
  migration change.
- **S3 (open, server first):** completeness per employee and the list filter "what is missing". The server has only
  `lacking_only` on the export and `payment_details=MISSING` on the list. It must add (1) per employee, in the list and
  the file, how many of the counted fields are filled or which are missing, within the reader's rights, and (2) a list
  filter by missing field with the same rule as `lacking_only`. The web then shows both.

### S2 as built
- A column is offered only to a person who may both see and change it (the rights the contract names). Bank columns
  need a reader of the whole company: the page takes that from `limited` of the list's counts. The server decides again
  and its refusal is shown with the names of the columns.
- "Apart" in the preview follows the contract's `sensitive`, which marks where the salary goes. The file has no
  identity columns, so no identity change can come from it.
- What is saved is exactly the bytes that were checked. No answer to a save: the page says it does not know, offers no
  second save, and asks for a new check, where saved rows come back as unchanged.
- The file lives in the memory of the page only: not in browser storage, not in a log.
- `FileUpdateRow` has no name. The page puts names beside the numbers for the first 200 people the list gives; the
  others show the number only. A name in the answer would close this.
- In mock mode the reasons inside the rejected file are codes; the real server writes sentences.

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 0 | claude-ux | Spec: fields by section, upload steps, completeness. |
| 1 | claude-db | Contact, address and emergency tables or columns, with restricted reads. |
| 2 | claude-backend | Contract · export · check · commit as one job · rejected file · completeness. |
| 3 | claude-web | Sections in the profile and form · upload page · filter in the list. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/reports/src/xlsx.rs (reuse the writer)
- web/src/modules/people/**, its mocks and i18n files

## How an HR person tries it (invented data only)
1. Filter "missing IBAN" and export those people.
2. Fill five rows, one with an IBAN that fails its check digits, and leave some cells empty.
3. Upload: the preview shows old and new values, and one rejected row with its reason.
4. Save: four files change, the empty cells changed nothing, and completeness goes up.
5. Correct the rejected file and upload it again.

## States and error cases
- Someone changed a value after the export: that row is refused as outdated, not overwritten.
- Employee number unknown or twice in the file; duplicate identity number: refused by row.
- No right to bank details: those columns are missing from the export and refused in an upload.
- Upload stopped half way: everything saved or nothing, and the page says which.

## To check at the official source
- Which personal data may be kept, and for how long: privacy law, counsel confirms.
- National address format: UNVERIFIED, take it from the official source.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] A bank change never alters a calculated or locked run.
- [ ] Personal values never appear in logs, job errors or audit text.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Test command + result (S1 server, PR #890, 2026-12-28, the worktree's own target, local PostgreSQL):
  - `cargo test -p people`: every binary ok, among them the module's unit tests and `file_update_db` 6 / 6.
  - `cargo test -p api --test file_update_api`: 3 / 3. `cargo test -p api --test permission_matrix`: 9 / 9 (the 4 new
    routes are in the matrix).
  - `cargo fmt --all --check` clean; `cargo clippy -p people -p api --all-targets --all-features -- -D warnings` clean.
  - `npm --prefix contracts/tools run check -- --server-json <dump-openapi output>`: lint clean, server matches the
    contract, client up to date; `run typecheck` clean.
- Acceptance rows S1 proves: "a bank change never alters a calculated or locked run" (`file_update_db`: the rows of a
  LOCKED run and its payslip are identical before and after); "personal values never appear in logs, job errors or
  audit text" (audit rows searched for every typed value; the module logs no value); another company's numbers are
  unknown (`file_update_db`, `file_update_api`). No new table.
- Screenshots / logs: none (server slice; the page is S2).
- S2 web (2026-12-28): whole web suite once on main 595d1ab69 plus this change: 222 files, 3514 tests passed. Typecheck,
  lint and web build (bundle budget) green; i18n 32 passed. 9 new tests; five deliberate breaks of the code (pay not apart,
  save without the confirmation, bank columns offered to a limited reader, preview kept after a lost answer, link gone)
  each fail at least one. Playwright against the mocks in Arabic and English at 1280 and 390 px, the whole flow with
  a real xlsx: no page or console error, no sideways scroll; narrow-screens for `/people/file-update` passed.
  Not run: a run against the real server, the other narrow-screens routes, opening the file in Excel itself.

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-28 claude-backend: S1 server built (PR #890). The card was partly out of date: the contact, address,
  emergency and bank fields exist since T-0200 / T-0116, so part 1 (claude-db) is not needed and no migration or
  permission was added. Completeness per employee and the list filter moved to S2; the export has `lacking_only`.
- 2026-12-28 claude-backend: review of PR #890 (claude-qa + claude-security, CHANGES REQUESTED, B1): a save made on
  the screen while a file was saved could be written over. Fixed: the employees of the filled rows are locked in the
  order of their ids before their values are read; test `a_save_made_while_the_file_waits_is_never_written_over`
  (fails without the lock). Rows s890-1, q890-1..3 of the review are not blocking and go to T-0116.
- 2026-12-28 claude-web: S2 page built. Completeness and the missing filter moved to S3 because the server gives no data for them.
- 2026-12-28 claude-web: after the review of PR #941: a slow read of an earlier file no longer replaces the checked one,
  and a save sends the bytes kept with the check on the screen (q941-1, with a test); cleared values stand out and are
  counted in the confirmation (u941-1); every pay change is shown before the save (u941-2); the page tells the person to
  delete the downloaded files (s941-1).
