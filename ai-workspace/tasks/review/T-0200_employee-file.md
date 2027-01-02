# T-0200 — An employee file an HR person can work from

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, area 4 (Employee file) |
| Deliverable | The file described under "The file, tab by tab", slice by slice; this card builds slice 1 (server side) |
| Role | claude-db (this spec, slice 1 database + backend) → claude-web (slice 1 screens, section "What claude-web builds") |
| Owner | claude-db |
| Status | REVIEW — part A (#437) and part B (slice 1, server, #445). Parts W1 (#468, screens: file summary, contact, private parts, qualifications) and W2 (#471, dated job changes, work locations) merged to main 2026-12-16 (claude-qa). Open: part A (#437), server rule for the old PUT |
| Priority | P0 (Owner, 2026-12-16: the file is far too thin) |
| Depends on | Migrations 0041 (#412, merged), 0042 (#415, merged), 0043 (T-0198d), 0044 (T-0170), 0045 (T-0199) merged before 0046 |
| Reviewer | claude-security (personal data, RLS) · claude-qa |
| Branch | `task/T-0200-employee-file` (part A) · `task/T-0200-b1-employee-file-server` (part B) |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
HR opens one person and finds everything needed to act: how to reach him, where he works and for whom, who depends on
him, what he is qualified for, what changed, when and why. HR can also change it there, with a date.

## What exists today (read on main at cf5be8b9)
- Tabs on screen: personal · documents · contract · pay · custody · violations · job history · place in the company.
- Stored for a person: names in two languages, national ID / iqama / passport / IBAN (encrypted), nationality, gender,
  birth date, one mobile number, legal entity, unit, position, manager, hire and end date.
- Identity documents (8 fixed types, number encrypted, dates also in Hijri), **without a file**. Contracts with three
  pay amounts. History of hire, move, position, manager, pay, contract, end.
- **The main gaps:** no e-mail, address, emergency contact, family, qualifications, photo, work location, cost centre or
  grade. A change of job, unit or manager is always "today" and never says why. Two fields of the domain model
  (marital status, work location) were never built.

## Related cards (nothing is built twice)
| Card | What it keeps | What moves here |
|------|---------------|-----------------|
| T-0151 | Excel with the gaps of many people, completeness, "what is missing" filter | Its part 1 (contact, address, emergency tables) is done by slice 1 here |
| T-0159 | The employee sees and corrects his own data | It writes into the tables made here |
| T-0181 B1 | Pay and IBAN as separate rights | This card adds a separate right for private data |
| T-0111 | Storage, scan and opening of files | Slice 2 here connects it to the employee file |
| T-0172 | Groups | May use work location and grade later |

## The file, tab by tab (the end state)

**Who** — rights (slice 1 adds the last two):
- **F-read / F-write** = today's `people.employee.read` / `people.employee.write`.
- **P-read / P-write** = new `people.personal.read` / `people.personal.write`: home, family, emergency. Default: account
  owner, HR manager, HR officer. The ready role "read only" does **not** get them, nor does a supervisor.
- **Self** = the employee, through T-0159 (he sees it; D = changes it directly, R = asks and HR approves).

**Level**: B = business data · P = personal · P+ = personal, kept apart and each opening recorded · S = sensitive by law.
**Enc.** = encrypted in the database with the company's key (ADR-0013).

### 0. Head of the file (always visible)
| Field | State | See / change | Level | Enc. |
|-------|-------|--------------|-------|------|
| Name, code, status, entity, unit, position, manager | have | F | P | no |
| Photo | missing, slice 2 | see F · change F-write, Self R | P, optional | file encrypted |
| Work e-mail, work phone (click to write or call) | missing, **slice 1** | F / F-write | B | no |
| Coming: change on its way, document or contract about to end, what is missing | partly (expiry only) | F | — | — |

### 1. Personal
| Field | State | See / change | Level | Enc. | Purpose |
|-------|-------|--------------|-------|------|---------|
| Names ar / en | have | F / F-write, Self R | P | no | contract, government files |
| National ID, iqama, passport no. | have | F, last 4 on screen / F-write, Self R | P | yes | law: labour and social insurance |
| Nationality, gender, birth date (+ Hijri) | have | F / F-write | P | no | law: rates, leave, quotas |
| Mobile | have | F / F-write, Self D | P | no | contact |
| Personal e-mail | missing, **slice 1** | P-read / P-write, Self D | P+, optional | yes | reaching him after he leaves |
| Marital status | **left out** | — | P | — | The family list answers the only use (insurance, tickets). Ask again only if a purpose appears |
| Religion | **never** | — | S | — | Rules that need it use a choice on the request (`pdpl-checklist.md` §7.1) |
| Blood group, disability, illness | **left out** | — | S, health | — | No purpose in this file; disability support waits for counsel |

### 2. Address
| Field | State | See / change | Level | Enc. | Purpose |
|-------|-------|--------------|-------|------|---------|
| National address: building, street, district, city, postal code, additional no., short address | missing, **slice 1** | P / P-write, Self D | P+ | yes | official notices, government files |
| Address in the home country | missing, **slice 1** | same | P+, optional | yes | repatriation, notice after leaving |

### 3. Emergency contacts
| Field | State | See / change | Level | Enc. | Purpose |
|-------|-------|--------------|-------|------|---------|
| Name, relation, phone, second phone, order to call | missing, **slice 1** | P / P-write, Self D | P+, another person's data | name and phones | an accident at work only |

### 4. Family (dependants)
| Field | State | See / change | Level | Enc. | Purpose |
|-------|-------|--------------|-------|------|---------|
| Name, relation, birth date (+ Hijri), ID or iqama no. | missing, **slice 1** | P / P-write, Self R | P+, includes children | name and number | only with a stated purpose ↓ |
| Why we keep it: medical insurance, travel tickets, residence fees | missing, **slice 1** | same | P+ | no | at least one is required: no purpose, no record |
| Insurance class and card | missing, slice 5 | same | P+ | card no. | insurance |

### 5. Qualifications
| Field | State | See / change | Level | Enc. |
|-------|-------|--------------|-------|------|
| Level, subject, institution, country, date obtained, end date (professional licence) | missing, **slice 1** | F / F-write, Self R | P | no |
| Certificate file | missing, slice 2 | F / F-write | P | file encrypted |
| Alert before a licence ends | missing, slice 2 | HR | — | — |

### 6. Job
| Field | State | See / change | Level | Enc. |
|-------|-------|--------------|-------|------|
| Entity, unit, position, manager | have | F / F-write | B | no |
| Work location (the company's own list) | missing, **slice 1** | F / F-write | B | no |
| Change of unit, position, manager or location **from a date, with a reason**: past, today or coming | today only, no reason → **slice 1** | F / F-write | B | no |
| List of changes: coming, done, cancelled, could not be done | missing, **slice 1** | F | B | no |
| Grade (the company's own list) | missing, slice 3 | F / F-write | B | no |
| Cost centre, one or split by percentage | missing, slice 3 | F + payroll | B | no |
| Move to another legal entity | possible without a date or reason | waits: it ends one contract and starts another | B | no |

### 7. Contract and probation
| Field | State | See / change | Level |
|-------|-------|--------------|-------|
| Type, dates, probation end, hours, pay | have | F today; pay apart with T-0181 B1 | P |
| Renewal and probation decision before the date | missing, roadmap area 4 line 4 | F-write | P |
| Other kinds (part time, supplied by another company) | missing, waits for the law check | F-write | P |
| Signed copy | missing, slice 2 | F | P |

### 8. Pay
| Field | State | See / change | Level |
|-------|-------|--------------|-------|
| Salary and parts, IBAN, payslips | have | T-0181 B1 splits the rights | P, encrypted IBAN |
| Salary change from a date with a reason, printed decision | missing, slice 4 | pay right | P |
| **His transactions in one list**: additions, deductions, loans, penalties, expenses, each with month and state | data exists in several modules, no joint list → slice 4 | pay right | P |
| What he costs the company (fees, insurance, tickets) | missing, slice 5; **he does not see it** | pay right | P |

### 9. Documents
| Field | State | See / change | Level |
|-------|-------|--------------|-------|
| Identity documents: number, dates, place | have | F / F-write | P, number encrypted |
| A file on each document | missing, slice 2 | F / F-write, Self sees his own | P; the health certificate has its own, narrower right |
| The company's own document types, "has an end date", days before the alert | missing, slice 2 | settings right | B |

### 10. Company's own fields
| Field | State | See / change | Level |
|-------|-------|--------------|-------|
| Text, number, date, yes/no, one or many from a list; in which tab; required or not; who sees it | missing, slice 3 | settings right makes the field; F or P as chosen | chosen when made |
A new field must state its purpose. Names that point to religion, health or criminal record are refused with a reason.

### 11. Leave · attendance · custody · violations · letters · requests
Have: custody, violations. Missing in the file although the modules exist: leave balance and requests, the month's
attendance, loans, letters, his requests and tasks. These are screens on existing endpoints → slice 2 (web only).

### 12. History
| Field | State |
|-------|-------|
| What changed, from which day | have |
| Why, who entered it, and what it was before | reason and who: **slice 1** for job changes |
| Who opened his private data | recorded from **slice 1**, shown in the company's audit log |

## Slices (each usable alone)
| # | Ends in | Needs | The Owner checks |
|---|---------|-------|------------------|
| **1** | Contact, address, emergency, family, qualifications, work location; job changes with date and reason | this card B + W | Move a person to another branch from the first of next month, and find the reason in his history a month later |
| 2 | Photo and files on documents and qualifications; own document types; licence alerts; leave, attendance, loans, letters and requests inside the file | T-0111 F3 | Open an iqama scan from the file |
| 3 | Company's own fields, grade, cost centre | slice 1 | Add a field without a programmer |
| 4 | Salary change from a date, printed decision; all his money movements in one list | T-0181 B1, payroll queue | Raise a salary from next month |
| 5 | What he costs the company; medical insurance | slice 4, counsel on insurance data | Cost of one person for the year |

**Must wait:** moving between legal entities (contract law), health data of any kind (counsel), deleting private data
after a person leaves (retention period not decided, pdpl-checklist Q13), self-service edits (T-0159), Excel (T-0151).

### Added 2026-12-25 — field check for the open slices (deep read)
evidence: private repo, indexed in its README.md
- Slice 2, address: a proof file can be attached to the national address.
- Slice 2, documents: several files on one document; the document type decides "has an end date"; issue place and
  dates kept as written, Hijri included (CONSTRAINTS §6), for identity and passport.
- Slice 2, documents tab: company papers that the company shows to everyone (T-0214 slice 2) are listed read-only in
  every file.
- Slice 5: cost records use the company's cost-type list (T-0249 S6).
- The builder of slice 2 first compares the tab tables above field by field with what is built, and writes the
  missing fields in the Log before coding.

## Policy points still open
Built with the recommended option, so that nothing blocks; each can be changed later without moving data.

| # | Question | Options | Recommended (built in slice 1) |
|---|----------|---------|--------------------------------|
| P1 | Who opens home, family and emergency data? | a) everyone who sees files · b) own right | **b**, for account owner, HR manager and HR officer |
| P2 | Does a job change need an approval? | a) no, HR decides · b) always · c) own request type later | **a** now, then **c** for companies that want it |
| P3 | A change dated in the past? | a) refuse · b) allow, with no recalculation · c) recalculate | **b**: back to the hire date; pay and attendance already calculated do not move |
| P4 | Past date, when a later change of the same field exists? | a) overwrite today's value · b) refuse and show the later one | **b** |
| P5 | Is the employee told of a job change? | a) no · b) on the day · c) HR chooses | **c**, in slice 2; slice 1 tells nobody and says so on the screen |
| P6 | May HR keep family data without a purpose? | a) yes · b) no | **b** |
| P7 | How long is private data kept after leaving? | period needs counsel | nothing is deleted automatically until decided |
| P8 | May an HR person change his own unit or manager? | a) yes, recorded · b) no | **b** for dated changes: it decides who approves his requests. The old edit form still allows it, closes with T-0181 |

