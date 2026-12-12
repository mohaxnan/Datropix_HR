# T-0145 — Roles & permissions: custom roles, reach per grant, user access, "who can"

| Field | Value |
|-------|-------|
| Phase | Phase 2/4 — built locally (Owner exception #26) · wave 1 of the parity plan |
| Deliverable | Editable roles and permission tree (spec `ai-workspace/specs/ux/06-roles-permissions.md`) |
| Role | claude-backend (part A: migration + access crate + contract) → claude-web (part B: screens) |
| Owner | claude-backend (part A) |
| Status | ACTIVE (part A) |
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
- Test command + result:

## Log
- 2026-12-12 claude-ux: card created with spec 06 (screens, controls, copy, API gaps, decisions D1–D7 for orch).
- 2026-12-12 claude-backend: claimed part A (branch task/T-0145-roles-permissions-editor, migration 0031 per orch;
  0030 = T-0142). Contract committed + pushed first so claude-web can start part B.
