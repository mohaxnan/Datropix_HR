import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { forgetAtSignOut, keepUntilSignOut, readUntilSignOut } from '@/lib/untilSignOut';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers, runColumnsOf } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { DEFAULT_VIEW, saveView } from '../tableView';
import { filterBy } from './runPageTestKit';
import { shownInAddress, sortInAddress, withShown, withSort } from './tableAddress';

// Whom the run's table shows survives leaving the page, and every cell leads to what is behind it (T-0280 S5, part 2).
vi.setConfig({ testTimeout: 40_000 });

const who = vi.hoisted(() => ({ id: 'member-1' }));
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: who.id, memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const PATH = '/payroll/runs/x';

function setup(count = 6) {
  const people = createPeopleDb({ count });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  calculate(db, run);
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slips = () => db.payslips.get(run.id)!;
  return { db, run, slips, nameOf: (id: string) => people.employees.find((one) => one.id === id)!.full_name_ar, show: (permissions = HR) => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale: 'ar' }) };
}
const table = () => screen.findByRole('table', { name: /رواتب الموظفين في هذا المسير/ });
const shownPeople = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => row.getAttribute('data-employee'));
const tab = (name: RegExp) => within(screen.getByRole('group', { name: 'مَن يظهر في الجدول' })).getByRole('button', { name });
const cellOf = (id: string, column: string) => {
  const heads = [...document.querySelectorAll('[data-column]')].map((head) => head.getAttribute('data-column'));
  return within(document.querySelector(`[data-employee="${id}"]`)!.children[heads.indexOf(column) + 1] as HTMLElement);
};

beforeEach(() => {
  who.id = 'member-1';
  window.localStorage.clear();
  window.history.replaceState(null, '', PATH);
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the address', () => {
  it('holds tab, filters and order, and leaves the rest of it alone', () => {
    const shown = { tab: 'in' as const, filters: { payment: ['CASH', 'BANK_TRANSFER'], department: ['["المالية","Finance"]'] } };
    const search = withSort(withShown('?report', shown), { by: 'net', down: true });
    expect(search).toMatch(/^\?report&/);
    expect(shownInAddress(search)).toEqual(shown);
    expect(sortInAddress(search)).toEqual({ by: 'net', down: true });
    expect(withSort(withShown(search, { tab: 'all', filters: {} }), null)).toBe('?report');
  });

  it('says nothing when nothing of it is known', () => {
    expect(shownInAddress('?report&show=nobody')).toBeNull();
    expect(sortInAddress('?sort=-height')).toBeUndefined();
  });
});

describe('who is shown', () => {
  it('comes back with the next visit, always said over the table, and one press takes all of it away', async () => {
    const api = setup();
    leaveOut(api.db, api.run.id, api.slips()[1]!.employee_id, 'NO_CONTRACT');
    const first = api.show();
    await table();
    await waitFor(() => expect(tab(/^مستبعدون/)).toBeInTheDocument());
    await first.user.click(tab(/^في المسير/));
    await filterBy(first.user, 'دوام كامل');
    expect(new URLSearchParams(window.location.search).getAll('employmentKind')).toEqual(['FULL_TIME']);
    first.unmount();

    window.history.replaceState(null, '', PATH);
    const second = api.show();
    await table();
    await waitFor(() => expect(tab(/^في المسير/)).toHaveAttribute('aria-pressed', 'true'));
    // The address says it again: a link from here shows the same people.
    expect(window.location.search).toContain('employmentKind=FULL_TIME');
    await second.user.click(screen.getByRole('button', { name: 'امسح البحث والتصفية' }));
    expect(screen.queryByRole('button', { name: /^أزل التصفية/ })).toBeNull();
    expect(window.location.search).toBe('?show=in');
  });

  it('is not what somebody else left in this browser, nor what was left before the sign-out', async () => {
    keepUntilSignOut('payroll.people', 'member-1', { tab: 'in', filters: {} });
    who.id = 'member-2';
    const api = setup();
    const other = api.show();
    await table();
    await waitFor(() => expect(tab(/^كل الموظفين/)).toHaveAttribute('aria-pressed', 'true'));
    other.unmount();

    window.localStorage.setItem('something.else', '1');
    forgetAtSignOut();
    expect(readUntilSignOut('payroll.people', 'member-1')).toBeNull();
    expect(window.localStorage.getItem('something.else')).toBe('1');
  });

  it('a link goes before what is remembered', async () => {
    keepUntilSignOut('payroll.people', 'member-1', { tab: 'out', filters: {} });
    window.history.replaceState(null, '', `${PATH}?show=in&sort=-net`);
    const api = setup();
    api.show();
    await table();
    await waitFor(() => expect(tab(/^في المسير/)).toHaveAttribute('aria-pressed', 'true'));
    expect(shownPeople()).toEqual([...api.slips()].sort((a, b) => b.net_amount - a.net_amount).map((one) => one.employee_id));
  });

  it('the searched text is never in the address or the storage; coming back to this page finds it, for the same person', async () => {
    const api = setup();
    const him = api.slips()[2]!.employee_id;
    const first = api.show();
    await table();
    await first.user.type(screen.getByRole('searchbox'), api.nameOf(him));
    expect(shownPeople()).toEqual([him]);
    expect(decodeURIComponent(window.location.search)).not.toContain(api.nameOf(him));
    expect(JSON.stringify({ ...window.localStorage })).not.toContain(api.nameOf(him));
    first.unmount();
    const second = api.show();
    await table();
    expect(screen.getByRole('searchbox')).toHaveValue(api.nameOf(him));
    second.unmount();
    who.id = 'member-2';
    api.show();
    await table();
    expect(screen.getByRole('searchbox')).toHaveValue('');
  });
});

