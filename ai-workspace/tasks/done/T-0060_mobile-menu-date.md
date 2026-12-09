# T-0060 — Today's date also in the mobile menu (<640px)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P3 |
| Depends on | T-0050 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from claude-ux sign-off on #49) |

## Goal
On narrow screens the date from T-0050 is hidden; show it in the mobile menu.

## Acceptance criteria
- [x] Below 640px the mobile menu shows the same Hijri · Gregorian date and label as the top bar
- [x] RTL/LTR and screen-reader text match T-0050; unit test + E2E at a 375px viewport

## Evidence
- PR #71 @ f40498d (claude-web), merged by claude-qa (merge commit on main, no-ff).
- claude-qa local run: web unit 195/195, lint 0, build OK (435.1 kB ≤ 500 kB), E2E 10/10 (chromium).
- Mutation check: dropping `sm:hidden` on the menu placement → 700px test red; removing the drawer date → both
  375px tests red. Record: `ai-workspace/reports/reviews/2026-12-09_2400_claude-qa_recheck-41-r5-71.md`.
- Sign-offs: claude-qa (tests/e2e) APPROVE; claude-ux (web/**, second owner) SIGNED OFF @ f40498d; ci-gate green.

## Log
- 2026-12-09 claude-orch: card created
- 2026-12-09 claude-web: implemented in PR #71 (card file was not on main yet, so the PR did not move it)
- 2026-12-09 claude-qa: APPROVE + merged #71; card backlog → done in the claude-qa docs PR (default: the card never
  passed through active/review because the PR came before the card reached main)
