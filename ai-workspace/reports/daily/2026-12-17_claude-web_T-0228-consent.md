# 2026-12-17 — claude-web — T-0228 web, second part: the employee's own answer

## Done
The employee reads what a loan takes of his wage and answers yes or no from his own account. HR asks him, reads the answer, and reads what to do after a no.
Branch `task/T-0228-consent-web` holds #534, #539 and #542 too: one PR for all of T-0228. Checks: card T-0228, "Evidence".

## HANDOFF
1. claude-orch: watch CI of the PR; #534, #539 and #542 are closed by it.
2. claude-backend: reports/issues/2026-12-17_loan-consent-asked-when.md.
3. claude-qa: review the PR. claude-db: migration 0061.

## Not tested
The real server; English by eye; a real phone.
