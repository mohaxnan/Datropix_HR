/**
 * Display of dates for people. Every formatter pins the calendar (`-u-ca-`) and the digits (`-u-nu-`),
 * so the output never depends on the browser's defaults (design-system.md §2, §4).
 */
import { DEFAULT_NUMERALS, type Locale, type Numerals, intlLocaleTag } from '@datropix/i18n';

import {
  DEFAULT_TIME_ZONE,
  type DateParts,
  epochDayToUtcDate,
  instantToCivilDate,
  partsToEpochDay,
  requireCivilDate,
} from './civil.ts';
import { civilDateToHijri, hijriMonthStartEpochDay, parseHijriDate } from './hijri.ts';

/** Which calendar(s) a user sees. A per-user setting; `both` until that setting exists. */
export type DisplayCalendar = 'gregorian' | 'hijri' | 'both';
export const DISPLAY_CALENDARS: readonly DisplayCalendar[] = ['gregorian', 'hijri', 'both'];
export const DEFAULT_DISPLAY_CALENDAR: DisplayCalendar = 'both';

export interface DateDisplayOptions {
  readonly locale: Locale;
  /** Western (`latn`, default) or Arabic-Indic (`arab`) digits: a tenant setting. */
  readonly numerals?: Numerals;
  readonly calendar?: DisplayCalendar;
}

export interface InstantDisplayOptions extends DateDisplayOptions {
  /** IANA zone the instant is shown in (Saudi Arabia by default). */
  readonly timeZone?: string;
  /** Adds seconds to the time (audit detail, where order within a minute matters). */
  readonly withSeconds?: boolean;
}

/** Contract `RecordedDate`: a civil date from a document, with the Hijri value as written. */
export interface RecordedDate {
  readonly gregorian: string;
  readonly hijri: string | null;
  readonly calendar_source: 'GREGORIAN' | 'HIJRI';
}

/** Joins the Hijri and Gregorian forms when both are shown (design-system.md §4). */
export const CALENDAR_SEPARATOR = ' · ';

function localeTag(options: DateDisplayOptions, calendar: 'gregory' | 'islamic-umalqura'): string {
  return `${intlLocaleTag(options.locale, options.numerals ?? DEFAULT_NUMERALS)}-ca-${calendar}`;
}

function formatGregorian(epochDay: number, options: DateDisplayOptions): string {
  return new Intl.DateTimeFormat(localeTag(options, 'gregory'), {
    timeZone: 'UTC',
    day: '2-digit',
    month: 'short',
    year: 'numeric',
  }).format(epochDayToUtcDate(epochDay));
}

/**
 * Hijri text built from parts, so a value written on a document (even day 30 of a 29-day month)
 * is shown exactly as written. The era mark (هـ / AH) is added only when Hijri stands alone.
 */
function formatHijri(parts: DateParts, options: DateDisplayOptions, withEra: boolean): string {
  const tag = localeTag(options, 'islamic-umalqura');
  const monthFormatter = new Intl.DateTimeFormat(tag, { timeZone: 'UTC', month: 'long', era: 'short' });
  const monthParts = monthFormatter.formatToParts(
    epochDayToUtcDate(hijriMonthStartEpochDay(parts.year, parts.month)),
  );
  const monthName = monthParts.find((part) => part.type === 'month')?.value ?? String(parts.month);
  const era = monthParts.find((part) => part.type === 'era')?.value;
  const number = new Intl.NumberFormat(tag, { useGrouping: false });
  const text = `${number.format(parts.day)} ${monthName} ${number.format(parts.year)}`;
  return withEra && era ? `${text} ${era}` : text;
}

function combine(hijri: DateParts | null, epochDay: number, options: DateDisplayOptions): string {
  const calendar = options.calendar ?? DEFAULT_DISPLAY_CALENDAR;
  // Outside the Umm al-Qura range there is no trustworthy Hijri form: show Gregorian only.
  if (calendar === 'gregorian' || hijri === null) return formatGregorian(epochDay, options);
  if (calendar === 'hijri') return formatHijri(hijri, options, true);
  return `${formatHijri(hijri, options, false)}${CALENDAR_SEPARATOR}${formatGregorian(epochDay, options)}`;
}

function computedHijri(civilDate: string): DateParts | null {
  try {
    return civilDateToHijri(civilDate);
  } catch {
    return null;
  }
}

/** Formats a Gregorian civil date (`YYYY-MM-DD`); the Hijri form, if shown, is computed (Umm al-Qura). */
export function formatCivilDate(civilDate: string, options: DateDisplayOptions): string {
  const epochDay = partsToEpochDay(requireCivilDate(civilDate));
  return combine(computedHijri(civilDate), epochDay, options);
}

/**
 * Formats a date taken from a document. When the source was Hijri, the Hijri value AS WRITTEN is
 * shown, never a conversion of the Gregorian value (contract `RecordedDate`, CONSTRAINTS §6).
 */
export function formatRecordedDate(recorded: RecordedDate, options: DateDisplayOptions): string {
  const epochDay = partsToEpochDay(requireCivilDate(recorded.gregorian));
  const written =
    recorded.calendar_source === 'HIJRI' && recorded.hijri !== null ? parseHijriDate(recorded.hijri) : null;
  return combine(written ?? computedHijri(recorded.gregorian), epochDay, options);
}

/** Formats a Hijri date string exactly as written (contract `HijriDate`), with its era mark. */
export function formatHijriDate(hijriDate: string, options: Omit<DateDisplayOptions, 'calendar'>): string {
  const parts = parseHijriDate(hijriDate);
  if (!parts) throw new RangeError('Not a valid Hijri date (YYYY-MM-DD, 1300–1600 AH)');
  return formatHijri(parts, options, true);
}

/** Formats an instant (contract `Timestamp`): its day in the zone (per calendar setting) and the time. */
export function formatInstant(instant: string | Date, options: InstantDisplayOptions): string {
  const timeZone = options.timeZone ?? DEFAULT_TIME_ZONE;
  const date = typeof instant === 'string' ? new Date(instant) : instant;
  const civilDate = instantToCivilDate(date, timeZone);
  const time = new Intl.DateTimeFormat(localeTag(options, 'gregory'), {
    timeZone,
    hour: '2-digit',
    minute: '2-digit',
    ...(options.withSeconds ? { second: '2-digit' as const } : {}),
  }).format(date);
  const separator = options.locale === 'ar' ? '، ' : ', ';
  return `${formatCivilDate(civilDate, options)}${separator}${time}`;
}
