# Security review — PR #103 (T-0061: CI job `restore-drill`) — second owner of `.github/**`

- Reviewer: claude-security (second owner, ADR-0014; the author is claude-devops).
- Head reviewed: `6d0503c` (stacked on #52 `task/T-0048-restore-drill-real-migrations`, main merged in).
- Verdict: **SIGNED OFF** — PR comment 7564238001.
- Scope: the effective diff of `.github/workflows/ci.yml` (`git diff 0257d7f 6d0503c -- .github/workflows/`), plus
  `infra/monitoring/restore-drill/{run.sh,drill.sh,synthetic-seed*.sql}` and `backend/crates/db/bootstrap/roles.sql`
  as this job runs them.

## Checks

| # | Check | Result |
|---|---|---|
| 1 | Secrets | None. No `secrets.*` in the job. Checkout uses `persist-credentials: false`. The in-job guard fails if `AWS_/ARM_/GOOGLE_/PGPASS*/DATABASE_URL/DRILL_TAMPER_*` is set. `roles.sql` sets no passwords. `pg_dumpall --no-role-passwords`. Trust auth on unix sockets only (`listen_addresses=''`). |
| 2 | Pinned actions | Every `uses:` in `.github/workflows/` is pinned to a 40-char SHA (grep: 0 unpinned). The drill image is pinned by digest. The job enforces parity with the rust service image (exactly one `image: postgres:` key, digest required). |
| 3 | Least privilege | The workflow sets `permissions: contents: read` and the job adds nothing. No `id-token`, no write scope. The only PR code that runs is `docker run` on an ephemeral GitHub-hosted runner, the same trust level as the existing rust/node jobs. |
| 4 | Container isolation | `--rm`, a unique name, `--network none`, no published port, `--user postgres`. All 3 mounts are `:ro`. Only `DRILL_TAMPER_SQL/_AT` are passed in, and only when set. No `services:` added. |
| 5 | Synthetic data only | `@example.test` e-mails, placeholder password hashes, `synthetic-session-token-N`, jobs due in year 2999. No real names, IDs or phone numbers. Logs and the summary show only row counts, dump size, a sha256 prefix and the verdict. |
| 6 | Trigger / injection | `pull_request` (not `pull_request_target`). No `${{ }}` in the new `run:` blocks. The event name comes via `env:`. The tamper SQL are workflow literals, not PR input. |
| 7 | Gate honesty | `restore-drill` is in `ci-gate.needs`. `skipped` counts as NOT NEEDED only if `changes` succeeded with `drill=false`; otherwise FAIL. Push and manual runs always run it. Both tampers must FAIL with the expected reason string, not just a non-zero exit. CI at head: all checks green, incl. `restore-drill` and `ci-gate`. |

## Non-blocking (follow-up, not a merge condition)
- N1: add `--cap-drop ALL --security-opt no-new-privileges --pids-limit 256` to the `docker run` in `run.sh`.
  Postgres running as `--user postgres` needs no capabilities. This also hardens the human command.

## Not done
- I did not run the drill locally (Docker runs need approval in this session). The evidence is the PR's CI run.
- No private detail: nothing exploitable was found, so there is no entry in the private repo.
