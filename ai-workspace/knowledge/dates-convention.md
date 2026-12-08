# Dates convention — storage, wire, display (T-0012)

> Source of truth: CONSTRAINTS.md §6 (v1.5+) and the contract `contracts/openapi.yaml` (info.description,
> schemas `Timestamp`, `CivilDate`, `HijriDate`, `CalendarSource`, `RecordedDate`). This file explains them;
> if it ever disagrees with them, they win and this file is fixed.
> Code: `packages/date-utils` (shared web + mobile), `web/src/lib/date.ts` (React hook).

## 1. Three kinds of dates

| Kind | Example | Database | Wire (API) | Display |
|------|---------|----------|-----------|---------|
| **Instant** — when something happened | "approved at", "synced at" | `TIMESTAMPTZ`, UTC | `Timestamp`: RFC 3339 UTC with ms and `Z`, `2026-12-07T09:00:00.000Z` | in Saudi time (`Asia/Riyadh`, UTC+3, no DST) until a tenant setting exists; date per calendar setting + time |
| **Civil date** — a calendar day | birth date, contract start, iqama expiry, leave day | `DATE` (never a timestamp) | `CivilDate`: Gregorian `YYYY-MM-DD` | per calendar setting; never shifted by a time zone |
| **Date from a document** | iqama expiry printed in Hijri | `DATE` (Gregorian) **plus** the Hijri value as written **plus** `calendar_source` | `RecordedDate`: `{gregorian, hijri, calendar_source}`; `hijri` is `null` when the source is Gregorian | Hijri as written when the source was Hijri; never a re-conversion |

Rules:
1. Calculations and queries always use the Gregorian civil date.
2. A Hijri value from a document is kept **exactly as written** (it may even be "30" in a month that
   Umm al-Qura counts as 29 days). It is never filled or overwritten by converting the Gregorian value.
3. "Which day" an instant falls on depends on the zone: 21:30 UTC on 7 Dec is 8 Dec in Riyadh.
   Convert with `instantToCivilDate(instant, zone)`; never cut the first 10 characters of a timestamp.
4. Civil dates are formatted in UTC internally so the host's zone can never move them a day.

## 2. Calendar

- Hijri = **Umm al-Qura** (the official Saudi calendar), via `Intl` calendar `islamic-umalqura` (ICU).
- Supported range: 1300-01-01 to 1600-12-30 AH = 1882-11-12 to 2174-11-25. Outside it ICU silently
  switches to an arithmetic calendar, so the code refuses to convert (`RangeError`) and display shows
  Gregorian only. The contract pattern allows 1300–1699 AH; values 1601–1699 can be stored as written
  but not converted.
- Every formatter pins both the calendar (`-u-ca-gregory` / `-u-ca-islamic-umalqura`) and the digits
  (`-u-nu-latn` default, `-u-nu-arab` by tenant setting), so the browser's defaults never leak in.

## 3. Display (design-system.md §4)

User setting `calendar`: `both` (default until the settings module exists) · `hijri` · `gregorian`.

| Setting | Arabic | English |
|---------|--------|---------|
| both | `23 جمادى الآخرة 1448 · 03 ديسمبر 2026` | `23 Jumada II 1448 · 03 Dec 2026` |
| hijri | `23 جمادى الآخرة 1448 هـ` | `23 Jumada II 1448 AH` |
| gregorian | `03 ديسمبر 2026` | `03 Dec 2026` |

- Hijri first, Gregorian second, joined by ` · ` (both languages, one rule).
- The era mark (هـ / AH) appears only when Hijri stands alone.
- Instants add the time after `، ` (Arabic) / `, ` (English), e.g. `03 ديسمبر 2026، 12:05 م`.
- Month names come from ICU (CLDR), not from our translation files.

## 4. Date input (picker approach) — for the forms card

- A date field asks which calendar the document uses (Hijri / Gregorian), defaulting to the user's setting.
- Entering Hijri: the user picks year/month/day in Umm al-Qura (month length from `hijriMonthLength`);
  the field shows the Gregorian result next to it (`hijriToCivilDate`) and sends
  `{gregorian, hijri: <as typed>, calendar_source: 'HIJRI'}`.
- Entering Gregorian: shows the Hijri equivalent next to it and sends
  `{gregorian, hijri: null, calendar_source: 'GREGORIAN'}`.
- Typing a day that Umm al-Qura does not have (30 in a 29-day month): the field warns and asks the user to
  check the document; if the document really says 30, the value is kept as written and the Gregorian value
  is entered by the user (no automatic guess). Exact UX copy: claude-ux.
- Digits accepted on input: Western and Arabic-Indic both; the wire always uses ASCII digits.

## 5. Public functions (packages/date-utils)

| Need | Function |
|------|----------|
| Validate `YYYY-MM-DD` Gregorian | `parseCivilDate`, `isCivilDate` |
| Day arithmetic | `addDays` |
| Day of an instant / today in Riyadh | `instantToCivilDate`, `todayCivilDate` |
| Gregorian → Hijri | `civilDateToHijri` |
| Hijri → Gregorian (input only) | `hijriToCivilDate` |
| Hijri month length / day exists | `hijriMonthLength`, `isExistingHijriDate` |
| Parse a document Hijri value as written | `parseHijriDate` |
| Display | `formatCivilDate`, `formatRecordedDate`, `formatHijriDate`, `formatInstant` |
| In React | `useDateFormatters()` from `web/src/lib/date.ts` |

## 6. Known limits
- Results depend on the ICU data of the runtime (Node 24 / evergreen browsers ship Umm al-Qura). Old
  Android WebViews with reduced ICU may lack it — the mobile card must check (claude-mobile).
- Month names may change slightly between CLDR versions; display tests pin today's strings and will flag it.
