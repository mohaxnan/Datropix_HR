# T-0145 — Roles & permissions: custom roles, reach per grant, user access, "who can"

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Editable roles and permission tree (spec `ai-workspace/specs/ux/06-roles-permissions.md`) |
| Role | claude-backend (part A: migration + access crate + contract) → claude-web (part B: screens) |
| Owner | claude-backend (part A) |
| Status | REVIEW (part A) · part B open for claude-web |
| Priority | P0 (Owner request 2026-12-12) |
| Depends on | T-0096 (users screen) for the entry link only; claude-db sign-off on the migration |
| Reviewer | claude-qa (fast lane) + claude-security (auth/permission change, PROTOCOL §7) + claude-ux (area sign-off of web) |
| Branch | task/T-0145-roles-permissions-editor (A) · task/T-0145w-roles-permissions-screens (B) |
| Created / Started / Done | 2026-12-12 / 2026-12-12 (A) / — |

## Goal
A company owner can create, copy and edit roles, give each grant a reach (self / team / as assigned), assign roles
with a reach, and see what any user can really do and who holds any permission — with every change audited.

## Scope
- In: spec 06 §1–§7 screens; §8.2 DB, API and enforcement (reach overlap), new permission `platform.role.manage`,
  ORG_UNIT assignment reach, starter templates, Arabic labels for every code (§8.3).
- Out: pay-group reach for payroll (wave 2, T-0150); deny grants; role import/export.

