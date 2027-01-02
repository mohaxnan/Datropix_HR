import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import type { PayrollRun } from '../../payrollTypes';
import { isOurs } from '../loans/saveLoan';
import { figuresChanged } from './pastModel';
import { type Salary, type SalaryChange, type SalaryChangeInput, type SalaryPreview, salaryApi } from './salaryApi';
import { type Reach, type Terms, paysWhatWasSent, refusalOf } from './salaryModel';

/** What was sent, for which nobody knows yet whether it was saved. */
export interface Lost {
  before: Salary;
  sent: SalaryChangeInput;
  /** The run the form was opened from pays something of it. */
  counts: Reach;
  /** What was shown of the closed months, for a date in one of them. */
  shown: SalaryPreview | null;
}

export type SaveResult =
  /** `change` null: the answer was lost, and his pay shows that it was saved. */
  | { kind: 'saved'; change: SalaryChange | null; now: Salary }
  /** The pay is another one than the form showed. */
  | { kind: 'stale'; failure: ApiFailure; now: Salary | null; /** After a try without an answer: it is not known that nothing was saved. */ afterLost: boolean }
  /** No answer. `now` = his pay without the change, so far; null = it could not be read either. */
  | { kind: 'unknown'; now: Salary | null }
  /** The closed months owe something else now than what was shown: nothing was saved. */
  | { kind: 'changed' }
  | { kind: 'refused'; failure: ApiFailure };

/** Our server failed on its own: nothing refused it, so his pay is looked at. */
const hasFailed = ({ kind, code, details }: ApiFailure) => kind === 'error' && details.length === 0 && ['INTERNAL', 'SERVICE_UNAVAILABLE'].includes(code);

/** Looks in his pay for a change whose answer was lost. */
export async function lookFor(client: ApiClient, employeeId: string, { before, sent }: Pick<Lost, 'before' | 'sent'>): Promise<Settled> {
  const fresh = await callApi(() => salaryApi.on(client, employeeId, sent.effective_from));
  if (!fresh.ok) return { kind: 'unknown', now: null };
  if (paysWhatWasSent(before, sent, fresh.data)) return { kind: 'saved', change: null, now: fresh.data };
  if (fresh.data.version !== before.version) return { kind: 'stale', failure: NOT_THE_SAME, now: fresh.data, afterLost: true };
  return { kind: 'unknown', now: fresh.data };
}

/**
 * Saves the change. It is recorded once however often it is sent: every try carries the version of the pay it was typed over,
 * and that version is gone with the first one that was saved. `lost` = an earlier try whose answer never came.
 */
export async function saveSalary(client: ApiClient, employeeId: string, before: Salary, sent: SalaryChangeInput, lost: boolean): Promise<SaveResult> {
  /** By our own server; a gateway, also one with a request id, does not know what the server did. */
  let answered = false;
  const outcome = await callApi(async () => {
    const result = await salaryApi.change(client, employeeId, sent);
    answered = isOurs(result.error);
    return result;
  });
  if (outcome.ok) return { kind: 'saved', change: outcome.data, now: outcome.data.salary };
  const { failure } = outcome;
  if (!answered || hasFailed(failure)) {
    const seen = await lookFor(client, employeeId, { before, sent });
    return seen.kind === 'unknown' && seen.now && answered ? { kind: 'refused', failure } : seen;
  }
  if (figuresChanged(failure)) return { kind: 'changed' };
  if (!refusalOf(failure)?.reread) return { kind: 'refused', failure };
  const fresh = await callApi(() => salaryApi.on(client, employeeId, sent.effective_from));
  if (!fresh.ok) return { kind: 'stale', failure, now: null, afterLost: lost };
  // The version is gone because the earlier try was saved after all.
  if (lost && paysWhatWasSent(before, sent, fresh.data)) return { kind: 'saved', change: null, now: fresh.data };
  return { kind: 'stale', failure, now: fresh.data, afterLost: lost };
}

/** Anything but other figures for the closed months: those are shown before anything else is said. */
export type Settled = Exclude<SaveResult, { kind: 'changed' }>;

export type PreviewResult = { kind: 'shown'; preview: SalaryPreview } | { kind: 'stale'; failure: ApiFailure; now: Salary | null; afterLost: false } | { kind: 'refused'; failure: ApiFailure };

/** What the change would owe for closed months. It stores nothing, so a lost answer is only asked for again. */
export async function previewSalary(client: ApiClient, employeeId: string, input: SalaryChangeInput): Promise<PreviewResult> {
  const outcome = await callApi(() => salaryApi.preview(client, employeeId, input));
  if (outcome.ok) return { kind: 'shown', preview: outcome.data };
  const { failure } = outcome;
  if (!refusalOf(failure)?.reread) return { kind: 'refused', failure };
  const fresh = await callApi(() => salaryApi.on(client, employeeId, input.effective_from));
  return { kind: 'stale', failure, now: fresh.ok ? fresh.data : null, afterLost: false };
}

const NOT_THE_SAME: ApiFailure = { kind: 'error', code: 'CONFLICT', requestId: null, details: [{ field: 'expected_version', code: 'STALE_VERSION' }] };

/**
 * The date the form starts with, and his pay on it: the first day of the run's month; when he started later, or a month after it
 * is closed already, the first day a change may start.
 */
export async function readFirst(client: ApiClient, employeeId: string, run: Pick<PayrollRun, 'period_start' | 'period_end'>): Promise<{ day: string; outcome: CallOutcome<Salary> }> {
  const read = (day: string) => callApi(() => salaryApi.on(client, employeeId, day));
  const start = { day: run.period_start, outcome: await read(run.period_start) };
  let found = start.outcome;
  if (!found.ok && found.failure.details.some(({ field }) => field === 'effective_from')) found = await read(run.period_end);
  if (!found.ok || found.data.earliest_change <= run.period_start) return start;
  const day = found.data.earliest_change;
  return { day, outcome: day === found.data.on ? found : await read(day) };
}

/** Null = not known: then nothing is said about the months. */
export async function readTerms(client: ApiClient, employeeId: string): Promise<Terms | null> {
  const [employee, contracts] = await Promise.all([callApi(() => salaryApi.employee(client, employeeId)), callApi(() => salaryApi.contracts(client, employeeId))]);
  return employee.ok && contracts.ok ? { lastDay: employee.data.end_date ?? null, hired: employee.data.hire_date, contracts: contracts.data.items } : null;
}
