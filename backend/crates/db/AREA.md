# AREA — backend/crates/db (ADR-0014 change map)

Owner: **claude-db** · second reviewer: **claude-security** (team/OWNERSHIP.md) · bible: ADR-0002 (+A1), ADR-0010, ADR-0013.
Human intro + setup: [README.md](README.md). Cross-tenant functions: [SYSTEM_FUNCTIONS.md](SYSTEM_FUNCTIONS.md).

## 1. Purpose
The only door from Rust to PostgreSQL. It opens tenant-scoped transactions (`app.tenant_id` set transaction-locally,
RLS does the rest), holds the cluster role bootstrap and the embedded migrations, and owns the CI guards that prove
every table, grant and definer function follows ADR-0002.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `Database` (`connect`, `connect_lazy`, `begin_tenant`, `begin_for_request`, `begin_without_tenant`, `ping`, `close`) | `src/database.rs` | pool of ONE runtime role; `RESET ALL` on every release; no raw connection accessor (only `acquire_raw_for_test` behind `test-util`) |
| `TenantTx` (`tenant`, `commit`, `rollback`, derefs to `PgConnection`) | `src/transaction.rs` | the only place that sets `app.tenant_id` |
| `SystemTx` | `src/transaction.rs` | tenant = '' ; for `auth_*` / `jobs_*` definer functions only |
| `DbConfig` (`new`, `from_env`, `connect_options`) | `src/config.rs` | `Debug` redacts the URL |
| `DbError` (`sqlstate`) → `kernel::AppError` | `src/error.rs` | fixed `Display`, never SQL values |
| `migrations::run`, `migrations::latest_version`, `MIGRATOR` | `src/migrations.rs` | embeds `backend/migrations/*.sql` |
| `roles::{MIGRATOR, USER, WORKER, DEFINER}` | `src/lib.rs` | role names |
| `migrate` binary | `src/bin/migrate.rs` | refuses any role but `app_migrator` |
| `testing::TestDb` (feature `test-util`, dev only) | `src/testing.rs` | throwaway migrated DB per test, real role logins, local hosts only |
| `bootstrap/roles.sql` | admin runs once per server | 4 roles, runtime timeouts, closes the `postgres` DB to PUBLIC, asserts attributes + memberships (T-0080); works for a non-superuser (RDS) master |
| `bootstrap/maintenance_check.sql` | bootstrap-migrate step `roles`, after roles.sql | read-only: is `postgres` still open to PUBLIC → `roles: warning (...)` line |
| `bootstrap/app_database.sql` | admin, after roles.sql (bootstrap-migrate step `database`) | app database owner = app_migrator; one atomic DO block |
| Definer functions `auth_*`, `jobs_*` | SQL in `backend/migrations/` | listed in `SYSTEM_FUNCTIONS.md` |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | No role is SUPERUSER/BYPASSRLS/CREATEDB/CREATEROLE/REPLICATION; runtime roles own nothing and are members of no role | `tests/roles.rs::no_app_role_is_privileged_and_only_the_migrator_and_definer_own_objects`, `…::the_runtime_roles_really_log_in_as_themselves_and_cannot_escalate` |
| 2 | Every tenant table (any schema): `tenant_id uuid NOT NULL` FK tenants, `UNIQUE (tenant_id, id)`, ENABLE + FORCE RLS, exact `tenant_isolation` policy, composite FKs pairing tenant_id | `tests/catalog.rs::the_migrated_schema_passes_every_catalog_guard` + mutation tests `the_guard_inspects_every_schema_not_only_public`, `the_guard_enforces_tenant_id_column_rules_and_composite_key_pairing` |
| 3 | Tenant A can never read or write tenant B (both runtime roles, every tenant table) | `tests/isolation.rs::each_tenant_reads_only_its_own_rows_in_every_tenant_table`, `…::a_tenant_cannot_insert_update_delete_or_move_rows_of_another_tenant`, `…::composite_foreign_keys_reject_cross_tenant_references` |
| 4 | Every tenant table has isolation fixtures (`TENANT_TABLES`) | `tests/catalog.rs::every_tenant_table_has_read_and_write_isolation_fixtures` |
| 5 | No tenant context = no rows, fail closed; the db layer refuses a request without tenant | `tests/isolation.rs::without_tenant_context_the_db_layer_refuses_and_sql_sees_zero_rows` |
| 6 | `app.tenant_id` is transaction-local and never leaks through the pool | `tests/transactions.rs::tenant_transactions_set_the_tenant_locally_and_never_leak_it_through_the_pool`, `…::a_forbidden_session_level_set_cannot_poison_later_transactions`, `…::the_pool_resets_a_session_level_tenant_before_the_connection_is_reused` |
| 7 | Only `src/transaction.rs` sets `app.tenant_id`; production SQL text never carries values | `tests/sql_text_scan.rs::no_backend_source_builds_sql_text_from_values_or_sets_the_tenant_outside_the_db_crate` (+ 6 unit tests proving the rules bite, incl. `production_code_may_not_hide_dynamic_sql_behind_aliases_leaks_or_fragments`: `AssertSqlSafe` alias, `Box::leak`/`String::leak`, `QueryBuilder`, `format_args!`, clause fragments) |
| 8 | Runtime roles cannot write `id`; no unique key without tenant_id (no cross-tenant existence oracle) | `tests/catalog.rs::the_guard_refuses_runtime_written_ids_and_cross_tenant_unique_keys`, `tests/isolation.rs::a_tenant_cannot_probe_other_tenants_ids_through_key_conflicts` |
| 9 | A membership cannot be re-pointed (user_id / tenant_id immutable for runtime roles) | `tests/isolation.rs::a_membership_cannot_be_re_pointed_to_another_user_or_tenant` |
| 10 | Global tables (A1.1 list) have no table OR column grant to runtime roles; views usable by them are `security_invoker` | `tests/catalog.rs::the_guard_sees_column_level_grants_on_global_tables_and_views` |
| 11 | Only allow-listed extra policies (`definer_read` on the 2 membership tables) | `tests/catalog.rs::the_guard_allows_definer_read_policies_only_on_the_listed_tables` |
| 12 | Guard names are schema-qualified, independent of search_path | `tests/catalog.rs::the_guard_names_tables_by_schema_whatever_the_search_path` |
| 13 | No DB/role default for `app.*` or `search_path` | `tests/catalog.rs::the_guard_refuses_database_defaults_for_the_tenant_setting_and_search_path` |
| 13a | app_user / app_worker / app_definer hold no CREATE on any schema after migrations | `tests/catalog.rs::the_guard_refuses_leftover_create_privileges_on_schemas` |
| 14 | Every SECURITY DEFINER function: owner app_definer, pinned search_path, no PUBLIC EXECUTE, matches `SYSTEM_FUNCTIONS.md`; no other function executable by runtime roles | `tests/catalog.rs::the_migrated_schema_passes_every_catalog_guard` (+ `the_guard_inspects_every_schema_not_only_public`) |
| 15 | Auth functions return minimal columns, only for app_user; sessions bind to a tenant the user belongs to | `tests/auth_functions.rs` (5 tests, e.g. `auth_functions_are_callable_by_app_user_only`, `a_session_can_only_be_bound_to_a_tenant_the_user_belongs_to`) |
| 16 | Job queue: claim per tenant, SKIP LOCKED, lease token proves ownership, finite run_at clamped to the wall clock, default no retry | `tests/jobs.rs` (13 tests, e.g. `finishing_needs_the_lease_of_the_current_claim_not_a_worker_id`, `a_tenant_cannot_jump_the_queue_with_an_infinite_or_past_run_at`, `a_claim_is_clamped_to_the_wall_clock_not_to_the_transaction_start`, `retries_stop_at_max_attempts_and_the_default_is_no_retry`) |
| 17 | Runtime roles connect only to the app DB, no TEMP; statement / idle-tx timeouts set | `tests/roles.rs::the_runtime_roles_reach_only_the_app_database_and_never_create_temp_objects`, `…::the_runtime_roles_log_in_with_statement_and_idle_transaction_timeouts` |
| 18 | `migrate` runs only as app_migrator, idempotent; versions gapless from 1 | `tests/migrate_bin.rs` (2 tests), `src/migrations.rs::tests::versions_are_a_gapless_sequence_from_one` |
| 19 | Config/errors never echo URLs or SQL values | `src/config.rs::tests::debug_never_prints_the_url`, `…::url_is_required_and_validated_without_echo`, `src/error.rs::tests::display_is_fixed_text` |
| 20 | `/health` probe fails fast when the DB is down | `tests/transactions.rs::ping_reports_up_and_down` |
| 20a | The bootstrap SQL runs as a CREATEROLE/CREATEDB non-superuser (RDS master): never names SUPERUSER/REPLICATION/BYPASSRLS unless wrong, fails closed on any wrong attribute or missing ADMIN, keeps the admin's CONNECT on `postgres`; the app-database owner change leaves no self-granted membership (atomic + leftover revoke) | `tests/bootstrap_master.rs::a_createrole_createdb_master_runs_the_bootstrap_sql_and_every_failure_is_closed`; image level `bins/bootstrap-migrate/tests/acceptance.sh` section 8 |
| 20b | No app role is a member of any role but app_migrator → app_definer (SET, no INHERIT/ADMIN); no other role INHERITs an app role; roles.sql fails closed (0LP01) otherwise and resets `createrole_self_grant`; a `postgres` DB left open to PUBLIC is reported by `maintenance_check.sql` | `tests/bootstrap_master.rs` steps 4b–4d (7 membership mutations), `tests/roles.rs::no_app_role_is_privileged_and_only_the_migrator_and_definer_own_objects` |
| 20c | Phase 2 schema A (T-0090): `audit_events` append-only for every role incl. the owner (only a PII crypto-shred may UPDATE); timestamps set by the DB; typed settings; legal-entity formats + IBAN enc/bidx all-or-none; role assignments: `role_id` agrees with `role_code`, scope reference present exactly for LEGAL_ENTITY / ORG_UNIT, default SELF; composite FKs on the new references | `tests/platform_schema.rs` (7 tests) |
| 21 | `test-util` (raw connections, TestDb) never in release builds | manual check: `test-util` appears only under `[dev-dependencies]` of the crates that use it |

