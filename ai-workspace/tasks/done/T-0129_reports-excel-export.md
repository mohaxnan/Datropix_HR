# T-0129 — Reports & analytics: 8 reports as JSON + Excel (.xlsx) export

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (shadow mode), scope "Reports & analytics" |
| Deliverable | `/v1/reports/*` (catalog + 8 reports, each JSON + .xlsx), new layer-4 crate `reports`, migration 0027 (permission catalog) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0117 people, T-0118 leave, T-0120 attendance, T-0121 payroll, T-0122 eos/loans, T-0124 discipline (all merged) |
| Reviewer | claude-qa (FAST LANE, one round); claude-db sign-off on migration 0027 |
| Branch | task/T-0129-reports-export |
| Created / Started / Done | 2026-12-12 / 2026-12-12 / — |

## Goal
HR and managers get the standard HR reports for the people in their scope, on screen (JSON) and as a real Excel
workbook (Arabic headers, right-to-left, number/date cells), every export audited.

## Scope
- In: headcount (department, position, nationality group, gender, legal entity, monthly hires/leavers, Saudi share as a
  plain count/percentage), attendance summary (late, absent, hours per employee), leave (balances + days taken),
  payroll summary per run (components, GOSI, net, by department), expiring documents + contract/probation ends,
  EOS liability per employee on a date (reuses the eos calculation), outstanding loans, discipline summary.
  Filters: date range / as-of, legal entity, department (org unit incl. sub-units). Report catalog for the menu.
- Out: scheduled/e-mailed reports, charts, custom report builder, PDF export, Nitaqat calculation (no legal claim).

## Files / areas locked
- backend/crates/reports/** (new), backend/Cargo.toml (workspace member + `rust_xlsxwriter` dep), backend/Cargo.lock
- backend/crates/{people,leave,payroll,loans,discipline,eos}/src/reporting.rs (new) + one `pub mod` line in each lib.rs;
  backend/crates/eos/src/settlements.rs (`rules_on` → pub(crate))
- backend/bins/api/** (routes/reports.rs, routes.rs, openapi.rs, Cargo.toml, tests/permission_matrix.rs, demo seed bin)
- backend/migrations/0027_reports_permissions.sql (new, reserved number) + backend/migrations/AREA.md (one row) — claude-db sign-off
- contracts/openapi.yaml (hot-spot lock), packages/api-client/src/schema.d.ts (generated)

## Acceptance criteria
- [ ] AC1 Every report has a JSON endpoint and an `/xlsx` endpoint over the same data, with the filters above.
- [ ] AC2 xlsx: Arabic headers, right-to-left sheets, real number / date cells; text is always a string cell (a value
      starting with = + - @ is never a formula); money stays integer halalas until it is written to the cell.
- [ ] AC3 Own permission per report (`reports.<report>.read`); payroll / EOS / loans / discipline also need the module's
      read permission; the employee scope is the intersection of both grants (managers see only their scope).
- [ ] AC4 Every export writes an audit event `reports.report.export` (who, report, filters, row count).
- [ ] AC5 No national ID, iqama, passport number, IBAN, birth date or mobile in any report or export.
- [ ] AC6 Tests: unit (aggregation, xlsx safety), DB (isolation tenant A/B, scope, audit), permission matrix rows.
- [ ] AC7 Contract-first: openapi.yaml + generated client; demo seed (synthetic).

## Decisions taken in this card (sensible defaults, Owner rule "speed")
- D1 One permission per report, read covers export; default roles: headcount / attendance / leave / documents /
  discipline → hr_admin, hr_officer, manager; payroll / eos / loans → hr_admin, hr_officer (owner holds all).
- D2 Sensitive reports (payroll, eos, loans, discipline) need BOTH `reports.X.read` and the module's read permission
  (`payroll.run.read`, `eos.settlement.read`, `loans.loan.read`, `discipline.violation.read`); scope = intersection.
- D3 EOS liability basis = full Art. 84 award (as if the employer ended the contract on the as-of date) + encashment of
  unused annual leave; loans / custody not deducted. Same calculation code as settlements.
- D4 Saudi share = Saudi nationals ÷ employees counted, in basis points, labelled as a plain share (no Nitaqat claim).
- D5 Leave "taken in period" = days of APPROVED requests that START in the period.
- D6 Attendance range ≤ 62 days (computed on read like the attendance module); other ranges ≤ 366 days.
- D7 A report covers at most 10 000 employees (422 TOO_MANY_ROWS: narrow the filter).
- D8 Only exports are audited (JSON views are reads like every other list).
- D9 Library: rust_xlsxwriter 0.105 (MIT OR Apache-2.0), no default features.

- D10 The report catalog `GET /v1/reports` answers 403 when the caller may open no report (the matrix requires every
  endpoint to refuse a member without roles).
- D11 No new demo seed: the reports read the existing synthetic seeds (people, leave, time, payroll, eos/loans,
  custody/discipline); `tests/reports_db.rs` exports the synthetic demo company and checks no identity number / IBAN.

## Evidence
- Contract-first: commit 8cdd8203 (contract + generated client) pushed before the implementation (orch request);
  `node contracts/tools/src/cli.mjs check --server-json <dump>` → "Contract check OK: lint clean, server matches
  contracts/openapi.yaml, client up to date." Every path / schema of main preserved (checked by parsing both YAMLs).
- `cargo clippy -p api -p reports -p people -p leave -p payroll -p loans -p eos -p discipline --all-targets --all-features -- -D warnings` → clean.
- `cargo fmt --all -- --check` → clean after fmt.
- `cargo test -p reports --lib` → 16 unit tests pass (xlsx: no formula for = + - @ text, RTL, typed money/date/percent
  cells, autofilter; headcount aggregation + Saudi share rounding; payroll totals in halalas; discipline money only for
  APPROVED; ranges; permissions well formed; sensitive reports need module permission and no manager/employee role).
- DB tests (Docker down locally → CI): `crates/reports/tests/reports_db.rs` (4 tests: HR all reports + 8 audited exports,
  manager team scope + 403 on payroll/eos/loans, employee 403 everywhere, tenant isolation, demo company without identity
  numbers / IBAN) and `bins/api/tests/permission_matrix.rs` (17 new rows). Results: see PR CI.
- Renumbered 0028 → 0027 by claude-orch so CI runs the whole suite; whichever of #332 and #334 merges second takes 0028.
