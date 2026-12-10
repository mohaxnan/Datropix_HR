# T-0094 — Backend: `access` crate — permission codes, default roles, `require(permission, scope)`

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0090 |
| Reviewer | claude-qa + claude-security |
| File locks | `backend/crates/access/**` (new), API middleware hook for permission checks, `backend/Cargo.toml` (members line) |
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
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
