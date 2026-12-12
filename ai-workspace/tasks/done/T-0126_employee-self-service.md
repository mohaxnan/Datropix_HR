# T-0126 — Employee self-service backend (/v1/me/*): payslips (JSON + PDF), home summary, own violations

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR, employee self-service |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0121 payroll, T-0123 letters (Typst renderer), T-0124 custody + discipline, T-0125 caps (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-off: claude-db (migration 0026 = permission catalog rows only + AREA.md row) |
| File locks | `backend/crates/selfservice/**` (new crate), `backend/crates/payroll/{Cargo.toml,src/lib.rs,src/payslips.rs,src/payslip_pdf.rs (new),src/payslip.typ (new)}`, `backend/crates/discipline/src/violations.rs`, `backend/crates/documents/{Cargo.toml,src/lib.rs}`, `backend/migrations/0026_self_service_permissions.sql` (new; was 0025, #322 took it) + `AREA.md` row, `backend/bins/api/{Cargo.toml,src/bin/dump-openapi.rs,src/routes.rs,src/openapi.rs,src/routes/me.rs (new),src/routes/payroll.rs,tests/permission_matrix.rs,tests/me_api.rs (new)}`, `backend/Cargo.toml`, `backend/Cargo.lock`, `contracts/openapi.yaml` + generated client |
| Created | 2026-12-12 (claude-backend, on orch instruction "EMPLOYEE SELF-SERVICE backend (new card T-0126)") |
| Started | 2026-12-12 (claude-backend) |

## Goal
An employee sees his own pay and status without HR: own payslips of locked runs (list, JSON, PDF in Arabic/English),
one call for the employee home, own violations read-only. HR can download any payslip of the company as PDF.

## What already existed (checked first)
`GET /v1/leave/me` (employee id only), HR payslip JSON per run (`/v1/payroll/runs/{run_id}/payslips[/{employee_id}]`,
`payroll.run.read`, HR only), own violations through `GET /v1/discipline/violations?employee_id=<own>` (scope check),
letters/custody/leave lists with an `employee_id` filter. No `/v1/me/*`, no payslip PDF, nothing for an employee to
read his payslip.

## Acceptance criteria
- [x] `GET /v1/me/payslips` — own payslips of LOCKED runs only, newest month first, paged (`MyPayslipItem`: payslip_id,
      run_id, month, period, gross / deductions / net halalas, locked_at); empty page when not linked to an employee.
- [x] `GET /v1/me/payslips/{run_id}` — the full `Payslip` (same schema as HR) of the caller; 404 when unknown run, not
      locked, or no payslip of the caller (one answer: nothing leaks about other runs or employees).
- [x] `GET /v1/me/payslips/{run_id}/pdf?language=AR|EN` (default AR) — PDF via the letters' Typst renderer (`documents`
      crate, bundled OFL Noto Naskh Arabic + Open Sans): company, employee name, code, job title, month, period, days
      paid, earnings, deductions (absence, unpaid leave, late, loans/advances, disciplinary, GOSI employee share, one-off
      entries), employer contributions (GOSI employer, "not deducted"), net, the amounts carried to next month (Art. 66 /
      92). Attachment, `Cache-Control: no-store`, audited `payroll.payslip.download`.
- [x] `GET /v1/payroll/runs/{run_id}/payslips/{employee_id}/pdf?language=` — HR (`payroll.run.read`, company-wide), any
      payslip of the tenant, any state after calculation; not locked → DRAFT banner on the PDF. Audited.
- [x] `GET /v1/me/summary` — one call: names + code, leave balances, today's punches (first IN / last OUT / count),
      own approval requests still open, open custody + unacknowledged, violations waiting for decision, latest locked
      payslip, latest 5 letters. A section the caller may not read is `null`.
- [x] `GET /v1/me/violations?status=` — own violations, read-only, same `ViolationPage` schema.
- [x] Contract first (`contracts/openapi.yaml`, additions only) + generated client.
- [x] Isolation tests: own only (colleague in the same run never sees mine), not-locked / unknown / other tenant's run →
      404, employee on the HR PDF endpoint → 403, no role → 403, unlinked → empty / null.
- [x] Permission matrix: every role × every new operation; callers without a usable membership refused.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 New permissions `payroll.payslip.read_own` and `selfservice.summary.read`, default roles hr_admin, hr_officer,
  manager, employee (owner implicit). "Own" permissions are checked as HELD AT ANY SCOPE: the data is always the
  caller's own employee record (resolved from the session membership, never from the request), so scope adds nothing.
  Same rule for `/v1/me/violations` with the existing `discipline.violation.read`.
- D2 Only LOCKED runs are visible to the employee (not APPROVED: the run can still change until a person locks it).
- D3 The PDF is rendered on demand from the frozen payslip, never stored (it always equals the JSON payslip; no new
  table). Audited per download (who / which payslip / language), never its content.
- D4 HR PDF allowed for any calculated run (preview before the lock) with a visible DRAFT banner.
- D5 Summary sections: each is a call of that module's own service with the caller → the module's permission and scope
  decide; 403 / 404 → `null`, other errors fail the call. Counts read at most 200 rows (≥ 200 = "200 or more").
  `pending_requests` = own approval requests IN_APPROVAL or RETURNED. "Open violations" = PENDING_APPROVAL. Today's
  attendance shows punches only: day status is computed up to yesterday (attendance rule).
- D6 Unlinked member: 200 everywhere — summary with `employee_id: null` and null sections, empty lists (same as
  `/v1/leave/requests`), 404 on a run-specific payslip. No 409 NOT_LINKED.
- D7 PDF language codes `AR` / `EN` (same as letters; contract lint requires UPPER_SNAKE).
- D8 Line labels: known codes have Arabic/English labels; a company's own component / entry code prints as the code.
- D9 New layer-4 crate `selfservice` (like `today`): composes module services, owns no table.
- D10 The two run-specific `/v1/me/payslips/{run_id}[/pdf]` operations need a linked member with a locked payslip, so
  their role × endpoint table lives in `bins/api/tests/me_api.rs` (the main matrix lists them in `SELF_LINKED`).
- D11 Shape agreed with claude-web (T-0126w) over a session message before the PR.

## Evidence
- `cargo fmt --all` applied; `cargo clippy -p documents -p payroll -p discipline -p selfservice -p letters -p api
  --all-targets --all-features -- -D warnings` clean (DB test files included: they compile).
- Unit tests green (`cargo test -p documents -p payroll -p discipline -p selfservice --lib`): documents 5, payroll 30
  (+3: labels/details, layout inputs incl. DRAFT banner + carried-forward note, PDF renders AR + EN × locked/draft),
  discipline 17, selfservice 2 (permissions, 403/404 → null section).
- Sample PDFs looked at by hand (`cargo test -p payroll write_sample_payslips -- --ignored`): Arabic RTL shaping and
  English layout correct, totals / net / GOSI rates / carried-forward note printed.
- `cargo test -p api --test permission_matrix --test routes -- the_`: every documented operation has a matrix row
  (or is in `SELF_LINKED`, covered by `tests/me_api.rs`), registry valid, served document = dumped document.
- Contract: `npm --prefix contracts/tools run check -- --server-json <dump>` → "lint clean, server matches
  contracts/openapi.yaml, client up to date"; `git diff --numstat contracts/openapi.yaml` = +359 / −0 (6 paths,
  4 schemas, 1 tag — additions only); `schema.d.ts` regenerated.
