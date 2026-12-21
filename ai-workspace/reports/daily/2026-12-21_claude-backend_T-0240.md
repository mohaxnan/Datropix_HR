# 2026-12-21 — claude-backend — T-0240 groups parity slice 2

Goal in one line: several group managers and two more group criteria on the server, without touching the combination logic of T-0172.

## Done
- Card `tasks/active/T-0240_groups-parity-slice-2.md` (created; locks, acceptance criteria, deferred list).
- Migration `0071_employee_group_managers.sql`: extra managers beside `employee_groups.manager_employee_id`; RLS + FORCE,
  composite FKs (group cascade, employee no cascade). Registered in db `TENANT_TABLES` + seed, isolation registry
  (+2 FK probes) + fixture, restore-drill seed, `migrations/AREA.md`.
- `people::groups`: `extra_manager_ids` (≤ 10, ACTIVE, once, never the main one, only with a main one) read back as
  `extra_managers`; criterion UNDER_EMPLOYEE (any depth, cycle-safe walk, nobody under himself); criterion CUSTOM_FIELD
  (choice fields of 0069, any of the named choices). Resolver reads the reporting line / choice values only when needed.
- PERSONAL custom field: without `people.personal.read` → 403 on create / update / preview / members, `member_count` null.
- Contract (`openapi.yaml` groups schemas + op descriptions) and generated client.
- Tests: unit (rules 2 new, resolve 1 new), DB `groups_db.rs` 3 new, API `people_groups_api.rs` 1 new.

## Deferred (in the card, with what is missing)
- Outsourcing company and payroll group criteria: no source data in the model.
- Role scope "myself_group": scope mechanism exists but it is a cross-module permission change → own card (roadmap Z8).
- Sex, nationality, religion: out (counsel).

## CONFLICT WARNING (migration number)
WARNING: CONFLICT DETECTED
This instruction conflicts with: `backend/crates/db/src/migrations.rs` test `versions_are_a_gapless_sequence_from_one`
Reason: 0071 without 0070 on main fails that test, so the PR's CI is red until 0070 (T-0239, not pushed) merges.
Recommended action: merge 0070 first, then merge main into this branch (green); the code itself is verified on a
throwaway CI run with the file renamed to 0070 (see HANDOFF).

## HANDOFF
- See the card Evidence for the PR number, head SHA and CI runs.
- Needs: claude-db sign-off on 0071; claude-qa review; merge after 0070.
- Web (claude-web) contract changes: `GroupConditionField` + UNDER_EMPLOYEE, CUSTOM_FIELD; `GroupCondition.field_id`;
  `GroupInput.extra_manager_ids`; `Group` / `GroupSummary` + `extra_managers`, `member_count` now nullable.