## Files / areas locked
- A: backend/migrations/<next number> (reserved by orch), backend/crates/access/**, backend/bins/api/** (access routes),
  contracts/openapi.yaml, packages/api-client/src/** (generated), tests/isolation registry rows
- B: web/src/modules/company/** (roles, users access), web/src/i18n/** keys `roles.*`, `audit.action.access.*`

## Acceptance criteria
- [ ] Spec 06 §10 checks 1–12 pass, with test names in Evidence
- [ ] Role × action matrix test extended with SELF / TEAM / ASSIGNED reach; isolation test for new columns
- [ ] Contract first; every write audited; sensitive additions raise a security alert
- [ ] Arabic RTL + English; 390 px and 320 px reflow; keyboard only

## Evidence (filled by owner before moving to review/)
### Part A (claude-backend) — what was built
- Contract (pushed first, commit 1): 11 new operations under `/v1/access/*` + extended `PermissionView` / `RoleView`;
  generated client in `packages/api-client`.
- Migration `0031_access_role_editor.sql` (0030 = T-0142; **the db gapless-number test fails until 0030 merges — expected,
  not renumbered**): `role_permissions.reach` (default ASSIGNED), `roles` descriptions / version / customized /
  reviewed_codes / created_by_membership_id, `membership_roles` ORG_UNIT FK + UPDATE of scope columns, catalog row
  `platform.role.manage`.
- Enforcement: `access::RoleAccess` now returns `assignment.narrow(reach)` per grant (union over roles), so every
  existing endpoint (all of them check through `Grants::covers` / `has_all` / `people::insights::scope_of`) narrows on
  the next request. `people::insights::scope_of` (reports + Today) handles the new `TeamIn` / `OwnSelfIn` scopes;
  `attendance::shifts::list_assignments` now hides person-level rows outside the caller's grants (it ignored scope).
- Editor (`access::editor`), effective permissions / holders / CSV / preview (`access::effective`), atomic scope change
  (`roles::change_scope`), ORG_UNIT assignments, D6 sync rule (customized default roles are not touched by a release).

### Decisions taken by claude-backend (Owner: speed, decide + record)
1. **Reach only where it is enforced (orch instruction).** SELF / TEAM are refused (400 NOT_SCOPED) for codes whose
   module checks ONLY company-wide (`Caller::require`): `people.employee.read`, `people.employee.write`,
   `time.shift.manage`, `payroll.run.read`, `payroll.run.manage`, `payroll.component.manage`, `eos.settlement.read`,
   `eos.settlement.manage` (spec §8.3 marked them «نعم»). Scoped = time.attendance.read, time.punch.manage,
   time.correction.submit_on_behalf, leave.request.read, leave.request.submit_on_behalf, loans.loan.{read,
   request_on_behalf, manage}, custody.assignment.{read,manage}, discipline.violation.{read,record},
   letters.letter.{read, request_on_behalf, revoke}, approvals.request.{submit_on_behalf, read, cancel_any},
   reports.*.read, today.board.read, alerts.hr_alert.receive (`backend/crates/access/src/catalog.rs`).
   Follow-up card: `tasks/backlog/T-0145b_reach-for-company-wide-modules.md` (orch request 2026-12-13).
2. NOT_HELD = the editor must hold each ADDED or WIDENED code at effective scope ALL (company-wide). TEAM → SELF counts
   as widening (different people).
3. «الجديدة» filter: no `added_at` per code (the runtime role cannot read the global catalog's dates). Instead
   `roles.reviewed_codes` = the catalog at the last save; `RoleView.new_codes` = registry codes outside it and not granted.
4. Name uniqueness (case-insensitive) is checked in the service under a per-tenant advisory lock, not by a unique
   index (existing fixtures/demo data reuse names).
5. "Who can" list is not paged (`{code, items}`; bounded by the company's users); CSV returned as JSON
   `{file_name, content_type, content}` like the WPS export.
6. Effective reach is returned as structured `EffectiveScope {kind, legal_entity_id, org_unit_id}` (9 kinds) — the UI maps
   kind → text; `people_count` only in the assignment preview.
7. Refused edits (missing manage, NOT_HELD, SELF_ESCALATION) write `security_alert.role.denied`; sensitive additions
   `security_alert.role.sensitive_grant`; scope change `security_alert.role_assignment.update`.
8. "Roles the caller may assign" server list (spec §5) NOT built: assignment keeps its 403 rule; UI lists all roles.

### Tests (names) — spec 06 §10 mapping
| Check | Test |
|-------|------|
| 1 read-only template | `crates/access/tests/role_editor_db.rs::roles_users_and_lookups` (template READ_ONLY = every read code) |
| 2 TEAM × entity = own reports in entity (real rows) | `crates/attendance/tests/reach_db.rs::a_team_reach_on_an_entity_assignment_limits_the_rows_to_own_reports_in_the_entity` (monthly summary + shift-assignment list; then ASSIGNED / SELF on the next request) + unit `scope.rs::grant_reach_narrows_the_assignment_scope` |
| 3 no manage → 403 | `role_editor_db::editing_rules_are_enforced_on_the_server` + matrix (`bins/api/tests/permission_matrix.rs` role_editor_cases) |
| 4 NOT_HELD | `editing_rules_are_enforced_on_the_server` |
| 5 SELF_ESCALATION, removing allowed, widening = adding | same |
| 6 STALE_VERSION | same |
| 7 delete with / without users | `roles_users_and_lookups` |
| 8 union + why | `roles_users_and_lookups` |
| 9 holders + "about an employee" | `roles_users_and_lookups` (+ `Holder::covers`) |
| 10 audited before/after + sensitive alert | `editing_rules_are_enforced_on_the_server`; audit mapping `audit::access_log::every_access_action_has_matching_audit_codes` |
| 11 labels / UI | part B (claude-web) |
| 12 matrix + isolation | matrix role_editor_cases (11 ops); `role_editor_db::another_company_cannot_read_or_edit_roles`; isolation FK probes `membership_roles_scope_org_unit_fk`, `roles_created_by_membership_fk` |
| default grants keep behaviour | `role_editor_db::default_grants_keep_todays_behaviour` |
| owner kept | owner role READ_ONLY (`editing_rules…`), owner scope stays ALL (`roles_users_and_lookups`), last-owner rule unchanged (`access_db`) |
| D6 | `roles_users_and_lookups` (customized hr_officer untouched by sync, `new_codes`, restore) |

- Local (1 GB RAM, no Docker): `cargo check -p access -p audit -p people -p attendance --tests` ✓, `cargo check -p api --tests` ✓,
  `cargo clippy -p access -p audit -p people -p attendance --tests -- -D warnings` ✓, `cargo test -p access --lib` 19 passed,
  `cargo fmt` ✓, contract lint + client generate ✓. **DB tests, isolation crate, matrix and contract drift run only in CI.**
- Expected red until T-0142 merges: `db` test `versions_are_a_gapless_sequence_from_one` (0031 without 0030).

## Log
- 2026-12-12 claude-ux: card created with spec 06 (screens, controls, copy, API gaps, decisions D1–D7 for orch).
- 2026-12-12 claude-backend: claimed part A (branch task/T-0145-roles-permissions-editor, migration 0031 per orch;
  0030 = T-0142). Contract committed + pushed first so claude-web can start part B.
