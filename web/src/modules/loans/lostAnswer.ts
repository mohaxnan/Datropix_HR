import type { ApiClient } from '@datropix/api-client';
import { callApi } from '@/lib/apiResult';
import { loansApi } from './loansApi';
import type { EarlySettlement, Loan, LoanInput, LoanSettlement, SettleInput } from './loanTypes';

// A save whose answer never came is looked up, never guessed: sent again it could be recorded twice (q1029-1).

/**
 * What the server shows after an answer was lost. `moved`: the schedule is another one now and does not say whose change it
 * was. `unknown`: it could not be read.
 */
export type Look<T> = { kind: 'saved'; data: T } | { kind: 'notSaved' } | { kind: 'moved' } | { kind: 'unknown' };
export type Doubt = Exclude<Look<unknown>['kind'], 'saved'>;

/** A change of the schedule: on the same version nothing was saved, and the server refuses a late one after the next. */
export async function lookAtSchedule(client: ApiClient, loan: Loan): Promise<Look<never>> {
  const now = await callApi(() => loansApi.get(client, loan.id));
  if (!now.ok) return { kind: 'unknown' };
  return { kind: now.data.schedule_version === loan.schedule_version ? 'notSaved' : 'moved' };
}

/** What was sent of an early payment; the amount also when all that is left was paid. */
export type SentPayment = Pick<SettleInput, 'paid_on' | 'method' | 'reference'> & { amount: number };

const isSame = (row: LoanSettlement, sent: SentPayment) => row.amount === sent.amount && row.paid_on === sent.paid_on && row.method === sent.method && (row.reference ?? null) === (sent.reference ?? null);

/**
 * An early payment that was not there when the dialog opened (`known`) and is as one of those sent. Without one nothing is
 * recorded: a later try carries the version of the schedule, so of two only one can be taken.
 */
export async function lookForPayment(client: ApiClient, loanId: string, known: ReadonlySet<string>, sent: readonly SentPayment[]): Promise<Look<EarlySettlement>> {
  const rows = await callApi(() => loansApi.settlements(client, loanId));
  if (!rows.ok) return { kind: 'unknown' };
  const mine = rows.data.items.find((row) => !known.has(row.id) && sent.some((one) => isSame(row, one)));
  if (!mine) return { kind: 'notSaved' };
  const now = await callApi(() => loansApi.get(client, loanId));
  if (!now.ok) return { kind: 'unknown' };
  return { kind: 'saved', data: { loan: now.data, payment_id: mine.id, settled_amount: mine.amount, left_in_payroll: now.data.in_payroll } };
}

/** The loans of somebody before a request is sent; null = not readable. */
export async function loansOf(client: ApiClient, employeeId: string | undefined): Promise<readonly Loan[] | null> {
  if (!employeeId) return null;
  const now = await callApi(() => loansApi.list(client, { employee_id: employeeId }));
  return now.ok ? now.data.items : null;
}

/** A request of one of these values that was not there before it was sent. */
export async function lookForRequest(client: ApiClient, employeeId: string | undefined, before: readonly Loan[] | null, sent: readonly LoanInput[]): Promise<Look<Loan>> {
  const now = before && (await loansOf(client, employeeId));
  if (!before || !now) return { kind: 'unknown' };
  const mine = now.find((loan) => !before.some(({ id }) => id === loan.id) && sent.some((body) => loan.principal === body.principal && loan.first_month === body.first_month && (!body.loan_type_id || loan.loan_type?.id === body.loan_type_id)));
  return mine ? { kind: 'saved', data: mine } : { kind: 'notSaved' };
}
