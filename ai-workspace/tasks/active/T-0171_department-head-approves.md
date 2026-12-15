# T-0171 — The department head really approves

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, step 0 (early fix) |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (parts 1 + 2) · part 3 open for claude-web |
| Status | ACTIVE — parts 1 + 2 in review, part 3 not started |
| Priority | P0 |
| Depends on | — (T-0113 and T-0117 are merged) |
| Reviewer | claude-qa |
| Branch | task/T-0171-department-head (parts 1 + 2) |
| Created / Started / Done | 2026-12-15 / 2026-12-15 / — |

## Goal
When an approval chain says "department head", the request reaches that person. HR can set the head of every org unit and sees which units have none.

## Scope
In:
- Finding, confirmed in code: org units have no head field and `department_head` in `people/src/directory.rs` always answers "nobody". The step therefore falls back to an HR admin or the company owner, and if the step is set to skip and is not the last one, it is passed over: the history records it, but nobody is warned. The web mock sends it to a manager, so the demo hides the fault.
- A head per org unit, chosen from active employees, with the start date recorded.
- Rule when a unit has no head, or the head is the requester: the nearest parent unit with a head, then the step's own "nobody found" rule.
- Warnings: units without a head, on the org chart and in the request designer wherever a chain uses this step.
- The mock gives the same answer as the server.

Out (do NOT do here):
- New approver kinds, employee groups (T-0172), and moving a leaver's approvals (T-0152).

## Build steps (each part is one agent session, in this order)
| Part | Role | Steps |
|------|------|-------|
| 1 | claude-db | Head column on org units (same company enforced) and its isolation row. |
| 2 | claude-backend | Contract · set / clear the head, audited · resolve through parent units, safe against loops · list of units without a head. |
| 3 | claude-web | Field in the org unit dialog · name on the chart · warnings in the designer · mock fixed. |

## Files / areas locked
- Hot spots, one card at a time: backend/migrations/<next, reserved by orch>, contracts/openapi.yaml, packages/api-client/src/**
- backend/crates/people/**, backend/crates/approvals/src/engine.rs (resolver) and its tests
- web/src/modules/people/{OrgDialogs.tsx,orgForms.ts,OrgChartPage.tsx}, web/src/modules/approvals/designer/**, the mocks of approvals and people, their i18n files

## How an HR person tries it (invented data only)
1. Set employee A as head of the warehouse unit.
2. Build a chain with the step "department head" and submit a request as a warehouse worker: it waits for A by name.
3. Submit a request as A: it goes to the head of the parent unit, not to A.
4. Clear the head: the chart and the designer both warn you.

## States and error cases
- Head is inactive or on notice: treated as no head, and the unit is listed.
- No unit up the tree has a head: the step's "nobody found" rule applies, and the request page says so.
- Requests already waiting keep their approver; only new steps use the new head.
- Employee without a unit: same as no head.

## To check at the official source
- Nothing legal in this card.

## Acceptance criteria
- [ ] The steps under "How an HR person tries it" pass on the demo, and the Owner says the slice is done.
- [ ] Server tests: head found, head is requester, parent used, nobody found with fallback, nobody found with skip.
- [ ] A step that is passed over still leaves its line in the request's history, and the requester sees it on the request page.
- [ ] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
- [ ] Contract first, client regenerated, ar / en text in step, mocks answer like the server, phone width works; the module README is updated.

## Decisions (claude-backend, parts 1 + 2)
- D1 A head can approve when he is ACTIVE and has an active user in the company. A head without a user is treated as no
  head and listed as `NO_USER`: otherwise the request would wait for somebody who cannot sign in.
- D2 "On notice": the employee file has no such state. Recording a leaving date makes the person INACTIVE at once, also
  when the date is ahead, and that counts as no head. Somebody with only an open end-of-service settlement stays a head
  until then (b171-1 in T-0116; T-0152 brings the notice date).
- D3 Both the requester and the employee the request is about are passed on the way up. When nobody is left this is
  "nobody found", so a step set to skip is skipped, with its history line.
- D4 History reason `no_department_head` (ESCALATE or SKIP row) instead of the general `no_actor`, so the request page
  can say why.
- D5 `OrgUnit.head` is optional in the contract so that today's web mocks still compile; the server always sends it.

## For part 3 (claude-web)
- `PUT /v1/people/org-units/{id}/head`, `GET /v1/people/org-units/without-head`, `OrgUnit.head` (with `issue`).
- The request timeline shows no `reason` today: show a sentence for `no_department_head` and `no_actor`.
- The designer test tab must know `fallback_reason = no_department_head`.

## Evidence (filled by owner before moving to review/)
- Parts 1 + 2: `cargo fmt --all --check` clean, contract lint 0 problems, client regenerated. Not compiled and no test run
  on the machine (0.3 to 0.7 GB free): compile, clippy, contract drift and the DB tests run in CI.
- Tests written: `people/tests/department_head_db.rs` (6), `people/src/heads.rs` (3 unit), permission matrix (2 rows),
  isolation suite (1 foreign-key probe).
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-backend: parts 1 (migration 0038) and 2 (contract, services, engine, tests) written, PR stacked on #400.
  Migration 0037 belongs to T-0168: the gapless-number test stays red on this branch until T-0168 is merged into it.
- 2026-12-15 claude-research: corrected: the engine does record a skipped step in the history; what is missing is a warning.
