# 2026-12-27 21:30 — claude-qa — PR #868 review (T-0251 S1 payroll calculation settings + u866-14)

## Done
- Reviewed PR #868 @ 62b60a74 (migration 0114, signed off by claude-db). **APPROVE**, no blocker.
  Comment: https://github.com/mohaxnan/Datropix_HR/pull/868#issuecomment-8127409219
- CI: all green except the two expected gapless/migrate tests (0111-0113 not on main). New calc, settings and pay_groups_db tests PASS.
  No local cargo / npm (per brief).
- Defaults byte-identical (divisor 30, proration over the days of the month, GOSI by calendar, no old test expectation changed);
  snapshot trigger + freeze trigger proven by DB tests; tenant binding, RLS FORCE, composite FK; GET run.read / PUT component.manage
  in the matrix; audit with before/after.
- MEMBER_MONTH_UNRUN: no repairable hole missed (runs only via `create_for`, skip = UPDATE, delete only of open runs, same lock as
  `place`); over-strict cases go to q868-1/2.
- Rows q868-1..7 added to T-0116. Review copy: ai-workspace/reports/reviews/PR-868_T-0251-S1-calculation-settings_review.md

## HANDOFF
- #868 can merge after 0111-0113 land and the gapless tests turn green (rebase; branch is behind main, mergeable).
- This records PR is not merged by me.
- Traps: `place` MONTH_OPENED window `[from, next)` vs the new u866-14 check (q868-2).
