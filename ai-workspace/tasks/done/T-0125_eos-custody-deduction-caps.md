# T-0125 — EOS custody clearance + payroll deduction caps (Art. 66 / Art. 92)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR, correctness follow-ups of the T-0124 reviews |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0121, T-0122, T-0124 (all merged) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); area sign-off: claude-db (migration 0024, renumbered from 0023 by claude-qa after #306 merged, + AREA.md row) |
| File locks | `backend/crates/eos/**`, `backend/crates/payroll/src/{calc.rs,runs.rs,payslips.rs,wps.rs}`, `backend/crates/loans/src/payroll.rs`, `backend/crates/discipline/src/{payroll.rs,violations.rs}` + `tests/deduction_caps_db.rs` (new), `backend/migrations/0024_eos_custody_deduction_caps.sql` (new) + `AREA.md` row, `backend/bins/api/src/{routes.rs,routes/eos.rs}`, `backend/bins/api/tests/permission_matrix.rs`, `backend/Cargo.lock`, `contracts/openapi.yaml` (1 path + 5 schemas new, 3 schemas extended) + generated client |
| Created | 2026-12-12 (claude-backend, on orch instruction "T-0125 — two correctness follow-ups from T-0124 reviews") |
| Started | 2026-12-12 (claude-backend) |

