# T-0130w — Notifications screens (web part of T-0130)

| Field | Value |
|-------|-------|
| Phase | Phase 4 — "Proactive alerts engine" |
| Role | claude-web |
| Owner | claude-web |
| Status | DONE |
| Priority | P1 |
| Depends on | T-0130 contract (branch `task/T-0130-notifications-alerts`, commit 9850fc8 — merged into this branch) |
| Reviewer | claude-qa (fast lane, PROTOCOL §7) |
| File locks | `web/src/modules/notifications/**` (new), `web/src/mocks/notificationsHandlers.ts` (new), `web/src/mocks/mockApiClient.ts`, `web/src/app/App.tsx`, `web/src/app/layout/{TopBar,NavLinks}.tsx`, `web/src/modules/people/EmployeeProfilePage.tsx` (`?tab=`), `packages/i18n/{package.json,src/index.ts,src/notifications.ts,locales/*/notifications.json,locales/*/common.json,test/i18n.test.ts}` |
| Created | 2026-12-12 (claude-web, on orch instruction "NOTIFICATIONS screens (T-0130w)") |
| Started | 2026-12-12 (claude-web) |
| Branch | `task/T-0130w-web-notifications` (origin/main + merge of `task/T-0130-notifications-alerts`) |

## Goal
Bell in the header with the unread count (polite polling, paused when the tab is hidden), dropdown with the latest
items, full page `/notifications` (paging, mark read / mark all read), each notification written from kind +
params in ar/en and linking to its screen; alert settings page (HR). Unknown kind → generic text. Mobile-first,
RTL, Arabic plural forms. Main bundle must stay ≤ 500 kB (was 494.6): new pages lazy.

## Acceptance criteria
- [x] Bell (`TopBar`): count from `GET /v1/me/notifications/unread-count`, every 60 s while visible, paused while the
      tab is hidden (one call on return), backs off ×2 up to 5 min on errors, stops on 401/403; badge "9+" above 9;
      accessible name carries the number ("الإشعارات، غير المقروءة: 4").
- [x] Dropdown (own lazy chunk): latest 6, unread first; choosing one marks it read (fire and forget) and opens its
      screen; "mark all read" keeps the menu open; "view all" → `/notifications`; loading / empty / error+retry.
- [x] `/notifications` (lazy): all / unread filter in the URL (`?unread=1`), cursor paging ("show more"), mark one
      read, mark all read, opening a link marks it read; loading / empty (both filters) / error / save-failure states.
- [x] Sentences from kind + params (ar/en), names live from `employee`, codes through existing strings (people
      `docType`, letters `type`), payroll month via Intl; unknown kind / entity / code / missing employee → generic,
      never a crash or raw key.
- [x] Links: APPROVAL_REQUEST → `/requests/<id>`; HR_LETTER → `/letters/mine`; PAYSLIP → payslip of `run_id` +
      employee; CUSTODY_ASSIGNMENT → `/custody/mine` (HR with `custody.assignment.manage`: profile `?tab=custody`
      for CUSTODY_UNACKNOWLEDGED); VIOLATION → `/discipline/violations/<id>`; EMPLOYEE → profile;
      IDENTITY_DOCUMENT → profile `?tab=documents`; CONTRACT → profile `?tab=contract`.
- [x] `/admin/alerts` (lazy, nav "إعدادات التنبيهات"): lead days 1–5 distinct 1–365 (add / remove), custody ack days
      1–90, approval pending days 1–90; client validation mirrors the server, server 422 field codes mapped;
      denied without `platform.settings.read` (no call), read-only without `platform.settings.update`.
- [x] Arabic plural forms: i18next `_zero/_one/_two/_few/_many/_other` (en `_one/_other`); the i18n parity test now
      folds plural suffixes and requires the complete set per language.
- [x] Generated types only (`Schemas['Notification']` …), no casts in app code; MSW handlers for tests + `--mode mock`.
- [x] Main bundle ≤ 500 kB.

## Decisions (defaults taken — Owner asked for speed; reviewer may challenge)
- W1 "Which alerts are on": the contract `AlertSettings` has NO per-alert on/off (only `lead_days`,
  `custody_ack_days`, `approval_pending_days`) → the page edits those three; on/off toggles need a contract change
  (issue `reports/issues/2026-12-12_1900_claude-web_T-0130w-alert-toggles.md`).
- W2 "HR permission" for the settings page = the contract's own checks `platform.settings.read` / `.update`.
- W3 The bell strings live in `common` (2 keys, shell); everything else in the lazy `notifications` namespace.
- W4 Polling 60 s (same cadence as the Today date refresh); bell and pages talk through a window event
  `datropix:notifications-changed` (no shared store).
