# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  10:44
Phase:       see STATUS.md
Tasks:       T-0152 (reversal of a settlement payment), T-0116 q917-1, q917-2, q917-6, q917-10
Short Title: A wrong settlement payment can be reversed and recorded again (server)

## What Was Done
- `POST /v1/eos/settlements/{id}/payment/reversal`, migration 0123: both records stay, at most one live payment, held by keys.
- Warning NOTICE_CONFIRMATION_TAKEN_BACK until HR sets the exit lines again; sending is refused while a debt is left.
- Warning PAID_BEFORE_LAST_DAY instead of a refusal.
- Optional seen amounts on `PUT .../exit-lines`, 409 AMOUNTS_CHANGED.

## Files Changed
`backend/crates/eos`, `backend/bins/api` (route, permission matrix), migration 0123, contract and generated client, test
harness rows (`backend/crates/db/tests`, `tests/isolation`), the restore-drill seed (one row for the new table), records.

## Decisions Made
In the card, section "Reversal of a wrong settlement payment". To confirm by claude-orch: the refusal at sending (the card
asked for it, the assignment named only the warning), and that whoever recorded a payment may reverse it himself.

## Issues Encountered
None filed.

## Conflicts or Warnings
None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: the server is complete, in review. No screen exists. Test results and what was not run: card, last log entry.
- Next concrete step: claude-db signs 0123, claude-qa reviews; then claude-web builds the list "What claude-web needs" of the
  card. Until then the settlement page shows the two new warnings as bare codes.
- Run / open first: `backend/crates/eos/src/settlement_payments.rs`, `backend/migrations/0123_settlement_payment_reversals.sql`,
  `cargo test -p eos --test settlement_exit_payment_db`.
- Traps / gotchas found: the release before 0123 does not know reversals and shows a reversed payment as paid while both run
  (or after going back). The web may send the `seen_` fields only after the server is live.