## Goal
(1) End-of-service confirmation must respect `custody::clearance::outstanding_of`: the settlement lists the
un-returned custody and cannot be confirmed unless HR either charges each item as a settlement deduction (value entered
by HR) or records an explicit, audited override reason. (2) Payroll enforces Labour Law Art. 66 (disciplinary
penalties ≤ 5 days' wage per month; the excess carries to the next month, visible in the payroll preview) and Art. 92
(loans + penalties + other deductions ≤ half the wage).

## Acceptance criteria
- [x] Migration 0024 (was 0023): `eos_settlements` + `custody_deduction`, `custody_charges` (jsonb array ≤ 100), `custody_override_reason`
      (10–1000); the net CHECK becomes award + leave − loans − custody; the freeze trigger covers the custody resolution;
      `discipline_violations` + `held_amount`, `deducted_total` (parts ≤ amount; trigger: a deducted amount never goes
      back); column grants; additive (defaults).
- [x] Settlement shows `custody[]` (assignment, asset code, category, assigned on, book value, charge), `custody_deduction`,
      `custody_override_reason`; line `CUSTODY_CHARGE`; warnings `CUSTODY_OUTSTANDING` / `CUSTODY_WAIVED`.
- [x] `PUT /v1/eos/settlements/{id}/custody` (DRAFT only, `eos.settlement.manage`): charges + override reason, validated
      (NOT_OUTSTANDING, DUPLICATE, OUT_OF_RANGE, TOO_SHORT/TOO_LONG, TOO_MANY), recalculates, audited with the reason.
- [x] Submit refuses with 409 `CUSTODY_OUTSTANDING` while an item is neither charged nor waived.
- [x] Approval decision: if the un-returned custody is no longer exactly the list frozen at submit → back to DRAFT with
      `CUSTODY_CHANGED` (same pattern as `LOANS_CHANGED`).
- [x] Payroll: pass 1 computes the wage due (earnings − absence / unpaid leave / late); Art. 92 budget = half of it − the
      run's deduction entries; loans held whole and in order within the budget; penalties held within the Art. 66 caps
      (DEDUCTION and SUSPENSION each ≤ 5 days' basic wage) and the rest of the budget, a penalty may be split; lock adds
      the held part to `deducted_total`; `DEDUCTED` only when whole.
- [x] Preview: `payslip.facts.carried_forward[]` (code, amount, reason `ART_66_MONTHLY_PENALTY_CAP` /
      `ART_92_HALF_WAGE_CAP`) + warnings `PENALTIES_OVER_MONTHLY_CAP`, `DEDUCTIONS_OVER_HALF_WAGE`,
      `MANUAL_DEDUCTIONS_OVER_HALF_WAGE`; violation `deducted_amount`.
- [x] Contract updated (additions only) + generated client; permission matrix row for the new operation.
- [x] Tests: unit (custody resolution, input validation, legacy calculation decode, set compare, penalty allocation,
      installment allocation, wage due / caps) + DB end-to-end (`eos/tests/eos_custody_db.rs`,
      `discipline/tests/deduction_caps_db.rs`).

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- D1 The gate is at SUBMIT (sending for confirmation), plus a re-check at the approval decision (custody changed →
  DRAFT). The approver never confirms a settlement with unresolved custody.
- D2 Charges are per item, any value 1 … 100 000 000 000 halalas; the book value is shown as a hint, never charged
  automatically. A charge for an item returned since is dropped at the next recalculation.
- D3 One override reason covers every uncharged item (10–1000 characters, trimmed). The reason text is in the audit row
  (`eos.settlement.custody_resolve`, tenant-scoped under RLS) as the accountability record; it is never logged.
- D4 Charging does not close the custody assignment (eos never writes custody tables); the asset stays OPEN until HR
  records its return / LOST (backlog).
- D5 Art. 92 base = wage due = earnings − ABSENCE − UNPAID_LEAVE − LATE (no-work-no-pay lines are not "deductions").
  GOSI (statutory) is NOT counted in the half. The run's own DEDUCTION entries are counted first and never cut (HR typed
  them; warning `MANUAL_DEDUCTIONS_OVER_HALF_WAGE`); then loan installments (whole, in due order; the first that does not
  fit and every later one wait); then penalties.
- D6 Art. 66 caps per kind per month: DEDUCTION ≤ 5 × basic / 30 and SUSPENSION money ≤ 5 × basic / 30 (rounded down),
  the same daily-wage basis as the discipline module (T-0124 D6). One run per legal entity per month, so the run is the
  month.
- D7 No contract → budget 0 → nothing held (before, a penalty / installment could be held and later marked deducted
  without a payslip line).
- D8 Rows of 0022 already deducted keep `deducted_total = 0` (closed rows never change); the API reports their whole
  amount as deducted. Held 0022 rows get `held_amount = amount` (best effort; local / demo data only).
- D9 Legal wording (what Art. 92 counts in "deductions", GOSI in or out, the 10 % loan-per-installment rule) to be
  verified by claude-research → backlog.

## Evidence
- `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets --all-features -- -D warnings` clean.
- Unit tests green (`cargo test -p eos -p discipline -p loans -p payroll -p custody --lib`): custody 7, discipline 17
  (+5 allocation), eos 21 (+6 custody / validation / decode / set compare), loans 10 (+2 allocation), payroll 27
  (+2 wage due / caps).
- `cargo test -p api --test permission_matrix --test routes -- the_`: every documented operation has a matrix row,
  registry valid, served document = dumped document.
- Contract: `npm --prefix contracts/tools run check -- --server-json <dump>` → "lint clean, server matches
  contracts/openapi.yaml, client up to date"; `git diff --ignore-cr-at-eol --numstat`: openapi.yaml +165 / −3,
  schema.d.ts +141 / −3 (the 3 removed lines are description texts; everything else is additions). The web uses its own
  hand-written types, so the new required response fields do not break it.
- DB tests (`crates/eos/tests/eos_custody_db.rs` 1 test, `crates/discipline/tests/deduction_caps_db.rs` 2 tests,
  `bins/api/tests/permission_matrix.rs` new PUT row, the existing eos / discipline DB tests now running under the caps):
  compiled and linted, NOT run locally (orch: local Docker may be hung, rely on CI). Reviewer: read the CI `backend` job
  first. The existing December assertions stay inside the caps (senior 4 000 SAR installment vs ≈ 4 766 SAR half wage
  due; junior 3 000 vs ≈ 3 666; penalty 16.67 SAR).

## Follow-ups (hardening backlog, one line each)
- claude-research: verify Art. 92 scope (GOSI, court debts, 10 % loan rule) and Art. 66 caps wording.
- Charged custody is not closed in the custody module on confirmation (HR records return / LOST by hand).
- The custody list is not row-locked between the approval re-check and the commit (a return in the same instant).
- Web: settlement screen needs the custody block + resolve form; payslip preview needs `carried_forward` (claude-web).
