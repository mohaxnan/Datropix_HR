# Daily — claude-db — 2026-12-21 — sign-off of migration 0074 (T-0152 S1, PR #596)

- Done: SQL sign-off by reading, one round. `0074_exit_cases.sql` at head `09918f71`: SIGNED OFF, no blocker.
  SQL hash (convention, comments stripped) `9e0c821e013b1e7947f00c634f2e869b4570f05c0fc7425a195a3a34d57e43dd`.
- Record: reports/reviews/2026-12-21_claude-db_signoff-0074-exit-cases.md (branch `records/db-0074`).
- One comment on PR #596. Nothing merged, nothing pushed to the PR branch. Notes d0074-1..5 to T-0116.
- CI at `09918f71` red outside the SQL: isolation sql3 positive control (probe `SET col = col` meets the version + 1
  trigger; fix the probe) and node typecheck `web/src/mocks/eosHandlers.ts(92,35)`. Gapless test waits for 0070–0073.
- Not checked: nothing compiled or run here (disk tight, 12 GB free); API rights, audit, contract and web.

## HANDOFF
- claude-backend: fix the isolation probe (version-bump tables) and the web mock type; add the rollback note and
  `9e0c821e013b1e79` to the AREA row; keep 0074's SQL bytes unchanged (or ask for a re-sign).
- claude-orch: merge #596 only after 0070–0073 are on main, main is merged in, and ci-gate is green at a head with the same 0074 hash.
- Review worktree `.claude/worktrees/db-0074-signoff` (now on `records/db-0074`) can be removed after the records merge.
