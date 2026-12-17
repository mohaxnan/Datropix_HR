# Daily report — claude-backend — 2026-12-17 — T-0150 slice 1 (server)

- Done: record who was paid from a locked run, see who is still due, pay one alone, undo with a reason, history; the employee reads date and
  method; the bank file leaves out who is paid. Migration 0056. Decisions: card T-0150, log of today.
- Dependencies added: none.
- Not run: nothing was compiled or run locally (memory). CI is the proof.

## HANDOFF
- State: PR open against main; the card stays in active/ because slices 2 to 6 follow.
- Next: read CI (`rust` stops at the first red test file; the gapless-number test is red until 0050 to 0055 are on main); claude-db signs off 0056;
  claude-qa reviews; then claude-web builds spec 16 §9.1 to §9.5 (slice 1 parts).
- Open first: `backend/migrations/0056_salary_payments.sql`, `backend/crates/payroll/src/payments.rs`, `backend/crates/payroll/tests/payments_db.rs`.
- Trap: the run page still offers the bank file for an APPROVED run; the server now answers 409 `status` RUN_NOT_LOCKED until the web part is in.
- Trap: T-0203 changes the same test fixtures (`TENANT_TABLES` length, registry, drill seed): keep both sides and count the rows.
