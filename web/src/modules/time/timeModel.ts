import { addDays, isCivilDate } from '@datropix/date-utils';
import { weekday } from '@/modules/leave/leaveModel';
import type { AttendanceDay, AttendanceTotals, CorrectionInput, DayStatus, PunchDirection, ShiftDetails, ShiftInput } from './timeTypes';

/**
 * Pure helpers of the attendance screens (no React): Saudi local time ↔ instants, shift and correction
 * forms, the punch-file preview, the month grid, board counts and the summary CSV.
 */

export type Errors<F extends string> = Partial<Record<F, string>>;

const REQUIRED = 'time:form.required';
const INVALID = 'time:form.invalid';

// --- Saudi local time (backend D2: fixed UTC+03:00, no DST) ---------------------------------------

export const SAUDI_OFFSET = '+03:00';
const SAUDI_OFFSET_MS = 3 * 60 * 60 * 1000;
const TIME_RE = /^([01]\d|2[0-3]):[0-5]\d$/;

export function isTimeOfDay(value: string): boolean {
  return TIME_RE.test(value);
}

/** A Saudi date + `HH:MM` → the RFC 3339 instant the API takes (`2026-12-10T08:05:00+03:00`). */
export function toSaudiInstant(date: string, time: string): string {
  return `${date}T${time}:00${SAUDI_OFFSET}`;
}

function saudiParts(instant: string): Date {
  return new Date(Date.parse(instant) + SAUDI_OFFSET_MS);
}

/** The `HH:MM` (Western digits, 24 h) an instant shows on a Saudi clock. */
export function saudiTimeOf(instant: string): string {
  const shifted = saudiParts(instant);
  return `${String(shifted.getUTCHours()).padStart(2, '0')}:${String(shifted.getUTCMinutes()).padStart(2, '0')}`;
}

/** The Saudi civil date of an instant. */
export function saudiDateOf(instant: string): string {
  return saudiParts(instant).toISOString().slice(0, 10);
}

/** Minutes → `H:MM` (worked time). */
export function formatDuration(minutes: number): string {
  const sign = minutes < 0 ? '-' : '';
  const abs = Math.abs(Math.trunc(minutes));
  return `${sign}${Math.floor(abs / 60)}:${String(abs % 60).padStart(2, '0')}`;
}

export function yesterdayOf(today: string): string {
  return addDays(today, -1);
}

// --- weekdays ------------------------------------------------------------------------------------

/** ISO weekdays in the order a Saudi week is shown (Sunday first). 1 = Monday … 7 = Sunday. */
export const ISO_WEEK_ORDER: readonly number[] = [7, 1, 2, 3, 4, 5, 6];
/** Sunday–Thursday: the usual Saudi working week (the backend default shift reads the tenant weekend). */
export const DEFAULT_WORK_DAYS: readonly number[] = [7, 1, 2, 3, 4];

/** ISO weekday of a civil date (1 = Monday … 7 = Sunday). */
export function isoWeekday(civilDate: string): number {
  const day = weekday(civilDate);
  return day === 0 ? 7 : day;
}

// --- shift form ----------------------------------------------------------------------------------

export type ShiftFormValues = {
  code: string;
  name_ar: string;
  name_en: string;
  start_time: string;
  end_time: string;
  grace_minutes: string;
  work_days: number[];
  is_default: boolean;
  active: boolean;
};
export type ShiftFormField = 'code' | 'name_ar' | 'name_en' | 'start_time' | 'end_time' | 'grace_minutes' | 'work_days';

export const EMPTY_SHIFT_FORM: ShiftFormValues = {
  code: '',
  name_ar: '',
  name_en: '',
  start_time: '08:00',
  end_time: '17:00',
  grace_minutes: '15',
  work_days: [...DEFAULT_WORK_DAYS],
  is_default: false,
  active: true,
};

export const SHIFT_CODE_RE = /^[A-Z][A-Z0-9_]{0,30}$/;
export const GRACE_MAX = 240;

