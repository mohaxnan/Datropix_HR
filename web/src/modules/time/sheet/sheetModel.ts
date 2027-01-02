import { addDays } from '@datropix/date-utils';
import { isTimeOfDay, saudiDateOf, saudiTimeOf, toSaudiInstant } from '../timeModel';
import type { PunchInput } from '../timeTypes';
import type {
  SheetCounts,
  SheetDayValue,
  SheetDecisionCode,
  SheetDecisionInput,
  SheetItem,
  SheetItemType,
  SheetOpinionCode,
  SheetPolicy,
} from './sheetTypes';

/** Pure rules of the monthly attendance sheet (spec ux/15 §5–6): what each row offers and sends. */

/** The chips of «يحتاج قرارك», in the server's order of types. */
export const DECIDE_TYPES = [
  'ABSENCE',
  'LEAVE_PENDING',
  'MISSING_PUNCH',
  'OVERTIME',
  'CORRECTION_PENDING',
  'NO_PATTERN',
] as const satisfies readonly SheetItemType[];

export function countOf(counts: SheetCounts, type: SheetItemType): number {
  switch (type) {
    case 'ABSENCE':
      return counts.absence;
    case 'LEAVE_PENDING':
      return counts.leave_pending;
    case 'MISSING_PUNCH':
      return counts.missing_punch;
    case 'OVERTIME':
      return counts.overtime;
    case 'CORRECTION_PENDING':
      return counts.correction_pending;
    case 'NO_PATTERN':
      return counts.no_pattern;
    default:
      return counts.policy;
  }
}

/** One row of the sheet: a person-day may have more than one (late and overtime). */
export function itemKey(item: Pick<SheetItem, 'employee' | 'work_date' | 'type'>): string {
  return `${item.employee.id}|${item.work_date}|${item.type}`;
}

/** Minutes that count against him. A day an approved short absence settled keeps its row without any (T-0207). */
export function hasMinutes(item: Pick<SheetItem, 'late_minutes' | 'early_leave_minutes' | 'short_minutes'>): boolean {
  return item.late_minutes + item.early_leave_minutes + item.short_minutes > 0;
}

/**
 * A day exempt from attendance deductions (T-0284): what was found stays, costs nothing and waits for nobody. A leave that
 * waits, overtime, a correction and a day without a pattern are decided as on every day.
 */
export const costsNothing = (item: Pick<SheetItem, 'type' | 'deduction_exempt'>): boolean => Boolean(item.deduction_exempt) && (item.type === 'ABSENCE' || item.type === 'MISSING_PUNCH' || item.type === 'POLICY');

export type ActionCode =
  | 'CONFIRM_ABSENCE'
  | 'COMPLETE_TIME'
  | 'RECORD_LEAVE'
  | 'EXCUSE'
  | 'KEEP'
  | 'NOT_WORKED'
  | 'ACCEPT'
  | 'ACCEPT_PART'
  | 'REFUSE'
  | 'OPEN_REQUEST'
  | 'SET_PATTERN'
  | 'NOT_A_WORK_DAY'
  | 'WAIVE'
  | 'UNDO';

/** What the caller may do besides deciding (each is another module's permission). */
export interface ActionRights {
  readonly punch: boolean;
  readonly leave: boolean;
  readonly roster: boolean;
  /** The account owner may decide his own record (spec §2); nobody else may. */
  readonly own: boolean;
}

/** The actions of a row, the main one first (spec §5). None on the caller's own record, unless he is the account owner. */
export function actionsOf(item: SheetItem, rights: ActionRights): ActionCode[] {
  if (item.own_record && !rights.own) return [];
  if (item.state === 'DECIDED') return ['UNDO'];
  const request = item.correction?.approval_request_id ?? item.leave?.approval_request_id;
  const when = (allowed: boolean, code: ActionCode): ActionCode[] => (allowed ? [code] : []);
  // Its facts can still be put right; to excuse or to waive would change nothing.
  if (costsNothing(item)) return item.type === 'POLICY' ? [] : [...when(rights.punch, 'COMPLETE_TIME'), ...when(rights.leave && item.type === 'ABSENCE', 'RECORD_LEAVE')];
  switch (item.type) {
    case 'ABSENCE':
      return ['CONFIRM_ABSENCE', ...when(rights.punch, 'COMPLETE_TIME'), ...when(rights.leave, 'RECORD_LEAVE'), 'EXCUSE'];
    case 'LEAVE_PENDING':
      return [...when(Boolean(request), 'OPEN_REQUEST'), 'CONFIRM_ABSENCE'];
    case 'MISSING_PUNCH':
      // Only a day that counts as attended, without a leave, can be settled as not worked (server: `may_be_not_worked`).
      return [...when(rights.punch, 'COMPLETE_TIME'), 'KEEP', ...when(item.day_status === 'PRESENT' && !item.leave, 'NOT_WORKED')];
    case 'OVERTIME':
      // Accepted by the pattern already: it can only be refused.
      return item.state === 'SETTLED' ? ['REFUSE'] : ['ACCEPT', ...when((item.overtime?.minutes ?? 0) > 1, 'ACCEPT_PART'), 'REFUSE'];
    case 'CORRECTION_PENDING':
      return when(Boolean(request), 'OPEN_REQUEST');
    case 'NO_PATTERN':
      return [...when(rights.roster, 'SET_PATTERN'), 'NOT_A_WORK_DAY'];
    case 'POLICY':
      return when(hasMinutes(item), 'WAIVE');
    default:
      return [];
  }
}

