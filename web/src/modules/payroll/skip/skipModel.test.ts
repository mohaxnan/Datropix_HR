import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import {
  SKIP_REASON,
  closeRefusal,
  maySkip,
  monthOrderRefusal,
  skipItemState,
  skipReasonProblem,
  skipRefusal,
  unskipRefusal,
  wagesDueAsked,
} from './skipModel';

const conflict = (...details: Array<{ field: string; code: string }>): ApiFailure => ({
  kind: 'error',
  code: 'CONFLICT',
  requestId: 'r-1',
  details,
});

describe('skipModel (T-0244 S5)', () => {
  it('counts the reason as the server does: trimmed, 10 to 300 characters', () => {
    expect(skipReasonProblem('   ')).toBe('required');
    expect(skipReasonProblem('  قصير  ')).toBe('short');
    expect(skipReasonProblem('a'.repeat(SKIP_REASON.min))).toBeNull();
    expect(skipReasonProblem('a'.repeat(SKIP_REASON.max))).toBeNull();
    expect(skipReasonProblem('a'.repeat(SKIP_REASON.max + 1))).toBe('long');
  });

  it('offers the skip on an open run never sent only', () => {
    const run = { status: 'DRAFT' as const, reviewed_at: null, approval_request_id: null };
    expect(maySkip(run)).toBe(true);
    expect(maySkip({ ...run, status: 'CALCULATED' })).toBe(true);
    expect(maySkip({ ...run, status: 'CALCULATED', reviewed_at: '2026-12-01T00:00:00Z' })).toBe(false);
    expect(maySkip({ ...run, approval_request_id: 'x' })).toBe(false);
    for (const status of ['REVIEWED', 'APPROVED', 'LOCKED', 'SKIPPED'] as const) expect(maySkip({ ...run, status })).toBe(false);
  });

  it('reads every refusal of the skip and of taking it back', () => {
    expect(skipRefusal(conflict({ field: 'run', code: 'HAS_ENTRIES' }))).toBe('hasEntries');
    expect(skipRefusal(conflict({ field: 'status', code: 'TRIAL_RUN' }))).toBe('trialRun');
    expect(skipRefusal(conflict({ field: 'status', code: 'WAS_SENT' }))).toBe('wasSent');
    expect(skipRefusal(conflict({ field: 'status', code: 'RUN_NOT_OPEN' }))).toBe('notOpen');
    expect(skipRefusal(conflict({ field: 'month', code: 'LATER_RUN_EXISTS' }))).toBe('laterRun');
    expect(skipRefusal({ kind: 'error', code: 'NOT_FOUND', requestId: null, details: [] })).toBe('gone');
    expect(skipRefusal({ kind: 'denied', code: 'FORBIDDEN', requestId: null, details: [] })).toBe('denied');
    expect(skipRefusal(conflict({ field: 'x', code: 'OTHER' }))).toBeNull();
    expect(unskipRefusal(conflict({ field: 'status', code: 'NOT_SKIPPED' }))).toBe('notSkipped');
    expect(unskipRefusal(conflict({ field: 'month', code: 'LATER_RUN_EXISTS' }))).toBe('laterRun');
    expect(unskipRefusal(null)).toBeNull();
  });

  it('reads the month in the way of a new run from its detail', () => {
    expect(monthOrderRefusal(conflict({ field: 'month', code: 'PREVIOUS_UNCLOSED' }, { field: 'previous_month:2026-10', code: 'CALCULATED' }))).toEqual({
      kind: 'previous',
      month: '2026-10',
      status: 'CALCULATED',
    });
    expect(monthOrderRefusal(conflict({ field: 'month', code: 'EARLIER_THAN_LATEST' }, { field: 'latest_month:2026-12', code: 'DRAFT' }))).toEqual({
      kind: 'earlier',
      month: '2026-12',
      status: 'DRAFT',
    });
    expect(monthOrderRefusal(conflict({ field: 'month', code: 'EARLIER_THAN_LATEST' }))).toEqual({ kind: 'earlier', month: null, status: null });
    expect(monthOrderRefusal(conflict({ field: 'month', code: 'DUPLICATE' }))).toBeNull();
  });

  it('reads the paid-outside question with its count', () => {
    expect(wagesDueAsked(conflict({ field: 'wages_paid_outside', code: 'WAGES_DUE_CONFIRM' }, { field: 'wages_due_count:7', code: 'WAGES_DUE' }))).toEqual({ count: 7 });
    expect(wagesDueAsked(conflict({ field: 'wages_paid_outside', code: 'WAGES_DUE_CONFIRM' }))).toEqual({ count: null });
    expect(wagesDueAsked(conflict({ field: 'run', code: 'HAS_ENTRIES' }))).toBeNull();
  });

  it('says how each item stands', () => {
    expect(skipItemState({ kind: 'PENALTY', outcome: null })).toBe('waiting');
    expect(skipItemState({ kind: 'CUSTODY_CHARGE', outcome: 'SETTLED_OUTSIDE' })).toBe('settled');
    expect(skipItemState({ kind: 'SUSPENSION', outcome: 'CANCELLED' })).toBe('cancelled');
    expect(skipItemState({ kind: 'ATTENDANCE_DIFFERENCE', outcome: null })).toBe('attendance');
    expect(skipItemState({ kind: 'LOAN_INSTALLMENT', outcome: null })).toBe('loan');
    expect(skipItemState({ kind: 'LOAN_INSTALLMENT', outcome: 'SETTLED_OUTSIDE' })).toBe('settledLoan');
  });

  it('reads every refusal of closing an item', () => {
    expect(closeRefusal(conflict({ field: 'item', code: 'IN_RUN' }, { field: 'run_month:2027-01', code: 'REVIEWED' }))).toEqual({ refusal: 'inRun', month: '2027-01' });
    expect(closeRefusal(conflict({ field: 'item', code: 'NOT_WAITING' }))?.refusal).toBe('notWaiting');
    expect(closeRefusal(conflict({ field: 'item', code: 'INSTALLMENT_DEDUCTED' }))?.refusal).toBe('installmentDeducted');
    expect(closeRefusal(conflict({ field: 'item', code: 'INSTALLMENT_SETTLED' }))?.refusal).toBe('installmentSettled');
    expect(closeRefusal(conflict({ field: 'item', code: 'INSTALLMENT_FORGIVEN' }))?.refusal).toBe('installmentForgiven');
    expect(closeRefusal(conflict({ field: 'item', code: 'INSTALLMENT_CHANGED' }))?.refusal).toBe('installmentChanged');
    expect(closeRefusal(conflict({ field: 'item', code: 'LOAN_REPLANNED' }))?.refusal).toBe('loanReplanned');
    expect(closeRefusal(conflict({ field: 'item', code: 'LOAN_NOT_ACTIVE' }))?.refusal).toBe('loanNotActive');
    expect(closeRefusal(conflict({ field: 'item', code: 'SKIP_UNDONE' }))?.refusal).toBe('skipUndone');
    expect(closeRefusal(conflict({ field: 'item', code: 'OBJECTION_OPEN' }))?.refusal).toBe('objectionOpen');
    expect(closeRefusal(conflict({ field: 'item', code: 'PAYROLL_BUSY' }))?.refusal).toBe('payrollBusy');
    expect(closeRefusal(conflict({ field: 'outcome', code: 'CLOSED_ALREADY' }))?.refusal).toBe('closedAlready');
    expect(closeRefusal(conflict({ field: 'kind', code: 'NO_ACTION' }))?.refusal).toBe('noAction');
    expect(closeRefusal(conflict({ field: 'outcome', code: 'SETTLE_ONLY' }))?.refusal).toBe('settleOnly');
    expect(
      closeRefusal(conflict({ field: 'item', code: 'SKIP_LATER_RUN_HOLDS_INSTALLMENT' }, { field: 'run_month:2027-03', code: 'CALCULATED' })),
    ).toEqual({ refusal: 'laterRunHolds', month: '2027-03' });
    expect(closeRefusal(conflict({ field: 'status', code: 'NOT_SKIPPED' }))?.refusal).toBe('notSkipped');
    expect(closeRefusal({ kind: 'error', code: 'NOT_FOUND', requestId: null, details: [] })?.refusal).toBe('gone');
    expect(closeRefusal(conflict({ field: 'x', code: 'OTHER' }))).toBeNull();
  });
});
