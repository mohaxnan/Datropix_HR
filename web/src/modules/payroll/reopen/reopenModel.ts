import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import type { PayrollRun } from '../payrollTypes';

/**
 * Reopening a locked run (T-0244 S2), as the server rules it (`backend/crates/payroll/src/reopen.rs`, contract
 * `reopenPayrollRun`). Pure: no React, no client.
 */

/** The reason, counted by the server in characters after trimming. */
export const REOPEN_REASON = { min: 10, max: 500 } as const;

/** The audit action of every reopening; only the ones by hand carry this `after.reason` (the others are refused locks). */
export const REOPEN_ACTION = 'payroll.run.reopen';
export const REOPEN_BY_HAND = 'REOPENED_BY_HAND';
export const RUN_ENTITY = 'payroll_run';

/** Why the server keeps the run locked (409 `run`), or why the dialog cannot go on. */
export type ReopenRefusal = 'payments' | 'inTransfer' | 'paidByHand' | 'corrections' | 'lateJoiners' | 'laterSent' | 'settled' | 'notLocked' | 'stale' | 'gone' | 'denied';

/** The `run` detail codes that keep a run locked for good, each with its sentence. */
const KEPT_LOCKED: Record<string, ReopenRefusal> = {
  RUN_HAS_PAYMENTS: 'payments',
  RUN_HAS_TRANSFER: 'inTransfer',
  RUN_PAID_BY_HAND: 'paidByHand',
  RUN_HAS_CORRECTIONS: 'corrections',
  RUN_HAS_LATE_JOINERS: 'lateJoiners',
  LATER_RUN_SENT: 'laterSent',
  RUN_SETTLED_DEDUCTIONS: 'settled',
};

/** The refusals a payslip correction is the way out of. */
export const CORRECT_INSTEAD: ReadonlySet<ReopenRefusal> = new Set(['payments', 'corrections', 'laterSent', 'settled']);

/** Characters as the server counts them (Unicode scalar values, after trimming). */
export const reasonLength = (text: string): number => [...text.trim()].length;

/** null when the server would take it; else the i18n key of the problem. */
export function reasonProblem(text: string): 'required' | 'short' | 'long' | null {
  const length = reasonLength(text);
  if (length === 0) return 'required';
  if (length < REOPEN_REASON.min) return 'short';
  return length > REOPEN_REASON.max ? 'long' : null;
}

/** The bank file of this locked version was exported (after the last reopening): the server asks to say so. */
export function bankFileExported(run: Pick<PayrollRun, 'wps_exported_at' | 'reopened_at'>): boolean {
  if (!run.wps_exported_at) return false;
  return !run.reopened_at || Date.parse(run.wps_exported_at) > Date.parse(run.reopened_at);
}

/** 409 `acknowledge_bank_file` BANK_FILE_EXPORTED: ask, then send again with `acknowledge_bank_file: true`. */
export const asksBankFile = (failure: ApiFailure | null): boolean =>
  !!failure?.details.some(({ field, code }) => field === 'acknowledge_bank_file' && code === 'BANK_FILE_EXPORTED');

/** 400 `reason` LENGTH: shown under the field. */
export const reasonRefused = (failure: ApiFailure | null): boolean =>
  !!failure && failure.code === 'VALIDATION_FAILED' && failure.details.some(({ field }) => field === 'reason');

/** What the refusal means for the person; null = another failure (shown as it is). */
export function reopenRefusal(failure: ApiFailure | null): ReopenRefusal | null {
  if (!failure) return null;
  if (failure.code === 'NOT_FOUND') return 'gone';
  if (failure.kind === 'denied') return 'denied';
  for (const { field, code } of failure.details) {
    if (field === 'run' && KEPT_LOCKED[code]) return KEPT_LOCKED[code];
    if (field === 'expected_reopen_count' && code === 'STALE_VERSION') return 'stale';
    if (field === 'status' && code === 'RUN_NOT_LOCKED') return 'notLocked';
  }
  return null;
}

/** One of the corrections is the difference of a salary change that no sent run has: it can be taken back (T-0280 S7). */
export const raiseUnpaid = (failure: ApiFailure | null): boolean => !!failure?.details.some(({ field, code }) => field.startsWith('salary_change:') && code === 'UNPAID');

/** The body: the count as it was read (`expected_reopen_count`), the trimmed reason, and the acknowledgement once asked. */
export function reopenInput(run: Pick<PayrollRun, 'reopen_count'>, reason: string, acknowledgeBankFile: boolean): Schemas['PayrollRunReopenInput'] {
  return {
    reason: reason.trim(),
    expected_reopen_count: run.reopen_count ?? 0,
    ...(acknowledgeBankFile ? { acknowledge_bank_file: true } : {}),
  };
}

/**
 * Reopened after it was last sent, and not locked again: the approval request on the run is the one that approved
 * the locked version, not a new one.
 */
export function reopenedSinceSent(run: Pick<PayrollRun, 'status' | 'reopened_at' | 'reviewed_at'>): boolean {
  if (run.status !== 'CALCULATED' || !run.reopened_at) return false;
  return !run.reviewed_at || Date.parse(run.reopened_at) > Date.parse(run.reviewed_at);
}

type AuditEvent = Schemas['AuditEventView'];

/** One reopening by hand, as its audit entry tells it (the reason is kept there only, never on the run). */
export interface Reopening {
  /** The run's `reopen_count` after it: 1 = the version locked first was reopened. */
  count: number;
  at: string;
  by: Schemas['EmployeeRef'] | null;
  byUser: boolean;
  reason: string | null;
  bankFileAcknowledged: boolean;
}

const text = (value: unknown): string | null => (typeof value === 'string' && value.trim() ? value : null);

/** The reopenings by hand among the audit events of the run, the latest first. */
export function reopeningsOf(events: readonly AuditEvent[]): Reopening[] {
  return events
    .flatMap((event) => {
      // The contract types `after` as an open object.
      const after = (event.after ?? {}) as Record<string, unknown>;
      const count = after.reopen_count;
      if (event.action !== REOPEN_ACTION || after.reason !== REOPEN_BY_HAND || typeof count !== 'number') return [];
      return [
        {
          count,
          at: event.occurred_at,
          by: event.actor_employee,
          byUser: event.actor_kind === 'USER',
          reason: text(after.written_reason),
          bankFileAcknowledged: after.bank_file_acknowledged === true,
        },
      ];
    })
    .sort((a, b) => b.count - a.count);
}

/** Every reopening 1..count, the latest first; what the audit log told is filled in where it is known. */
export function reopeningRows(count: number, known: readonly Reopening[]): Array<{ count: number; told: Reopening | null }> {
  const byCount = new Map(known.map((one) => [one.count, one]));
  return Array.from({ length: count }, (_, i) => count - i).map((n) => ({ count: n, told: byCount.get(n) ?? null }));
}

type Copy = Schemas['ReopenedPayslip'];

/** The totals of a locked version, from all of its copied payslips. */
export function versionTotals(items: readonly Copy[]) {
  return items.reduce(
    (sum, item) => ({
      people: sum.people + 1,
      gross: sum.gross + item.gross_amount,
      deductions: sum.deductions + item.deduction_amount,
      net: sum.net + item.net_amount,
      employer: sum.employer + item.employer_contribution,
    }),
    { people: 0, gross: 0, deductions: 0, net: 0, employer: 0 },
  );
}
