import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import type { Settlement } from '../eosTypes';

// The attendance of the last days, reviewed before a settlement is sent (T-0290 W9). The rules are the server's
// (`eos/src/settlement_sheets.rs`).

export type SettlementAttendance = Schemas['SettlementAttendance'];
export type SheetState = Schemas['SettlementSheetState'];
export type SheetRequest = Schemas['SettlementSheetRequest'];
export type LeaverDay = Schemas['LeaverDay'];
export type SheetTotals = Schemas['SettlementSheetTotals'];

export const SHEET_STATES = ['NOT_ASKED', 'PENDING', 'CONFIRMED', 'DISMISSED'] as const satisfies readonly SheetState[];
export const REASON_MIN = 3;
export const REASON_MAX = 500;
/** The warnings of a settlement that its card about these days says. */
export const SHEET_WARNINGS: readonly string[] = ['ATTENDANCE_SHEET_MISSING', 'ATTENDANCE_SHEET_CHANGED', 'NO_SHEET_REVIEWER', 'ATTENDANCE_LEFT_OUT', 'ATTENDANCE_OVERTIME_UNPAID'];
/** Of those, what has to be put right; the other two only say what the settlement is without. */
export const SHEET_MISSING = SHEET_WARNINGS.slice(0, 3);

export type Act = { kind: 'ask' } | { kind: 'confirm' } | { kind: 'dismiss'; reason: string; leaveOvertime: boolean } | { kind: 'handOver'; to: string };

/** Overtime of the days shown that the settlement pays only when they are confirmed. */
export const overtimeOf = (totals: Pick<SheetTotals, 'overtime_approved_minutes' | 'overtime_waiting_minutes'>): number => totals.overtime_approved_minutes + totals.overtime_waiting_minutes;

/**
 * The settlement goes on without days that a confirmed monthly sheet or a locked run has by now: none is left to show here. Asked again,
 * they count as they stand there, for good.
 */
export const takenElsewhere = (sheet: Pick<SettlementAttendance, 'state' | 'days_over' | 'days' | 'attendance_source'>): boolean =>
  sheet.state === 'DISMISSED' && sheet.days_over && sheet.days.length === 0 && sheet.attendance_source !== 'NONE';

/**
 * What is said about overtime the settlement does not count, by where the settlement and its sheet stand and where the pay group takes
 * attendance from (`review`; null = not read yet or not readable: then no way is promised). Never "add it here": an addition typed by hand
 * is not tied to the overtime, so nobody would know that it was paid. Nothing was settled by a cancelled one.
 */
export function overtimeWays(
  { status, attendance_sheet: sheet, salary_months }: Pick<Settlement, 'status' | 'attendance_sheet' | 'salary_months'>,
  review: Pick<SettlementAttendance, 'state' | 'days_over' | 'days' | 'attendance_source'> | null,
): Array<'undecided' | 'bySheet' | 'monthly' | 'byHand' | 'pending' | 'after' | 'closed'> {
  if (status === 'CANCELLED') return [];
  if (status === 'PENDING_APPROVAL') return ['pending', 'after'];
  if (status !== 'DRAFT') return ['closed'];
  const source = review?.attendance_source;
  // Confirming the days brings no overtime in.
  if (source === 'LIVE') return ['byHand', 'after'];
  if (source !== 'CONFIRMED_SHEET') return ['after'];
  if (sheet?.state === 'DISMISSED' && !sheet.changed) return review && takenElsewhere(review) ? ['after'] : ['bySheet', 'after'];
  if (sheet?.state !== 'CONFIRMED' || sheet.changed) return ['undecided'];
  // An earlier month is not in the sheet of the settlement.
  const earlier = (salary_months ?? []).some((one) => one.counts && one.overtime_unpaid_minutes > 0 && one.attendance === 'NOT_REVIEWED');
  return earlier ? ['monthly', 'after'] : ['after'];
}

/** `now` is what `act` asked for, seen from how it stood `before`. */
export function isDone(act: Act, before: SettlementAttendance, now: SettlementAttendance): boolean {
  const [was, is] = [before.requests[0], now.requests[0]];
  if (!is) return false;
  if (act.kind === 'ask') return is.state === 'PENDING' && is.id !== was?.id;
  if (is.id !== was?.id) return false;
  if (act.kind === 'confirm') return is.state === 'CONFIRMED';
  if (act.kind === 'dismiss') return is.state === 'DISMISSED' && is.reason === act.reason;
  return is.state === 'PENDING' && is.handed_to?.id === act.to;
}

/** Refusals with a sentence of their own. */
const REFUSALS = ['OWN_SETTLEMENT', 'NOT_DRAFT', 'NOT_OPEN', 'SHEET_PENDING', 'NOTHING_TO_REVIEW', 'NOT_PENDING', 'NOT_OVER', 'DAYS_CHANGED', 'OVERTIME_UNPAID', 'HAS_REVIEWER', 'PREPARED_THE_SHEET'];
export const refusalOf = (failure: ApiFailure): string | null => failure.details.find(({ field, code }) => field !== 'employee_id' && REFUSALS.includes(code))?.code ?? null;
/** What is wrong with the person chosen. */
const PERSON = ['NOT_FOUND', 'IS_LEAVER', 'NO_USER', 'CANNOT_READ', 'PREPARED_THE_SHEET'];
export const personRefusal = (failure: ApiFailure): string | null => failure.details.find(({ field, code }) => field === 'employee_id' && PERSON.includes(code))?.code ?? null;

/** The settlement is not sent until its days are confirmed or left out. */
export const sheetRefusal = (failure: ApiFailure): 'ATTENDANCE_SHEET_MISSING' | 'ATTENDANCE_SHEET_CHANGED' | null =>
  (['ATTENDANCE_SHEET_MISSING', 'ATTENDANCE_SHEET_CHANGED'] as const).find((code) => failure.details.some((detail) => detail.code === code)) ?? null;
