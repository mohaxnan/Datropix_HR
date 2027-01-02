import { todayCivilDate } from '@datropix/date-utils';
import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { formatSar } from '../payrollModel';
import { PayrollRunPage } from '../PayrollRunPage';
import type { Payslip, PayrollRun } from '../payrollTypes';
import { joinerSteps } from './joinerModel';

// The drawer of what a new employee is not paid for the days before he started (T-0278).
vi.setConfig({ testTimeout: 40_000 });

const permissions = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]);
const TITLE = 'فرق تناسب الموظف الجديد';
const DAYS = 9;

beforeEach(() => {
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});

/** The first and the third employee started on the tenth of the month. */
function setup() {
  const people = createPeopleDb({ count: 5 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const [who, , other] = people.employees.map(({ id }) => id);
  db.daysBeforeJoining = new Map([[who!, DAYS], [other!, DAYS]]);
  run.day_rules = { ...run.day_rules!, joiner_difference: 'OWN_LINES' };
  calculate(db, run);
  window.history.replaceState(null, '', `/payroll/runs/${run.id}`);
  const slipOf = (id: string) => db.payslips.get(run.id)!.find(({ employee_id }) => employee_id === id)!;
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { run, slip: slipOf(who!), next: slipOf(other!), show: (locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }) };
}
const differences = (slip: Payslip) => slip.lines.filter(({ code }) => code.startsWith('JOINER_DIFFERENCE'));
const sum = (slip: Payslip) => differences(slip).reduce((all, { amount }) => all + amount, 0);
const cell = (slip: Payslip, amount: number) =>
  within(document.querySelector<HTMLElement>(`tr[data-employee="${slip.employee_id}"]`)!).getByRole('button', { name: new RegExp(formatSar(amount).replace('.', '\\.')) });

describe('the drawer of the days before joining', () => {
  it('says the whole of it from either column: since when, the days, each item, and the calculation', async () => {
    const { run, slip, show } = setup();
    const { user } = show();
    await screen.findByRole('table', { name: /^رواتب الموظفين في هذا المسير/ });
    const [basic, ...allowances] = differences(slip);
    await user.click(cell(slip, basic!.amount));
    const drawer = within(await screen.findByRole('dialog', { name: TITLE }));
    const total = formatSar(sum(slip));
    expect(drawer.getByText(`إجمالي ${TITLE}`).parentElement).toHaveTextContent(total);
    expect(drawer.getByText(/^نصيب هذا العمود منه/)).toHaveTextContent(formatSar(basic!.amount));
    const fact = (name: string) => drawer.getByText(name).parentElement!;
    expect(fact('تاريخ المباشرة')).toHaveTextContent(/10/);
    expect(fact('الأيام قبل المباشرة')).toHaveTextContent('9 أيام');
    expect(fact('الأجر الشهري الكامل')).toHaveTextContent(formatSar(slip.facts.employment!.monthly_wage));
    const table = within(drawer.getByRole('table', { name: /^ما لا يُدفع من كل بند/ }));
    expect(table.getByRole('row', { name: /^الراتب الأساسي/ })).toHaveTextContent(formatSar(basic!.amount));
    expect(table.getByRole('row', { name: /^بدل سكن/ })).toHaveTextContent(formatSar(allowances.find(({ of_code }) => of_code === 'HOUSING')!.amount));
    expect(table.getByRole('row', { name: /^المجموع/ })).toHaveTextContent(total);
    const how = within(drawer.getByRole('region', { name: 'طريقة الحساب' }));
    expect(how.getAllByRole('listitem')[2]).toHaveTextContent(`÷ ${Number(run.period_end.slice(8))} × ${DAYS} =`);
    await user.keyboard('{Escape}');

    await user.click(cell(slip, allowances.reduce((all, { amount }) => all + amount, 0)));
    expect(within(await screen.findByRole('dialog', { name: new RegExp(`^${TITLE}`) })).getByText(`إجمالي ${TITLE}`).parentElement).toHaveTextContent(total);
  });

  it('old look: the next person with an amount below zero is one step away', async () => {
    const { slip, next, show } = setup();
    const { user } = show();
    await screen.findByRole('table', { name: /^رواتب الموظفين في هذا المسير/ });
    await user.click(screen.getByRole('switch', { name: 'جدول الرواتب الجديد' }));
    await user.click(cell(slip, differences(slip)[0]!.amount));
    await user.click(within(await screen.findByRole('dialog', { name: TITLE })).getByRole('button', { name: 'الموظف التالي' }));
    expect(within(screen.getByRole('dialog', { name: TITLE })).getByText(`إجمالي ${TITLE}`).parentElement).toHaveTextContent(formatSar(sum(next)));
  });

  it('English', async () => {
    const { slip, show } = setup();
    const { user } = show('en');
    await screen.findByRole('table', { name: /^Employee pay in this run/ });
    await user.click(cell(slip, differences(slip)[0]!.amount));
    const drawer = within(await screen.findByRole('dialog', { name: 'New joiner proration' }));
    expect(drawer.getByText('Start date')).toBeInTheDocument();
    expect(drawer.getByRole('region', { name: 'How it is calculated' })).toHaveTextContent('Full monthly pay');
  });
});

describe('the figures of the calculation', () => {
  const payslip = (amounts: number[], quantity = 10) =>
    ({
      lines: amounts.map((amount, index) => ({ code: index === 0 ? 'JOINER_DIFFERENCE_BASIC' : 'JOINER_DIFFERENCE_ALLOWANCE', kind: 'EARNING', amount, quantity, unit: 'DAYS', rate_bp: null })),
      facts: { employment: { first_day: '2026-01-11', last_day: '2026-01-31', monthly_wage: 900_000 } },
    }) as unknown as Payslip;
  const run = (day_rules: Partial<NonNullable<PayrollRun['day_rules']>>) => ({ period_end: '2026-01-31', day_rules: { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', ...day_rules } as PayrollRun['day_rules'] });

  it('are told when they give the amount of the server, by the calendar or by 30 days', () => {
    expect(joinerSteps(payslip([-193_548, -96_774]), run({}))).toEqual({ monthly: 900_000, of: 31, days: 10, amount: -290_322 });
    expect(joinerSteps(payslip([-200_000, -100_000]), run({ proration: 'DAYS_BEFORE_JOINING' }))).toMatchObject({ of: 30, amount: -300_000 });
  });

  it('are not told when they do not, when the rule is another one, or when something is not sent', () => {
    expect(joinerSteps(payslip([-193_548, -90_000]), run({}))).toBeNull();
    expect(joinerSteps(payslip([-200_000, -100_000]), run({ proration: 'BY_PARTS' }))).toBeNull();
    expect(joinerSteps({ ...payslip([-290_322]), facts: {} as Payslip['facts'] }, run({}))).toBeNull();
    expect(joinerSteps(payslip([-290_322]), { ...run({}), day_rules: undefined })).toBeNull();
  });
});
