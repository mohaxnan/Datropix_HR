# people — core HR (layer 2, T-0117)

Employees, org units (tree), positions, identity documents, contracts and the employment history of
ONE tenant. Tables: migration `0015_people_core.sql`. API: `/v1/people/*` (`bins/api/src/routes/people.rs`,
contract block in `contracts/openapi.yaml`).

## Rules
- Every service opens the caller's tenant transaction and checks `people.employee.read` or
  `people.employee.write` FIRST (access crate); every mutation writes an audit event in the same transaction.
- National ID, iqama, passport, IBAN and document numbers are stored only as ciphertext + blind index
  (`secrets::Keyring`, ADR-0013). The row id is part of the encryption binding, so inserts write the row
  first and the sealed columns next, in the same transaction. Audit values and history never contain
  them (only `identity_fields_changed` / `number_changed`).
- Search by a 10-digit number matches national ID / iqama exactly (blind index); names and codes by ILIKE.
- `entities::entity_histories` tells which legal entity employed somebody on a day, from the TRANSFER events. A move is effective on the day
  it is entered; there is no way to give another date, and a row changed without its event is not seen (T-0149).
- `employees::update` and `deactivate` call the port `service_dates::ServiceDates` in their transaction when a hire date or an end of service
  changes; the api passes the implementation of `attendance`. The same port hears of the days of a person that are read in another time
  zone now (q709-3): every day (`service_dates::every_day`) for `work_locations::update` with another `time_zone` (each person at the
  location); the days from the effective date (`service_dates::days_from`, q722-2) for an employment change of WORK_LOCATION to a location
  of another zone (`employment_changes::create`, `structure::assign`, and the job
  `apply_due` / `ApplyHandler { follows }`, wired in the worker).
- Employees and contracts are never deleted (deactivate = `INACTIVE` + `end_date` + TERMINATION event).
  Org units / positions / documents are deleted only when unused (409 `IN_USE`).
- **Org units, their heads and positions** belong to the whole company: reading needs `people.employee.read` and
  changing needs `people.employee.write` with a company-wide grant (`Caller::require`); a narrower grant gets 403 (T-0183).
  `GET /v1/people/org-units?legal_entity_id=` keeps the units where the entity has employees (also former ones) and
  the units above them (T-0191).
- **Head of a unit** (`heads`, T-0171): `PUT /v1/people/org-units/{id}/head` sets or clears him, audited. He can
  approve when he is ACTIVE with an active user; a recorded leaving date makes him INACTIVE at once. The approval step
  «department head» goes to the nearest such head from the employee's unit up, never to the requester or the subject;
  a loop in the tree ends the search. Nobody found = the step's own rule (HR admin or skip), always with a history
  line `no_department_head`. `GET /v1/people/org-units/without-head` lists the units that need one.
- **Other heads** (T-0236 slice 3): «main department head» = only the head of the TOP unit of the employee's tree;
  «branch manager» = only the manager of his work location, set by `PUT /v1/people/work-locations/{id}/head` with
  `expected_version` (409 STALE_VERSION; `work_locations.version` moves on every change; migration 0067). Same
  rules (can approve, never a party); nobody = the step's own rule with history line `no_actor`. One lookup per kind:
  `heads::CANDIDATES`. Regions, business units and groups do not exist as entities yet (card T-0236).
- Probation at most 180 days (Labor Law Art. 53). Money = integer halalas. Hijri dates kept as written.
- `demo::seed_tenant` = SYNTHETIC local demo data only (40 employees), used by `scripts/demo-up.sh`
  through the api's `demo-seed-people` bin (refuses unless `APP_ENV=local`).

## Employee file (T-0200)
- `contact` (work e-mail, phone), `qualifications`, `work_locations`: ordinary file rights (`people.employee.*`).
- `home`, `emergency`, `dependants`: only with `people.personal.read` / `.write`. Every opening and change is audited on
  the employee with the part and the field names, never a value (`personal.rs`). Values are sealed per row
  (`crypto::SealedText`, no blind index: nobody searches by them).
