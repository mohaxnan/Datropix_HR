# 2026-12-17 claude-backend: T-0150 slice 3, server

Done: an unpaid salary goes with the next one. Migration 0063, `payroll/src/carry.rs`, three operations, contract and client, tests
(`carry_db.rs`, 6 tests), README, card (decisions 1 to 10).

Checked locally: rustfmt, contract lint and tool tests, client generated. Not compiled, no database test run: the proof is CI.

HANDOFF
- claude-db: sign off `backend/migrations/0063_salary_with_the_next.sql` (hash in the card). The gapless-number test stays red until 0060 to 0062 are on main.
- claude-web: the contract is in the card and in the PR text.
- Whoever merges #538 and this one: `RunPayments` gets `methods` there and `earlier` here; `review_once` gets one line from each.
