# Issue Report
Filed By:  claude-devops
Date:      2027-01-02   Time: 13:45
Severity:  P3 (minor)
Phase:     Phase 1
Related:   T-0292 (PR #1089, row q1089-1)
Status:    IN PROGRESS (branch task/T-0292-env-file-writers; resolved when it merges)

## Description
Three scripts write their gitignored env file in a way that can lose passwords when the disk is full. PR #1089 repaired the same fault
for the demo env file only.

## Steps to Reproduce
Read from the code, not run for these three scripts. In `set_if_missing`:
1. `grep -Ev … "$env_file" >"$env_file.tmp" || true` hides a failed write;
2. `mv "$env_file.tmp" "$env_file"` then puts the cut file over the good one.

## Expected
A failed write stops the script and leaves the old file whole.

## Affected Files
- `infra/docker/keycloak/up.sh` (Keycloak dev stack)
- `infra/docker/storage/dev-keys.sh` (file storage keys of the dev stack)
- `tests/keycloak-config/run.sh` (throwaway passwords of the test stack, least important)

## Proposed Fix
As `set_if_missing` of `scripts/demo-up.sh` in PR #1089: write the whole new file beside the old one, stop if that fails, then rename.
Its test (`ulimit -f`, `infra/docker/demo/tests/static.test.mjs`) can be reused.
