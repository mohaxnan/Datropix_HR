import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { loansApi } from './loansApi';
import type { EarlySettlement, Loan, LoanForgiving, LoanInput, LoanSettlement, SettleInput } from './loanTypes';

// A save whose answer never came is looked up, never guessed: sent again it could be recorded twice (q1029-1).

/**
 * What the server shows after an answer was lost. `moved`: the schedule is another one now and does not say whose change it
 * was. `unknown`: it could not be read. `changed`: what is saved is not what was sent or stands in the form last.
 */
export type Look<T> = { kind: 'saved'; data: T; changed?: boolean; /** Not even the same payment: a file that was chosen later is not its file. */ other?: boolean } | { kind: 'notSaved' } | { kind: 'moved' } | { kind: 'unknown' };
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

export type ShownPayment = Omit<SentPayment, 'schedule_version'> & { note?: string | null };

/** The server works out "all that is left", so any amount may be the answer to it. */
const isSame = (row: LoanSettlement, sent: Omit<SentPayment, 'schedule_version'>) => (sent.amount === null || row.amount === sent.amount) && row.paid_on === sent.paid_on && row.method === sent.method && (row.reference ?? null) === (sent.reference ?? null);

/**
 * An early payment that was not there before (`known`) and is as one of those sent. The loan is read first: when the payment
 * is not there then, the next try goes with the version of that reading, so a payment that arrives late makes the server
 * refuse it (q1029-8). `attempt` = it as it is after this. `shown` = what stands in the form now, null = nothing that could be sent;
 * its `note` is left out when the note that was sent is not known any more.
 */
export async function lookForPayment(client: ApiClient, loanId: string, attempt: PaymentAttempt, shown: ShownPayment | null): Promise<{ seen: Look<EarlySettlement>; attempt: PaymentAttempt }> {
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
  const other = !shown || !isSame(mine, shown);
  // The server keeps no effect for a payment of everything that was open.
  const changed = other || (mine.effect !== null && mine.effect !== shown.effect) || (shown.note !== undefined && shown.note !== mine.note);
  return { seen: { kind: 'saved', data: { loan: now.data, payment_id: mine.id, settled_amount: mine.amount, left_in_payroll: now.data.in_payroll }, changed, other }, attempt };
}

/** A forgiving whose answer is not known. `before`: what was forgiven of the loan until then. `held`: the installments runs held then. `sent`: the schedule each try was for. `key`: as of a payment. */
export interface ForgiveAttempt {
  key: string;
  before: number;
  held: readonly number[];
  sent: readonly number[];
}

/** More is forgiven than before: whoever did it, nothing more is to be sent. `reason` = what stands in the form now: when it is not the recorded one, that is said (q1050-1). */
export async function lookForForgiving(client: ApiClient, loanId: string, attempt: ForgiveAttempt, reason: string): Promise<{ seen: Look<LoanForgiving>; attempt: ForgiveAttempt }> {
  const now = await callApi(() => loansApi.get(client, loanId));
  if (!now.ok) return { seen: { kind: 'unknown' }, attempt };
  const loan = now.data;
  const more = (loan.forgiven ?? 0) - attempt.before;
  if (more > 0) {
    const history = reason ? await callApi(() => loansApi.timeline(client, loanId)) : null;
    if (history && !history.ok) return { seen: { kind: 'unknown' }, attempt };
    const recorded = history?.data.items.filter(({ kind }) => kind === 'FORGIVEN').at(-1)?.reason;
    return { seen: { kind: 'saved', data: { forgiven_amount: more, left_in_payroll: loan.in_payroll, loan }, changed: reason !== '' && recorded !== reason }, attempt };
  }
  return { seen: { kind: 'notSaved' }, attempt: { ...attempt, sent: attempt.sent.filter((version) => version === loan.schedule_version) } };
}

/** What tells a request from another; its words are not kept. */
export type SentRequest = Pick<LoanInput, 'principal' | 'first_month' | 'loan_type_id' | 'installment_count' | 'monthly_amount'>;

/** Requests for somebody whose answer is not known. `before`: his loans until then, null = the reader may not see them. `key`: as of a payment. */
export interface RequestAttempt {
  key: string;
  before: readonly string[] | null;
  sent: readonly SentRequest[];
}

/** `cannotRead`: the reader may file for him and not see his loans, so nothing can be checked. `takenUnseen`: `taken`, for such a reader. */
export type RequestDoubt = Doubt | 'cannotRead' | 'takenUnseen';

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
