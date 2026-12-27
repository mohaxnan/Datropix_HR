import type { ApiFailure } from '@/lib/apiResult';
import { isMonth } from '../paths';
import type { PayrollRun } from '../payrollTypes';

/**
 * Trial runs (T-0244 S9, server `backend/crates/payroll/src/trial.rs`): calculated and exported like any run, never
 * sent, skipped, locked or paid; deletable; only while the legal entity never had a locked run. The server's 409s are
 * the truth; the screen only hides what it already knows to be refused.
 */

/** The three refusals of a trial run, each with its own sentence (`payroll:trial.err.<code>`). */
export const TRIAL_REFUSALS = ['TRIAL_RUN', 'LIVE_RUN_LOCKED', 'TRIAL_RUN_EXISTS'] as const;
export type TrialRefusal = (typeof TRIAL_REFUSALS)[number];

/** Where the server puts each code: sending / skipping a trial run, a trial run after the first lock, a lock beside a trial run. */
const FIELD_OF: Record<TrialRefusal, string> = {
  TRIAL_RUN: 'status',
  LIVE_RUN_LOCKED: 'legal_entity_id',
  TRIAL_RUN_EXISTS: 'run',
};

export const isTrial = (run: Pick<PayrollRun, 'is_trial'>): boolean => run.is_trial === true;

/** Which trial rule refused the call; null: another failure (or none). */
export function trialRefusalOf(failure: ApiFailure | null | undefined): TrialRefusal | null {
  if (!failure || failure.code !== 'CONFLICT') return null;
  return TRIAL_REFUSALS.find((code) => failure.details.some((detail) => detail.code === code && detail.field === FIELD_OF[code])) ?? null;
}

/** The month of the trial run that keeps a lock from happening (detail `trial_month:<YYYY-MM>`); null when not said. */
export function trialMonthOf(failure: ApiFailure | null | undefined): string | null {
  const prefix = 'trial_month:';
  const month = failure?.details.find(({ field }) => field.startsWith(prefix))?.field.slice(prefix.length) ?? '';
  return isMonth(month) ? month : null;
}

/** A run of this legal entity was locked (now, or before a reopening): no trial run any more. */
export const wasLocked = (run: Pick<PayrollRun, 'status' | 'reopen_count'>): boolean =>
  run.status === 'LOCKED' || (run.reopen_count ?? 0) > 0;

/**
 * The legal entities known to pay for real: a locked run among the runs read so far, or a 409 LIVE_RUN_LOCKED this
 * session. Unknown entities are offered; the server answers for them.
 */
export function lockedEntities(runs: ReadonlyArray<Pick<PayrollRun, 'legal_entity_id' | 'status' | 'reopen_count'>>, refused: Iterable<string> = []): Set<string> {
  const locked = new Set(refused);
  for (const run of runs) if (wasLocked(run)) locked.add(run.legal_entity_id);
  return locked;
}
