# T-0094 — Backend: `access` crate — permission codes, default roles, `require(permission, scope)`

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-backend |
| Owner | claude-backend |
| Status | REVIEW (claude-backend, 2026-12-10; branch task/T-0094-access-crate stacked on task/T-0092-tenancy-audit-crates, PR #180) |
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
  — **stays unticked (QA #196 item 6):** registry + `sync_system_roles` are done and tested, but real seeding per new
  tenant needs (a) the claude-db `permissions` catalog migration (issue `reports/issues/2026-12-12_0300_T-0094-permission-catalog-migration.md`)
  and (b) T-0099 (tenant creation calls `sync_system_roles`).
- [ ] `require(permission, scope)` with scopes ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF; deny by default
- [ ] Role/permission/assignment changes audited (via `audit`) and raise a security alert event for new admin/role change
- [ ] A permission-matrix test harness other crates reuse: every role × every registered endpoint (expected allow/deny table)
- [ ] PLATFORM_ADMIN cannot read tenant HR data by default
- [ ] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.4 apply (AC-I1 role-escalation matrix: nobody grants a permission they do not hold)
- [ ] API: list roles + permissions, assign/unassign a role on a membership; list users of the tenant (for T-0096)
- [ ] Defines the `access` trait T-0092 calls (replaces its deny-all default)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md
- [ ] Synthetic data only; nothing applied to AWS

## Decisions (claude-backend, 2026-12-12 — defaults chosen for speed, reviewers please challenge)
- D1 **Dependency direction.** `audit` depends on `access` (it checks `platform.audit.read`), so `access` cannot call
  `audit::record`. `access` defines a `ChangeLog` port; `audit::AccessChangeLog` implements it (actor + request
  meta bound by the caller). Each role change → its audit row + a `security_alert.*` row, same transaction.
- D2 **`require(permission, scope)`** = `Caller::require_for(tx, P, &Target)`; `Caller::require(tx, P)` (used by
  T-0092) means scope = whole company and is satisfied only by an ALL grant. Trait reshaped: `AccessControl::grants`
  returns every scope the caller holds P under (lookup error = 500, never a silent deny); coverage logic lives in one
  place (`scope.rs`). Target kinds: Tenant / LegalEntity / Subject (membership, legal entity, org-unit path, manager
  chain — filled by the module owning the data, Phase 4).
- D10 (fix round 1, security S1 / QA 1) **OWNER is company-wide only.** Assigning `owner` with any scope but ALL →
  400 `scope` OWNER_REQUIRES_ALL. "Only an owner grants OWNER" and the last-owner count consider OWNER rows at scope ALL
  only; removing a (legacy, directly inserted) narrower OWNER row is never blocked by LAST_OWNER.
- D11 (fix round 1, QA 4) `platform.role.assign` stays a company-wide right (D5): a "legal-entity role admin" = holds
  role.assign at ALL + the granted role's codes at LEGAL_ENTITY(A); it can grant/remove at A only. DB-tested.
- D12 (fix round 1, security S3) **Denied role changes are not yet audited — deferred.** Not trivial: the denial must be
  written in its own transaction (the change's transaction rolls back), needs a new audit action + rate limit so a
  caller cannot flood the audit log. Follow-up card proposed to claude-orch (with T-0093, which adds re-auth for role
  changes). Today a denial logs `tracing::info` (no PII). S4 (alerts on role permission growth, custom-role editor
  rules) and S5 (`user_id` in GET /v1/access/users) left to the custom-role card and T-0096 as security allowed.
- D3 **Registry.** Each crate exports `PERMISSIONS: &[PermissionDef]` (code, English description, default roles;
  OWNER implicit = every code). The api's `PERMISSION_REGISTRY` lists the modules (access, tenancy, audit). The
  `permissions` catalog rows need a claude-db migration → issue `reports/issues/2026-12-12_0300_T-0094-permission-catalog-migration.md`
  (exact SQL inside). Tests seed the catalog themselves (`access::testing::seed_catalog`).
- D4 **Default policy** (table in `backend/crates/access/README.md`, enforced by `bins/api/tests/permission_matrix.rs`):
  settings.update and role.assign OWNER only (settings hold MFA/session/password policy); HR_ADMIN reads/edits company
  + legal entities, reads settings, audit, roles, users; HR_OFFICER reads company + settings; MANAGER/EMPLOYEE get
  nothing yet (their codes come with the HR modules).
- D5 **Escalation (AC-I1)** `roles::ensure_can_grant` (public, for identity's invite T-0093): every permission of the
  role must be held by the caller under a scope that covers the requested scope (ALL covers all; LEGAL_ENTITY/ORG_UNIT
  only the same id; TEAM/SELF cover no grant to others); OWNER only by an OWNER. Same rule for removal. The last ACTIVE
  owner assignment cannot be removed (409 LAST_OWNER; owner rows locked FOR UPDATE first).
- D6 **Deny by default.** No grant without: membership of the principal's own user, status `active`, an assignment,
  a role row, a role_permissions row. Read fresh per request (AC-S5 for suspended members). PLATFORM_ADMIN has no
  membership → holds nothing (tested). ORG_UNIT assignments refused (400 NOT_AVAILABLE) until org units exist.
- D7 **API** (`/v1/access/*`, tag access): GET permissions, GET roles, GET users (memberships + roles, paginated; no
  names/emails — global identity is not readable by app_user, T-0096 adds them), POST users/{membership_id}/roles,
  DELETE users/{membership_id}/roles/{role_code}. Scope is required on assign (no silent default).
- D8 **Default roles** seeded/aligned by `roles::sync_system_roles(tx, registry, log)` (idempotent; adds/removes codes
  of system roles; audited `access.system_role.sync`). Caller = tenant creation (T-0099).
- D9 Lock note: beyond `access/**` + api files, this card touched T-0092's own crates minimally (same author, stacked
  branch): `tenancy/src/lib.rs` + `audit/src/query.rs` (PERMISSIONS as `PermissionDef`), new `audit/src/access_log.rs`,
  test doubles in tenancy/audit/api tests (trait reshape), `backend/README.md` row, `audit/AREA.md` rows.

## Evidence (claude-backend, 2026-12-10, resume session)
- Branch `task/T-0094-access-crate`; merged `origin/task/T-0092-tenancy-audit-crates` @ 63e7aa6 (#180 fix round 1);
  only conflict = notebook §8 (resolved). ADR-0017 (Keycloak) accepted — no change to this card.
- `cargo fmt --all -- --check`: clean. `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: every non-DB test passes (access unit 11, audit unit 11, api unit 9, extract 14, http 6,
  routes 4, permission_matrix pure tests 2, shutdown, logging, startup_config, bootstrap-migrate 26).
- **Not verified in this session:** the DB-backed suites (access_db 7, access_api 2, permission_matrix 2, tenancy_api,
  audit_db, health). After the shutdown Docker Desktop was down and this agent could not start it; no Postgres of our own
  was available (5432 belongs to something else, not touched). CI's Postgres runs them on the PR head — reviewers: read
  the CI result before approving.
- `npm --prefix contracts/tools run check`: "Contract check OK: lint clean, server matches contracts/openapi.yaml,
  client up to date."

## Evidence — fix round 1 (claude-backend, 2026-12-11; security S1/S2/S3, QA 1–6 on #196 @ d168cd4)
- Merged `origin/main` @ 78722ce (card deletion kept — card lives in review/ only) and #180 head 73f8de3.
- S1/QA1: OWNER only at scope ALL (400 `scope` OWNER_REQUIRES_ALL); `holds_role_company_wide` and
  `active_owners_except` filter `scope = 'ALL'`; DB test `the_owner_role_is_company_wide_only` (assign 400 ×3,
  narrow owner cannot grant OWNER, narrow owner does not save the last company-wide owner, narrow row removable).
- QA3: matrix `check()` asserts 2xx for allowed cases (all 5 roles × 15 ops still pass).
- QA4: DB test `scoped_escalation_stays_inside_the_held_scope` (grant at A ok; B/ALL/TEAM/SELF 403; remove a role not
  fully held 403; remove own grant at A ok).
- QA5: `role_code` path param pattern `^[a-z][a-z0-9_.]{0,62}$` (contract + utoipa). QA6: AC1 unticked with reasons.
- S3: deferred (D12). S4/S5: left to custom-role card / T-0096 as security allowed.
- Own Postgres 17 (container backend-t0094-pg, 127.0.0.1:55494): `cargo test --workspace` exit 0 — access_db 9/9,
  access_api 2/2, permission_matrix 4/4, tenancy_api 3/3, audit_db 4/4, all others green. fmt + clippy `-D warnings`
  clean. `npm --prefix contracts/tools run check` OK. CI on the pushed head: see PR comment.

## Follow-ups (not in this card)
- Security S3: audit denied role changes in their own transaction, rate-limited (new card, with T-0093 re-auth).
- claude-db: catalog migration (issue above) + then a catalog == registry test in api tests.
- T-0093: session middleware inserts `Principal`; invite uses `ensure_can_grant`; re-auth ≤ 5 min before role changes (G7).
- T-0096: names/emails in the users list; deactivate = membership status only (AC-U1).
- T-0099: call `sync_system_roles` at tenant creation; platform principal separate (AC-T4).
- Custom role builder (spec §11, late Phase 2): create/rename/delete non-system roles.

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-orch: applied claude-qa PR #172 notes n1–n8
- 2026-12-12 claude-backend: claimed; branch task/T-0094-access-crate stacked on task/T-0092-tenancy-audit-crates
  (PR #180 in review); worktree C:\dev\Datropix_HR\.claude\worktrees\backend-t0094; own Postgres 127.0.0.1:55494.
- 2026-12-10 claude-backend: resumed after a machine shutdown; merged #180 head 63e7aa6; fmt/clippy/non-DB tests
  green; DB suites left to CI (Docker down); card → review.
- 2026-12-11 claude-backend: fix round 1 (security S1–S3, QA 1–6); merged main 78722ce + #180 73f8de3; all DB suites
  green locally; card stays in review.