- `payroll_details` (T-0244 S8, T-0116 s788-1 / q788-1): where the salary goes and the GOSI facts. Every read shows the IBAN,
  payroll card and foreign account MASKED (last 4); `reveal` shows one whole with `people.payroll_details.reveal` (HR admin
  by default) + `people.employee.read`, audited as `people.employee.payroll_details.reveal` (field, never the value). An omitted
  sealed number on PUT is kept while the destination stays its own. The GOSI wage is stored per part (basic, housing,
  commission) with their total; a row with only the total leaves the Mudad +20 % band unchecked. The bank file reads the
  whole numbers server side (`payroll::bank_details`). The employee record, its drafts and the pre-hire review show the IBAN
  masked too (s818-1); the masked value sent back unchanged keeps the stored IBAN (echo keep). The new hire's own form shows his own.
  The facts at GOSI (T-0291, 0153): registered or not, his number there (sealed, masked, revealed like the others), since when,
  and for a Saudi ACTIVE or PENSIONER. Left out on PUT = kept, null = cleared. Each change, also of `gosi_prior_periods`, needs
  a reason; values and reason are in the audit log, of the number only whether there is one. `update_marking` tells payroll
  through the port `OpenPayRuns` when a fact changes that the shares follow from; people itself knows no payroll table.
  Registered and case hold from `gosi_applies_from` (0161, null = every open month); the facts of the other months are kept in
  `gosi_earlier` (`src/insurance_dates.rs`) and read as `gosi_timeline`. A payroll list reads the masked identity number alone through
  `payroll::masked_id_numbers`. Facts that begin later are kept or dropped only when the
  save says so (409 LATER_FACTS). A save that reaches locked months names them (`gosi_locked_months`). Another nationality clears the case of every month, and the written reason with it.
- `identity_numbers` (T-0116 q818-1): the national ID, iqama and passport numbers and every identity document number are MASKED
  (last 4) on every read: employee record, create / update answers, drafts, pre-hire review, the list and its file, the person
  summary PDF, the documents. `reveal` / `reveal_document` show one whole with the same right as the account numbers
  (`people.payroll_details.reveal` + `people.employee.read`), audited as `people.employee.identity_number.reveal`. Every write
  keeps the stored number when its mask comes back unchanged (`payroll_details::unmask`, before the format check). Search and
  duplicate checks run on the blind index of the whole number. The new hire's own form keeps his own numbers whole.
- `papers` (T-0208): the paper of a decision. A move: owner type `employment_change_paper`. A change of pay or contract: its line in
  the history, `employment_event_paper` (`Contract.history_event_id` names the line a save wrote). `people.employee.read` opens,
  `people.employee.write` adds and removes, never on one's own record; closed with a CANCELLED or FAILED move.
- `employment_changes`: unit, position, manager, work location, business unit, grade from a date with a reason. Up to today → at once; ahead →
  waits for the hourly job `people.employment_changes.apply` (worker). The same checks run on entry and on the day.
  Lock order: the company's reporting-line lock (manager changes only), the employee row, the change row.
  Calculated pay and attendance do not move; nobody is notified.
- `PUT /employees/{id}` never writes unit, position, manager, work location, business unit or grade: left out or the same = kept, another value (null too) =
  409 `USE_EMPLOYMENT_CHANGE` (T-0220). Its only history line is another legal entity, without a reason.
- A change answers with the names of the old and new values; whoever enters one without `people.employee.read` gets null. Names are
  neither stored in `applied_changes` nor audited.

- `overview`: what the people tables say on the first page of a file (T-0210; composed by `today::person`). It tells only WHETHER a number,
  IBAN or private value is there. A new required field of the file = a new `FileGap`.

- `drafts` (T-0210, migration 0053): half-entered people, sealed as one JSON, deleted 30 days after the last save. Never read that table elsewhere.
  A new field of `EmployeeInput` also belongs in `EmployeeDraftData`.

## Housing switched off (`housing_item`, T-0280 S3q, migration 0162)
- The company may switch housing off in the pay items (`payroll::pay_items`) while nobody has it in a contract that counts: it did not end, and the person did
  not leave. Planned changes count. From then on every write of a housing amount is refused, 409 `housing_allowance: ITEM_OFF`: `contracts::insert_with`,
  `contracts::update`, the insert of `pay_changes`. A new writer of a contract asks `refuse_when_off` too; a trigger of 0162 asks the same again.
