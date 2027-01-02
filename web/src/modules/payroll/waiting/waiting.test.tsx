import { screen, waitFor, within } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { carrySalary, employeeAnswers, paidByColleague, trackRun } from '@/mocks/paymentsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { MonthPage } from '../MonthPage';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { formatSar } from '../payrollModel';
import { OpenDifferencesPage } from './OpenDifferences';
import { OpenSalariesPage } from './OpenSalaries';
import { type OpenDifference, readDifferenceFilters, readSalaryFilters, salaryQuery, sideOf, stepOf } from './waitingModel';

// Money that waits is named (T-0231 web): open attendance differences and salaries not paid yet, over all months.
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.timeSheetManage]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);
const ID = (n: number) => `00000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;

function setup() {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  const locked = db.runs.find((one) => one.status === 'LOCKED')!;
  const open = db.runs.find((one) => one.status !== 'LOCKED' && one.legal_entity_id === locked.legal_entity_id)!;
  const staff = people.employees.filter((one) => one.legal_entity_id === locked.legal_entity_id);
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  /** One open difference of `person`; the day is in the month before the locked one. */
  const difference = (n: number, person: (typeof staff)[number], over: Partial<OpenDifference> = {}): OpenDifference => ({
    difference_id: ID(n),
    legal_entity_id: locked.legal_entity_id,
    employee: { id: person.id, employee_code: person.employee_code, full_name_ar: person.full_name_ar, full_name_en: person.full_name_en },
    work_date: `${shiftMonth(locked.month, -1)}-1${n % 10}`,
    month: shiftMonth(locked.month, -1),
    state: 'NOT_IN_RUN',
    amount: 15_000,
    overtime_waiting_minutes: 0,
    salary_month: open.month,
    run_month: open.month,
    run_id: open.id,
    left_on: null,
    since: '2026-11-02T08:00:00Z',
    days_waiting: 12,
    ...over,
  });
  const show = (ui: ReactNode, path: string, permissions: Permissions = HR, locale: 'ar' | 'en' = 'ar') => {
    window.history.replaceState(null, '', path);
    return renderScreen(ui, { client, permissions, locale });
  };
  return { db, people, locked, open, staff, client, difference, show };
}

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs'));
afterEach(() => vi.restoreAllMocks());

describe('the rules', () => {
  it('reads only valid filters from the address', () => {
    expect(readDifferenceFilters('?state=NO_RUN&month=2026-13&employee=x&q=Ali')).toEqual({ entity: '', employee: '', month: '', state: 'NO_RUN', q: 'Ali' });
    expect(readDifferenceFilters('?state=SOMETHING')).toMatchObject({ state: '' });
    const salaries = readSalaryFilters('?status=NOT_RECEIVED&min_days=007&month=2026-10');
    expect(salaries).toEqual({ entity: '', month: '2026-10', status: 'NOT_RECEIVED', minDays: '7', q: '' });
    expect(salaryQuery(salaries)).toEqual({ legal_entity_id: undefined, month: '2026-10', status: 'NOT_RECEIVED', min_days: 7, q: undefined });
    expect(readSalaryFilters('?min_days=-3').minDays).toBe('');
  });

  it('a difference has one side, and each state its way and its right', () => {
    const { difference, staff } = setup();
    const one = difference(1, staff[0]!);
    expect(sideOf(one)).toBe('pay');
    expect(sideOf({ amount: -5 })).toBe('take');
    expect(sideOf({ amount: null })).toBe('none');
    expect(stepOf(one)).toMatchObject({ label: 'run', needs: [PERMISSION.payrollRunRead] });
    expect(stepOf({ ...one, state: 'NO_RUN', run_id: null })).toMatchObject({ label: 'newRun', needs: [PERMISSION.payrollRunManage] });
    expect(stepOf({ ...one, state: 'UNDECIDED' })?.href).toContain('/time/sheet?');
    expect(stepOf({ ...one, state: 'FINAL_SETTLEMENT' })).toMatchObject({ href: '/eos/settlements', needs: [PERMISSION.eosRead] });
    expect(stepOf({ ...one, state: 'AFTER_SETTLEMENT' })).toMatchObject({ label: 'sheet', needs: [PERMISSION.timeSheetManage] });
    expect(stepOf({ ...one, state: 'NOT_PRICED' })).toBeNull();
  });
});

describe('open attendance differences', () => {
  it('the payroll page counts them and leads to the list; nothing without the right or when there are none', async () => {
    const api = setup();
    api.db.openDifferences = [api.difference(1, api.staff[0]!), api.difference(2, api.staff[1]!)];
    const first = api.show(<PayrollRunsPage />, PAYROLL_PATHS.runs);
    const link = await screen.findByRole('link', { name: 'فرقا حضور لم يصرفهما أو يخصمهما أي راتب بعد' });
    expect(link).toHaveAttribute('href', PAYROLL_PATHS.openDifferences());
    first.unmount();

    const other = api.show(<PayrollRunsPage />, PAYROLL_PATHS.runs, grantedPermissions([PERMISSION.employeeRead]));
    await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة');
    expect(screen.queryByRole('link', { name: /فرق.* حضور/ })).toBeNull();
    other.unmount();

    api.db.openDifferences = [];
    api.show(<PayrollRunsPage />, PAYROLL_PATHS.runs);
    await screen.findByRole('region', { name: /^الجدول الزمني/ });
    expect(screen.queryByRole('link', { name: /حضور لم/ })).toBeNull();
  });

  it('names who, which day, how much and to whom, what it waits for and how long; the step only with its right', async () => {
    const api = setup();
    const [a, b, c] = api.staff;
    api.db.openDifferences = [
      api.difference(1, a!, { amount: 15_000 }),
      api.difference(2, b!, { amount: -8_000, state: 'NO_RUN', run_id: null, run_month: null, days_waiting: 1 }),
      api.difference(3, c!, { amount: null, state: 'NOT_PRICED', salary_month: null, run_month: null, run_id: null, left_on: '2026-10-31' }),
    ];
    const view = api.show(<OpenDifferencesPage />, PAYROLL_PATHS.openDifferences(), READER);
    const list = within(await screen.findByRole('list', { name: 'فروقات حضور تنتظر' }));
    const rowOf = (name: string) => within(list.getByText(name).closest('li')!);

    const first = rowOf(a!.full_name_ar);
    expect(first.getByText(/^للموظف/)).toBeInTheDocument();
    expect(first.getByText(/^ينتظر راتب .*: أعد حساب مسيره$/)).toBeInTheDocument();
    expect(first.getByText('ينتظر منذ 12 يومًا')).toBeInTheDocument();
    expect(first.getByRole('link', { name: `افتح المسير (${a!.full_name_ar})` })).toHaveAttribute('href', PAYROLL_PATHS.run(api.open.id));

    const second = rowOf(b!.full_name_ar);
    expect(second.getByText(/^على الموظف/)).toBeInTheDocument();
    expect(second.getByText(/ولا يوجد مسير لهذا الشهر: أنشئه$/)).toBeInTheDocument();
    expect(second.getByText('ينتظر منذ يوم واحد')).toBeInTheDocument();
    // Creating a run needs the right to manage payroll: the reader gets the words, not the button.
    expect(second.queryByRole('link')).toBeNull();

    const third = rowOf(c!.full_name_ar);
    expect(third.getByText('بلا مبلغ')).toBeInTheDocument();
    expect(third.getByText('لا يمكن حسابه آليًا: سوّه يدويًا')).toBeInTheDocument();
    expect(third.getByText(/^آخر يوم عمل:/)).toBeInTheDocument();

    // Two sums that are never set off against each other.
    expect(screen.getByText('للموظفين').nextElementSibling).toHaveTextContent('150.00');
    expect(screen.getByText('على الموظفين').nextElementSibling).toHaveTextContent('80.00');
    expect(screen.getByText('بلا مبلغ بعد').nextElementSibling).toHaveTextContent('1');
    view.unmount();

    api.show(<OpenDifferencesPage />, PAYROLL_PATHS.openDifferences(), HR);
    const managed = within(await screen.findByRole('list', { name: 'فروقات حضور تنتظر' }));
    expect(managed.getByRole('link', { name: new RegExp(`^أنشئ مسير .*\\(${b!.full_name_ar}\\)$`) })).toHaveAttribute(
      'href',
      PAYROLL_PATHS.newRun(api.locked.legal_entity_id, api.open.month),
    );
  });

  it('the filters stand in the address; one person from the settlement; an empty choice says so', async () => {
    const api = setup();
    const [a, b] = api.staff;
    api.db.openDifferences = [api.difference(1, a!), api.difference(2, b!, { state: 'UNDECIDED', salary_month: null, run_month: null, run_id: null })];
    const view = api.show(<OpenDifferencesPage />, PAYROLL_PATHS.openDifferences(b!.id));
    expect(await screen.findByText(`فروقات ${b!.full_name_ar} فقط.`)).toBeInTheDocument();
    const list = within(screen.getByRole('list', { name: 'فروقات حضور تنتظر' }));
    expect(list.getAllByRole('listitem')).toHaveLength(1);
    expect(list.getByText('لم يُقرَّر بعد: قرّره في كشف الحضور')).toBeInTheDocument();
    view.unmount();

    const { user } = api.show(<OpenDifferencesPage />, PAYROLL_PATHS.openDifferences());
    await screen.findByRole('list', { name: 'فروقات حضور تنتظر' });
    await user.selectOptions(screen.getByRole('combobox', { name: 'ما ينتظره' }), 'NO_RUN');
    await waitFor(() => expect(window.location.search).toBe('?state=NO_RUN'));
    expect(await screen.findByRole('heading', { name: 'لا فروقات بهذا الاختيار' })).toBeInTheDocument();
  });

  it('nobody without the payroll right learns of the page', async () => {
    const api = setup();
    api.show(<OpenDifferencesPage />, PAYROLL_PATHS.openDifferences(), grantedPermissions([PERMISSION.employeeRead]));
    expect((await screen.findAllByRole('heading', { name: 'الصفحة غير موجودة' })).length).toBeGreaterThan(0);
    expect(screen.queryByRole('list', { name: 'فروقات حضور تنتظر' })).toBeNull();
  });

  it('the month page names those of earlier months above the people, with the way to the whole list', async () => {
    const api = setup();
    api.db.openDifferences = [api.difference(1, api.staff[0]!, { salary_month: shiftMonth(api.open.month, -1), state: 'PASSED' })];
    api.show(<MonthPage />, PAYROLL_PATHS.month(api.open.legal_entity_id, api.open.month));
    const heading = await screen.findByRole('heading', { name: 'فرق حضور واحد ينتظر' }, { timeout: 15_000 });
    const block = within(heading.closest('section')!);
    expect(block.getByText(/بدونه: يدخل المسير التالي بعد إقفاله$/)).toBeInTheDocument();
    expect(block.getByRole('link', { name: 'اعرض قائمة الفروقات المفتوحة' })).toHaveAttribute('href', PAYROLL_PATHS.openDifferences());
    // Above the people: the first heading of the check.
    expect(screen.getAllByRole('heading', { level: 3 })[0]).toBe(heading);
  });
});

describe('salaries not paid yet', () => {
  function locked() {
    const api = setup();
    trackRun(api.db, api.locked);
    const slips = api.db.payslips.get(api.locked.id)!.filter((slip) => slip.net_amount > 0);
    const nameOf = (index: number) => api.people.employees.find((one) => one.id === slips[index]!.employee_id)!.full_name_ar;
    return { ...api, slips, nameOf };
  }

  it('one list over the months: due, "nothing arrived" and carried apart, each row to its payments page', async () => {
    const api = locked();
    paidByColleague(api.db, api.locked, api.slips[0]!);
    paidByColleague(api.db, api.locked, api.slips[1]!);
    employeeAnswers(api.db, api.locked, api.slips[1]!, 'NOT_RECEIVED');
    carrySalary(api.db, api.slips[2]!);
    const due = api.slips.length - 3;

    const home = api.show(<PayrollRunsPage />, PAYROLL_PATHS.runs);
    expect(await screen.findByRole('link', { name: /من شهو?ر? مقفلة? لم/ })).toHaveAttribute('href', PAYROLL_PATHS.openSalaries);
    home.unmount();

    api.show(<OpenSalariesPage />, PAYROLL_PATHS.openSalaries);
    const list = within(await screen.findByRole('list', { name: 'لم يُصرف بعد' }));
    expect(list.getAllByRole('listitem')).toHaveLength(due + 2);
    expect(list.queryByText(api.nameOf(0))).toBeNull();
    // c1: a carried salary is a row of its own with the month it goes with, and its own sum, never in "not paid".
    const carried = within(list.getByText(api.nameOf(2)).closest('li')!);
    expect(carried.getByText(/^يُصرف مع (راتب .+|الراتب القادم)$/)).toBeInTheDocument();
    expect(screen.getByText('مع راتب لاحق: راتب واحد')).toBeInTheDocument();
    const dueSum = api.slips.slice(3).reduce((total, slip) => total + slip.net_amount, 0);
    expect(screen.getByText(/^لم يُصرف: /).nextElementSibling).toHaveTextContent(formatSar(dueSum));
    const denied = within(list.getByText(api.nameOf(1)).closest('li')!);
    expect(denied.getByText('سُجّل صرفه، ويقول الموظف إنه لم يصله')).toBeInTheDocument();
    expect(denied.getByRole('link', { name: new RegExp(`^راتب .*\\(${api.nameOf(1)}\\)$`) })).toHaveAttribute('href', PAYROLL_PATHS.payments(api.locked.id, 'denied'));
    expect(screen.getByText(/^لم يصل: راتب واحد$/)).toBeInTheDocument();
  });

  it('filters by status in the address; the own salary says that somebody else records it', async () => {
    const api = locked();
    const mine = api.slips.find((slip) => slip.employee_id === api.people.employees[0]!.id);
    const { user } = api.show(<OpenSalariesPage />, PAYROLL_PATHS.openSalaries);
    const list = within(await screen.findByRole('list', { name: 'لم يُصرف بعد' }));
    if (mine) expect(list.getByText('راتبك أنت: يسجّل صرفه زميل آخر.')).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'الحالة' }), 'NOT_RECEIVED');
    await waitFor(() => expect(window.location.search).toBe('?status=NOT_RECEIVED'));
    expect(await screen.findByRole('heading', { name: 'لا رواتب بهذا الاختيار' })).toBeInTheDocument();
  });

  it('nothing waits: a calm empty page, and no line on the payroll page', async () => {
    const api = setup();
    const home = api.show(<PayrollRunsPage />, PAYROLL_PATHS.runs);
    await screen.findByRole('region', { name: /^الجدول الزمني/ });
    expect(screen.queryByRole('link', { name: /من شهو?ر? مقفلة? لم/ })).toBeNull();
    home.unmount();
    api.show(<OpenSalariesPage />, PAYROLL_PATHS.openSalaries, READER, 'en');
    expect(await screen.findByRole('heading', { name: 'No salaries waiting' })).toBeInTheDocument();
  });
});
