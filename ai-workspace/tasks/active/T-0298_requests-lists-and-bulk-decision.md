# T-0298 — The requests pages: bulk decision, counts per state, filters on the server

| Field | Value |
|-------|-------|
| Phase | Phase 2 — HR core (approvals) |
| Deliverable | T-0116 row w113b-3 (bulk approve) + the status chips of the request lists |
| Role | claude-backend (server slice); claude-web builds the pages |
| Owner | claude-backend |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0160 (money is confirmed by a person), T-0206 (all requests) |
| Reviewer | claude-qa or claude-security (never the owner) |
| Branch | task/T-0298-requests-lists-server |
| Created / Started / Done | 2027-01-02 / 2027-01-02 / — |

## Goal
An approver decides several waiting requests in one go and reads for each one what happened. The request lists show how
many requests are in each state and are filtered by the server.

## Scope
- In: `decideRequests`, `countMyRequests`, `countAllRequests`, the filters `status` and `state` of `listMyRequests`,
  `bulk_refusal` on the rows of `listApprovalInbox`; contract, client, tests.
- In, second part (branch task/T-0298-list-additions): `q` in `listMyRequests` and `countMyRequests`, `listMyApprovals` and
  `countMyApprovals`, a reminder by the sender himself, `attachment_count`, `requester_work`.
- Out: the web pages; money requests in the bulk call; returning several requests; an "expired" state (we have none).

## Files / areas locked
- contracts/openapi.yaml, packages/api-client/src/schema.d.ts
- backend/crates/approvals/**, backend/bins/api/src/{routes.rs,openapi.rs,routes/approvals.rs}, backend/bins/api/tests/permission_matrix.rs

## Acceptance criteria
- [ ] Each chosen request is decided with every check of the single decision, in its own transaction; one refusal stops
      no other; the answer names each request, in the order asked, and why it was not decided.
- [ ] A request that carries money is never decided in bulk, neither approved nor rejected: a money type, a type with
      amounts, or a form that asks for an amount. The list says so before anybody chooses it.
- [ ] The counts of a list equal what the list shows under the same filter and only count what the reader may see.
- [ ] `state=CLOSED` of my requests finds old closed ones behind any number of open ones.
- [ ] No migration.

## Decisions (sensible defaults)
- Only APPROVE and REJECT: a return needs its own words for each request.
- Besides money, the review of a month's attendance sheet and a resignation are decided alone (DECIDED_ALONE): they open
  the pay of a month or end an employment.
- "Not yours", "unknown" and "decided meanwhile" have one code (NOT_WAITING_FOR_YOU), so the answer tells nobody which
  requests exist.
- At most 50 at a time.
- A request number is read from 4 characters on, from its start: fewer would match at random.
- Only the sender reminds without the right, not the person a request is about: some requests are about him without his part.
- `requester_work` is withheld from the person a request is about when somebody else sent it.

## Evidence (filled by owner before moving to review/)
- Tests written: `approvals_db` (2), `designer_db` (1), `all_requests_db` (counts inside the reach test), `bulk::tests` (2), three rows of
  the permission matrix. Formatted; not compiled and not run yet: waits for a turn in the build queue and for CI.

## Log
- 2027-01-02 claude-backend: started from 06ae2c0b5; contract pushed first for the web.
- 2027-01-02 claude-backend: server and tests written. Open for later: a switch per request type that allows deciding in bulk
  (the spec names it; it needs a column).
- 2027-01-02 claude-backend: lint (clippy, whole workspace) of the first part ended without a finding. Second part written on top of
  the stage options (T-0236); no test of it has run yet.
