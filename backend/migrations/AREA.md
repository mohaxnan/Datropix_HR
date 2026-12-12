# AREA — backend/migrations (ADR-0014 change map)

Owner: **claude-db** · second reviewer: **claude-security** (team/OWNERSHIP.md) · bible: ADR-0002 (+A1), ADR-0010.
Serialized hot spot (PROTOCOL §3): only ONE active card may add migrations at a time.

## 1. Purpose
The ordered SQL history of the database schema: tables, RLS policies, grants and SECURITY DEFINER functions.
Embedded into the `db` crate at compile time and applied by `cargo run -p db --bin migrate` as `app_migrator`,
one transaction per file.

## 2. Entry points / public interface
| File | What it establishes |
|------|---------------------|
| `0001_db_foundation.sql` | database privileges (PUBLIC revoked, CONNECT for runtime roles), no PUBLIC EXECUTE on new functions, `migration_assign_definer(fn, roles[])` |
| `0002_platform_tenants_users.sql` | global `tenants`, `users` |
| `0003_platform_memberships.sql` | tenant tables `user_memberships`, `membership_roles` (+ allow-listed `definer_read` policies) |
| `0004_auth_sessions.sql` | global `sessions`; `auth_find_user`, `auth_list_memberships`, `auth_resolve_session` |
| `0005_jobs_queue.sql` | tenant `jobs`, global `job_claims`; `jobs_enqueue_claim` trigger, `jobs_claim`, `jobs_finish` |
| `0006_demo_rls_template.sql` | `demo_notes` — the reference pattern for tenant tables |
| `0007_db_hardening.sql` | DB-generated ids + column-level grants on tenant tables; immutable membership owner; wall-clock job clamp |
| `0008_tenancy_legal_entities_settings_flags.sql` | tenant tables `legal_entities` (gov fields #1-7 + national address, IBAN enc/bidx per ADR-0013), `tenant_settings` (typed value + schema_version), `feature_flags`; trigger function `set_updated_at()` |
| `0009_access_roles_permissions.sql` | global `permissions` catalog (ADR-0002 A1.1, no runtime grant); tenant tables `roles`, `role_permissions`; `membership_roles.role_code` → `roles` (composite FK, also without `role_id`); `membership_roles` gains `role_id` (composite FK with `role_code`) + data scope (ALL / LEGAL_ENTITY / ORG_UNIT / TEAM / SELF, default SELF) |
| `0010_audit_events.sql` | tenant table `audit_events`: SELECT + INSERT only for runtime roles; owner-proof append-only trigger (only a crypto-shred of the PII ciphertext may UPDATE) |
| `0011_identity_keycloak_state.sql` | T-0091 reduced by ADR-0017: `users` + Keycloak link (`kc_issuer`, `kc_subject`, set once), `password_hash` nullable + unreadable (drop = follow-up), `mfa_enabled` = Keycloak mirror; `tenants.mfa_required`; `sessions` + `authenticated_at`, `mfa_verified`, idle fields, `kc_sid`; global `auth_login_states`, `auth_backchannel_jti`, `auth_idp_event_marks`, `auth_security_events`; tenant table `user_invites` (close-only trigger, allow-listed `definer_read`; INSERT for `app_user` = the inviter, and for `app_worker` only so the isolation suites' positive control runs for both runtime roles like every other tenant table — no worker code path creates invites); app_definer column grants (D7); runtime INSERT on `user_memberships` revoked (A2.4 rule 1: only the accept door creates memberships) |
| `0012_identity_keycloak_doors.sql` | the identity doors of ADR-0017 D7 (login state put/take, find by subject, create/switch/touch/revoke sessions, revoke by Keycloak `sid`, `jti` single use, event-feed apply + mark, security events, invite lookup/accept, purge); `auth_list_memberships` + `mfa_required`; `auth_resolve_session` idle + MFA rule; `auth_find_user` returns no hash |
| `0013_jobs_runtime.sql` | T-0110 job runtime (written by claude-backend, claude-db sign-off): tenant tables `job_schedules` (cron, one queued occurrence `next_job_id`), `outbox_events` (only `app_worker` sets `published_at`), `job_external_actions` (idempotency key `(action_request_id, attempt)` UNIQUE per tenant; constraint trigger: run-once jobs only; forward-only status trigger); doors `jobs_heartbeat`, `jobs_recover_stale` (dead external write → `outcome_unknown` + reconcile job; dead scheduled occurrence → `jobs.schedule.advance` job); app_definer: SELECT/UPDATE (status, last_error) on the ledger, SELECT on `job_schedules`, INSERT (tenant_id, kind, payload, max_attempts) on `jobs` |
| `0014_secrets_tenant_data_keys.sql` | T-0109: tenant tables `tenant_keks` (one KEK reference per tenant — KMS key per tenant; doors only), `tenant_data_keys` (wrapped per-tenant keys, purposes `field_enc` / `blind_index`, one `active` per purpose, wrapped by the tenant's own KEK) and `tenant_secrets` (named secrets store, revoke = erase); owner-proof lifecycle triggers (destroyed/shredded/revoked final, no DELETE/TRUNCATE, no new key after a shred, shred lock vs concurrent inserts); doors `secrets_register_tenant_kek` (app_user, app_worker), `secrets_shred_tenant` + `secrets_record_kek_deletion` (app_worker); runtime roles cannot write `wrapped_key` / `destroyed_at` / `tenant_keks` |
| `0015_people_core.sql` | T-0117 (written by claude-backend on the Owner's task; claude-db sign-off): tenant tables `org_units` (tree, `parent_id` composite FK), `positions` (SSCO code), `employees` (4-part names ar/en; national ID / iqama / passport / IBAN as `_enc` + `_bidx` per ADR-0013, unique bidx per tenant for national ID + iqama; DOB + Hijri as written; status ACTIVE/INACTIVE + `end_date`; one legal entity), `identity_documents` (number enc + bidx, issue/expiry DATE + Hijri), `contracts` (FIXED/INDEFINITE, probation, weekly hours, pay in halalas), `employment_events` (append-only: SELECT + INSERT only); permission codes `people.employee.read/write` in the catalog. |
| `0016_approvals_engine.sql` | T-0113 approvals (written by claude-backend, claude-db sign-off): tenant tables `approval_request_types`, `approval_chains` (condition + steps as jsonb, unique active priority per type, `version`), `approval_requests` (steps snapshot, current assignee, `activation`; status trigger = state machine, identity columns frozen), `approval_history` (append-only: INSERT + SELECT only), `approval_delegations` (civil-date window, revoke only); same runtime grants for app_user and app_worker; 8 `approvals.*` permission catalog rows |
| `0017_leave.sql` | T-0118 leave (written by claude-backend, claude-db sign-off): `employees.membership_id` (employee ↔ own user, unique, composite FK); tenant tables `leave_types` (labour-law parameters as data, versioned by `effective_from`), `leave_holidays`, `leave_balances` (adjustments + used, hundredths of a day), `leave_requests` (status trigger: a decided request never changes; composite FKs to employee, type version, approval request, requester); permission catalog `leave.*` |
| `0018_today_alerts.sql` | T-0119 Today board (written by claude-backend, claude-db sign-off): tenant tables `today_alerts` (one row per kind + subject + threshold, written and removed by the daily job; composite FK to the employee; ids, codes and dates only) and `today_alert_receipts` (per-user read / dismissed, composite FKs to the alert — ON DELETE CASCADE — and the membership); permission catalog `today.board.read` |
| `0019_time_attendance.sql` | T-0120 attendance, module `time` (written by claude-backend, claude-db sign-off): tenant tables `time_shifts` (local start/end, grace, ISO work days, one default per tenant), `time_shift_assignments` (employee XOR org unit, date range; DELETE granted), `time_punches` (append-only: SELECT + INSERT; unique employee + instant + direction so a re-import adds nothing), `time_corrections` (approval through `approval_requests`; status trigger: a decided correction never changes; one PENDING per employee + day); permission catalog `time.*` |
| `0020_payroll.sql` | T-0121 payroll (written by claude-backend, claude-db sign-off): tenant tables `payroll_pay_components` (recurring components per employee, dated; DELETE granted), `payroll_gosi_rates` (GOSI rates per regime as effective-dated data, append-only, `needs_verification`), `payroll_runs` (one per legal entity + month; state-machine trigger DRAFT → CALCULATED → REVIEWED → APPROVED → LOCKED, totals frozen once reviewed, a LOCKED run never changes; no DELETE), `payroll_run_entries` + `payroll_payslips` (change only while their run is DRAFT / CALCULATED — trigger; payslip lines + facts as bounded jsonb, net = gross − deductions CHECK); permission catalog `payroll.*` |
| `0021_eos_loans.sql` | T-0122 loans + end of service (written by claude-backend, claude-db sign-off): tenant tables `loans` (approval through `approval_requests`; status trigger PENDING → ACTIVE / REJECTED / CANCELLED, ACTIVE → COMPLETED; terms never change), `loan_installments` (schedule; held by / DEDUCTED in a payroll run via composite FK to `payroll_runs`; a closed installment never changes — trigger), `eos_rules` (Art. 84/85/111 rules as effective-dated jsonb, append-only, `needs_verification`), `eos_settlements` (DRAFT → PENDING_APPROVAL → CONFIRMED / back to DRAFT, DRAFT → CANCELLED; amounts frozen once submitted — trigger; net = award + leave − loans CHECK; one open settlement per employee — partial unique index); no DELETE grants; permission catalog `loans.*`, `eos.*` |
| `0022_custody_discipline.sql` | T-0124 custody + discipline (written by claude-backend, claude-db sign-off): tenant tables `custody_assets` (catalog, code unique per tenant; AVAILABLE ⇄ ASSIGNED, RETIRED never changes — trigger), `custody_assignments` (asset → employee, composite FKs; one OPEN per asset — partial unique index; terms + acknowledgement frozen, RETURNED never changes — trigger), `discipline_violation_types` (penalty per 1st–4th occurrence as bounded jsonb, `needs_verification`), `discipline_violations` (frozen penalty + money, investigation notes; PENDING_APPROVAL → APPROVED / REJECTED / CANCELLED via `approval_requests`; approved money penalty held by / deducted in a payroll run via composite FK to `payroll_runs`; closed / deducted rows never change — trigger); no DELETE grants; permission catalog `custody.*`, `discipline.*` |
| `0023_letters.sql` | T-0123 HR letters (written by claude-backend, claude-db sign-off): tenant tables `letter_templates` (wording per letter type + language, plain text with placeholders, one per type + language; UPDATE of title/body/active) and `hr_letters` (approval through `approval_requests`; status trigger PENDING → ISSUED / REJECTED / CANCELLED, ISSUED → REVOKED; the request never changes, the issued PDF / hashes / template / issue date never change; PDF ≤ 2 MiB as bytea; global unique `verification_hash`); no DELETE grants; the cross-tenant door `letters_verify(bytea)` (SECURITY DEFINER, EXECUTE app_user) reading `hr_letters` through policy `definer_read` + a 4-column grant to app_definer; permission catalog `letters.*` |
| `0024_eos_custody_deduction_caps.sql` | T-0125 (written by claude-backend, claude-db sign-off): `eos_settlements` + `custody_deduction`, `custody_charges` (jsonb array ≤ 100), `custody_override_reason` (10–1000); net CHECK = award + leave − loans − custody (0021's unnamed CHECK dropped by definition); freeze trigger also covers the custody resolution; `discipline_violations` + `held_amount`, `deducted_total` (parts ≤ amount, held ⇒ run, deducted ⇒ nothing held; trigger: deducted_total never decreases, only while APPROVED) for penalties split over months (Art. 66 / 92); column grants; additive (renumbered from 0023 after #306 took 0023) |
| `0026_self_service_permissions.sql` | T-0126 employee self-service (written by claude-backend, claude-db sign-off): permission catalog rows only — `payroll.payslip.read_own`, `selfservice.summary.read`. No table, grant or function. (renumbered from 0025 after #322 took 0025) |
The interface other areas see: table/column names, the grants per role, and the definer function signatures
(listed in `backend/crates/db/SYSTEM_FUNCTIONS.md`).

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | A merged migration is never edited; every change is a new file | manual check (review) + `backend/crates/db/src/migrations.rs::tests::versions_are_a_gapless_sequence_from_one` (numbering) + sqlx checksum refusal on edited applied files |
| 2 | Versions are gapless from 1 (`NNNN_snake_name.sql`) | `src/migrations.rs::tests::versions_are_a_gapless_sequence_from_one` |
| 3 | All migrations apply cleanly on an empty DB and re-running is a no-op | `backend/crates/db/tests/migrate_bin.rs::migrate_runs_up_from_an_empty_database_and_is_idempotent` (and every `TestDb::create`) |
| 4 | Every tenant table follows ADR-0002 (tenant_id, RLS ENABLE+FORCE, exact policy, composite FKs, UNIQUE (tenant_id, id)) | `backend/crates/db/tests/catalog.rs::the_migrated_schema_passes_every_catalog_guard` |
| 5 | Runtime roles never write `id`; every other unique key contains tenant_id | `tests/catalog.rs::the_guard_refuses_runtime_written_ids_and_cross_tenant_unique_keys` (mutation) + the schema guard |
| 6 | Grants are explicit and least-privilege (column-level where a column must stay immutable); no grant on global tables to runtime roles | schema guard + `tests/catalog.rs::the_guard_sees_column_level_grants_on_global_tables_and_views` + `tests/isolation.rs::a_membership_cannot_be_re_pointed_to_another_user_or_tenant` |
| 7 | Definer functions: owner app_definer, `SET search_path = pg_catalog, public, pg_temp`, schema-qualified names, EXECUTE only as documented | schema guard (function part) + `tests/auth_functions.rs`, `tests/jobs.rs` |
| 8 | Migrations never set a database default for `app.*` / `search_path` | `tests/catalog.rs::the_guard_refuses_database_defaults_for_the_tenant_setting_and_search_path` |
| 9 | Any temporary privilege a migration grants (e.g. CREATE on public to app_definer) is revoked in the same file | `tests/catalog.rs::the_guard_refuses_leftover_create_privileges_on_schemas` (CREATE on any schema for app_user / app_worker / app_definer) + manual check (review) for other privilege kinds |
| 10 | No personal data, no secrets in any migration | manual check (review) |
| 11 | A membership is created only by `auth_invite_accept` (no runtime INSERT on `user_memberships`); a `users` row is never linked to a Keycloak account by e-mail | `tests/identity_schema.rs::runtime_roles_cannot_insert_a_membership_only_the_accept_door_can` + `tests/identity_doors.rs::invite_accept_never_links_by_email_so_an_invite_cannot_open_another_tenant` |
| 11 | `audit_events` is append-only: no UPDATE / DELETE / TRUNCATE privilege for any app role, and the trigger refuses them even for the owner (except a PII crypto-shred) | `backend/crates/db/tests/platform_schema.rs::audit_events_are_append_only_for_every_role_including_the_owner` |
| 12 | `created_at` / `updated_at` / `occurred_at` are set by the database; runtime roles cannot write them | `tests/platform_schema.rs::timestamps_are_set_by_the_database_not_by_the_caller` + `audit_events_are_append_only_…` (back-dated insert) |
| 13 | Identity state (ADR-0017 D7): no runtime grant on any global identity table; app_definer touches `users` only through the D7 column set and never reads `password_hash`; no token / code / password / OTP value at rest (state, invite, jti only as SHA-256; nonce + PKCE verifier ≤ 10 min) | `backend/crates/db/tests/identity_schema.rs` (exact columns, grants) + catalog guard |
| 14 | Identity doors: single use under concurrency (login state, invite, jti), identical refusals, revocation in every tenant, absolute expiry from `auth_time`, MFA rule from the checked `acr` | `backend/crates/db/tests/identity_doors.rs` |

## 4. How to change X safely
**Add a table / column / grant.** Create the next file `NNNN_<what>.sql` (next number, no gaps). For a tenant table follow
the checklist in `backend/crates/db/README.md` (copy 0006 + id/grant rules of 0007) and add its `TENANT_TABLES` fixture.
Run `cargo test -p db` locally on your own Postgres; the catalog guard tells you what is missing.
Then run the restore drill `sh infra/monitoring/restore-drill/run.sh` (T-0048): it applies every migration and fails
if a new tenant table has no synthetic seed rows (add them in `infra/monitoring/restore-drill/synthetic-seed-tenant.sql`,
claude-devops path) or a new global table with a `tenant_id` column lacks the `Global (ADR-0002 A1.1)` table comment.

**Change an existing table.** New migration with `ALTER TABLE …`. Changing grants: `REVOKE` the old table-level privilege
first, then `GRANT` column-level; check `tests/isolation.rs` still sees the positive control succeed.

**Change a definer function.** New migration; same signature → `CREATE OR REPLACE` as app_definer (pattern in 0007,
documented in SYSTEM_FUNCTIONS.md); new signature → new function + `migration_assign_definer` + doc row + tests.

**Remove the demo table.** Allowed once real Phase 2 tables exist: a new migration `DROP TABLE demo_notes`, remove its
`TENANT_TABLES` entry, and point the README checklist at a real table instead. The restore drill's cross-tenant INSERT
check and its seed also use `demo_notes`: move them to a real tenant table in the same PR.

## 5. Guarding tests
All in `backend/crates/db` (`cargo test -p db`, Postgres 17 + `TEST_DATABASE_ADMIN_URL`): `tests/catalog.rs`,
`tests/isolation.rs`, `tests/platform_schema.rs`, `tests/roles.rs`, `tests/auth_functions.rs`, `tests/identity_schema.rs`,
`tests/identity_doors.rs`, `tests/jobs.rs`, `tests/migrate_bin.rs`,
`src/migrations.rs` unit test. See `backend/crates/db/AREA.md` §3 for the full invariant → test table.

## 6. Dependents
- `backend/crates/db` (embeds these files; `MIGRATOR`, `migrate` binary, `TestDb`).
- Every backend crate that runs SQL (column names, grants, definer signatures).
- Deploy pipeline (Phase 1 staging, T-0014): runs `migrate` before starting the api/worker.
- CI: every test DB is built from these files.