export function shiftToForm(shift: ShiftDetails & { code: string }): ShiftFormValues {
  return {
    code: shift.code,
    name_ar: shift.name_ar,
    name_en: shift.name_en,
    start_time: shift.start_time,
    end_time: shift.end_time,
    grace_minutes: String(shift.grace_minutes),
    work_days: [...shift.work_days],
    is_default: shift.is_default,
    active: shift.active,
  };
}

/** The shift ends the next day when its end is at or before its start (contract `ShiftDetails.end_time`). */
export function isOvernight(start: string, end: string): boolean {
  return isTimeOfDay(start) && isTimeOfDay(end) && end <= start;
}

export function validateShiftForm(values: ShiftFormValues, { editing = false } = {}): Errors<ShiftFormField> {
  const errors: Errors<ShiftFormField> = {};
  if (!editing) {
    if (!values.code.trim()) errors.code = REQUIRED;
    else if (!SHIFT_CODE_RE.test(values.code.trim())) errors.code = 'time:form.codeFormat';
  }
  if (!values.name_ar.trim()) errors.name_ar = REQUIRED;
  if (!values.name_en.trim()) errors.name_en = REQUIRED;
  if (!values.start_time) errors.start_time = REQUIRED;
  else if (!isTimeOfDay(values.start_time)) errors.start_time = INVALID;
  if (!values.end_time) errors.end_time = REQUIRED;
  else if (!isTimeOfDay(values.end_time)) errors.end_time = INVALID;
  else if (values.end_time === values.start_time) errors.end_time = 'time:form.sameTimes';
  const grace = values.grace_minutes.trim();
  if (!grace) errors.grace_minutes = REQUIRED;
  else if (!/^\d+$/.test(grace) || Number(grace) > GRACE_MAX) errors.grace_minutes = 'time:form.graceRange';
  if (values.work_days.length === 0) errors.work_days = 'time:form.noWorkDays';
  return errors;
}

export function toShiftDetails(values: ShiftFormValues): ShiftDetails {
  return {
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    start_time: values.start_time,
    end_time: values.end_time,
    grace_minutes: Number(values.grace_minutes.trim()),
    work_days: [...new Set(values.work_days)].sort((a, b) => a - b),
    is_default: values.is_default,
    active: values.active,
  };
}

export function toShiftInput(values: ShiftFormValues): ShiftInput {
  return { code: values.code.trim(), ...toShiftDetails(values) };
}

// --- punch form ----------------------------------------------------------------------------------

export type PunchFormValues = { employee_id: string; date: string; time: string; direction: PunchDirection };
export type PunchFormField = 'employee_id' | 'date' | 'time';

export function validatePunchForm(values: PunchFormValues, today: string): Errors<PunchFormField> {
  const errors: Errors<PunchFormField> = {};
  if (!values.employee_id) errors.employee_id = REQUIRED;
  if (!values.date) errors.date = REQUIRED;
  else if (!isCivilDate(values.date)) errors.date = INVALID;
  else if (values.date > today) errors.date = 'time:error.IN_THE_FUTURE';
  if (!values.time) errors.time = REQUIRED;
  else if (!isTimeOfDay(values.time)) errors.time = INVALID;
  return errors;
}

// --- correction form -----------------------------------------------------------------------------

export type CorrectionFormValues = { work_date: string; check_in: string; check_out: string; reason: string };
export type CorrectionFormField = 'work_date' | 'check_in' | 'check_out' | 'reason';
export const REASON_MAX = 500;

export function validateCorrectionForm(values: CorrectionFormValues, today: string): Errors<CorrectionFormField> {
  const errors: Errors<CorrectionFormField> = {};
  if (!values.work_date) errors.work_date = REQUIRED;
  else if (!isCivilDate(values.work_date)) errors.work_date = INVALID;
  else if (values.work_date > today) errors.work_date = 'time:error.IN_THE_FUTURE';
  if (values.check_in && !isTimeOfDay(values.check_in)) errors.check_in = INVALID;
  if (values.check_out && !isTimeOfDay(values.check_out)) errors.check_out = INVALID;
  if (!values.check_in && !values.check_out) errors.check_in = 'time:form.oneTime';
  if (!values.reason.trim()) errors.reason = REQUIRED;
  else if (values.reason.trim().length > REASON_MAX) errors.reason = INVALID;
  return errors;
}

