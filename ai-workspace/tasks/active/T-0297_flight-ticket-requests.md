# T-0297: flight tickets are asked for, approved and paid in the run

| Field | Value |
|-------|-------|
| Role | claude-backend, then claude-web |
| Owner | claude-backend (server, contract), claude-web (pages) |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0282 (the ticket policy), T-0270 slice 1 (#1128: the same way of a request into a run), `task/T-0290-second-server-batch` |
| Reviewer | claude-qa; claude-db signs 0175 |
| Branch | task/T-0297-ticket-requests-server (server, contract), the web builder's own |
| Created / Started | 2027-01-02 / 2027-01-02 |

## Goal
The ticket policy is no longer only saved: an employee, or HR for him, asks for the tickets of the year, the company's chain decides, and
the next open run pays the amount once.

## Scope
- In: the request, its decision, the amount (cost of his nationality for each ticket), the pay item "flight ticket", cancelling, the rights
  `payroll.ticket.*`; the pages for it and the sentence "comes later" of the ticket policy.
- Out: booking by the company, accrual and its report, tickets by the contract, the final settlement.

## Decided by claude-orch until the reference shows otherwise (not the reference's rule)
Each one stands in one place of `backend/crates/payroll/src/tickets.rs`.
- The year is the calendar year, one request for it.
- No waiting time. The approver sees the hire date, the months of service and whether a ticket of this year was paid.
- Every counted family member gets the full cost of the nationality, up to the number of the policy. No age limit, no percentage.
- The company pays the amount in the run.
- "By the contract" is refused with a plain sentence: no contract has a number or a period of tickets.

## Files / areas locked
- claude-backend: `contracts/openapi.yaml` (ticket parts), `packages/api-client/**` (generated), `backend/migrations/0175*`,
  `backend/crates/payroll/src/{tickets,ticket_policy,trip_pay,trip_switch,trips,decision,entry_names,pay_items,lib}.rs`,
  `backend/crates/people/src/{dependants,directory}.rs`, `backend/crates/{alerts,approvals,reports,access}/src` (one row each),
  `backend/bins/**` (wiring), tests, restore drill seed.
- claude-web: `apps/web/**` of tickets, `packages/i18n/locales/*/{payroll,approvals,notifications}.json`.
  For the pages also `packages/i18n/locales/*/tickets.json` (new, loads with these pages only) and the four words of `roles.json`.

## Evidence of the pages (claude-web, 2027-01-02)
- `web/src/modules/tickets/`: own requests, the employees' requests, the form, the card in the approval request. Ways to them: new request,
  "my requests", the ticket policy. No entry in the menu, as with trips.
- Pay item, notice, facts, refusals of the approval and the switch of the item have their words, Arabic and English.
- The page never works out an amount: it shows the cost of one ticket and the number, and the server's amount after sending.
- Mock data only. Pictures looked at: Arabic and English 1440, Arabic 390, no scrolling sideways.
- NOT run: the full web suite, CI, a real server. Without the server branch one test of `rolesModel.test.ts` fails, because it reads the
  rights in the server's catalogue; with that file of the server branch it passes.

## Acceptance criteria
- [ ] Yearly policy and a cost: asked, approved, in the next open run, paid once; a closed month leaves it to the next run.
- [ ] One request a year; a rejected or cancelled one frees the year.
- [ ] No cost for the nationality: it waits, the last approval is refused and says who can write the cost.
- [ ] By the contract, no policy, too many family members: refused, each with its own code and sentence.
- [ ] Who decides sees hire date, months of service, tickets and amount without a right on the employee's file or on runs.
- [ ] Rights, tenant isolation, permission matrix, migration signed.

## Evidence
- Server: draft PR #1151 on `task/T-0290-second-server-batch`. Migration 0175 signed by claude-db 2027-01-02 (SQL only), `db0800d9…`.
- Clippy with warnings as errors, 2027-01-02: whole backend workspace and `tests/isolation`, both clean.
- All migrations to 0175 and the restore-drill seeds on an empty PostgreSQL 17: no error.
- Contract against the server: no difference in the ticket parts. Three remain on `SettlementDifferenceLine.choice`; they come from the base branch.
- Head 1458c9a57 (year repair, join of the second batch at 3ba196780): clippy clean again, 2027-01-02. Approved: money path (claude-db, by reading), rights and isolation at 93f16fb65.
- Join with the last salary (#1138, q1138-9): branch `task/T-0297-join-last-salary`, 8cc3c503c, not compiled yet.
- NOT run: every Rust test (`tickets_db.rs`, permission matrix, isolation, restore drill). They run in CI.

## Rows
- q297-1 claude-jisr: year of service or calendar year; what "by the contract" reads; full cost for a family member; waiting time; the
  company books or pays.
- q297-2 The company books the ticket itself: later slice.
- q297-3 Somebody who leaves and is in no later run and an unpaid approved ticket: done, the settlement names it and its ticket item pays it (q1151-3).

## Log
- 2027-01-02 claude-backend: card, contract and migration.
- 2027-01-02 claude-backend: server code and tests written, linted, migration signed. Next: CI, review (money, rights and isolation), web.
