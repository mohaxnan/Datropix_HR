# PHASE 2 — PLATFORM CORE (tenants, users, permissions, isolation, audit)

> Status: IN PROGRESS (local build) — Owner decision 2026-12-11: start Phase 2 locally while the Phase 1 gate waits
> only on AWS + Owner actions; no deploy before that gate closes.
> Wave 1 cards: T-0090…T-0099 (tenancy, identity, access, audit, web auth/admin, SSO ADR) + T-0041 isolation suite.
> Wave 2 (cards after wave 1 schema lands): secrets (KMS envelope; local dev key), jobs/outbox crate, files,
> privacy center (PDPL), approvals engine (deliverable 9), custom role builder (late).
> Wave 2 cards (2026-12-11): T-0109 secrets · T-0110 jobs/outbox · T-0111 files · T-0112 privacy center · T-0113 approvals.
> Prerequisite: ADR-0002 (RLS strategy) ACCEPTED · deploy of Phase 2 waits for the Phase 1 gate (Owner exception to CONSTRAINTS #29, 2026-12-11)
> Version 0.1 — 2026-12-07

## Objective
A multi-tenant platform that is secure by construction: one company can never see or
change another company's data, every sensitive change is audited.

## Deliverables (planned)
1. Tenant (company) model + platform-admin endpoints to create/suspend a tenant
2. RLS on every tenant-owned table; tenant set per transaction (ADR-0002)
3. Users: invite, login, password reset, sessions, logout/revoke
4. Roles & permissions: employee · manager · HR · company admin · platform admin;
   permission checks in backend (UI hiding is never the security layer)
5. Audit log: actor, tenant, action, entity, before/after, timestamp, request_id — append-only
6. SSO (Microsoft Entra ID / Google Workspace) — design ADR in this phase
7. Web: login, company settings, users & roles screens (ar/en, RTL)
8. **Legal entities per tenant** — one company (tenant) can own several commercial registrations
   (السجلات التجارية); every employee has ONE authoritative legal-entity link (used for GOSI,
   Mudad, reporting). (Jisr lesson: two conflicting entity fields → wrong reports.)
9. **Configurable request & approval engine** (محرك الطلبات والموافقات): request types (built-in +
   company-defined), approval chains with conditions and priority, ordered steps (named person or
   role e.g. direct manager L1/L2), auto-skip / delegation after N days, post-approval actions,
   and the FULL approval history (who/when/decision) stored and queryable — not just current state.
   Every later module (leave, loans, letters, clearance…) plugs into this engine.
10. Isolation test suite (claude-qa) run in CI forever after

## Acceptance gates
- [ ] Isolation suite: tenant A cannot read/update/delete tenant B data — via API AND via direct SQL as the app role
- [ ] Forgetting to set the tenant context returns zero rows (fail closed), not all rows
- [ ] Permission matrix tests for every role × endpoint
- [ ] Audit entry exists for every user/role/permission mutation
- [ ] Security review by claude-qa APPROVED + Owner sign-off

## Out of scope
Employees, attendance, leave, payroll.
