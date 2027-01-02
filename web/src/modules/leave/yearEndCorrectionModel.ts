import type { ApiFailure } from '@/lib/apiResult';
import { type Errors, parseDaysX100 } from './leaveModel';
import type { EmployeeBalanceYear, LeaveYearEndCorrectionInput, LeaveYearEndLine } from './leaveTypes';

/**
 * T-0252: HR corrects a written year end. The line never changes: every correction is a new record with the days that
 * lapse from then on, and the newest one is what the balance reads.
 */

/** The reason as the server takes it: 3 to 300 characters, trimmed. */
export const YEAR_END_REASON = { min: 3, max: 300 } as const;

/** What stands now: the newest correction, else what the daily job wrote. */
export function standingOf(line: LeaveYearEndLine): { kept_x100: number; lapsed_x100: number; corrected: boolean } {
  const newest = line.corrections[0];
  return newest
    ? { kept_x100: newest.kept_x100, lapsed_x100: newest.lapsed_x100, corrected: true }
    : { kept_x100: line.kept_x100, lapsed_x100: line.lapsed_x100, corrected: false };
}

/** Only days that were held can lapse: a year end without any has nothing to correct. */
export const isCorrectable = (line: LeaveYearEndLine): boolean => line.held_x100 > 0;

const sameLine = (a: LeaveYearEndLine, b: Pick<LeaveYearEndLine, 'leave_type_code' | 'year_end'>): boolean =>
  a.leave_type_code === b.leave_type_code && a.year_end === b.year_end;

const ofType = (lines: readonly LeaveYearEndLine[], line: LeaveYearEndLine) =>
  lines.filter((one) => one.leave_type_code === line.leave_type_code).sort((a, b) => a.year_end.localeCompare(b.year_end));

/** The year ends of the same type after this one: written already, so a correction here does not work them out again. */
export const laterYearEnds = (lines: readonly LeaveYearEndLine[], line: LeaveYearEndLine): string[] =>
  ofType(lines, line)
    .filter((one) => one.year_end > line.year_end)
    .map((one) => one.year_end);

/**
 * The earlier year ends of the same type that were corrected after this line was written. The server keeps the line's
 * `held_x100` as it was, with the old carry of those years in it, while the balance reads the new one: what this line
 * held, and so what it carries (also the `kept_x100` of its own corrections), is then not known here. The days that
 * lapse stand: they are what the balance takes.
 */
export const correctedBefore = (lines: readonly LeaveYearEndLine[], line: LeaveYearEndLine): string[] =>
  ofType(lines, line)
    .filter((one) => one.year_end < line.year_end && one.corrections.some((fix) => Date.parse(fix.corrected_at) > Date.parse(line.written_at)))
    .map((one) => one.year_end);

export interface CorrectionValues {
  lapsed: string;
  reason: string;
}

/** The days typed, when they can lapse from this line; else null. */
export function lapsedOf(line: LeaveYearEndLine, values: Pick<CorrectionValues, 'lapsed'>): number | null {
  const x100 = parseDaysX100(values.lapsed);
  return x100 === null || x100 < 0 || x100 > line.held_x100 ? null : x100;
}

export function validateCorrection(line: LeaveYearEndLine, values: CorrectionValues): Errors<keyof CorrectionValues> {
  const errors: Errors<keyof CorrectionValues> = {};
  const x100 = parseDaysX100(values.lapsed);
  if (!values.lapsed.trim()) errors.lapsed = 'yearFix.error.DAYS_REQUIRED';
  else if (x100 === null) errors.lapsed = 'adjust.daysInvalid';
  else if (lapsedOf(line, values) === null) errors.lapsed = 'yearFix.error.DAYS_RANGE';
  else if (x100 === standingOf(line).lapsed_x100) errors.lapsed = 'yearFix.error.SAME';
  const length = [...values.reason.trim()].length;
  if (length < YEAR_END_REASON.min || length > YEAR_END_REASON.max) errors.reason = 'yearFix.error.REASON';
  return errors;
}

/** Problems the server names on a field of the form. */
export function correctionFieldErrors(failure: ApiFailure): Errors<keyof CorrectionValues> {
  const errors: Errors<keyof CorrectionValues> = {};
  for (const { field } of failure.details) {
    if (field === 'lapsed_x100') errors.lapsed = 'yearFix.error.DAYS_RANGE';
    if (field === 'reason') errors.reason = 'yearFix.error.REASON';
  }
  return errors;
}

/** A refusal that no field of the form can mend → the key of its sentence, or null. */
export function correctionRefusal(failure: ApiFailure): string | null {
  for (const { field, code } of failure.details) {
    if (code === 'OWN_BALANCE_YEAR') return 'yearFix.refusal.OWN';
    if (field === 'year_end' && code === 'NOT_FOUND') return 'yearFix.refusal.LINE_NOT_FOUND';
  }
  return failure.code === 'NOT_FOUND' ? 'year.refusal.EMPLOYEE_NOT_FOUND' : null;
}

/**
 * After a send without a clear answer: did the correction arrive? A record of a person with the same days and reason,
 * that was not there when the form was opened. Sending again would write it a second time.
 */
export function wasWritten(view: EmployeeBalanceYear, line: LeaveYearEndLine, input: LeaveYearEndCorrectionInput): boolean {
  const now = view.lines.find((one) => sameLine(one, line));
  if (!now) return false;
  const added = now.corrections.slice(0, Math.max(0, now.corrections.length - line.corrections.length));
  return added.some((one) => one.corrected_by_membership_id !== null && one.lapsed_x100 === input.lapsed_x100 && one.reason === input.reason);
}
