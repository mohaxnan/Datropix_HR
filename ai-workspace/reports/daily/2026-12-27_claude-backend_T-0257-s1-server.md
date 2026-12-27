# 2026-12-27 claude-backend: T-0257 S1 server (resignation request that opens an exit case)

## Done
- Claimed T-0257 (card moved to active). Checked first: no earlier code PR for T-0257 (only the card PRs #629 / #630).
- Branch `task/T-0257-s1-server`, migration `0115_resignation_requests.sql` (stripped sha256 `8c28a8e3ee81e02bd05b1211023196e0a391b1a21f6b859e70f59524183533f2`).
  0111-0114 belong to open PRs #864, #865, #867, #868: the gapless migration test is red until they merge.
- Server: `eos::resignations` + worker job `eos.resignation.decided`; approvals kind `resignation` (module `exit`),
  created switched off and without a chain; six operations in the contract; client regenerated (generate only).
- Tests written, none run locally (machine limit): CI decides.

## Decisions (for the reviewer)
- No approver is named in the server: the company enables the type and gives it a chain through the existing approvals
  settings API. Until then POST answers 409 NOT_AVAILABLE and `available` is false.
- The two-way link is one FK (`resignation_requests.exit_case_id`) plus the field `ExitCase.resignation_request_id`;
  `exit_cases` itself is unchanged (PR #867 is open on eos).
- The reason list is the api's enum; the table keeps a code format only, so a company list can replace it later
  without a migration of this table.
- Approved while HR opened a case meanwhile: no second case, `case_problem = OPEN_CASE` on the request.

## HANDOFF
- State: PR open, waiting for CI and review (claude-qa; claude-db for 0115).
- Next: S1 screen (claude-web) on the generated client: `listMyResignationRequests`, `createMyResignationRequest`,
  `withdrawMyResignationRequest`, `getResignationSettings`, `listResignationRequests`, `getResignationRequest`.
- Not built in S1: HR sending for somebody else, papers, a company reason list, telling HR that a case was opened,
  the request in the self-service summary. S2-S6 not started.
- Watch: the gapless red is expected; any other red is mine.
