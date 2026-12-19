import { addDays, isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { isRealDay } from './shortAbsenceModel';
import { REASON_MAX, type Errors } from './timeModel';
import type { OvertimeRequest, OvertimeRequestProblem } from './timeTypes';

/**
 * Pure rules of an overtime request (T-0207 slice 2): the hours and minutes typed → minutes, what the sheet will
 * offer HR, the refusals of the server, who may take an approved one back. The server decides again.
 */

/** The server refuses a day further ahead (TOO_FAR_AHEAD). */
export const OVERTIME_DAYS_AHEAD = 62;
/** `minutes` of the contract: 1 to a whole day. */
export const OVERTIME_MINUTES = { min: 1, max: 1440 } as const;

export type OvertimeValues = { work_date: string; hours: string; minutes: string; reason: string };
export type OvertimeField = keyof OvertimeValues;

/** Whole numbers only, Arabic-Indic digits read as Latin; '' = nothing typed. */
function whole(text: string): number | null {
  const typed = toLatinDigits(text).trim();
  return /^\d{1,4}$/.test(typed) ? Number(typed) : null;
}

/** The two fields → minutes; null while either is not a whole number or both are empty. */
export function minutesOf({ hours, minutes }: Pick<OvertimeValues, 'hours' | 'minutes'>): number | null {
  if (!hours.trim() && !minutes.trim()) return null;
  const [h, m] = [hours.trim() ? whole(hours) : 0, minutes.trim() ? whole(minutes) : 0];
  if (h === null || m === null || m > 59) return null;
  return h * 60 + m;
}

/** Minutes → the two fields, for a number that comes back from the server or a link. */
export function fieldsOf(total: number): Pick<OvertimeValues, 'hours' | 'minutes'> {
  return { hours: String(Math.floor(total / 60)), minutes: String(total % 60) };
}

const REQUIRED = 'time:form.required';
const INVALID = 'time:form.invalid';
const RANGE = 'time:overtime.form.range';

/** What the form itself can tell; whether the day counts overtime is the server's answer. */
export function validateOvertime(values: OvertimeValues, today: string): Errors<OvertimeField> {
  const errors: Errors<OvertimeField> = {};
  if (!values.work_date) errors.work_date = REQUIRED;
  else if (!isRealDay(values.work_date)) errors.work_date = INVALID;
  else if (values.work_date > addDays(today, OVERTIME_DAYS_AHEAD)) errors.work_date = 'time:overtime.refused.TOO_FAR_AHEAD';
  const total = minutesOf(values);
  if (!values.hours.trim() && !values.minutes.trim()) errors.hours = REQUIRED;
  else if (values.hours.trim() && whole(values.hours) === null) errors.hours = INVALID;
  else if (values.minutes.trim() && (whole(values.minutes) === null || whole(values.minutes)! > 59)) errors.minutes = 'time:overtime.form.minutesInvalid';
  else if (total === null || total < OVERTIME_MINUTES.min || total > OVERTIME_MINUTES.max) errors.hours = RANGE;
  if (!values.reason.trim()) errors.reason = REQUIRED;
  else if ([...values.reason.trim()].length > REASON_MAX) errors.reason = INVALID;
  return errors;
}

/** Where each answer of the preview belongs in the form. */
export const PROBLEM_FIELD: Readonly<Record<OvertimeRequestProblem, OvertimeField>> = {
  NOT_COUNTED: 'work_date',
  ON_LEAVE: 'work_date',
  ALREADY_ASKED: 'work_date',
  BELOW_MINIMUM: 'hours',
};

/** Every refusal of the server with a sentence under `overtime.refused`. */
export const REFUSALS: ReadonlySet<string> = new Set([
  'TOO_FAR_AHEAD',
  'NOT_COUNTED',
  'ON_LEAVE',
  'BELOW_MINIMUM',
  'ALREADY_ASKED',
  'NOT_LINKED',
  // The employee's overtime policy (T-0237).
  'NO_POLICY',
  'DAY_NOT_OVER',
  'TWO_PUNCHES_MISSING',
  'SHIFT_NOT_COMPLETE',
  'OVER_DAILY_LIMIT',
  'OVER_WEEKLY_LIMIT',
  'OVER_MONTHLY_LIMIT',
]);

const FIELD_OF: Readonly<Record<string, OvertimeField>> = { work_date: 'work_date', minutes: 'hours', reason: 'reason' };

/** A refused request → errors on the fields, and sentences that belong to no field (NOT_LINKED, NO_POLICY on `employee_id`). */
export function readRefusal(details: ReadonlyArray<{ field: string; code: string }>): { errors: Errors<OvertimeField>; general: string[] } {
  const errors: Errors<OvertimeField> = {};
  const general: string[] = [];
  for (const { field, code } of details) {
    const target = FIELD_OF[field];
    if (target) {
      if (REFUSALS.has(code)) errors[target] = `time:overtime.refused.${code}`;
      else errors[target] = target === 'hours' ? RANGE : target === 'reason' ? 'time:overtime.refused.REASON' : INVALID;
    } else if (REFUSALS.has(code)) general.push(`time:overtime.refused.${code}`);
  }
  return { errors, general };
}

/**
 * What the sheet will offer HR for the day: the smaller of the approved and the worked minutes. Null = the day is
 * not over, so nothing can be said yet.
 */
export function offerOf(asked: number, worked: number | null): number | null {
  return worked === null ? null : Math.min(asked, worked);
}

/** What the request itself says: the approver may read it even where he may not read the record. */
export interface OvertimeFacts {
  work_date: string | null;
  minutes: number | null;
  /** Null = the day was not over when it was asked for. */
  worked_minutes: number | null;
}

export function readOvertimeFacts(facts: unknown): OvertimeFacts {
  const all = facts && typeof facts === 'object' ? (facts as Record<string, unknown>) : {};
  const count = (key: string) => {
    const value = all[key];
    return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null;
  };
  const date = all.work_date;
  return {
    work_date: typeof date === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(date) && isCivilDate(date) ? date : null,
    minutes: count('minutes'),
    worked_minutes: count('worked_minutes'),
  };
}

/**
 * May this person take an approved one back? His own before its day; HR anybody else's at any time.
 * `today` is the Saudi civil date. The server decides again.
 */
export function mayWithdrawOvertime(
  request: Pick<OvertimeRequest, 'status' | 'employee_id' | 'work_date'>,
  who: { me: string | null; submits: boolean; manages: boolean },
  today: string,
): boolean {
  if (request.status !== 'APPROVED' || who.me === null) return false;
  return request.employee_id === who.me ? who.submits && request.work_date > today : who.manages;
}