- DB tests written, compiled + linted, NOT run locally (orch: local Docker may be hung → CI):
  `crates/selfservice/tests/self_service_db.rs` (4 tests: own payslips locked-only + colleague + other tenant + PDF
  audit + unlinked + no role + bad cursor; HR PDF any + employee 403 + other tenant 404; own violations only; summary
  linked / unlinked / no role), `bins/api/tests/me_api.rs` (3 tests: every linked role × the 2 run-specific ops, PDF
  headers + bad language 400, refused callers incl. cross-tenant owner), `permission_matrix.rs` (+4 rows).
  Reviewer: read the CI `backend` job first.
- `dump-openapi` now builds the document on a 64 MB-stack thread: with 6 more routes the debug build overflowed the
  1 MB Windows main-thread stack (Linux CI has 8 MB, unaffected).

## Follow-ups (hardening backlog, one line each)
- Payslip PDF has no verification code / QR (letters have one) — add if HR wants printed payslips verifiable.
- Summary makes ~8 short transactions; one read-only snapshot transaction if it shows up in latency.
- No self check-in (`POST /v1/me/punch`) in this card; attendance stays read-only.
- `documents::format_money/format_date` now exist; letters keeps its own copies (dedupe later).
- The api binary builds its router on the main thread too: a debug `api` on Windows may hit the same 1 MB stack limit
  as dump-openapi did (dev-only; Linux / release unaffected) — same thread trick if it shows.

## Fix round 1 (2026-12-12, CI `rust` red)
- Root cause: `payslips::list_own` selected `r.month`, but `payroll_runs` has no `month` column (only
  `period_start` / `period_end`; `runs.rs` derives the month in Rust). PostgreSQL "column does not exist" →
  `query_failed` → AppError Internal in `own_payslips_are_locked_runs_of_the_caller_only` and `the_home_summary`
  (latest payslip). Not grants / RLS / enum. Fix: drop `r.month` from the SELECT, derive `YYYY-MM` from
  `period_start` in `to_my_item` (same as `runs::to_run`). Tests unchanged.
- Migration renumbered 0025 → 0026 (#322 T-0128 takes 0025): file, header, AREA.md row, selfservice doc, this card.
