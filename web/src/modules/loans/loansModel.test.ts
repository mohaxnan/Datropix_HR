import { describe, expect, it } from 'vitest';
import { EMPTY_LOAN_FORM, canSettle, installmentPlan, parseCount, repaidPercent, validateLoan } from './loansModel';

describe('installment plan', () => {
  it('splits evenly and puts the remainder in the last month', () => {
    expect(installmentPlan(1_000_000, 3, '2026-11')).toEqual([
      { seq: 1, due_month: '2026-11', amount: 333_333 },
      { seq: 2, due_month: '2026-12', amount: 333_333 },
      { seq: 3, due_month: '2027-01', amount: 333_334 },
    ]);
  });

  it('is empty when no installment can be at least a halala', () => {
    expect(installmentPlan(2, 3, '2026-11')).toEqual([]);
    expect(installmentPlan(100, 0, '2026-11')).toEqual([]);
  });
});

describe('request form', () => {
  const ctx = { onBehalf: false, currentMonth: '2026-12' };

  it('requires amount, installments and first month', () => {
    expect(validateLoan(EMPTY_LOAN_FORM, ctx).errors).toEqual({
      amount: 'form.required',
      installments: 'form.required',
      first_month: 'form.required',
    });
    expect(validateLoan(EMPTY_LOAN_FORM, { ...ctx, onBehalf: true }).errors.employee_id).toBe('form.required');
  });

  it('checks the limits and the month', () => {
    const values = { ...EMPTY_LOAN_FORM, amount: '20000000', installments: '121', first_month: '2026-11' };
    expect(validateLoan(values, ctx).errors).toEqual({
      amount: 'request.error.amount',
      installments: 'request.error.count',
      first_month: 'request.error.pastMonth',
    });
  });

  it('defaults an advance to one installment', () => {
    const { errors, body } = validateLoan({ ...EMPTY_LOAN_FORM, kind: 'ADVANCE', amount: '500', first_month: '2026-12' }, ctx);
    expect(errors).toEqual({});
    expect(body).toMatchObject({ kind: 'ADVANCE', principal: 50_000, installment_count: 1 });
  });

  it('builds the body from Arabic-Indic digits', () => {
    const { errors, body } = validateLoan(
      { employee_id: 'e1', kind: 'LOAN', amount: '٣٠٠٠٫٥٠', installments: '٦', first_month: '2027-01', note: ' سفر ' },
      { ...ctx, onBehalf: true },
    );
    expect(errors).toEqual({});
    expect(body).toEqual({ employee_id: 'e1', kind: 'LOAN', principal: 300_050, installment_count: 6, first_month: '2027-01', note: 'سفر' });
  });
});

describe('helpers', () => {
  it('parses counts, percent repaid and the settle rule', () => {
    expect(parseCount('12')).toBe(12);
    expect(parseCount('1.5')).toBeNull();
    expect(repaidPercent({ principal: 300, repaid: 100 })).toBe(33);
    expect(canSettle({ status: 'ACTIVE', installments: [{ status: 'DEDUCTED' }, { status: 'SCHEDULED' }] })).toBe(true);
    expect(canSettle({ status: 'ACTIVE', installments: [{ status: 'DEDUCTED' }] })).toBe(false);
    expect(canSettle({ status: 'PENDING', installments: [{ status: 'SCHEDULED' }] })).toBe(false);
  });
});
