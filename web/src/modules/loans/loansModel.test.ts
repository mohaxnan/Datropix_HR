import { describe, expect, it } from 'vitest';
import { PERMISSION } from '@/lib/permissions';
import { loansResources } from '@datropix/i18n/loans';
import { ABOUT, EMPTY_LOAN_FORM, EMPTY_PAYMENT, installmentPlan, monthlyPlan, loanActions, parseCount, REFUSALS, refusalKey, repaidPercent, validateLoan, validatePayment } from './loansModel';
import type { LoanInstallment, LoanStage } from './loanTypes';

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
      loan_type_id: 'form.required',
      amount: 'form.required',
      installments: 'form.required',
      first_month: 'form.required',
    });
    expect(validateLoan(EMPTY_LOAN_FORM, { ...ctx, onBehalf: true }).errors.employee_id).toBe('form.required');
  });

  it('checks the limits and the month', () => {
    const values = { ...EMPTY_LOAN_FORM, loan_type_id: 't1', amount: '20000000', installments: '121', first_month: '2026-11' };
    expect(validateLoan(values, ctx).errors).toEqual({
      amount: 'request.error.amount',
      installments: 'request.error.count',
      first_month: 'request.error.pastMonth',
    });
  });

  it('defaults an advance to one installment', () => {
    const { errors, body } = validateLoan({ ...EMPTY_LOAN_FORM, loan_type_id: 't2', kind: 'ADVANCE', amount: '500', first_month: '2026-12' }, ctx);
    expect(errors).toEqual({});
    expect(body).toMatchObject({ kind: 'ADVANCE', principal: 50_000, installment_count: 1 });
  });

  it('by what a month takes: the months follow, and the last one takes the rest', () => {
    const by = { ...EMPTY_LOAN_FORM, loan_type_id: 't1', by: 'amount' as const, amount: '1000', first_month: '2027-01' };
    expect(validateLoan({ ...by, monthly: '300' }, ctx).body).toEqual({ kind: 'LOAN', loan_type_id: 't1', principal: 100_000, monthly_amount: 30_000, first_month: '2027-01', note: null });
    expect(monthlyPlan(100_000, 30_000, '2027-01').map(({ amount }) => amount)).toEqual([30_000, 30_000, 30_000, 10_000]);
    expect(validateLoan({ ...by, monthly: '1001' }, ctx).errors).toEqual({ monthly: 'request.error.monthlyAbove' });
    expect(validateLoan({ ...by, monthly: '8' }, ctx).errors).toEqual({ monthly: 'request.error.monthlySmall' });
    expect(validateLoan({ ...by, monthly: '' }, ctx).errors).toEqual({ monthly: 'form.required' });
  });

  it('builds the body from Arabic-Indic digits', () => {
    const { errors, body } = validateLoan(
      { employee_id: 'e1', loan_type_id: 't1', kind: 'LOAN', amount: '٣٠٠٠٫٥٠', by: 'count', installments: '٦', monthly: '', first_month: '2027-01', note: ' سفر ', guarantors: '', payout_way: '', payout_due_on: '', files: '' },
      { ...ctx, onBehalf: true },
    );
    expect(errors).toEqual({});
    expect(body).toEqual({ employee_id: 'e1', kind: 'LOAN', loan_type_id: 't1', principal: 300_050, installment_count: 6, first_month: '2027-01', note: 'سفر' });
  });
});

