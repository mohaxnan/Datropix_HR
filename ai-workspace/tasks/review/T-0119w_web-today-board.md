# T-0119w — Web: "Today" board (اليوم) — the app's home page

| Field | Value |
|-------|-------|
| Phase | Phase 2/3 — first value (spec `specs/workspace-today-and-employee-360.md` §4.1) |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (PR open, not merged) |
| Priority | P1 |
| Depends on | T-0119 backend part (`/v1/today/*`, session backend-T-0119-today) — NOT on origin at hand-in; built on a draft contract + MSW |
| Reviewer | claude-qa (one round, FAST LANE PROTOCOL §7); area sign-off claude-ux |
| Branch | `task/T-0119-web-today-board` |
| Worktree | `C:\dev\Datropix_HR\.claude\worktrees\web-t0119` |
| File locks | `web/src/modules/today/**` (new), `web/src/modules/home/HomePage.tsx` (deleted), `web/src/app/App.tsx` (route `/`), `web/src/app/*.test.tsx` + `web/src/modules/auth/auth.test.tsx` (home heading/imports), `web/src/mocks/todayHandlers.ts` (new) + `mockApiClient.ts` (one line), `packages/i18n/**` (new `today` namespace; `nav.home` → اليوم; unused `home.*` removed) |
| Created | 2026-12-11 (claude-web, on claude-orch's written brief — the orch card T-0119 was not on origin, so this web card records the web part) |

## Goal
The home page `/` becomes "اليوم": cards for expiring documents (30/60/90), contracts + probation ending,
approvals waiting for me + overdue, on leave today / later this week, new hires, headcount by legal entity /
org unit (simple chart), and an alert list with mark read / dismiss. Arabic RTL, mobile-friendly.

## Acceptance criteria
- [x] `/` renders the Today board; nav item "اليوم" / "Today"
- [x] Expiring documents: 30 / 60 / 90 switch (pressed buttons → `within_days` query), expired + window counts, soonest first, link to `/people/expiring-documents`
- [x] Contracts + probation ending (30 days): kind, end date, days-left badge
- [x] Approvals for me: pending + overdue counts, overdue first, link to the request and to `/approvals`
- [x] On leave: today + later this week, with type and date range
- [x] New hires (30 days) with org unit
- [x] Headcount: total + bar chart by legal entity / org unit (switch), biggest first; numbers are text, bars decoration
- [x] Alerts: severity badge (icon + text), unread count, mark read, dismiss (focus stays in list, announced), load more, failure keeps the alert and says why
- [x] Each card has its own loading / empty / error / denied / stale state (one card failing never blanks the board); "Refresh all"
- [x] ar + en strings (lazy `today` namespace, parity + Arabic-script test); logical CSS + tokens only (lint green)
- [x] Mobile: one column on phones, 2 from md, 3 from xl — checked in headless Edge at 390 px and 1366 px, RTL

## Decisions (my defaults — Owner asked for speed)
1. **Draft contract** in `web/src/modules/today/todayContract.ts`, shaped like the generated `paths`, used through the SAME generated client (cast view) → base URL, cookie, CSRF unchanged. When the backend adds `/v1/today/*` to `contracts/openapi.yaml`: regenerate, delete the draft file, switch types to `Schemas[...]`, align field names. Endpoints:
   `GET /v1/today/expiring-documents?within_days=30|60|90&limit` → `{as_of, counts{expired,within_30,within_60,within_90}, items[]}` ·
   `GET /v1/today/contract-endings?within_days&limit` → `{as_of, within_days, items[{contract_id, kind: CONTRACT_END|PROBATION_END, end_date, days_left, employee…}]}` ·
   `GET /v1/today/approvals?limit` → `{as_of, pending_count, overdue_count, items[{request_id, request_type_name_ar/en, requester_name_ar/en, waiting_since, overdue}]}` ·
   `GET /v1/today/on-leave` → `{as_of, today[], later_this_week[]}` ·
   `GET /v1/today/new-hires?within_days&limit` → `{as_of, within_days, items[{hire_date, org_unit_name_ar/en, employee…}]}` ·
   `GET /v1/today/headcount` → `{as_of, total, by_legal_entity[{id,name_ar,name_en,count}], by_org_unit[…]}` ·
   `GET /v1/today/alerts?limit&cursor` → `{unread_count, items[{alert_id, kind, severity INFO|WARNING|CRITICAL, title_ar/en, created_at, read_at, link{kind EMPLOYEE|APPROVAL_REQUEST, id}|null}], page}` ·
   `POST /v1/today/alerts/{id}/read` → alert · `POST /v1/today/alerts/{id}/dismiss` → 204.
   "employee…" = `employee_id, employee_code, employee_full_name_ar, employee_full_name_en`.
2. **One call per card** (not one big summary) so each section has its own permission (403 → denied on that card only) and failure.
3. **Shape guard**: a 2xx body missing the fields a card reads becomes that card's error state (no page crash on contract drift).
4. **No chart library**: a CSS bar list (`w-(--bar-size)` custom property) is enough for "simple charts"; avoids a new dependency + root lockfile change. Recharts can come later if richer charts are asked for.
5. **Stale**: a card whose `as_of` is older than 15 min shows the shared StaleNotice with refresh.
6. Row limit per card 8; windows: contracts 30 days, new hires 30 days (constants in `todayApi.ts`; company settings later per spec §7).
7. Spec §4.1 sections that depend on Jisr sync (sensitive changes, ClickUp, sync health) are NOT in this card — orch brief listed the native sections.

## Evidence — one run at the end, 2026-12-11
- `npm --prefix web run typecheck` → 0 errors
- `npm --prefix web run test` → 23 files, 455 tests; 452 passed + 3 timeouts (5 s) in untouched people/approvals tests under full-suite load; re-run `test -- src/modules/approvals src/modules/people` → 80/80 passed. New `today.test.tsx` 11 tests all pass (sections, window switch → query, grouping, mark read / dismiss + focus, action failure, per-card denied/error, empty states, stale, refresh all, Arabic)
- `npm --prefix packages/i18n run test` → 16 passed (today ar/en parity + Arabic script)
- `npm --prefix web run lint` → eslint + stylelint clean
- `npm --prefix web run build` → main chunk 492.2 kB ≤ 500 kB; `TodayPage` lazy chunk 22.6 kB; no physical left/right CSS
- Headless Edge (`vite --mode mock`): dir=rtl; desktop 1366 px no horizontal overflow; phone 390 px: 8 px overflow comes from the SHELL top bar (`ms-auto` menu cluster), same on `/people/expiring-documents` → issue filed, not this card
- NOT verified: against the real backend (not pushed yet)

## Follow-ups (→ T-0116 backlog / next card)
- Align with backend `/v1/today/*` contract when it lands; delete `todayContract.ts`.
- Shell top bar overflows 8 px at 390 px (issue 2026-12-11_2235_shell-topbar-overflow-phone.md).
- Jisr-sourced sections (sensitive changes, sync health) + "mark reviewed" when the connector mirror exists.