describe('behind the cells', () => {
  const open = async (api: ReturnType<typeof setup>, at: number, column: string, title: string, user: ReturnType<typeof renderScreen>['user']) => {
    await user.click(cellOf(api.slips()[at]!.employee_id, column).getByRole('button'));
    return within(await screen.findByRole('dialog', { name: title }));
  };

  it('the payment, the insurance, the days and the cost each have their drawer, and a fact opens the person', async () => {
    const api = setup();
    saveView('member-1', { ...DEFAULT_VIEW, extra: [...DEFAULT_VIEW.extra, 'cost', 'department'] });
    const { user } = api.show();
    await table();
    const slip = api.slips()[0]!;
    const payment = await open(api, 0, 'payment', 'معلومات الدفع', user);
    expect(payment.getByText('طريقة الدفع')).toBeInTheDocument();
    expect(payment.getByRole('link')).toHaveAttribute('href', expect.stringContaining(slip.employee_id));
    await user.keyboard('{Escape}');
    const insurance = await open(api, 0, 'insuranceTotal', 'التأمينات الاجتماعية', user);
    expect(insurance.getByText('حصة المنشأة')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await open(api, 0, 'workDays', 'الأيام المدفوعة', user);
    await user.keyboard('{Escape}');
    const cost = await open(api, 0, 'cost', 'التكلفة على المنشأة', user);
    const row = runColumnsOf(api.db, api.run.id, api.slips()).rows!.find((one) => one.employee_id === slip.employee_id)!;
    expect(cost.getByText('إجمالي تكلفة المنشأة').closest('div')).toHaveTextContent(formatSar(row.totals.cost!));
    await user.keyboard('{Escape}');
    await open(api, 0, 'department', api.nameOf(slip.employee_id), user);
  });

  it('previous and next go through the table and pass by whom the run does not pay', async () => {
    const api = setup(4);
    const ids = api.slips().map((one) => one.employee_id);
    leaveOut(api.db, api.run.id, ids[1]!, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    await waitFor(() => expect(cellOf(ids[1]!, 'net').getByText('مستبعد')).toBeInTheDocument());
    await user.click(cellOf(ids[0]!, 'net').getByRole('button'));
    const title = async () => (await screen.findByRole('dialog')).querySelector('h2')!.textContent;
    expect(await title()).toContain(api.nameOf(ids[0]!));
    const steps = () => within(screen.getByRole('dialog')).getAllByRole('button').filter((one) => one.hasAttribute('aria-disabled'));
    expect(steps()[0]).toHaveAttribute('aria-disabled', 'true');
    await user.click(steps()[1]!);
    expect(await title()).toContain(api.nameOf(ids[2]!));
    await user.keyboard('{Escape}');
    await user.click(document.getElementById(`run-row-name-${ids[2]!}`)!.closest('button') ?? document.getElementById(`run-row-name-${ids[2]!}`)!);
    expect(await title()).toContain(api.nameOf(ids[2]!));
    await user.click(steps()[0]!);
    expect(await title()).toContain(api.nameOf(ids[0]!));
  });
});
