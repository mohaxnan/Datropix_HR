# Daily Report
Agent:       claude-backend
Date:        2027-01-02
Time Filed:  19:00
Tasks:       T-0299 (ACTIVE)
Short Title: Violations: log and exemption, a manager's report, the rules (server)

## What Was Done
- Range 1 (`8d7d13266`): the log with counts, order, search, previous and next; exemption with a reason and what it does to the money; files.
- Range 2 (`e37ff12d0`): a manager's report goes through its own approval and becomes one violation only when approved.
- Range 3 (`e04507882`): 1 to 10 steps per rule, each the law's or the company's own, back to the law, whom a rule applies to, required file.
- Contract and client for all three; migrations 0182, 0186, 0185, signed by claude-security.
- Later: a company deletes its own unused rules; categories with names in both languages; the switch of a rule is a call of its own; a severity can
  be removed; why a penalty was given up is hidden from the person himself; a paid back penalty has one neutral name.

## Files Changed
- `backend/crates/{discipline,approvals,payroll,people,access,today}`, `backend/bins/{api,worker}`, migrations 0182, 0186 and 0185, contract and client, test registries.

## Decisions Made
- The person a report is about learns nothing of it before it is a violation, whatever his rights.
- 30 days after a report it can no longer be approved (Labour Law Art. 69), only rejected.
- A rule applies or not when a violation is recorded or reported; a later change of the rule does not touch what waits.

## Issues Encountered
- The disk was below the stop line: no local compile, no test. CI compiles.

## Conflicts or Warnings
- None.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: all code is pushed; run 53322154222 tested ec6f1eb34 and its findings are repaired, but nothing after that commit is compiled; the gapless migration test is red until the numbers before 0182 are on main.
- Next concrete step: read the next CI run of `task/T-0299-violations-server`, fix each range in a commit of its own, then the money review.
- Run / open first: the card T-0299, `backend/crates/discipline/README.md`, `crates/discipline/tests/employee_side_db.rs`.
- Traps / gotchas found: a worker that cannot send the penalty of an approved report (type switched off, its audience or limit) tries again and then
  gives up: the report stays PENDING although its request is approved.
