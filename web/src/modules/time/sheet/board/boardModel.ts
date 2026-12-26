import { addDays } from '@datropix/date-utils';
import { monthDays, monthOf } from '@/modules/leave/leaveModel';
import type {
  SheetBoardAction,
  SheetBoardCount,
  SheetBoardIssue,
  SheetBoardKind,
  SheetBoardRefusalCode,
  SheetBoardRowInput,
  SheetBoardRowResult,
  SheetBoardState,
  SheetReadyChange,
  SheetReadyDay,
  SheetReadyDays,
} from '../sheetTypes';

/** The daily issues board (T-0256 S2): what the page decides without the server. */

export const BOARD_KINDS: readonly SheetBoardKind[] = ['ABSENCE', 'LATE', 'EARLY_LEAVE', 'SHORT_HOURS', 'MISSING_PUNCH'];
export const BOARD_STATES: readonly SheetBoardState[] = ['OPEN', 'APPLIED', 'WAIVED'];
/** The order of the buttons; each is offered only where a chosen row allows it. */
export const BOARD_ACTIONS: readonly SheetBoardAction[] = ['APPLY', 'WAIVE', 'UNDO'];
/** The server takes at most this many issues a call. */
export const BOARD_MAX = 200;
export const REASON_MIN = 3;
export const REASON_MAX = 300;

/** Late, early and short minutes: one issue a day, and a waiver covers all of them (q687-4). */
const MINUTE_KINDS: ReadonlySet<SheetBoardKind> = new Set(['LATE', 'EARLY_LEAVE', 'SHORT_HOURS']);

export const isMinuteKind = (kind: SheetBoardKind) => MINUTE_KINDS.has(kind);

export const issueKey = (issue: Pick<SheetBoardIssue, 'employee' | 'work_date' | 'kind'>) =>
  `${issue.employee.id}|${issue.work_date}|${issue.kind}`;

export const resultKey = (result: Pick<SheetBoardRowResult, 'employee_id' | 'work_date' | 'kind'>) =>
  `${result.employee_id}|${result.work_date}|${result.kind}`;

/** What one issue sends: the facts it was read on, except with UNDO (which ends whatever is in force). */
export function toRow(issue: SheetBoardIssue, action: SheetBoardAction): SheetBoardRowInput {
  return {
    employee_id: issue.employee.id,
    work_date: issue.work_date,
    kind: issue.kind,
    facts_key: action === 'UNDO' ? null : issue.facts_key,
  };
}

/** The chosen issues that allow `action` (the server's own flags: rights, own record, confirmed sheet). */
export const allowing = (chosen: readonly SheetBoardIssue[], action: SheetBoardAction) => chosen.filter((issue) => issue.actions.includes(action));

/**
 * What one action sends from the chosen issues (u695-1): the first 200 that allow it; `notApplicable` = chosen issues
 * it does not apply to (they stay as they are), `later` = issues that allow it beyond the 200 of one call (they stay
 * chosen for the next batch).
 */
export function batchOf(chosen: readonly SheetBoardIssue[], action: SheetBoardAction) {
  const all = allowing(chosen, action);
  const sent = all.slice(0, BOARD_MAX);
  return { sent, notApplicable: chosen.length - all.length, later: all.length - sent.length };
}

/** The actions at least one chosen issue allows, in button order. */
export const offeredActions = (chosen: readonly SheetBoardIssue[]) => BOARD_ACTIONS.filter((action) => allowing(chosen, action).length > 0);

/** An issue that can be chosen at all. */
export const isSelectable = (issue: SheetBoardIssue) => issue.actions.length > 0;

/** Every minute kind the day holds, with its minutes: what one waiver covers. */
export function minutesOfDay(issue: Pick<SheetBoardIssue, 'late_minutes' | 'early_leave_minutes' | 'short_minutes'>): Array<{ kind: SheetBoardKind; minutes: number }> {
  return [
    { kind: 'LATE' as const, minutes: issue.late_minutes },
    { kind: 'EARLY_LEAVE' as const, minutes: issue.early_leave_minutes },
    { kind: 'SHORT_HOURS' as const, minutes: issue.short_minutes },
  ].filter((part) => part.minutes > 0);
}

/** The minute issues a waiver is about to cover (q687-4): shown with all their minutes before saving. */
export const waivedDays = (sent: readonly SheetBoardIssue[]) => sent.filter((issue) => isMinuteKind(issue.kind));

/** The reason as the server checks it: required with WAIVE, optional with APPLY, never with UNDO. */
export function reasonProblem(action: SheetBoardAction, reason: string): 'REQUIRED' | 'LENGTH' | null {
  if (action === 'UNDO') return null;
  const text = reason.trim();
  if (!text) return action === 'WAIVE' ? 'REQUIRED' : null;
  return text.length < REASON_MIN || text.length > REASON_MAX ? 'LENGTH' : null;
}