/**
 * Form → API body. Times are Saudi clock times of the work date; a check-out at or before the
 * check-in is on the NEXT day (overnight shift) — the contract allows the work date or the next day.
 */
export function toCorrectionInput(values: CorrectionFormValues, employeeId?: string): CorrectionInput {
  const outNextDay = Boolean(values.check_in && values.check_out && values.check_out <= values.check_in);
  return {
    work_date: values.work_date,
    check_in_at: values.check_in ? toSaudiInstant(values.work_date, values.check_in) : null,
    check_out_at: values.check_out
      ? toSaudiInstant(outNextDay ? addDays(values.work_date, 1) : values.work_date, values.check_out)
      : null,
    reason: values.reason.trim(),
    ...(employeeId ? { employee_id: employeeId } : {}),
  };
}

/** Validation codes the time API answers with that have their own message. */
export const KNOWN_CODES: ReadonlySet<string> = new Set([
  'NOT_LINKED',
  'DUPLICATE',
  'IN_THE_FUTURE',
  'PENDING_EXISTS',
  'OUTSIDE_EMPLOYMENT',
  'OUTSIDE_WORK_DATE',
  'BEFORE_CHECK_IN',
  'OUT_OF_RANGE',
  'NOT_FOUND',
  'INVALID_FORMAT',
  'EQUALS_START_TIME',
  'INACTIVE_SHIFT',
  'EMPLOYEE_OR_ORG_UNIT',
  'BEFORE_EFFECTIVE_FROM',
  'TOO_LARGE',
  'TOO_MANY_LINES',
  'EMPTY',
]);

/** Server field errors (`details[]`) → message keys on the form's own fields. */
export function serverFieldErrors<F extends string>(
  details: ReadonlyArray<{ field: string; code: string }>,
  fields: readonly F[],
  alias: Readonly<Record<string, F>> = {},
): Errors<F> {
  const errors: Errors<F> = {};
  for (const { field, code } of details) {
    const target = (alias[field] ?? field) as F;
    if (!(fields as readonly string[]).includes(target)) continue;
    errors[target] = KNOWN_CODES.has(code) ? `time:error.${code}` : INVALID;
  }
  return errors;
}

// --- punch file preview --------------------------------------------------------------------------

/** Backend limits of one import (T-0120 D11). */
export const MAX_IMPORT_CHARS = 1_500_000;
export const MAX_IMPORT_LINES = 20_000;
export const PREVIEW_ROWS = 10;

export type PunchFilePreview = {
  separator: ',' | ';' | '\t';
  /** Non-empty lines (header included). */
  lineCount: number;
  /** The first line looks like column names (no digit in its second column). */
  header: string[] | null;
  rows: string[][];
  /** Empty, or past the backend limits: import is refused. */
  problem: 'EMPTY' | 'TOO_LARGE' | 'TOO_MANY_LINES' | null;
};

/**
 * A quick look at a biometric export before it is sent: separator, columns of the first lines, line
 * count. Only a preview — the server parses and reports bad lines (by number and code) on import.
 */
