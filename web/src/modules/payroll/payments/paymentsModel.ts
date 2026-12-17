import type { Schemas } from '@datropix/api-client';
import { instantToCivilDate } from '@datropix/date-utils';
import type { PayslipCorrection } from '../payrollTypes';

// Who was paid from a locked run (T-0150 slice 1, specs/ux/16). The system records payments; it sends none.

export type RunPayments = Schemas['RunPayments'];
export type RunPaymentItem = Schemas['RunPaymentItem'];
export type RunPaymentSummary = Schemas['RunPaymentSummary'];
export type SalaryPayment = Schemas['SalaryPayment'];
export type SalaryPaymentHistory = Schemas['SalaryPaymentHistory'];
export type SalaryPaymentInput = Schemas['SalaryPaymentInput'];
export type SalaryPaymentUndoInput = Schemas['SalaryPaymentUndoInput'];
export type SalaryReceiptInput = Schemas['SalaryReceiptInput'];
export type PayoutMethod = Schemas['PayoutMethod'];
type Details = ReadonlyArray<{ field: string; code: string }>;

/** Until the server says what it offers (`methods`): a salary goes through a bank (T-0229). Old records keep cash and cheque. */
export const BANK_ONLY: readonly PayoutMethod[] = ['BANK_TRANSFER'];
/** One save takes this many people (contract `SalaryPaymentInput.payslips`). */
export const MAX_PAYMENTS = 500;
const REFERENCE_MAX = 60;
const TEXT_MAX = 300;
const REASON_MIN = 10;

// --- the list ---------------------------------------------------------------------------------------

/** Who says that nothing arrived stands first: HR must act (spec 16 §9.2). */
export const PAY_TABS = ['denied', 'due', 'paid', 'none', 'all'] as const;
export type PayTab = (typeof PAY_TABS)[number];
/** Every status stands in one tab, so that a tab is always the same people as its sum. */
const TAB_OF: Record<RunPaymentItem['status'], Exclude<PayTab, 'all'>> = {
  DUE: 'due',
  HANDED_OVER: 'paid',
  RECEIVED: 'paid',
  NOT_RECEIVED: 'denied',
  NOTHING_TO_PAY: 'none',
};

/** `?tab=paid`; whoever comes without one sees who is still due. */
export function readTab(search: string): PayTab {
  const asked = new URLSearchParams(search).get('tab');
  return PAY_TABS.find((tab) => tab === asked) ?? 'due';
}

export const inTab = (item: RunPaymentItem, tab: PayTab) => tab === 'all' || TAB_OF[item.status] === tab;
export const may = (item: RunPaymentItem, action: RunPaymentItem['allowed_actions'][number]) => item.allowed_actions.includes(action);
export const sumOf = (items: readonly RunPaymentItem[]) => items.reduce((sum, item) => sum + item.amount, 0);

/** The list with the rows an answer brought, and the sums that came with them. */
export function withChanged(list: RunPayments, answer: RunPayments): RunPayments {
  const changed = new Map(answer.items.map((item) => [item.payslip_id, item]));
  return { ...list, summary: answer.summary, items: list.items.map((item) => changed.get(item.payslip_id) ?? item) };
}

/** The first day a signed sheet can have for all of them: not before the payment, and not before somebody said that nothing arrived. */
export function earliestSheet(items: readonly RunPaymentItem[]): string | null {
  const days = items.flatMap(({ status, payment, receipt }) => [
    ...(payment ? [payment.paid_on] : []),
    ...(status === 'NOT_RECEIVED' && receipt ? [instantToCivilDate(receipt.at)] : []),
  ]);
  return days.sort().at(-1) ?? null;
}

export function receiptProblem(signedOn: string, items: readonly RunPaymentItem[], today: string): string | undefined {
  if (!signedOn) return 'form.required';
  if (signedOn > today) return 'payments.error.SHEET_FUTURE';
  const earliest = earliestSheet(items);
  return earliest && signedOn < earliest ? 'payments.error.SHEET_EARLY' : undefined;
}

/** What open corrections of this run still take from a person, by employee id (spec 16 §6.2); `gone` = no coming run will. */
export function owedBack(runId: string, corrections: readonly PayslipCorrection[]): Map<string, { amount: number; gone: boolean }> {
  const net = new Map<string, { amount: number; gone: boolean }>();
  for (const one of corrections) {
    if (one.run_id !== runId) continue;
    const owed = Math.sign(one.figures.net_difference) * one.still_owed;
    net.set(one.employee.id, { amount: (net.get(one.employee.id)?.amount ?? 0) + owed, gone: one.waits_for === 'FINAL_SETTLEMENT' });
  }
  return new Map([...net].flatMap(([id, { amount, gone }]) => (amount < 0 ? [[id, { amount: -amount, gone }] as const] : [])));
}

