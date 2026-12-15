# T-0171 — The department head really approves

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, step 0 (early fix) |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-db → claude-backend → claude-web |
| Owner | _(unclaimed)_ |
| Status | BACKLOG |
| Priority | P0 |
| Depends on | — (T-0113 and T-0117 are merged) |
| Reviewer | claude-qa |
| Branch | task/T-0171-department-head-approves |
| Created / Started / Done | 2026-12-15 / — / — |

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

## Evidence (filled by owner before moving to review/)
- Test command + result:
- Screenshots / logs:

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-research: corrected: the engine does record a skipped step in the history; what is missing is a warning.
