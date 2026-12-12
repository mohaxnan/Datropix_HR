# T-0121 — Payroll v1 (module `payroll`: pay components, monthly runs, payslips, GOSI as data, WPS file, comparison)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (payroll), built on people (T-0117), leave (T-0118), attendance (T-0120), approvals (T-0113) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0113, T-0117, T-0118, T-0120 (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-offs: claude-db (migration 0020 + registries), claude-devops (demo seed, demo-up step, restore-drill seed) |
| File locks | `backend/crates/payroll/**` (new), `backend/migrations/0020_payroll.sql` + `AREA.md` row, `backend/crates/people/src/{lib.rs,payroll.rs}` (payroll read helpers), `backend/crates/leave/src/{lib.rs,payroll.rs}` (unpaid leave days), `backend/crates/tenancy/src/{settings.rs,legal_entities.rs}` (2 payroll settings + WPS header read), `backend/bins/api/{Cargo.toml,src/routes.rs,src/openapi.rs,src/routes/payroll.rs,src/bin/demo-seed-payroll.rs,tests/permission_matrix.rs}`, `backend/bins/worker/{Cargo.toml,src/main.rs}`, `backend/Cargo.toml` + `Cargo.lock`, `contracts/openapi.yaml` (payroll block + tag + SettingGroup value) + generated client, registries (`backend/crates/db/tests/common`, `tests/isolation`, restore-drill seed), demo (`scripts/demo-up.sh` one step) |
| Created | 2026-12-12 (claude-backend, on Owner/orch instruction "PAYROLL v1") |
| Started | 2026-12-12 (claude-backend) |

## Goal
Payroll v1 end to end: pay components per employee (contract basic / housing / other + recurring allowances such as
transport, in halalas); a monthly payroll run per legal entity DRAFT → CALCULATED → REVIEWED → APPROVED (approvals
engine, human decision) → LOCKED (manual human click); calculation from contract components, the attendance month
(absence days × daily rate, late minutes by a configurable rule), approved unpaid leave, manual overtime (Art. 107),
one-off additions / deductions; GOSI as effective-dated DATA per regime; outputs: payslips, run totals, WPS bank file
(export only, never sent), comparison with the previous month. `/v1/payroll/*` contract-first. Demo seed: pay
components for the 40 demo employees + one calculated draft run.

## Acceptance criteria
- [x] Migration 0020: tenant tables `payroll_pay_components`, `payroll_gosi_rates`, `payroll_runs`,
      `payroll_run_entries`, `payroll_payslips` (RLS + FORCE, composite FKs, column grants, status triggers that make
      a LOCKED run and its payslips immutable), permission catalog `payroll.*`.
- [x] Pay components: contract components + recurring components per employee (effective-dated), add / delete.
- [x] GOSI rates as data (per tenant, seeded on first use, effective-dated, flagged "verify before production").
- [x] Runs: create per legal entity + month (one per entity and month), entries (addition / deduction / overtime),
      calculate (re-calculate while not reviewed), review (= submit to approvals in the same transaction),
      worker job applies the decision, lock (manual), every write audited.
- [x] Calculation: proration, absence, late rule, unpaid leave, overtime Art. 107, one-offs, GOSI employee +
      employer shares, integer halalas with explicit rounding; unit tests for every rule.
- [x] Outputs: payslips (self-describing lines), run totals, WPS file (APPROVED / LOCKED only, audited, PII never
      logged), comparison with the previous month per employee.
- [x] API `/v1/payroll/*` contract-first; generated client; permission matrix rows.
- [x] Tests: unit + DB end to end (scope, isolation, lock immutability); isolation + db registries.
- [x] Demo seed: recurring components for the 40 employees + one calculated draft run; demo-up step.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 Contract components (basic, housing, other) stay in people `contracts` (no column added: the web contract form
  is untouched); payroll keeps the extra RECURRING components (transport, phone, …) in `payroll_pay_components`
  (effective-dated). `GET /v1/payroll/employees/{id}/pay` shows both + the monthly total.
- D2 Daily wage = full monthly wage (all fixed components) / 30; absence days (attendance) and unpaid leave days
  (leave) are deducted at it. A part month (hire / end inside it) pays every fixed component pro rata
  `employed days / calendar days`.
- D3 Money stays integer halalas end to end; each line is one exact `i128` fraction rounded once, half away from zero.
- D4 A recurring component counts when it is valid on the employee's last paid day of the month (a change mid-month
  never counts twice); the contract is the latest one started on or before the month end (backlog b121-6).
- D5 Late rule = company settings (new group PAYROLL): `payroll.late_deduction` `NONE` (default) | `MINUTE_RATE`,
  `payroll.late_allowance_minutes` 0–600 (default 0). Minute wage = monthly wage / (30 × weekly hours × 60 / company
  work days per week).
