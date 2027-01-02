import type { Schemas, operations } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { readDifferenceFilters } from '../waiting/waitingModel';

// Locked payslips whose leave changed after the lock: unpaid leave they took otherwise than is right today (T-0294), and paid leave that may
// make their pay wrong (T-0153), on days no attendance sheet settles. The rules are the server's (`payroll/src/late_unpaid_leave.rs`); nothing is taken or paid by itself.

export type LateLeave = Schemas['LateUnpaidLeave'];
export type LateLeaveDay = Schemas['LateUnpaidLeaveDay'];
export type LatePaidDay = Schemas['LatePaidLeaveDay'];
export type LateLeavePage = Schemas['LateUnpaidLeavePage'];
export type LateLeaveState = Schemas['LateUnpaidLeaveState'];
export type LateLeaveSum = Schemas['LateUnpaidLeaveSum'];
export type LateLeaveQuery = NonNullable<operations['listLateUnpaidLeave']['parameters']['query']>;

/** Characters, trimmed. */
export const REASON = { min: 10, max: 300 } as const;

/** Days one after the other that were paid the same way, and should have been paid the same way. */
export interface DayRange {
  from: string;
  to: string;
  taken: number;
  due: number;
}

const nextDay = (date: string): string => new Date(Date.parse(`${date}T00:00:00Z`) + 86_400_000).toISOString().slice(0, 10);

export function rangesOf(days: readonly LateLeaveDay[]): DayRange[] {
  const ranges: DayRange[] = [];
  for (const { date, taken_x100: taken, right_x100: due } of days) {
    const last = ranges.at(-1);
    if (last && last.taken === taken && last.due === due && nextDay(last.to) === date) last.to = date;
    else ranges.push({ from: date, to: date, taken, due });
  }
  return ranges;
}

/** The days of paid leave, by what was leave at the lock (`taken`) and what is leave now (`due`). */
export const paidRangesOf = (days: readonly LatePaidDay[]): DayRange[] => rangesOf(days.map(({ date, then_x100, now_x100 }) => ({ date, taken_x100: then_x100, right_x100: now_x100 })));

/** What happened to the leave of these days; the same share is leave of another kind. Never a side of the pay: sick leave is here too, paid in part or not at all, so each of them can be wrong both ways. */
export const paidWay = ({ taken, due }: DayRange): 'added' | 'takenBack' | 'kind' => (due > taken ? 'added' : due < taken ? 'takenBack' : 'kind');

export const sameRow = (a: LateLeave, b: LateLeave): boolean => a.run_id === b.run_id && a.employee.id === b.employee.id;

/** Why an answer was refused although the row was there when it was read: it is read again. */
export type Moved = 'changed' | 'already' | 'gone';
export function movedOf({ kind, code, details }: ApiFailure): Moved | null {
  if (details.some((one) => one.field === 'check' && one.code === 'CHANGED')) return 'changed';
  if (details.some((one) => one.field === 'state' && one.code === 'LEFT')) return 'already';
  return kind === 'error' && code === 'NOT_FOUND' ? 'gone' : null;
}

/** The filters of `/payroll/late-unpaid-leave`, kept in the address. Invalid values are dropped. */
export interface LateLeaveFilters {
  entity: string;
  employee: string;
  month: string;
  /** '' = those that wait for an answer. */
  state: 'LEFT' | '';
  q: string;
}

export function readLateLeaveFilters(search: string): LateLeaveFilters {
  const { entity, employee, month, q } = readDifferenceFilters(search);
  return { entity, employee, month, q, state: new URLSearchParams(search).get('state') === 'LEFT' ? 'LEFT' : '' };
}

export const lateLeaveQuery = ({ entity, employee, month, state, q }: LateLeaveFilters): LateLeaveQuery => ({
  legal_entity_id: entity || undefined,
  employee_id: employee || undefined,
  month: month || undefined,
  state: state || undefined,
  q: q.trim() || undefined,
});
