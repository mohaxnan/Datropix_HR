import type { Schemas } from '@datropix/api-client';

// Raises that a run pays first and whose closed months before are not paid, on purpose (T-0280 S7, #1108): read by whoever approves it.

/** With the names of the allowances in `changes` once the server of T-0280 S7k is there. */
export type UnpaidRaise = Schemas['RaiseWithoutPastPay'] & { allowance_names?: Schemas['PayComponentName'][] };
export type UnpaidMonth = UnpaidRaise['months'][number];

/** One raise: two of one day are both in the list. */
export const keyOf = ({ employee, recorded_at, history_event_id }: UnpaidRaise): string => history_event_id ?? `${employee.id}:${recorded_at}`;

/** A later date that only followed the change (`later:<date>:<amount>`) is no part of the raise itself. */
export const movedBy = ({ changes }: Pick<UnpaidRaise, 'changes'>) => changes.filter(({ field }) => !field.startsWith('later:'));

/** Somebody else recorded a later raise for the same day: that one is paid. */
export const isReplaced = (one: UnpaidRaise, all: readonly UnpaidRaise[]): boolean =>
  all.some((other) => other !== one && other.employee.id === one.employee.id && other.effective_from === one.effective_from && other.recorded_at > one.recorded_at);

/** Both amounts stand beside a month that a later change pays, all of it or a part. */
export const amountsOf = ({ state, agreed_amount, paid_amount }: UnpaidMonth): { agreed: number; paid: number } | null =>
  (state === 'PARTLY_PAID' || state === 'PAID_BY_LATER_CHANGE') && agreed_amount !== null && paid_amount !== null ? { agreed: agreed_amount, paid: paid_amount } : null;
