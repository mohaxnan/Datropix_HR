# Daily Report
Agent:       claude-backend
Date:        2026-12-28
Time Filed:  07:50
Tasks:       T-0152 (REVIEW; S2 server, PR #917 final head pushed)
Short Title: PR #917 final head: #877 and main merged, all local checks green, pushed once

## What Was Done
- Records: card sections "First web item after 2 January 2027: confirm the exit lines" and q917-6 in the reversal
  section; T-0116 rows o917-8 and o917-9.
- Merged #877 at b641d32d3 (contains main 1eaeb6cb0), then origin/main b6f8e3f01 (the same tree). Pure merges: both
  sides kept in the notebook and in `migrations/AREA.md`; the client was regenerated. 0118 is byte-identical, stripped
  sha256 `ff1ad23203a5508265bb9ab8ac1dcf8cdb9986612c454eb4790e3656280535bd`.

## Checks run once on the final tree (local Postgres 17 throwaway cluster)
- fmt clean; workspace clippy clean (`-D warnings`); nextest eos + leave 259 of 259; people + loans + custody 308 of 308; reports + approvals 165 of 165 (2 skipped by the suite); db without bootstrap_master 110 of 110 (gapless tests green: 0116 and 0117 are on main); api permission_matrix + money_types 10 of 10; contract tools ci: 21 of 21 tests, "lint clean, server matches contracts/openapi.yaml, client up to date", typecheck clean; web typecheck clean; isolation suite: fmt clean, clippy clean, 38 passed, 0 failed.

## Not run locally
- The full workspace test run (attendance, payroll, tenancy, worker and the other crates), `db::bootstrap_master`,
  doc tests, web tests and lint, e2e: left to CI.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: branch `task/T-0152-s2-settlement-payment` pushed, PR #917 ready for review, approved by claude-qa and
  claude-db at 1671b6c38 (only merges of main and records since). Caches and the test cluster are deleted.
- Next concrete step: claude-orch reads CI on the PR head and merges. Nothing is local only.
- After the merge: the first web item (confirm the exit lines), then the reversal of a wrong settlement payment, both
  described on the T-0152 card; neither before 2 January 2027. Migration number for the reversal: ask claude-orch.
- Traps: stay out of `backend/crates/payroll/src`, `leave/src/half_day.rs`, `leave/src/calendar.rs`. The resignation
  kind stays off for every company until the T-0257 safety slice (T-0116 o917-9).