- Lock `housing_item:<tenant>`: shared for who writes housing, alone for who switches it. A contract is written with its person held, so the switch takes the
  open payroll runs first and this lock last. Nobody takes a run or the allowance codes after it.

## The pay of a contract on a day (`pay_changes`, T-0278 S0, migration 0125)
- `contracts` holds the pay of the contract's FIRST day. A change from a date is a row of `contract_pay_changes` (insert-only, with
  its reason). The pay on a day = the latest row that started by then; on the same date the later row (`change_no`) wins.
- **Never read `basic_salary`, `housing_allowance` or `other_allowances` of `contracts` directly**: use the macros `join_pay_on!`,
  `pay_columns!`, `pay_total!` with the day you mean, also from another module's port.
- One contract stays one contract, so its type, dates, probation, renewals, reviews and end-of-service dates do not notice a raise.
- `Contract` shows the pay of today and `pay_is_dated`. `PUT` of such a contract keeps the pay when the amounts come back
  unchanged; other amounts are 409 `PAY_CHANGED_FROM_DATE`. A renewal starts with the pay of the last day of the old contract.
- **The amount on a day is the last one entered for a date on or before it, in the order of the dates; on the same date the later
  entry wins.** A row holds all three amounts, so a change for an EARLIER date is carried on by new rows to the later dates where the
  amount was not entered (`carried`). Entered = a row whose history line has the row's own date and names the field; a carried row
  points to the line of the earlier change. Never decide it by equal amounts (b970-2). A renewal keeps its own pay.
- `ended_allowances` of a row = the recurring allowances the change took away, each with the last day of its own (or null): given back
  from the same date, the allowance ends there again (`LaterPay::taken_away`, migration 0126, q970-14).
- A history line names the later dates it moved as `later:<date>:<field>`.
- **Telling people** (src/pay_change_notices.rs, T-0280 S7): `POST …/events/{event_id}/notify` with up to 50 employees, after the paper is added. The notice
  SALARY_CHANGED is in the app only, once per person and change, without amount, reason or paper; the paper opens with the reader's own rights, and the
  answer says who has them (`opens_paper`). Nobody tells of his own pay.
- Nothing after the last day of the contract or of the person is paid or printed (letters, payroll): ending a contract before a
  recorded change needs no other step, and the history says CONTRACT_CHANGE (q970-1, q970-4).
- The history shows recurring allowances (`allowance:<code>`) only with `payroll.run.read` (q970-5).
- Lock order: the employee row, then his contracts. The rows are written by `payroll::salary` only (it also knows the closed months).

## Where the employees stand today (`placements`, T-0283)
`placements::placements(tx, also)`: every active employee, and those of `also` who left, with legal entity, unit, work location, position and grade, for lists
another module filters. No right is asked here: the caller has asked its own.

