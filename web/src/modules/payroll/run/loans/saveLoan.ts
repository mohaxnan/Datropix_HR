import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import type { Loan } from '@/modules/loans/loanTypes';
import { loansApi } from '@/modules/loans/loansApi';
import { type LoanChange, applyChange, named, onNewRows, planOf, sameSchedule } from './loanPlan';

/**
 * Why the rest was not saved. `stale` = the schedule is another one now (somebody else changed it, or the server planned
 * something else than was shown); `unknown` = no answer came, and the loan does not show that this change was saved;
 * `gone` = the loan is not there any more, or not for this reader.
 */
export type StopReason = 'refused' | 'stale' | 'failed' | 'unknown' | 'gone';

export interface SaveResult {
  /** The loan as the server gave it last. */
  loan: Loan;
  /** What the server confirmed, in the order it was sent. */
  saved: LoanChange[];
  /** What is not saved, the change that stopped first; empty = everything is saved. */
  rest: LoanChange[];
  stop: { reason: StopReason; failure: ApiFailure } | null;
}

const wasStale = (failure: ApiFailure) => failure.details.some(({ field, code }) => field === 'schedule_version' && code === 'STALE');
/** An error in the words of our own server. Anything else, also a page of a gateway with a request id, does not know what the server did. */
export function isOurs(body: unknown): boolean {
  const error = (body as { error?: { code?: unknown; request_id?: unknown; details?: unknown } } | null | undefined)?.error;
  return typeof error?.code === 'string' && 'request_id' in error && Array.isArray(error.details);
}

/**
 * Saves the changes one after the other: the server takes one at a time, each on the version the one before gave. It stops at
 * the first that is not saved, and says exactly what was. A lost answer is looked up in the loan, never guessed.
 */
export async function saveChanges(client: ApiClient, from: Loan, changes: readonly LoanChange[], typed: string): Promise<SaveResult> {
  const result = await sendAll(client, from, changes, typed);
  // Named as the page shows them: what is saved in the stored schedule, the rest in the one that was asked for.
  const plan = planOf(from);
  const months = new Map(named(plan, changes).map(({ id, month }) => [id, month]));
  return { ...result, saved: named(plan, changes.slice(0, result.saved.length)), rest: result.rest.map((change) => ({ ...change, month: months.get(change.id) ?? change.month })) };
}

async function sendAll(client: ApiClient, from: Loan, changes: readonly LoanChange[], typed: string): Promise<SaveResult> {
  const reason = typed.trim() || null;
  let loan = from;
  let rest = [...changes];
  const saved: LoanChange[] = [];
  while (rest.length > 0) {
    const change = rest[0]!;
    const plan = planOf(loan);
    const expected = applyChange(plan, change);
    const seq = change.kind === 'undo' ? 0 : plan.open.find((row) => row.key === change.row)?.seq;
    if (seq == null) return { loan, saved, rest, stop: { reason: 'stale', failure: NOT_THERE } };
    const { outcome, answered, refused } = await send(client, loan, change, seq, reason);
    let next = outcome.ok ? outcome.data : null;
    if (!outcome.ok) {
      const { failure } = outcome;
      // Nothing refused it, so it may have been saved before the answer was lost, or before the server failed.
      const doubtful = !refused;
      const fresh = await callApi(() => loansApi.get(client, loan.id));
      if (!fresh.ok) {
        const reason: StopReason = doubtful ? 'unknown' : fresh.failure.code === 'NOT_FOUND' ? 'gone' : wasStale(failure) ? 'stale' : 'refused';
        return { loan, saved, rest, stop: { reason, failure } };
      }
      const moved = fresh.data.schedule_version !== loan.schedule_version;
      if (doubtful && fresh.data.schedule_version === loan.schedule_version + 1 && expected.ok && sameSchedule(planOf(fresh.data), expected.plan)) next = fresh.data;
      else {
        // Without an answer it may still be saved after this look, so an unchanged loan does not say that it was not.
        const why: StopReason = doubtful ? (moved || !answered ? 'unknown' : 'failed') : moved || wasStale(failure) ? 'stale' : 'refused';
        return { loan: fresh.data, saved, rest, stop: { reason: why, failure } };
      }
    }
    saved.push(change);
    loan = next!;
    rest = onNewRows(rest.slice(1), expected.ok ? expected.plan : plan, planOf(loan));
  }
  return { loan, saved, rest, stop: null };
}

const NOT_THERE: ApiFailure = { kind: 'error', code: 'CONFLICT', requestId: null, details: [{ field: 'schedule_version', code: 'STALE' }] };

/** `answered` = our own server spoke; `refused` = it said that nothing was saved: every 4xx of its own (q975-1). */
async function send(client: ApiClient, loan: Loan, change: LoanChange, installment_seq: number, reason: string | null): Promise<{ outcome: CallOutcome<Loan>; answered: boolean; refused: boolean }> {
  const { id, schedule_version } = loan;
  let answered = false;
  let refused = false;
  const outcome = await callApi(async () => {
    const result = await (change.kind === 'skip'
      ? loansApi.skipMonth(client, id, { installment_seq, schedule_version, reason })
      : change.kind === 'undo'
        ? loansApi.undoSkip(client, id, change.skipId, { schedule_version, reason })
        : loansApi.changeAmount(client, id, { installment_seq, amount: change.amount, schedule_version, reason }));
    answered = result.response.ok ? result.data !== undefined : isOurs(result.error);
    refused = answered && result.response.status >= 400 && result.response.status < 500;
    return result;
  });
  return { outcome, answered, refused };
}
