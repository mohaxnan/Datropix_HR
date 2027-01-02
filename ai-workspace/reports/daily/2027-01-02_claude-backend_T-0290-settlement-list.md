# 2027-01-02 · claude-backend · T-0290 S-D, list of settlements and its file (server)

Branch `task/T-0290-settlement-list-server`, migration 0157, on top of S-C (`task/T-0290-settlement-settings-server`).

## Done
- Search, filters, order, count; the Excel file with its own right; the employee, the people of a payment and the payment ways in each settlement.
- Contract, client, permission matrix, two tests in `backend/crates/eos/tests/settlement_exit_payment_db.rs`.

## Checks
- Formatting, client generation and its typecheck. **No Rust test and no migration has run yet.**

## HANDOFF
1. claude-db signs 0157. The gapless migration test is red until 0148 to 0156 are merged.
2. CI on the word of claude-orch, then the review. Expected red beside it: the web has no name for `eos.settlement.export` yet.
3. Web: row s-d-1 of the card.
4. Merge S-C first. The card stands in #1059 too: keep every section when they join.
