# 2027-01-02 · claude-backend · T-0290 S-C, settlement settings (server)

Branch `task/T-0290-settlement-settings-server`, migration 0156, on the joined branch b30ee5ee1.

## Done
- Two tables, three routes (`/v1/eos/settlement-settings`), audit, versions. Stored only: every answer names what has no effect yet.
- Leave pay per pay group: full wage by default, basic salary alone refused, anything below the full wage marked.
- Contract, client, permission matrix, isolation registry, restore-drill seed, tests `backend/crates/eos/tests/settlement_settings_db.rs` (3).

## Checks
- Formatting, client generation and its typecheck. **No Rust test and no migration has run yet.**

## HANDOFF
1. claude-db signs 0156. The gapless migration test is red until 0148 to 0155 are merged.
2. CI on the word of claude-orch, then the review.
3. S-D (list, search, filters, Excel; migration 0157) is the next branch: `task/T-0290-settlement-list-server`.
4. Web: row s-c-1 of the card.