/** The body of the call; a blank optional reason is left out. */
export function toActionInput(action: SheetBoardAction, sent: readonly SheetBoardIssue[], reason: string) {
  const text = reason.trim();
  return {
    action,
    ...(action !== 'UNDO' && text ? { reason: text } : {}),
    rows: sent.map((issue) => toRow(issue, action)),
  };
}

const REFUSALS: ReadonlySet<string> = new Set<SheetBoardRefusalCode>([
  'NOT_FOUND',
  'OUT_OF_REACH',
  'OWN_RECORD',
  'DAY_CHANGED',
  'ALREADY_DECIDED',
  'NOT_APPLICABLE',
  'DUPLICATE',
  'NOTHING_TO_UNDO',
]);

/** A refusal code the page has a sentence for, or 'other'. */
export const refusalCode = (code: string | null | undefined): SheetBoardRefusalCode | 'other' =>
  code && REFUSALS.has(code) ? (code as SheetBoardRefusalCode) : 'other';

export interface Refusal {
  readonly issue: SheetBoardIssue;
  readonly code: SheetBoardRefusalCode | 'other';
}

/**
 * The issues the server refused, each with the issue that was sent (q687-7: a single issue is answered 200 with
 * REFUSED too, so one row is shown the same way). Results come in the order sent; a missing match falls back to it.
 */
export function refusalsOf(sent: readonly SheetBoardIssue[], results: readonly SheetBoardRowResult[]): Refusal[] {
  const byKey = new Map(sent.map((issue) => [issueKey(issue), issue]));
  return results.flatMap((result, index) => {
    if (result.outcome !== 'REFUSED') return [];
    const issue = byKey.get(resultKey(result)) ?? sent[index];
    return issue ? [{ issue, code: refusalCode(result.code) }] : [];
  });
}

/** The count a kind tab shows: the chosen state, or every state. */
export function countOf(counts: readonly SheetBoardCount[], kind: SheetBoardKind | 'ALL', state: SheetBoardState | ''): number {
  const of = (count: SheetBoardCount) =>
    state === 'OPEN' ? count.open : state === 'APPLIED' ? count.applied : state === 'WAIVED' ? count.waived : count.open + count.applied + count.waived;
  return counts.filter((count) => kind === 'ALL' || count.kind === kind).reduce((sum, count) => sum + of(count), 0);
}

export interface Period {
  readonly from: string;
  readonly to: string;
}

/** The last day of a month that is over (judged); null when none is yet. */
export function lastJudgedDay(month: string, today: string): string | null {
  const days = monthDays(month);
  const yesterday = addDays(today, -1);
  const last = days[days.length - 1]!;
  const end = last < yesterday ? last : yesterday;
  return end < days[0]! ? null : end;
}

/** Where the board starts: yesterday in the running month, the whole month before it. */
export function defaultPeriod(month: string, today: string): Period {
  const days = monthDays(month);
  if (month < monthOf(today)) return { from: days[0]!, to: days[days.length - 1]! };
  const last = lastJudgedDay(month, today) ?? days[0]!;
  return { from: last, to: last };
}

/** The whole month as far as it is judged (or its first day when nothing is). */
export function wholeMonth(month: string, today: string): Period {
  const days = monthDays(month);
  return { from: days[0]!, to: lastJudgedDay(month, today) ?? days[0]! };
}

/** The part of the period a ready mark can cover: days that are over. Null when none is. */
export function markablePeriod(period: Period, month: string, today: string): Period | null {
  const last = lastJudgedDay(month, today);
  if (!last || period.from > last) return null;
  return { from: period.from, to: period.to < last ? period.to : last };
}

export type DayReadiness = 'READY' | 'MARKED_OPEN' | 'OPEN' | 'NONE';

export function readinessOf(day: SheetReadyDay): DayReadiness {
  if (day.ready) return 'READY';
  if (day.marked) return 'MARKED_OPEN';
  return day.open_items > 0 ? 'OPEN' : 'NONE';
}

/** The days a mark left out, with how many open rows each still holds (q687-3: the board may list none of them). */
export function skippedDays(change: SheetReadyChange): Array<{ date: string; open: number }> {
  const open = new Map(change.readiness.days.map((day) => [day.date, day.open_items]));
  return change.skipped.map((date) => ({ date, open: open.get(date) ?? 0 }));
}

/** The days of the readiness inside the period. */
export const daysWithin = (readiness: SheetReadyDays, period: Period) =>
  readiness.days.filter((day) => day.date >= period.from && day.date <= period.to);
