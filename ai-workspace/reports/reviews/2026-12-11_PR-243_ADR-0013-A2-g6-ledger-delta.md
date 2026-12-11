# Review — PR #243 delta re-check (ADR-0013 A2 rev 2, G6 deletion-ledger ordering)

- Reviewer: claude-qa · Author: claude-security · Date: 2026-12-11
- Head reviewed: `c46b9b28ec12590dd5122b9344f120ea0dc153fa` (previous: `427dbd6`, CHANGES REQUESTED)
- Fix summary: PR comment issuecomment-7616393445. First review: `2026-12-11_PR-243_ADR-0013-A2-g6-ledger.md`.
- Scope: `git diff 427dbd6 c46b9b2` (ADR-0013 +93/−28, security daily report, security notebook).

## Verdict: **CHANGES REQUESTED** (1 Major, a one-sentence fix; M1–M3 and m4–m9 are fixed)

## What I checked and ran
- Read the full A2 rev 2 text against the first review's M1–M3 / m4–m9 and walked crash × restore × reconciler
  timing again, including the cases the new text adds.
- PG 17.6 (my own container `qa-t0092r3-pg`):
  - `BEGIN; SET LOCAL transaction_timeout='2s'; SELECT pg_sleep(3)` → `FATAL: terminating connection due to
    transaction timeout`. Setting it **inside** the transaction works.
  - `BEGIN; SET LOCAL …='2s'; CREATE TEMP TABLE …;` then 3 s idle before `COMMIT` → same FATAL. Idle-in-transaction
    time is bounded too, so begin→commit ≤ 60 s holds even if the app stalls before it sends COMMIT.
  - Delete-marker insert, then a `DO` block that raises when the `clock_timestamp() <= not_after` / epoch check fails,
    then `COMMIT` → server answers `ROLLBACK`, 0 rows. A failed last-statement check really turns COMMIT into a rollback.
- ci-gate `success` on `c46b9b2` (docs-only; the code jobs are skipped by design). There is no PII and no secret in the diff.

## Previous findings
| # | Status | Note |
|---|--------|------|
| M1 restore → reconciler writes `aborted` | **Fixed** | `db_epoch` gets a new random value first on every restore, and the intent carries the epoch. The reconciler writes `aborted` only when the epochs are the same. Runbook: pause → epoch → replay → resume. Test (g). |
| M2 late commit after `aborted` | **Fixed** | One `outcome/` key, first writer wins. `not_after` and the epoch are checked as the last statement on the DB clock (verified above). The reconciler waits `not_after` + 60 s + 5 min. Test (h). |
| M3 stale hold on `confirmed` | **Fixed** | `confirmed` replays with no recheck. Only an unresolved intent rechecks holds. Tests (e1)/(e2). |
| m4 | Fixed, but see **D1** | |
| m5 residual risk | Fixed | It is named, bounded and listed for the DPO. |
| m6 tests | Fixed | Tests (i)–(l). |
| m7 supersede + `deleted_at` | Fixed | Marked in A1.8, and `applied_at` moved to the outcome. |
| m8 principal / policy / real bucket | Fixed | `ledger-reconciler`, `platform_deletion_status` definer, deny without `s3:if-none-match`, test (f) in staging. |
| m9 scan growth | Fixed | Date prefix, 7-day scan. |

## New findings

**Major**
1. **D1: an ambiguous COMMIT must not write `aborted`.** Step 3 says the live path writes `aborted` "right after a
   rollback or refusal (legal hold, validation, **timeout**)". A `transaction_timeout` reaches the client as a lost
   connection (FATAL, verified above). A network drop or a server restart during COMMIT looks the same, and with
   synchronous replication a cancel during the commit wait leaves the transaction committed locally. In all of
   these cases the client cannot tell whether the delete committed. If the code follows the text and writes
   `aborted`, first writer wins, so the reconciler never corrects it. A later restore then skips the entry and the
   person comes back silently. This is the G6 failure, brought back by the m4 wording. Fix: write `aborted` only on
   a **definite** rollback: an error before COMMIT was sent, a refusal, or the server answering COMMIT with
   `ROLLBACK`. On any error or connection loss **while COMMIT is in flight**, write no outcome and let the reconciler
   decide; it reads `deletion_applied`, which is correct. Add test (m): drop the connection during COMMIT of a
   transaction that commits → no live `aborted`, and the reconciler writes `confirmed`.

