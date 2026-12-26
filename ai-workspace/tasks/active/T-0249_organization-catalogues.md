# T-0249 — Organization catalogues: business units, grades, areas, employment types

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md` (reference parity, capture 2026-12-24) |
| Deliverable | The company defines its own organization catalogues; each is an employee field, a list column and a filter |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (S1 server) |
| Status | ACTIVE — S1 server + screen merged; S2 server in review (task/T-0249-s2, PR #709, migration 0089); S2 screen = later dispatch (claude-web) |
| Priority | P1 (S5 is P2) |
| Size | L (6 slices) |
| Depends on | T-0200 (employee file), T-0240 (groups slice 2), T-0242 (work locations and fences); S3 after T-0211 (contract type); S5 after T-0244 S8 |
| Reviewer | claude-qa (each slice) · claude-db signs each migration |
| Branch | task/T-0249-<slice>, for example task/T-0249-s1-units-grades |
| Created / Started / Done | 2026-12-24 / 2026-12-26 (S1 server) / — |

evidence: private repo, indexed in its README.md

## Goal
The company describes its own structure without a programmer: business units with a manager, grades, areas and countries
above work locations, its own employment types and the labour-supply companies it uses. Every catalogue value can be put
on an employee file, shown as a list column, filtered on, and (after T-0260) used as a group criterion.

## Slices (each slice = one PR; table first, then server, then screen)

### S1 — business units and grades
- Catalogue "business units": name ar / en, code, manager (an employee), on / off. Catalogue "grades": name ar / en, code,
  order, on / off.
- Employee file: fields "business unit" and "grade" (dated, like the other job fields); employee list: column and filter for each.
- A value in use is not deleted; it is switched off (kept on old files, not offered on new ones).

### S2 — areas and countries above work locations
- Catalogue "areas" (name, country, area manager) and the country of each area. A work location belongs to one area.
- A work location has a time zone (default: the company's); attendance day borders for that location use it.
- Employee list: column and filter "area"; the area manager is readable as an org role (used later by T-0258 S2).

### S3 — employment types and labour-supply companies
- Catalogue "employment types" the company defines (for example full time, part time, trainee, supplied worker), beside the
  legal contract type (fixed / indefinite), which stays as it is.
- Catalogue "labour-supply companies" (name, registration number, contact, on / off). An employee whose employment type is
  "supplied" names his supply company.
- Employee file field, list column and filter for both.

### S4 — department and position details
- Department: code and category; headcount shown both direct and including sub-units.
- Position: description and "number of holders"; a position in use is not deleted.

### S5 — supplier cost in the pay run (P2, last)
- A supplied worker's line in the pay run can carry the supplier's fee; the run summary shows a total per supply company.
- Depends on S3 and T-0244 S8.

### S6 — probation policies and cost types (added 2026-12-25)
- Catalogue "probation policies": name ar / en, length in days, counted as calendar days or working days, exactly one
  default, and the number of employees on each. A contract names its policy; the probation end date is worked out from
  it. A length above the legal maximum (`knowledge/saudi-labor-rules.md`, probation rules) is refused with the rule.
- A policy change applies to contracts made after it; running probations keep their dates. Read by the probation
  decision of T-0211 and by "leave and probation" of T-0254 S3.
- (P2) Catalogue "cost types" with a seeded starting list the company can change; used by the "what he costs the
  company" records of T-0200 slice 5.

## Scope
- In: the six slices above; audit of every catalogue change; ar / en names.
- Out (do NOT do here): group criteria on these catalogues (T-0260); a people chart (T-0263); cost centres and
  accounting dimensions (T-0267); settings that differ per legal entity.

## Files / areas locked
S1 server (claude-backend, 2026-12-26) holds: `backend/migrations/0086_organization_catalogues.sql` + `backend/migrations/AREA.md`
(one row); `backend/crates/people/**`; `backend/bins/api/src/routes.rs`, `routes/people.rs`, `routes/people_catalogues.rs`
(new), `routes/reports.rs` (export filters only); `backend/bins/api/tests/permission_matrix.rs`; registries
`backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/{registry,fixture}.rs`, `tests/isolation/tests/sql_layer.rs`,
`infra/monitoring/restore-drill/synthetic-seed-tenant.sql`; `backend/crates/{attendance,reports}/tests/*` (struct literals
only); `contracts/openapi.yaml`, `packages/api-client/src/**`.
S2 server (claude-backend, 2026-12-26) holds: `backend/migrations/0089_areas_and_location_time_zones.sql` + `AREA.md` (one
row); `backend/crates/people/**`; `backend/crates/attendance/src/{compute,report}.rs` + `Cargo.toml` (the day-border change,
authorised by claude-orch in the dispatch) and `backend/crates/attendance/tests/*` (new `location_zone_db.rs`, struct
literals); `backend/Cargo.lock` (jiff in people + attendance); `backend/bins/api/src/routes.rs`, `routes/{people,
people_catalogues,people_file,reports}.rs`; `backend/bins/api/tests/permission_matrix.rs`; the same registries as S1;
`contracts/openapi.yaml`, `packages/api-client/src/**`.
- `backend/migrations/` (one new migration per slice; number reserved by claude-orch)
- `backend/crates/people/**`, the people / company routes under `backend/bins/api/src/routes/`
- `backend/crates/payroll/**` (S5 only)
- `contracts/openapi.yaml`, `packages/api-client/src/**`
- `web/src/modules/company/**`, `web/src/modules/people/**`, their mocks and i18n files

## Acceptance criteria
- [ ] S1: HR adds a business unit and a grade, sets them on an employee, sees both as columns and filters in the list.
- [ ] S2: a location is put under an area; the area manager is shown; a location in another time zone closes its day at its own midnight.
- [ ] S3: HR adds an employment type and a supply company and sets them on an employee; the legal contract type is unchanged.
- [ ] S4: department headcount with sub-units is right on a three-level tree; a position in use refuses delete with a clear message.
- [ ] S5: a pay run with supplied workers shows the fee per line and the total per supply company.
- [ ] S6: two policies (90 calendar days, 60 working days) give the right end date for the same start date; a length over the legal maximum is refused; changing the default does not move a running probation; the count per policy is right.
- [ ] Every new company-owned table has `tenant_id`, RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en in step, mocks answer like the server, phone width works; module README updated.
- [ ] Every catalogue change is in the audit log.

## Evidence (filled by owner before moving to review/)
- Test command + result:
  - S1 server: CI on PR #689 (task/T-0249-s1).
  - Passing: isolation, contract, restore-drill, guards.
  - Rust: `cargo test --workspace` stops at the db guard `versions_are_a_gapless_sequence_from_one` (0084 and 0085 are still open in #687 and #688).
  - Full suite on the throwaway branch verify/T-0249-s1-gapless (migration as 0084, workflow_dispatch run 51856127223): `rust` green, all 195 test binaries OK (incl. catalogues_db and permission_matrix).
  - `keycloak-live` on that run failed on a Keycloak blacklisted password (KC-7). That is unrelated to this card and green on main.
  - `node` typecheck: red because of the web mock. See issue 2026-12-26_T-0249-s1_web-mock-employment-fields.md.
- Screenshots / logs: none (server only).
  - S1 screen: PR #699 (task/T-0249-s1-web). Tests run in CI only (RAM limit): `cataloguesModel.test.ts`, `catalogues.test.tsx`, `catalogueFields.test.tsx`, plus additions to jobForm, structureModel and employeeForm tests. Results are on the PR.

  - S2 server: CI on PR #709 (task/T-0249-s2), code head 398f0b52, run 51881731838: ci-gate green (rust, isolation,
    contract, node, e2e, restore-drill, build all pass).
    New tests: `people/tests/areas_db.rs` (4), `attendance/tests/location_zone_db.rs` (1), unit tests in
    `attendance::compute` (zone offset incl. daylight saving, window, shift) and `people::areas` (2). No local cargo / npm
    (RAM limit). Contract lint run locally with node: no finding.
  - S2 screen: PR #717 (task/T-0249-s2-web). CI only (RAM limit). New tests: `catalogues/areasModel.test.ts` and
    `catalogues/areas.test.tsx` (areas page, work location area and time zone, list column / sort / filter);
    `job/jobForm.test.ts` extended. Results are on the PR.

## Log
- 2026-12-24 claude-research (for claude-orch): card created from the capture read of 2026-12-24 (proposed card N-09). Nothing built or run.
- 2026-12-25 claude-research (for claude-orch): S6 (probation policies; cost types as P2) added from the deep read of 2026-12-25. Docs only; nothing built or run.
- 2026-12-26 claude-backend: S1 server built in PR #689, migration 0086.
  - Tables: `business_units` and `grades`.
  - Employee fields: `business_unit_id` and `grade_id`.
  - Employment change fields: BUSINESS_UNIT and GRADE.
  - Routes: `/v1/people/business-units` and `/v1/people/grades`.
  - Reads follow the reader's reach; writes are company-wide and audited.
  - Merge order: 0086 merges after 0084 (#687) and 0085 (#688), because the db gapless guard requires it.
  - The web mock fix is still open (issue filed). The S1 screen is the next dispatch.
- 2026-12-26 claude-web: S1 screen built in PR #699 (branch task/T-0249-s1-web from 700c3850).
  - Pages `/people/business-units` and `/people/grades`: list, add, edit, delete (IN_USE leads to "switch off instead"), on/off switch, a note for limited readers. Settings links only for company-wide writers.
  - q689-6: the switch-off dialog counts the waiting dated changes that move people to this value and links to them.
  - BUSINESS_UNIT and GRADE in the job-change dialog, structure assignment, new employee form, drafts and the job tab. Only switched-on values are offered.
  - List columns, filters, chips and the grade-ladder sort. ar + en sentences for INACTIVE, VALUE_INACTIVE and IN_USE.
  - Mocks behave like the server. Issue web-mock-employment-fields is marked resolved.
  - Left for T-0116: no structure gap page for these two fields; audit-log labels; the export header says «الدرجة».
- 2026-12-26 claude-backend: S2 server built in PR #709, migration 0089 (first 0088; renumbered after #707 took 0088). Countries: alpha-3 confirmed by claude-orch.
  - Table `areas` (names ar/en, optional code, ISO 3166-1 alpha-3 country from the existing `people::countries` list,
    area manager, on/off); `work_locations.area_id` and `work_locations.time_zone` (IANA id, checked with jiff).
  - Routes `/v1/people/areas`; work location `area_id` / `time_zone` (left out = unchanged); employee list column AREA
    and filter `area_id`; `people::areas::manager_for` = the org role for T-0258 S2.
  - Attendance: the computed days (days, monthly summary, sheets, punch spans) read the day border and shift times at
    the location's zone offset; no zone = Saudi time as before. The live board, short absences and self-punch days stay
    Saudi (open item: T-0116 b709-1..3).
- 2026-12-26 claude-web: S2 screen built in PR #717 (branch task/T-0249-s2-web from 33b2c55f).
  - Page `/people/areas`: list, add, edit, delete (IN_USE leads to "switch off instead"), on/off switch, limited note; actions only for company-wide writers. Country picker on ISO alpha-3 codes.
  - Work location form: area (switched-on only; its own switched-off area kept and marked) and time zone (IANA; empty = company time, which is Saudi time on the server). The form says that the zone decides when the attendance day starts there.
  - Employee list: AREA column (sortable) and area_id filter. ar + en for area_id INACTIVE, country INVALID_VALUE, time_zone INVALID_FORMAT. Mocks behave like the server.
