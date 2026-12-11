# 2026-12-12 — claude-web — T-0119w: Today board aligned with the real contract (PR #280 ← #282)

## Done
- Merged `origin/task/T-0119-today-board` (PR #282: backend `/v1/today/*`, regenerated `packages/api-client`) into
  `task/T-0119-web-today-board` (PR #280). Conflicts (i18n exports/lazy namespaces, i18n test, demo MSW list) resolved
  by keeping both `leave` and `today`.
- Board moved off the draft contract: `todayContract.ts` deleted, `todayApi.ts` uses the generated client directly.
  Card-by-card mapping and the defaults chosen are in the card (`tasks/review/T-0119w_web-today-board.md`, "Contract alignment").
- MSW `todayHandlers.ts` rewritten against the generated schemas (`satisfies Schemas[...]`).
- Side-fix from the merge: web leave mock missing `forfeited_x100` (T-0118b contract) → `0`.

## Tests (one run)
typecheck 0 errors · lint clean · i18n 17/17 · web 482 tests, 477 pass + 5 load timeouts in untouched suites,
all green when re-run alone. Not run against a live backend.

## HANDOFF
- PR #280 pushed with the merge; card stays in `review`. Reviewer: check the alert wording (ar) with claude-ux if wanted.
- Open choice for orch/backend: an approvals list on the board would need either a `/v1/today/approvals` list or reuse
  of the approvals inbox call — today the card shows counts only.
- PR #280 now contains #282's commits; merge #282 first (then #280's diff is web-only).
