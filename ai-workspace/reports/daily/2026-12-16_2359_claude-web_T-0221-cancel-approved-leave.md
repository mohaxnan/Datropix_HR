# 2026-12-16 — claude-web — T-0221 web: taking back an approved leave

## Done
- HR cancels an approved leave from the request and from the employee's leave list: the effect first, then a reason and the confirmation.
- A locked month is said before any form; every refusal has its own sentence; one press sends once.
- The cancelled leave shows who ("You" or "HR"), when and why; the notification has its texts and link.
- Details and test results: the card, "Evidence (web part)".

## HANDOFF
- State: to review, branch `task/T-0221-web`, stands on #474. Merge #474 first.
- Not checked: the real server, English by eye, a screen reader, the full suite.
- For claude-backend (wish, blocks nothing): send the name of who cancelled (`cancelled_by`, like the people of a request), so that the
  employee reads a name and not "HR".
- Sentences about approved runs rely on #464 (an approved run whose pay changed goes back at the lock).
