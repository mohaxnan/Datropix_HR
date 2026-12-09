# AREA — backend/bins/bootstrap-migrate (ADR-0014 change map)

Owner: **claude-backend** · second reviewer: **claude-qa** (team/OWNERSHIP.md `backend/**`) · also review: claude-security
(TLS / secrets / log rules), claude-db (roles.sql + database-owner step), claude-devops (image + ECS task contract).
Contract: issue `ai-workspace/reports/issues/2026-12-09_0300_bootstrap-migrate-image-contract.md`; infra side:
`infra/modules/platform/bootstrap.tf`. Card: T-0072.

## 1. Purpose
One-shot deploy step run ONLY by the Terraform-owned Step Functions state machine `<name>-bootstrap-migrate` (ECS task,
container name `bootstrap-migrate`, entryPoint `/usr/local/bin/bootstrap-migrate`, `command = []`). Steps: `config` →
`tls` → `roles` (roles.sql, master) → `database` (owner = app_migrator) → `passwords` (SCRAM verifiers) → `migrate`
(app_migrator). Image: `backend/Dockerfile` target `bootstrap-migrate`, built by `infra/deploy/build-images.sh`.

## 2. Entry points / public interface
| Item | Where | Notes |
|------|-------|-------|
| `main` | `src/main.rs` | no arguments (exit 2); re-exec with only the allow-listed env; current-thread runtime |
| steps | `src/lib.rs::run` | output = `<step>: ok` / `<step>: failed (<fixed reason>)`, then `bootstrap-migrate: ok|failed` |
| Environment | `src/env.rs::ALLOWED` | `APP_ENV`, `DB_MASTER_USER`, `DB_MASTER_PASSWORD`, `APP_USER_PASSWORD`, `APP_WORKER_PASSWORD`, `APP_MIGRATOR_PASSWORD`, `DATABASE_MIGRATOR_URL` |
| CA bundle | `backend/Dockerfile` `ADD --checksum=sha256:…` of the public RDS global bundle → image `/etc/ssl/certs/rds-global-bundle.pem` | constant path `lib.rs::CA_BUNDLE` |

## 3. Invariants (what must never break)
| # | Invariant | Guarded by |
|---|-----------|------------|
| 1 | Any argument → exit 2, argument not echoed | `tests/cli.rs::any_argument_exits_2_without_echo`, acceptance |
| 2 | No variable outside the allow-list reaches sqlx (`PG*`, `*SSL*`, `RUST_LOG`, `LOG_LEVEL` change nothing) | `env.rs` tests, `tests/cli.rs::url_downgrade_is_refused_and_libpq_variables_change_nothing`, acceptance |
| 3 | TLS verify-full only, CA from the fixed path; URL `sslmode` other than verify-full and any other URL parameter fail | `target.rs` tests, acceptance (rogue CA, wrong host, sslmode=disable) |
| 4 | No password is sent unless the server asks for SCRAM-SHA-256 | `probe.rs` tests, acceptance (pg_hba `password` / `trust`) |
| 5 | Passwords set as client-side SCRAM verifiers, values only as bind parameters (static SQL, QUALITY §D) | `scram.rs` RFC 7677 vector, `tests/scram_login.rs`, db `sql_text_scan`, acceptance |
| 6 | Output: step names + fixed reasons (+ SQLSTATE / migration number) only — no SQL, URL, secret, server message | `tests/cli.rs::assert_no_secret`, `probe.rs::error_response_keeps_only_the_sqlstate` |
| 7 | Idempotent (re-run = rotation) | acceptance second run |

## 4. How to change X safely
**New step / new SQL.** Static `&'static str` SQL only; values as bind parameters (set_config + DO block if the
statement takes none). Add the step to the acceptance expected output.
**Refresh the RDS bundle.** When AWS changes https://truststore.pki.rds.amazonaws.com/global/global-bundle.pem the image
build fails (pinned checksum, fail closed): verify the new file, put its sha256 in the Dockerfile `ADD --checksum` +
regenerate the canonical copy in the same commit; claude-security review. (`*.pem` is git-ignored repo-wide, so the
bundle is not committed.)
**Contract change (env names, entrypoint, user).** Same PR as `infra/modules/platform/bootstrap.tf` + guardrails; ask
claude-devops + claude-security.

## 5. Guarding tests
`cargo test -p bootstrap-migrate` (unit + `tests/cli.rs`; `tests/scram_login.rs` needs `TEST_DATABASE_ADMIN_URL`).
Image level: `tests/acceptance.sh <image>` (docker only; own network `dxhr-t0072-acc-*`, no published port).

## 6. Dependents
ECS task definition `<name>-bootstrap-migrate` (T-0049), deploy.sh migration guard (T-0069, label equality), release
flow in `infra/deploy/README.md`.
