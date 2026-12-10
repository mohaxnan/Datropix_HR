# T-0090 — Phase 2 schema A: tenancy, access, audit tables (RLS)

| Field | Value |
|-------|-------|
| Phase | Phase 2 — Platform core (wave 1) |
| Role | claude-db |
| Owner | claude-db |
| Status | REVIEW |
| Priority | P1 |
| Depends on | T-0009, T-0083 |
| Reviewer | claude-qa + claude-security (+ claude-devops sign-off for the drill seed files, see Decisions D7) |
| File locks | `backend/migrations/0008_*.sql` … `0010_*.sql` (new), `backend/crates/db/tests/**` (new test files only), `backend/migrations/README.md` (rows) · **added by claude-db (no other active/review card holds them, PROTOCOL §3):** `backend/crates/db/tests/common/mod.rs` + `tests/catalog.rs` (fixture/allow-list lines), `backend/migrations/AREA.md`, `backend/crates/db/AREA.md`, `infra/monitoring/restore-drill/synthetic-seed*.sql` (seed rows, claude-devops area) |
| Created | 2026-12-11 (claude-orch; Owner chose to start Phase 2 locally while the Phase 1 gate waits on AWS) |
| Started | 2026-12-11 (claude-db) |

## Goal
Tables for the `tenancy`, `access` and `audit` crates, with RLS from the first migration.

Sources: spec `ai-workspace/specs/platform-core.md`, plan `ai-workspace/phases/PHASE2_PLATFORM_CORE.md`, `architecture/domain-model.md` §1, `architecture/module-boundaries.md` (layer 1), ADR-0002 (RLS), ADR-0013 (field encryption), threat model T-0040.