## Slice 1, server: rules (part B)
1. All new fields are optional; no existing file becomes invalid.
2. Work e-mail is unique among the company's active people (it will be his sign-in address later).
3. Home, family and emergency data: need P-read / P-write for the whole company. Every opening and change is recorded with
   **which part**, never the values.
4. Family: at least one purpose. Emergency: at most 5 contacts. Family: at most 30.
5. Work locations: the company's list; one that was ever used is archived, not deleted.
6. Job change: one or more of unit, position, manager, work location + date + reason (3 to 500 characters).
   Date today or before → done at once. Date ahead (at most 366 days) → waits, and is done that day after midnight, Riyadh time.
7. Refused: before the hire date; person not active; nothing really changes; himself or someone below him as manager;
   a manager who is not active; a later change of the same field exists; a second waiting change of the same field on the same day.
8. A waiting change can be cancelled, never edited. On its day the server checks again; if it cannot be done it stays
   visible with the cause, and nothing is half changed.
9. History lines carry the reason. The old edit form keeps working (today, without a reason) until the web moves over.

## Files / areas locked
- Hot spots: `backend/migrations/0046_employee_file.sql` + `AREA.md` row, `contracts/openapi.yaml`, `packages/api-client/src/**`
- `backend/crates/people/**`, `backend/crates/access/src/catalog.rs` (two rows, ready role), `backend/bins/api/src/{routes.rs,openapi.rs,routes/people*.rs}`,
  `backend/bins/worker/src/main.rs` + `Cargo.toml` (one job)
