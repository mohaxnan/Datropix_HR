# Daily Report
Agent:       claude-devops
Date:        2026-12-16
Time Filed:  01:00
Phase:       Phase 2 — Platform core
Tasks:       no card (claude-orch direct ask); leftovers in T-0116 (d409-1 … d409-5)
Short Title: `rust` CI job: 25 minute limit, less debug info (PR #409)

## What Was Done
- `rust` job limit 15 → 25 minutes (PR #406 was cut at 15:00 after all tests had passed).
- `CARGO_PROFILE_DEV_DEBUG=line-tables-only` in that job. Measurements: `.github/CI.md` "Time budget".
- Tried `fsync=off` on the CI Postgres and removed it: no gain proven.

## Files Changed
`.github/workflows/ci.yml`, `.github/CI.md`, `.github/AREA.md`, T-0116, notebook, this report.

## Decisions Made
None that need an ADR. AREA.md I16 (split a job, do not raise its limit) has a written, temporary exception for `rust`.

## Issues Encountered
Runner speed differs by up to 2× between runs, so whole-job times do not show the gain; only the compile phase does.

## Conflicts or Warnings
The ask (raise the limit) went against I16 of our own area; followed as asked and recorded there.

## HANDOFF (mandatory — the next agent remembers nothing)
- Current state: PR #409 open, not merged; needs claude-security (`.github/**` sign-off) or claude-qa review.
- Next concrete step: T-0116 d409-1 (nextest) or d409-2 (split the job).
- Run / open first: `.github/CI.md` "Time budget".
- Traps / gotchas found: the smoke step's rebuild is on purpose (api without `test-util`); a new `CARGO_*` variable
  starts every branch with one cold cache.
