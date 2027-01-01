import { configure, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { seedLoanTypes } from '@/mocks/loanTypeHandlers';
import { seedRunPayouts } from '@/mocks/loansHandlers';
import { calculate } from '@/mocks/payrollHandlers';
import type { Loan } from '@/modules/loans/loanTypes';
import { runItems } from '../../payrollModel';
import { payrollApi } from '../../payrollApi';
import type { Payslip } from '../../payrollTypes';
import { NOW, READ, drawer, setup as setupRun } from './loanTestKit';

// A loan paid out in the run (T-0279 S5): its column, its amount, and the loans of the person.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

/** Two people get a loan with this month's run: `together` = one person gets both. */
async function setup({ together = false, leaver = false } = {}) {
  let made: Loan[] = [];
  const api = await setupRun({
    count: 10,
    prepare({ loans, payroll }) {
      seedLoanTypes(loans, null);
      made = seedRunPayouts(loans);
      if (together) made[1]!.employee_id = made[0]!.employee_id;
      if (leaver) Object.assign(payroll.people.employees.find(({ id }) => id === made[0]!.employee_id)!, { end_date: `${NOW}-20` });
      calculate(payroll, payroll.runs.find((run) => run.month === NOW)!);
    },
  });
  const [car, marriage] = made as [Loan, Loan];
  return { ...api, car, marriage };
}
const slipOf = (api: Awaited<ReturnType<typeof setup>>, id: string) => api.payroll.payslips.get(api.run.id)!.find((slip) => slip.employee_id === id)!;

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});
afterEach(() => vi.restoreAllMocks());

describe('the line of the loan in the run', () => {
  it('two types share one column with the name of the code; each amount opens with the name of its type', async () => {
    const api = await setup();
    const { user } = api.show(grantedPermissions(READ));
    const row = await api.row(api.car.employee_id);
    expect(screen.getByRole('columnheader', { name: /صرف سلفة$/ })).toBeInTheDocument();
    await user.click(row.getByRole('button', { name: /\(صرف سلفة/ }));
    const panel = await drawer('صرف سلفة السيارة');
    expect(panel.getAllByText(/3,600\.00/).length).toBeGreaterThan(0);
    expect(panel.getByText(/هذا مبلغ سلفة يُصرف للموظف، لا أجر/)).toBeInTheDocument();
    expect(document.body.textContent).not.toContain('LOAN_PAYOUT');
  });

  it('two loans of one person: one amount, and each of them in its drawer', async () => {
    const api = await setup({ together: true });
    const { user } = api.show(grantedPermissions(READ));
    await user.click((await api.row(api.car.employee_id)).getByRole('button', { name: /\(صرف سلفة/ }));
    const panel = await drawer('صرف سلفة');
    expect(panel.getByText('صرف سلفة السيارة')).toBeInTheDocument();
    expect(panel.getByText('صرف سلفة الزواج')).toBeInTheDocument();
    expect(panel.getAllByText(/7,200\.00/).length).toBeGreaterThan(0);
  });

  it('a column keeps the name of the type while all its lines have it', () => {
    const line = (name_ar: string) => ({ lines: [{ code: 'LOAN_PAYOUT', kind: 'EARNING', name_ar, name_en: null, amount: 1 }] }) as unknown as Payslip;
    expect(runItems([line('أ'), line('أ')], [])[0]).toMatchObject({ name_ar: 'أ' });
    expect(runItems([line('أ'), line('ب')], [])[0]).toMatchObject({ name_ar: null });
  });

  it('who leaves does not get it: a warning on his payslip, and no line', async () => {
    const api = await setup({ leaver: true });
    const slip = slipOf(api, api.car.employee_id);
    expect(slip.warnings).toContain('LOAN_PAYOUT_WAITS');
    expect(slip.lines.some(({ code }) => code === 'LOAN_PAYOUT')).toBe(false);
    expect(api.car.payout_run_id).toBeNull();
  });

  it('the loans of the person say that this run pays it, apart from what is taken', async () => {
    const api = await setup();
    const { user } = api.show();
    await user.click((await api.row(api.car.employee_id)).getByRole('button', { name: 'إجراءات أخرى' }));
    await user.click(await screen.findByRole('menuitem', { name: 'تفاصيل' }));
    await user.click(await screen.findByText('المزيد عن راتبه هذا الشهر'));
    await user.click(screen.getByRole('button', { name: 'السلف' }));
    const panel = await drawer('خصومات القروض');
    const part = within(await panel.findByRole('region', { name: 'سلف تُصرف للموظف' }));
    expect(part.getByText('سلفة السيارة')).toBeInTheDocument();
    expect(part.getByText('في هذا المسير. تُعدّ مصروفة حين يُسجَّل صرف هذا الراتب.')).toBeInTheDocument();
    part.getByRole('button').focus();
    await user.keyboard('{Enter}');
    expect(await screen.findByText('مع مسير الرواتب')).toBeInTheDocument();
  });

  it('a run that is deleted says how many payouts go back to the next one', async () => {
    const api = await setup();
    const { data } = await payrollApi.previewRunDeletion(api.client, api.run.id);
    expect(data).toMatchObject({ loan_payouts: 2 });
    expect(api.car.payout_run_id).toBe(api.run.id);
  });
});

