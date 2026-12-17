import { addDays, isCivilDate } from '@datropix/date-utils';
import { REASON_MAX, type Errors, isTimeOfDay, saudiDateOf, saudiTimeOf, toSaudiInstant } from './timeModel';
import type { ShortAbsence, ShortAbsenceInput, ShortAbsencePeriod, ShortAbsencePreview, ShortAbsenceProblem } from './timeTypes';

/** Pure rules of a short absence (T-0207): the hours typed → instants, the month's limit, who may take one back. */

/** The server refuses a day further ahead (TOO_FAR_AHEAD): its schedule is not known yet. */
export const SHORT_DAYS_AHEAD = 62;
export const WITHDRAW_REASON = { min: 3, max: 300 } as const;

export type ShortAbsenceValues = { work_date: string; from: string; to: string; reason: string };
export type ShortAbsenceField = keyof ShortAbsenceValues;
type Periods = readonly ShortAbsencePeriod[];
export type Hours = Pick<ShortAbsenceInput, 'starts_at' | 'ends_at'>;

/** A year that is still being typed arrives as 0002, 0020…: no day to ask the server about. */
export function isRealDay(date: string): boolean {
  return isCivilDate(date) && date >= '2000-01-01';
}

const DAY_MS = 24 * 60 * 60 * 1000;

/** A pattern without fixed times answers one window of a whole day: it says nothing about when he works. */
export function hasFixedTimes(periods: Periods): boolean {
  return periods.length > 0 && periods.every((period) => Date.parse(period.ends_at) - Date.parse(period.starts_at) < DAY_MS);
}

/** When the work of the day begins and ends, as typed into the form; null without fixed times. */
export function edgesOf(periods: Periods): { from: string; to: string } | null {
  if (!hasFixedTimes(periods)) return null;
  return { from: saudiTimeOf(periods[0]!.starts_at), to: saudiTimeOf(periods.at(-1)!.ends_at) };
}

/**
 * The two clock times → instants. After midnight belongs to the next day only where the work of that day
 * goes on after midnight; otherwise an end before the start stays an error, never a night that nobody meant.
 */
export function hoursOf({ work_date, from, to }: ShortAbsenceValues, periods: Periods): Hours | null {
  if (!isRealDay(work_date) || !isTimeOfDay(from) || !isTimeOfDay(to)) return null;
  const days = [work_date, addDays(work_date, 1)] as const;
  const inside = (instant: string) =>
    periods.some((period) => Date.parse(period.starts_at) <= Date.parse(instant) && Date.parse(instant) <= Date.parse(period.ends_at));
  const starts = days.map((day) => toSaudiInstant(day, from));
  const starts_at = starts.find(inside) ?? starts[0]!;
  const [sameDay, nextDay] = [toSaudiInstant(days[0], to), toSaudiInstant(days[1], to)];
  if (Date.parse(sameDay) > Date.parse(starts_at)) return { starts_at, ends_at: sameDay };
  const nightWork = hasFixedTimes(periods) && periods.some((period) => saudiDateOf(period.ends_at) > work_date);
  return Date.parse(nextDay) > Date.parse(starts_at) && (inside(nextDay) || nightWork) ? { starts_at, ends_at: nextDay } : null;
}

const REQUIRED = 'time:form.required';
const INVALID = 'time:form.invalid';

/** What the form itself can tell; everything about the schedule and the limit is the server's answer. */
export function validateShortAbsence(values: ShortAbsenceValues, today: string, hours: Hours | null): Errors<ShortAbsenceField> {
  const errors: Errors<ShortAbsenceField> = {};
  if (!values.work_date) errors.work_date = REQUIRED;
  else if (!isRealDay(values.work_date)) errors.work_date = INVALID;
  else if (values.work_date > addDays(today, SHORT_DAYS_AHEAD)) errors.work_date = 'time:short.refused.TOO_FAR_AHEAD';
  for (const field of ['from', 'to'] as const) {
    if (!values[field]) errors[field] = REQUIRED;
    else if (!isTimeOfDay(values[field])) errors[field] = INVALID;
  }
  if (!errors.work_date && !errors.from && !errors.to && !hours) errors.to = 'time:short.refused.BEFORE_START';
  if (!values.reason.trim()) errors.reason = REQUIRED;
  else if ([...values.reason.trim()].length > REASON_MAX) errors.reason = INVALID;
  return errors;
}