/** The decision an action saves; actions that are not decisions are left out. */
export const DECISION_OF: Partial<Record<ActionCode, SheetDecisionCode>> = {
  CONFIRM_ABSENCE: 'CONFIRMED',
  EXCUSE: 'EXCUSED',
  KEEP: 'KEPT',
  NOT_WORKED: 'NOT_WORKED',
  ACCEPT: 'ACCEPTED',
  ACCEPT_PART: 'ACCEPTED',
  REFUSE: 'REFUSED',
  NOT_A_WORK_DAY: 'NOT_A_WORK_DAY',
  WAIVE: 'WAIVED',
};

export type ReasonAction = Extract<ActionCode, 'EXCUSE' | 'NOT_WORKED' | 'REFUSE' | 'NOT_A_WORK_DAY' | 'WAIVE' | 'ACCEPT_PART'>;
export const REASON_ACTIONS: ReadonlySet<ActionCode> = new Set<ReasonAction>([
  'EXCUSE',
  'NOT_WORKED',
  'REFUSE',
  'NOT_A_WORK_DAY',
  'WAIVE',
  'ACCEPT_PART',
]);

/** Never in bulk: completing a time, a leave, a day not worked, a part of the overtime (spec §6.2). */
export const BULK_ACTIONS: Partial<Record<SheetItemType, readonly ActionCode[]>> = {
  ABSENCE: ['CONFIRM_ABSENCE'],
  MISSING_PUNCH: ['KEEP'],
  OVERTIME: ['ACCEPT', 'REFUSE'],
  POLICY: ['WAIVE'],
};

/** May this row be ticked? Never the caller's own: the account owner decides those one by one, in full view. */
export function isBulkRow(item: SheetItem): boolean {
  return !item.own_record && !costsNothing(item) && item.state !== 'DECIDED' && BULK_ACTIONS[item.type] !== undefined && (item.type !== 'POLICY' || hasMinutes(item));
}

export interface DecisionFields {
  readonly reason?: string;
  readonly minutes?: number;
}

/**
 * What the sheet proposes to accept (T-0207): the smaller of the worked and the approved minutes, all worked
 * minutes without an approved request. An older server that does not send it: all of them.
 */
export function offeredOf(item: Pick<SheetItem, 'overtime'>): number {
  const overtime = item.overtime;
  if (!overtime) return 0;
  return overtime.offered_minutes ?? overtime.minutes;
}

/** An approved request asks for other minutes than were worked: "accept" takes the offer, not all of them. */
export function offerDiffers(item: Pick<SheetItem, 'overtime'>): boolean {
  return item.overtime !== null && offeredOf(item) !== item.overtime.minutes;
}

/** Accepting any other number than the offer needs a reason (REASON_REQUIRED on the server). */
export function acceptNeedsReason(item: Pick<SheetItem, 'overtime'>, minutes: number): boolean {
  return minutes !== offeredOf(item);
}

/**
 * The proposal on a difference (T-0207): the smaller of the waiting minutes and an approved request's, or the
 * waiting ones without a request. Any other number needs a reason.
 */
export function differenceProposal(after: Pick<SheetDayValue, 'overtime_waiting_minutes' | 'overtime_requested_minutes'>): number {
  const waiting = after.overtime_waiting_minutes;
  const requested = after.overtime_requested_minutes ?? null;
  return requested === null ? waiting : Math.min(waiting, requested);
}

/** A row + an action → the body row. The facts key is the one the reader saw. "Accept" sends the offer. */
export function toDecision(item: SheetItem, action: ActionCode, fields: DecisionFields = {}): SheetDecisionInput {
  const decision = DECISION_OF[action];
  if (!decision) throw new Error(`${action} is not a decision`);
  return {
    employee_id: item.employee.id,
    work_date: item.work_date,
    decision,
    facts_key: item.facts_key,
    ...(decision === 'ACCEPTED' ? { accepted_minutes: fields.minutes ?? offeredOf(item) } : {}),
    ...(fields.reason?.trim() ? { reason: fields.reason.trim() } : {}),
  };
}

// --- form checks ---------------------------------------------------------------------------------

export const REASON_MIN = 3;
export const REASON_MAX = 300;

