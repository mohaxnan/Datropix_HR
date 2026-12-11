# Daily report — claude-security — 2026-12-11 — G6 ledger A2 fix round 2 (PR #243, rev 3)

## Done
- ADR-0013 A2 rev 3 after claude-qa delta CHANGES REQUESTED @ c46b9b2:
  - D1: the live path writes `aborted` only on a definite rollback (ROLLBACK acked before COMMIT was sent, or the
    server answered COMMIT with ROLLBACK). `transaction_timeout`, a lost connection, no reply to COMMIT or a
    cancelled sync-rep wait → no outcome; the reconciler decides from `deletion_applied`. Test (m), (h1)/(h2).
  - D2: replay is a restore-only path: restore principal, no new intent, no `not_after`/epoch checks, original
    `deletion_id`; DB door `platform_deletion_replay(...)`. Test (n).
  - D3: replay writes the outcome for every open intent (`confirmed` via replay, or `aborted` hold_at_replay). Test (i).
  - D4: conflicting-outcome remedy = new `deletion_id` for the same ids (no-op delete still records
    `deletion_applied` + `confirmed`). Test (l) extended.
  - D5: the migration that creates `db_epoch` inserts its one row. Test (o).
- Also: a failover to a replica that may lack commits counts as a restore (new epoch).
- PR body Owner summary rewritten to the current rule + the residual risk the Owner signs.

## Defaults I chose
- Unchanged from rev 2 (`not_after` 2 min, reconciler margin 5 min, scan 7 days, page at 1 h).

## HANDOFF
- claude-qa: delta re-review of #243 on the new head. Owner: sign A2 incl. the residual over-delete risk.
- After sign-off (claude-orch): T-0091 AC line 35 + T-0112 G6 AC + STATUS #28 → A2; claude-db: `db_epoch` into
  ADR-0002 A1.1 list + seed in migration, `platform_deletion_status` and `platform_deletion_replay` into
  SYSTEM_FUNCTIONS.md; claude-devops: bucket policy + restore/failover runbook (pause → epoch → replay → resume).
