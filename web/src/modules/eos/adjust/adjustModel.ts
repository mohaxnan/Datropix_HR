import type { ApiFailure } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import type { Settlement, SettlementEdit, SettlementEntry, SettlementRemark, SettlementRequestInput } from '../eosTypes';

// What HR does by hand to a draft settlement (T-0290 S-G): another award or leave amount, additions, deductions, remarks.

export const NOTE_MAX = 500;
export const BODY_MAX = 1000;
export const REASON_MIN = 10;
export const REASON_MAX = 500;
/** The most additions and deductions together, and the most remarks. */
export const MOST = 50;
const AMOUNT_MAX = 100_000_000_000;

/** The codes the server registered for the files of an addition or deduction, and of a remark. */
export const FILES_OF = { entry: 'eos_settlement_entry', remark: 'eos_settlement_remark' } as const;

export type Part = 'AWARD' | 'LEAVE';

export const entriesOf = (s: Settlement): readonly SettlementEntry[] => s.entries ?? [];
export const remarksOf = (s: Settlement): readonly SettlementRemark[] => s.remarks ?? [];

/** Characters as the server counts them. */
const length = (text: string) => [...text].length;
export const sarOf = (typed: string): number | null => readUnits(typed, { decimals: 2, digits: 10, money: true });

/** What is calculated, what is paid, and the edit in force. */
export function partOf(s: Settlement, part: Part): { calculated: number; paid: number; edit: SettlementEdit | null } {
  return part === 'AWARD'
    ? { calculated: s.award_calculated ?? s.award_amount, paid: s.award_amount, edit: s.award_edit ?? null }
    : { calculated: s.leave_calculated ?? s.leave_encashment, paid: s.leave_encashment, edit: s.leave_edit ?? null };
}

const moneyProblem = (typed: string, least: number): string | undefined => {
  if (!typed.trim()) return 'form.required';
  const amount = sarOf(typed);
  if (amount === null) return 'adjust.error.amount';
  return amount < least || amount > AMOUNT_MAX ? 'adjust.error.range' : undefined;
};

export interface AmountValues {
  /** Back to the calculated amount. */
  back: boolean;
  amount: string;
  reason: string;
  accept: boolean;
}
export type AmountErrors = Partial<Record<'amount' | 'reason' | 'accept', string>>;

/** By how much the typed amount is below the calculated one; 0 when it is not, or cannot be read. */
export function belowBy(values: AmountValues, calculated: number): number {
  const amount = values.back ? null : sarOf(values.amount);
  return amount === null ? 0 : Math.max(0, calculated - amount);
}

export function checkAmount(values: AmountValues, calculated: number, edited: boolean): { errors: AmountErrors; amount: number | null } {
  const errors: AmountErrors = {};
  const reason = length(values.reason.trim());
  const wrong = values.back ? undefined : moneyProblem(values.amount, 0);
  const amount = values.back || wrong ? null : sarOf(values.amount);
  if (wrong) errors.amount = wrong;
  else if (!values.back && amount === calculated && !edited) errors.amount = 'adjust.error.same';
  if (reason === 0) errors.reason = 'form.required';
  else if (reason < REASON_MIN || reason > REASON_MAX) errors.reason = 'adjust.error.reason';
  if (!errors.amount && belowBy(values, calculated) > 0 && !values.accept) errors.accept = 'adjust.error.accept';
  // The calculated amount typed by hand is the calculated amount again.
  return { errors, amount: amount === calculated ? null : amount };
}

/** The amount that was sent is the one in force. */
export function amountStands(now: Settlement, part: Part, sent: { amount: number | null; reason: string }): boolean {
  const { edit } = partOf(now, part);
  return sent.amount === null ? edit === null : edit !== null && edit.amount === sent.amount && edit.reason === sent.reason && !edit.outdated;
}

export type EntryWay = NonNullable<SettlementEntry['payment_way']>;
export const WAYS: readonly EntryWay[] = ['IN_RUN', 'OUTSIDE_RUN'];
/** By hand, outside the settlement: recorded here, and in no total of it. */
export const isOutside = (entry: Pick<SettlementEntry, 'payment_way'>): boolean => entry.payment_way === 'OUTSIDE_RUN';

export interface EntryValues {
  name: string;
  /** Of the offered name that was picked or typed in full. */
  code: string;
  amount: string;
  note: string;
  /** Of an addition; null: as its item says, and the form does not know how. */
  way?: EntryWay | null;
}
export type EntryErrors = Partial<Record<'code' | 'amount' | 'note', string>>;

export function checkEntry(values: EntryValues): { errors: EntryErrors; body: { code: string; amount: number; note: string | null; payment_way: EntryWay | null } | null } {
  const errors: EntryErrors = {};
  const note = values.note.trim();
  if (!values.code) errors.code = values.name.trim() ? 'adjust.error.pick' : 'form.required';
  const wrong = moneyProblem(values.amount, 1);
  if (wrong) errors.amount = wrong;
  if (length(note) > NOTE_MAX) errors.note = 'form.tooLong';
  const amount = sarOf(values.amount);
  return Object.keys(errors).length > 0 || amount === null ? { errors, body: null } : { errors, body: { code: values.code, amount, note: note || null, payment_way: values.way ?? null } };
}

