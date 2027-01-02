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
import { NOW, READ, type User, at, drawer, label, setup as setupRun } from './loanTestKit';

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
type Ready = Awaited<ReturnType<typeof setup>>;
/** From the amount of the payout to the loans of the person. */
async function openPayouts(api: Ready, user: User) {
  await user.click((await api.row(api.car.employee_id)).getByRole('button', { name: /\(صرف سلفة السيارة/ }));
  await user.click((await drawer('صرف سلفة السيارة')).getByRole('button', { name: 'السلف' }));
  const panel = await drawer('خصومات القروض');
  return within(await panel.findByRole('region', { name: 'سلف تُصرف للموظف' }));
}
async function openDetails(api: Ready, user: User) {
  await user.click((await openPayouts(api, user)).getByRole('button'));
  await screen.findByText('بداية الخصم');
  return within(screen.getAllByRole('dialog').at(-1)!);
}
const slipOf = (api: Awaited<ReturnType<typeof setup>>, id: string) => api.payroll.payslips.get(api.run.id)!.find((slip) => slip.employee_id === id)!;

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});
afterEach(() => vi.restoreAllMocks());

describe('the line of the loan in the run', () => {
  it('each type has a column of its own, and its amount opens with that name', async () => {
    const api = await setup();
    const { user } = api.show(grantedPermissions(READ));
    const row = await api.row(api.car.employee_id);
    expect(screen.getByRole('columnheader', { name: /صرف سلفة السيارة$/ })).toBeInTheDocument();
    expect(screen.getByRole('columnheader', { name: /صرف سلفة الزواج$/ })).toBeInTheDocument();
    expect(screen.queryByRole('columnheader', { name: /صرف سلفة$/ })).toBeNull();
    await user.click(row.getByRole('button', { name: /\(صرف سلفة السيارة/ }));
    const panel = await drawer('صرف سلفة السيارة');
    expect(panel.getAllByText(/3,600\.00/).length).toBeGreaterThan(0);
    expect(panel.getByText(/هذا مبلغ سلفة يُصرف للموظف، لا أجر/)).toBeInTheDocument();
    expect(document.body.textContent).not.toContain('LOAN_PAYOUT');
  });

  it('two loans of one person: an amount in the column of each, and the drawer of either has both and their sum', async () => {
    const api = await setup({ together: true });
    const { user } = api.show(grantedPermissions(READ));
    const row = await api.row(api.car.employee_id);
    expect(row.getByRole('button', { name: /\(صرف سلفة السيارة/ })).toHaveTextContent('3,600.00');
    const marriage = row.getByRole('button', { name: /\(صرف سلفة الزواج/ });
    expect(marriage).toHaveTextContent('3,600.00');
    await user.click(marriage);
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

  it('the loan in the drawer: no month of a schedule that will move, and the real first month once it is paid', async () => {
    const api = await setup();
    expect(api.car.first_month).toBe(NOW);
    const { user, unmount } = api.show();
    let panel = await openDetails(api, user);
    const starts = () => panel.getByText('بداية الخصم').parentElement!;
    expect(starts()).toHaveTextContent(`بعد ${label(NOW)}`);
    expect(panel.getByText('القسط القادم').parentElement).not.toHaveTextContent(label(NOW));
    expect(panel.queryByText('آخر شهر')).toBeNull();
    expect(panel.getByText(/^لا يبدأ خصم الأقساط إلا بعد شهر هذا المسير/)).toBeInTheDocument();
    await user.click(panel.getByRole('tab', { name: 'جدولة السلفة' }));
    expect(panel.getByText(/^لا يبدأ خصم الأقساط إلا بعد شهر هذا المسير/)).toBeInTheDocument();
    unmount();
    api.payroll.loans!.paid(api.run, api.car.employee_id, { paid_on: `${NOW}-27`, method: 'BANK_TRANSFER', reference: 'TRX-5' });
    const paid = api.show();
    panel = await openDetails(api, paid.user);
    expect(starts()).toHaveTextContent(label(at(1)));
    expect(starts()).not.toHaveTextContent('بعد');
    expect(panel.getByText('آخر شهر')).toBeInTheDocument();
  });

  it('a loan that starts later keeps its months: with no note in this run, with a condition while no run has it', async () => {
    const api = await setup();
    // As a read gives it: the first and the last month go with the schedule.
    const startsAt = (start: number) => {
      api.car.installments.forEach((item, n) => (item.due_month = at(start + n)));
      Object.assign(api.car, { first_deduction_month: at(start), last_deduction_month: at(start + api.car.installments.length - 1) });
    };
    startsAt(5);
    const inRun = api.show();
    let panel = await openDetails(api, inRun.user);
    const says = (name: string, month: string) => expect(panel.getByText(name).parentElement).toHaveTextContent(label(month));
    says('بداية الخصم', at(5));
    says('آخر شهر', at(16));
    expect(panel.queryByText(/^لا يبدأ خصم الأقساط/)).toBeNull();
    inRun.unmount();
    api.car.payout_run_id = null;
    const waiting = api.show();
    panel = await openDetails(api, waiting.user);
    says('بداية الخصم', at(5));
    says('آخر شهر', at(16));
    expect(panel.getByText(/إن لم يكن أول شهر في جدولها بعد ذلك الشهر، تأخرت الأشهر/)).toBeInTheDocument();
    waiting.unmount();
    startsAt(0);
    panel = await openDetails(api, api.show().user);
    expect(panel.getByText('بداية الخصم').parentElement).toHaveTextContent('بعد شهر المسير الذي يصرفها');
  });

  it('a trial run shows the payout and says that it pays nothing', async () => {
    const api = await setup();
    api.car.payout_run_id = null;
    api.run.is_trial = true;
    calculate(api.payroll, api.run);
    expect(api.car.payout_run_id).toBeNull();
    const { user } = api.show();
    const panel = await openPayouts(api, user);
    expect(panel.getByText('في هذا المسير التجريبي، وهو لا يصرف شيئًا. لا تتغير السلفة نفسها.')).toBeInTheDocument();
    expect(panel.queryByText(/ليست في هذا المسير/)).toBeNull();
  });

  it('a run that is deleted says how many payouts go back to the next one', async () => {
    const api = await setup();
    const { data } = await payrollApi.previewRunDeletion(api.client, api.run.id);
    expect(data).toMatchObject({ loan_payouts: 2 });
    expect(api.car.payout_run_id).toBe(api.run.id);
  });
});

