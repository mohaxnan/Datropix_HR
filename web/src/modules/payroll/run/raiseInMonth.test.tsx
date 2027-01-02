import { todayCivilDate } from '@datropix/date-utils';
import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, contractOf, createPayrollDb, createPayrollHandlers, type PayrollDb } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { salariesOf } from '@/mocks/salaryChangeMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { PayslipPage } from '../PayslipPage';
import { comparedCode, formatSar, isBasicPay, itemGroupOf, pricedAfterChange } from '../payrollModel';
import type { PayLine, RunColumn } from '../payrollTypes';
import { changesBehind, recordsOf } from './changesInMonth';
import { columnRule } from './columnRules';
import { inPayOrder } from './runPageModel';

// A salary that changes inside the month, paid from its day (T-0280 S7).
vi.setConfig({ testTimeout: 40_000 });

const permissions = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]);
const BASIC = 'تسوية زيادة الرواتب بأثر رجعي';
const ALLOWANCES = 'تسوية زيادة الرواتب بأثر رجعي: البدلات';

/** The second employee has another basic salary, housing and other allowances from the 11th on. */
function setup(paid: 'WHOLE_MONTH' | 'FROM_ITS_DAY', moved = 100_000, /** And once more, on the 21st. */ again = 0, records?: PayrollDb['salaryRecords']) {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  db.annualLeave = new Map();
  db.salaryRecords = records;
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
  return { client, db, people, run, who, slip, before: basic_salary, share: -Math.round((moved * 10) / Number(run.period_end.slice(8))) };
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

  async function openDrawer(api: ReturnType<typeof setup>, amount: number) {
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions });
    await table();
    await user.click(within(document.querySelector<HTMLElement>(`tr[data-employee="${api.who}"]`)!).getByRole('button', { name: new RegExp(formatSar(Math.abs(amount)).replace('.', '\\.')) }));
    return within(await screen.findByRole('dialog', { name: BASIC }));
  }
  const figures = (row: HTMLElement) => within(row).getAllByRole('cell').map((cell) => /[\d,]+\.\d{2}/.exec(cell.textContent ?? '')?.[0]);

  it('the drawer of the amount says from which day, from how much to how much, and who entered it and why', async () => {
    const api = setup('FROM_ITS_DAY', 100_000, 0, (_, { items }) => [
      { codes: items.map(({ code }) => code), changed_by: { id: 'a', employee_code: 'E9', full_name_ar: 'مدير تجريبي', full_name_en: 'Test Manager' }, changed_at: '2026-11-02T09:00:00Z', reason: 'زيادة تجريبية', history_event_id: null },
    ]);
    const drawer = await openDrawer(api, api.share);
    const changes = within(drawer.getByRole('region', { name: 'تغييرات الراتب في هذا الشهر' }));
    expect(changes.getByText('أيامه قبل هذا التغيير: 10 أيام')).toBeInTheDocument();
    expect(figures(changes.getByRole('row', { name: /^الراتب الأساسي/ }))).toEqual([formatSar(api.before), formatSar(api.before + 100_000)]);
    expect(await changes.findByText('مدير تجريبي')).toBeInTheDocument();
    expect(changes.getByText('زيادة تجريبية')).toBeInTheDocument();
    // He entered all of it: the items are not named once more.
    expect(changes.queryByText(/^أدخل:/)).toBeNull();
    expect(drawer.queryByText('لا يوجد سجل لهذا المبلغ في هذا المسير.')).toBeNull();
    expect(drawer.getByText('المصدر')).toBeInTheDocument();
  });

  it('two people entered parts of it: each with his own; what no salary change entered has nobody', async () => {
    const api = setup('FROM_ITS_DAY', 100_000, 0, () => [
      { codes: ['BASIC'], changed_by: null, changed_at: '2026-11-02T09:00:00Z', reason: null, history_event_id: null },
      { codes: ['HOUSING'], changed_by: { id: 'a', employee_code: 'E9', full_name_ar: 'مدير تجريبي', full_name_en: 'Test Manager' }, changed_at: '2026-11-03T09:00:00Z', reason: null, history_event_id: null },
    ]);
    const drawer = await openDrawer(api, api.share);
    expect(await drawer.findByText('أدخل: الراتب الأساسي')).toBeInTheDocument();
    expect(drawer.getByText('مستخدم بلا ملف موظف')).toBeInTheDocument();
    expect(drawer.getByText(/^أدخل: بدل (ال)?سكن$/)).toBeInTheDocument();
    expect(drawer.queryByText(/^أدخل: .*بدلات أخرى/)).toBeNull();
  });

  it('who entered it could not be read: the amounts stay, and it can be read again', async () => {
    const api = setup('FROM_ITS_DAY', 100_000, 0, () => [{ codes: ['BASIC', 'HOUSING', 'OTHER'], changed_by: null, changed_at: '2026-11-02T09:00:00Z', reason: null, history_event_id: null }]);
    let lost = true;
    const client = createMockApiClient([http.get('*/v1/payroll/runs/:run/payslips/:employee', () => (lost ? HttpResponse.error() : undefined)), ...createPeopleHandlers(api.people), ...createPayrollHandlers(api.db)]);
    const drawer = await openDrawer({ ...api, client }, api.share);
    const changes = within(drawer.getByRole('region', { name: 'تغييرات الراتب في هذا الشهر' }));
    expect(await changes.findByRole('alert')).toBeInTheDocument();
    expect(changes.getByRole('row', { name: /^الراتب الأساسي/ })).toBeInTheDocument();
    lost = false;
    await userEvent.click(changes.getByRole('button'));
    expect(await changes.findByText('مستخدم بلا ملف موظف')).toBeInTheDocument();
  });

  it('changed twice in the month: each change with its days and its own salary', async () => {
    const api = setup('FROM_ITS_DAY', 100_000, 50_000);
    const length = Number(api.run.period_end.slice(8));
    const line = api.slip.lines.find(({ code }) => code === 'SALARY_CHANGE_BASIC')!;
    expect(line).toMatchObject({ amount: -Math.round((150_000 * 10 + 50_000 * 10) / length), quantity: 20 });
    const drawer = await openDrawer(api, line.amount);
    expect(drawer.getAllByRole('row', { name: /^الراتب الأساسي/ }).map(figures)).toEqual([[api.before, api.before + 100_000], [api.before + 100_000, api.before + 150_000]].map((pair) => pair.map((one) => formatSar(one))));
    // The days of the second one count since the first (q1126-2).
    expect(drawer.getAllByText(/^أيامه قبل هذا التغيير: /)).toHaveLength(1);
    expect(drawer.getAllByText(/^من التغيير الذي قبله إلى هذا التغيير: /)).toHaveLength(1);
  });

  it('a payslip that does not name its changes says the salary of each part of the month, as before', async () => {
    const api = setup('FROM_ITS_DAY');
    delete api.slip.facts.salary_changes;
    const drawer = await openDrawer(api, api.share);
    expect(drawer.getByText(/^الراتب الأساسي الشهري \(10 /).nextSibling).toHaveTextContent(formatSar(api.before));
    expect(drawer.queryByRole('region', { name: 'تغييرات الراتب في هذا الشهر' })).toBeNull();
  });

  it('paid for the whole month there is no such column', async () => {
    const { client, run } = setup('WHOLE_MONTH');
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    await table();
    expect(screen.queryByText(/^تسوية زيادة الرواتب بأثر رجعي/)).toBeNull();
  });

  it('with a cut in the run the column and the drawer do not speak of an increase (q1145-2)', async () => {
    const api = setup('FROM_ITS_DAY', -40_000);
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions });
    const heads = within(await table()).getAllByRole('columnheader').map((head) => head.textContent ?? '');
    expect(heads.some((head) => head.startsWith('تسوية تغيير الراتب'))).toBe(true);
    expect(heads.some((head) => head.startsWith(BASIC))).toBe(false);
    await user.click(within(document.querySelector<HTMLElement>(`tr[data-employee="${api.who}"]`)!).getByRole('button', { name: new RegExp(formatSar(api.share).replace('.', '\\.')) }));
    expect(await screen.findByRole('dialog', { name: 'تسوية تغيير الراتب' })).toBeInTheDocument();
  });

  it('a cut is above zero; the payslip names both lines, in English too', async () => {
    const { client, run, who, slip } = setup('FROM_ITS_DAY', -40_000);
    expect(slip.lines.filter(({ code }) => code.startsWith('SALARY_CHANGE_')).every(({ amount }) => amount > 0)).toBe(true);
    renderScreen(<PayslipPage runId={run.id} employeeId={who} />, { client, permissions, locale: 'en' });
    expect(await screen.findByRole('row', { name: /^Salary change adjustment 10 days/ })).toBeInTheDocument();
    expect(screen.getByRole('row', { name: /^Salary change adjustment: Housing/ })).toBeInTheDocument();
    expect(screen.queryByText(/increase/)).toBeNull();
  });

  it('the payslip says how days and hours are priced, only when it has some', async () => {
    const { client, run, who, slip } = setup('FROM_ITS_DAY');
    const view = renderScreen(<PayslipPage runId={run.id} employeeId={who} />, { client, permissions });
    await screen.findByRole('row', { name: new RegExp(`^${BASIC} 10`) });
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
    expect(columnRule('EARNING:SALARY_CHANGE_ALLOWANCE', { ...rules, proration: 'DAY_BASIS' })).toEqual(['change.allowances', 'change.share', 'change.formula']);
    expect(columnRule('EARNING:SALARY_CHANGE_BASIC', { ...rules, proration: 'BY_PARTS' })).toEqual(['change.basic', 'change.share']);
  });

  it('a change belongs to the items it moved, and its author only to the same amounts', () => {
    const change = { effective_from: '2026-12-11', days: 10, days_without_contract: 0, monthly_wage_before: 10, monthly_wage_now: 20, items: [{ code: 'FUEL', name_ar: 'وقود', name_en: 'Fuel', before: 10, now: 20 }], recorded: [] };
    const facts = { salary_changes: [change] };
    expect(changesBehind(facts, [line('SALARY_CHANGE_ALLOWANCE', 'FUEL')])).toHaveLength(1);
    expect(changesBehind(facts, [line('FUEL')])).toHaveLength(1);
    expect(changesBehind(facts, [line('BASIC')])).toHaveLength(0);
    expect(changesBehind({}, [line('BASIC')])).toHaveLength(0);
    const record = { codes: ['FUEL'], changed_by: null, changed_at: '2026-12-01T09:00:00Z', reason: null, history_event_id: null };
    const read = (now: number) => ({ facts: { salary_changes: [{ ...change, items: [{ ...change.items[0]!, now }], recorded: [record] }] } }) as unknown as Parameters<typeof recordsOf>[0];
    expect(recordsOf(read(20), change)).toEqual([record]);
    expect(recordsOf(read(30), change)).toEqual([]);
    // The list of the run does not name an allowance outside the company's list, the one payslip does (q1126-1).
    const unnamed = { ...change, items: [{ ...change.items[0]!, name_ar: null, name_en: null }] };
    expect(recordsOf(read(20), unnamed)).toEqual([record]);
  });
});
