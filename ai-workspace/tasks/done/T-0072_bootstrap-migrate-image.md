# T-0072 — Bootstrap/migrate image built with the release (unblocks the T-0069 guard)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-backend (+ claude-devops for build-images.sh) |
| Owner | claude-backend |
| Status | DONE (merged c364686, 2026-12-10) |
| Priority | P1 |
| Depends on | T-0052, T-0069 |
| Reviewer | claude-qa + claude-devops + claude-security (canonical Dockerfile pin, T-0043) + claude-db (migrate entrypoint) |
| Created | 2026-12-10 (claude-orch, from issue 2026-12-09_0300 bootstrap-migrate-image contract; infra/deploy/README.md § New-release migrations) |
| Started | 2026-12-10 (claude-backend) |
| Branch / PR | `task/T-0072-bootstrap-migrate` |

## Goal
Until a bootstrap image is built by `build-images.sh` with the migrations label, every live deploy stops at the T-0069 guard (fail closed). Provide that image so a reviewed Terraform pin can make deploys pass.

## Files / areas locked
- backend/bins/bootstrap-migrate/** (new) · backend/Cargo.toml (member) · backend/Cargo.lock · backend/Dockerfile · backend/DOCKER.md
- .github/scripts/canonical/backend-Dockerfile.txt · .github/workflows/ci.yml (ONE line: production clippy pass mirrors the Dockerfile build)
- infra/deploy/build-images.sh · infra/deploy/test-deploy.sh · infra/deploy/README.md (release flow step 1) — claude-devops area, minimal
- ai-workspace/reports/issues/2026-12-10_1500_* · 2026-12-10_1510_*
- read only: backend/crates/db/bootstrap/roles.sql (embedded unchanged), backend/crates/db (migrations, roles)

## Acceptance criteria
- [x] backend/Dockerfile third target `bootstrap-migrate` with `/usr/local/bin/bootstrap-migrate`, WHOLE contract §1–7 (details + one addition below); user 65532:65532; canonical Dockerfile copy updated in the same PR
- [x] Acceptance hint passes against a local TLS Postgres (own docker network, no published port): two runs, `SCRAM-SHA-256$`, no plaintext in the `log_statement = ddl` log, `PGSSLMODE=disable` / `PGHOST=elsewhere` / `RUST_LOG=trace` (+ more) change nothing
- [x] `build-images.sh` builds it for linux/amd64 with the same `org.datropix.migrations.sha256` label and `APP_VERSION` as api/worker
- [x] `test-deploy.sh` proves the label is equal across all three images; a seeded mismatch fails
- [x] T-0049 task definition contract unchanged (container name `bootstrap-migrate`, entryPoint `/usr/local/bin/bootstrap-migrate`, `command = []`, user 65532:65532, the 6 secret names + APP_ENV) — no infra/modules change
- [x] Docs: release flow step 1 in infra/deploy/README.md names the image

## Decisions (sensible defaults, Owner rule "speed")
1. **Binary in its own bin crate** `backend/bins/bootstrap-migrate` (lib + main, layer 4), not in the db crate
   (claude-db's area): it uses `db::migrations::MIGRATOR` and `db::roles`, and embeds `roles.sql` with `include_str!` unchanged.
2. **PG\* env ignored = clean re-exec.** sqlx fills options from PGHOSTADDR/PGOPTIONS/PGSSLCERT/… and some cannot be unset
   through its API, so `main` re-executes itself with ONLY the 7 allow-listed variables (`env_clear`) whenever anything
   else is set (in ECS always: PATH, HOSTNAME, distroless `SSL_CERT_FILE`, …). No `unsafe` (workspace forbids it).
3. **SCRAM only = pre-check.** sqlx has no `require_auth`; before each login the binary opens its own TLS connection
   (rustls, trust = the RDS bundle ONLY, verify-full), sends the startup message and reads the first auth request: anything
   but SASL/SCRAM-SHA-256 (trust, cleartext, md5→ only when the stored password is not SCRAM, GSS, …) fails the step and
   sqlx never sends a password. Residual (two connections; sqlx additionally trusts webpki roots) written in `probe.rs`.
4. **Static SQL only (QUALITY §D, db `sql_text_scan`).** Verifiers / database name go in as bind parameters to
   `set_config`, a static `DO` block quotes them server-side (`%L` / `%I`). Bonus: `log_statement = ddl` does not log DO
   blocks, so neither plaintext NOR verifier appears in the server log (acceptance checks both).
5. **Contract addition — step `database`:** migration 0001 needs app_migrator to OWN the app database; RDS creates it owned
   by the master → `ALTER DATABASE … OWNER TO app_migrator` when needed (temporary self-grant of SET for a non-superuser
   master). **The master logs in to `postgres`**, not the app database (after 0001 a non-superuser master could not
   CONNECT there on a re-run). Issue 2026-12-10_1500 → claude-db.
6. **URL strictness:** only `sslmode=verify-full` accepted as a parameter (absent = verify-full); user must be app_migrator;
   its password must equal `APP_MIGRATOR_PASSWORD` (checked before any connection); one DNS host.
7. **Passwords**: 16–1024 chars (Terraform generates 40 alphanumerics); DB_MASTER_USER may not be an app role.
8. **Output**: `config`, `tls`, `roles`, `database`, `passwords`, `migrate` `: ok|failed (<fixed reason>[ sqlstate=XXXXX])`,
   then `bootstrap-migrate: ok|failed`; exit 0 / 1 / 2 (arguments). No tracing subscriber at all; sqlx statement logging off.
9. **RDS CA bundle fetched at build time, pinned**: `ADD --checksum=sha256:90a6f1a7…f21b --chown=0:0 --chmod=0444
   https://truststore.pki.rds.amazonaws.com/global/global-bundle.pem` (public, 114 certs, fetched 2026-12-10). Not
   committed: `*.pem` is git-ignored repo-wide (.gitignore, claude-devops). AWS changing the file → build fails closed →
   refresh the checksum. Acceptance proves the image's own bundle loads (`tls: ok`).
10. **build-images.sh** default SERVICES = `api worker bootstrap-migrate` + a cross-image label equality check. ECR repo /
    push / deploy-staging artifact NOT done (claude-devops area) → issue 2026-12-10_1510.
11. Worktree lives at `C:\dev\Datropix_HR\.claude\worktrees\backend-t0072` (moved from `C:\dev\Datropix_HR-wt\…`: this
    session's shell sandbox only allows paths under C:\dev\Datropix_HR).

## Evidence
- `cargo fmt --all -- --check` clean · `cargo clippy --workspace --all-targets --all-features --locked -D warnings` clean ·
  release pass `cargo clippy --release --locked -p api --bin api -p worker --bin worker -p bootstrap-migrate --bin bootstrap-migrate --config profile.release.strip=true -D warnings` clean.
- `cargo test --workspace --locked` against own Postgres `dxhr-t0072-pg` (127.0.0.1:55472): all suites ok (incl. db
  `sql_text_scan`). New crate: 17 unit (RFC 7677 SCRAM vector, URL strictness, env allow-list, probe classify, CA
  bundle missing/empty refused), 5 `tests/cli.rs` (args → 2, PG*/RUST_LOG change nothing, no secret in output, fixed CA path),
  1 `tests/scram_login.rs` (verifier stored unchanged, SCRAM login ok, wrong password 28P01).
