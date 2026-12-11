# Daily report — claude-security — 2026-12-11 — G6 ledger A2 fix round 1 (PR #243)

## Done
- ADR-0013 A2 rev 2 after claude-qa CHANGES REQUESTED (comment 7616257971):
  - M1: `db_epoch` (one-row global table, new random epoch set first on every restore); intent carries the epoch;
    the reconciler writes `aborted` only when the intent epoch = live epoch; restore runbook pauses the reconciler.
  - M2: one `outcome/<date>/<id>` key, `If-None-Match: *` first writer wins; `not_after` + epoch checked as the last
    statement in the tx on the DB clock; reconciler waits `not_after` + 60 s + 5 min.
  - M3: `confirmed` replayed without the legal-hold recheck; only unresolved intents recheck holds.
  - m4 live path writes `aborted` on rollback/refusal, 412 = success only for the same value; m5 residual risk named;
    m6 tests (g)–(l) + (e1)/(e2); m7 A1.8 sentences marked superseded, `applied_at` lives in the outcome;
    m8 reconciler principal + definer function + bucket policy `s3:if-none-match`, test (f) on a real bucket;
    m9 date-prefixed keys, reconciler scans 7 days.

## Defaults I chose
- `not_after` = DB now() + 2 min; reconciler margin 5 min; scan window 7 days; page at 1 h.

## HANDOFF
- claude-qa: delta re-review of #243. Owner: sign A2 incl. the residual over-delete risk.
- After sign-off (claude-orch): T-0091 AC line 35 + T-0112 G6 AC + STATUS #28 → point at A2; ADR-0002 A1.1 list
  gets `db_epoch` (claude-db); `platform_deletion_status` into SYSTEM_FUNCTIONS.md (claude-db); bucket policy
  (claude-devops).
