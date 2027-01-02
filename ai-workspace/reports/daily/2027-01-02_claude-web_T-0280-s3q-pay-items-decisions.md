# 2027-01-02, claude-web, T-0280 S3q web: the decisions of the pay items page

Branch `task/T-0280-pay-items-decisions-web`, on #1088. What it does: the section "S3q, web" of the card.

## Checks
- typecheck 0, lint 0, words 32 passed, build passed, private paths OK.
- In parts: 1836 passed (payroll, salary, pay settings, people, end of service, components) before the last joins of #1088; after them 183 (end of service, outside run, attendance items), 142 (payslip names and payroll), and on the final head all of `paySettings/items`: 294 passed.
- The whole web suite did NOT run to its end: it was stopped after 2 of 296 files (the machine was at a load of 100, and the review changed the head). In those two files two tests of the run page went over their time: q955-1, and "several values of one fact" in `run/tools.test.tsx`. Neither was run again alone.

## Review rows (q1102-1 to -4), repaired
- q1102-1: a pay group states its switch of an addition or a deduction also while it is locked (null while it follows the company, its own value otherwise), so the payment way of an expense claim and a business trip can be saved. The mock locks as the server.
- Mock beside server for every save of the page: added to the mock: the lock in a pay group (`may_switch`, `switch_lock`, 409), `calculation` NOT_OFFERED, NAME_JOINED on a setting, and a formula of housing saved while housing is off, which the server takes and the mock refused. Attendance items, creating and changing items, loan types, and the loan values of a legal entity: no further gap found by reading.
- q1102-2: the lock in a pay group goes by how the item stands there; going back to a company that has it off is not offered.
- q1102-3, -4: the delete question says "if nobody has used it", and before "turn it off instead" who keeps it.
- q1102-5 comes with the raise web.

## HANDOFF
- Not run: CI, a real server. The pictures are of the mock.
- Wants a look on a real server first: deleting a ready item and putting it back, housing off and then a contract with housing, the example line, a loan value saved while somebody else saves another one.
- Open, not in this PR: tickets and trips in a run (own server slice); the ready loan types cannot be deleted; the heavy test of the run page (q955-1) is with the owner of that page.
- Merge order: #1088, then this one.
