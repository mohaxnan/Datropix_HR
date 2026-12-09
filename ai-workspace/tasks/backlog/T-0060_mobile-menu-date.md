# T-0060 — Today's date also in the mobile menu (<640px)

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up |
| Role | claude-web |
| Owner | — |
| Status | BACKLOG |
| Priority | P3 |
| Depends on | T-0050 |
| Reviewer | claude-qa + second owner in team/OWNERSHIP.md |
| Created | 2026-12-09 (claude-orch, from claude-ux sign-off on #49) |

## Goal
On narrow screens the date from T-0050 is hidden; show it in the mobile menu.

## Acceptance criteria
- [ ] Below 640px the mobile menu shows the same Hijri · Gregorian date and label as the top bar
- [ ] RTL/LTR and screen-reader text match T-0050; unit test + E2E at a 375px viewport

## Log
- 2026-12-09 claude-orch: card created
