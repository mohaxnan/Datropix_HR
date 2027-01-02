import { todayCivilDate } from '@datropix/date-utils';
import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, contractOf, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { salariesOf } from '@/mocks/salaryChangeMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { PayslipPage } from '../PayslipPage';
import { comparedCode, formatSar, isBasicPay, itemGroupOf, pricedAfterChange } from '../payrollModel';
import type { PayLine, RunColumn } from '../payrollTypes';
import { columnRule } from './columnRules';
import { inPayOrder } from './runPageModel';

// A salary that changes inside the month, paid from its day (T-0280 S7).
vi.setConfig({ testTimeout: 40_000 });

const permissions = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]);
const BASIC = 'فرق الأيام قبل تغيير الراتب: الراتب الأساسي';
const ALLOWANCES = 'فرق الأيام قبل تغيير الراتب: البدلات';

/** The second employee has another basic salary, housing and other allowances from the 11th on. */
function setup(paid: 'WHOLE_MONTH' | 'FROM_ITS_DAY', moved = 100_000, /** And once more, on the 21st. */ again = 0) {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  db.annualLeave = new Map();
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const who = db.payslips.get(run.id)![1]!.employee_id;
  const contract = contractOf(db, who)!;
  const { basic_salary, housing_allowance, other_allowances } = contract;
  const pay = { basic_salary: basic_salary + moved, housing_allowance: housing_allowance + moved / 4, other_allowances: other_allowances + moved / 10 };
  salariesOf(people).rows.set(contract.id, [
    { no: 1, from: `${run.month}-11`, pay, entered: pay },
    ...(again ? [{ no: 2, from: `${run.month}-21`, pay: { ...pay, basic_salary: pay.basic_salary + again }, entered: { basic_salary: pay.basic_salary + again } }] : []),
  ]);
  run.day_rules = { ...run.day_rules!, salary_change_in_month: paid };
  calculate(db, run);
  window.history.replaceState(null, '', `/payroll/runs/${run.id}`);
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slip = db.payslips.get(run.id)!.find(({ employee_id }) => employee_id === who)!;
  return { client, run, who, slip, before: basic_salary, share: -Math.round((moved * 10) / Number(run.period_end.slice(8))) };
}
const table = () => screen.findByRole('table', { name: /رواتب الموظفين في هذا المسير/ });

beforeEach(() => {
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});

