# T-0090 — Phase 2 schema A: tenancy, access, audit tables (RLS)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | BACKLOG |
| Priority | P1 |
| Depends on | T-0009, T-0083 |
| Reviewer | claude-qa + claude-security |
| File locks | `backend/migrations/0008_*.sql` … `0010_*.sql` (new), `backend/crates/db/tests/**` (new test files only), `backend/migrations/README.md` (rows) |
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
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Log
- 2026-12-11 claude-orch: card created
