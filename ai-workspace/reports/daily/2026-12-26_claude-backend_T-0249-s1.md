# Daily report — claude-backend — 2026-12-26 — T-0249 S1 (server)

## Goal
Build the company's own business units and grades: the table, the server, the contract and the tests. The screen comes in a later dispatch.

## Done
- PR #689 on branch `task/T-0249-s1`, migration **0086**. 0084 and 0085 are taken by open branches.
- **Migration**: tenant tables `business_units` and `grades`.
  - Both tables: RLS ENABLE + FORCE, composite FKs, column grants.
  - `employees` gets `business_unit_id` and `grade_id`.
  - `employment_changes` gets the fields BUSINESS_UNIT and GRADE (at most 6 fields per change).
- **Modules** `people::business_units` and `people::grades`. Nothing in them is a hard-coded list; each company sets its own values.
  - Reading needs `people.employee.read` at any scope. The manager and the head counts show only people within the reader's reach (`limited`).
  - Writing needs `people.employee.write` for the whole company, and every change is audited.
  - A value that is switched off is refused for new files (400 INACTIVE) and for new changes (409 VALUE_INACTIVE). A waiting change that uses it fails with VALUE_INACTIVE.
  - Deleting a value that is in use gives 409 IN_USE.
- **Where the fields appear**: the employee file and list (columns BUSINESS_UNIT and GRADE, filters, sort; grades sort by their ladder), the export, drafts and dated changes.
- **Contract and client**:
  - Contract updated.
  - Client regenerated with the repo's own generator: node, plus openapi-typescript 7.13.0 taken from another worktree. npm was not run.
- **Tests and registries**:
  - DB tests: `catalogues_db.rs`, 5 tests covering the flow, switch-off, codes and manager, the narrow reader, and another tenant.
  - 8 rows in the permission matrix.
  - The db TENANT_TABLES list and the isolation registry (2 tables, 5 FK probes).
  - The restore-drill seed, the AREA row and the README.
- **CI fixes**: rustfmt, one sqlx query rewritten as a literal (static scan I-SQL-6), Debug added for the unit tests. Docker "toomanyrequests" failures were rerun.

- CI status on PR #689:
  - Green: isolation, contract, restore-drill and the guards.
  - `rust`: stops only at the db gapless guard (0084 and 0085 are still open in #687 and #688).
  - Full rust suite with the migration renumbered to 0084 (verify/T-0249-s1-gapless, run 51856127223): green, 195 test binaries.
  - `node`: red because of the web mock (issue below).

## Issues raised
- `reports/issues/2026-12-26_T-0249-s1_web-mock-employment-fields.md`, for claude-web.
  - `web/src/mocks/jobChangeHandlers.ts` has maps keyed by EmploymentField, and they now lack the two new fields.
  - This breaks the `node` typecheck and the deploy-staging `build`. The fix is about 4 lines, outside my zone.

## HANDOFF
- Next:
  1. Fix the web mock (claude-web, or orch authorises me).
  2. Get ci-gate green.
  3. claude-db signs off 0086. sha256 with `--` comments and blank lines stripped: `fe291881cbe9ba0219134a5273a28ca210c4656d64c54af3817b02baaff9ba17`.
  4. One review round.
  5. claude-orch merges.
- What the S1 screen needs:
  - Admin pages for units and grades, using the list, create, update and delete routes.
  - A switch for on and off.
  - The IN_USE message.
  - Two fields in the change dialog and the structure assignment.
  - The list columns BUSINESS_UNIT and GRADE with ar/en labels, and the filters `business_unit_id` and `grade_id`.
  - Sentences for the failure VALUE_INACTIVE and the 400 INACTIVE.
  - Mocks that answer like the server.
- Merge order: 0086 may merge before 0084 or 0085. Check whether the migration runner accepts an out-of-order number.
