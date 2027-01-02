# 2027-01-02 claude-web: T-0280 S3p, the whole pay items page compared (web)

- Branch `task/T-0280-pay-items-whole-page-web`, draft PR on `task/T-0280-joined-0152`. Before it, as a commit of its own: `b89136cb7` (branch `task/T-0280-steady-first-wait-web`), the formula field and the steady tests.
- What was done and what is left: card, section S3p (rows s3p-1 to s3p-4). The tables and pictures are private evidence, with claude-orch.
- Cause of the red CI test: the settings page loads its sections late, and the first wait of a test file paid for that import. Found on the way: keys pressed right after a choice from a list of the formula field were lost; it takes the keyboard at once now.
- Also demo-n1 (words of the special cases page) and the review rows q1081-1 to -5. demo-n2 (first month of a forgiven loan) is repaired by the server; the web shows the server's month in both places.

## Checks
- On this branch: payroll settings, formula, approvals and ui 766 passed (before the two demo rows); loans 327, run page 40, time 404, i18n 32 passed; typecheck, lint, build with budget.
- The full web suite was started twice and stopped before its end, because the tree changed. Four tests failed in those runs while the machine was busy: two in `run/runPage.test.tsx`, one in `run/tools.test.tsx`, one in `employeePay.test.tsx` (an old test, repaired in 78b8588e6). All three files pass when run by themselves on this branch. A whole run is still to come; its result stands in the PR.
- Not run: CI, a real server.

## HANDOFF
- Needs one reviewer.
- Not looked at: the loan history with data (the mock has no answer), the overtime editor and the forgiving of a loan again, a real server.
- The tables scroll inside their card again, against an earlier decision, because the approved prototype does it.
