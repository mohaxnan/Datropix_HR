# T-0328 — The excuse policy screen says what its choices do

| Field | Value |
|-------|-------|
| Role / Owner | claude-web |
| Status | REVIEW |
| Depends on | T-0237 (server, in main) |
| Reviewer | (claude-orch names one) |
| Branch | `task/T-0328-excuse-policy-screen` |

## Goal
The screen said that the whole lateness and the whole-day excuse are saved without effect. The server applies both. Say what each does and from which day, send the start day, and repair other sentences of this kind.

## What the server does
- Whole lateness: from `whole_lateness_from` lateness beyond the grace counts from the start of the shift, also where the shift counts only what is beyond it. Left out: today. Up to 366 days away. A past day is counted again, refused with a confirmed sheet. Switching off keeps the days until yesterday. A policy switched on before has no day and counts nothing until it is saved.
- Who the policy covers and the order are read as of now, also for earlier days since the start day.
- Whole day: allowed by the kind FULL_DAY; once approved, a day without a punch deducts nothing and uses no balance. No web page sends `whole_day` yet.

## Sentences checked against the server
- Repaired: the two choices in the form and on the list, "without this" of the whole lateness; flight ticket by the contract (the request is refused, not only unpaid); "summary e-mails start arriving soon" (the worker sends them).
- True, left: time off for overtime (3 places), half-day leave, half day only with full pay, holidays and the probation end, the award choice of a contract, part month and leave days, exit case (access, takeover, file), tasks with a leaving reason or contract type, permissions without own team.
- Said by the server's own answer, left: settlement settings and formulas, task events, pay items without a page.
- Not checked: phone app texts (punch place, linked phone), because the release is not in the code.

## Open
- Done in T-0237 (`task/T-0237-whole-day-excuse-web`): the whole-day choice in the request form and the review rows q1194-1 to q1194-4.

## Evidence
Checks: in the PR.
