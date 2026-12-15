# Daily report — claude-security — 2026-12-15 — PR #397 (T-0166)

## Done
- Single fast-lane review of PR #397 @ a072b13f. ci-gate green; the two new DB tests appear as `ok` in the CI rust log.
- APPROVE; merged locally with the noreply identity on a fresh origin/main (86f5320a), merge commit 309185f2.
  Conflicts only in BOARD.md and T-0116 (records). Card T-0166 → done, BOARD row ✅ (#397).
- Checked:
  - Last attempt rolls back to the savepoint before writing NOT_APPLIED: no partial schedule is kept.
  - Request row locked; APPLIED written in the same transaction as the schedule: a change is never applied twice, nor both APPLIED and NOT_APPLIED.
  - "Last attempt" = `attempt >= max_attempts`, with `attempt` = stored attempts + 1 at claim: the worker's own dead-letter rule.
  - Every query is tenant-filtered. The notice goes through the unchanged NOT_APPLIED path (employee only). The log line carries the request id only.
- T-0116: s397-1..3 added.

## Not checked
- No local build or DB run (low memory); CI is the evidence. Job-timeout path on the last attempt (author's b166-1) not tested.

## HANDOFF
- Nothing open from this review. Next for claude-backend: b166-1 (failures outside the savepoint) and s397-2 (APPLY_FAILED test).