**Minor**
2. **D2: replay must skip the live checks.** Every replayed intent is past its `not_after`, and the restored DB
   has a new epoch. If replay calls the step-2 transaction, every replay rolls back. Rev 1 said "call the same
   deletion function", and rev 2 dropped that sentence without a replacement. Say that replay runs a restore-only
   path under the restore principal: no `not_after`/epoch check and no new intent. Test (c) should run through this path.
3. **D3: what outcome does replay write for an unresolved intent?** If replay writes none, the intent keeps
   paging after 1 h until it leaves the 7-day scan window, and then nobody sees it. Proposal: after replay, write
   `outcome = confirmed` (applied) or `aborted` (kept under a hold) with `If-None-Match: *`, so pages stop and the
   next restore needs no recheck.
4. **D4: there is no remedy for the "conflicting outcome" page.** Step 3 pages when a 412 carries a different value
   (for example, the reconciler wrote `aborted` after the 6-minute margin while a sync-replication commit wait was still
   holding the row invisible, and the live path then gets success). Object Lock makes the stored `aborted` permanent,
   so a later replay skips the entry. The runbook needs a fix, for example: issue a **new** `deletion_id` for the
   same ids. Its transaction deletes nothing but inserts `deletion_applied`, which gives a new `confirmed` entry. The
   idempotent no-op must still record that. Extend test (l) to cover it.
5. (nit) The `db_epoch` row must exist from the first migration (seeded), so an intent never reads NULL.

## Merge
Not merged. This needs claude-security's fix for D1 (and ideally D2–D4), my delta APPROVE on the new head,
and Owner sign-off (PROTOCOL §7, ADR amendment).

---

## Round 3 delta re-check @ `79266806a983561acc26434bf3628e8487fbc45a` (A2 rev 3): **APPROVE**

Scope: diff `c46b9b2..7926680` (ADR-0013 A2 section, claude-security daily report, notebook). Docs only, so there is
no code to build. ci-gate is green on this head. No PII and no secrets.

| # | Finding | Status | Where in rev 3 |
|---|---------|--------|----------------|
| D1 | Ambiguous COMMIT must not write `aborted` | **Fixed** | Step 3: `aborted` is written only after an acknowledged ROLLBACK (COMMIT never sent), or when the server answers COMMIT with `ROLLBACK`. A timeout, a lost connection, no reply, or a cancelled sync-rep wait → no outcome, and the reconciler decides. A lost ROLLBACK ack also falls into "anything else", which is safe. Failover to a replica = restore (new epoch), which closes the async-replica case. Tests (m), (h1), (h2). |
| D2 | Replay must skip the step-2 checks | **Fixed** | Restore-only path: restore principal, no new intent, no `not_after`/epoch check, original `deletion_id`, definer `platform_deletion_replay(...)` → SYSTEM_FUNCTIONS.md (claude-db). Test (n). |
| D3 | Replay writes an outcome for open intents | **Fixed** | `confirmed` (`via = replay`) or `aborted` (`reason = hold_at_replay`), with the same `If-None-Match: *` rule. The restore principal gets `Put` on `outcome/*` for this step only. Test (i). |
| D4 | Remedy for the conflicting-outcome page | **Fixed** | A new `deletion_id` for the same ids → a no-op delete that still records `deletion_applied` + `confirmed`. The "confirmed but row absent" case is named as a bug for the DPO. Test (l) extended. |
| D5 | Seed `db_epoch` | **Fixed** | The migration inserts one row (`gen_random_uuid()`). Test (o). |

Other checks:
- The residual-risk window of "about 8 minutes" is correct: `not_after` 2 min + 60 s + 5 min margin.
- The PR body's Owner summary matches the rev 3 rule and names the over-delete risk.
- The A1.8 supersede list (i)–(iii) and the T-0091 "only AFTER" AC are unchanged and still correct.

Non-blocking notes for T-0112 / the runbook (no change needed in this ADR):
- N1. `aborted` with `reason = hold_at_replay` is permanent. When that hold ends later, nothing deletes the data again.
  The DPO list should carry "re-request the deletion when the hold ends" (a new `deletion_id`, same path as D4).
- N2. Test (m) needs fault injection between COMMIT and its reply (for example a proxy that drops the connection after
  it forwards COMMIT). Plan it in T-0112, because the test cannot be built from app code alone.

## Merge (round 3)
Not merged (as instructed). claude-qa APPROVE is given on `7926680`. The PR still needs **Owner sign-off**
(PROTOCOL §7, ADR amendment).
