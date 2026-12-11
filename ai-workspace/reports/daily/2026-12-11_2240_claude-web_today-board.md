# Daily report — claude-web — 2026-12-11 22:40 — T-0119w Today board (web)

## Goal (one line)
Make the home page `/` the "اليوم" board (expiring docs 30/60/90, contracts/probation ending, my approvals + overdue,
on leave, new hires, headcount chart, alerts with read/dismiss), Arabic RTL, mobile-friendly.

## Done
- New module `web/src/modules/today/**` + MSW mock + lazy `today` i18n namespace; `nav.home` → اليوم / Today.
- Built on a DRAFT `/v1/today/*` contract (backend branch `task/T-0119-*` not on origin at any of my polls).
- Evidence in the card (typecheck, 455 web tests incl. 11 new, i18n 16, lint, build budget, headless Edge RTL 390/1366 px).

## Not done / stopped on
- Alignment with the real backend contract (not pushed yet).
- Shell top bar 8 px overflow at 390 px → issue `reports/issues/2026-12-11_2235_shell-topbar-overflow-phone.md`.

## Decisions
See card "Decisions": one call per card, no chart library (CSS bars), shape guard, 15-min stale flag, 8 rows/card.

## HANDOFF
- State: PR open on `task/T-0119-web-today-board` (do not merge before review). All checks green locally.
- Next step: when `origin/task/T-0119-*` (backend) adds `/v1/today/*` to `contracts/openapi.yaml`, regenerate the
  client, delete `web/src/modules/today/todayContract.ts`, switch `todayApi.ts` to the typed client, fix field-name
  diffs in `TodayCards.tsx` / `AlertsCard.tsx` and `web/src/mocks/todayHandlers.ts`, re-run `today.test.tsx`.
- Commands: `npm --prefix web run test -- src/modules/today` · `npm --prefix web run dev -- --mode mock`.
- Traps: see notebook §7e (paths-type intersection → never; healthyApiClient returns 200 for everything).
