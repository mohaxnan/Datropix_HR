# T-0239 — Employee list parity (server): states, filters, sort, count cards, saved views, export

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · employee list (reference parity; source: the private reference notes, see PRIVATE-REPO.md) |
| Deliverable | Slice 1 (server): derived employment states, list columns / filters / sort / paging, count cards, saved views (0070), Excel export of the current view |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (slice 1 server, PR #581 merged 6aa56478, 2026-12-21) |
| Priority | P1 |
| Depends on | T-0172 groups (0068, merged), T-0238 custom fields (0069, merged), T-0210 employee Excel export (merged) |
| Reviewer | claude-qa; claude-db signs migration 0070 |
| Branch | `task/T-0239-employee-list` (worktree `.claude/worktrees/t0239`) |
| Rows closed | (claude-orch names the roadmap row of the employee list) |
| Created / Started | 2026-12-20 / 2026-12-20 (paused 2026-12-20, resumed 2026-12-21) |

## Files / areas locked
- `backend/crates/people/src/{employee_list.rs (new), employee_views.rs (new), employees.rs, home.rs, lib.rs}`,
  `backend/crates/people/tests/employee_list_db.rs` (new)
- `backend/crates/reports/src/employee_list.rs` (the column registry moves to `people::employee_list`)
- `backend/bins/api/src/{routes.rs, openapi.rs}`, `backend/bins/api/src/routes/{people.rs, people_views.rs (new), reports.rs}`,
  `backend/bins/api/tests/permission_matrix.rs` (rows of the new endpoints)
- `backend/migrations/0070_employee_list_views.sql` (new; number given by claude-orch) + `backend/migrations/AREA.md`
- registries of a new tenant table: `backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/registry.rs`,
  `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (claude-db / claude-devops sign-off with 0070)
- `contracts/openapi.yaml`, `packages/api-client/src/**` (generated)

## Goal (one line)
The employee list answers what an HR person asks of it: who is new, on probation, under notice or terminated, whose
documents expire, who never signed in; any columns in any order, sorted, filtered (incl. groups and the company's own
fields), counted in cards, kept as named views, and downloaded as exactly what the screen shows.

## What we learned (in our own words, no wording copied)
- The list shows count cards above the table (all / active / new / probation / notice / terminated / documents due /
  never signed in); a card is a quick filter.
- Columns are chosen per person and kept; filters include status, unit, position, manager, location, nationality,
  contract type and end, hire dates, document expiry, payment details, user account, groups and custom fields.
- A person can save the current columns + filters + sort under a name, and share it with the company.
- The download holds the current view.

## Our design (slice 1)
- ONE registry `people::employee_list`: `EmployeeColumn` (code, Arabic header, width, needed right, cell value),
  `EmploymentState`, the filter enums and `EmployeeListParams` (= the query parameters = what a view stores). The screen,
  the counts, the views and the Excel file read this one registry; adding a column = one line + one match arm.
- States are DERIVED on every read (Saudi today), never stored: ACTIVE (at work: status ACTIVE, or the last working day
  not yet passed), NEW (at work, hired in the last 30 days), PROBATION (at work, the latest contract's probation end is
  today or later), NOTICE (the last working day is set and not yet passed = resignation / termination pending),
  TERMINATED (not at work). Several may hold at once (ACTIVE + NEW + PROBATION).
- ONE filter SQL (`employees::filtered!`) shared by the list, the counts and the file, so they never disagree.
- Reach: `people.employee.read` at ANY scope; a reader of some employees (`insights::scope_of`) gets and counts only
  those (`limited: true`). No assumption about managers: the reach is the reader's own grants.
- Columns beyond the list need their right (403, never an empty column): MOBILE / PERSONAL_EMAIL / BIRTH_DATE need
  `people.personal.read`; ID_NUMBER / PASSPORT_NUMBER / LEAVING_REASON need `people.employee.read` for the whole
  company. A page or file that shows them writes one audit row (codes + row count, never a value). No pay and no IBAN
  column exists (salaries stay with payroll rights; see "Not in slice 1").
- Sort: `sort` (a sortable column code) + `descending`; the default (employee code) keeps the keyset cursor; any other
  sort pages with an opaque offset cursor bound to that sort (a cursor of another sort = 400).
- Saved views (`employee_list_views`, 0070): per membership, RLS + FORCE like every tenant table, private unless
  `shared` (sharing needs `people.employee.write` for the whole company); another person's private view = 404, another
  person's shared view = read-only (403 on change); `?expected_version=` on change (409 STALE_VERSION); never stores
  the search text `q` (may be a name or an ID number). A view is applied through the list with the reader's own reach.
- Export = the existing T-0210 Excel path (`reports::employee_list::export`, `rust_xlsxwriter` through `reports::xlsx`),
  same filters, same columns registry, same rights.

## Decisions
- D1 LEFT is named TERMINATED and ACTIVE is a state too (Owner/orch brief 2026-12-21: new, probation, notice,
  terminated, plus active).
- D2 "Never signed in" = no user linked to the employee (a user is linked only after a first sign-in).
- D3 Non-default sort pages by offset (cursor carries sort + offset): a keyset over nullable, mixed-type columns
  would cost more than it gives for a list of at most a few thousand people.

- D4 (orch, after web T-0243): Excel headers use the screen's words (تاريخ المباشرة, مكان العمل, الكيان); a refused
  column is named in the 403 (`columns.<CODE>` NOT_ALLOWED); the export `columns` doc lists every code.
- D5 The list's `birth_date` has the employee file's shape (RecordedDate), so the web can read a file into the summary type.

## NOT in slice 1 (stated, not forgotten)
- A salary column (needs payroll read rights per row; decide with claude-orch which right and whether to decrypt nothing).
- Bank verification state (no such data), last sign-in time (identity holds it; only "linked or not" here).
- Web screens (claude-web): cards, column picker, filter panel, views menu, download of the current view.

## Acceptance
- [x] States from dates: new / probation / notice / terminated / active, incl. edges (hired today, day 30 vs 31,
      probation ends today, last day today vs yesterday, inactive without a last day).
- [x] Every new filter finds exactly its people; counts equal the list for each quick filter.
- [x] A reader of one unit sees and counts only his people (`limited`).
- [x] Personal / identity columns refused without their right (403) and audited when shown.
- [x] Sort by a column both ways with paging; a cursor of another sort is refused.
- [x] Saved views: private views invisible to others, another company's view = 404, shared views read-only to others,
      sharing needs the company-wide write right, stale version = 409, `filters.q` refused.
- [x] Isolation suite row + FK probe for `employee_list_views`; db TENANT_TABLES row.

## Evidence
- 2026-12-21 claude-backend, PR #581, code head `4362e17956f3f73876a95af24d3105bb329bbef7`: CI ALL GREEN (run 50722658299:
  rust incl. `employee_list_db.rs` 8/8, permission matrix, db isolation + sql_text_scan; isolation suite; contract drift;
  node typecheck; e2e; restore drill; ci-gate; build run 50722658341).
- Migration 0070 signed by claude-db on #581, hash `f4591af25f9aae67` (comments stripped); the SQL is unchanged since.
- Fixed on the way (CI): `Audited:` comments for test SQL; web TS2322 (list `birth_date` now RecordedDate, D5); a test
  expectation (the colleague's own private view stays).
- Local: fmt + clippy -D warnings on people / reports / api / db green; contract check OK; people pure unit tests pass.
- 2026-12-21 claude-qa: **APPROVE** (one round, no blocking finding) — review `reports/reviews/2026-12-21_0725_claude-qa_T-0239.md`.
  Branch updated with origin/main (docs only) at `9adc38d2`; ci-gate green (run 50727155391); 0070 hash re-checked
  `f4591af25f9aae67`. Merged as `6aa56478` (merge commit). Non-blocking q581-1…q581-5 → T-0116.