## Acceptance criteria
- [x] `legal_entities` (gov fields #1–7 + national_address, domain-model §10), `tenant_settings` (typed value + schema version), `feature_flags` → `0008`
- [x] `roles`, `permissions`, `role_permissions`; data scope (ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF) on the existing `membership_roles`; default roles seedable per tenant (spec §2) → `0009`
- [x] `audit_events`: append-only (no UPDATE/DELETE grant to any app role), before/after columns ready for ADR-0013 encryption, request_id, actor, ip → `0010`
- [x] RLS fail-closed on every tenant-owned table (missing `app.tenant_id` → zero rows); SQL tests as app_user prove A cannot read/write B and that UPDATE/DELETE on audit_events is refused
- [x] Migrations pass the T-0069 migration-set hash guard flow (new image pin noted for the first AWS deploy) — see Evidence 5
- [ ] CI green on the PR head; owner + second-owner sign-offs per team/OWNERSHIP.md (after push)
- [x] Synthetic data only; nothing applied to AWS

## Decisions (made by claude-db, Owner asked for speed: defaults recorded here for the reviewers)
- D1 `permissions` is a **global** catalog (ADR-0002 A1.1 already lists the "`permissions` catalog"): no tenant_id, no runtime grant;
  `role_permissions.permission_code` FK checks codes. Codes are added by migrations of the crate that declares them (T-0094 registry).
  `public.permissions` added to `GLOBAL_TABLES` in `tests/catalog.rs`.
- D2 Role codes use the existing `membership_roles.role_code` format (lower case): defaults = `owner`, `hr_admin`, `hr_officer`,
  `manager`, `employee` (spec §2 names in upper case are the labels). `membership_roles.role_id` is new and optional
  (expand/contract, README rule 2); when given, the composite FK `(tenant_id, role_id, role_code) → roles (tenant_id, id, code)`
  forces it to agree with `role_code`. Making `role_id` required and dropping free-text codes = contract step in a later card (T-0094).
- D3 Data scope column `scope` with **default SELF** (deny by default; never ALL by accident). `scope_legal_entity_id` (composite FK)
  present exactly for LEGAL_ENTITY; `scope_org_unit_id` present exactly for ORG_UNIT — its FK comes with the org-unit table (Phase 4).
  TEAM needs no reference (the member's own reports). UNIQUE (tenant_id, membership_id, role_code) is unchanged: one scope per role
  per member for now (several scopes for one role = later card if needed).
- D4 `audit_events` append-only in two layers: grants (SELECT + INSERT of named columns only, no UPDATE/DELETE/TRUNCATE for
  app_user/app_worker/app_definer) **and** a trigger that refuses UPDATE/DELETE/TRUNCATE even for the owner, except an UPDATE that
  only NULLs the PII ciphertext + key version (ADR-0013 crypto-shred; skeleton survives). No runtime path can shred yet
  (privacy-center card). Actor/entity ids carry no FK so the skeleton outlives users/memberships. `occurred_at` =
  `clock_timestamp()` set by the DB. No global sequence column (would leak other tenants' event volume).
- D5 Before/after: `before_data`/`after_data` jsonb objects for non-PII values; `before_pii_enc`/`after_pii_enc` bytea
  (AES-256-GCM of a JSON object under the tenant DEK) + `pii_key_version` (present exactly with ciphertext).
- D6 No app-asserted `created_by`/`updated_by` columns (domain-model §0 convention): "who" is the audit event written in the same
  transaction (spec §10). `created_at`/`updated_at` are DB-set (`set_updated_at()` trigger, plain SECURITY INVOKER function, no EXECUTE
  grant). Legal entities have no DELETE grant (deactivate via `status`). Legal-entity IBAN per ADR-0013 (enc + 32-byte bidx + last4 +
  key version, all or none). Per-tenant uniqueness only (UNN) — no cross-tenant oracle.
- D7 The restore drill fails as "vacuous" for a tenant table without seed rows, so the drill seed files (claude-devops area) got rows
  for the 6 new tables + 2 synthetic permission codes, exactly as `backend/migrations/AREA.md` §4 prescribes. **Needs claude-devops
  sign-off** (PROTOCOL §7b). Tamper texts / `demo_notes` untouched.
- D8 Test-file locks: the card says "new test files only", but every new tenant table MUST get a `TENANT_TABLES` fixture in
  `tests/common/mod.rs` (else the catalog guard fails) and a global table must enter `GLOBAL_TABLES` in `tests/catalog.rs`. Both
  are claude-db files; edits are limited to those lists + the seed helper.

## Evidence (local, 2026-12-11, Postgres 17.6 container `db-t0090` on 127.0.0.1:55490)
1. `cargo test -p db` (TEST_DATABASE_ADMIN_URL → :55490): **all green** — unit 7, auth_functions 5, bootstrap_master 1,
   catalog 10, isolation 6, jobs 13, migrate_bin 2, **platform_schema 7 (new)**, roles 4, sql_text_scan 7, transactions 5.
   - isolation.rs now covers 10 tenant tables (read, write, move, id-probe, no-tenant = 0 rows) for app_user AND app_worker.
   - catalog guard green with the 6 new tenant tables + `public.permissions` global.
   - platform_schema.rs: `audit_events_are_append_only_for_every_role_including_the_owner` (privileges; runtime UPDATE/DELETE → 42501;
     owner UPDATE/DELETE/TRUNCATE/half-shred → 42501 from the trigger — the owner holds every privilege, so only the trigger can
     refuse; full shred → OK, skeleton intact), `audit_event_shape_is_checked`, `timestamps_are_set_by_the_database_not_by_the_caller`,
     `settings_values_must_match_their_declared_type` (14 cases), `legal_entity_government_fields_are_validated`,
     `default_roles_are_seedable_per_tenant_and_assignments_carry_a_checked_scope`, `new_composite_foreign_keys_reject_cross_tenant_references`.
2. `cargo clippy -p db --all-targets --all-features -- -D warnings`: clean. `cargo fmt --all -- --check`: clean.
3. Restore drill (drill.sh in the pinned postgres image, `--network none`, read-only mounts): **RESTORE DRILL: PASS** — 10 migrations,
   441 fingerprint lines equal; every tenant table (10) "each tenant sees exactly its own rows, none of the others; nothing without a
   tenant"; global tables closed; definer doors work after restore.
4. No personal data: all values synthetic (`example.test`, `Synthetic …`, documentation IP 192.0.2.10, fake digits).
5. T-0069 hash flow: this PR adds 3 files to `backend/migrations/*.sql` → the migration-set hash changes → **the Terraform-pinned
   bootstrap-migrate image must be rebuilt and re-pinned before the first AWS deploy that carries these migrations** (deploy.sh
   refuses otherwise — fail closed, as designed). Hash not computed locally (the sandbox needs approval for the script); CI /
   build-images.sh computes it. Nothing applied to AWS.

Not verified locally: CI run (after push); full `cargo test --workspace` (only `db` touched; disk kept small).

## Log
- 2026-12-11 claude-orch: card created
- 2026-12-11 claude-db: claimed (active) — worktree `.claude/worktrees/db-t0090`, branch `task/T-0090-tenancy-access-audit`
- 2026-12-11 claude-db: migrations 0008–0010 + tests + drill seed + AREA maps; all local checks green → REVIEW