## 4. How to change X safely
**Add a tenant-owned table.** New migration (never edit a merged one) copying `0006_demo_rls_template.sql` + the id/grant
rules of `0007_db_hardening.sql` (checklist in README.md). Add `{ name, insert }` (insert WITHOUT `id`) to
`tests/common/mod.rs` `TENANT_TABLES`. Run `cargo test -p db`: the catalog guard + isolation tests now cover it.

**Add a SECURITY DEFINER function** (widens a cross-tenant door → claude-security review). Create it in a migration with
`SET search_path = pg_catalog, public, pg_temp` and schema-qualified names → create any trigger while app_migrator
still owns it → `SELECT migration_assign_definer('fn(args)', ARRAY['app_user'])` → row in `SYSTEM_FUNCTIONS.md` → tests.

**Change a definer function's body.** New migration: temporary `GRANT CREATE ON SCHEMA public TO app_definer`,
`SET LOCAL ROLE app_definer`, `CREATE OR REPLACE` (same signature + search_path), `RESET ROLE`, revoke (see 0007).

**Add a global table.** Needs an ADR (A1.1). Then add `public.<name>` to `GLOBAL_TABLES` in `tests/catalog.rs`;
no grants to runtime roles; access only through a definer function (or, for a pure catalog like `permissions`,
only through a FK from a tenant table: RI checks need no privilege of the runtime role).

