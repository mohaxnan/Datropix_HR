import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers, runColumnsOf } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { todayCivilDate } from '@datropix/date-utils';
import { PayrollRunPage } from '../PayrollRunPage';
import { fileColumns } from '../amountParts';
import { formatSar, isBasicPay, itemKey, payslipColumns } from '../payrollModel';
import type { PayLine, Payslip } from '../payrollTypes';
import { DEFAULT_VIEW, isItemColumn, saveView } from '../tableView';

// Pay of earlier months in the salary and the allowances (T-0278): one code, up to three columns.
vi.setConfig({ testTimeout: 40_000 });
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));
const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);

type Part = NonNullable<PayLine['column_part']>;
const pay = (amount: number, part: Part | null, code = 'EARLIER_MONTH_PAY'): PayLine => ({ code, kind: 'EARNING', amount, quantity: null, unit: null, rate_bp: null, ...(part ? { column_part: part } : {}) });
const give = (slip: Payslip, run: { gross_total: number; net_total: number }, ...lines: PayLine[]) => {
  const sum = lines.reduce((total, { amount }) => total + amount, 0);
  slip.lines.push(...lines);
  slip.gross_amount += sum;
  slip.net_amount += sum;
  run.gross_total += sum;
  run.net_total += sum;
};
const PARTED = [pay(50_000, 'BASIC'), pay(20_000, 'ALLOWANCES'), pay(7_000, null), pay(11_000, 'BASIC', 'CORRECTION_ADDED'), pay(3_000, 'ALLOWANCES', 'CORRECTION_ADDED')];

function setup({ now = PARTED, then = [], unread = false }: { now?: PayLine[]; then?: PayLine[]; /** The columns of this run cannot be read. */ unread?: boolean } = {}) {
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const slip = db.payslips.get(run.id)![0]!;
  give(slip, run, ...now);
  const last = db.runs.filter((one) => one.status === 'LOCKED' && one.month < run.month && one.legal_entity_id === run.legal_entity_id).sort((a, b) => b.month.localeCompare(a.month))[0]!;
  if (then.length > 0) give(db.payslips.get(last.id)![0]!, last, ...then);
  const read: string[] = [];
  const spy = http.get('*/v1/payroll/runs/:run/columns', ({ params }) => {
    read.push(String(params.run));
    return unread && params.run === run.id ? HttpResponse.error() : undefined;
  });
  const client = createMockApiClient([spy, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const show = (locale: 'ar' | 'en' = 'ar') => renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunPage runId={run.id} /></ThemeScopeProvider>, { client, permissions: HR, locale });
  return { db, run, slip, last, read, show };
}
const table = () => screen.findByRole('table', { name: /رواتب الموظفين|Employee salaries|salaries/i });
const cell = (slip: Payslip, column: string) => document.querySelector(`tr[data-employee="${slip.employee_id}"] [data-column="${column}"]`) ?? document.querySelectorAll(`tr[data-employee="${slip.employee_id}"] > *`)[[...document.querySelectorAll('thead tr:last-child > *')].findIndex((head) => head.getAttribute('data-column') === column)]!;
const columns = () => [...document.querySelectorAll('thead [data-column]')].map((head) => head.getAttribute('data-column')!);

describe('the pay of earlier months', () => {
  it('has a column in the salary, one in the allowances, and stays among the additions without a part', async () => {
    const api = setup();
    api.show();
    await table();
    await waitFor(() => expect(columns()).toContain('EARNING:EARLIER_MONTH_PAY/BASIC'));
    const at = (id: string) => columns().indexOf(id);
    const order = ['EARNING:BASIC', 'EARNING:EARLIER_MONTH_PAY/BASIC', 'EARNING:CORRECTION_ADDED/BASIC', 'EARNING:HOUSING', 'EARNING:EARLIER_MONTH_PAY/ALLOWANCES', 'EARNING:CORRECTION_ADDED/ALLOWANCES', 'allowanceTotal', 'EARNING:EARLIER_MONTH_PAY', 'additionTotal'];
    expect([...order].sort((a, b) => at(a) - at(b))).toEqual(order);
    expect(order.every((id) => at(id) >= 0)).toBe(true);
    for (const line of PARTED) expect(cell(api.slip, itemKey(line)), itemKey(line)).toHaveTextContent(new RegExp(`^${formatSar(line.amount).replace('.', '\\.')}`));
    // The server's own words say which part it is.
    const names = ['BASIC', 'ALLOWANCES'].map((part) => document.querySelector(`[data-column="EARNING:CORRECTION_ADDED/${part}"]`)!.textContent);
    expect(names[0]).toContain('الراتب الأساسي');
    expect(names[1]).toContain('البدلات');
    // The last row: each column its own sum.
    const foot = document.querySelectorAll('tfoot tr > *');
    const heads = [...document.querySelectorAll('thead tr:last-child > *')].map((head) => head.getAttribute('data-column'));
    for (const line of PARTED) expect(foot[heads.indexOf(itemKey(line))]).toHaveTextContent(new RegExp(`^${formatSar(line.amount).replace('.', '\\.')}`));
  });

  it('opens the amount of its own column alone', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await waitFor(() => expect(columns()).toContain('EARNING:EARLIER_MONTH_PAY/BASIC'));
    await user.click(within(cell(api.slip, 'EARNING:EARLIER_MONTH_PAY/BASIC') as HTMLElement).getByRole('button', { name: /^500\.00/ }));
    const drawer = await screen.findByRole('dialog');
    expect(drawer).toHaveTextContent('500.00');
    expect(drawer).not.toHaveTextContent('200.00');
    expect(drawer).not.toHaveTextContent('770.00');
  });

  it('two lines of one part have the name of their column in the drawer of the old look, not the one of another part (q1196-3)', async () => {
    const named = (amount: number, part: Part | null, name: string): PayLine => ({ ...pay(amount, part, 'CORRECTION_ADDED'), name_ar: name, name_en: name });
    const api = setup({ now: [named(1_000, 'ALLOWANCES', 'زيادة السكن'), named(2_000, 'ALLOWANCES', 'زيادة النقل'), named(4_000, null, 'ساعات'), named(5_000, null, 'أيام')] });
    saveView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const { user } = api.show();
    await table();
    await waitFor(() => expect(columns()).toContain('EARNING:CORRECTION_ADDED/ALLOWANCES'));
    await user.click(document.querySelector<HTMLElement>(`tr[data-employee="${api.slip.employee_id}"] [data-person-button]`)!);
    const drawer = within(await screen.findByRole('dialog'));
    const row = (amount: string) => drawer.getAllByRole('button').find((one) => one.textContent!.includes(amount) && one.closest('li'))!;
    expect(row('30.00')).toHaveTextContent('البدلات');
    expect(row('90.00')).not.toHaveTextContent('البدلات');
    await user.click(row('30.00'));
    expect(await screen.findByRole('dialog', { name: /البدلات/ })).toHaveTextContent('30.00');
  });

  it('a payslip calculated before has one column, among the additions', async () => {
    const api = setup({ now: [pay(77_000, null)] });
    api.show();
    await table();
    await waitFor(() => expect(columns()).toContain('EARNING:EARLIER_MONTH_PAY'));
    expect(columns().filter((id) => id.includes('/'))).toEqual([]);
  });

  it('is basic pay by its part, and goes to the file with it', () => {
    expect(isBasicPay(PARTED[0]!)).toBe(true);
    expect(isBasicPay(PARTED[1]!)).toBe(false);
    expect(payslipColumns({ lines: PARTED, net_amount: 0 } as unknown as Payslip)).toMatchObject({ basic: 61_000, allowances: 30_000 });
    const ids = PARTED.map(itemKey);
    expect(ids.every(isItemColumn)).toBe(true);
    expect(isItemColumn('EARNING:EARLIER_MONTH_PAY/OTHER')).toBe(false);
    expect(fileColumns(ids.filter(isItemColumn))).toEqual(PARTED.map(({ code, kind, column_part: part }) => ({ column: 'ITEM', code, kind, ...(part ? { part } : {}) })));
  });

  it('the server\'s sums follow: the salary holds the parts, the additions the rest', () => {
    const { db, run, slip } = setup();
    const before = slip.lines.slice(0, -PARTED.length);
    const totals = runColumnsOf(db, run.id, [slip]).totals;
    expect(totals.fixed_pay).toBe(before.filter(({ kind, code }) => kind === 'EARNING' && code !== 'OVERTIME').reduce((sum, { amount }) => sum + amount, 0) + 84_000);
    expect(totals.fixed_pay! + totals.additions!).toBe(totals.gross);
  });
});

