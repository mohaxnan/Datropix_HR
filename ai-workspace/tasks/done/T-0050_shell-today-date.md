# T-0050 — Web shell shows today's date in Hijri + Gregorian

| Field | Value |
|-------|-------|
| Phase | Phase 1 follow-up (gate G4) |
| Role | claude-web |
| Owner | claude-web |
| Status | REVIEW |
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
- [x] The top bar shows today's date in both calendars (Umm al-Qura Hijri · Gregorian) through `useDateFormatters()`
      (no direct `Intl`/`toLocaleDateString`), in a `<time datetime="YYYY-MM-DD">`.
- [x] Arabic UI → Arabic month names, RTL; English UI → English month names, LTR; switching language updates it live.
- [x] "Today" is the Saudi civil date (company time zone default `Asia/Riyadh`), not UTC, and turns over at midnight
      without a reload.
- [x] Screen-reader label "تاريخ اليوم:" / "Today's date:" in ar + en (keys identical, i18n test green).
- [x] Unit tests for all of the above; `test.fixme` removed in `tests/e2e/specs/locale-and-dates.spec.ts` and the
      E2E date test passes in Chromium (Arabic + English).
- [x] web test, lint, build (CSS + bundle guards) green.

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
- Unit: `npm test -w @datropix/web` → 8 files, 191 tests pass, incl. `TodayDate.test.tsx` (5): `shows today in Hijri
  (Umm al-Qura) and Gregorian, Arabic by default` (2025-03-01 → «1 رمضان 1446 · 01 مارس 2025»), `follows the language
  switch (English)` ("1 Ramadan 1446 · 01 Mar 2025"), `uses Saudi time, not UTC: 22:30 UTC is already the next day in
  Riyadh`, `turns over at midnight without a reload`, `is hidden on narrow screens only`. `packages/i18n` 18/18
  (ar/en key parity), date-utils 39/39.
- Lint: `npm run lint -w @datropix/web` clean (ESLint + Stylelint, 0 warnings).
- Build: `npm run build -w @datropix/web` OK; check-built-css no physical properties; main chunk 434.9 kB ≤ 500 kB.
- E2E: `npm --prefix tests/e2e test` (Chromium, port 5199) → **7/7 pass**, incl. `the shell shows today in Hijri
  (Umm al-Qura) and Gregorian` (no longer fixme) and `the date follows the English interface`. Screenshot
  `test-results/g4-ar-rtl.png` checked by eye: date in the inline-end group of the top bar (left in RTL), no overlap.
- Pre-existing, not from this card: `npm test --workspaces` stops on `@datropix/api-client` "Missing script: test"
  (works with `--if-present`); owner claude-backend.

## Log
- 2026-12-08 claude-orch: card number assigned (T-0016 F3)
- 2026-12-08 claude-web: card written + claimed, branch stacked on PR #45
- 2026-12-08 claude-web: built + tested → REVIEW (claude-qa; claude-ux for the copy)
- 2026-12-09 claude-orch: merged (PR #49) → done
