import { describe, expect, it } from 'vitest';
import type { PayrollRun, RunEntry } from '../payrollTypes';
import { couldStay, courtServerErrors, laterMonths, parseShare, partOf, restOf, validateCourt } from './sendingModel';

// What HR can do about a run that cannot be sent (T-0229).

const entry = (over: Partial<RunEntry>) =>
  ({ id: 'e', run_id: 'r', employee_id: 'p', kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 100_000, overtime_minutes: null, note: 'n', file_count: 0, created_at: '', ...over }) as RunEntry;

describe('a part now, the rest later', () => {
  it('starts from what would be enough when only this entry is changed', () => {
    expect(couldStay({ amount: 100_000 }, 30_000)).toBe(70_000);
    expect(couldStay({ amount: 100_000 }, 120_000)).toBe(0);
    // Whole days, rounded down: one day less is never too much.
    expect(couldStay({ amount: 100_000, days: 5 }, 30_000)).toBe(3);
    expect(couldStay({ amount: 0, days: 5 }, 1)).toBe(0);
  });

  it('the two parts are always the whole, to the halala', () => {
    const whole = entry({ consent_on: '2026-12-01' });
    expect(partOf(whole, '333.33')).toEqual({ stays: 33_333 });
    expect(restOf(whole, 33_333)).toEqual({ employee_id: 'p', kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 66_667, note: 'n' });
    expect(restOf(entry({ amount: null, days: 5, code: 'WORK_DAYS_DEDUCTED' }), 2)).toEqual({ employee_id: 'p', kind: 'DEDUCTION', days: 3, note: 'n' });
  });

  it('refuses nothing, the whole and nonsense', () => {
    expect(partOf(entry({}), ' ')).toEqual({ error: 'form.required' });
    expect(partOf(entry({}), '0')).toEqual({ error: 'form.amount' });
    expect(partOf(entry({}), '1000')).toEqual({ error: 'move.error.notLess' });
    expect(partOf(entry({ amount: null, days: 5 }), '2.5')).toEqual({ error: 'entries.error.days' });
  });

  it('later months: the open runs of this legal entity, and the first month without a run', () => {
    const run = (month: string, status: PayrollRun['status'] = 'DRAFT', legal_entity_id = 'a') => ({ id: month, month, status, legal_entity_id }) as PayrollRun;
    const now = run('2026-11', 'CALCULATED');
    expect(laterMonths(now, [now, run('2027-01'), run('2026-12', 'LOCKED'), run('2027-02', 'DRAFT', 'b'), run('2026-10')])).toEqual({ open: [run('2027-01')], next: '2027-02' });
    expect(laterMonths(now, [now]).next).toBe('2026-12');
  });
});

describe('a court decision', () => {
  const values = { reference: ' 44/1 ', decided_on: '2026-12-01', unit: 'SHARE' as const, amount: '', share: '62.5' };

  it('is an amount or a share of more than half', () => {
    expect(parseShare('٦٢٫٥٪')).toBe(6250);
    expect(parseShare('50')).toBeNull();
    expect(parseShare('100.01')).toBeNull();
    expect(validateCourt(values, '2026-12-17').body).toEqual({ reference: '44/1', decided_on: '2026-12-01', share_bp: 6250 });
    // What stands in the field that is hidden now is not sent.
    expect(validateCourt({ ...values, unit: 'AMOUNT', amount: '3,000' }, '2026-12-17').body).toEqual({ reference: '44/1', decided_on: '2026-12-01', month_amount: 300_000 });
    expect(validateCourt({ ...values, reference: '', decided_on: '2026-12-18', share: '50' }, '2026-12-17').errors).toEqual({
      reference: 'form.required',
      decided_on: 'court.error.future',
      share: 'court.error.share',
    });
  });

  it('a refusal about the person is not under a field', () => {
    expect(courtServerErrors([{ field: 'employee_id', code: 'DECISION_IN_FORCE' }])).toEqual({ errors: {}, whole: 'court.error.inForce' });
    expect(courtServerErrors([{ field: 'reference', code: 'TOO_LONG' }])).toEqual({ errors: { reference: 'form.tooLong' }, whole: null });
  });
});