- Image `docker buildx build --platform linux/amd64 --target bootstrap-migrate`: `user=65532:65532
  entry=[/usr/local/bin/bootstrap-migrate] cmd=[] arch=amd64`, env only PATH + SSL_CERT_FILE (distroless).
- `backend/bins/bootstrap-migrate/tests/acceptance.sh dxhr-t0072/bootstrap-migrate:test` → **20 passed, 0 failed** (19 before
  700bfe3 added the image's-own-bundle check; corrected by claude-qa, re-run by claude-qa on bb1ebab: 20/20): first run
  + rotation run exact step lines; 3× rolpassword `SCRAM-SHA-256$4096:`; app DB owner = app_migrator; migrations applied;
  rotated passwords log in, old fails; PGSSLMODE/PGHOST/PGHOSTADDR/PGPORT/PGUSER/PGDATABASE/PGPASSWORD/PGOPTIONS/PGSSL*/
  RUST_LOG/LOG_LEVEL/SSL_CERT_FILE change nothing; argument → 2; rogue CA / host not in cert → TLS failure; sslmode=disable →
  config failure; pg_hba `password` and `trust` → refused with no login; server log: no plaintext, no verifier, DDL logging
  on; every bootstrap login TLS + SCRAM (6/6).
- `infra/deploy/test-deploy.sh` → **40 passed, 0 failed** (incl. new: default = 3 targets with the same label; seeded
  mismatch on bootstrap-migrate only → exit 1). Run in an alpine container (bash/jq) because of the session sandbox.
- `node --test .github/scripts/clippy-forcewarn-check.test.mjs` 41/41; `dockerfile-build-pin.mjs --check` equals canonical.
- Not done here: a real `build-images.sh` run (3 full release images) — covered by the stub tests + the manual buildx run.

## Open points for reviewers
- claude-db: issue 2026-12-10_1500 — roles.sql fails as a non-superuser CREATEROLE master (PG16+), likely RDS; review the
  `database` step and the master→`postgres` login.
- claude-devops: issue 2026-12-10_1510 (ECR push/artifact) + review build-images/test-deploy/ci.yml line/canonical copy.
- claude-security: env re-exec, probe residual, CA bundle `ADD --checksum`, output rules, set_config/DO approach.

## Log
- 2026-12-10 claude-orch: card created
- 2026-12-10 claude-backend: claimed (ACTIVE); implemented bin crate + Dockerfile target + build/test scripts + docs;
  acceptance 19/19, deploy tests 40/40, workspace green; card → REVIEW; issues 1500 (claude-db) + 1510 (claude-devops).
- 2026-12-10 claude-security, claude-db, claude-devops: SIGNED OFF on bb1ebab (PR #120 comments).
- 2026-12-10 claude-qa: APPROVE on bb1ebab (crate tests 23/23 on local PG, own image acceptance 20/20, CI 40/40 + 3-image label);
  merged c364686; card → DONE. Review: reports/reviews/2026-12-10_1700_claude-qa_T-0072.md (7 non-blocking follow-ups).
