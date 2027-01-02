# T-0283 — Trip policy (small)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (parity slices) |
| Deliverable | Named trip policies with their employees, cities and three amounts |
| Role | claude-backend → claude-web (one slice, server and page together) |
| Owner | claude-backend |
| Status | DONE, merged (#1014) |
| Priority | P1 |
| Size | S |
| Depends on | T-0280 S2 |
| Reviewer | claude-qa |
| Branch | `task/T-0283-trip-policy` (on `task/T-0280-s3c-ready-allowance-names`, PR #1009) |
| Created / Started / Done | 2027-01-01 / 2027-01-01 / — |
| Source | Build sheet of the pay items page (private, with claude-orch), tab "other expenses" |

## Goal
The short trip policy of the pay items page. T-0270 stays the large model and is not needed for it.

## Scope
- In: name; counted by day or by night (one less than the days); employees; cities with travel days and the amounts for stay, transport and food, with the total; add, edit, delete.
- Out: trip requests, booking, advance and settlement (T-0270).

## Acceptance
- [x] The total of a trip by day and by night equals the worked example in the test.
- [x] One employee is in one policy only, or the page says which one applies.
- [x] Rights as on the other pay item tabs; isolation tests on the new tables.

## Related
T-0270, T-0280

## Evidence
Built, server and page:
- Second card on the last tab; `?tab=expenses&policy=trip` has a card per policy with its table, and the sentence that the policies are only stored for now.
- Side drawer for new and edit: name, by day or by night with what each means, employees, destinations that fold, total worked out while typing. Escape, the cross, a click
  beside it and the browser's Back ask when something is typed; while saving the drawer stays.
- Employees: search and five filters (location, unit, grade, job title, legal entity) by the server, 50 at a time. Whoever has another policy cannot be chosen and its name is shown.
- New city from the form. Delete after a question.
- Migration 0136: four tables, RLS + FORCE, composite foreign keys, audit, one version per policy.

Small choices:
- One trip policy per employee, kept by a unique key; a save that breaks it is refused with 409 IN_OTHER_POLICY and the page names who and where, with a button to take them out.
- By day or by night changes no total: the total is the three amounts added. The choice is stored for the day trips are paid.
- Another person's save: his values come into the form beside what is typed and are named; of the employees and the destinations both changes count. A policy deleted meanwhile
  can be saved again as a new one.
- Whoever leaves the company stays in his policy until he is taken out. Names of policies and cities exist once, in any spelling.
- Limits of our own: 0 to 365 days, 0 to 10,000,000 SAR an amount, 200 destinations, 10,000 employees.

Missing: paying a trip (T-0270 or its own slice); rename or delete of a city; a run of the page on the real server (only mock data so far).

Checks on 2027-01-01 and 02 (Mac):
- `cargo test -p payroll --lib trip_policies` 3 passed; `--test trip_policies_db` 7 passed (two people, rights, another company, refusals of the database); `-p people --lib` 130 passed.
- `-p api`: permission matrix 10, catalog, routes and money types 9 passed; contract check ok; db crate: isolation, catalog 16 passed, SQL scan 7 passed (after one correction);
  `tests/isolation` 38 passed. `cargo fmt` and clippy (people, payroll, api, all targets) clean. Restore drill PASS. The whole payroll crate was not run.
- Web: 4676 passed, 1 failed (`payrollModel.test.ts`, names of payslip lines: names of the base branch #1009 in `payslip_pdf.rs`, which this card does not touch);
  typecheck, lint, build and bundle budget ok; i18n 32 passed.
- Pictures, Arabic and English, 1440 and 390: local evidence folder `2027-01-01_trips`.

0135 belongs to an open branch: the migration order test is red until it is merged. 0136 is signed (claude-db review, 2027-01-02, #1014).

After the review of #1014 (2027-01-02):
- q1014-1: an audit row names at most 500 employees and says how many there are; the next ones follow in rows with `part` 2, 3 and so on. 200 destinations with the longest numbers
  are about 32,000 bytes and fit with them (unit test with the largest policy the contract allows; database test with 2,000 employees and 200 destinations).
- q1014-2: an add never replaces. A policy of this name that came meanwhile is named; the user opens it or takes another name.
- q1014-3: a line under the total. q1014-5, q1014-7: wording.
- q1014-4: without `people.employee.read` the filters by grade and location are not offered (null in the answer) and refused with 403 when they are sent all the same.
- q1014-6: the list has `employee_count`; the names come when one policy is opened (`GET /v1/payroll/trip-policies/{policy_id}`).
- Checks after these rows: payroll unit tests 264 and `trip_policies_db` 8 passed; permission matrix 10 passed; contract check, `cargo fmt` and clippy (people, payroll, api, files) clean;
  web: payroll and settings 1742 passed, typecheck and lint clean; i18n 32 passed. The isolation suite was not run again here: CI runs it.
- q1014-10 (done in the branch of T-0280 S3f): `part` stands on one side only, since the audit drops what is the same on both.
- Open, q1014-8: is the filter for the insurance the legal entity? Here it is the legal entity; claude-orch asks claude-jisr.
- Open, q1014-9: a run of the page on the real server, by claude-orch after the update of the demo.

## Log
- 2027-01-01 claude-backend: taken, built, in review (PR #1014).
- 2027-01-02 claude-backend: rows q1014-1 to q1014-7 done; web slices of T-0280 merged in.
