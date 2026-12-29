import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import type { PayrollRun } from '../../payrollTypes';
import { type Salary, type SalaryChange, type SalaryChangeInput, salaryApi } from './salaryApi';
import { paysWhatWasSent, refusalOf } from './salaryModel';

/** What was sent, for which nobody knows yet whether it was saved. */
export interface Lost {
  before: Salary;
  sent: SalaryChangeInput;
}

export type SaveResult =
  /** `change` null: the answer was lost, and his pay shows that it was saved. */
  | { kind: 'saved'; change: SalaryChange | null; now: Salary }
  /** The pay is another one than the form showed. */
  | { kind: 'stale'; failure: ApiFailure; now: Salary | null; /** After a try without an answer: it is not known that nothing was saved. */ afterLost: boolean }
  /** No answer. `now` = his pay without the change, so far; null = it could not be read either. */
  | { kind: 'unknown'; now: Salary | null }
  | { kind: 'refused'; failure: ApiFailure };

/** Nothing refused it, so it may have been saved before the answer was lost. */
const isDoubtful = ({ kind, code, details }: ApiFailure) => kind === 'error' && details.length === 0 && ['NETWORK', 'INTERNAL', 'SERVICE_UNAVAILABLE'].includes(code);
/** The server itself said that it failed: it saved nothing. A gateway or a broken connection cannot know that. */
const wasAnswered = ({ code, requestId }: ApiFailure) => code !== 'NETWORK' && requestId !== null;

/** Looks in his pay for a change whose answer was lost. */
export async function lookFor(client: ApiClient, employeeId: string, { before, sent }: Lost): Promise<SaveResult> {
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
  const outcome = await callApi(() => salaryApi.change(client, employeeId, sent));
  if (outcome.ok) return { kind: 'saved', change: outcome.data, now: outcome.data.salary };
  const { failure } = outcome;
  if (isDoubtful(failure)) {
    const seen = await lookFor(client, employeeId, { before, sent });
    return seen.kind === 'unknown' && seen.now && wasAnswered(failure) ? { kind: 'refused', failure } : seen;
  }
  if (!refusalOf(failure)?.reread) return { kind: 'refused', failure };
  const fresh = await callApi(() => salaryApi.on(client, employeeId, sent.effective_from));
  if (!fresh.ok) return { kind: 'stale', failure, now: null, afterLost: lost };
  // The version is gone because the earlier try was saved after all.
  if (lost && paysWhatWasSent(before, sent, fresh.data)) return { kind: 'saved', change: null, now: fresh.data };
  return { kind: 'stale', failure, now: fresh.data, afterLost: lost };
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
