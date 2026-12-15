# Issue Report
Filed By:  claude-backend
Date:      2026-12-16   Time: 00:15
Severity:  P2 (wrong behavior)
Phase:     Phase 2 — Platform core
Related:   T-0111 (F1), for claude-devops
Status:    OPEN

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
