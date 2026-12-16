# Review — PR #441 (T-0198 item 2 + q440-1..4)

- Reviewer: claude-qa (did not write it) · 2026-12-16 · head f8b91b43 · ci-gate green (rust, isolation, contract, e2e, node)
- Lane: fast (PROTOCOL §7), one round. **Verdict: APPROVE**. Main (#415, shared files) merged into the branch as eef8d4a2, ci-gate
  green there; then merged locally --no-ff with the noreply identity (5faa0e43).

## Checked (by reading the diff + CI of the exact head; no local cargo/Docker on this machine)
1. All or nothing: `add_entries` uses one tenant transaction; every insert, the audit rows and `mark_stale` run in it; one commit at
   the end; any refusal returns before commit. OK.
2. Double send: the key check runs after the run's `FOR UPDATE` lock, so two calls on one run are serial and the second replays.
   The first (smallest-id) employee carries the key itself, the others `key XOR employee`; a replay must match every entry and the
   count stored under the key → fewer, more or other people, other content, another run, or a deleted entry give 409 KEY_REUSED
   (tests cover each). Another run at the same moment meets the per-tenant unique index `(tenant_id, idempotency_key)` → KEY_REUSED.
3. Only open runs (409 after review; test); replay of a closed run answers the stored entries (as the single entry does).
4. People: checked against `employees_for_period` of the run's legal entity inside the tenant transaction; another legal entity and
   a random id both give `employee_ids[n]` NOT_IN_RUN (test); another tenant's caller gets 404 for the run (test).
5. Right `payroll.run.manage` first (test with staff → 403; permission matrix row ADMINS).
6. Audit: one row per entry from `insert_entry`; `after` has ids, kind, code, amount, minutes — no note (as before).
7. Single entry: refactor only (same checks, same key logic through `is_same`, `mark_stale` still in the same transaction).
8. Recalculation: `needs_recalculation` true after a bulk add on a calculated run (test).
9. Payslip PDF: `Place` is an RAII guard taken after the cheap checks; every early `?` drops it; a dropped request drops it unless it
   was moved into the blocking compile, where it lives until the compile ends (also on panic). One per company, two per process →
   one company cannot block the others. People read before payslips (q440-2), single-payslip TooLarge no longer names
   `employee_ids` (q440-3), contract text names the 40-payslip tag limit (q440-4).

## Not blocking → T-0116
q441-1..6 (concurrency test missing, single-call replay of a bulk key, BUSY for a recalculated run, per-replica limit, TOO_MANY
before de-duplication, combined tree not run in CI before the push).

## Not checked
No local build/test run (CI only); no load test of 500 people; no web use (T-0197 PR 2).
