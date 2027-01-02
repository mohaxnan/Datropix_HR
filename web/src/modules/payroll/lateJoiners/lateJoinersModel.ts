import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';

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

/** Where the overtime and additions of that month are entered, which are not in the amount; null = nothing is entered for it any more. */
export function byHandIn({ problem, decision }: Pick<LateJoiner, 'problem' | 'decision'>, runIsOpen: boolean): 'run' | 'settlement' | null {
  if (decision?.decision === 'IN_SETTLEMENT' || (!decision && problem === 'LEFT')) return 'settlement';
  return runIsOpen && !problem && decision?.decision !== 'PAID_OTHERWISE' ? 'run' : null;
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
