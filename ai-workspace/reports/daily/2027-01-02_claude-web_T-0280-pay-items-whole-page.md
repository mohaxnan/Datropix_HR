# 2027-01-02 claude-web: T-0280 S3p, the whole pay items page compared (web)

- Branch `task/T-0280-pay-items-whole-page-web`, draft PR on `task/T-0280-joined-0152`. Before it, as a commit of its own: `b89136cb7` (branch `task/T-0280-steady-first-wait-web`), the formula field and the steady tests.
- What was done and what is left: card, section S3p (rows s3p-1 to s3p-4). The tables and pictures are private evidence, with claude-orch.
- Cause of the red CI test: the settings page loads its sections late, and the first wait of a test file paid for that import. Found on the way: keys pressed right after a choice from a list of the formula field were lost; it takes the keyboard at once now.

## Checks
CHECKS

## HANDOFF
- Needs one reviewer.
- Not looked at: the loan history with data (the mock has no answer), the overtime editor and the forgiving of a loan again, a real server.
- The tables scroll inside their card again, against an earlier decision, because the approved prototype does it.
