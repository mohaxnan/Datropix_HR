# crates/db — PostgreSQL access (layer 0 infra)

Owner: claude-db. Bible: ADR-0002 (+ Amendment A1), ADR-0010, ADR-0013.
Library choice (T-0009): **sqlx 0.9** — explicit SQL, explicit transactions, embedded migrations.
SeaORM was rejected: an ORM hides the SQL that RLS correctness depends on. Runtime query API for now;
compile-time `query!` macros can be adopted later with committed `.sqlx` offline data.

## What lives here
| Path | What |
|------|------|
| `src/database.rs` | `Database`: pool of ONE runtime role. No raw pool accessor. `ping()` for `/health`. Every connection runs `RESET ALL` when it goes back to the pool (a stray session-level `SET app.tenant_id` cannot leak). |
| `src/transaction.rs` | `TenantTx` (sets `app.tenant_id` transaction-locally first) · `SystemTx` (tenant = '', for definer functions only) |
| `src/config.rs` | `DbConfig::from_env(env, "DATABASE_..._URL")`; `Debug` redacts the URL |
| `src/error.rs` | `DbError` (fixed `Display`, no SQL values) → `kernel::AppError` (503 / 500) |
| `src/migrations.rs` | `MIGRATOR` = `backend/migrations/*.sql` embedded at compile time |
| `src/bin/migrate.rs` | `cargo run -p db --bin migrate` — refuses any role but `app_migrator` |
| `src/testing.rs` | feature `test-util`: `TestDb` = throwaway migrated database per test, real role logins |
| `bootstrap/roles.sql` | cluster-level role creation, run once per server by an admin BEFORE migrations |
| `SYSTEM_FUNCTIONS.md` | every SECURITY DEFINER function; CI compares it with the database |
| `tests/` | isolation, catalog (CI guard), roles, auth functions, job queue, transactions, migrate binary |

What must NOT live here: business logic, HTTP, per-module repositories (modules own their SQL and run
it inside a `TenantTx`).

## How to use (for module crates)
```rust
let mut tx = db.begin_for_request(&request_context).await?; // MissingTenantContext if no tenant
let rows = sqlx::query("SELECT ... FROM employees WHERE tenant_id = $1")   // app-side filter too (ADR-0002 §6)
    .bind(tx.tenant().tenant_id.as_uuid())
    .fetch_all(&mut *tx).await?;
tx.commit().await?;
```
Never `SET app.tenant_id` (session level) anywhere; never call `set_config` yourself.

## New tenant-owned table — checklist (CI enforces it)
Copy `migrations/0006_demo_rls_template.sql`: `tenant_id uuid NOT NULL` + FK to `tenants (id)` ·
`UNIQUE (tenant_id, id)` · composite FKs pairing `tenant_id` with `tenant_id` · ENABLE + FORCE RLS ·
policy `tenant_isolation` with the exact NULLIF expression · explicit GRANTs · an entry with its insert
fixture in `tests/common/mod.rs` `TENANT_TABLES` (read + write isolation tests then run on it).

What `tests/catalog.rs` checks, in EVERY non-system schema (not only `public`): each relation is a
tenant table with the rules above or an A1.1 global table (`GLOBAL_TABLES`); no materialized views or
foreign tables; views usable by runtime roles are `security_invoker`; the only extra policies are the
`DEFINER_READ_POLICIES` allow-list (FOR SELECT TO app_definer); every SECURITY DEFINER function matches
`SYSTEM_FUNCTIONS.md`. Each check has a mutation test that applies a bad migration and expects a report.

## Job queue contract (ADR-0010)
`jobs.max_attempts` defaults to 1 (no automatic retry); only jobs that are safe to repeat set more,
explicitly. `jobs_claim` returns a random `lease_token` per claim; `jobs_finish(job_id, lease_token, …)`
accepts only that token (the worker id is a label). `run_at` must be finite; a past `run_at` is clamped
to the enqueue time.

## Run the tests
```sh
docker compose -f infra/docker/docker-compose.yml up -d --wait   # once; Postgres 17 on 127.0.0.1:55432
cd backend && cargo test -p db                              # or --workspace
```
CI needs a Postgres 17 service and `TEST_DATABASE_ADMIN_URL` (superuser). No Postgres → the db tests
FAIL (by design: isolation tests must never silently skip).
