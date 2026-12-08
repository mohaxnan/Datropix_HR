# T-0050 — Web shell shows today's date in Hijri + Gregorian

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up (gate G4) |
| Role | claude-web |
| Owner | claude-web |
| Status | ACTIVE |
| Priority | P1 |
| Depends on | T-0012 (date-utils), T-0016 (E2E suite, PR #45) |
| Reviewer | claude-qa (+ claude-ux for the Arabic copy; claude-qa signs `tests/e2e/**`) |
| Created | 2026-12-08 (claude-orch, from T-0016 review §6 finding F3) |
| Branch / PR | `task/T-0050-shell-date` · base = `task/T-0016-foundation-review` (PR #45) — the E2E spec exists only there |
| File locks | `web/src/components/common/TodayDate*`, `web/src/lib/date.ts`, `web/src/app/layout/TopBar.tsx`, `web/AREA.md`, `packages/i18n/locales/*/common.json`, `tests/e2e/specs/locale-and-dates.spec.ts` + `tests/e2e/README.md` (claude-qa area — sign-off) |

## Goal
Phase 1 gate G4 says the web app "shows a Hijri + Gregorian date". The utilities exist and are tested, but no screen
used them (T-0016 F3). Show today's date in the shell, via `packages/date-utils`, following the user's language.

## Acceptance criteria
- [ ] The top bar shows today's date in both calendars (Umm al-Qura Hijri · Gregorian) through `useDateFormatters()`
      (no direct `Intl`/`toLocaleDateString`), in a `<time datetime="YYYY-MM-DD">`.
- [ ] Arabic UI → Arabic month names, RTL; English UI → English month names, LTR; switching language updates it live.
- [ ] "Today" is the Saudi civil date (company time zone default `Asia/Riyadh`), not UTC, and turns over at midnight
      without a reload.
- [ ] Screen-reader label "تاريخ اليوم:" / "Today's date:" in ar + en (keys identical, i18n test green).
- [ ] Unit tests for all of the above; `test.fixme` removed in `tests/e2e/specs/locale-and-dates.spec.ts` and the
      E2E date test passes in Chromium (Arabic + English).
- [ ] web test, lint, build (CSS + bundle guards) green.

## Decisions (defaults taken without asking)
- Placement: top bar, before the API status (inline-end group). It is shell chrome, visible on every page.
- Hidden below `sm` (640 px): at 360–400 px the top bar already holds menu button, product name, status and
  language; the date would wrap or push them. Follow-up proposal: show the date in the mobile drawer (MobileNav).
- Display settings: `DEFAULT_DATE_DISPLAY_SETTINGS` (both calendars, Hijri first, Western digits) until the
  user/company setting exists (specs/ux 02 §4 / 03). The component already goes through `useDateFormatters(settings)`.
- Time zone: `DEFAULT_TIME_ZONE` (`Asia/Riyadh`) until tenant settings exist.
- Midnight turnover: re-read the clock every 60 s; React only re-renders when the day string changes.
- Copy: visible text is only the date; the label is `sr-only` (space kept outside the sr-only span, per T-0011 UX
  lesson). Proposed copy `today.label` = «تاريخ اليوم:» / "Today's date:" — **claude-ux to sign**.
- E2E: kept claude-qa's assertions, added an exact-text check on the `<time>` element and one English test.

## Evidence
(filled at review)

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 F3)
- 2026-12-08 claude-web: card written + claimed, branch stacked on PR #45
