import { daysBetween } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import type { Settlement, SettlementPayment, SettlementPaymentInput } from '../eosTypes';

// The recorded payment of a settlement (T-0290 W4). The system records it; it sends no money.

/** What the form offers. The server takes cash only from a company that recorded its exemption, and no cheque. */
export const PAYMENT_METHODS = ['BANK_TRANSFER', 'CASH'] as const;
export const REFERENCE_MAX = 60;
export const TEXT_MAX = 300;
export const REASON_MIN = 10;

export interface PaymentValues {
  paid_on: string;
  method: '' | (typeof PAYMENT_METHODS)[number];
  reference: string;
  /** Why not through a bank: cash only. */
  method_reason: string;
  payee_note: string;
}
export const EMPTY_PAYMENT: PaymentValues = { paid_on: '', method: '', reference: '', method_reason: '', payee_note: '' };
export type PaymentErrors = Partial<Record<keyof PaymentValues, string>>;
/** What is sent, without its key. */
export type PaymentContent = Omit<SettlementPaymentInput, 'idempotency_key'>;

/** Characters as the server counts them. */
const length = (text: string) => [...text].length;

/** What is wrong with a reason of 10 to 300 characters. */
export function reasonProblem(text: string): string | undefined {
  const count = length(text.trim());
  if (count === 0) return 'form.required';
  if (count < REASON_MIN) return 'payment.error.reasonShort';
  return count > TEXT_MAX ? 'form.tooLong' : undefined;
}

export function validatePayment(values: PaymentValues, today: string): { errors: PaymentErrors; body: PaymentContent | null } {
  const errors: PaymentErrors = {};
  const reference = values.reference.trim();
  const note = values.payee_note.trim();
  if (!values.paid_on) errors.paid_on = 'form.required';
  else if (!/^\d{4}-\d{2}-\d{2}$/.test(values.paid_on)) errors.paid_on = 'form.date';
  else if (values.paid_on > today) errors.paid_on = 'payment.error.FUTURE_DATE';
  if (!values.method) errors.method = 'form.required';
  if (!reference && values.method === 'BANK_TRANSFER') errors.reference = 'payment.error.REFERENCE_REQUIRED';
  else if (length(reference) > REFERENCE_MAX) errors.reference = 'form.tooLong';
  const why = values.method === 'CASH' ? reasonProblem(values.method_reason) : undefined;
  if (why) errors.method_reason = why === 'form.required' ? 'payment.error.METHOD_REASON_REQUIRED' : why;
  if (length(note) > TEXT_MAX) errors.payee_note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.method) return { errors, body: null };
  return {
    errors,
    body: {
      paid_on: values.paid_on,
      method: values.method,
      reference: reference || null,
      method_reason: values.method === 'CASH' ? values.method_reason.trim() : null,
      payee_note: note || null,
    },
  };
}

/** The server's word on a field of a form; null for a field or a code the form does not show. */
const FIELD_ERRORS: Record<string, string> = {
  FUTURE_DATE: 'payment.error.FUTURE_DATE',
  REFERENCE_REQUIRED: 'payment.error.REFERENCE_REQUIRED',
  METHOD_REASON_REQUIRED: 'payment.error.METHOD_REASON_REQUIRED',
  CASH_NOT_EXEMPT: 'payment.error.CASH_NOT_EXEMPT',
  NOT_OFFERED: 'payment.error.NOT_OFFERED',
  REQUIRED: 'form.required',
  LENGTH: 'payment.error.reasonShort',
  TOO_LONG: 'form.tooLong',
};

export function serverFieldErrors<F extends string>(failure: ApiFailure, fields: readonly F[]): Partial<Record<F, string>> {
  const errors: Partial<Record<F, string>> = {};
  for (const { field, code } of failure.details) {
    const mine = fields.find((one) => one === field);
    if (mine) errors[mine] = FIELD_ERRORS[code] ?? 'form.invalid';
  }
  return errors;
}

/** A refusal about the settlement itself: it is said as a sentence, and the settlement is read again. */
const REFUSALS = ['OWN_SETTLEMENT', 'NOT_CONFIRMED', 'ALREADY_PAID', 'NOTHING_TO_PAY', 'ALREADY_REVERSED', 'OTHER_OPEN_CASE', 'EARLIER_MONTH_UNDECIDED', 'EARLIER_MONTH_NOT_PAID', 'EARLIER_MONTH_RUN_NOT_LOCKED'];
export function refusalOf(failure: ApiFailure): string | null {
  if (failure.details.some(({ field, code }) => field === 'payment_id' && code === 'NOT_FOUND')) return 'payment.refused.NO_SUCH_PAYMENT';
  const code = failure.details.find((detail) => REFUSALS.includes(detail.code))?.code;
  return code ? `payment.refused.${code}` : null;
}

/** What the settlement shows after an answer was lost. `same`: what is recorded is what was sent last. */
export type Seen = { kind: 'saved'; same: boolean } | { kind: 'notSaved' } | { kind: 'takenBack' };

const isSame = (row: SettlementPayment, sent: PaymentContent) =>
  row.paid_on === sent.paid_on && row.method === sent.method && row.reference === sent.reference && row.method_reason === sent.method_reason && row.payee_note === sent.payee_note;

/** `before`: how many payment records had been taken back when the form was opened. */
export function seePayment(now: Settlement, sent: PaymentContent, before: number): Seen {
  if (now.payment) return { kind: 'saved', same: isSame(now.payment, sent) };
  return { kind: (now.payment_reversals ?? []).length > before ? 'takenBack' : 'notSaved' };
}

export function seeReversal(now: Settlement, paymentId: string, reason: string): Seen {
  const mine = (now.payment_reversals ?? []).find((one) => one.payment.id === paymentId);
  return mine ? { kind: 'saved', same: mine.reason === reason } : { kind: 'notSaved' };
}

/** Where the payment of a settlement stands. `none`: a cancelled one, or one that is not approved yet. */
export function paymentState(s: Settlement): 'none' | 'paid' | 'unpaid' | 'nothing' {
  if (s.status !== 'CONFIRMED') return 'none';
  if (s.payment) return 'paid';
  return s.net_amount > 0 ? 'unpaid' : 'nothing';
}

/** Days past the last day to pay, while something is still to be paid. */
export function daysLate(s: Settlement, today: string): number {
  if (!s.due_by || s.payment || s.status === 'CANCELLED' || s.net_amount <= 0) return 0;
  return Math.max(0, daysBetween(s.due_by, today));
}
