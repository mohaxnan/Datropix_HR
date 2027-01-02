import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { loansApi } from './loansApi';
import type { EarlySettlement, Loan, LoanInput, LoanSettlement, SettleInput } from './loanTypes';

// A save whose answer never came is looked up, never guessed: sent again it could be recorded twice (q1029-1).

/**
 * What the server shows after an answer was lost. `moved`: the schedule is another one now and does not say whose change it
 * was. `unknown`: it could not be read.
 */
export type Look<T> = { kind: 'saved'; data: T } | { kind: 'notSaved' } | { kind: 'moved' } | { kind: 'unknown' };
/** `taken`: the server has what was sent first, and it is not among what can be read: nothing more is sent (KEY_REUSED). */
export type Doubt = Exclude<Look<unknown>['kind'], 'saved'> | 'taken';

/** What was sent first under this key is stored, and this was something else. */
export const isKeyReused = (failure: ApiFailure): boolean => failure.details.some(({ field, code }) => field === 'idempotency_key' && code === 'KEY_REUSED');

/** A change of the schedule: on the same version nothing was saved, and the server refuses a late one after the next. */
export async function lookAtSchedule(client: ApiClient, loan: Loan): Promise<Look<never>> {
  const now = await callApi(() => loansApi.get(client, loan.id));
  if (!now.ok) return { kind: 'unknown' };
  return { kind: now.data.schedule_version === loan.schedule_version ? 'notSaved' : 'moved' };
}

/** What was sent of an early payment; `amount: null` = all that was left. */
export type SentPayment = Pick<SettleInput, 'paid_on' | 'method' | 'reference' | 'amount' | 'effect' | 'schedule_version'>;

/**
 * An early payment whose answer is not known, kept above its dialog (q1029-1). `known`: the payments there were before it.
 * `version`: the schedule the next try goes with, null = the one on the page. `file`: it had a file, which nothing keeps.
 * `key` goes with every try until an answer comes, so the server records one payment; the next payment has its own.
 */
export interface PaymentAttempt {
  key: string;
  known: readonly string[];
  sent: readonly SentPayment[];
  version: number | null;
  file: boolean;
}

/** The server works out "all that is left", so any amount may be the answer to it. */
const isSame = (row: LoanSettlement, sent: SentPayment) => (sent.amount === null || row.amount === sent.amount) && row.paid_on === sent.paid_on && row.method === sent.method && (row.reference ?? null) === (sent.reference ?? null);

/**
 * An early payment that was not there before (`known`) and is as one of those sent. The loan is read first: when the payment
 * is not there then, the next try goes with the version of that reading, so a payment that arrives late makes the server
 * refuse it (q1029-8). `attempt` = it as it is after this.
 */
export async function lookForPayment(client: ApiClient, loanId: string, attempt: PaymentAttempt): Promise<{ seen: Look<EarlySettlement>; attempt: PaymentAttempt }> {
  const unknown = { seen: { kind: 'unknown' }, attempt } as const;
  const first = await callApi(() => loansApi.get(client, loanId));
  if (!first.ok) return unknown;
  const rows = await callApi(() => loansApi.settlements(client, loanId));
  if (!rows.ok) return unknown;
  const mine = rows.data.items.find((row) => !attempt.known.includes(row.id) && attempt.sent.some((one) => isSame(row, one)));
  const version = first.data.schedule_version;
  // What was sent for another version can no longer be taken.
  if (!mine) return { seen: { kind: 'notSaved' }, attempt: { ...attempt, version, sent: attempt.sent.filter((one) => one.schedule_version === version) } };
  const now = await callApi(() => loansApi.get(client, loanId));
  if (!now.ok) return unknown;
  return { seen: { kind: 'saved', data: { loan: now.data, payment_id: mine.id, settled_amount: mine.amount, left_in_payroll: now.data.in_payroll } }, attempt };
}

/** What tells a request from another; its words are not kept. */
export type SentRequest = Pick<LoanInput, 'principal' | 'first_month' | 'loan_type_id' | 'installment_count' | 'monthly_amount'>;

/** Requests for somebody whose answer is not known. `before`: his loans until then, null = the reader may not see them. `key`: as of a payment. */
export interface RequestAttempt {
  key: string;
  before: readonly string[] | null;
  sent: readonly SentRequest[];
}

/** `cannotRead`: the reader may file for him and not see his loans, so nothing can be checked. */
export type RequestDoubt = Doubt | 'cannotRead';

/** The loans of somebody; `loans: null` = the reader may not see them. */
export async function loansOf(client: ApiClient, employeeId: string | undefined): Promise<{ ok: true; loans: readonly Loan[] | null } | { ok: false; failure: ApiFailure }> {
  if (!employeeId) return { ok: true, loans: null };
  const now = await callApi(() => loansApi.list(client, { employee_id: employeeId }));
  if (now.ok) return { ok: true, loans: now.data.items };
  return now.failure.kind === 'denied' ? { ok: true, loans: null } : now;
}

/** A request of one of these values that was not there before it was sent. */
export async function lookForRequest(client: ApiClient, employeeId: string | undefined, { before, sent }: Pick<RequestAttempt, 'before' | 'sent'>): Promise<Look<Loan> | { kind: 'cannotRead' }> {
  if (!before) return { kind: 'cannotRead' };
  const now = await loansOf(client, employeeId);
  if (!now.ok) return { kind: 'unknown' };
  if (!now.loans) return { kind: 'cannotRead' };
  const mine = now.loans.find((loan) => !before.includes(loan.id) && sent.some((body) => loan.principal === body.principal && loan.first_month === body.first_month && (!body.loan_type_id || loan.loan_type?.id === body.loan_type_id)));
  return mine ? { kind: 'saved', data: mine } : { kind: 'notSaved' };
}
