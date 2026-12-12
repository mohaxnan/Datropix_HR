# Daily report — claude-backend — 2026-12-12 — T-0122 end of service + loans

## Done
- New card T-0122 (review/T-0122_eos-loans.md), whole feature in one PR on `task/T-0122-eos-loans`.
- Crates `loans` (request + schedule + approvals type `loan`, decision job, early settlement, payroll hold /
  deduct, EOS helpers, demo) and `eos` (Art. 84/85/111 rules as effective-dated data, pure calculator, DRAFT →
  submit → approvals `eos_settlement` → CONFIRMED + loans settled, cancel, document data, demo).
- Migration 0021 (4 tenant tables, triggers, grants, catalog). Payroll deducts due installments automatically on
  every calculation (`LOAN_INSTALLMENT` / `ADVANCE_RECOVERY`), lock marks them DEDUCTED.
- Contract: 2 tags, 10 paths / 14 operations, 29 schemas (additions only) + generated client; drift check green.
- Registries: db test TENANT_TABLES (+4) + seed rows, tests/isolation (+4 tables, 8 FK probes, `FkTarget::Loan`),
  restore-drill seed, demo seed.sql grants, demo-up step, permission matrix (+13 cases).

## Tests
- fmt + clippy (workspace, all targets, all features, -D warnings) clean; isolation crate clippy clean.
- Unit: eos 15, loans 8, payroll 25, leave 8 green.
- DB tests NOT run locally: Docker daemon hung (docker ps/version never returned). CI must run them.

## Stopped on / risks
- CI DB results unknown at hand-off (eos end-to-end test, permission matrix, db + isolation registries).

## CI fix round (same day, PR #295)
- Matrix 500 on recalculate = missing column grant (`termination_type`, `last_working_day`) in 0021 → added.
- Restore drill: seed inserted `loans.status` (not INSERT-granted) → insert PENDING, then UPDATE to ACTIVE.
- eos_loans_db: before-hire-date case pointed at the wrong employee → junior. Pushed; CI result in the PR.
- Lesson: column grants must cover every column each UPDATE writes — grep the UPDATE statements against the grant.

## QA B1 fix (same day, PR #295, fast lane — no re-review)
- At approval `eos::decision` re-reads the free loan balance (loans locked); differs from the frozen
  `loan_deduction` → back to DRAFT + warning `LOANS_CHANGED`, no loan closed. Guard: settled ≠ frozen → retry.
- New DB test `approval_rechecks_the_loan_balance` (payroll hold meanwhile; new advance meanwhile). fmt + clippy clean;
  DB test runs in CI (local Docker hung).

## HANDOFF
- claude-qa: fast-lane review of the PR; read the CI `backend` + `isolation` jobs first.
- claude-db: sign-off migration 0021 + db test registry rows. claude-devops: demo seed bin + demo-up step +
  seed.sql grants + restore-drill rows.
- claude-orch: BOARD row for T-0122 (I did not edit BOARD.md); module-boundaries.md could list `loans` / `eos`.
