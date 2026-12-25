# AREA — `packages/date-utils` (Hijri ↔ Gregorian, date display)

Owner: **claude-web** · Second reviewer: **claude-ux** (ai-workspace/team/OWNERSHIP.md, `packages/**`). Change map per
ADR-0014 §2. Purpose and commands: [README.md](README.md). Rules: CONSTRAINTS §6, `ai-workspace/knowledge/dates-convention.md`.

## 1. Purpose
Pure TypeScript (no React) for dates in the UI: civil dates (`YYYY-MM-DD`), Umm al-Qura Hijri conversion via `Intl`
`islamic-umalqura`, and display strings in ar/en with the user's calendar and digits. Payroll/leave date rules are backend.

## 2. Entry points / public interface
| Export (`src/index.ts`) | From | What |
|-------------------------|------|------|
| `parseCivilDate`, `isCivilDate`, `requireCivilDate`, `addDays`, `instantToCivilDate`, `todayCivilDate`, `DEFAULT_TIME_ZONE` (`Asia/Riyadh`), `DateParts`, epoch-day helpers | `src/civil.ts` | civil dates and the Saudi day of an instant |
| `civilDateToHijri`, `hijriToCivilDate`, `parseHijriDate`, `isExistingHijriDate`, `hijriMonthLength`, `HIJRI_MIN_YEAR` (1300) / `HIJRI_MAX_YEAR` (1600) | `src/hijri.ts` | Umm al-Qura both ways; out of range → `RangeError` |
| `formatCivilDate`, `formatRecordedDate`, `formatHijriDate`, `formatInstant`, `DisplayCalendar` (`gregorian`/`hijri`/`both`), `DEFAULT_DISPLAY_CALENDAR` (`both`), `CALENDAR_SEPARATOR` | `src/format.ts` | display strings |
| `RecordedDate` (`{ gregorian, hijri?, calendar_source }`) | `src/format.ts` | mirrors the contract's recorded-date shape |
| `parseMonthDay`, `formatMonthDay`, `isMonthDay`, `lastDayEveryYear`, `withMonth`, `MonthDay` | `src/monthDay.ts` | a day of every year (`MM-DD`, February at most 28, as the server's `month_day`; T-0252 S3) |

## 3. Invariants (must never break)
| # | Invariant | Guarded by |
|---|-----------|-----------|
| H1 | Conversion matches known Umm al-Qura pairs and round-trips every day of a year | `test/hijri.test.ts` → `$gregorian ↔ $hijri ($what)`, `round-trips every day of a full Hijri year without gaps or repeats`, `a Hijri year has 354 or 355 days` |
| H2 | Outside the supported table: refuse, never guess | `test/hijri.test.ts` → `refuses dates outside the Umm al-Qura table instead of guessing`; display: `test/format.test.ts` → `falls back to Gregorian only outside the Umm al-Qura table` |
| H3 | A Hijri value from a document is shown AS WRITTEN, never re-converted | `test/format.test.ts` → `shows the Hijri value AS WRITTEN on the document, not a conversion` |
| H4 | Civil dates never shift by a day in any host time zone | `test/format.test.ts` → `does not shift the day in any host time zone (civil dates are formatted in UTC)` |
| H5 | Instants are shown in Saudi time (UTC+3, no DST) with that zone's day | `test/civil.test.ts` → `finds the Saudi civil day of a UTC instant (UTC+3, no daylight saving)`; `test/format.test.ts` → `shows the instant in Saudi time with the day of that zone` |
| H6 | Western digits by default; Arabic-Indic only when the tenant chose them | `test/format.test.ts` → `uses Arabic-Indic digits only when the tenant chose them` |
| H7 | Default display = Hijri · Gregorian as in design-system.md | `test/format.test.ts` → `matches the design-system example (Hijri · Gregorian, Western digits)` |
| H8 | Only real dates are accepted (no 30th of a 29-day month, no 2026-02-30) | `test/civil.test.ts` → `parses only real Gregorian days in YYYY-MM-DD`; `test/hijri.test.ts` → `refuses day 30 of a 29-day month when converting`, `rejects invalid civil dates` |
| H9 | No React, no DOM, no network — runs on web and mobile | **manual check** (package has no React dependency) |
| H10 | A month-day is only a day every year has (no 02-29, no 04-31), as the server accepts | `test/monthDay.test.ts` → `parses MM-DD only for days every year has (as the server)` |

## 4. How to change things safely
- **Change a display format:** edit `src/format.ts`; update the `test/format.test.ts` expectations in both languages,
  then run `npm test -w @datropix/web` (`src/lib/date.test.tsx` and `StaleNotice` tests assert exact strings).
  claude-ux reviews any visible change.
- **Widen the Hijri range:** only if ICU covers it; change `HIJRI_MIN_YEAR`/`HIJRI_MAX_YEAR`, add known pairs at the
  new edges to `KNOWN_PAIRS` in `test/hijri.test.ts`, keep the `RangeError` test.
- **Add a calendar option** (e.g. user setting): add to `DisplayCalendar`, a test per language, and the web settings hook.
- **Never** add a function that writes a converted Hijri value back into a document's `hijri` field (H3).
  Browser `Intl` versions differ: check new behaviour in Node and in a real browser (**manual check**).

## 5. Guarding tests
| Test | Run |
|------|-----|
| `test/civil.test.ts`, `test/hijri.test.ts`, `test/format.test.ts` (H1–H8) | `npm test -w @datropix/date-utils` |
| `web/src/lib/date.test.tsx` (`useDateFormatters` follows language + settings) | `npm test -w @datropix/web` |

## 6. Dependents
- `web/src/lib/date.ts` (`useDateFormatters`) → every screen that shows a date; `StaleNotice` ("as of …").
- Depends on `packages/i18n` (`intlLocaleTag`, `Locale`, `Numerals`).
- Later: the mobile app. The backend has its own date rules; both sides must agree with `dates-convention.md`.
