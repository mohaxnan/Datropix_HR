# T-0126w — Employee self-service home (web part of T-0126)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — Core HR |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW (whole feature, one PR on main; draft-typed `/v1/me/*` until the backend PR lands) |
| Priority | P1 |
| Depends on | T-0126 backend (backend-T-0126-ess: `/v1/me/summary`, `/v1/me/payslips` (+ PDF), `/v1/me/violations`) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7); claude-ux optional (Arabic copy) |
| File locks | `web/src/modules/me/**` (new), `web/src/lib/selfService.ts` (new), `web/src/mocks/{meHandlers,mockApiClient}.ts`, `web/src/app/App.tsx`, `web/src/app/layout/NavLinks.tsx`, `web/src/modules/discipline/ViolationsPages.tsx` (export the table), `web/src/modules/letters/{LetterTemplatesPage,VerifyLetterPage,letters.test}.tsx` (ux312), `packages/i18n/{locales/*/me.json,locales/*/common.json,locales/*/letters.json,src/me.ts,src/index.ts,package.json,test/i18n.test.ts}`, backlog `T-0116` (5 lines) |
| Created | 2026-12-12 (claude-web, on orch instruction "EMPLOYEE SELF-SERVICE web (card T-0126 web part)") |
| Started | 2026-12-12 (claude-web) |

## Goal
A mobile-first, Arabic RTL home for the employee: leave balance, today's attendance, pending requests, my payslips
(list + PDF), my letters, my custody (acknowledge), my violations (مخالفاتي, read only). A user whose only role is
`employee` lands on it and sees only his own menu. Plus the small backlog items ux312-1..5 and w124-2.

## Acceptance criteria
- [x] `/me` home from one `GET /v1/me/summary`: attendance today (first in / last out / punches), leave balance per
      type, pending requests count, custody (held + waiting; "I received it" right on the card), latest payslip (net +
      PDF), recent letters (status + PDF), open violations count. A `null` section (no read on that module) is hidden.
- [x] `/me/payslips`: locked payslips newest first (gross / deductions / net, period), PDF download per row in the UI
      language (`?language=AR|EN`), failure shown on its row.
- [x] `/me/violations`: my violations by status (read only, reuses the discipline table) — closes w124-2.
- [x] Self-service-only user (`employee` role only): `/` = my home, menu = my screens only; other roles keep the
      Today board and get a "خدماتي" group (my page, payslips, violations).
- [x] Every state: loading / empty / error (retry) / denied (403) / not linked / stale day.
- [x] ar + en strings (lazy namespace `me`), logical CSS + tokens only (lint), bundle budget kept.
- [x] Tests with MSW handlers (synthetic data).
- [x] ux312-1 revoked letter on `/verify` uses the danger tone (ban icon + heading kept); ux312-2 embassy field label
      "السفارة الموجّه إليها الخطاب" (+ type hint aligned); ux312-3 the `{{employee.name}}` example renders through
      `<Trans>` inside `<Ltr>`; ux312-4 checked — no change: `/requests/<id>` is the requester's own view ("My requests"
      links there too); ux312-5 the unknown-placeholder warning is tied to the body textarea via `aria-describedby`.

## Decisions (defaults taken — Owner asked for speed; reviewer may challenge)
- W1 Shapes agreed directly with backend-T-0126-ess (cross-session, 2026-12-12): `MySummary`, `MyPayslipItem`
  (LOCKED runs only), `/me/payslips/{run_id}/pdf?language=AR|EN`, `/me/violations` = `ViolationPage`; no employee link
  → 200 with nulls / empty pages. The backend pushes its contract with its PR (batch), so `meApi` uses a draft cast
  (same pattern as payroll W1); types in `meTypes.ts` reuse `Schemas[…]` where they exist. Follow-up w126-2.
- W2 "Employee role sees only self menu" = every role code of the current membership is `employee` → self menu.
  Permissions are not in the session yet (T-0096 part B) → w126-1. Convenience only; the server decides each call.
- W3 Attendance is read only: the backend has no self-punch endpoint in T-0126 (→ w126-4). The card says lateness is
  calculated after the day ends (the summary carries punches, not a day status).
- W4 One summary call → page-level loading / error; cards show only their own empty text (no 7 error panels).
- W5 Payslip PDF only (no in-app payslip view for the employee): the HR payslip page reads run details the employee
  may not read. PDF language follows the UI language.
- W6 Custody: acknowledge from the home card for OPEN, unconfirmed items (existing `custody` endpoints; the server
  records EMPLOYEE); the full list stays on `/custody/mine`.

## Evidence
- `npm run typecheck -w web` clean; `npm run lint -w web` (eslint + stylelint, max-warnings 0) clean.
- `vitest run` (web): 40 files, 671 tests — new `me.test.tsx` 14 passed. In the full parallel run 7 tests in
  untouched modules (approvals, auth, people, time, today) hit the 5 s timeout on this machine; those 5 files re-run
  alone: 101/101 passed.
- `packages/i18n`: 25 tests passed (new lazy namespace `me`), typecheck clean.
- `npm run build`: built; check-built-css OK; check-bundle-budget 110 chunks, largest (shell) 494.6 kB ≤ 500 kB.
- Not done: real-browser pass against the real API (backend branch not pushed yet); the demo mock
  (`vite --mode mock`) serves `/v1/me/*`.

### Evidence — w126-2 closed (2026-12-12, after area sign-off of backend #323 @ 933ca9b)
- Branch merged `task/T-0126-employee-self-service` (#323 head 933ca9b; clean merge). `contracts/tools generate` on
  that tree → zero diff (client matches contract).
- `meApi` cast removed: plain `client.GET('/v1/me/…')` typed by the generated `paths`; `meTypes.ts` = `Schemas[…]`
  aliases (`MySummary`, `MyPayslipItem`, `MyPayslipPage`, `AttendanceToday`); `PdfLanguage` derived from operation
  `downloadMyPayslipPdf` (`AR|EN`, matches the backend). No UI change.
- `tsc -p web` clean; eslint on `me` + mock clean; `vitest run` 40 files 671/671 (3 untouched files hit the 5 s
  timeout in the parallel run, re-run alone 52/52).
- Merge order: #323 first, then this PR (it carries #323's commits until then).

## Follow-ups (hardening backlog T-0116: w126-1 … w126-5; w126-2 done)
