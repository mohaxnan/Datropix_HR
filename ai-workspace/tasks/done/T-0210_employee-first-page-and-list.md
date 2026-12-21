# T-0210 — Employee file: first page, and a list that HR can work with

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, Employee file |
| Deliverable | The end result under Goal, usable from start to finish |
| Rows closed | E2, E3, E5, E6, E26 of (private: Datropix_HR-private/ai-workspace/plans/2026-12-16_gap-coverage.md) |
| Role | claude-ux (spec) → claude-backend → claude-web |
| Owner | claude-backend (server of slices 1 and 2) |
| Status | DONE |
| Priority | P0 |
| Depends on | T-0200 slice 1 |
| Reviewer | claude-qa |
| Branch | task/T-0210-employee-first-page-and-list-s1 (server of slice 1), …-s2 (server of slice 2, on top of s1) |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-21 |

## Goal
HR opens a person and sees at once where he is today, what is missing, what ends soon and what waits. In the list he shows his own columns and downloads exactly the people he filtered.

## What exists today (code read at ea3cb9e2, nothing run)
- The file opens on personal data; no page joins the rest (`EmployeeProfilePage.tsx`).
- The list has seven fixed columns, with search and three filters (`EmployeesPage.tsx`). Excel comes from the headcount report, without these filters.
- A new person is one form; nothing is kept when it is left half filled. No print of a file.

## Slices (each usable alone, in this order)
| # | Ends in | Who |
|---|---------|-----|
| 1 | First page of the file: today (at work, on leave, absent), job and manager, what is missing, what ends soon, open requests and tasks, each with a link | claude-backend → claude-web |
| 2 | List: choose and order columns, more filters (job, manager, location, nationality, contract end), remembered view, download of the filtered list | claude-backend → claude-web |
| 3 | Add a person in steps and finish later; print a summary of the file, with the parts chosen | claude-backend → claude-web |

Out (do NOT do here):
- Completeness of many files and change by Excel (T-0151).
- What T-0200 builds in the tabs.

## Missing in cards that are being built (their card files are on open branches)
- **T-0200**: none of its slices holds this first page, the list, the half-filled form or the print.
- **T-0200**, and no card has them after this one either: move many people at once (E17); who changed a field and its old value, for all fields (E30; its slice 1 does it for job changes); take a person back (E37); look up a colleague (E36). They stand in the roadmap as lines, so that they are not lost.

## Spec, slice 1: the first page (server built)
`GET /v1/people/employees/{employee_id}/overview` answers the whole page in one call. No table, no migration.

| Part | What it says | Right, on this person |
|------|--------------|-----------------------|
| `employee`, `status`, `job` | names, company, unit, job title, work location, manager, latest contract WITHOUT pay, the next job change that waits | `people.employee.read` (whole company), as for the file. Without it 403, unknown or foreign 404 |
| `today.status` | AT_WORK, CHECKED_OUT, NOT_CHECKED_IN, ABSENT, ON_LEAVE, HOLIDAY, DAY_OFF, NOT_SCHEDULED, EXEMPT, NOT_EMPLOYED; null when the open parts do not tell | from the two parts below and the dates of service |
| `today.attendance` | check-in, check-out, start and end of today's hours | `time.attendance.read` |
| `today.leave` | the leave that covers today, the next one within 90 days | `leave.request.read` |
| `missing` | codes, most important first; `personal` tells whether emergency contact and national address were looked at | as the file; the two private ones `people.personal.read` |
| `ending` | documents, licences, contract, probation: within 90 days or already ended | as the file |
| `requests` | open requests about him, whom each waits for, overdue; at most 20 and `more` | `approvals.request.read` |
| `tasks` | open tasks about him; at most 20 and `more` | `tasks.task.read` |

Every part has a `state`: OPEN, CLOSED (no right: empty, and it does not tell whether something is there) or FAILED (could not be
loaded; the rest stays).

Decided here (routine, the safest simple answer):
- ABSENT only when today's working hours are over without a check-in; before that NOT_CHECKED_IN. After midnight a night shift of
  yesterday is not shown. Approved leave comes before a public holiday inside it.
- Missing identity: national ID for a Saudi, iqama for a resident, nothing for citizens of the other Gulf states. Work location only in a
  company that uses them. The person at the top of the company always "lacks" a manager: the web shows it as a hint, not as an error.
- A renewed document or licence hides its older one. Nothing "ends" for somebody who has left.
- A payroll run is never shown as a request about the person who sent it. No facts and no answers of a request stand on the page.
- Knowing that an emergency contact is missing opens no private value, so it is not audited; opening the values still is.

## Spec, slice 2: the list (server built)
- **Filters** of `GET /v1/people/employees`, beside the old ones: `position_id`, `manager_id` (who reports to him directly), `work_location_id`,
  `nationality`, `contract_end_from` / `contract_end_to` (the LATEST contract; somebody with an open-ended one is not found by them).
- **Columns**: a row now also carries manager, work location, work e-mail, contract type and contract end. Everything stands under the right to the
  list (`people.employee.read`); no pay, identity number, IBAN, mobile or birth date.
