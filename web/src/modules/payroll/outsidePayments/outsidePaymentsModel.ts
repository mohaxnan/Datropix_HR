import type { Schemas } from '@datropix/api-client';
import { addDays } from '@datropix/date-utils';

// What a locked run leaves to be paid by hand, and which of it is recorded as paid (T-0280 S3m-4). The system records; it
// sends no money. One amount = one person and one item code.

export type OutsidePayments = Schemas['OutsidePayments'];
export type OutsidePaymentItem = Schemas['OutsidePaymentItem'];
export type OutsidePayment = Schemas['OutsidePayment'];
export type OutsidePaymentInput = Schemas['OutsidePaymentInput'];
export type OutsidePaymentTakeBackInput = Schemas['OutsidePaymentTakeBackInput'];
export type OutsidePaymentStatus = Schemas['OutsidePaymentStatus'];
type Details = ReadonlyArray<{ field: string; code: string }>;

/** One save takes this many amounts. */
export const MAX_AMOUNTS = 500;
const REFERENCE_MAX = 60;
const REASON = { min: 10, max: 300 } as const;
/** A payment may be older than the month, by this many days at most. */
const EARLIEST_DAYS = 366;

export const keyOfItem = (item: Pick<OutsidePaymentItem, 'code'> & { employee: { employee_id: string } }) => `${item.employee.employee_id}:${item.code}`;
/** What is or was to be paid: an amount below zero is paid to nobody and lowers nothing (q1047-7). */
export const sumOfItems = (items: readonly OutsidePaymentItem[]) => items.reduce((sum, { amount }) => sum + Math.max(0, amount), 0);
export const mayOn = (item: OutsidePaymentItem, action: Schemas['OutsidePaymentAction']) => item.allowed_actions.includes(action);

/** What can be done with an amount now. A choice made for something else no longer counts (s3m4-3). */
export const stateOfItem = ({ allowed_actions, payment }: OutsidePaymentItem) => `${allowed_actions.join()}:${payment?.id ?? ''}`;
/** Sent to be recorded, and not recorded as paid in the answer: somebody took it back before a save was sent again (s3m4-4). */
export const notPaidOf = (sent: readonly OutsidePaymentItem[], answer: OutsidePayments): number => {
  const paid = new Set(answer.items.filter(({ status }) => status === 'PAID').map(keyOfItem));
  return sent.filter((item) => !paid.has(keyOfItem(item))).length;
};

export const OUTSIDE_TABS = ['due', 'paid', 'none', 'all'] as const;
export type OutsideTab = (typeof OUTSIDE_TABS)[number];
const TAB_OF: Record<OutsidePaymentStatus, Exclude<OutsideTab, 'all'>> = { DUE: 'due', PAID: 'paid', NOTHING_TO_PAY: 'none' };
export const inOutsideTab = (item: OutsidePaymentItem, tab: OutsideTab) => tab === 'all' || TAB_OF[item.status] === tab;

/** Characters as the server counts them. */
const lengthOf = (text: string) => [...text.trim()].length;

export type RecordErrors = Partial<Record<'paid_on' | 'reference', string>>;

/** The first day the server takes for a run of this month. */
export const earliestDay = (month: string) => addDays(`${month}-01`, -EARLIEST_DAYS);

export function recordErrors({ paid_on, reference }: { paid_on: string; reference: string }, today: string, month: string): RecordErrors {
  const errors: RecordErrors = {};
  if (!paid_on) errors.paid_on = 'form.required';
  else if (paid_on > today) errors.paid_on = 'byHand.error.FUTURE_DATE';
  else if (paid_on < earliestDay(month)) errors.paid_on = 'byHand.error.TOO_EARLY';
  if (lengthOf(reference) > REFERENCE_MAX) errors.reference = 'form.tooLong';
  return errors;
}

export const recordInput = (items: readonly OutsidePaymentItem[], values: { paid_on: string; reference: string }, key: string): OutsidePaymentInput => ({
  items: items.map(({ employee, code, amount }) => ({ employee_id: employee.employee_id, code, expected_amount: amount })),
  paid_on: values.paid_on,
  reference: values.reference.trim() || null,
  idempotency_key: key,
});

export function takeBackProblem(reason: string): string | undefined {
  const length = lengthOf(reason);
  return length < REASON.min ? 'byHand.error.reasonShort' : length > REASON.max ? 'form.tooLong' : undefined;
}

export const takeBackInput = (items: readonly OutsidePaymentItem[], reason: string): OutsidePaymentTakeBackInput => ({
  payment_ids: items.flatMap(({ payment }) => (payment ? [payment.id] : [])),
  reason: reason.trim(),
});

/** Whose amount was refused, by the key of the item: `items[n]` and `payment_ids[n]` are places in what was sent. */
export function refusedItems(details: Details, sent: readonly OutsidePaymentItem[]): Map<string, string> {
  return new Map(
    details.flatMap(({ field, code }) => {
      const place = /^(?:items|payment_ids)\[(\d+)\]$/.exec(field);
      const item = place ? sent[Number(place[1])] : undefined;
      return item ? [[keyOfItem(item), code] as const] : [];
    }),
  );
}

const WHOLE = ['RUN_NOT_LOCKED', 'KEY_REUSED', 'TOO_MANY'];
/** What refuses the whole save; the key of its sentence. */
export function wholeRefusalOf(details: Details): string | null {
  const found = details.find(({ code }) => WHOLE.includes(code));
  return found ? `byHand.refused.${found.code}` : null;
}

/** What the server says about a field of the form. */
export function serverErrors(details: Details): RecordErrors & { reason?: string } {
  const own: Record<string, string> = { FUTURE_DATE: 'byHand.error.FUTURE_DATE', TOO_EARLY: 'byHand.error.TOO_EARLY', TOO_LONG: 'form.tooLong', LENGTH: 'byHand.error.reasonShort' };
  return Object.fromEntries(details.flatMap(({ field, code }) => (['paid_on', 'reference', 'reason'].includes(field) ? [[field, own[code] ?? 'form.invalid']] : [])));
}
