# bootstrap-migrate

One-shot deploy binary: it prepares the production database and applies the migrations. It runs once per
deploy as an ECS task started by the Terraform-owned Step Functions state machine `<name>-bootstrap-migrate`.
It is not a server and not used in local development (locally, the db test harness and `sqlx migrate` do this).

Deeper notes (invariants, how to change it safely, guarding tests): [AREA.md](AREA.md).

## What it does

Steps, in order; each prints one line `<step>: ok` or `<step>: failed (<fixed reason>)`, then
`bootstrap-migrate: ok|failed`:

| Step | What happens |
|------|--------------|
| `config` | reads and checks the environment variables below (names are reported, never values) |
| `tls` | loads the RDS CA bundle from the fixed path `/etc/ssl/certs/rds-global-bundle.pem` (TLS verify-full only) |
| `roles` | runs `backend/crates/db/bootstrap/roles.sql` as the master user (on the `postgres` database) |
| `database` | makes `app_migrator` the owner of the URL's database (it must already exist; RDS creates it) |
| `passwords` | sets the app role passwords as client-side SCRAM-SHA-256 verifiers (bind parameters only) |
| `migrate` | applies `backend/migrations` as `app_migrator` |

It is idempotent: a re-run is a password rotation plus "no new migrations".

## How it is run

- **No arguments.** Any argument → exit code 2 (the argument is not echoed). The ECS task sets `command = []`.
- **Environment only** (set by the ECS task from Secrets Manager; any other variable is dropped by a
  clean-environment re-exec, so `PG*`, `RUST_LOG` etc. change nothing):
  `APP_ENV`, `DB_MASTER_USER`, `DB_MASTER_PASSWORD`, `APP_USER_PASSWORD`, `APP_WORKER_PASSWORD`,
  `APP_MIGRATOR_PASSWORD`, `DATABASE_MIGRATOR_URL` (login `app_migrator`, same password as `APP_MIGRATOR_PASSWORD`,
  no URL parameter other than `sslmode=verify-full`). Passwords are 16–1024 characters.
- **Exit codes:** 0 = all steps ok · 1 = a step failed · 2 = called with arguments.
- **Image:** `backend/Dockerfile` target `bootstrap-migrate` (entrypoint `/usr/local/bin/bootstrap-migrate`), built by
  `infra/deploy/build-images.sh`; the release flow is in [infra/deploy/README.md](../../../infra/deploy/README.md).

Output never contains SQL, URLs, secrets or server messages — only step names, fixed reasons, a SQLSTATE or a
migration number.

## Contract

- Image ⇄ infra contract: [issue 2026-12-09_0300](../../../ai-workspace/reports/issues/2026-12-09_0300_bootstrap-migrate-image-contract.md).
- Infra side (task definition, state machine, secrets): [infra/modules/platform/bootstrap.tf](../../../infra/modules/platform/bootstrap.tf).
- A change to env names, entrypoint or user goes in the same PR as `bootstrap.tf` (claude-devops + claude-security review).

## Tests

- `cargo test -p bootstrap-migrate` — unit + CLI tests; `tests/scram_login.rs` also needs `TEST_DATABASE_ADMIN_URL`.
- `tests/acceptance.sh <image>` — image-level acceptance (Docker only, own network, no published port).
