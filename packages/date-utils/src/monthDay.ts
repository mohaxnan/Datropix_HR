/**
 * A day of the year without a year (`MM-DD`), as a company's leave year start (T-0252 S3). Only days that every year
 * has are allowed: February stops at 28, so the day exists in leap and common years alike (the server's
 * `tenancy::settings::month_day` rule).
 */
export interface MonthDay {
  readonly month: number;
  readonly day: number;
}

/** The last day `month` (1–12) has in every year: 28 for February. 0 for a month that does not exist. */
export function lastDayEveryYear(month: number): number {
  if (!Number.isInteger(month) || month < 1 || month > 12) return 0;
  if (month === 2) return 28;
  return [4, 6, 9, 11].includes(month) ? 30 : 31;
}

/** True when every year has this day. */
export function isMonthDay(value: MonthDay): boolean {
  return Number.isInteger(value.day) && value.day >= 1 && value.day <= lastDayEveryYear(value.month);
}

/** `MM-DD` (two digits each) → the day, or null when it is malformed or not every year has it. */
export function parseMonthDay(text: string): MonthDay | null {
  const match = /^(\d{2})-(\d{2})$/.exec(text);
  if (!match) return null;
  const value = { month: Number(match[1]), day: Number(match[2]) };
  return isMonthDay(value) ? value : null;
}

/** The day as `MM-DD`. */
export function formatMonthDay(value: MonthDay): string {
  return `${String(value.month).padStart(2, '0')}-${String(value.day).padStart(2, '0')}`;
}

/** The same month with the day brought within it (31 → 30 in April, 30 → 28 in February). */
export function withMonth(value: MonthDay, month: number): MonthDay {
  return { month, day: Math.min(value.day, Math.max(1, lastDayEveryYear(month))) };
}
