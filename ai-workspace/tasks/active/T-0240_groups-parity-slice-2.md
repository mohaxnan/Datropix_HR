# T-0240 — Employee groups, parity slice 2: several managers, more criteria

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR features · `phases/ROADMAP_CORE_HR.md`, follow-up of T-0172 (row 8) |
| Deliverable | Server slice: extra group managers, criteria "under employee" and "custom choice field"; contract for the web |
| Role | claude-backend (then claude-web for the screen) |
| Owner | claude-backend |
| Status | ACTIVE (server done, PR #593 open; waits for 0070 + the web fixture line) |
| Priority | P1 |
| Depends on | T-0172 (merged, 0068), T-0238 slice 1 (merged, 0069); migration 0070 (employee list views, other agent) merges first |
| Reviewer | claude-qa; claude-db signs migration 0071 |
| Branch | `task/T-0240-groups-slice2` (worktree `.claude/worktrees/be-t0240`) |
| Rows closed | none fully (T-0172 row 8 deepened; Z8 "roles by group" stays open, see Deferred) |
| Created / Started | 2026-12-21 / 2026-12-21 |

## Goal
HR gives a group one main manager plus extra managers, and builds groups on two more criteria: "everyone under
this employee in the reporting line" and "the value of a company choice field". The combination logic of T-0172
(include = OR of sets, each set = AND; exclude same shape; member = include AND NOT exclude; named people) is
unchanged: the reference study (private repo, live/21-answers-to-orch.md) confirmed it already matches.

## Scope
In:
- Extra managers: `extra_manager_ids` on the group (0–10 ACTIVE employees of the company, none twice, never the
  main manager; extras need a main manager). Stored only: no fixed-approver assumption. They matter only where a
  workflow step or a role scope names them; none does today (see Deferred).
- Criterion UNDER_EMPLOYEE: `ids` = 1–50 employees; holds for everybody whose reporting line (manager, his manager,
  …, any depth) contains one of them. The person himself is not under himself. Cycle-safe (old data may hold a
  circle: the walk stops on the first repeat).
- Criterion CUSTOM_FIELD: `field_id` = an active SINGLE_CHOICE or MULTI_CHOICE field of 0069, `values` = 1–100 of
  its choice ids; holds when the employee's value holds any of them. A PERSONAL field needs `people.personal.read`:
  without it the caller cannot save or preview a group on it (403), cannot list its members (403), and its member
  count reads null in the list and the detail.
- Guard (orch, reference fact): a company field, or a choice of it, that a group's rule sets read is not archived /
  deleted, nor removed from the field's choices: 409 FIELD_USED_BY_GROUP (`id` on delete, `options` on update), the
  message names the groups. One hook in `custom_fields` (`groups::uses::refuse_if_groups_read`).

Out (do NOT do here):
- Sex, nationality, religion criteria (pending counsel).

## Deferred (with what is missing)
- Outsourcing company criterion: no source data. The data model has no employer-of-record / contractor company
  on the employee or the contract (checked 0001–0069). Needs a card that adds the outsourcing company (table +
  employee link) first.
- Payroll group criterion: no source data. No pay group / payroll group exists (roadmap line P31 "pay groups"
  waits for T-0172 uses). Needs the pay-group card first.
- Role scope "myself_group" (data scope = the groups the user manages): the role-scope mechanism exists
  (`access::DataScope`, `membership_roles.scope` CHECK), but the access crate is layer 1 and cannot call the
  people resolver; every module that turns a scope into rows (13 non-test files match on `DataScope`) would need
  the subject's group membership. That is a permissions change across modules with its own security review:
  proposed as its own card (roadmap Z8 "roles by group"). The managers stored here are what it will read.
- A workflow step "group manager" (approvals `StepActor`): not asked here; when it comes, it reads main + extra
  managers through the people crate.

## Files / areas locked
- Hot spots: `backend/migrations/0071_employee_group_managers.sql` (new; must merge AFTER 0070),
  `contracts/openapi.yaml` (groups schemas only), `packages/api-client/src/schema.d.ts` (generated)
- `backend/crates/people/src/groups/**`, `backend/crates/people/tests/groups_db.rs`, `backend/crates/people/README.md`
- `backend/crates/people/src/custom_fields.rs` (two calls of the guard + docs), `backend/bins/api/src/routes/people_fields.rs` (docs)
- `backend/bins/api/src/routes/people_groups.rs` (docs only), `backend/bins/api/tests/people_groups_api.rs` (new)
- `backend/crates/db/tests/common/mod.rs`, `tests/isolation/src/{registry,fixture}.rs`,
  `infra/monitoring/restore-drill/synthetic-seed-tenant.sql` (one registry/seed row each; claude-db / claude-qa / claude-devops
  sign-off), `backend/migrations/AREA.md`

## Acceptance criteria
- [ ] Extra managers saved, read back (detail + list), validated (NOT_FOUND, INACTIVE, DUPLICATE, REQUIRED, TOO_MANY),
      audited with ids only; another company's employee refused.
- [ ] UNDER_EMPLOYEE: any depth, the person not under himself, a circle in the data ends (DB test).
- [ ] CUSTOM_FIELD: choice fields only, unknown/archived field or choice refused; members follow the values.
- [ ] PERSONAL field: without `people.personal.read` → 403 on save, preview and members; null count (DB test).
- [ ] New table `employee_group_managers`: RLS + row in the isolation suite; DB isolation test passes.
- [ ] A field or choice a group reads cannot be archived or removed (409 FIELD_USED_BY_GROUP, DB test).
- [ ] Logic of T-0172 unchanged: its tests pass with only `member_count` read as `Some(n)` (now nullable).
- [ ] API tests through the router; contract drift check green; client regenerated.

## Review fixes (claude-qa CHANGES REQUESTED on #593, `reports/reviews/PR-593_T-0240_review.md`)
- q593-1: the employee list `group_id` filter asks `groups::require_personal_right` first: a group on a PERSONAL field
  is 403 for a reader without `people.personal.read`, like the direct custom-field filter.
- q593-2: approvals port `OrgDirectory::require_group_reader` (default: nothing to refuse; people implements it with the
  same check) is asked by `designer::preview_audience` and `config::set_audience`: 403 for such a group. A request's
  own subject (`admits`) and approver routing stay unchecked. Tests in `groups_db.rs` (choice-field test).

## Known limits (hardening backlog)
- The guard and a concurrent group save are not serialized (the group save does not lock the field row).
- Reading a PERSONAL field for membership writes no `people.personal.view` audit row (members show no value).

## Evidence (filled by owner before moving to review/)
- Local (shared target, CARGO_INCREMENTAL=0): `cargo clippy -p people -p api -p db --tests -D warnings` clean;
  `cargo test -p people --lib groups` 7/7. No local PostgreSQL: DB and API tests run in CI only.
- PR #593 (head `0e10740b`), CI run 50724353292: rust red ONLY on `db::migrations::versions_are_a_gapless_sequence_from_one`
  (0071 without 0070, expected); node red (web `tsc`: fixture lacks `extra_managers`, web zone, issue
  `reports/issues/2026-12-21_0410_T-0240-web-contract-follow-up.md`); isolation red on an unrelated seed collision
  (`time_policies_position_unique`, md5-derived position; green on the verify run → flaky, T-0237 fixture).
- Verification run 50724492811 on throwaway branch `verify/T-0240-as-0070` (same code, file numbered 0070): rust PASS
  (fmt, clippy -D warnings, whole workspace tests incl. `groups_db.rs` 9 DB tests, `people_groups_api.rs`, permission
  matrix), contract drift PASS, isolation PASS (new table + 2 FK probes), restore-drill PASS, e2e PASS, keycloak-live PASS;
  node FAIL (same web fixture). Branch deleted after.
- Migration 0071 needs claude-db sign-off; merge after 0070, then merge main here (gapless test green).
