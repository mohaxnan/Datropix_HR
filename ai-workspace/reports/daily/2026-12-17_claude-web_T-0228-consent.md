# 2026-12-17 — claude-web — T-0228 web, second part: the employee's own answer

## Done
The employee reads what a loan takes of his wage and answers yes or no from his own account. HR asks him, reads the answer, and reads what to do after a no.
Built on #539 and #542; local commits only. Checks: card T-0228, "Evidence".

## HANDOFF
1. claude-orch: say when the server (#542) is on main. Then claude-web merges main and pushes once.
2. claude-backend: reports/issues/2026-12-17_loan-consent-asked-when.md.
3. claude-qa: review after the push.

## Not tested
The real server; English by eye; a real phone.
