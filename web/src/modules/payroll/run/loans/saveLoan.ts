import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, type CallOutcome, callApi } from '@/lib/apiResult';
import type { Loan } from '@/modules/loans/loanTypes';
import { loansApi } from '@/modules/loans/loansApi';
import { type LoanChange, applyChange, onNewRows, planOf, sameSchedule } from './loanPlan';

/**
 * Why the rest was not saved. `stale` = the schedule is another one now (somebody else changed it, or the server planned
 * something else than was shown); `unknown` = no answer came, and the loan does not show that this change was saved.
 */
export type StopReason = 'refused' | 'stale' | 'failed' | 'unknown';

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
/** Nothing refused it, so it may have been saved before the answer was lost. */
const isDoubtful = (failure: ApiFailure) => failure.kind === 'error' && failure.details.length === 0;
/** The server itself said that it failed: it saved nothing. A gateway or a broken connection cannot know that. */
const wasAnswered = (failure: ApiFailure) => failure.code !== 'NETWORK' && failure.requestId !== null;

/**
 * Saves the changes one after the other: the server takes one at a time, each on the version the one before gave. It stops at
 * the first that is not saved, and says exactly what was. A lost answer is looked up in the loan, never guessed.
 */
export async function saveChanges(client: ApiClient, from: Loan, changes: readonly LoanChange[], typed: string): Promise<SaveResult> {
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
    const outcome = await send(client, loan, change, seq, reason);
    let next = outcome.ok ? outcome.data : null;
    if (!outcome.ok) {
      const { failure } = outcome;
      const doubtful = isDoubtful(failure);
      const fresh = await callApi(() => loansApi.get(client, loan.id));
      if (!fresh.ok) return { loan, saved, rest, stop: { reason: doubtful ? 'unknown' : wasStale(failure) ? 'stale' : 'refused', failure } };
      const moved = fresh.data.schedule_version !== loan.schedule_version;
      if (doubtful && fresh.data.schedule_version === loan.schedule_version + 1 && expected.ok && sameSchedule(planOf(fresh.data), expected.plan)) next = fresh.data;
      else {
        // Without an answer it may still be saved after this look, so an unchanged loan does not say that it was not.
        const why: StopReason = doubtful ? (moved || !wasAnswered(failure) ? 'unknown' : 'failed') : moved || wasStale(failure) ? 'stale' : 'refused';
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

function send(client: ApiClient, loan: Loan, change: LoanChange, installment_seq: number, reason: string | null): Promise<CallOutcome<Loan>> {
  const { id, schedule_version } = loan;
  if (change.kind === 'skip') return callApi(() => loansApi.skipMonth(client, id, { installment_seq, schedule_version, reason }));
  if (change.kind === 'undo') return callApi(() => loansApi.undoSkip(client, id, change.skipId, { schedule_version, reason }));
  return callApi(() => loansApi.changeAmount(client, id, { installment_seq, amount: change.amount, schedule_version, reason }));
}
