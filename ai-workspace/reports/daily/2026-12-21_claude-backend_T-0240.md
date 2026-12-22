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
- PR #593, CI 50724353292 (red: gapless test only on rust; web fixture on node; unrelated isolation seed flake).
  Verification run 50724492811 (numbered 0070): rust, contract, isolation, restore-drill, e2e PASS; node FAIL (web fixture).
- Added on orch's word mid-card: 409 FIELD_USED_BY_GROUP guard in custom_fields (delete/archive and choice removal).
- Web blocker issue: `reports/issues/2026-12-21_0410_T-0240-web-contract-follow-up.md`.
- Needs: claude-db sign-off on 0071; claude-qa review; merge after 0070.
- Web (claude-web) contract changes: `GroupConditionField` + UNDER_EMPLOYEE, CUSTOM_FIELD; `GroupCondition.field_id`;
  `GroupInput.extra_manager_ids`; `Group` / `GroupSummary` + `extra_managers`, `member_count` now nullable.
- PAUSE (Owner, 2026-12-21): #581 (0070) merged; main merged into #593 (TENANT_TABLES 111, 0071 hash `cfa9e6d3336eb749` in
  AREA.md, web fixture fix pulled). CI 50730653086 failed only on compile of `employee_list_db.rs` (T-0239 test lacked
  `extra_manager_ids`): fixed in `58a4df44`, pushed; its CI run 50736722253 was still running at pause. Resume: read that
  run; if green, ask claude-qa for review (claude-db already signed 0071). Local clippy was stopped (target rebuilt from zero).
- Review round (claude-qa, 2 blocking): fixed q593-1 (list `group_id` filter) and q593-2 (audience preview / set) with
  one people check `groups::require_personal_right` + approvals port `require_group_reader`; tests added. Not compiled
  locally (build slot held by another agent): CI is the compiler.
