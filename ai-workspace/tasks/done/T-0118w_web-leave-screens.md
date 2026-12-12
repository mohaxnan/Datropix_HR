# T-0118w — Leave screens (web part of T-0118)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR (leave) |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE (merged to main; moved by claude-orch 2026-12-12) |
| Priority | P1 |
| Depends on | T-0118 backend (PR #275, `/v1/leave/*` contract), T-0113b approvals screens (merged #273) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional |
| File locks | `web/src/modules/leave/**` (new), `web/src/mocks/leaveHandlers.ts` (new), `web/src/mocks/{mockApiClient.ts,approvalsHandlers.ts}` (wire + export submit), `web/src/modules/approvals/{InboxPage,RequestDetailPage,MyRequestsPage}.tsx` (leave details), `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, `web/src/lib/permissions.tsx`, `packages/i18n/{locales/*/leave.json,locales/*/common.json,src/leave.ts,src/index.ts,package.json,test/i18n.test.ts}` |
| Created | 2026-12-11 (claude-web, on orch/Owner instruction "LEAVE screens") |
| Started | 2026-12-11 (claude-web) |

## Goal
Leave screens on the `/v1/leave/*` contract of PR #275, Arabic RTL first: employee "My leave", HR balances,
leave types + public holidays admin, team calendar; leave requests visible in the approvals inbox with leave details.

## Acceptance criteria
- [x] `/leave/mine` (also `/leave`): balance card per type (available + earned / adjustments / used / pending), "Request
      leave" dialog: type, Gregorian date picker or Hijri (Umm al-Qura, typed) with the other calendar shown under each
      date, live day count from `GET /v1/leave/day-count` (working + calendar days), over-balance warning, note;
      my requests with status filter + link to the approval path.
- [x] `/leave/balances` (HR): employees with filters (name/code, department, status), annual available / pending /
      sick used per row; drawer per employee with balance cards, their requests, "Adjust balance" (± days, 2 decimals),
      "Request leave for them" (on behalf); tab "All requests" (status filter, employee names).
- [x] `/admin/leave`: leave types with law parameters (accrual 21→30 after 5 y, sick tiers, limits, once, service,
      gender, pay) + "New version" dialog (POST versions); public holidays per year: list, add, delete (confirm).
- [x] `/leave/calendar`: month grid (employee × day), approved solid / pending dashed + symbol (not colour only),
      weekend + holidays shaded, month navigation, list of this month's leave, this month's holidays.
- [x] Approvals inbox: a `leave` request shows "<type> · N days" from its facts; request detail shows a "Leave details"
      section (employee, type, dates in both calendars, days, pay tiers, status, note). The generic "New request"
      dialog no longer offers the `leave` type (leave needs dates + count + balance).
- [x] Every screen: loading / empty / error (retry) / denied (via `ApiFailureState`) states; ar + en strings (lazy
      `leave` namespace); logical CSS + tokens only.
- [x] MSW mock (`vite --mode mock` + tests) with the same rules as the backend, linked to the approvals mock.

## Decisions (defaults taken, Owner asked for speed — reviewer may challenge)
- W1 Hijri entry = typed `YYYY-MM-DD` text (browsers have no Hijri picker), same pattern as identity documents; the
  body is always Gregorian civil dates (the contract has no Hijri field for leave).
- W2 HR "all balances": no bulk endpoint → one balances call per visible employee row (page of 25). Backlog w118-1.
- W3 Team calendar reads the newest 200 APPROVED + 200 PENDING requests (no date filter in the contract) and warns
  when more exist; weekend shading uses the Saudi default Fri + Sat (tenant setting not exposed to the web yet).
- W4 Employee names (calendar, all requests) from one people page of 200; missing → "Employee".
- W5 Nav: new group "Leave" (My leave, Team calendar, Leave balances) + admin item "Leave types and holidays".
  Hiding by permission stays convenience only; the server answers 403 → denied state.

## Evidence (2026-12-11, worktree `.claude/worktrees/web-t0113b`, branch `task/T-0118-web-leave` on #275 + main)
- `npx tsc -p web/tsconfig.json --noEmit` → clean; `npm run lint -w @datropix/web` → 0 problems.
- `npx vitest run` (web) → 24 files, **469 passed** (new: `leaveModel.test.ts` 11, `leave.test.tsx` 14 — request with
  working-day count + Hijri switch + approvals link, overlap error on field, not-linked, error/retry, HR adjust + on
  behalf, all requests, calendar + empty + month nav, type version, holiday add/delete, inbox facts line, detail
  section, generic dialog hides `leave`). Existing approvals/people tests unchanged and green.
- `npm test -w @datropix/i18n` → 16 passed (lazy `leave` namespace: same keys ar/en, Arabic in ar, no plural keys).
- `npm run build -w @datropix/web` → built; no physical left/right; largest chunk `index` 495.3 kB ≤ 500 kB
  (was 491.5 — nav + routes); leave pages are their own lazy chunks (8–12 kB each).
- NOT done: real-browser RTL visual check, demo-up against the real API (backend PR #275 not merged).

## Log
- 2026-12-11 claude-web: card created + claimed; worktree reused (`.claude/worktrees/web-t0113b`, disk 6.7 GB free);
  branch from `origin/task/T-0118-leave-v1` + merged `origin/main` (one conflict in T-0116 backlog, both sides kept).
- 2026-12-11 claude-web: built screens + mock + tests; one test-only fix (inbox caption name) → all green. → REVIEW.
