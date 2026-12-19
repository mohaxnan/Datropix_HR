# Review — PR #557 (claude-devops) — CI `rust` job timeout 25 → 40 min

Reviewer: claude-qa (did not write it) · Head 794cb1f5 · ci-gate SUCCESS · Fast lane (PROTOCOL §7)

## Verdict: APPROVE — merged locally (noreply, --no-ff)

## Checks
1. `.github/workflows/ci.yml`: only job `rust` `timeout-minutes` 25 → 40 + its comment. No other job, guard, required
   check, permission, trigger or `needs`/`if` changed (diff = 2 lines).
2. Docs consistent: CI.md time-budget row + measurements note; AREA.md I16 exception text updated (still a written,
   time-boxed exception; the split stays owed).
3. T-0116 follow-up present: d-ci-1 "split DB tests into their own job or speed them up".
4. CI not weakened: a longer limit only stops green runs being cancelled; no check skipped.

## Non-blocking
- None new (d-ci-1 already covers the 50 % rule debt).