describe('a raise inside the month, paid from its day', () => {
  it('the basic salary is the new one, and the days before stand beside it, below zero', async () => {
    const { client, run, who, slip, share } = setup('FROM_ITS_DAY');
    expect(slip.lines.find(({ code }) => code === 'SALARY_CHANGE_BASIC')).toMatchObject({ amount: share, quantity: 10 });
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    const heads = within(await table()).getAllByRole('columnheader').map((head) => head.textContent ?? '');
    const at = (name: string) => heads.findIndex((head) => head.startsWith(name));
    expect(at(BASIC)).toBe(at('الراتب الأساسي') + 1);
    expect(at(ALLOWANCES)).toBeGreaterThan(at('بدل سكن'));
    expect(document.querySelector(`tr[data-employee="${who}"]`)).toHaveTextContent(formatSar(share));
  });

  it('the drawer of the amount says the days and what the basic salary was on them', async () => {
    const { client, run, who, before, share } = setup('FROM_ITS_DAY');
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    await table();
    await user.click(within(document.querySelector<HTMLElement>(`tr[data-employee="${who}"]`)!).getByRole('button', { name: new RegExp(formatSar(Math.abs(share)).replace('.', '\\.')) }));
    const drawer = within(await screen.findByRole('dialog', { name: BASIC }));
    expect(drawer.getByText(/^الراتب الأساسي الشهري \(10 /).nextSibling).toHaveTextContent(formatSar(before));
    expect(drawer.getAllByText(/^الراتب الأساسي الشهري/)).toHaveLength(2);
    expect(drawer.getByText('المصدر')).toBeInTheDocument();
  });

  it('changed twice in the month: each part of it with its days and its own salary', async () => {
    const { client, run, who, slip, before } = setup('FROM_ITS_DAY', 100_000, 50_000);
    const length = Number(run.period_end.slice(8));
    const line = slip.lines.find(({ code }) => code === 'SALARY_CHANGE_BASIC')!;
    expect(line).toMatchObject({ amount: -Math.round((150_000 * 10 + 50_000 * 10) / length), quantity: 20 });
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    await table();
    await user.click(within(document.querySelector<HTMLElement>(`tr[data-employee="${who}"]`)!).getByRole('button', { name: new RegExp(formatSar(Math.abs(line.amount)).replace('.', '\\.')) }));
    const drawer = within(await screen.findByRole('dialog', { name: BASIC }));
    expect(drawer.getAllByText(/^الراتب الأساسي الشهري/).map((label) => /[\d,]+\.\d{2}/.exec(label.nextSibling?.textContent ?? '')?.[0])).toEqual([before, before + 100_000, before + 150_000].map((one) => formatSar(one)));
  });

  it('paid for the whole month there is no such column', async () => {
    const { client, run } = setup('WHOLE_MONTH');
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    await table();
    expect(screen.queryByText(/^فرق الأيام قبل تغيير الراتب/)).toBeNull();
  });

  it('a cut is above zero; the payslip names both lines, in English too', async () => {
    const { client, run, who, slip } = setup('FROM_ITS_DAY', -40_000);
    expect(slip.lines.filter(({ code }) => code.startsWith('SALARY_CHANGE_')).every(({ amount }) => amount > 0)).toBe(true);
    renderScreen(<PayslipPage runId={run.id} employeeId={who} />, { client, permissions, locale: 'en' });
    expect(await screen.findByRole('row', { name: /^Days before the salary change: basic salary 10 days/ })).toBeInTheDocument();
    expect(screen.getByRole('row', { name: /^Days before the salary change: Housing/ })).toBeInTheDocument();
  });

  it('the payslip says how days and hours are priced, only when it has some', async () => {
    const { client, run, who, slip } = setup('FROM_ITS_DAY');
    const view = renderScreen(<PayslipPage runId={run.id} employeeId={who} />, { client, permissions });
    await screen.findByRole('row', { name: new RegExp(`^${BASIC}`) });
    expect(screen.queryByText(/تؤخذ من أيام الراتب الأقل أولًا/)).toBeNull();
    view.unmount();
    slip.lines.push({ code: 'ABSENCE', kind: 'DEDUCTION', amount: 1000, quantity: 1, unit: 'DAYS', rate_bp: null });
    renderScreen(<PayslipPage runId={run.id} employeeId={who} />, { client, permissions });
    expect(await screen.findByText(/تؤخذ من أيام الراتب الأقل أولًا/)).toBeInTheDocument();
  });
});

describe('its lines in the model', () => {
  const line = (code: string, of_code: string | null = null, over: Partial<PayLine> = {}): PayLine => ({ code, kind: 'EARNING', amount: -1, quantity: 1, unit: 'DAYS', rate_bp: null, of_code, ...over });
  it('belong to their component: in the totals, in the comparison and in the order', () => {
    expect([isBasicPay(line('SALARY_CHANGE_BASIC', 'BASIC')), isBasicPay(line('SALARY_CHANGE_ALLOWANCE', 'HOUSING'))]).toEqual([true, false]);
    // As a column of the run, which has no `of_code`: not among the allowances (q1080-2).
    expect(itemGroupOf({ code: 'SALARY_CHANGE_BASIC', kind: 'EARNING' })).toBeNull();
    expect(itemGroupOf({ code: 'SALARY_CHANGE_ALLOWANCE', kind: 'EARNING' })).toBe('allowances');
    expect([comparedCode(line('SALARY_CHANGE_BASIC', 'BASIC')), comparedCode(line('SALARY_CHANGE_ALLOWANCE', 'HOUSING'))]).toEqual(['BASIC', 'HOUSING']);
    const order = inPayOrder(['SALARY_CHANGE_ALLOWANCE', 'FUEL', 'SALARY_CHANGE_BASIC', 'PAID_LEAVE_BASIC', 'HOUSING', 'BASIC'].map((code) => ({ code, kind: 'EARNING', group: 'FIXED_PAY', name_ar: code, name_en: code }) as RunColumn));
    expect(order.map(({ code }) => code)).toEqual(['BASIC', 'PAID_LEAVE_BASIC', 'SALARY_CHANGE_BASIC', 'HOUSING', 'FUEL', 'SALARY_CHANGE_ALLOWANCE']);
    expect(pricedAfterChange([line('SALARY_CHANGE_BASIC', 'BASIC'), line('OVERTIME')])).toBe(true);
    expect(pricedAfterChange([line('BASIC'), line('OVERTIME')])).toBe(false);
    expect(pricedAfterChange([line('SALARY_CHANGE_BASIC', 'BASIC'), line('WORK_DAYS_ADDED')])).toBe(true);
  });

  it('the sign of a column says where the days before the change are', () => {
    const rules = { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', salary_change_in_month: 'FROM_ITS_DAY' } as const;
    expect(columnRule('EARNING:BASIC', rules)).toContain('basic.changeColumn');
    expect(columnRule('EARNING:BASIC', rules, undefined, () => false)).not.toContain('basic.changeColumn');
    // An allowance that a formula gives has its days before the change in the same column.
    expect(columnRule('EARNING:FUEL', rules, 'formula')).toEqual(['allowance.formula', 'allowance.changeColumn']);
    expect(columnRule('EARNING:FUEL', { ...rules, salary_change_in_month: 'WHOLE_MONTH' }, 'formula')).toEqual(['allowance.formula']);
    expect(columnRule('basic', rules)).toContain('change.inside');
    expect(columnRule('basic', { ...rules, salary_change_in_month: 'WHOLE_MONTH' })).not.toContain('change.inside');
    expect(columnRule('EARNING:SALARY_CHANGE_BASIC', rules)).toEqual(['change.basic', 'change.calendar']);
    expect(columnRule('EARNING:SALARY_CHANGE_ALLOWANCE', { ...rules, proration: 'DAY_BASIS' })).toEqual(['change.allowances', 'change.thirty', 'change.formula']);
  });
});