describe('against the last run (q1198-3)', () => {
  const change = async (key: string) => {
    const region = await screen.findByRole('region', { name: /إجماليات المسير|Run totals/ });
    return waitFor(() => region.querySelector(`[data-tile="${key}"] [data-change]`)!);
  };

  it('a run that has that pay among its additions is no measure for the salary and the additions; for the rest it is', async () => {
    const api = setup({ then: [pay(90_000, null)] });
    api.show();
    await waitFor(async () => expect(await change('earnings')).toHaveAttribute('title', expect.stringContaining('يُعد أجر الأشهر السابقة من الإضافات')));
    for (const key of ['earnings', 'additions']) expect(await change(key)).toHaveTextContent(/^—/);
    expect(await change('deductions')).toHaveTextContent(/%/);
    expect(await change('cost')).toHaveTextContent(/%/);
    expect(api.read).toContain(api.last.id);
  });

  it('with parts of its own, or without that pay, it is compared', async () => {
    for (const then of [[pay(90_000, 'BASIC')], []]) {
      const { unmount } = setup({ then }).show();
      await waitFor(async () => expect(await change('earnings')).toHaveTextContent(/%/));
      unmount();
    }
  });

  it('without the columns of this run the salary and the additions are not compared, and it says why (q1196-2)', async () => {
    for (const then of [[pay(90_000, null)], []]) {
      const { unmount } = setup({ then, unread: true }).show();
      await waitFor(async () => expect(await change('earnings')).toHaveAttribute('title', expect.stringMatching(/^بنود هذا المسير غير معروفة الآن، فلا يُقارن هذا المبلغ بمسير/)));
      for (const key of ['earnings', 'additions']) expect(await change(key)).toHaveTextContent(/^— بنود هذا المسير/);
      for (const key of ['deductions', 'cost']) expect(await change(key)).toHaveTextContent(/%/);
      unmount();
    }
  });

  it('the last run is not read for it when this run has no such column', async () => {
    const api = setup({ now: [], then: [pay(90_000, null)] });
    api.show();
    await waitFor(async () => expect(await change('earnings')).toHaveTextContent(/%/));
    expect(api.read).not.toContain(api.last.id);
  });
});