- D6 GOSI as DATA: tenant table `payroll_gosi_rates` (no global table → no ADR), seeded on first use with the commonly
  published figures (legacy 9.75 % / 11.75 %, new law from 2024-07-03 rising 0.5 pt each July to 2028, non-Saudi 2 %
  employer; wage floor 1 500 / 400 SAR, cap 45 000 SAR), every seeded row `needs_verification = true`; a person adds
  a new version (append-only). Contribution wage = basic + housing.
- D7 GOSI regime is derived (non-Saudi → NON_SAUDI; Saudi hired ≥ 2024-07-03 → SAUDI_NEW, else SAUDI_LEGACY);
  override + GCC rule → backlog b121-1.
- D8 Overtime (Art. 107) = hourly wage + 50 % of the hourly basic wage, per entered minute (manual entry on the run).
- D9 Review = submit to the approvals engine (type `payroll_run`, default chain one step: role OWNER, 3 days, escalate;
  the engine never lets the requester decide). Rejected / cancelled → back to CALCULATED. APPROVED still needs the
  manual LOCK click (`payroll.run.lock`) — payroll confirmation stays human (CONSTRAINTS).
- D10 WPS file = SIF layout (EDR per employee + SCR control record, SAR with 2 decimals, Saudi local file time),
  returned as JSON `{file_name, content_type, content, record_count, total_amount, skipped}` from
  `POST …/wps-file` (POST: it is audited and carries personal data; never cached). Only APPROVED / LOCKED runs;
  employees without IBAN / id number / positive net are listed in `skipped`. Bank-specific columns → backlog b121-4.
- D11 Permissions are company-wide (scope ALL): `payroll.run.read` (owner, hr_admin, hr_officer),
  `payroll.run.manage` / `.lock` / `.export`, `payroll.component.manage` (owner, hr_admin). Employee self-service
  payslips → backlog b121-5.
- D12 Attendance is read for the days up to yesterday; a running month gets the warning ATTENDANCE_PARTIAL on every
  payslip. An employee without a contract gets a zero payslip with NO_CONTRACT (visible, not silently skipped).
- D13 Unpaid leave = APPROVED requests of types with `pay_bp = 0` and no sick tiers (partly paid tiers → b121-3).

## Evidence (2026-12-12, own Postgres 17.6 container `datropix-backend-t0121-pg` on 127.0.0.1:55521, stopped after)
- `cargo fmt --all` (backend + tests/isolation) clean; `cargo clippy --workspace --all-targets --all-features -- -D warnings` → 0.
- `cargo test --workspace --no-fail-fast -- --test-threads=3` → 86 test binaries green, 0 failed.
  payroll: 25 unit (rounding, full / part month, recurring components, absence + unpaid leave, late rule NONE /
  MINUTE_RATE + allowance, overtime Art. 107, one-offs, GOSI bounds, non-Saudi employer-only, NET_NEGATIVE, regime
  derivation, rate version by date, comparison NEW / REMOVED / CHANGED / SAME, WPS amounts / bank code / file layout /
  fixed-variable split, entry checks, permissions, chain) + 2 DB end to end:
  `a_month_runs_from_draft_to_locked_with_exact_amounts` (real attendance punches + real leave module unpaid leave,
  exact payslip lines and run totals, comparison with October, officer / employee 403, review → owner approves →
  worker job → APPROVED, WPS file text with a sealed IBAN, manual lock, DB triggers refuse changes (23514), audit rows)
  and `a_rejected_run_goes_back_and_other_tenants_see_nothing` (REJECTED → CALCULATED → recalculate, cross-tenant 404 /
  empty list / foreign legal entity 400). permission_matrix: 18 new `/v1/payroll` cases, every role green.
- tests/isolation → 38 passed (5 new tenant tables, 10 new FK probes, `FkTarget::PayrollRun`). First run found the
  approval-FK probe updating several runs (unique index hit first) → probe narrowed to one run.
- contracts/tools `check --server-json` → "lint clean, server matches contracts/openapi.yaml, client up to date";
  `git diff --patience --numstat contracts/openapi.yaml` = 1223 added, 1 changed (SettingGroup + PAYROLL).
- NOT run: demo-up end to end and the restore drill (seed SQL written; claude-devops sign-off), `npm run typecheck`
  (CI runs it).

## Deviations from the brief
- WPS file is returned as JSON with the file text (no binary download response exists in the api yet).
- Payroll confirmation = approvals decision (OWNER) + a separate manual LOCK; nothing is sent to a bank or Mudad.
- Non-blocking follow-ups logged in T-0116 (b121-1 … b121-6).

## Log
- 2026-12-12 claude-backend: card created and claimed on orch/Owner instruction; worktree `.claude/worktrees/backend-t0121`.
- 2026-12-12 claude-backend: built migration 0020 + payroll crate + people / leave / tenancy helpers + API + worker job +
  demo seed + registries; one full test run → see Evidence. → REVIEW.
