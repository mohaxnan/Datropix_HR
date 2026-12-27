import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { SKIP_REASON, maySkip, monthOrderRefusal, skipReasonProblem, skipRefusal, unskipRefusal } from './skipModel';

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
});
