/**
 * Umm al-Qura Hijri calendar, via the platform's Intl (ICU `islamic-umalqura`), so no table is
 * duplicated here. ICU carries the official Umm al-Qura month lengths for 1300–1600 AH only; outside
 * that range it silently switches to an arithmetic calendar, so every conversion refuses it.
 */
import {
  type DateParts,
  epochDayToParts,
  epochDayToUtcDate,
  formatCivilParts,
  partsToEpochDay,
  requireCivilDate,
} from './civil.ts';

/** First and last supported Hijri years (inclusive): the Umm al-Qura table in ICU. */
export const HIJRI_MIN_YEAR = 1300;
export const HIJRI_MAX_YEAR = 1600;

const HIJRI_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;
const MEAN_HIJRI_MONTH_DAYS = 29.530589;

const umalquraParts = new Intl.DateTimeFormat('en-US-u-ca-islamic-umalqura-nu-latn', {
  timeZone: 'UTC',
  year: 'numeric',
  month: 'numeric',
  day: 'numeric',
});

/** Gregorian 1300-01-01 AH and 1600-12-30 AH as epoch days (computed once, from ICU). */
const FIRST_SUPPORTED_EPOCH_DAY = partsToEpochDay({ year: 1882, month: 11, day: 12 });
const LAST_SUPPORTED_EPOCH_DAY = partsToEpochDay({ year: 2174, month: 11, day: 25 });

function hijriPartsOfEpochDay(epochDay: number): DateParts {
  const parts = umalquraParts.formatToParts(epochDayToUtcDate(epochDay));
  const value = (type: Intl.DateTimeFormatPartTypes) =>
    Number.parseInt(parts.find((part) => part.type === type)?.value ?? '', 10);
  // ICU reports the Hijri year in the `year` part (some engines use `relatedYear` for other calendars).
  return { year: value('year'), month: value('month'), day: value('day') };
}

function isSupportedEpochDay(epochDay: number): boolean {
  return epochDay >= FIRST_SUPPORTED_EPOCH_DAY && epochDay <= LAST_SUPPORTED_EPOCH_DAY;
}

/**
 * Parses a Hijri date string as written on a document (contract `HijriDate`, `YYYY-MM-DD`).
 * Checks the shape and the supported range only: day 30 is accepted even in a 29-day month,
 * because the value is kept exactly as written (CONSTRAINTS §6). Use `isExistingHijriDate`
 * when the day must exist in the Umm al-Qura calendar (e.g. a date picker).
 */
export function parseHijriDate(value: string): DateParts | null {
  const match = HIJRI_DATE.exec(value);
  if (!match) return null;
  const parts = { year: Number(match[1]), month: Number(match[2]), day: Number(match[3]) };
  const inRange =
    parts.year >= HIJRI_MIN_YEAR &&
    parts.year <= HIJRI_MAX_YEAR &&
    parts.month >= 1 &&
    parts.month <= 12 &&
    parts.day >= 1 &&
    parts.day <= 30;
  return inRange ? parts : null;
}

export function formatHijriParts(parts: DateParts): string {
  return formatCivilParts(parts);
}

/** Epoch day of the first day of a supported Hijri month (used to name the month when formatting). */
export function hijriMonthStartEpochDay(year: number, month: number): number {
  requireSupportedHijriMonth(year, month);
  return firstDayOfHijriMonth(year, month);
}

/** Epoch day of the first day of a Hijri month (search from the mean month length; converges in 1–3 steps). */
function firstDayOfHijriMonth(year: number, month: number): number {
  const monthIndex = (year - 1) * 12 + (month - 1);
  // Estimate only: 1 Muharram 1 AH ≈ 622-07-16 Julian = 622-07-19 proleptic Gregorian = epoch day -492148.
  let epochDay = Math.round(-492_148 + monthIndex * MEAN_HIJRI_MONTH_DAYS);
  for (let step = 0; step < 10; step += 1) {
    const found = hijriPartsOfEpochDay(epochDay);
    const startOfFoundMonth = epochDay - (found.day - 1);
    const monthsOff = monthIndex - ((found.year - 1) * 12 + (found.month - 1));
    if (monthsOff === 0) return startOfFoundMonth;
    epochDay = startOfFoundMonth + Math.round(monthsOff * MEAN_HIJRI_MONTH_DAYS) + 14;
  }
  throw new RangeError('Hijri month could not be located');
}

function requireSupportedHijriMonth(year: number, month: number): void {
  if (!Number.isInteger(year) || year < HIJRI_MIN_YEAR || year > HIJRI_MAX_YEAR) {
    throw new RangeError(`Hijri year outside the supported Umm al-Qura range ${HIJRI_MIN_YEAR}–${HIJRI_MAX_YEAR}`);
  }
  if (!Number.isInteger(month) || month < 1 || month > 12) throw new RangeError('Hijri month must be 1–12');
}

/** Number of days (29 or 30) of a Hijri month in the Umm al-Qura calendar. */
export function hijriMonthLength(year: number, month: number): 29 | 30 {
  requireSupportedHijriMonth(year, month);
  const first = firstDayOfHijriMonth(year, month);
  return hijriPartsOfEpochDay(first + 29).day === 30 ? 30 : 29;
}

/** True if the Hijri date string exists in the Umm al-Qura calendar (day ≤ the month's length). */
export function isExistingHijriDate(value: string): boolean {
  const parts = parseHijriDate(value);
  return parts !== null && parts.day <= hijriMonthLength(parts.year, parts.month);
}

/** Converts a Gregorian civil date (`YYYY-MM-DD`) to its Umm al-Qura Hijri date. */
export function civilDateToHijri(civilDate: string): DateParts {
  const epochDay = partsToEpochDay(requireCivilDate(civilDate));
  if (!isSupportedEpochDay(epochDay)) {
    throw new RangeError('Date outside the supported Umm al-Qura range (1882-11-12 to 2174-11-25)');
  }
  return hijriPartsOfEpochDay(epochDay);
}

/**
 * Converts an Umm al-Qura Hijri date (`YYYY-MM-DD`) to its Gregorian civil date. Used when a user
 * enters a Hijri date; the Hijri value typed is still stored as written (CONSTRAINTS §6).
 * Throws for a day that does not exist in that month (e.g. 30 in a 29-day month).
 */
export function hijriToCivilDate(hijriDate: string): string {
  const parts = parseHijriDate(hijriDate);
  if (!parts) throw new RangeError('Not a valid Hijri date (YYYY-MM-DD, 1300–1600 AH)');
  if (parts.day > hijriMonthLength(parts.year, parts.month)) {
    throw new RangeError('This Hijri month has only 29 days in the Umm al-Qura calendar');
  }
  return formatCivilParts(epochDayToParts(firstDayOfHijriMonth(parts.year, parts.month) + parts.day - 1));
}
