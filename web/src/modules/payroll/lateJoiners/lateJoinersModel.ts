import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { isOpenRun } from '../entryMonth';
import type { PayrollRun } from '../payrollTypes';

// Months somebody had joined in, whose runs were locked without him (T-0280 S7). The amounts, and whether a run can pay them, are
// the server's answer (`late_joiners.rs`); nothing is worked out here.

export type LateJoiner = Schemas['PayrollLateJoiner'];
export type RunDecision = Exclude<Schemas['LateJoinerDecision'], 'IN_SETTLEMENT'>;

/** The reason of "paid in another way" and of taking a decision back, in characters after trimming. */
export const LATE_REASON = { min: 10, max: 300 } as const;
export const reasonFits = (reason: string): boolean => {
  const { length } = [...reason.trim()];
  return length >= LATE_REASON.min && length <= LATE_REASON.max;
};

/** One month of one person. */
export const keyOf = ({ employee, month }: Pick<LateJoiner, 'employee' | 'month'>): string => `${employee.id}:${month}`;

/** Somebody has to look: nobody decided, or what was decided is no longer so. */
export const waits = ({ decision }: LateJoiner): boolean => decision === null || decision.changed;

type OfRun = Pick<PayrollRun, 'status' | 'month'>;

/** He left before the month of this run, so it does not take him. An earlier run that is still open may (q1126-3). */
const leftBefore = ({ left_on }: Pick<LateJoiner, 'left_on'>, { month }: Pick<OfRun, 'month'>): boolean => left_on !== null && left_on < `${month}-01`;

/** Decided to be paid, on no payslip yet, and he left before the month of this run: neither it nor a later one takes him, his settlement asks for it (q1123-5). */
export const leftUnpaid = (item: Pick<LateJoiner, 'decision' | 'left_on'>, run: Pick<OfRun, 'month'>): boolean =>
  item.decision?.decision === 'PAY' && !item.decision.paid_in_run_id && leftBefore(item, run);

/**
 * Where the overtime and additions of that month are entered, which are not in the amount. `nowhere`: they are not in it, and this run is
 * closed (q1123-6) or does not take him. Null = nothing is said: the month is paid in another way, or cannot be worked out.
 */
export function byHandIn(item: Pick<LateJoiner, 'problem' | 'decision' | 'left_on'>, run: OfRun): 'run' | 'settlement' | 'nowhere' | null {
  const { problem, decision } = item;
  if (decision?.decision === 'IN_SETTLEMENT' || (!decision && problem === 'LEFT') || leftUnpaid(item, run)) return 'settlement';
  if (problem || decision?.decision === 'PAID_OTHERWISE') return null;
  if (isOpenRun(run) && !leftBefore(item, run)) return 'run';
  return decision ? 'nowhere' : null;
}

/** After a lost answer: what the list shows was done. A month that is not in it any more tells nothing (q1123-3). */
export function wasDone(items: readonly LateJoiner[], item: LateJoiner, kind: RunDecision | 'TAKE_BACK', reason: string): boolean {
  const now = items.find((other) => keyOf(other) === keyOf(item));
  if (!now) return false;
  if (kind === 'TAKE_BACK') return now.decision === null;
  return now.decision?.decision === kind && (kind === 'PAY' || now.decision.reason === reason);
}

export type LateRefusal = 'changed' | 'decided' | 'cannot' | 'notHis' | 'own' | 'closed' | 'sent' | 'settlement';
const REFUSALS: Readonly<Record<string, LateRefusal>> = {
  CHANGED: 'changed',
  DECIDED: 'decided',
  CANNOT_BE_WORKED_OUT: 'cannot',
  NOT_A_LATE_JOINER: 'notHis',
  OWN_PAYSLIP: 'own',
  RUN_NOT_OPEN: 'closed',
  TRIAL_RUN: 'closed',
  IN_SENT_RUN: 'sent',
  IN_SETTLEMENT: 'settlement',
};
/** Why the server did not do it, in words of its own; null = another failure. */
export function lateRefusal({ code: failure, details }: ApiFailure): LateRefusal | null {
  const found = details.map(({ code }) => REFUSALS[code]).find((one) => one !== undefined);
  // Nothing to take back any more: somebody else did.
  return found ?? (failure === 'NOT_FOUND' ? 'notHis' : null);
}