export function previewPunchFile(text: string): PunchFilePreview {
  const lines = text.replace(/^\uFEFF/, '').split(/\r\n|\n|\r/).filter((line) => line.trim() !== '');
  const first = lines[0] ?? '';
  const separator = first.includes('\t') ? '\t' : first.includes(';') ? ';' : ',';
  const split = (line: string) => line.split(separator).map((cell) => cell.trim().replace(/^"(.*)"$/, '$1'));
  const firstCells = split(first);
  const looksLikeHeader = lines.length > 0 && !/\d/.test(firstCells[1] ?? '');
  const body = looksLikeHeader ? lines.slice(1) : lines;
  let problem: PunchFilePreview['problem'] = null;
  if (body.length === 0) problem = 'EMPTY';
  else if (text.length > MAX_IMPORT_CHARS) problem = 'TOO_LARGE';
  else if (lines.length > MAX_IMPORT_LINES) problem = 'TOO_MANY_LINES';
  return {
    separator,
    lineCount: lines.length,
    header: looksLikeHeader ? firstCells : null,
    rows: body.slice(0, PREVIEW_ROWS).map(split),
    problem,
  };
}

// --- month grid + board counts -------------------------------------------------------------------

/** The weeks of a month for a calendar grid: Sunday-first rows of 7, `null` outside the month. */
export function monthWeeks(days: readonly string[]): Array<Array<string | null>> {
  if (days.length === 0) return [];
  const weeks: Array<Array<string | null>> = [];
  let week: Array<string | null> = Array.from({ length: weekday(days[0]!) }, () => null);
  for (const day of days) {
    week.push(day);
    if (week.length === 7) {
      weeks.push(week);
      week = [];
    }
  }
  if (week.length > 0) weeks.push([...week, ...Array.from({ length: 7 - week.length }, () => null)]);
  return weeks;
}

export type BoardBucket = 'onTime' | 'late' | 'absent' | 'onLeave' | 'off';
export const BOARD_BUCKETS: readonly BoardBucket[] = ['onTime', 'late', 'absent', 'onLeave', 'off'];

/** Where a computed day goes on the daily board. */
export function boardBucket(day: Pick<AttendanceDay, 'status' | 'late_minutes'>): BoardBucket {
  switch (day.status) {
    case 'PRESENT':
      return day.late_minutes > 0 ? 'late' : 'onTime';
    case 'ABSENT':
      return 'absent';
    case 'ON_LEAVE':
      return 'onLeave';
    default:
      return 'off';
  }
}

export function countBuckets(days: ReadonlyArray<Pick<AttendanceDay, 'status' | 'late_minutes'>>): Record<BoardBucket, number> {
  const counts: Record<BoardBucket, number> = { onTime: 0, late: 0, absent: 0, onLeave: 0, off: 0 };
  for (const day of days) counts[boardBucket(day)] += 1;
  return counts;
}

/** Day statuses a correction can fix (a day the employee was due at work). */
export function isCorrectable(status: DayStatus): boolean {
  return status === 'PRESENT' || status === 'ABSENT';
}

// --- summary CSV ---------------------------------------------------------------------------------

export const SUMMARY_COLUMNS = [
  'scheduled_days',
  'present_days',
  'absent_days',
  'leave_days',
  'late_days',
  'late_minutes',
  'early_leave_days',
  'early_leave_minutes',
  'missing_punch_days',
  'worked_minutes',
] as const satisfies ReadonlyArray<keyof AttendanceTotals>;

/** A cell for Excel: quoted when needed; formula-looking text is defused (CSV injection). */
export function csvCell(value: string | number): string {
  let text = String(value);
  if (typeof value === 'string' && /^[=+\-@\t\r]/.test(text)) text = `'${text}`;
  return /[",\n\r;]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

/** The monthly summary as CSV (UTF-8 BOM so Excel shows Arabic; worked time in hours `H:MM`). */
export function summaryCsv(
  header: readonly string[],
  rows: ReadonlyArray<{ code: string; name: string; totals: AttendanceTotals }>,
): string {
  const lines = [header.map(csvCell).join(',')];
  for (const row of rows) {
    const values = SUMMARY_COLUMNS.map((column) =>
      column === 'worked_minutes' ? formatDuration(row.totals.worked_minutes) : row.totals[column],
    );
    lines.push([row.code, row.name, ...values].map(csvCell).join(','));
  }
  return `\uFEFF${lines.join('\r\n')}\r\n`;
}