describe('helpers', () => {
  it('parses counts and the repaid percent', () => {
    expect(parseCount('12')).toBe(12);
    expect(parseCount('1.5')).toBeNull();
    expect(repaidPercent({ principal: 300, repaid: 100 })).toBe(33);
  });

  it('checks a payment: date, method, and a reference for a bank transfer', () => {
    expect(validatePayment(EMPTY_PAYMENT, '2026-12-16').errors).toEqual({ paid_on: 'form.required', method: 'form.required' });
    const bank = { paid_on: '2026-12-17', method: 'BANK_TRANSFER' as const, reference: ' ', note: 'x'.repeat(301) };
    expect(validatePayment(bank, '2026-12-16').errors).toEqual({
      paid_on: 'error.IN_THE_FUTURE',
      reference: 'payment.referenceRequired',
      note: 'form.tooLong',
    });
    expect(validatePayment({ paid_on: '2026-12-16', method: 'CASH', reference: '', note: ' ' }, '2026-12-16').body).toEqual({
      paid_on: '2026-12-16',
      method: 'CASH',
      reference: null,
      note: null,
    });
  });

  it('gives a sentence only for a refusal it knows', () => {
    expect(refusalKey({ details: [{ field: 'status', code: 'ALREADY_DISBURSED' }] })).toBe('refused.ALREADY_DISBURSED');
    expect(refusalKey({ details: [{ field: 'month', code: 'PAYROLL_BUSY' }] })).toBe('conflict.PAYROLL_BUSY');
    expect(refusalKey({ details: [{ field: 'x', code: 'SOMETHING_NEW' }] })).toBeNull();
  });

  // Several changes are saved one after the other: a sentence may stand above a list of what was saved (T-0279 S2d F1).
  it('no refusal says that nothing was saved, whatever its code', () => {
    const keys = [...REFUSALS.map((code) => `refused.${code}`), ...Object.values(ABOUT), 'refused.MONTH_CLOSED_SETTLE', 'refused.MONTH_CLOSED_POSTPONE', 'conflict.PAYROLL_BUSY', 'conflict.LOCKED_MONTH'];
    const claims = /لم (يُحفظ|يُسجَّل|يُؤجَّل|يتغيّر) (أي )?شيء|لم تُحفظ أي|nothing (new )?(was|has been) |not anything|no change was/i;
    for (const texts of Object.values(loansResources) as Array<Record<string, unknown>>)
      for (const key of keys) {
        const [part, code] = key.split('.') as [string, string];
        const text = (texts[part] as Record<string, string>)[code];
        expect(text, key).toBeTruthy();
        expect(text, key).not.toMatch(claims);
      }
  });
});

describe('what the server accepts from this person at this stage', () => {
  const row = (payroll_run_id: string | null) => ({ status: 'SCHEDULED', payroll_run_id }) as LoanInstallment;
  const loan = (stage: LoanStage, held = false) => ({ stage, installments: [row(held ? 'run' : null)] });
  const may = (...codes: string[]) => ({ own: false, can: (code: string) => codes.includes(code) });
  const all = may(PERMISSION.loansManage, PERMISSION.loansDisburse);

  it('a payout only while the loan awaits it, and only with its own permission', () => {
    for (const stage of ['AWAITING_APPROVAL', 'REPAYING', 'REPAID', 'REJECTED', 'CANCELLED'] as const) {
      expect(loanActions(loan(stage), all).disburse).toBe(false);
    }
    expect(loanActions(loan('AWAITING_PAYOUT'), all).disburse).toBe(true);
    expect(loanActions(loan('AWAITING_PAYOUT'), may(PERMISSION.loansManage)).disburse).toBe(false);
  });

  it('a settlement only while repaying, with an installment outside payroll runs', () => {
    expect(loanActions(loan('REPAYING'), all).settle).toBe(true);
    expect(loanActions(loan('REPAYING', true), all).settle).toBe(false);
    expect(loanActions(loan('AWAITING_PAYOUT'), all).settle).toBe(false);
    expect(loanActions(loan('REPAYING'), may(PERMISSION.loansDisburse)).settle).toBe(false);
  });

  it("nothing on one's own loan", () => {
    for (const stage of ['AWAITING_PAYOUT', 'REPAYING'] as const) {
      expect(Object.values(loanActions(loan(stage), { ...all, own: true }))).not.toContain(true);
    }
  });
});
