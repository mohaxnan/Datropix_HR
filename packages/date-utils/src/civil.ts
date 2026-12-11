/**
 * Civil dates: a Gregorian calendar day with no time and no zone (CONSTRAINTS §6, contract `CivilDate`).
 * Internally a civil date is a whole number of days since 1970-01-01, so arithmetic never touches a
 * time zone or daylight-saving rule.
 */

/** Year, month (1–12) and day (1–31 Gregorian, 1–30 Hijri) of a calendar date. */
export interface DateParts {
  readonly year: number;
  readonly month: number;
  readonly day: number;
}

const MS_PER_DAY = 86_400_000;
const ISO_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

/** Saudi Arabia: the zone used to find "which day" an instant falls on until a tenant setting exists. */
export const DEFAULT_TIME_ZONE = 'Asia/Riyadh';

/** Parses a `YYYY-MM-DD` Gregorian date. Returns null for any other shape or a day that does not exist. */
export function parseCivilDate(value: string): DateParts | null {
  const match = ISO_DATE.exec(value);
  if (!match) return null;
  const parts = { year: Number(match[1]), month: Number(match[2]), day: Number(match[3]) };
  if (parts.year < 1) return null;
  const roundTrip = epochDayToParts(partsToEpochDay(parts));
  return roundTrip.year === parts.year && roundTrip.month === parts.month && roundTrip.day === parts.day
    ? parts
    : null;
}

/** True if the value is a real Gregorian day written as `YYYY-MM-DD`. */
export function isCivilDate(value: string): boolean {
  return parseCivilDate(value) !== null;
}

/** Days since 1970-01-01 for a Gregorian date (no validation). */
export function partsToEpochDay(parts: DateParts): number {
  const date = new Date(0);
  date.setUTCFullYear(parts.year, parts.month - 1, parts.day);
  return Math.round(date.getTime() / MS_PER_DAY);
}

export function epochDayToParts(epochDay: number): DateParts {
  const date = new Date(epochDay * MS_PER_DAY);
  return { year: date.getUTCFullYear(), month: date.getUTCMonth() + 1, day: date.getUTCDate() };
}

/** The UTC midnight `Date` of a civil day: the only safe input for Intl formatting with `timeZone: 'UTC'`. */
export function epochDayToUtcDate(epochDay: number): Date {
  return new Date(epochDay * MS_PER_DAY);
}

export function formatCivilParts(parts: DateParts): string {
  const pad = (value: number, width: number) => String(value).padStart(width, '0');
  return `${pad(parts.year, 4)}-${pad(parts.month, 2)}-${pad(parts.day, 2)}`;
}

/** Strict parse that throws, for code paths where an invalid value is a programming error. */
export function requireCivilDate(value: string): DateParts {
  const parts = parseCivilDate(value);
  if (!parts) throw new RangeError('Not a valid civil date (YYYY-MM-DD, Gregorian)');
  return parts;
}

/** Adds (or subtracts) whole days to a civil date. */
export function addDays(civilDate: string, days: number): string {
  return formatCivilParts(epochDayToParts(partsToEpochDay(requireCivilDate(civilDate)) + days));
}

/** Whole days from `from` to `to` (negative when `to` is earlier), e.g. days left until an expiry date. */
export function daysBetween(from: string, to: string): number {
  return partsToEpochDay(requireCivilDate(to)) - partsToEpochDay(requireCivilDate(from));
}

/**
 * The civil day on which an instant falls in a time zone. An instant is an RFC 3339 string
 * (contract `Timestamp`) or a `Date`.
 */
export function instantToCivilDate(instant: string | Date, timeZone: string = DEFAULT_TIME_ZONE): string {
  const date = typeof instant === 'string' ? new Date(instant) : instant;
  if (Number.isNaN(date.getTime())) throw new RangeError('Not a valid instant');
  const parts = new Intl.DateTimeFormat('en-US-u-ca-gregory-nu-latn', {
    timeZone,
    year: 'numeric',
    month: 'numeric',
    day: 'numeric',
  }).formatToParts(date);
  const value = (type: Intl.DateTimeFormatPartTypes) => Number(parts.find((part) => part.type === type)?.value);
  return formatCivilParts({ year: value('year'), month: value('month'), day: value('day') });
}

/** Today's civil date in a time zone (Saudi Arabia by default). */
export function todayCivilDate(timeZone: string = DEFAULT_TIME_ZONE, now: Date = new Date()): string {
  return instantToCivilDate(now, timeZone);
}
