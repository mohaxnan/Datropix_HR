import type { ApiFailure } from '@/lib/apiResult';
import type { PayrollRun, PayrollSkipItem } from '../payrollTypes';
import { reasonLength } from '../reopen/reopenModel';

/**
 * Skipping a payroll month (T-0244 S5), as the server rules it (`backend/crates/payroll/src/month_order.rs`, contract
 * `skipPayrollRun` / `unskipPayrollRun` / `createPayrollRun`). Pure: no React, no client.
 */

/** The reason, counted by the server in characters after trimming. */
export const SKIP_REASON = { min: 10, max: 300 } as const;

/** A refusal message that takes the focus when it replaces the form: the submit button it had is gone (WCAG 2.4.3). */
export const refusalClasses =
  'rounded-card outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background';

/** Why the server refuses the skip, or why the dialog cannot go on. */
export type SkipRefusal = 'hasEntries' | 'wasSent' | 'notOpen' | 'laterRun' | 'trialRun' | 'gone' | 'denied';

/** Why the server refuses to take the skip back. */
export type UnskipRefusal = 'notSkipped' | 'laterRun' | 'gone' | 'denied';

/** The skip is offered where the server may take it: open and never sent (the entries and later runs it checks itself). */
export const maySkip = (run: Pick<PayrollRun, 'status' | 'reviewed_at' | 'approval_request_id'>): boolean =>
  (run.status === 'DRAFT' || run.status === 'CALCULATED') && run.reviewed_at === null && run.approval_request_id === null;

/** null when the server would take it; else the i18n key of the problem. */
export function skipReasonProblem(text: string): 'required' | 'short' | 'long' | null {
  const length = reasonLength(text);
  if (length === 0) return 'required';
  if (length < SKIP_REASON.min) return 'short';
  return length > SKIP_REASON.max ? 'long' : null;
}

/** 400 `reason` LENGTH: shown under the field. */
export const skipReasonRefused = (failure: ApiFailure | null): boolean =>
  !!failure && failure.code === 'VALIDATION_FAILED' && failure.details.some(({ field }) => field === 'reason');

const has = (failure: ApiFailure, field: string, code: string) =>
  failure.details.some((detail) => detail.field === field && detail.code === code);

/** What the refusal of a skip means for the person; null = another failure (shown as it is). */
export function skipRefusal(failure: ApiFailure | null): SkipRefusal | null {
  if (!failure) return null;
  if (failure.code === 'NOT_FOUND') return 'gone';
  if (failure.kind === 'denied') return 'denied';
  // A trial run is never skipped (T-0244 S9); the field may be any.
  if (failure.details.some(({ code }) => code === 'TRIAL_RUN')) return 'trialRun';
  if (has(failure, 'run', 'HAS_ENTRIES')) return 'hasEntries';
  if (has(failure, 'status', 'WAS_SENT')) return 'wasSent';
  if (has(failure, 'status', 'RUN_NOT_OPEN')) return 'notOpen';
  return has(failure, 'month', 'LATER_RUN_EXISTS') ? 'laterRun' : null;
}

/** What the refusal of an unskip means; null = another failure. */
export function unskipRefusal(failure: ApiFailure | null): UnskipRefusal | null {
  if (!failure) return null;
  if (failure.code === 'NOT_FOUND') return 'gone';
  if (failure.kind === 'denied') return 'denied';
  if (has(failure, 'status', 'NOT_SKIPPED')) return 'notSkipped';
  return has(failure, 'month', 'LATER_RUN_EXISTS') ? 'laterRun' : null;
}

/**
 * A new run out of month order (409 `month`): EARLIER_THAN_LATEST names the latest month (`latest_month:<YYYY-MM>`),
 * PREVIOUS_UNCLOSED the oldest month that is neither locked nor skipped (`previous_month:<YYYY-MM>`); the code of that
 * detail is the run's status. null = another failure.
 */
export function monthOrderRefusal(
  failure: ApiFailure | null,
): { kind: 'earlier' | 'previous'; month: string | null; status: string | null } | null {
  if (!failure) return null;
  const kind = has(failure, 'month', 'EARLIER_THAN_LATEST') ? 'earlier' : has(failure, 'month', 'PREVIOUS_UNCLOSED') ? 'previous' : null;
  if (!kind) return null;
  const prefix = kind === 'earlier' ? 'latest_month:' : 'previous_month:';
  const detail = failure.details.find(({ field }) => field.startsWith(prefix));
  const month = detail ? detail.field.slice(prefix.length) : null;
  return { kind, month: month && /^\d{4}-\d{2}$/.test(month) ? month : null, status: detail?.code ?? null };
}