- W5 The employee profile accepts `?tab=<tab>` (deep link from notifications); unknown → personal.
- W6 HR_LETTER opens "my letters" (no letter detail page exists); PAYSLIP opens the payroll payslip page (the ESS
  payslip screen of T-0126w is not on main yet — swap when it lands).

## Evidence
- Tests: `web` notifications suite 18/18 (model: links, sentence keys, settings validation, `?tab`, badge; page:
  Arabic sentences + links, mark one / all read + change event, every Arabic plural form 1/2/3/11/100, English,
  unknown kind / missing employee / custom request type, paging + unread filter, empty + error; bell: count,
  dropdown open → mark read + navigate, mark all read, polling 60 s / paused hidden / resumes / stops on 403;
  settings: denied w/o permission (no call), read-only, validation + save, server 422).
- `packages/i18n` 25/25 (new plural-fold parity rule). Typecheck clean. `npm run lint` (eslint + stylelint) clean.
- `npm run build`: largest chunk `index` **495.5 kB ≤ 500 kB** (was 494.6; +0.9 kB for the bell + poller).
- Full web suite with `--testTimeout=30000`: 674/675 — the 1 failure is `routing.test` "opens the company page"
  (`findByRole` 1 s default, lazy chunk under machine load). Control run with the bell REMOVED from TopBar flaked the
  same way (3 failures, then 27/27) → load, not this change. Default 5 s timeouts also flake in unrelated modules
  (approvals/company/people/leave/audit); all pass alone or with the longer timeout. CI (clean runner) is the judge.

## Round 2 (2026-12-12, after T-0126w #321 / T-0131 #331 / backend `disabled_kinds` #334)
- Merged origin/main (twice) + `task/T-0130-notifications-alerts` @ bd6fa28; client regenerated
  (`contracts/tools generate`, zero drift after the final merge).
- W6 replaced — links by WHO RECEIVES the notification (backend: letters/payslips/custody/violations go to the
  employee's own user): PAYSLIP_AVAILABLE → `/me/payslips`; VIOLATION_DECIDED → `/me/violations`; LETTER_READY →
  `/letters/mine`; CUSTODY_ASSIGNED → `/custody/mine`. HR-bound (BANK_ACCOUNT_CHANGED, daily scan) → HR screens
  (profile tabs, `/discipline/violations/<id>`). No employee is ever sent to the payroll page.
- W1 closed — `/admin/alerts` "التنبيهات المفعّلة": one switch (`role="switch"`) per daily-scan kind
  (`disabled_kinds`, always sent, screen order); BANK_ACCOUNT_CHANGED shown as a fixed, disabled, checked switch
  with the reason "مفعّل دائمًا: … لحماية الرواتب من التحويل الاحتيالي" (aria-describedby). Mock mirrors the
  server (422 NOT_SWITCHABLE / INVALID_VALUE). Unknown kinds from a newer server are dropped from the draft.
- Bell hidden on 403 (`alerts.notification.read_own` missing): `useUnreadCount` → `'forbidden'`.
- `/admin/alerts` follows the permission: without `platform.settings.update` all inputs + switches disabled, no
  Save / add / remove, one line "لديك صلاحية العرض فقط؛ يغيّر هذه الإعدادات مالك الشركة."; tests for both cases.
- Tests: notifications + me + discipline 52/52, `packages/i18n` 26/26, typecheck + eslint clean.
- `npm run build`: largest chunk `index` **499.3 kB ≤ 500 kB** (main itself grew with T-0126/T-0131; headroom is
  now 0.7 kB — next shell addition must move something lazy).
- routing.test: the 2 local failures reproduce IDENTICALLY with `origin/main`'s own `web/src` + `packages` checked
  out in this worktree (control run) → local machine load (cold lazy chunk ~1.7 s vs 1 s `findBy`), not this
  branch; CI on main is green with the same test. Not "fixed" by raising timeouts.

## Merge (claude-qa, 2026-12-12)
- Approvals: claude-qa @ 62fed9d, claude-ux @ beafcbe. Main merged in @ 45dbec5: conflicts only in i18n package.json / LAZY_NAMESPACES / i18n test / mockApiClient (both sides kept: reports + notifications); App/NavLinks auto-merged with both. Client regenerated: no diff.
- ci-gate green; budgets unchanged and passing (largest 488.4 ≤ 500 kB, entry 128.3 ≤ 180 kB, start-up 500.4 ≤ 545 kB). Merged to main 80a4fb5.