/** i18n key of the problem, or null. */
export function reasonProblem(reason: string): string | null {
  const length = [...reason.trim()].length;
  if (length === 0) return 'form.reasonRequired';
  return length < REASON_MIN || length > REASON_MAX ? 'form.reasonLength' : null;
}

export function minutesProblem(text: string, computed: number): string | null {
  if (!/^\d+$/.test(text)) return 'form.minutesRange';
  const value = Number(text);
  return value >= 1 && value <= computed ? null : 'form.minutesRange';
}

// --- the missing time (manual punches) -----------------------------------------------------------

export interface TimeValues {
  readonly in: string;
  readonly out: string;
}

/** Which times the row lacks. An absent day lacks both, whatever stray punch it shows. */
export function missingTimes(item: SheetItem): { in: boolean; out: boolean } {
  if (item.type === 'ABSENCE') return { in: true, out: true };
  return { in: !item.check_in, out: !item.check_out };
}

/** The check-out is on the day after the work date (a night shift). */
export function outIsNextDay(item: SheetItem, values: TimeValues): boolean {
  const missing = missingTimes(item);
  const start = missing.in ? values.in : item.check_in ? saudiTimeOf(item.check_in) : '';
  if (!missing.out) return item.check_out !== null && saudiDateOf(item.check_out) > item.work_date;
  return isTimeOfDay(start) && isTimeOfDay(values.out) && values.out <= start;
}

export type TimeErrors = { in?: string; out?: string };

export function timeProblems(item: SheetItem, values: TimeValues): TimeErrors {
  const missing = missingTimes(item);
  const errors: TimeErrors = {};
  for (const side of ['in', 'out'] as const) {
    if (!missing[side]) continue;
    if (!values[side]) errors[side] = 'form.timeRequired';
    else if (!isTimeOfDay(values[side])) errors[side] = 'form.timeInvalid';
  }
  // The known check-out must come after the typed check-in.
  if (!errors.in && missing.in && !missing.out && item.check_out && toMs(item.work_date, values.in) >= Date.parse(item.check_out)) {
    errors.in = 'form.inAfterOut';
  }
  return errors;
}

function toMs(date: string, time: string): number {
  return Date.parse(toSaudiInstant(date, time));
}

/** The punches to record for the missing times, with the reason as their note. */
export function missingPunches(item: SheetItem, values: TimeValues, reason: string): PunchInput[] {
  const missing = missingTimes(item);
  const note = reason.trim();
  const punches: PunchInput[] = [];
  if (missing.in) {
    punches.push({ employee_id: item.employee.id, punched_at: toSaudiInstant(item.work_date, values.in), direction: 'IN', note });
  }
  if (missing.out) {
    const date = outIsNextDay(item, values) ? addDays(item.work_date, 1) : item.work_date;
    punches.push({ employee_id: item.employee.id, punched_at: toSaudiInstant(date, values.out), direction: 'OUT', note });
  }
  return punches;
}

// --- the manager ---------------------------------------------------------------------------------

/** The two answers a manager can give on a row; null = nothing to answer. */
export function opinionsFor(item: SheetItem): readonly [SheetOpinionCode, SheetOpinionCode] | null {
  if (item.own_record) return null;
  if (item.type === 'ABSENCE' || item.type === 'LEAVE_PENDING') return ['DID_NOT_ATTEND', 'WORKED_OR_EXCUSED'];
  if (item.type === 'OVERTIME') return ['ASSIGNED', 'NOT_ASSIGNED'];
  return null;
}

// --- policy --------------------------------------------------------------------------------------

/** The deduction policies the company has not chosen (they deduct nothing, spec §8). */
export function unsetPolicies(policy: SheetPolicy): Array<'early' | 'short' | 'punch'> {
  const unset: Array<'early' | 'short' | 'punch'> = [];
  if (policy.early_leave_deduction === 'UNSET') unset.push('early');
  if (policy.short_hours_deduction === 'UNSET') unset.push('short');
  if (policy.missing_punch_deduction === 'UNSET') unset.push('punch');
  return unset;
}

/** Refusals that mean the row on screen is out of date. */
export const STALE_CODES: ReadonlySet<string> = new Set(['DAY_CHANGED', 'ALREADY_DECIDED', 'NOT_APPLICABLE']);

/** Refusal codes with a sentence of their own (`refused.*`). */
export const REFUSAL_CODES: ReadonlySet<string> = new Set([
  'NOT_FOUND',
  'OUT_OF_REACH',
  'OWN_RECORD',
  'DAY_CHANGED',
  'ALREADY_DECIDED',
  'ALREADY_UNDONE',
  'NOT_APPLICABLE',
  'REASON_REQUIRED',
  'INVALID_REASON',
  'INVALID_LENGTH',
  'INVALID_MINUTES',
  'DUPLICATE',
  'SHEET_CONFIRMED',
  'IN_THE_FUTURE',
]);
