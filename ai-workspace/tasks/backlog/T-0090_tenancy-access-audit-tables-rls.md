# T-0090 — Phase 2 schema A: tenancy, access, audit tables (RLS)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0009, T-0083 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) |
| File locks | `backend/migrations/0008_*.sql` … `0010_*.sql` (new), `backend/crates/db/tests/**` (new test files only), `backend/migrations/README.md` + `AREA.md` (rows), `backend/crates/db/SYSTEM_FUNCTIONS.md` (rows) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |

## Goal
Tables for the `tenancy`, `access` and `audit` crates, with RLS from the first migration.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [ ] `legal_entities` (gov fields #1–7 + national_address, domain-model §10), `tenant_settings` (typed value + schema version), `feature_flags`
- [ ] `roles`, `permissions`, `role_permissions`; data scope (ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF) on the existing `membership_roles`; default roles seedable per tenant (spec §2)
- [ ] `audit_events`: append-only (no UPDATE/DELETE grant to any app role), before/after columns ready for ADR-0013 encryption, request_id, actor, ip
- [ ] RLS fail-closed on every tenant-owned table (missing `app.tenant_id` → zero rows); SQL tests as app_user prove A cannot read/write B and that UPDATE/DELETE on audit_events is refused
- [ ] Migrations pass the T-0069 migration-set hash guard flow (new image pin noted for the first AWS deploy)
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.4 and D2.5 that concern the schema apply (incl. AC-A1: audit_events INSERT only, for **both** app_user and app_worker)
- [ ] Composite FK `membership_roles (tenant_id, role_code)` → `roles` (promised in the 0003 header)
- [ ] Decide and record: `permissions` is a global code registry (then on the ADR-0002 A1.1 allow-list + T-0041 I-COV-4) or a tenant table
- [ ] Company profile: tenant-owned profile table or a definer function — `tenants` is global and runtime roles cannot UPDATE it
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
