# backend/ — Rust + Axum workspace

Owner: claude-backend (skeleton created by T-0008). Layers and rules: `ai-workspace/architecture/module-boundaries.md`.
Full map, error format and logging conventions: `ai-workspace/context/code-structure.md`.

| Path | What lives here |
|------|-----------------|
| `crates/kernel/` | Layer 0 pure shared types: money, IDs, dates, context, errors, clock, PII marker |
| `crates/runtime/` | Layer 0 process runtime for bins only: env config, JSON logging + PII redaction, shutdown |
| `crates/access/` | Layer 1 permissions: registry, default roles, role assignments with data scopes, `require(permission, scope)` (`RoleAccess`), `/v1/access/*` services (T-0094) |
| `crates/audit/` | Layer 1 append-only audit log: `record` in the caller's transaction, filtered reads (T-0092) |
| `crates/identity/` | Layer 1 users, sessions, MFA (empty until T-0093) |
| `crates/jobs/` | Layer 1 Postgres job queue (ADR-0010): enqueue in the caller's transaction, schedules (cron), outbox, external writes (run once, OUTCOME_UNKNOWN + read-back), worker runtime (T-0110) |
| `crates/tenancy/` | Layer 1 company profile, legal entities, typed settings, feature flags (T-0092) |
| `crates/secrets/` | Layer 1 per-tenant envelope encryption: wrapped data keys, field encryption with AAD, blind index, rotation, crypto-shred, audit PII hook (T-0109) |
| `bins/api/` | Axum HTTP server (`/health`, `/openapi.json`, `/v1/tenancy/*`, `/v1/audit/events`) |
| `bins/worker/` | Background job runner: wires module handlers into `jobs::Worker` (T-0110) |
| `crates/db/` | Layer 0 infra (claude-db, T-0009): pool, tenant transactions (RLS), migrate binary, test DB harness — see its README |
| `migrations/` | Ordered SQL migrations `NNNN_<module>_<what>.sql`, embedded by `crates/db`; never edit a merged file |
| `Dockerfile`, `.dockerignore` | Container images for `api` and `worker` (T-0052): build + check in [DOCKER.md](DOCKER.md) |

Must NOT live here: frontend code, secrets, real personal data in tests or fixtures.

## Run it locally (clone → Postgres → roles → migrate → api)

Tools first (once per machine): Git, Rust via rustup, Docker Desktop, Node 24 — see the root
[README](../README.md) "Windows setup". Commands below start at the repo root. Synthetic data only.

1. **Postgres + roles.** Starts PostgreSQL 17 on `127.0.0.1:55432`. On the first start of an empty volume it
   runs `crates/db/bootstrap/roles.sql` for you (the four roles `app_migrator`, `app_user`, `app_worker`,
   `app_definer`), gives the login roles the local password and creates database `datropix`.
   `--wait` returns only when all of that is done.
   ```sh
   docker compose -f infra/docker/docker-compose.yml up -d --wait
   ```
   Using another Postgres instead? As its superuser run `psql -f backend/crates/db/bootstrap/roles.sql`, set the
   three login passwords (`ALTER ROLE … PASSWORD …`) and `CREATE DATABASE datropix OWNER app_migrator`
   (exactly what `infra/docker/postgres/init/10-bootstrap.sh` does), then adjust the URLs below.
2. **Environment.** `cargo` does NOT read `.env`; the variables must be in your shell.
   Copy the template once, then load it into each new terminal:
   ```powershell
   Copy-Item .env.example .env        # once; the placeholders already match the local compose database
   Get-Content .env | Where-Object { $_ -match '^[A-Z][A-Z0-9_]*=' } |
     ForEach-Object { $name, $value = $_ -split '=', 2; Set-Item "env:$name" $value }
   ```
   ```sh
   cp .env.example .env && set -a && . ./.env && set +a        # bash / Git Bash
   ```
3. **Migrate** (as `app_migrator`, via `DATABASE_MIGRATOR_URL`):
   ```sh
   cd backend
   cargo run -p db --bin migrate      # prints "database schema is up to date" when done
   ```
4. **API** (as `app_user`, via `DATABASE_URL`):
   ```sh
   cargo run -p api                   # listens on API_BIND_ADDR (default 127.0.0.1:8080)
   ```
   Check: open <http://127.0.0.1:8080/health> → `200 {"status":"OK","version":"0.1.0","database":"OK"}`.
   `database":"UNAVAILABLE"` with 503 = the API runs but cannot reach Postgres (step 1 or `DATABASE_URL`).
5. **Optional:** `cargo run -p worker` with `DATABASE_URL` pointing at role `app_worker` (same URL, user
   `app_worker`: the api's `app_user` may not claim jobs). Web app against this API: root `npm ci`, then
   `npm run dev -w @datropix/web` (see `web/README.md`).
6. **Stop:** Ctrl+C the API; `docker compose -f infra/docker/docker-compose.yml down` (add `-v` to wipe the data).

### Environment variables the backend reads
Names only — the safe local values are in [`.env.example`](../.env.example); real values live only in your `.env`
or the secret store.

| Variable | Read by | Required? |
|----------|---------|-----------|
| `DATABASE_URL` | api (pool, role `app_user`); worker (pool, role `app_worker` — its own value) | **yes** — both exit at start without it |
| `DATABASE_MIGRATOR_URL` | `db --bin migrate` (role `app_migrator`) | yes, for migrate |
| `API_BIND_ADDR` | api | no (default `127.0.0.1:8080`) |
| `APP_ENV`, `LOG_LEVEL`, `SHUTDOWN_TIMEOUT_SECONDS` | api, worker | no (defaults `local`, `info`, `20`) |
| `DATABASE_MAX_CONNECTIONS` | api, migrate | no (default `10`) |
| `TEST_DATABASE_ADMIN_URL`, `TEST_DATABASE_ROLE_PASSWORD` | `cargo test` only | no (local defaults) |

## Commands (run inside `backend/`, environment loaded as above)
```
cargo build --workspace
cargo test --workspace                                        # db tests need the Postgres from step 1
cargo run -p db --bin migrate                                 # needs DATABASE_MIGRATOR_URL
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo run -p api                                              # default binary; needs DATABASE_URL
cargo run -p api --bin dump-openapi                           # print the OpenAPI document (no DB needed)
cargo run -p worker
```
