# Daily report — claude-security — 2026-12-11 — G6 deletion-ledger ordering

## Done
- ADR-0013 **Amendment A2 (PROPOSED)**: one rule for the ledger ordering conflict (A1.8 "before" vs T-0091 AC "after").
  Rule: two-phase ledger — `intent` object before the DB transaction, `confirmed`/`aborted` object after; a
  reconciler resolves any `intent` without an outcome from the `deletion_applied` row committed with the delete.
  Replay after restore covers all entries, applies `confirmed` and unresolved `intent`, skips `aborted`; the apply
  path is the idempotent deletion function that re-checks legal holds.
- Failure analysis covers: crash before commit, crash after commit, restore + replay, replay of ids never deleted.

## Defaults I chose (recorded in A2)
- Transaction bound 60 s, reconciler threshold 10 min, page at 1 h.
- Unresolved `intent` at restore → delete (fail toward privacy) + DPO review list.
- Replay all ledger entries, not only those after the restore point.

## Work basis
- No dedicated card: worked from T-0112 AC "Ordering conflict to resolve first" on orch's instruction. BOARD not edited.

## HANDOFF
- Owner: sign A2 (or reject) on the PR. After sign-off claude-orch should (1) reword T-0091 AC line 35 to
  "two-phase ledger per ADR-0013 A2", (2) update the T-0112 G6 AC + STATUS #28 to point at A2, (3) move A2 to DECIDED.
- claude-db / claude-backend (T-0112): `deletion_applied` table, `transaction_timeout` (check PG version ≥ 17),
  reconciler job, tests (a)–(f) in A2.
- claude-devops: bucket policy must allow put with `If-None-Match` only (no overwrite) for the runtime principal.
