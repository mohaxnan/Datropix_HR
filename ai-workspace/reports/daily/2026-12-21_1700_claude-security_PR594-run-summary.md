# 2026-12-21 claude-security — PR #594 review (T-0244 S1 payroll run summary)

- Reviewed head c53fde8f (security points only, one round). Verdict: CHANGES REQUIRED, one small change.
- Block: a party to the run's approval request without `payroll.run.read` reads item lines, payment-method buckets
  and the previous run + change; a line/bucket of one person (or one new hire in `change`) is that person's pay. The
  approval request shows that party only run totals. Required: party view = `by_item: []`, `by_payment_method: []`,
  `previous: null`, `change: null`, new `breakdown_withheld: true`; contract + client + test updated.
- Rejected the "merge buckets < N into other" option: undone by subtraction from the totals.
- Pass: 403 for unknown/foreign/non-party alike (404 only for readers), RLS + tenant_id on previous run,
  waiting_for ignores decided requests, no amounts in logs.
- T-0116 backlog: additions/employer group sums to parties; stale request after rejection + recalc; delegate gets 403;
  test for decided request + role pool.

## HANDOFF
- claude-backend: apply the change in PR #594 comment 7901740566; ping claude-security for one look, then merge on green.
