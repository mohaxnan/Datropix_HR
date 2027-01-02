import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import type { Band, GroupedItems } from '../groupedTable';
import { PayrollRunPage } from '../PayrollRunPage';
import { DEFAULT_VIEW, type ColumnId, loadView, viewKey } from '../tableView';
import { allItems } from './allItems';
import { emptyFor, withoutEmpty } from './emptyColumns';
import { customise, headText, saveView } from './runPageTestKit';

// The old look has a column only for what somebody has, also after a search; the new look has every item (T-0278).
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const TABLE = { name: /^رواتب الموظفين في هذا المسير/ };

beforeEach(() => {
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
});

/** The first employee has a bonus, the second a fine. */
function setup(design: 'old' | 'new', nothingSent = false) {
  window.localStorage.setItem(viewKey('member-1'), JSON.stringify({ ...DEFAULT_VIEW, since: 13, design }));
  const people = createPeopleDb({ count: 5 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const slips = db.payslips.get(run.id)!;
  const give = (at: number, code: string, kind: 'EARNING' | 'DEDUCTION') => {
    const slip = slips[at]!;
    slip.lines.push({ code, kind, amount: 10_000, quantity: null, unit: null, rate_bp: null });
    if (kind === 'EARNING') slip.gross_amount += 10_000;
    else slip.deduction_amount += 10_000;
    slip.net_amount += kind === 'EARNING' ? 10_000 : -10_000;
  };
  give(0, 'BONUS', 'EARNING');
  give(1, 'TRAFFIC_FINE', 'DEDUCTION');
  window.history.replaceState(null, '', `/payroll/runs/${run.id}`);
  if (nothingSent) for (const slip of slips) slip.lines = [];
  const client = createMockApiClient([...(nothingSent ? [http.get('*/v1/payroll/runs/:runId/columns', () => HttpResponse.error())] : []), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const names = slips.map(({ employee_id }) => people.employees.find(({ id }) => id === employee_id)!.full_name_ar);
  return { names, ...renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR }) };
}
const rows = () => within(screen.getByRole('table', TABLE)).getAllByRole('row');
const bands = () => within(rows()[0]!).getAllByRole('columnheader').map(({ textContent }) => textContent);
const heads = () => within(rows()[1]!).getAllByRole('columnheader').map(headText);

describe('columns nobody has', () => {
  it('old look: not there from the start; what somebody has is', async () => {
    setup('old');
    await waitFor(() => expect(heads()).toContain('مكافأة'));
    expect(heads()).toEqual(expect.arrayContaining(['الراتب الأساسي', 'مخالفة مرورية', 'إجمالي الإضافات', 'إجمالي الخصومات']));
    for (const name of ['عمولة', 'غياب', 'تأخير', 'فاتورة هاتف']) expect(heads()).not.toContain(name);
    // Every row has one cell for each head.
    expect(new Set(rows().slice(2).map((row) => row.children.length))).toEqual(new Set([heads().length]));
  });

  it('old look: a search leaves the columns of those it found, and a group nobody of them has goes', async () => {
    const { user, names } = setup('old');
    await waitFor(() => expect(bands()).toContain('الإضافات'));
    await user.type(screen.getByRole('searchbox'), names[1]!);
    await waitFor(() => expect(bands()).not.toContain('الإضافات'));
    expect(heads()).toContain('مخالفة مرورية');
    expect(heads()).not.toContain('إجمالي الإضافات');
    await user.clear(screen.getByRole('searchbox'));
    await waitFor(() => expect(heads()).toContain('مكافأة'));
  });

  it('old look: shown again by the choice, which is kept and is no choice for the new look', async () => {
    const { user } = setup('old');
    await waitFor(() => expect(heads()).toContain('مكافأة'));
    const box = (await customise(user)).getByRole('checkbox', { name: /^إخفاء الأعمدة الفارغة/ });
    expect(box).toBeChecked();
    await user.click(box);
    await saveView(user);
    await waitFor(() => expect(heads()).toContain('عمولة'));
    expect(loadView('member-1')).toMatchObject({ hideEmptyOld: false, hideEmpty: false });
  });

  it('new look: every item has its column', async () => {
    setup('new');
    await waitFor(() => expect(heads()).toEqual(expect.arrayContaining(['مكافأة', 'عمولة', 'غياب', 'فاتورة هاتف'])));
  });

  const row = (amounts: Record<string, number>, withheld = false) => ({ amounts: new Map(Object.entries(amounts)), withheld });
  const every = new Map<Band, ColumnId[]>([['additions', ['EARNING:BONUS', 'EARNING:COMMISSION']], ['deductions', ['DEDUCTION:LATE']]]);
  const all = [...every].map(([band, columns]) => ({ band, columns: [...columns, band === 'additions' ? ('additionTotal' as const) : ('deductionTotal' as const)] }));

  it('an amount below zero is one, and what is entered but not calculated is not hidden', () => {
    expect(withoutEmpty(all, every, emptyFor([row({ 'EARNING:BONUS': -5, 'DEDUCTION:LATE': 0 })], [], new Set()))).toEqual([{ band: 'additions', columns: ['EARNING:BONUS', 'additionTotal'] }]);
    const entered = ['DEDUCTION:LATE'];
    expect(withoutEmpty(all, every, emptyFor([row({})], entered, new Set()), entered)).toEqual([{ band: 'deductions', columns: ['DEDUCTION:LATE', 'deductionTotal'] }]);
  });

  it('a total that is not 0 stays although no item is known: the columns failed and no lines were sent (q1177-2)', () => {
    const none = new Map<Band, ColumnId[]>([['additions', []], ['deductions', []]]);
    const totals = [{ band: 'additions' as const, columns: ['additionTotal' as const] }, { band: 'deductions' as const, columns: ['deductionTotal' as const] }];
    expect(withoutEmpty(totals, none, emptyFor([row({}, true)], [], new Set()), [], (band) => band === 'deductions')).toEqual([totals[1]]);
  });

  it('old look: the deductions stay in that case', async () => {
    setup('old', true);
    await waitFor(() => expect(heads()).toContain('إجمالي الخصومات'));
    expect(screen.getByText(/^تعذّر تحميل أعمدة المسير/)).toBeInTheDocument();
  });

  it('whose items were not sent may have those of the run: their columns stay', () => {
    const isEmpty = emptyFor([row({}, true)], [], new Set(['DEDUCTION:LATE']));
    expect([isEmpty('DEDUCTION:LATE'), isEmpty('EARNING:BONUS')]).toEqual([false, true]);
  });
});

describe('the order of the items', () => {
  const none = { earnings: [], deductions: [], split: { fixedPay: [], additions: [] } } as unknown as GroupedItems;
  const order = (design: 'old' | 'new', kind: 'additions' | 'deductions', codes: string[]) => {
    const all = allItems(none, [], undefined, design);
    return (kind === 'deductions' ? all.deductions : all.split!.additions).map(({ code }) => code).filter((code) => codes.includes(code));
  };

  it('old look: the social insurance stands after the leaves, before what is typed', () => {
    const codes = ['UNPAID_LEAVE', 'SICK_LEAVE_REDUCED', 'GOSI_EMPLOYEE', 'LOAN_INSTALLMENT', 'ABSENCE', 'TRAFFIC_FINE'];
    expect(order('old', 'deductions', [...codes].reverse())).toEqual(codes);
    expect(order('new', 'deductions', codes).at(-1)).toBe('GOSI_EMPLOYEE');
  });

  it('old look: overtime, commission, bonus, and what is left at the end', () => {
    const codes = ['OVERTIME', 'COMMISSION', 'BONUS', 'OTHER_ADDITION'];
    expect(order('old', 'additions', [...codes].reverse())).toEqual(codes);
  });
});