export function bodyProblem(text: string): string | undefined {
  const count = length(text.trim());
  if (count === 0) return 'form.required';
  return count > BODY_MAX ? 'form.tooLong' : undefined;
}

/** What is there now and was not when the form was opened, with what was sent: the newest of them. */
export function added<T extends { id: string; created_at: string }>(now: readonly T[], before: readonly T[], isSent: (one: T) => boolean): T | null {
  const known = new Set(before.map(({ id }) => id));
  return now.filter((one) => !known.has(one.id) && isSent(one)).sort((a, b) => b.created_at.localeCompare(a.created_at))[0] ?? null;
}

export const isEntry = (kind: SettlementEntry['kind'], sent: { code: string; amount: number; note: string | null; payment_way?: EntryWay | null }) => (one: SettlementEntry) =>
  one.kind === kind && one.code === sent.code && one.amount === sent.amount && one.note === sent.note && (!sent.payment_way || one.payment_way === sent.payment_way);
export const isRemark = (body: string) => (one: SettlementRemark) => one.body === body;

// --- what the server refuses ------------------------------------------------------------------------

const FIELD_ERRORS: Record<string, string> = {
  NOT_FOUND: 'adjust.error.nameGone',
  NAME_STOPPED: 'adjust.error.nameGone',
  RESERVED_CODE: 'adjust.error.nameGone',
  OUT_OF_RANGE: 'adjust.error.range',
  TOO_LONG: 'form.tooLong',
};

export function fieldErrors<F extends string>({ details }: ApiFailure, fields: readonly F[]): Partial<Record<F, string>> {
  const errors: Partial<Record<F, string>> = {};
  for (const { field, code } of details) {
    const mine = fields.find((one) => one === field);
    if (!mine || REFUSALS.includes(code)) continue;
    if (field === 'reason') errors[mine] = 'adjust.error.reason';
    else if (code === 'BELOW_CALCULATED') errors[(fields.find((one) => one === 'accept') ?? mine) as F] = 'adjust.error.accept';
    else errors[mine] = FIELD_ERRORS[code] ?? 'form.invalid';
  }
  return errors;
}

/** Refusals about the settlement or the record itself: said as a sentence, and the settlement is read again. */
const REFUSALS: readonly string[] = ['FROM_REQUEST', 'OWN_SETTLEMENT', 'NOT_DRAFT', 'STALE_VERSION', 'AMOUNTS_CHANGED', 'NOTHING_TO_UNDO', 'KEY_REUSED', 'TOO_MANY', 'CANCELLED', 'ALREADY_PAID', 'NOT_OWED', 'CHANGED', 'ANSWERED_MEANWHILE', 'DAY_CHANGED', 'NOT_HERE', 'IN_REVIEW', 'NOT_TAKEN_BACK', 'PAYROLL_BUSY', 'NOT_IN_SETTLEMENT'];
export function refusalOf(failure: ApiFailure): string | null {
  const code = failure.details.find((detail) => REFUSALS.includes(detail.code))?.code ?? (failure.code === 'NOT_FOUND' ? 'GONE' : null);
  return code ? `adjust.refused.${code}` : null;
}

// --- approved trips and tickets that are paid nowhere (T-0290) ------------------------------------------

/** One of them, by the kind and the id it is taken with. */
export interface UnpaidRequest extends SettlementRequestInput {
  amount: number;
  /** Of a trip. */
  days?: { first: string; last: string };
  /** Of tickets. */
  year?: number;
}
export const unpaidOf = (s: Settlement): UnpaidRequest[] => [
  ...(s.unpaid_trips?.trips ?? []).map(({ trip_id, first_day: first, last_day: last, amount }) => ({ kind: 'BUSINESS_TRIP' as const, request_id: trip_id, amount, days: { first, last } })),
  ...(s.unpaid_tickets?.tickets ?? []).map(({ ticket_request_id, year, amount }) => ({ kind: 'FLIGHT_TICKET' as const, request_id: ticket_request_id, amount, year })),
];
/** The additions that pay these. */
export const entriesFor = (s: Settlement, asked: readonly SettlementRequestInput[]) => entriesOf(s).filter(({ request }) => asked.some((one) => one.request_id === request?.request_id));

const NOT_TAKEN = ['NOT_FOUND', 'NOT_APPROVED', 'PAID_OUTSIDE', 'NO_AMOUNT', 'AFTER_LAST_DAY', 'IN_PAYROLL', 'IN_SETTLEMENT', 'CHANGED'] as const;
/** Why one of them was not taken, by its id: keys of `adjust.requests.refused`. None of the others was either. */
export function notTaken({ details }: Pick<ApiFailure, 'details'>): Record<string, string> {
  const found = details.filter(({ field, code }) => field.startsWith('requests.') && NOT_TAKEN.some((known) => known === code));
  return Object.fromEntries(found.map(({ field, code }) => [field.slice('requests.'.length), `adjust.requests.refused.${code}`]));
}