// --- T-0244 S5 safeguards (0105): paid outside, and what the skip gives back -----------------------------------------

/**
 * 409 `wages_paid_outside` WAGES_DUE_CONFIRM: people have a wage due in the month, so the skip needs the confirmation that
 * the wages were paid outside this system. `count` from the detail `wages_due_count:<n>` (null when it is missing).
 */
export function wagesDueAsked(failure: ApiFailure | null): { count: number | null } | null {
  if (!failure || !has(failure, 'wages_paid_outside', 'WAGES_DUE_CONFIRM')) return null;
  const detail = failure.details.find(({ field }) => field.startsWith('wages_due_count:'));
  const count = detail ? Number(detail.field.slice('wages_due_count:'.length)) : NaN;
  return { count: Number.isInteger(count) && count >= 0 ? count : null };
}

/** How one item stands, for its sentence. */
export type SkipItemState = 'settled' | 'settledLoan' | 'cancelled' | 'attendance' | 'loan' | 'waiting';

export function skipItemState(item: Pick<PayrollSkipItem, 'kind' | 'outcome'>): SkipItemState {
  if (item.outcome === 'SETTLED_OUTSIDE') return item.kind === 'LOAN_INSTALLMENT' ? 'settledLoan' : 'settled';
  if (item.outcome === 'CANCELLED') return 'cancelled';
  if (item.kind === 'ATTENDANCE_DIFFERENCE') return 'attendance';
  return item.kind === 'LOAN_INSTALLMENT' ? 'loan' : 'waiting';
}

/** Why the server refuses to close an item; `month` = the run that holds it (IN_RUN) or a later installment of the loan. */
export type CloseRefusal =
  | 'notWaiting'
  | 'installmentDeducted'
  | 'installmentSettled'
  | 'installmentChanged'
  | 'installmentForgiven'
  | 'loanReplanned'
  | 'loanNotActive'
  | 'skipUndone'
  | 'inRun'
  | 'objectionOpen'
  | 'payrollBusy'
  | 'closedAlready'
  | 'noAction'
  | 'settleOnly'
  | 'laterRunHolds'
  | 'notSkipped'
  | 'gone'
  | 'denied';

const CLOSE_CODES: ReadonlyArray<[field: string, code: string, refusal: CloseRefusal]> = [
  ['item', 'NOT_WAITING', 'notWaiting'],
  ['item', 'INSTALLMENT_DEDUCTED', 'installmentDeducted'],
  ['item', 'INSTALLMENT_SETTLED', 'installmentSettled'],
  ['item', 'INSTALLMENT_FORGIVEN', 'installmentForgiven'],
  ['item', 'INSTALLMENT_CHANGED', 'installmentChanged'],
  ['item', 'LOAN_REPLANNED', 'loanReplanned'],
  ['item', 'LOAN_NOT_ACTIVE', 'loanNotActive'],
  ['item', 'SKIP_UNDONE', 'skipUndone'],
  ['item', 'IN_RUN', 'inRun'],
  ['item', 'OBJECTION_OPEN', 'objectionOpen'],
  ['item', 'PAYROLL_BUSY', 'payrollBusy'],
  ['outcome', 'CLOSED_ALREADY', 'closedAlready'],
  ['kind', 'NO_ACTION', 'noAction'],
  ['outcome', 'SETTLE_ONLY', 'settleOnly'],
  ['item', 'SKIP_LATER_RUN_HOLDS_INSTALLMENT', 'laterRunHolds'],
  ['status', 'NOT_SKIPPED', 'notSkipped'],
];

/** What the refusal of a close means; null = another failure (shown as it is). */
export function closeRefusal(failure: ApiFailure | null): { refusal: CloseRefusal; month: string | null } | null {
  if (!failure) return null;
  if (failure.code === 'NOT_FOUND') return { refusal: 'gone', month: null };
  if (failure.kind === 'denied') return { refusal: 'denied', month: null };
  const found = CLOSE_CODES.find(([field, code]) => has(failure, field, code));
  if (!found) return null;
  const detail = failure.details.find(({ field }) => field.startsWith('run_month:'));
  const month = detail ? detail.field.slice('run_month:'.length) : null;
  return { refusal: found[2], month: month && /^\d{4}-\d{2}$/.test(month) ? month : null };
}

