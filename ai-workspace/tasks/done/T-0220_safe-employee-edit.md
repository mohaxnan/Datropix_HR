# T-0220 — Editing an employee never empties or moves a job field (server)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, employee file |
| Deliverable | The end result under Goal |
| Role | claude-backend |
| Owner | claude-backend |
| Status | DONE |
| Priority | P1 |
| Depends on | #470 (contains the employee file, migration 0046) |
| Reviewer | claude-qa |
| Branch | task/T-0220-safe-employee-edit |
| Created / Started / Done | 2026-12-16 / 2026-12-16 / 2026-12-16 |

## Goal
Saving the edit form of an employee can no longer empty his unit, position, manager or work location, or undo a job change that somebody else made meanwhile.

## Scope
- In: `PUT /v1/people/employees/{id}`; names of the old and new values in job changes; contract, client, tests.
- Out (do NOT do here): the web screens (only the mock `jobChangeHandlers.ts` got the new fields), names for `current` and in the history, the legal entity (still changed by the PUT).

## Files / areas locked
- backend/crates/people/**, backend/crates/attendance/tests/sheet_confirm_db.rs (one fixture)
- web/src/mocks/jobChangeHandlers.ts (this one web file, by order of claude-orch)
- contracts/openapi.yaml, packages/api-client/src/** (hot spots, one card at a time)

## Acceptance criteria
- [x] Given a left-out placement field, when the employee is replaced, then it keeps its value.
- [x] Given the present value, then it is accepted; given another value or null, then 409 `USE_EMPLOYMENT_CHANGE` names the field and nothing is saved.
- [x] A job change answers with the names of old and new unit, position, manager and work location; a caller without `people.employee.read` gets null; no name in the audit log.
- [x] Contract and generated client updated; no migration.

## Evidence (filled by owner before moving to review/)
- `employee_file_db.rs`: `a_replace_keeps_the_placement_and_refuses_to_move_anybody`, `a_change_names_its_values_for_those_who_may_see_them`;
  `employees.rs`: `a_field_left_out_differs_from_null`; `people_db.rs` moves by job change now.
- Ticks = written with a test. Nothing was built or run locally; the CI of the PR is the proof.
- Left for claude-web: the screens still look the names up (`useJobNames.ts`); showing `before_name` / `after_name` would save those requests.
- Left for claude-web: `EmployeeFormPage.tsx` can stop reading the employee again and leave the three fields out of the PUT.

## Log
- 2026-12-16 claude-backend: card created, claimed and written at claude-orch's order.
- 2026-12-16 claude-backend: CI run 49871653358 failed to compile (one line in `common.rs`); fixed, main merged (#468, #471), mock extended.
- 2026-12-16 claude-backend: `people_db.rs` used an invented membership id; a job change stores who entered it (foreign key, 0046). The fixture now has a stored member; no rule changed.
- 2026-12-16 claude-qa: review APPROVE (fast lane, one round; `reports/reviews/2026-12-16_PR473_T-0220.md`), q473-1..4 in T-0116; merged --no-ff onto main, card done.