const targets = (items: readonly RunPaymentItem[]) => items.map(({ payslip_id, version }) => ({ payslip_id, expected_version: version }));

// --- a refusal --------------------------------------------------------------------------------------

/** Who was refused, by payslip: `payslips[n]` is a place in the list that was sent. */
export function refusedPeople(details: Details, sent: readonly RunPaymentItem[]): Map<string, string> {
  return new Map(
    details.flatMap(({ field, code }) => {
      const place = /^payslips\[(\d+)\]$/.exec(field);
      const item = place ? sent[Number(place[1])] : undefined;
      return item ? [[item.payslip_id, code] as const] : [];
    }),
  );
}

/** What refuses the whole save; the key of its sentence. */
export function wholeRefusal(details: Details): string | null {
  const known = ['RUN_NOT_LOCKED', 'NOT_TRACKED', 'KEY_REUSED', 'TOO_MANY'];
  const found = details.map(({ code }) => code).find((code) => known.includes(code));
  if (found) return `payments.refused.${found}`;
  // The database was faster than the check: somebody was paid meanwhile, and it can't say who.
  return details.some(({ field, code }) => field === 'payslips' && code === 'ALREADY_PAID') ? 'payments.refused.someone' : null;
}

// --- the forms --------------------------------------------------------------------------------------

export interface PayValues {
  paid_on: string;
  method: PayoutMethod;
  reference: string;
  method_reason: string;
  note: string;
}
export type PayErrors = Partial<Record<keyof PayValues, string>>;

/** Characters as the server counts them. */
const lengthOf = (text: string) => [...text].length;

/** The reason of an undo, or why it was not paid through a bank. */
export function reasonProblem(text: string): string | undefined {
  const length = lengthOf(text.trim());
  return length < REASON_MIN ? 'payments.error.reasonShort' : length > TEXT_MAX ? 'form.tooLong' : undefined;
}

export function payBody(
  values: PayValues,
  { items, today, periodStart, key }: { items: readonly RunPaymentItem[]; today: string; periodStart: string; key: string },
): { errors: PayErrors; body?: SalaryPaymentInput } {
  const errors: PayErrors = {};
  const reference = values.reference.trim();
  const note = values.note.trim();
  const bank = values.method === 'BANK_TRANSFER';
  if (!values.paid_on) errors.paid_on = 'form.required';
  else if (values.paid_on > today) errors.paid_on = 'payments.error.FUTURE_DATE';
  else if (values.paid_on < periodStart) errors.paid_on = 'payments.error.DATE_BEFORE_MONTH';
  if (!reference && values.method !== 'CASH') errors.reference = 'payments.error.REFERENCE_REQUIRED';
  else if (lengthOf(reference) > REFERENCE_MAX) errors.reference = 'form.tooLong';
  const reason = bank ? undefined : values.method_reason.trim() ? reasonProblem(values.method_reason) : 'payments.error.METHOD_REASON_REQUIRED';
  if (reason) errors.method_reason = reason;
  if (lengthOf(note) > TEXT_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors };
  return {
    errors,
    body: {
      payslips: targets(items),
      paid_on: values.paid_on,
      method: values.method,
      reference: reference || null,
      // A field that is hidden now is never sent.
      method_reason: bank ? null : values.method_reason.trim(),
      note: note || null,
      idempotency_key: key,
    },
  };
}

export const undoBody = (items: readonly RunPaymentItem[], reason: string, key: string): SalaryPaymentUndoInput => ({
  payslips: targets(items),
  reason: reason.trim(),
  idempotency_key: key,
});

export const receiptBody = (items: readonly RunPaymentItem[], signedOn: string, key: string): SalaryReceiptInput => ({
  payslips: targets(items),
  received_on: signedOn,
  idempotency_key: key,
});

/** What the server says about a field of the form. */
export function payServerErrors(details: Details): PayErrors {
  const fields: ReadonlyArray<keyof PayValues> = ['paid_on', 'method', 'reference', 'method_reason', 'note'];
  return Object.fromEntries(
    details.flatMap(({ field, code }) => {
      const name = fields.find((one) => one === field);
      if (!name) return [];
      if (code === 'TOO_LONG') return [[name, 'form.tooLong']];
      if (code === 'LENGTH') return [[name, 'payments.error.reasonShort']];
      const own = ['FUTURE_DATE', 'DATE_BEFORE_MONTH', 'REFERENCE_REQUIRED', 'METHOD_REASON_REQUIRED', 'CASH_NOT_EXEMPT', 'NOT_OFFERED'].includes(code);
      return [[name, own ? `payments.error.${code}` : 'form.invalid']];
    }),
  );
}
