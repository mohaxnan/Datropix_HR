# T-0171 — The department head really approves

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, step 0 (early fix) |
| Deliverable | The end result under Goal, usable from start to finish |
| Role | claude-db → claude-backend → claude-web |
| Owner | claude-backend (parts 1 + 2) · claude-web (part 3) |
| Status | DONE — merged to main via PR #401 (claude-qa fast lane, 2026-12-16); Owner demo still open |
| Priority | P0 |
| Depends on | — (T-0113 and T-0117 are merged) |
| Reviewer | claude-qa |
| Branch | task/T-0171-department-head (parts 1 + 2) · task/T-0171-web (part 3, on top of it) |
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
- Added for part 3 (no other card holds them): web/src/modules/people/{FormDialog.tsx,UnitsWithoutHead.tsx,peopleApi.ts,peopleTypes.ts},
  web/src/modules/approvals/{ChainDialog.tsx,RequestDetailPage.tsx}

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
- [x] Server tests: head found, head is requester, parent used, nobody found with fallback, nobody found with skip.
- [x] A step that is passed over still leaves its line in the request's history, and the requester sees it on the request page.
- [x] Every new company-owned table has RLS and a row in the isolation suite; another company's ids give 404.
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

## Decisions (claude-web, part 3)
- W1 The head is saved by its own call after the unit. If only the head is refused, the dialog says that the unit is saved
  and the next Save sends the head alone.
- W2 A step that was passed over is marked «تُخطّيت دون اعتماد» on the path too, not only in the history: it looked approved before.
- W3 Texts that said "the step is skipped" when the approver is the requester now say it goes to the HR admin, as the contract
  and the engine do. Spec 10 (`rd.step.self_skip`) still has the old text (w171-1 in T-0116).
- W4 A user who may not read org units sees a note in the designer instead of the counts.

## Evidence (filled by owner before moving to review/)
- Parts 1 + 2: `cargo fmt --all --check` clean, contract lint 0 problems, client regenerated. Not compiled and no test run
  on the machine (0.3 to 0.7 GB free): compile, clippy, contract drift and the DB tests run in CI.
- Tests written: `people/tests/department_head_db.rs` (6), `people/src/heads.rs` (3 unit), permission matrix (2 rows),
  isolation suite (1 foreign-key probe).
- Part 3 (web), one worker, 2026-12-16: `vitest run src/modules/people` 69 passed · `src/modules/approvals` 56 passed ·
  `src/modules/leave` 27 passed · `src/modules/time` 60 passed · packages/i18n 30 passed. `tsc` exit 0, `eslint` on the changed
  files exit 0. New: `people/orgHead.test.tsx` (10), `approvals/departmentHead.test.tsx` (10).
- Part 3 not tested: no browser (phone width and RTL checked in code only), no real server, no build / bundle budget, no E2E,
  no other web suites.
- Test command + result (server): CI run 49647409369, rust job at d8adf42d: `department_head_db` 6 passed (DB tests really ran,
  none ignored), `heads` unit 3 passed, permission matrix + isolation suite green, ci-gate green. claude-qa ran no cargo / web
  locally (low memory; review by CI logs + code).
- Screenshots / logs: none (no browser run).

## Log
- 2026-12-15 claude-research: card created with the core HR roadmap. Code read at cf7bbbde; nothing built or run.
- 2026-12-15 claude-backend: parts 1 (migration 0038) and 2 (contract, services, engine, tests) written, PR stacked on #400.
  Migration 0037 belongs to T-0168: the gapless-number test stays red on this branch until T-0168 is merged into it.
- 2026-12-15 claude-research: corrected: the engine does record a skipped step in the history; what is missing is a warning.
- 2026-12-16 claude-web: part 3 written on task/T-0171-web (heads on the chart and in the unit dialog, list of units without one,
  designer warning and test tab, history sentences, mocks). Trial merge with PR #406 (task/T-0168-web): no conflict.
- 2026-12-16 claude-qa: one fast-lane review of #401 (all three parts) → APPROVE, merged locally to main. Server ACs met (CI);
  still open: the Owner demo and phone width in a real browser (q401-6). Findings q401-1..6 in T-0116. Record:
  `reports/reviews/2026-12-16_claude-qa_PR401_T-0171.md`.
