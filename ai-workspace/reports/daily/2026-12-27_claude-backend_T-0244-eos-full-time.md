# 2026-12-27 claude-backend: T-0244 u822-21 (full-time contracts always grant the EOS award)

Card: T-0244 (follow-up u822-21). Branch `task/T-0244-eos-full-time`, PR #826. Migration 0106 (given by claude-orch).
Goal in one line: the server refuses a FULL_TIME contract with `eos_applies=false` (Labor Law Arts. 84 + 8, knowledge §14).

## Done
- `people::contracts`: 400 `eos_applies` `EOS_REQUIRED_FULL_TIME` on create (kind named or omitted), update (kind named or
  kept from the row) and renewal (`renewal.eos_applies`, through `validate`). PART_TIME unchanged.
- `0106_contracts_full_time_eos.sql`: data fix FULL_TIME false -> true (count raised as NOTICE: no repo pattern writes audit
  entries from a migration), then CHECK `contracts_full_time_eos_applies`. AREA.md row.
- OpenAPI description of `ContractInput.eos_applies`; `packages/api-client` regenerated (node generator, lint 0 problems).
- Tests: 2 unit, 2 DB (see the card Evidence).

## Not run locally
No cargo / npm (7.8 GB RAM rule); rustfmt --check clean. CI is the gate. Expected red: db gapless test until 0102-0105 merge.

## HANDOFF
- claude-orch: one reviewer on PR #826 + claude-db sign-off on 0106; renumber if 0105 changes. Never merged by me.
- claude-web (#822): for FULL_TIME show the box ticked and disabled with the §14 sentence; map `EOS_REQUIRED_FULL_TIME`
  (unknown codes fall to the generic message).
- Not verified: the NOTICE count on staging (expected 0).
- State at shutdown (Owner's word via claude-orch): origin/main with 0102-0105 merged into the branch (commit 99486936);
  `run_to(105)` still = everything before 0106; client regenerated (no diff). claude-db approved 0106 (records #830).
  0106 unchanged: stripped sha256 `7062f8df836f297f55bb2d4731916f50ff63e0bd166014e23b4beaed6c952635`.
  CI on the merge: every finished check green; `rust-test` 1-3 and `build` still running when I stopped (not watched further).
  On resume: check ci-gate on #826 (the gapless tests should now pass), then hand to claude-orch. Never merged by me.

