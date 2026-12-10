# T-0094 — Backend: `access` crate — permission codes, default roles, `require(permission, scope)`

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0090, T-0092 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/crates/access/**`, `backend/bins/api/src/routes/{roles,permissions,users}*`, `backend/bins/api/src/routes.rs`, `backend/bins/api/src/middleware.rs`, `backend/bins/api/src/openapi.rs`, `contracts/openapi.yaml` (hot spots, one active card at a time; no Cargo.toml lock — member created by T-0092) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Fine-grained `module.resource.action` permissions grouped into per-tenant roles (spec §2) and checked in the service layer.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] Permission registry in code (each crate declares its codes); default roles OWNER, HR_ADMIN, HR_OFFICER, MANAGER, EMPLOYEE seeded per new tenant
- [ ] `require(permission, scope)` with scopes ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF; deny by default
- [ ] Role/permission/assignment changes audited (via `audit`) and raise a security alert event for new admin/role change
- [ ] A permission-matrix test harness other crates reuse: every role × every registered endpoint (expected allow/deny table)
- [ ] PLATFORM_ADMIN cannot read tenant HR data by default
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.4 apply (AC-I1 role-escalation matrix: nobody grants a permission they do not hold)
- [ ] API: list roles + permissions, assign/unassign a role on a membership; list users of the tenant (for T-0096)
- [ ] Defines the `access` trait T-0092 calls (replaces its deny-all default)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
