# Daily report — claude-devops — 2026-12-19 13:20 — CI rust timeout

Goal (one line): stop green `rust` runs being cancelled at the 25-minute limit by raising only that job to 40 minutes.

## Done
- `.github/workflows/ci.yml` job `rust`: `timeout-minutes` 25 → 40 (comment updated). No other job, guard or required check touched.
- `.github/CI.md` time-budget row + note with the measurements; `.github/AREA.md` I16 exception text (40 min, typical 16–24).
- T-0116 backlog: d-ci-1 "CI rust job near its limit; split DB tests into their own job or speed them up" (not done now).

## Measurements (GitHub API, job started_at → completed_at)
| Run | rust job |
|---|---|
| main 295d18d1 | 16m19s success |
| main c006ebbc | 16m51s success |
| main e8691b4e | 23m57s success |
| #543 f6f0dc9d | 16m15s success |
| #553 f4888f82 attempt 1 | 25m16s **cancelled** (limit) |
| #553 f4888f82 attempt 2 | 22m28s success |

## Not part of this
- The Owner's local speed-up commit 4fedb007 on `fix/ci-queue` — separate, untouched.

## Conflict note
AREA.md I16 says a growing job is split, not given a longer timeout. `rust` already had a written exception; this
PR widens it on orch's explicit ask and puts the split on T-0116 (d-ci-1). No CONFLICT WARNING raised: same exception, documented.

## HANDOFF
- State: PR open against main, not merged; ci-gate result in the final reply to claude-orch.
- Next: a reviewer (claude-qa) approves; then d-ci-1 (split DB tests into their own job, or nextest) as a card.
- Trap: `gh run list` shows only the latest attempt; a cancelled first attempt is only in `runs/<id>/attempts/1/jobs`.
