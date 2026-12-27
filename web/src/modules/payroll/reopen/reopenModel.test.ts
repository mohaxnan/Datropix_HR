import type { Schemas } from '@datropix/api-client';
import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import {
  REOPEN_ACTION,
  asksBankFile,
  bankFileExported,
  reasonProblem,
  reopenInput,
  reopenRefusal,
  reopenedSinceSent,
  reopeningRows,
  reopeningsOf,
  versionTotals,
} from './reopenModel';

const conflict = (field: string, code: string): ApiFailure => ({ kind: 'error', code: 'CONFLICT', requestId: null, details: [{ field, code }] });

function event(after: Record<string, unknown>, action = REOPEN_ACTION): Schemas['AuditEventView'] {
  return {
    id: 'e',
    occurred_at: '2026-12-27T08:00:00Z',
    actor_kind: 'USER',
    actor_user_id: 'u',
    action,
    entity_type: 'payroll_run',
    entity_id: 'r',
    before: null,
    after: after as Schemas['AuditEventView']['after'],
    has_encrypted_values: false,
    request_id: null,
    ip: null,
    actor_employee: null,
    subject_employee: null,
  };
}

describe('reopen model (T-0244 S2)', () => {
  it('counts the reason as the server does: trimmed, in characters, 10 to 500', () => {
    expect(reasonProblem('   ')).toBe('required');
    expect(reasonProblem('  ١٢٣٤٥٦٧٨٩  ')).toBe('short');
    expect(reasonProblem(' ١٢٣٤٥٦٧٨٩٠ ')).toBeNull();
    expect(reasonProblem('😀'.repeat(10))).toBeNull();
    expect(reasonProblem('x'.repeat(501))).toBe('long');
    expect(reopenInput({ reopen_count: 2 }, '  سبب كافٍ للفتح  ', false)).toEqual({ reason: 'سبب كافٍ للفتح', expected_reopen_count: 2 });
    expect(reopenInput({ reopen_count: 0 }, 'سبب كافٍ للفتح', true)).toMatchObject({ acknowledge_bank_file: true });
  });

  it('knows an exported bank file only when it went out after the last reopening', () => {
    expect(bankFileExported({ wps_exported_at: null, reopened_at: null })).toBe(false);
    expect(bankFileExported({ wps_exported_at: '2026-12-02T00:00:00Z', reopened_at: null })).toBe(true);
    expect(bankFileExported({ wps_exported_at: '2026-12-02T00:00:00Z', reopened_at: '2026-12-03T00:00:00Z' })).toBe(false);
    expect(bankFileExported({ wps_exported_at: '2026-12-04T00:00:00Z', reopened_at: '2026-12-03T00:00:00Z' })).toBe(true);
  });

  it('reads every refusal of the contract', () => {
    expect(reopenRefusal(conflict('run', 'RUN_HAS_PAYMENTS'))).toBe('payments');
    expect(reopenRefusal(conflict('run', 'RUN_HAS_CORRECTIONS'))).toBe('corrections');
    expect(reopenRefusal(conflict('run', 'LATER_RUN_SENT'))).toBe('laterSent');
    expect(reopenRefusal(conflict('run', 'RUN_SETTLED_DEDUCTIONS'))).toBe('settled');
    expect(reopenRefusal(conflict('status', 'RUN_NOT_LOCKED'))).toBe('notLocked');
    expect(reopenRefusal(conflict('expected_reopen_count', 'STALE_VERSION'))).toBe('stale');
    expect(reopenRefusal({ kind: 'error', code: 'NOT_FOUND', requestId: null, details: [] })).toBe('gone');
    expect(reopenRefusal({ kind: 'denied', code: 'FORBIDDEN', requestId: null, details: [] })).toBe('denied');
    expect(reopenRefusal(conflict('acknowledge_bank_file', 'BANK_FILE_EXPORTED'))).toBeNull();
    expect(asksBankFile(conflict('acknowledge_bank_file', 'BANK_FILE_EXPORTED'))).toBe(true);
    expect(reopenRefusal({ kind: 'error', code: 'NETWORK', requestId: null, details: [] })).toBeNull();
  });

  it('keeps the old approval request out of sight until the reopened run is sent again', () => {
    const reopened = { status: 'CALCULATED' as const, reopened_at: '2026-12-10T00:00:00Z', reviewed_at: '2026-12-01T00:00:00Z' };
    expect(reopenedSinceSent(reopened)).toBe(true);
    expect(reopenedSinceSent({ ...reopened, reviewed_at: '2026-12-11T00:00:00Z' })).toBe(false);
    expect(reopenedSinceSent({ ...reopened, status: 'LOCKED' })).toBe(false);
    expect(reopenedSinceSent({ ...reopened, reopened_at: null })).toBe(false);
  });

  it('takes the reopenings by hand from the audit log, the latest first, and fills the gaps', () => {
    const told = reopeningsOf([
      event({ reason: 'REOPENED_BY_HAND', reopen_count: 1, written_reason: 'الأول' }),
      event({ reason: 'LOCK_REFUSED', reopen_count: 1 }),
      event({ reason: 'REOPENED_BY_HAND', reopen_count: 3, written_reason: 'الثالث', bank_file_acknowledged: true }),
      event({ reason: 'REOPENED_BY_HAND', reopen_count: 2 }, 'payroll.run.lock'),
    ]);
    expect(told.map(({ count, reason, bankFileAcknowledged }) => [count, reason, bankFileAcknowledged])).toEqual([
      [3, 'الثالث', true],
      [1, 'الأول', false],
    ]);
    expect(reopeningRows(3, told).map(({ count, told: one }) => [count, one?.reason ?? null])).toEqual([
      [3, 'الثالث'],
      [2, null],
      [1, 'الأول'],
    ]);
  });

  it('adds up a locked version', () => {
    const copy = { gross_amount: 1000, deduction_amount: 100, net_amount: 900, employer_contribution: 50 } as Schemas['ReopenedPayslip'];
    expect(versionTotals([copy, copy])).toEqual({ people: 2, gross: 2000, deductions: 200, net: 1800, employer: 100 });
  });
});
