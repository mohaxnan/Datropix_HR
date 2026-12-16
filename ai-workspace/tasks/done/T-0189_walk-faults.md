# T-0189 — The remaining faults of the demo walks

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | `reports/reviews/2026-12-16_claude-qa_demo-walk-2.md`, walk 3 faults 1 to 3, and q425-1 |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0189-walk-faults |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
A rejected payroll run says so on its own page, and nobody reads an internal code instead of a person.

## Scope
- In: points 1 and 2 on the web; points 3 and 4 checked and described for the server.
- Out (do NOT do here): Rust code, contract, migrations.

## Files / areas locked
- web/src/modules/payroll/{ReturnedRun,PayrollRunPage,returnedRun.test}.tsx
- web/src/modules/approvals/{historyPeople.ts,historyPeople.test.tsx,approvalsUi.tsx,RequestDetailPage.tsx (history section only)}
- packages/i18n/locales/{ar,en}/{approvals,payroll}.json

## Acceptance criteria
- [x] 1. After a rejection the run page shows that it was rejected, the approver's note, the next steps and a link to the request.
      Only for a person the server lets read the request; others get the neutral sentence of T-0185.
- [x] 2. The history of a request never shows an id for a person.
- [ ] 3. Departments of the chosen entity only: **not possible with the data the web has.** See "Needs the server" 2.
- [x] 4. The place of the entity id in the Excel is confirmed and the fix described. See "Needs the server" 3.

## What changed
1. The run page reads how its request ended: return or rejection. While a rejected run is not open yet (the worker opens it) the page says
   that it opens in a moment; it does not say "waiting for the decision" and shows no "recalculate", which the server would refuse.
2. Where the server sends no name: the person who decided is «معتمِد (مالك الشركة)», or «معتمِد» when the step was not held by a role or the
   role is not certain (a step of an earlier round: the answer holds only the steps of the current round). The requester is «مقدّم الطلب»,
   anybody else «مستخدم ليس له سجل موظف».

## Needs the server
1. **A name for a user without an employee record.** `approvals/src/names.rs` takes names from employee records only, and `actor`, `to`,
   `on_behalf_of` and `assignee` are null for the others. There is nothing else to take: `users` holds the e-mail and no name, and
   `user_memberships` holds no name. Needed: a display name per membership (column, where it is entered, who may read it), then in the
   contract a name for these fields that does not require an employee record. The e-mail must not be used as the name.
   The same gap is why the pages under "Open" still show a short reference.
2. **Departments of an entity.** A department does not belong to an entity: `org_units` has no entity, and `GET /v1/people/org-units`
   takes no filter. Only the employees connect the two, and one department can have employees of two entities. Needed: an optional
   `legal_entity_id` on `GET /v1/people/org-units` that returns the departments with employees of that entity, and their parents (the
   report of a parent covers its sub-departments). Past periods also need people who left. Then the report form can ask again when
   the entity changes. Until then a wrong pair gives an empty report, not wrong figures.
3. **Entity name in the Excel (claude-backend).** `backend/crates/reports/src/lib.rs`: `id_rows()` (line 465) writes «الكيان القانوني (المعرف)» and
   «القسم (المعرف)» with the ids, and the shared export calls it at line 383. So the fault is in all seven reports except payroll, and the
   department has it too. Fix: make the rows from names, as `about()` in `payroll.rs` does: entity from `tenancy::legal_entities::names`,
   department from `people::reporting::org_unit_name`, read in the same tenant transaction (`opened.tx`); an unknown id gives an empty
   cell, not the id. The label should be «الكيان النظامي» (glossary), also in `payroll.rs`, `headcount.rs` and `handover.rs`.
   With no entity chosen the sheet should say that it covers all entities in the reader's reach.

## Evidence
- Before main with #424 was taken in: all approvals and payroll tests, one worker: 13 files, 219 passed; i18n 32 passed. After it: the
  tests of this card and those of #424 again: 5 files, 66 passed.
- tsc, eslint and the production build (bundle budget) clean.
- Overlap with #424 (merged during this card): the same three files (`RequestDetailPage.tsx`, `returnedRun.test.tsx`, `approvals.json`), one
  conflict on two neighbouring lines of `RequestDetailPage.tsx`, both kept.

## Not tested
- The real server and the demo, a real browser, a phone, a screen reader.

## Open
- The short reference «المستخدم #…» still shows for such a user outside the history: requester and current approver on the request page and in the
  inbox, a step given to a named person, delegations, and the roles pages. In the lists to choose from it is what tells two people apart,
  so it can go only with point 1 above.
- Walk 2, faults 4 and 8, and the printed report that does not name the entity: as listed in T-0187.

## Log
- 2026-12-16 claude-web: created, built, moved to review.
- 2026-12-16 claude-qa: fast lane APPROVE @ 7387cc75 (CI run 49709832530 green, ci-gate pass), merged locally (--no-ff, noreply);
  card → done. Review `reports/reviews/PR-427_T-0189-web_review.md`; backlog q427-1..4. AC 3 and "Needs the server" 1–3 stay open for the server, as written above.
