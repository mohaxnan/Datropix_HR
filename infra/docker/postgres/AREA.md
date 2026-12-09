# AREA — infra/docker/postgres (ADR-0014 change map)

Owner: **claude-db** · second reviewer: **claude-devops** (team/OWNERSHIP.md) · bible: ADR-0002 (+A1.2 roles).
The compose file one level up (`infra/docker/docker-compose.yml`) and `infra/docker/README.md` belong to
claude-devops (`infra/**`); their map is [../../AREA.md](../../AREA.md). This map covers only the Postgres init
folder that the compose file mounts.

## 1. Purpose
First-start bootstrap of the LOCAL development Postgres (compose project `datropix-local`). On an empty data volume
the image runs every script in `init/`; ours turns a bare server into the shape the backend and the db test harness
expect: the four ADR-0002 roles, local throwaway passwords, and the app database owned by `app_migrator`.
Local only: synthetic data, passwords that protect nothing (port bound to 127.0.0.1). Staging/production never use it.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `init/10-bootstrap.sh` | mounted at `/docker-entrypoint-initdb.d/` | runs ONCE per empty volume; `set -eu` + `ON_ERROR_STOP=1` so a failure stops the init |
| roles | from `backend/crates/db/bootstrap/roles.sql` (mounted read-only at `/bootstrap/roles.sql`) | `app_migrator`, `app_user`, `app_worker` (LOGIN), `app_definer` (NOLOGIN); runtime timeouts; `postgres` DB closed to PUBLIC |
| passwords | env `APP_ROLE_PASSWORD` (compose: `LOCAL_APP_ROLE_PASSWORD`, default `local-dev-password`) | set for the 3 login roles via psql variables, never interpolated into SQL text |
| app database | env `APP_DB_NAME` (compose: `datropix`) | `CREATE DATABASE … OWNER app_migrator`; migrations then run as app_migrator |

What others rely on: after `docker compose … up -d --wait` returns, the four roles and database `datropix` exist,
the three login roles accept the local password, and the superuser `postgres` can create throwaway test databases
(`TEST_DATABASE_ADMIN_URL`).

## 3. Invariants
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Roles come ONLY from `backend/crates/db/bootstrap/roles.sql`; this folder never creates or alters a role attribute itself (only passwords) | manual check (review); `backend/crates/db/tests/roles.rs::no_app_role_is_privileged_and_only_the_migrator_and_definer_own_objects` fails if a role gets extra attributes |
| 2 | Init is fail-closed: any SQL error aborts the init (`set -eu`, `ON_ERROR_STOP=1`), so the container never reports healthy half-bootstrapped | compose healthcheck (TCP, needs DB `datropix` + all 4 roles) — `infra/docker/docker-compose.yml` |
| 3 | No real secret, no real personal data; local passwords come from env with a throwaway default | manual check (review) |
| 4 | The app database `datropix` is owned by `app_migrator`, never by a runtime role | manual check (review); not tested — the test harness creates its own `test_*` databases and does not inspect `datropix` |
| 5 | The password is passed as a psql variable (`:'role_password'`), never spliced into SQL text | manual check (review) |
| 6 | Local server = CI server version (`postgres:17.6-alpine`), so local tests mean what CI tests mean | `infra/AREA.md` I3 (claude-devops) — compose image vs `.github/workflows/ci.yml` service image |

## 4. How to change X safely
**Change a role attribute or timeout.** Do NOT edit this folder: edit `backend/crates/db/bootstrap/roles.sql` (see
`backend/crates/db/AREA.md` §4). Existing local volumes do not re-run init, so after such a change either wipe
(`docker compose -f infra/docker/docker-compose.yml down -v` then `up -d --wait`) or re-run roles.sql on the running
container: `docker compose -f infra/docker/docker-compose.yml exec -T postgres psql -U postgres -d postgres -v ON_ERROR_STOP=1 -f /bootstrap/roles.sql`
(roles.sql is idempotent; passwords are untouched).

**Add an init step** (e.g. an extension the app needs). Prefer a migration (runs everywhere, not only locally).
Only server-level things that a migration cannot do (roles, databases) belong here: add `20-<what>.sh` (scripts run
in name order), keep `set -eu` + `ON_ERROR_STOP=1`, and make the healthcheck prove it if the backend depends on it.

**Change the database name or password variables.** Update the compose env (claude-devops' file, via a card), the
healthcheck, `backend/crates/db/README.md` and `.env.example` (append-only) together; run `cargo test -p db`.

## 5. Guarding tests
No test runs this script directly; it is proven every time the local DB starts: the compose healthcheck only passes
after init finished, and `cargo test -p db` (local, `TEST_DATABASE_ADMIN_URL` = this server's superuser) exercises the
roles it created (`tests/roles.rs`, 4 tests). CI does NOT use this folder: the `rust` job runs `roles.sql` directly
against its own Postgres service (`.github/workflows/ci.yml`), so a change to roles.sql is tested in CI either way.

## 6. Dependents
- `infra/docker/docker-compose.yml` (claude-devops): mounts `init/` and `roles.sql`; its healthcheck assumes the 4 roles + `datropix`.
- `backend/crates/db` test harness (`src/testing.rs`, `TestDb`): logs in as the roles with the local password.
- Every developer's local `cargo run -p db --bin migrate` / `cargo test` setup (`backend/crates/db/README.md`).