/** Where each answer of the preview belongs in the form; the limit is about the month, not about a field. */
export const PROBLEM_FIELD: Readonly<Record<ShortAbsenceProblem, ShortAbsenceField | null>> = {
  NOT_A_WORK_DAY: 'work_date',
  OUTSIDE_WORK_HOURS: 'from',
  WHOLE_DAY: 'to',
  OVERLAPS: 'from',
  MONTHLY_LIMIT: null,
};

const FIELD_OF: Readonly<Record<string, ShortAbsenceField>> = { work_date: 'work_date', starts_at: 'from', ends_at: 'to', reason: 'reason' };
/** Every refusal of the server has a sentence under `short.refused`. */
export const REFUSALS: ReadonlySet<string> = new Set([
  'TOO_FAR_AHEAD',
  'NOT_A_WORK_DAY',
  'OUTSIDE_WORK_DATE',
  'OUTSIDE_WORK_HOURS',
  'BEFORE_START',
  'WHOLE_DAY',
  'OVERLAPS',
  'MONTHLY_LIMIT',
  'INVALID_VALUE',
  'NOT_LINKED',
]);

/** A refused request → errors on the fields, and sentences that belong to no field. */
export function readRefusal(details: ReadonlyArray<{ field: string; code: string }>): { errors: Errors<ShortAbsenceField>; general: string[] } {
  const errors: Errors<ShortAbsenceField> = {};
  const general: string[] = [];
  for (const { field, code } of details) {
    const target = FIELD_OF[field];
    if (target) errors[target] = REFUSALS.has(code) ? `time:short.refused.${code}` : INVALID;
    else if (REFUSALS.has(code)) general.push(`time:short.refused.${code}`);
  }
  return { errors, general };
}

export interface MonthUse {
  /** Waiting and approved, without this request. */
  used: number;
  /** Null = the company has no limit. */
  limit: number | null;
  /** What is left before this request, never below zero. */
  rest: number;
  /** What is left after it; null without hours. */
  restAfter: number | null;
  /** How far above the limit the month is with it. */
  over: number;
}

export function monthUse(preview: Pick<ShortAbsencePreview, 'month_minutes' | 'limit_minutes' | 'minutes'>): MonthUse {
  const { month_minutes: used, limit_minutes: limit, minutes } = preview;
  const after = used + (minutes ?? 0);
  return {
    used,
    limit,
    rest: Math.max(0, (limit ?? 0) - used),
    restAfter: limit === null || minutes === null ? null : Math.max(0, limit - after),
    over: limit === null ? 0 : Math.max(0, after - limit),
  };
}

/** What the request itself says: the approver may read it even where he may not read the record. */
export interface ShortAbsenceFacts {
  work_date: string | null;
  from: string | null;
  to: string | null;
  minutes: number | null;
  month_minutes: number | null;
  limit_minutes: number | null;
}

export function readShortAbsenceFacts(facts: unknown): ShortAbsenceFacts {
  const all = facts && typeof facts === 'object' ? (facts as Record<string, unknown>) : {};
  const text = (key: string, valid: (value: string) => boolean) => {
    const value = all[key];
    return typeof value === 'string' && valid(value) ? value : null;
  };
  const count = (key: string) => {
    const value = all[key];
    return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null;
  };
  return {
    work_date: text('work_date', (value) => /^\d{4}-\d{2}-\d{2}$/.test(value) && isCivilDate(value)),
    from: text('from_time', isTimeOfDay),
    to: text('to_time', isTimeOfDay),
    minutes: count('minutes'),
    month_minutes: count('month_minutes'),
    limit_minutes: count('limit_minutes'),
  };
}

/**
 * May this person take an approved one back? His own before it begins; HR anybody else's at any time.
 * The server decides again.
 */
export function mayWithdraw(
  absence: Pick<ShortAbsence, 'status' | 'employee_id' | 'starts_at'>,
  who: { me: string | null; submits: boolean; manages: boolean },
  now: number,
): boolean {
  if (absence.status !== 'APPROVED' || who.me === null) return false;
  return absence.employee_id === who.me ? who.submits && Date.parse(absence.starts_at) > now : who.manages;
}
