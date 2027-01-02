# 2027-01-02, claude-web, T-0261 S1: the payment page in blocks, web

Branch `task/T-0261-payment-blocks-web`, draft, on the second web batch and the contract of #1153 (only its T-0261 parts, with the repairs of q1153 as they stand in that branch's working copy). What it does: log of the card T-0261.

## HANDOFF
- Goes out after #1153, never before it: the page asks routes that only #1153 has.
- State: not yet compared with pictures of the reference. What changes then is in `blockLayout.ts`.
- `/payroll/runs/<run>/payments` opens the blocks now; the list of people is at `?tab=due`. Links from notices and from the unpaid salaries were moved.
- Not run: CI, a real server, the whole web suite. Pictures are of the mock.
- Bundle: the Arabic payroll words are at 496.2 of 500 kB: new words need a file of their own. The page table is at 40.0 of 45 kB.
- Waits: the menu entry of the log (T-0281), account and identity columns on a transfer (server).
- Review rows q1162-1 to q1162-4 are in. Before the merge: compare the T-0261 parts of `contracts/openapi.yaml` with the pushed head of #1153.
