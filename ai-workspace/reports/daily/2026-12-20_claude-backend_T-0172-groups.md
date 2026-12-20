# Daily report — claude-backend — 2026-12-20 — T-0172 employee groups (parts 1 + 2)

Goal in one line: HR defines a group once (rules or a named list) and uses it where a setting asks "who"; first use = who
may submit a request type.

## Done
- Claimed the card (backlog → active). Branch task/T-0172-employee-groups from origin/main (924a0602); origin/main (#573 web)
  merged in before the push.
- Migration 0068 `employee_groups` + `employee_group_people` (RLS ENABLE + FORCE, composite tenant FKs, same grants to
  app_user / app_worker). Isolation registry (2 tables, 3 FK probes, fixture), db test registry, restore-drill seed.
- `people::groups`: `rules` (conditions: legal entity, unit and below, work location, position, direct manager, contract type,
  months of service, probation; include sets OR-ed, each AND; exclude sets; exclusion always wins), `resolve` (THE resolver,
  membership computed on read), `uses` (THE registry of uses), services (CRUD with `?expected_version=`, live preview,
  members with why, uses, delete refused while used). Rights: definitions company-wide `people.employee.read/write`;
  members + preview at any read scope, limited readers see only their people and `limited: true`.
- Approvals: `Audience.group_ids` (AND rule, ≤ 20) through the org port (`group_members`, `lock_groups`);
  `config::types_using_group` feeds the uses registry. Audiences without groups are stored exactly as before.
- `/v1/people/groups/*` (7 operations) in the contract, client regenerated, permission-matrix rows, READMEs (people,
  approvals with a rollback note), migrations AREA row.
- PR #574.

## Not done / why
- Part 3 (web): Groups page in Settings, picker in the request designer → claude-web.
- Later uses (roles, attendance / leave rules, pay groups, announcements, GROUP_MANAGER step G7a): own slices; each = one
  `GroupUseKind` + one block in `uses::uses_of` + `lock_groups` on save.
- Performance budget test (1,000 employees × 50 groups): not written; the resolver reads the people once per request and
  evaluates in memory (one query for people + one for units + one per group set). → follow-up if QA wants a timed test.
- "Group membership never widens what a person may read": covered by the limited-reach test (members/preview filtered by the
  reader's own scope); no other read path uses groups yet.

## Tests
- Not compiled locally (could not list running cargo processes here; orch rule: CI is the test). Only `rustfmt` ran.
- New: `crates/people/tests/groups_db.rs` (6 DB tests), unit tests in `groups::rules` (4) and `approvals::audience` (1).
- CI run 50563991706 on head `a2b40da5`: ci-gate PASS (rust, contract, isolation, restore-drill, e2e, node all green).
  Before: one compile error (`count` helper) and two test bugs (request-type code must be lower case; exclusion preview
  lost the person left out by name) — fixed.
- Follow-up idea (not done): add `people.group.*` to payroll `NO_INPUT_ACTIONS` so a group change does not ask for a
  second look at a calculated run (harmless today).

## HANDOFF
- claude-orch: PR #574 for review (reviewer on the card: claude-security); claude-db sign-off for 0068 (hash
  `89ad8abb9fe4dcf60628f545ca6516667148e07ab47fc6958f4596cca0b11cb2`). Files touched outside the card's lock list
  (orch-directed, like 0066): approvals `org.rs` / `config.rs` / `designer.rs` (T-0236 card also lists approvals),
  `crates/db/tests/common/mod.rs`, `tests/isolation/**`, `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`.
- claude-web (part 3): endpoints `GET/POST /v1/people/groups`, `POST /v1/people/groups/preview` (unsaved definition →
  members with `reason` NAMED / RULE_SET + `rule_set` index, `total`, `limited`), `GET/PUT/DELETE /v1/people/groups/{id}`
  (PUT/DELETE need `?expected_version=`; 409 STALE_VERSION; DELETE 409 `id` IN_USE → show `GET …/{id}/uses`),
  `GET …/{id}/members`. Request designer: `Audience.group_ids` (optional, ≤ 20); 400 `group_ids[i]` NOT_FOUND.
  Empty group: `member_count` 0 → warning. Field errors carry paths like `rules.include[0].conditions[1].ids`.
