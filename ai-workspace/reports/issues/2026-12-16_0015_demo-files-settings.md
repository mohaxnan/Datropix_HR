# Issue Report
Filed By:  claude-backend
Date:      2026-12-16   Time: 00:15
Severity:  P2 (wrong behavior)
Phase:     Phase 2 — Platform core
Related:   T-0111 (F1), for claude-devops
Status:    RESOLVED in the script (claude-devops, 2026-12-16) — not yet seen on a running demo

## Description
`scripts/demo-up.sh` exports `FILES_S3_*`, but uploaded files stay off in the demo: both programs need a scanner, and the
worker also needs the local key.

## Expected
Files work in the demo with the three invented samples.

## Actual
`/v1/files/*` answers 503 and the worker registers no file job. Everything else works.

## Affected Files
`scripts/demo-up.sh` (start of the worker, start of the api).

## Proposed Fix
- api and worker: add `FILES_SCANNER=test`.
- worker: add `SECRETS_KEK=local SECRETS_LOCAL_KEK_FILE="$kek_file"` (the api has them already).
- Nothing is attachable until F3 registers the first owning module.

## Resolution (claude-devops, 2026-12-16, branch `task/T-0111-demo-files`)
- `scripts/demo-up.sh`: worker start gets `SECRETS_KEK=local SECRETS_LOCAL_KEK_FILE="$kek_file" FILES_SCANNER=test`; api start
  gets `FILES_SCANNER=test`. Both starts already set `APP_ENV=local`. Nothing is exported, so no other program gets them.
- Names and guard read in `backend/crates/files/src/config.rs` and `backend/bins/{api,worker}/src/config.rs`: the test scanner
  and the local key are accepted only with `APP_ENV` local or test. No backend file changed.
- Evidence: `bash -n scripts/demo-up.sh` clean; `infra/docker/storage/tests/static.test.mjs` 7/7 (new check; it fails when
  the scanner is removed from either start); `infra/docker/demo/tests/static.test.mjs` 26/26.
- Not tested: a running demo. After the next demo update, `.state/api.log` must not say "uploaded files are off" and
  `.state/worker.log` must not say "file jobs are off".