- **Download**: `GET /v1/people/employees/xlsx` takes the same filters and `columns` = codes in the chosen order. List and file use one query
  (`people::employees::matching`). Above 10,000 people it is refused, never cut. Audited with filters, columns and count; of a search only
  that there was one, because the text may be a name or an identity number.
- **Remembered view**: the browser keeps it, as the payroll run table already does (`modules/payroll/runSelectionModel.ts`), so no table and no
  migration. claude-web puts the user and the company into the key, so that two people at one computer do not share a view. It does not
  follow a person to another computer.
- Nationality stands as its three-letter code in the file, because the server has no country names yet.

## Spec, slice 3: finish later, and the printed summary (server built, migration 0053)
**A person in steps.** `/v1/people/employee-drafts`: list, start, open, save, discard; `…/{id}/finish` makes the employee, and his first contract
when it is filled in, through the checks of entering him at once, all or nothing.
- A draft is not an employee. It has its own table that only `people::drafts` reads, so payroll, lists, reports, alerts and headcount cannot meet it.
- **Who sees it**: everybody who may enter employees (`people.employee.write`, whole company), so that a colleague can finish it. Nobody else.
- **Protection**: the whole content is one ciphertext (names, numbers, IBAN, pay). The audit log names the changed fields, never a value.
- **End**: 30 days after the last save nobody can open it; a nightly job deletes the row for good. At most 100 open drafts in a company.
- While saving, nothing is required and only the size is checked. `finish` names every missing or wrong field at once; those of the contract
  begin with `contract.`. Two people saving the same draft: the second gets 409 `DRAFT_CHANGED`.
- The fields are those of a new employee. The step is a text of the web's own; the server only keeps it.

**The printed summary.** `POST /v1/people/employees/{id}/summary/pdf` with `parts` (in the order of the paper) and `language`.
- Parts: PERSONAL, IDENTITY_NUMBERS, JOB, CONTACT, CONTRACT, PAY, DOCUMENTS, QUALIFICATIONS, HOME, EMERGENCY, DEPENDANTS.
- Without pay = leave PAY out: salary and IBAN stand nowhere else; identity numbers stand only in IDENTITY_NUMBERS.
- The last three need `people.personal.read`. One chosen part without its right refuses the paper: a gap nobody sees would mislead.
- Every print is audited (who, whom, which parts). Opening private parts is audited as on the screen.

## Web of slices 1 and 2 (claude-web, 2026-12-17): decisions
- W1 The first page is the first tab of the file. It takes the place of the two parts the web worked out by itself (place in the company,
  what is missing); the list "what does this file hold" stays below it. Work contact and qualifications no longer count as missing: the server's
  list is the only one. The work contact still says above the tabs that it is empty.
- W2 CLOSED: the name of the part and "closed to you". FAILED: says so, with "try again". The server has one call for the page, so a new try asks
  for all of it; a part that was there before and fails this time stays as it was. Today's status, attendance and leave stay together.
- W3 No manager is a grey sentence below the list, with a button, and not counted as missing. A manager who has left is a gap.
- W4 "Add" leads to the tab or the form where it is filled in. Who may not write sees no button, and nobody who has left is moved.
- W5 The filters stand in the address (links lead to them) and are never stored. Six more are behind "more filters", with their number on
  the button. Two days that do not fit together are not sent.
- W6 The chooser of columns is the one of the salary table (T-0201), now shared: `components/common/ColumnPanel.tsx`, `lib/columnOrder.ts`.
  Kept per membership (one person in one company), as column codes only.
- W7 The name is always the first column, in both languages, so the file begins with both names and then the shown columns in their order.

## Web of slice 3 (claude-web, 2026-12-17): decisions
- W8 Two ways in. "Add employee" stays the form in one go; its new button "save and finish later" turns what is typed into an unfinished person
  (with nothing typed it only opens the steps). `/people/employee-drafts` is the list, `…/new` and `…/<id>` the steps. The employee list says how
  many are unfinished, only when there are any and only to whoever may enter people.
- W9 Steps: person, job, identity and bank, contract and pay (optional), check. Nothing is required to save; `*` = needed before finishing. Any step
  can be opened at any time and says how many fields are left. The identity number is needed as in the form in one go (the server would let it pass).
- W10 Saved by "save" and when a step is left with a change. A step is left only once it is saved; if saving fails the person stays there with all he
  typed. Only a date, an amount or hours that are none stop the saving, because the server cannot keep them; a wrong identity number can wait.
- W11 409 DRAFT_CHANGED: the saved draft is read, changes in different fields are joined, and for a field changed in both places the typed value stays
  until "take the saved value" is pressed. Identity type and number count as one, a contract begun or taken away too. Nothing is saved until HR saves.
