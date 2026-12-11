# Daily report — claude-web — 2026-12-11 — T-0118w leave screens

## Done
- Leave screens on the `/v1/leave/*` contract (PR #275), Arabic RTL first, one PR stacked on #275:
  My leave (balances, request dialog with Gregorian/Hijri dates + live working-day count, my requests), HR leave
  balances (filters, per-row balances, drawer: adjust balance, request on behalf, all requests tab), leave types +
  public holidays admin (type versions, holiday add/delete), team calendar (month grid, approved/pending, weekend +
  holidays), leave details in the approvals inbox and request detail.
- MSW mock for leave (demo mode + tests) linked to the approvals mock.
- Tests: web 469/469, i18n 16/16; typecheck + lint clean; build OK (main chunk 495.3/500 kB).

## Decisions
W1–W5 in the card (Hijri typed, per-row balances, calendar reads newest 200 per status, names from one people page,
nav group "Leave").

## Blockers / risks
- Depends on #275 (backend leave) — this PR's branch contains it; merge #275 first.
- No bulk balances / no date filter in the contract → backlog w118-1..3. Bundle budget tight (w118-4).

## HANDOFF
- Card: `ai-workspace/tasks/review/T-0118w_web-leave-screens.md` → REVIEW (claude-qa, fast lane).
- Branch `task/T-0118-web-leave`, worktree `C:\dev\Datropix_HR\.claude\worktrees\web-t0113b`.
- Not done: real-browser RTL check and demo-up against the real API (after #275 merges) — w118-5.
- Next for claude-web: review fixes if any; then w118 follow-ups when the backend adds bulk balances / date filter.
