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
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import type { RunColumn } from '../payrollTypes';
import { PayslipPage } from '../PayslipPage';
import { inPayOrder } from './runPageModel';

// The days of annual leave in columns of their own (T-0280 S7 b).
vi.setConfig({ testTimeout: 40_000 });

const permissions = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]);
const BASIC = 'تسوية راتب الإجازة';
const ALLOWANCES = 'بدلات تداخل الإجازات';

/** The second employee is on leave for three days and a half. */
function setup(shown: 'IN_PAY' | 'OWN_LINES') {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const before = structuredClone(db.payslips.get(run.id)!);
  const who = before[1]!.employee_id;
  db.annualLeave = new Map([[who, 350]]);
  run.day_rules = { ...run.day_rules!, paid_leave_difference: shown };
  calculate(db, run);
  window.history.replaceState(null, '', `/payroll/runs/${run.id}`);
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slip = db.payslips.get(run.id)!.find(({ employee_id }) => employee_id === who)!;
  return { client, run, who, slip, was: before[1]! };
}
const table = () => screen.findByRole('table', { name: /رواتب الموظفين في هذا المسير/ });

beforeEach(() => {
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});

describe('the days of annual leave, shown apart', () => {
  it('stand beside the basic salary and after the allowances, and no total moves', async () => {
    const { client, run, who, slip, was } = setup('OWN_LINES');
    expect([slip.gross_amount, slip.net_amount]).toEqual([was.gross_amount, was.net_amount]);
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    const heads = within(await table()).getAllByRole('columnheader').map((head) => head.textContent ?? '');
    const at = (name: string) => heads.findIndex((head) => head.startsWith(name));
    expect(at(BASIC)).toBe(at('الراتب الأساسي') + 1);
    expect(at(ALLOWANCES)).toBeGreaterThan(at('بدل سكن'));
    const basic = slip.lines.find(({ code }) => code === 'PAID_LEAVE_BASIC')!.amount;
    expect(document.querySelector(`tr[data-employee="${who}"]`)).toHaveTextContent(formatSar(basic));
  });

  it('the drawer of the amount says the days, half a day too, and the share of each allowance', async () => {
    const { client, run, who, slip } = setup('OWN_LINES');
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    await table();
    const lines = slip.lines.filter(({ code }) => code === 'PAID_LEAVE_ALLOWANCE');
    expect(lines.length).toBeGreaterThan(1);
    const sum = lines.reduce((all, { amount }) => all + amount, 0);
    const row = within(document.querySelector<HTMLElement>(`tr[data-employee="${who}"]`)!);
    await user.click(row.getByRole('button', { name: new RegExp(formatSar(sum).replace('.', '\\.')) }));
    const drawer = within(await screen.findByRole('dialog', { name: ALLOWANCES }));
    expect(drawer.getByText('3.5 يوم')).toBeInTheDocument();
    expect(drawer.getByText('بدلات تداخل الإجازات: بدل سكن')).toBeInTheDocument();
  });

  it('names the source of a sum from one place, and none for a sum from several (q1066-7)', async () => {
    const { client, run, who, slip } = setup('OWN_LINES');
    // One of the allowances is a component of his, not of the contract.
    slip.lines.find(({ code }) => code === 'PAID_LEAVE_ALLOWANCE')!.of_code = 'FUEL';
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    await table();
    const open = async (code: string) => {
      const sum = slip.lines.filter((line) => line.code === code).reduce((all, { amount }) => all + amount, 0);
      await user.click(within(document.querySelector<HTMLElement>(`tr[data-employee="${who}"]`)!).getByRole('button', { name: new RegExp(formatSar(sum).replace('.', '\\.')) }));
      return within(await screen.findByRole('dialog'));
    };
    expect((await open('PAID_LEAVE_ALLOWANCE')).queryByText('المصدر')).toBeNull();
    await user.keyboard('{Escape}');
    expect((await open('PAID_LEAVE_BASIC')).getByText('المصدر')).toBeInTheDocument();
  });

  it('the summary and the report have them where the table has them (q1066-5)', () => {
    const column = (code: string) => ({ code, kind: 'EARNING', group: 'FIXED_PAY', name_ar: code, name_en: code }) as RunColumn;
    const order = inPayOrder(['JOINER_DIFFERENCE_ALLOWANCE', 'PAID_LEAVE_ALLOWANCE', 'FUEL', 'PAID_LEAVE_BASIC', 'JOINER_DIFFERENCE_BASIC', 'HOUSING', 'BASIC'].map(column));
    expect(order.map(({ code }) => code)).toEqual(['BASIC', 'JOINER_DIFFERENCE_BASIC', 'PAID_LEAVE_BASIC', 'HOUSING', 'FUEL', 'JOINER_DIFFERENCE_ALLOWANCE', 'PAID_LEAVE_ALLOWANCE']);
  });

  it('no column of them while they are in the pay', async () => {
    const { client, run } = setup('IN_PAY');
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
    await table();
    expect(screen.queryByText(new RegExp('^الإجازة السنوية:'))).toBeNull();
  });

  it('the payslip names each, in both languages', async () => {
    const { client, run, who } = setup('OWN_LINES');
    const view = renderScreen(<PayslipPage runId={run.id} employeeId={who} />, { client, permissions });
    expect(within(await screen.findByRole('row', { name: new RegExp(`^${BASIC}`) })).getByText('3.5 يوم')).toBeInTheDocument();
    view.unmount();
    renderScreen(<PayslipPage runId={run.id} employeeId={who} />, { client, permissions, locale: 'en' });
    expect(await screen.findByRole('row', { name: /^Leave salary adjustment 3\.5 days/ })).toBeInTheDocument();
    expect(screen.getByRole('row', { name: /^Overlapping leave allowances: Housing/ })).toBeInTheDocument();
  });
});
