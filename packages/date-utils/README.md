# packages/date-utils/ — Hijri (Umm al-Qura) ↔ Gregorian conversion and date display for web + mobile

Owner: claude-web. Rules: CONSTRAINTS §6 and `ai-workspace/knowledge/dates-convention.md`.
Change map (invariants, safe changes, guarding tests): [AREA.md](AREA.md).

## What lives here
- `src/civil.ts` — civil dates (`YYYY-MM-DD`, Gregorian, no time/zone): parse, add days, the Saudi day of an instant.
- `src/hijri.ts` — Umm al-Qura conversion both ways, month lengths, parsing a Hijri value as written.
- `src/format.ts` — display: civil date, recorded (document) date, Hijri as written, instant.
- `src/monthDay.ts` — a day of every year without a year (`MM-DD`, February at most 28), e.g. a leave year start.

Conversion uses the platform `Intl` calendar `islamic-umalqura` (ICU). No table is copied here.
Supported range: 1300-01-01 to 1600-12-30 AH (1882-11-12 to 2174-11-25); outside it every
conversion throws `RangeError`, and display falls back to Gregorian only.

## What must NOT live here
- UI components or React code (those are in `web/src/lib/date.ts`).
- Backend date rules (payroll periods, leave counting) — they belong to the backend.
- A "convert back" that fills a document's Hijri value: the Hijri value of a document is stored as written.

## Commands
```
npm test -w @datropix/date-utils
npm run typecheck -w @datropix/date-utils
```
