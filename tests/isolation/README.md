# tests/isolation — cross-tenant isolation suite (T-0041)

Owner: claude-qa. Proves that tenant A can never read, write, move or infer tenant B's data, and goes
red on its own when a new tenant table, foreign key or SECURITY DEFINER function is added without
being covered. Part 1 (this crate today): closed-world coverage + SQL layer as the real runtime roles.
Part 2 (after T-0091…T-0094): API layer, identity tables, definer abuse tests, full mutation matrix, CI.

## Run

Needs the local Postgres of `infra/docker/docker-compose.yml` (or any local PG 17 superuser URL):

```sh
cargo test --locked --manifest-path tests/isolation/Cargo.toml
# another server:  TEST_DATABASE_ADMIN_URL=postgres://postgres:<pw>@127.0.0.1:<port>/postgres
```

It reuses the db crate's harness (`db::testing::TestDb`): one throwaway database per test, all
migrations applied, real `app_user` / `app_worker` logins. Local hosts only.

**Why a workspace of its own:** the backend image is built from `backend/` alone
(`backend/Dockerfile`: `COPY crates bins migrations` + `cargo build --locked`). A workspace member
outside `backend/` would break that build and its lockfile, so this crate has its own `[workspace]`
and `Cargo.lock`; it path-depends on `backend/crates/db` and `backend/crates/kernel`.

## What runs

| file | card AC |
|------|---------|
| tests/coverage.rs | I-COV-1, I-COV-3 (a–d, f), I-COV-4, I-SQL-7 FK registry; canaries |
| tests/sql_layer.rs | I-SQL-1, 2, 3, 4, 5, 7 (+ users-FK expected-fail → T-0093), 9, 11 (pg_stats); canary |
| tests/pool_leak.rs | I-SQL-6 runtime (pool of one, session-level bug, worker A job → B job) |
| tests/catalog_hardening.rs | I-SQL-8, I-SQL-11 (UUID ids, no shared sequences); canaries |
| tests/role_canary.rs | I-SQL-8 canary for a nested `pg_read_all_data` grant (cluster-wide, own binary) |
| tests/static_scan.rs | I-SQL-6 static (no session-level SET), I-SQL-10 (no SQL built from strings) |

Every SQL-layer test runs as **both** runtime roles on **every** registered tenant table.

## Adding a tenant table (3 steps)

1. Add a `TenantTable` to `src/registry.rs` with an insert fixture (granted columns only, never `id`;
   use `p.tag` for keys/codes and `p.marker` for free text). The suite seeds it in A and B from it.
2. For each FK from the new table to another tenant table, add an `FkProbe` (statement with `$1` =
   the referenced value as text, `$2` = A's tenant, `$3` = A's bare membership).
3. Run the suite. `cov1_…` / `every_composite_foreign_key_…` fail with the table / FK name until
   steps 1–2 are done; every `sql*` test then covers the table for both roles automatically.

Worked example: `public.role_permissions` — its fixture creates a role in the same statement (the
composite FK needs one of the same tenant) and its `FkProbe` points `role_id` at B's owner role.

A new **global** table (no `tenant_id`) needs an ADR-0002 A1.1 decision first, then a `GlobalTable`
entry; a new **definer function** needs its SYSTEM_FUNCTIONS.md row (claude-db) — I-COV-3 reads it.
I-COV-3 checks every definer by `pg_proc.oid`: a definer name must not be overloaded (the doc lists names
only), and its `search_path` must end with `pg_temp` (absent = searched first = hijackable).