**Add an extra RLS policy.** Needs an ADR-0002 amendment + claude-security; add the `(public.table, policy)` pair to
`DEFINER_READ_POLICIES`.

**Change a role attribute / timeout.** Edit `bootstrap/roles.sql` (idempotent) + adjust `tests/roles.rs` and
`tests/bootstrap_master.rs` (it must still run as a non-superuser master: README.md "RDS master"). Never add
`app.*` or `search_path` defaults. Existing servers get the change only when an operator re-runs it: say so in the PR
(deploy step, README.md "Re-run roles.sql").

**Change the transaction API.** Keep `set_config('app.tenant_id', $1, true)` as the first statement and only in
`src/transaction.rs`; run `tests/transactions.rs` and `tests/isolation.rs`.

## 5. Guarding tests (all in `cargo test -p db`, need Postgres 17 + `TEST_DATABASE_ADMIN_URL`)
`tests/catalog.rs` (10) · `tests/isolation.rs` (6) · `tests/platform_schema.rs` (7) · `tests/attendance_sheet.rs` (9) · `tests/roles.rs` (4) · `tests/bootstrap_master.rs` (1) · `tests/transactions.rs` (5) ·
`tests/auth_functions.rs` (5) · `tests/jobs.rs` (13) · `tests/migrate_bin.rs` (2) · `tests/sql_text_scan.rs` (7, no DB) ·
unit tests in `src/` (7). CI runs them in the `rust` job (`cargo test --workspace`) plus a named catalog step.

## 6. Dependents
- `bins/api` (T-0035 /health via `Database::ping`; Phase 2 modules run all SQL inside `TenantTx`).
- `bins/worker` (Phase 2: `jobs_claim` / `jobs_finish` through `SystemTx`, payload under `TenantTx`).
- Every Phase 2+ module crate (employees, payroll, …): tables follow the checklist; ids come back via `RETURNING id`.
- CI (`.github/workflows/ci.yml`, claude-devops): Postgres service + catalog step depend on the harness env vars.
- `infra/docker/` local DB mounts `bootstrap/roles.sql` (init map: `infra/docker/postgres/AREA.md`).
- `bins/bootstrap-migrate` embeds `bootstrap/roles.sql` and `bootstrap/app_database.sql` unchanged (`include_str!`).