## Organization catalogues (T-0249, migration 0086)
- `business_units` (names ar / en, optional code unique in the company, optional manager = an ACTIVE employee when set, on / off)
  and `grades` (names ar / en, optional code, `sort_order` 1–999 = the company's own ladder, ties allowed, on / off).
  Company data, no fixed list. `/v1/people/business-units`, `/v1/people/grades` (list, create, replace, delete).
- An employee's business unit and grade are dated job fields: given on creation (`EmployeeInput`, drafts too), then moved
  only by an employment change (fields BUSINESS_UNIT → TRANSFER line, GRADE → POSITION_CHANGE line; also the structure
  overview's assign). Employee list: columns `BUSINESS_UNIT`, `GRADE` (sorted by the ladder), filters `business_unit_id`,
  `grade_id` (list, counts, Excel file, saved views).
- Switched off = kept on the files that have it, refused for new ones (new file 400 INACTIVE; a change 409 VALUE_INACTIVE;
  a waiting change FAILED VALUE_INACTIVE on its day). In use (an employee or any change names it) = never deleted, 409 IN_USE.
- Rights: read with `people.employee.read` at any scope (names are configuration the list filters need); the manager is
  shown and the people are counted only within the reader's reach (`limited`). Changed with `people.employee.write` for the
  whole company. Every change is audited (`people.business_unit.*`, `people.grade.*`). Not here: group criteria on these
  catalogues (T-0260); employment types, supply companies (T-0249 S3).
- `areas` (T-0249 S2, migration 0089): names ar / en, optional code, `country` (ISO 3166-1 alpha-3, only a code of
  `countries`, the same list as nationality), optional area manager, on / off. `/v1/people/areas` (list, create, replace,
  delete). A work location belongs to at most one area (`WorkLocationInput.area_id`; left out = unchanged); an employee is
  in the area of his work location (no own field, no dated change). Switched off = a location keeps it, a location moved
  to it is refused (400 `area_id` INACTIVE); in use by a location = 409 IN_USE. Employee list: column `AREA`, filter
  `area_id` (list, counts, Excel file, saved views). Same rights and audit as above (`people.area.*`).
- `places` (T-0254 S4, read only): `work_places(tx, employees)` = work location + its area per employee; `known_areas`,
  `known_org_units` (ids of this company); read by the holidays of chosen places in `leave`.
- `areas::manager_for(tx, employee)` = the org role «manager of his area» (for T-0258 S2): the manager as recorded, or
  none; the caller decides what a role that resolves to nobody or to the employee does.
- A work location's `time_zone` (IANA id, checked against `jiff`'s bundled database; null = the company's, which
  attendance still reads as Saudi time, as before): attendance reads the day border and shift times of the people who
  work there in it (`work_locations::time_zones`, read by
  `attendance::zones`). Every local date of attendance follows it (days, monthly summary, sheets, punch spans, the live
  board, short absences, corrections, self check-in, sheet differences). A zone the bundled database no longer knows is read
  as Saudi time with a warning in the log.

## Employee groups (T-0172, migration 0068)
- `groups`: a named group, DYNAMIC (include rule sets OR-ed, each an AND of conditions; exclude rule sets) or STATIC (a named
  list). Conditions (`groups::rules`): legal entity, org unit and below, work location, position, direct manager, contract type,
  months of service, probation. Never nationality, sex, salary or health (counsel first). Exclusion always wins: an exclude set
  or a person left out by name beats every inclusion. An empty group has nobody.
- ONE resolver (`groups::resolve`): membership is computed on read from today's ACTIVE employees, never stored, so a joiner or
  a move enters or leaves by himself. The approvals port `OrgDirectory::group_members` calls it (request-type audience
  `group_ids`).
- ONE registry of uses (`groups::uses`): a new use = a `GroupUseKind` value + one block in `uses_of`, and the module that stores
  the setting locks the group while saving (`OrgDirectory::lock_groups` → `groups::lock_shared`). A group in use is not deleted
  (409 `id` IN_USE). Every change names `expected_version` (409 STALE_VERSION). Audited `people.group.*` (ids and codes only).
- Rights: definitions need `people.employee.read` / `.write` for the whole company; members and the live preview need
  `people.employee.read` at any scope and list only the people the caller may read (`limited`).
- T-0240 (migration 0071): one main manager (`manager_employee_id`) plus up to ten extra managers (`employee_group_managers`),
  stored only (no approver assumed). Two more conditions: UNDER_EMPLOYEE (anyone above the person in the reporting line, any
  depth, cycle-safe walk in `resolve::managers_above`) and CUSTOM_FIELD (a choice field of `custom_fields`, any of the named
  choices). The resolver reads the reporting line and the choice values only when a condition needs them (`resolve::Needs`).
  A PERSONAL field follows `people.personal.read`: without it 403 on save / preview / members and a null `member_count`.
  Not here (no source data yet): outsourcing company, payroll group; role scope "managed groups" is its own card.

## Contract end and probation end (T-0211 S1, migration 0094)
- `probation`: the end of probation in calendar days (day N = start + N - 1), moved only by the days of R-PR-09 (Eid
  al-Fitr, Eid al-Adha, National Day, Founding Day, sick leave; a sick day on a holiday moves it once). The days come
  through the port `ProbationCalendar` (implemented by `leave::probation::LeaveProbationDays`, wired in the api).
- `contract_reviews`: ONE list of the decisions due (latest contract of every ACTIVE employee): probation ends 30 days
  ahead (D2), contract ends 90 days ahead (D1), and every late row of either until decided (D5); late rows on top with the
  legal effect (R-PR-10, R-CT-04 / 05 / 06) and the "may become open-ended" mark (R-CT-06, never for a non-Saudi). The
  opinion heard (replaceable until the decision), then one decision with a reason: CONFIRM / EXTEND (only into the next
  period the contract names, `probation_periods`, total <= 180: R-PR-08, D6) / END (only during probation) / RENEW (next
  contract from the day after, same pay unless given, no probation, `renewal_no` + `first_term_start_date`, hire date
  untouched: R-CT-08, R-PR-12) / NOT_RENEW. Every decision writes an employment history line: its paper is an
  `employment_event_paper` file. END / NOT_RENEW: the api opens the exit case (T-0152) first and records its id.
- Nothing is decided or renewed by the system. Rights: list `people.employee.read`; opinion, decision and end terms
  `people.employee.write`, never on one's own record. Reason and note are never logged or audited.

## Many employee files from one Excel file (T-0151 S1, no migration)
`file_update` (`/v1/people/employees/file-update/export | check | commit | rejected`): HR exports the employees of the
list (same filters, `lacking_only` = only files that lack a value in a chosen column), fills the file and sends it back.
- One set of rules: a row is saved by the writers of the single-employee endpoints (`contact`, `employees`, `home`,
  `emergency`, `payroll_details`, their `_in` variants on the open transaction), each row in a savepoint. The check runs
  the same writes and rolls them back, so the preview is what a commit does. A commit is one transaction and one audit
  row for the file (columns, counts, ids), beside each employee's own audit rows.
- Empty cell = keep; a cell with exactly `-` clears; a masked number left as exported keeps the stored one.
- Columns (`columns.rs`, 21): work e-mail / phone / extension, mobile, personal e-mail, the national address, the first
  emergency contact, IBAN, the way of paying and its numbers. A column is exported only with its read right and saved
  only with the write right of its endpoint (NOT_ALLOWED per row otherwise). Account numbers are always masked in the
  file and in the preview; a change of where the salary goes is marked `sensitive`.
- Each row carries a stamp (keyed MAC over the values its export covered, `current.rs`). A row that asks for a change
  while those values are no longer the stored ones is OUTDATED; a row that asks for what is stored is UNCHANGED.
  The employees of the filled rows are locked (by id order) before their values are read, so a save made on the
  screen while a file is saved is never written over (review of PR #890, B1).
- An employee number that is unknown or outside the caller's reach gives the same code (NOT_FOUND); twice in the file
  is REPEATED_IN_FILE. The file gate, size and row limits are those of the roster file (`files::workbook`, 1000 rows).
- No value of a file reaches a log, an error text or an audit row. People writes no payroll table: a run keeps the
  figures it calculated (test with a LOCKED run).

## Tests
`tests/file_update_db.rs` (T-0151 S1): export to commit and the rejected file, empty = keep and the clear mark, a row
changed after its export, rights per column and reach per row, another company, the way of paying beside a LOCKED run,
all or nothing, the lacking switch and the list filters. API: `bins/api/tests/file_update_api.rs`.
`tests/groups_db.rs` (T-0172): rules with why, joiner and move, exclusion wins, static list, another company's ids and groups,
stale version, the request-type audience by group, delete refused while used, a reader with a limited reach.
T-0240 in the same file: extra managers checked and read back, UNDER_EMPLOYEE at every level and with a circle in old data,
choice-field groups and the personal right. API: `bins/api/tests/people_groups_api.rs`.
`tests/catalogues_db.rs` (T-0249 S1): defined, moved onto files, list column / filter / ladder sort, switched off not deleted,
a waiting change failing on its day, unique codes, the manager rule, a narrow reader's reach, another company.
`tests/contract_reviews_db.rs` (T-0211 S1): the list order and window, moved days, the opinion, each decision kind, the
renewal continuing the service, another company.
`tests/drafts_db.rs`: counted nowhere, finished all or nothing, ended, rights, another company.
`tests/people_db.rs` (real PostgreSQL + test keyring): lifecycle, encryption at rest, search, history,
contracts, documents expiry, cross-tenant 404, permissions, demo seed + paging.
`tests/employee_file_db.rs` (T-0200): private data at rest and in the audit log, the separate right, another
company, dated changes (at once, ahead, twice, cancelled, failed), archived locations.
`tests/department_head_db.rs`: the head step through the real approvals engine, head validation, audit, isolation.
The api's `tests/permission_matrix.rs` covers every `/v1/people/*` operation × default role.