- Tests: `backend/bins/api/tests/permission_matrix.rs`, `backend/crates/db/tests/common/mod.rs`, `tests/isolation/**`
- `packages/i18n/locales/{ar,en}/roles.json` (names of the two rights)
- `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (rows for the new tables), `backend/Cargo.lock` (people uses jobs)
- Web part: `web/src/modules/people/**`, its mocks, `packages/i18n/locales/{ar,en}/people.json`, `web/src/lib/permissions.tsx`

## What claude-web builds (part W, after part B is on main)
All calls are in the generated client. Arabic first, phone width, both languages; screens are our own design.

| Where in the file | Calls (`/v1/people/…`) | What to build |
|-------------------|------------------------|---------------|
| Head of the file | `employees/{id}/contact` GET, PUT | Work e-mail (tap to write), phone + extension, work location name. Edit dialog. 409 DUPLICATE on `work_email` = another active person has it |
| Personal tab: address | `employees/{id}/home` GET, PUT | Personal e-mail, national address, address in the home country. PUT replaces everything: send all three parts |
| Personal tab: emergency | `employees/{id}/emergency-contacts` + `/{contact_id}` | List in calling order, tap to call, add / edit / delete, at most 5 (409 LIMIT_REACHED) |
| Personal tab: family | `employees/{id}/dependants` + `/{dependant_id}` | Name, relation, birth date with Hijri, number; **why we keep it** is required (1 to 3 boxes) with one line of explanation |
| New tab: qualifications | `employees/{id}/qualifications` + `/{qualification_id}` | List, add / edit / delete; show a licence that ended or ends within 60 days |
| New tab: job | `employees/{id}/employment-changes` GET, POST, `/{change_id}/cancel` | `current` = today's place; beside it the coming change; one dialog: which fields, new values, from which day, reason. List with state; a failed one shows its cause in words |
| People: job changes | `employment-changes?status=SCHEDULED` or `FAILED`, paged | One list for the whole company: what is coming, what could not be done |
| Settings or people: work locations | `work-locations` GET, POST, PUT `/{work_location_id}` | Names, code, city, how many people; archive and reopen. No delete |
| History tab | `employees/{id}/events` (as today) | Show `reason`; label for the new field `work_location_id` |

Rules for the screens:
1. Address, emergency and family: **do not call and do not show** them without `people.personal.read`; buttons need
   `people.personal.write`. Each call is written to the audit log, so load them only when the part is opened, not with the file.
2. Dialog texts: "nobody is told automatically" and "pay and attendance already calculated do not move".
3. The old edit form: remove unit, position and manager from its fields and send them back unchanged (its PUT replaces all).
4. Refusals to put in words: `LATER_CHANGE`, `ALREADY_WAITING`, `NO_CHANGE`, `BEFORE_HIRE_DATE`, `TOO_FAR_AHEAD`, `INACTIVE`,
   `OWN_RECORD`, `MANAGER_INACTIVE`, `MANAGER_CYCLE`, `WORK_LOCATION_ARCHIVED`, `EMPLOYEE_INACTIVE`, `NOT_SCHEDULED`. They come in
   `details[].code` with `details[].field` (`changes[0].value`).
5. `changes[].before` / `after` and `current` are ids: take the names from the lists already loaded (units, positions,
   locations) and people from the employee list.
6. Permission names for the role editor are already in `roles.json`; add the two codes to `web/src/lib/permissions.tsx`.
7. Not in this slice: files, photo, alerts, completeness hints (T-0151).

## How an HR person tries it (invented data only)
1. Open a person, add work e-mail, national address, one emergency contact, one child "for medical insurance", one degree.
2. Add the location "Jeddah branch". Move the person there with a new manager from the first of next month, reason "branch opening".
3. The file shows today's place and, beside it, the coming change. Cancel it and enter it again for today: history shows it with the reason.
4. Sign in as someone who may see files but not private data: address, family and emergency are not there, also not through the address bar.
5. Try to make the person his own manager's manager: refused, with the reason.

## Acceptance criteria (part B)
- [x] Every new table has RLS (forced), a row in both isolation suites, a probe per foreign key; another company's ids give 404.
- [x] Without P-read the private endpoints answer 403, with file rights alone too (test).
- [ ] Private values are not readable in the database or the audit log (tested on the stored bytes); **the server log has no test**, only read in the code.
- [x] A change ahead is done on its day, once, also when the job runs twice; a change that cannot be done says why (test).
- [x] Existing employee endpoints answer as before; old rows need no value.
- [x] Contract first, client regenerated, permission matrix covers every new operation.

## Evidence (filled by owner before moving to review/)
- CI is the only place it was compiled or run (nothing local).
- PR #445 at `26023de6`: every job green except `rust`, which stops at `versions_are_a_gapless_sequence_from_one` (expected until
  the numbers before 0046 are on main). That stop hides the tests after it, so the same code ran once more with only the migration
  number changed (branch `task/T-0200-ci-check`, run 49744033258): **all jobs green**, with the 8 tests of `employee_file_db.rs`.
- After main moved (0042 merged) the same was started again: run 49748384371, migration as 0043. Its result is in the PR.
- RLS, other company: both isolation suites + one probe per foreign key; `another_company_sees_and_changes_nothing`.
- Rights: `file_rights_alone_do_not_open_private_data`, permission matrix row for each of the 23 operations.
- Stored bytes and audit: `private_data_is_encrypted_audited_without_values_and_readable_again`.
- Dated change: `a_change_ahead_is_done_once_on_its_day`, `a_cancelled_change_is_not_done_and_a_failed_one_says_why`.
- **Not tested:** the server log for private values (read in the code only); two requests at the same moment on one person;
  more than 500 due changes in one hour; the hourly schedule in a running worker; any screen.

### Part W1 (claude-web, branch `task/T-0200-web-employee-file`, on top of part B)
- New first tab "file summary": what is missing, with a button for each, and what the file holds in plain words.
- Work e-mail and phone under the name in every tab; private parts (home, emergency, family) in the personal tab; tab qualifications.
- **Decision of claude-orch against line 1 of "Rules for the screens":** without the right the private parts are not hidden, they say
  that they are closed. Nothing is called then. With the right each part is called only after "Show", once.
- Run locally, one file at a time: `file/fileForms.test.ts` 11, `file/employeeFile.test.tsx` 9, `people.test.tsx` 15,
  `peopleEdit.test.tsx` 13, `notifications.test.tsx`: passed. `tsc` and `eslint` on the changed folders: clean.
- Looked at in a browser with the mock, Arabic, 1280 and 375 px: no sideways scrolling.
- **Not tested:** against the real server.

### Part W2 (claude-web, branch `task/T-0200-web-job-changes`, on top of W1)
- Tab "Job and work location": the place today, what is coming, what was done, cancelled or failed with its cause. One dialog: what moves,
  from which day, why. A coming change can be cancelled. The summary shows the next coming change.
- `/people/job-changes` (menu, whole company) and `/people/work-locations` (from settings): add, edit, close, open again.
- The history shows what moved and the reason. The edit form no longer edits unit, position and manager; it leads to the tab.
- Run locally, one file at a time: `job/jobForm.test.ts` 5, `job/jobChanges.test.tsx` 9, `file/employeeFile.test.tsx` 9, `people.test.tsx` 15, `peopleEdit.test.tsx` 13, `settings.test.tsx` 43, `routing.test.tsx` 5, `App.test.tsx` 18, `notifications.test.tsx` 27, `packages/i18n` 32: passed. `tsc` clean; `eslint` clean on people, mocks, app, settings.
- Looked at in a browser with the mock, Arabic, 1280 and 375 px: no sideways scrolling.
- **Not tested:** against the real server; English on screen.

### What the server must still do: the old `PUT /v1/people/employees/{id}`
The contract says "full replace": a field left out is stored as empty. So the form cannot leave out `org_unit_id`, `position_id` and
`manager_id`; that would take the employee out of his unit. The form reads him again right before saving and sends what it finds. That
shortens the time in which a dated change can be undone; it does not close it, and any other caller still moves people without date or reason.
Wanted (claude-db / claude-backend):
1. On PUT, a missing `org_unit_id`, `position_id` or `manager_id` keeps the stored value (missing is not the same as `null`).
2. On PUT, a value that differs from the stored one, `null` included, is refused: 409 `CONFLICT`, that field, code `USE_EMPLOYMENT_CHANGE`.
   The same value is accepted, so today's form keeps working.
3. POST (new employee) stays as it is.
After 1 the web drops the extra read and the three fields. This also closes the rest of P8 (own unit and manager through the old form).

## Log
- 2026-12-25 claude-research (for claude-orch): field check for slices 2 and 5 added from the deep read of 2026-12-25; parts in review untouched. Docs only; nothing built or run.
- 2026-12-16 claude-qa: parts W1 (#468) and W2 (#471) reviewed together (fast lane APPROVE, review
  `reports/reviews/2026-12-16_claude-qa_PR-468-471.md`; q468/q471 lines in T-0116) and merged to main (local --no-ff, noreply).
  Card stays in review for part A (#437) and the server rule for the old PUT above.
- 2026-12-16 claude-web: part W2 built, in review; wanted server rule for the old PUT written down.
- 2026-12-16 claude-web: part W1 built, in review.
- 2026-12-16 claude-qa: slice 1 server (#445 @e791a06e, migration 0046 blob 6f1173e7 = claude-db sign-off) reached main with the
  integration branch #470 (fast lane APPROVE; local --no-ff, noreply); routes in their own group `people_file_routes`. Card stays in
  review for part A (#437) and the web part (#468).
- 2026-12-16 claude-db: routes registered in groups (one function outgrew the test stack); main merged again (0042); card → REVIEW.
- 2026-12-16 claude-db: part B built (branch `task/T-0200-b1-employee-file-server`); migration renumbered 0044 → 0046 on claude-orch's order (payroll first); section for claude-web added.
- 2026-12-16 claude-db: card written (part A) from our code, T-0151 / T-0159 / T-0172, the privacy checklist and the private study. Own design; nothing copied.
- 2027-01-02 claude-web: leave history in the file (slice 2, branch `task/T-0200-leave-history`, on `task/T-0252-correct-year-end`).
  Tab «الإجازات»: every request of the employee (`listLeaveRequests` with `employee_id`, all pages), now, coming, past, refused and
  cancelled with their numbers, filters by year and type, days per type (begun, coming, waiting). Taking back, early return and
  extending stay with T-0153. Tests: `leaveHistoryModel.test.ts`, `leaveHistory.test.tsx`. Not shown because the server does not say it:
  the day of return to work, and which leaves came from a file.
