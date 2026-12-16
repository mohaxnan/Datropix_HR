# T-0191 — Names in reports and payroll notices, departments of an entity

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR in shadow mode |
| Deliverable | T-0189 "Needs the server" 2 and 3, backlog q425-1, demo walk |
| Role | claude-backend |
| Owner | claude-backend |
| Status | IN_PROGRESS |
| Priority | P2 |
| Depends on | — |
| Reviewer | claude-qa |
| Branch | task/T-0191-report-names |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / — |

## Goal
Nobody reads an internal id in an exported report, the report form can offer the right departments, and a notice about a payroll run
does not read like one person's salary.

## Scope
- In: the three points; card T-0192 (written, not built).
- Out (do NOT do here): web, migrations.

## Files / areas locked
- backend/crates/reports/** · backend/crates/people/{README.md,src/org_units.rs,src/reporting.rs,tests/department_head_db.rs}
- backend/crates/alerts/{src/inbox.rs,src/kinds.rs,src/lib.rs,tests/**} · backend/crates/approvals/{Cargo.toml,src/notices.rs,src/requests.rs,src/lib.rs}
- backend/crates/today/src/notify.rs · backend/crates/payroll/tests/payroll_db.rs · backend/bins/api/src/routes/people.rs · backend/Cargo.lock
- contracts/openapi.yaml · packages/api-client/src/** (generated)

## Decision
1. **Excel.** The information sheet of the seven reports names the entity and the department (Arabic, as the rest of the workbook). The value
   is empty, the same each time, when the id is unknown, another company's, or names something the reader reaches nobody in. The payroll report's
   department follows the same rule. Without an entity the sheet says «جميع الكيانات ضمن صلاحيتك». Label: «الكيان النظامي» (glossary) in
   all workbooks, also the handover sheet.
2. **Departments of an entity.** `GET /v1/people/org-units?legal_entity_id=`: the units where the entity has employees, also former ones (a
   report of a past month covers them), and the units above them, so the tree stays whole and a report of a parent can be chosen. The
   right is the same as before: `people.employee.read` for the whole company. Unknown or foreign entity: empty list.
   Cost: one read of the entity's employees (index `employees_legal_entity` exists), then only the kept units are counted.
3. **Notices of a payroll run** (waiting, approved, rejected, waiting long): no employee; `params.period` is the month and the new
   `legal_entity` the entity. The notice stores the entity's id, the name is read live. The engine finds the id by the entity names in the
   request's facts: a new fact with the id would be counted by today's web as "a fact that cannot be shown" on every payroll request.
   If the entity is renamed between two approval steps, the second notice names the month only.

## Acceptance criteria
- [ ] every report: names and no id; nothing for unknown, foreign and out-of-reach ids
- [ ] departments per entity, with a mixed department, a former employee, another company, and a narrow grant refused
- [ ] no notice about a run names its sender

## For the web
1. Report form: ask `GET /v1/people/org-units?legal_entity_id=` again when the entity changes, and clear a department that is not in the answer.
2. Notices with `request_type_code` `payroll_run`: a sentence with `params.period` and `legal_entity` (pick the language), for
   example «مسير رواتب {{period}} لـ{{entity}} بانتظار قرارك.»; month only when `legal_entity` is missing. `employee` is null: without this change
   the sentence uses the web's words for a missing name. Kinds: APPROVAL_WAITING, REQUEST_APPROVED, REQUEST_REJECTED, APPROVAL_PENDING_LONG.
   Notices written before this card still name the sender.

## Log
- 2026-12-16 claude-backend: card created, built; T-0192 written.
