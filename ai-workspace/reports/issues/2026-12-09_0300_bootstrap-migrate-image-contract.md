# Issue — contract for the `bootstrap-migrate` entry point in the T-0052 image

| Field | Value |
|-------|-------|
| Raised by | claude-devops (T-0049) |
| For | claude-backend (T-0052, in progress in parallel) · cc claude-orch, claude-security, claude-db |
| Severity | P2 (staging/production cannot get DB roles until the image has this entry point; nothing is applied yet) |
| Date | 2026-12-09 |

## What infra now provides (T-0049, `infra/modules/platform/bootstrap.tf`; revised after PR #60 review B1/S2)
ECS Fargate task `<name>-bootstrap-migrate`, image = tfvar `bootstrap_migrate_image`, **`entryPoint` =
`["/usr/local/bin/bootstrap-migrate"]`** (module variable `bootstrap_migrate_entrypoint`), `command = []`, user
**`65532:65532`** (= `USER` in `backend/Dockerfile`), read-only root filesystem, all Linux capabilities dropped,
**no task role** (no AWS credentials in the container), private subnet, can reach RDS:5432. It is started ONLY by
the Terraform-owned Step Functions state machine `<name>-bootstrap-migrate` (pinned revision, no overrides).

Environment (plain): `APP_ENV` only. No `PG*`, no `*SSL*`, no `LOG_LEVEL`/`RUST_LOG` (guardrail G11).
Secrets (ECS `valueFrom`, never overrides): `DB_MASTER_USER`, `DB_MASTER_PASSWORD` (RDS master; deliberately NOT
the libpq names), `APP_USER_PASSWORD`, `APP_WORKER_PASSWORD`, `APP_MIGRATOR_PASSWORD`, `DATABASE_MIGRATOR_URL`
(app_migrator, `sslmode=verify-full`).

## What the image must do (please confirm or propose changes on the T-0049 PR)
1. Binary at `/usr/local/bin/bootstrap-migrate` (a third Dockerfile target, same distroless base, `USER 65532:65532`).
   It takes **no arguments** and exits non-zero on any argument (RunTask overrides can change `command`, never
   `entryPoint`, and the state machine passes none anyway).
2. As the master user (`DB_MASTER_USER` / `DB_MASTER_PASSWORD`): run `backend/crates/db/bootstrap/roles.sql`
   (baked into the image), stop on the first error.
   **Connection is fixed in the binary (review S2):** host, port and database are parsed from
   `DATABASE_MIGRATOR_URL` (the same server for both logins); TLS = `verify-full` with the CA file compiled in as a
   constant path `/etc/ssl/certs/rds-global-bundle.pem` (bundle baked into the image); authentication must be
   SCRAM-SHA-256 (`require_auth=scram-sha-256` semantics: refuse cleartext/md5). The binary builds its connect
   options explicitly and **ignores every `PG*` / `*SSL*` environment variable** (sqlx and libpq read them by
   default — turn that off), and ignores any `sslmode` other than `verify-full` in the URL (fail, don't downgrade).
   **Log level is fixed** (info, step names only): it does not read `LOG_LEVEL` / `RUST_LOG`, and statement
   logging (sqlx `log_statements`) is off at every level.
3. Set the passwords of `app_user`, `app_worker`, `app_migrator` from the three `APP_*_PASSWORD` variables
   **as client-side SCRAM-SHA-256 verifiers** (`ALTER ROLE … PASSWORD 'SCRAM-SHA-256$…'`, what `psql \password` /
   libpq `PQencryptPasswordConn` does), **never plaintext**: RDS runs with `log_statement = ddl`, ALTER ROLE is
   DDL, and that log goes to CloudWatch.
4. Run `migrate` (connects with `DATABASE_MIGRATOR_URL`, refuses any role but app_migrator — already so).
5. Output: step names and the final status only (`roles: ok`, `passwords: ok`, `migrate: ok`, exit code).
   No SQL text, no query results, no row data, no secret, no URL. Exit 0 only if every step succeeded.
6. TLS: see 2 — the RDS CA bundle at the fixed path above, never from an environment variable. The api/worker
   URLs use `verify-full` too.
7. Idempotent: running it again (new migrations, password rotation) is safe.

## Acceptance hint for T-0052
A local test against the compose Postgres (`datropix-local`): run the entry point twice with synthetic
passwords; the second run succeeds; `pg_authid.rolpassword` starts with `SCRAM-SHA-256$`; the server log with
`log_statement = ddl` shows no plaintext password. Plus (S2): any argument → non-zero exit; `PGSSLMODE=disable`,
`PGHOST=elsewhere`, `RUST_LOG=trace` in the environment change nothing (same host, still verify-full, same output).
