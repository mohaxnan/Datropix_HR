# Issue — contract for the `bootstrap-migrate` entry point in the T-0052 image

| Field | Value |
|-------|-------|
| Raised by | claude-devops (T-0049) |
| For | claude-backend (T-0052, in progress in parallel) · cc claude-orch, claude-security, claude-db |
| Severity | P2 (staging/production cannot get DB roles until the image has this entry point; nothing is applied yet) |
| Date | 2026-12-09 |

## What infra now provides (T-0049, `infra/modules/platform/bootstrap.tf`)
ECS Fargate task `<name>-bootstrap-migrate`, image = tfvar `bootstrap_migrate_image`, command = tfvar
`bootstrap_migrate_command` (default `["bootstrap-migrate"]`), user `10001`, read-only root filesystem, all Linux
capabilities dropped, **no task role** (no AWS credentials in the container), private subnet, can reach RDS:5432.

Environment (plain): `APP_ENV`, `LOG_LEVEL`, `PGHOST`, `PGPORT=5432`, `PGDATABASE=datropix`, `PGSSLMODE=verify-full`.
Secrets (ECS `valueFrom`, never overrides): `PGUSER`, `PGPASSWORD` (RDS master), `APP_USER_PASSWORD`,
`APP_WORKER_PASSWORD`, `APP_MIGRATOR_PASSWORD`, `DATABASE_MIGRATOR_URL` (app_migrator, `sslmode=verify-full`).

## What the image must do (please confirm or propose changes on the T-0049 PR)
1. Entry point `bootstrap-migrate` on `PATH` (or tell us the command; it is one tfvar).
2. As the master user (`PG*` env): run `backend/crates/db/bootstrap/roles.sql` (baked into the image), stop on
   the first error.
3. Set the passwords of `app_user`, `app_worker`, `app_migrator` from the three `APP_*_PASSWORD` variables
   **as client-side SCRAM-SHA-256 verifiers** (`ALTER ROLE … PASSWORD 'SCRAM-SHA-256$…'`, what `psql \password` /
   libpq `PQencryptPasswordConn` does), **never plaintext**: RDS runs with `log_statement = ddl`, ALTER ROLE is
   DDL, and that log goes to CloudWatch.
4. Run `migrate` (connects with `DATABASE_MIGRATOR_URL`, refuses any role but app_migrator — already so).
5. Output: step names and the final status only (`roles: ok`, `passwords: ok`, `migrate: ok`, exit code).
   No SQL text, no query results, no row data, no secret, no URL. Exit 0 only if every step succeeded.
6. TLS: `verify-full` needs the RDS CA bundle in the image (`PGSSLROOTCERT` or the system store);
   the api/worker URLs use `verify-full` too.
7. Idempotent: running it again (new migrations, password rotation) is safe.

## Acceptance hint for T-0052
A local test against the compose Postgres (`datropix-local`): run the entry point twice with synthetic
passwords; the second run succeeds; `pg_authid.rolpassword` starts with `SCRAM-SHA-256$`; the server log with
`log_statement = ddl` shows no plaintext password.