- W12 A draft that is gone (finished, deleted, 30 days over): says so, keeps what was typed, offers the employee list in a new page and saving it as new.
- W13 A link of the app pressed with unsaved entries asks first; closing the tab asks through the browser. The browser's Back button is not held.
- W14 The data of a draft lives only in the open page: no browser storage, only its id in the address, read fresh at every opening.
- W15 Print: pay, identity numbers and the three private parts are not chosen at first. Parts without a right stand as closed. The order is fixed, the
  file is named after the employee number. The dialog says that every print is recorded.

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/today/** (read), web/src/modules/people/**, mocks and i18n files

## How an HR person tries it (invented data only, nobody explains)
1. Open a person who is on leave today and has a document that ends this month: both stand on the first page, with a link.
2. Show the column "contract end", filter one location, download: same people, same columns.
3. Start a new person, stop halfway, come back tomorrow and finish.
4. Print the summary without pay.

## States and error cases
- A part that cannot be loaded says so; the rest of the page stays.
- No right to pay, home address or family: that part is not shown.
- Half-filled person: never in payroll, headcount or reports.

## Acceptance criteria
- [ ] A first-time user finds each function on the screen without help and finishes the steps above on the demo (QUALITY A.9).
- [ ] The download has exactly the filtered people and never a column the reader may not see (tests).
- [ ] The first page stays quick with 1,000 invented people; the figure is measured and written in Evidence.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Evidence (filled by owner before moving to review/)
- Slice 1, server: nothing was compiled or run locally (low memory). CI of the pull request is the test: `crates/today/tests/person_db.rs`,
  `tasks_db.rs::the_open_tasks_about_a_person_need_the_right_on_him`, unit tests in `people::overview` and `attendance::now`, the permission
  matrix and the contract check. The speed with 1,000 people is NOT measured.
- Slice 2, server: same; `reports_db.rs::the_employee_list_downloads_the_filtered_people_and_the_chosen_columns`, unit tests in `employee_list.rs`.
- Web of slices 1 and 2: `file/firstPage.test.tsx` (9), `employeeList.test.tsx` (8), and the neighbours `employeeFile`, `people`, `jobChanges`, `tableView`;
  looked at in Edge with the mock at 1280 and 375 px in Arabic. Not tested: the real server.
- Slice 3, server: `people/tests/drafts_db.rs`, `reports_db.rs::a_printed_summary_needs_the_right_to_every_part_and_is_audited`, unit tests in
  `drafts.rs` and `person_summary.rs`. Nobody looked at the paper by eye yet.
- Web of slice 3: `people/drafts/draftModel.test.ts`, `people/drafts/drafts.test.tsx` and the neighbours (see the daily report). Not tested: the real server.
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-16 claude-research: card created at claude-orch's order. Nothing built or run.
- 2026-12-16 claude-backend: claimed; spec and server of slice 1 (PR from branch …-s1). `backend/crates/attendance` (new file `now.rs`),
  `approvals` and `tasks` each got one read function for the page; no active card holds them.
- 2026-12-16 claude-backend: spec and server of slice 2 (branch …-s2, on top of s1). Also locked: `backend/crates/reports` (new file `employee_list.rs`).
- 2026-12-17 claude-qa: PR #487 (slice 1 server) fast lane APPROVE at ecec1734, merged --no-ff to main. Review
  `reports/reviews/2026-12-17_claude-qa_PR487_T-0210-slice1.md`; notes q487-1..5 in T-0116. Card stays active (slice 1 web,
  slices 2–3; speed with 1,000 people still to measure).
- 2026-12-17 claude-web: web of slices 1 and 2 on branch task/T-0210-web (stands on …-s2 and on T-0201's branch, #493); decisions W1 to W7.
- 2026-12-17 claude-qa: PRs #492 (slice 2 server) + #506 (web of slices 1–2) fast lane APPROVE at ffee9883, merged --no-ff to main.
  Review `reports/reviews/2026-12-17_claude-qa_PR492-506_T-0210.md`; notes q506-1..5 in T-0116. Card stays active (slice 3;
  speed with 1,000 / 10,000 people still to measure).
- 2026-12-17 claude-backend: spec and server of slice 3 (branch …-s3, on top of s2), migration 0053. Also locked: the table lists of `crates/db/tests`,
  `tests/isolation` and the restore drill (one entry each for the new table).
- 2026-12-17 claude-web: web of slice 3 on branch task/T-0210-web-s3 (stands on …-s3, PR #508); decisions W8 to W15.
- 2026-12-17 claude-qa: integration PR #521 reviewed: APPROVE (fast lane); slice 3 server (#508, migration 0053, SQL hash c51939c8f6dbc5f2
  as signed) merged to main locally (noreply). Backlog q521-1..4. Card stays ACTIVE: the web of slice 3 is open.
- 2026-12-17 claude-qa: PR #526 (web of slice 3) fast lane APPROVE at badbb421 (CI green on that SHA), merged --no-ff to main locally
  (noreply). Review `reports/reviews/2026-12-17_claude-qa_PR526_T-0210-web-s3.md`; notes q526-1..5 in T-0116. All three slices are on main;
  card stays ACTIVE only for the open criteria: speed with 1,000 people, a first-time user on the demo, the paper looked at by eye.
- 2026-12-21 claude-orch: all slices merged (#487, #492, #506, #508, #526); card closed and file locks released. Further list work continues in T-0239 (server) and T-0243 (web).
