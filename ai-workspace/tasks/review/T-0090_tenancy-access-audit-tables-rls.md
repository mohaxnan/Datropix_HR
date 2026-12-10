# T-0090 — Phase 2 schema A: tenancy, access, audit tables (RLS)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | REVIEW (fix round 1 after claude-security CHANGES REQUESTED @ b2d8362) |
| Priority | P1 |
| Depends on | T-0009, T-0083 |
| Reviewer | claude-qa + claude-security + Owner sign-off (PROTOCOL §7) (+ claude-devops sign-off for the drill seed files, see Decisions D7) |
| File locks | `backend/migrations/0008_*.sql` … `0010_*.sql` (new), `backend/crates/db/tests/**` (new test files only), `backend/migrations/README.md` + `AREA.md` (rows), `backend/crates/db/SYSTEM_FUNCTIONS.md` (rows) · **added by claude-db (no other active/review card holds them, PROTOCOL §3):** `backend/crates/db/tests/common/mod.rs` + `tests/catalog.rs` + `tests/isolation.rs` (fixture/allow-list lines), `backend/crates/db/AREA.md`, `infra/monitoring/restore-drill/synthetic-seed*.sql` (seed rows, claude-devops area) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |
| Started | 2026-12-11 (claude-db) |

## Goal
Tables for the `tenancy`, `access` and `audit` crates, with RLS from the first migration.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
(ACs as on main after PR #172, ticked by claude-db; the reviewers decide.)
- [x] `legal_entities` (gov fields #1–7 + national_address, domain-model §10), `tenant_settings` (typed value + schema version), `feature_flags` → `0008`
- [x] `roles`, `permissions`, `role_permissions`; data scope (ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF) on the existing `membership_roles`; default roles seedable per tenant (spec §2) → `0009`
- [x] `audit_events`: append-only (no UPDATE/DELETE grant to any app role), before/after columns ready for ADR-0013 encryption, request_id, actor, ip → `0010`
- [x] RLS fail-closed on every tenant-owned table (missing `app.tenant_id` → zero rows); SQL tests as app_user prove A cannot read/write B and that UPDATE/DELETE on audit_events is refused
- [x] Migrations pass the T-0069 migration-set hash guard flow (new image pin noted for the first AWS deploy) — see Evidence 5
- [x] All T-0040 threat model `ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md` §3 ACs under D2.4 and D2.5 that concern the schema apply (incl. AC-A1: audit_events INSERT only, for **both** app_user and app_worker) — mapping in D10
- [x] Composite FK `membership_roles (tenant_id, role_code)` → `roles` (promised in the 0003 header) — fix round 1, D2
- [x] Decide and record: `permissions` is a global code registry (then on the ADR-0002 A1.1 allow-list + T-0041 I-COV-4) or a tenant table — D1 (global)
- [x] Company profile: tenant-owned profile table or a definer function — `tenants` is global and runtime roles cannot UPDATE it — D9 (tenant-owned rows, no definer)
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md (after push)
- [x] Synthetic data only; nothing applied to AWS

## Decisions (made by claude-db, Owner asked for speed: defaults recorded here for the reviewers)
- D1 `permissions` is a **global** catalog (ADR-0002 A1.1 already lists the "`permissions` catalog"): no tenant_id, no runtime grant;
  `role_permissions.permission_code` FK checks codes. Codes are added by migrations of the crate that declares them (T-0094 registry).
  `public.permissions` added to `GLOBAL_TABLES` in `tests/catalog.rs` (T-0041 I-COV-4 picks it up from there). claude-security agreed
  (PR #173 review).
- D2 Role codes use the existing `membership_roles.role_code` format (lower case): defaults = `owner`, `hr_admin`, `hr_officer`,
  `manager`, `employee` (spec §2 names in upper case are the labels). Two FKs on `membership_roles`:
  (a) **`(tenant_id, role_code) → roles (tenant_id, code)`** (fix round 1, security R1): every assignment names an existing role of
  its own tenant, also when `role_id` is NULL; a role cannot be deleted while any assignment names it (NO ACTION), so a re-created
  role with the same code never inherits old assignments. Created VALID (no production data; nothing applied to AWS). Index
  `membership_roles_role_code (tenant_id, role_code)` serves the delete check.
  (b) `(tenant_id, role_id, role_code) → roles (tenant_id, id, code)`: when `role_id` is given it must agree with the code.
  `role_id` stays optional (expand/contract, README rule 2); making it required = contract step in T-0094.
- D3 Data scope column `scope` with **default SELF** (deny by default; never ALL by accident). `scope_legal_entity_id` (composite FK)
  present exactly for LEGAL_ENTITY; `scope_org_unit_id` present exactly for ORG_UNIT — its FK comes with the org-unit table (Phase 4).
  TEAM needs no reference (the member's own reports). UNIQUE (tenant_id, membership_id, role_code) is unchanged: one scope per role
  per member for now (several scopes for one role = later card if needed).
- D4 `audit_events` append-only in two layers: grants (SELECT + INSERT of named columns only, no UPDATE/DELETE/TRUNCATE for
  app_user/app_worker/app_definer) **and** a trigger that refuses UPDATE/DELETE/TRUNCATE even for the owner, except an UPDATE that
  only NULLs the PII ciphertext + key version (ADR-0013 crypto-shred; skeleton survives). No runtime path can shred yet
  (privacy-center card). Actor/entity ids carry no FK so the skeleton outlives users/memberships. `occurred_at` =
  `clock_timestamp()` set by the DB. No global sequence column (would leak other tenants' event volume). Fix round 1 (security N3):
  a test asserts both `audit_events_append_only_*` triggers exist with `tgenabled = 'O'`, so a later migration cannot switch them
  off silently.
- D5 Before/after: `before_data`/`after_data` jsonb objects for non-PII values; `before_pii_enc`/`after_pii_enc` bytea
  (AES-256-GCM of a JSON object under the tenant DEK) + `pii_key_version` (present exactly with ciphertext).
- D6 No app-asserted `created_by`/`updated_by` columns (domain-model §0 convention): "who" is the audit event written in the same
  transaction (spec §10). `created_at`/`updated_at` are DB-set (`set_updated_at()` trigger, plain SECURITY INVOKER function, no EXECUTE
  grant). Legal entities have no DELETE grant (deactivate via `status`). Legal-entity IBAN per ADR-0013 (enc + 32-byte bidx + last4 +
  key version, all or none). Per-tenant uniqueness only (UNN) — no cross-tenant oracle.
- D7 The restore drill fails as "vacuous" for a tenant table without seed rows, so the drill seed files (claude-devops area) got rows
  for the 6 new tables + 2 synthetic permission codes, exactly as `backend/migrations/AREA.md` §4 prescribes. Fix round 1: the five
  default roles are seeded **before** the role_code-only assignments (FK D2a) and the synthetic `hr.admin` assignment became
  `hr_admin` (a real default role code). **Needs claude-devops sign-off** (PROTOCOL §7b). Tamper texts / `demo_notes` untouched.
- D8 Test-file locks: the card says "new test files only", but every new tenant table MUST get a `TENANT_TABLES` fixture in
  `tests/common/mod.rs` (else the catalog guard fails) and a global table must enter `GLOBAL_TABLES` in `tests/catalog.rs`. Fix
  round 1: the role_code FK needs role rows behind every fixture assignment — `insert_membership` creates missing role rows,
  `seed_tenant` assigns `owner` (still exactly one role per tenant), the `membership_roles` isolation fixture creates its own role
  in the same statement (CTE), and one `isolation.rs` FK case uses `owner` instead of the non-existent `hr.viewer` so it still
  tests the cross-tenant membership and not a missing role. All claude-db files; edits limited to fixtures.
- D9 **Company profile = tenant-owned rows, no definer function, no runtime write to `tenants`** (security default, PR #173 R2):
  - legal / government identity (names, UNN, CR, MHRSD office, national address, IBAN) → `legal_entities` (0008, RLS);
  - company-wide display values (display name ar/en, default language, timezone, weekend, Hijri preference, … spec §7) →
    `tenant_settings` keys (typed, RLS), defined by the tenancy crate (T-0092);
  - `tenants.name_ar/name_en` stay **platform-admin only** (written at provisioning, T-0099); the runtime roles keep no UPDATE on
    `tenants` and no new SECURITY DEFINER function writes it.
  - No new table in this card. If T-0092/T-0096 need profile fields that do not fit typed settings (e.g. a logo object key), they
    add a small `tenant_profile` table with the standard RLS pattern (ENABLE + FORCE, NULLIF policy, isolation fixture).
  - Settings must never hold secrets or PII (security N6): secrets → secret store, PII → ADR-0013 columns.
- D10 T-0040 §3 D2.4 / D2.5 — schema part (mapping as agreed with claude-security, PR #173 review):
  | AC | Here | Status |
  |----|------|--------|
  | AC-A1 audit INSERT only (app_user + app_worker) | 0010 grants + owner-level trigger; platform_schema tests | met |
  | AC-A3 no PII in plain audit columns | `*_data` non-PII jsonb vs `*_pii_enc` ciphertext; the deny-list test belongs to the audit crate (T-0092) | schema-ready |
  | AC-A4 erasure = crypto-shred, skeleton kept | trigger allows only a pure PII shred; the later DSR/definer function needs column UPDATE on the 3 PII columns only | schema-ready |
  | AC-A5 optional hash chain | not done; no global sequence (would leak volume) | **deferred** (audit crate / later card) |
  | AC-A2, A6, A7, AC-U1, U2 | crate / app level | not this card (T-0092 / T-0093 / T-0094) |
- D11 Non-blocking security notes N1–N7 (PR #173) — recorded for the next cards, no schema change here except N3 (D4):
  N1 actor is caller-asserted → audit crate takes the actor from the request context only (T-0092; later maybe a DB check
  against a session `app.user_id`). N2 `feature_flags.source = 'PLAN'` is writable by runtime roles → T-0092 tenant API must never
  write PLAN rows (test there). N4 ORG_UNIT scope has no FK yet → access crate treats ORG_UNIT as deny until the Phase 4 FK
  (T-0094). N5 `roles.is_system` is insertable → system roles are seeded by the access crate only; tenant input never sets it
  (T-0094). N6 → D9. N7 app_worker has the same writes as app_user on roles/role_permissions/legal_entities (A1.2) → revisit
  once the worker jobs are known.

## Evidence (local, 2026-12-11, Postgres 17.6 container `db-t0090` on 127.0.0.1:55490)
1. `cargo test -p db` (TEST_DATABASE_ADMIN_URL → :55490), fix-round head: **all green** — unit 7, auth_functions 5,
   bootstrap_master 1, catalog 10, isolation 6, jobs 13, migrate_bin 2, **platform_schema 8**, roles 4, sql_text_scan 7, transactions 5.
   - isolation.rs covers 10 tenant tables (read, write, move, id-probe, no-tenant = 0 rows) for app_user AND app_worker.
   - catalog guard green with the 6 new tenant tables + `public.permissions` global (new FK is tenant-leading composite).
   - platform_schema.rs: `audit_append_only_triggers_exist_and_are_enabled` (new, N3),
     `audit_events_are_append_only_for_every_role_including_the_owner`, `audit_event_shape_is_checked`,
     `timestamps_are_set_by_the_database_not_by_the_caller`, `settings_values_must_match_their_declared_type` (14 cases),
     `legal_entity_government_fields_are_validated`,
     `default_roles_are_seedable_per_tenant_and_assignments_carry_a_checked_scope` (now 12 cases, new: role_code-only to an existing
     role → OK; **role_code naming a missing role → 23503**; **deleting a role assigned by role_code only (role_id NULL) → 23503**),
     `new_composite_foreign_keys_reject_cross_tenant_references`.
2. `cargo clippy -p db --all-targets --all-features -- -D warnings`: clean. `cargo fmt --all -- --check`: clean.
3. Restore drill (drill.sh in the pinned postgres image, `--network none`, cap-drop ALL, read-only mounts), fix-round head:
   **RESTORE DRILL: PASS** — 10 migrations; every tenant table (10) "each tenant sees exactly its own rows, none of the others;
   nothing without a tenant"; global tables closed; definer doors work after restore.
4. No personal data: all values synthetic (`example.test`, `Synthetic …`, documentation IP 192.0.2.10, fake digits).
5. T-0069 hash flow: this PR adds 3 files to `backend/migrations/*.sql` → the migration-set hash changes → **the Terraform-pinned
   bootstrap-migrate image must be rebuilt and re-pinned before the first AWS deploy that carries these migrations** (deploy.sh
   refuses otherwise — fail closed, as designed). Hash computed by CI / build-images.sh. Nothing applied to AWS.

Not verified locally: CI run (after push); full `cargo test --workspace` (only `db` touched; disk kept small).

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-orch: applied claude-qa PR #169 review F1–F7 + minors and claude-security T-0040 notes (#169 comments)
- 2026-12-11 claude-db: claimed (active) — worktree `.claude/worktrees/db-t0090`, branch `task/T-0090-tenancy-access-audit`
- 2026-12-11 claude-db: migrations 0008–0010 + tests + drill seed + AREA maps; all local checks green → REVIEW
- 2026-12-11 claude-security: CHANGES REQUESTED @ b2d8362 (R1 role_code FK, R2 card behind main + company-profile decision; N1–N7 non-blocking)
- 2026-12-11 claude-db: fix round 1 — R1 FK + tests + fixtures + drill seed order; merged origin/main (no force-push), card refreshed
  from main's ACs (backlog copy removed, card stays in review); D2/D4/D7/D8 updated, D9 company profile, D10 T-0040 mapping,
  D11 N1–N7; N3 test added. All local checks green → REVIEW
