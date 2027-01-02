import { todayCivilDate } from '@datropix/date-utils';
import { screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { movedColumn, withColumn } from '@/lib/columnOrder';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from './PayrollRunPage';
import { payrollApi } from './payrollApi';
import { formatSar, payslipColumns } from './payrollModel';
import type { PayslipEmployee } from './payrollTypes';
import {
  type ColumnId,
  DEFAULT_VIEW,
  NON_SAUDI,
  NOT_RECORDED,
  filterKey,
  filterOptions,
  loadView,
  nextSort,
  passes,
  saveView,
  sorted,
  validFilters,
  viewKey,
} from './tableView';
import { customise, filterBy, pickPeople, saveView as saveColumns, toggleColumns } from './run/runPageTestKit';

// The run's table as each person wants it (T-0201): filters, columns, their order, sorting.
vi.setConfig({ testTimeout: 30_000 });

/** The table is remembered per membership: somebody is signed in. */
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const ME = 'member-1';
const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);

function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}

async function setup() {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  await payrollApi.calculate(client, run.id);
  const slips = db.payslips.get(run.id)!;
  const person = (id: string) => people.employees.find((one) => one.id === id)!;
  const open = async () => {
    const view = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    await screen.findByRole('table');
    return view;
  };
  return {
    slips,
    people,
    nameOf: (id: string) => person(id).full_name_ar,
    nationality: (id: string) => person(id).nationality,
    open,
    /** Also behind an open drawer. */
    heads: () => screen.getAllByRole('columnheader', { hidden: true }).map((head) => head.textContent!.trim()),
    names: () => [...screen.getByRole('table').querySelectorAll('tr[data-employee]')].map((row) => row.getAttribute('data-employee')),
    total: () => within(screen.getByRole('table')).getByRole('row', { name: /إجمالي/ }),
  };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  // The columns are chosen in the compact table; the grouped one has its own tests (T-0235).
  saveView(ME, { ...DEFAULT_VIEW, layout: 'compact' });
  setWidth(true);
});
afterEach(() => vi.restoreAllMocks());

describe('filters', () => {
  it('by nationality: only they are shown, the totals are theirs to the halala, and one press clears it', async () => {
    const page = await setup();
    const { user } = await page.open();
    await filterBy(user, 'غير السعوديين');
    const theirs = page.slips.filter((slip) => page.nationality(slip.employee_id) !== 'SAU');
    expect(theirs.length).toBeGreaterThan(0);
    expect(theirs.length).toBeLessThan(page.slips.length);
    expect(page.names()).toEqual(theirs.map((slip) => slip.employee_id));
    const sum = (pick: 'basic' | 'allowances' | 'deductions' | 'net') => formatSar(theirs.reduce((all, slip) => all + payslipColumns(slip)[pick], 0));
    expect(page.total()).toHaveTextContent('إجمالي الظاهرين');
    for (const column of ['basic', 'allowances', 'deductions', 'net'] as const) expect(page.total()).toHaveTextContent(sum(column));
    // Ticking everybody takes the filtered people only.
    await pickPeople(user);
    await user.click(screen.getByRole('checkbox', { name: /^اختر كل الموظفين الظاهرين/ }));
    expect(theirs.every((slip) => (screen.getByRole('checkbox', { name: `اختر ${page.nameOf(slip.employee_id)}` }) as HTMLInputElement).checked)).toBe(true);
    expect(screen.getByRole('region', { name: 'الموظفون المحددون' })).toHaveTextContent(/محدد/);

    await user.click(screen.getByRole('button', { name: /^أزل التصفية: الجنسية/ }));
    expect(page.names()).toHaveLength(page.slips.length);
    expect(screen.getByRole('button', { name: 'تصفية' })).toHaveFocus();
  });

  it('nobody matches: the table says so and one button brings everybody back', async () => {
    const page = await setup();
    const { user } = await page.open();
    await user.type(screen.getByRole('searchbox'), 'لا أحد بهذا الاسم');
    expect(screen.queryByRole('table')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'امسح البحث والتصفية' }));
    expect(page.names()).toHaveLength(page.slips.length);
  });

  it('department, way of payment, and what is not recorded', () => {
    const one = { employee_id: 'a', org_unit_name_ar: 'المالية', org_unit_name_en: 'Finance', job_title_ar: null, job_title_en: null, nationality: 'EGY', payment_method: 'BANK_TRANSFER' } as PayslipEmployee;
    const other = { ...one, employee_id: 'b', org_unit_name_ar: null, org_unit_name_en: null, nationality: 'SAU', payment_method: 'NO_BANK_ACCOUNT' } as PayslipEmployee;
    expect(passes(one, { department: [filterKey(one, 'department')], payment: ['BANK_TRANSFER'] })).toBe(true);
    expect(passes(one, { department: [filterKey(one, 'department')], payment: ['NO_BANK_ACCOUNT'] })).toBe(false);
    // Of one fact any value is enough.
    expect(passes(one, { payment: ['NO_BANK_ACCOUNT', 'BANK_TRANSFER'] })).toBe(true);
    expect(passes(one, { payment: [] })).toBe(true);
    // Paid in cash is not "no bank account", though the server's method says so (T-0279 S2d F8).
    const cash = { ...other, salary_destination: 'CASH' } as PayslipEmployee;
    expect(passes(cash, { payment: ['CASH'] })).toBe(true);
    expect(passes(cash, { payment: ['NO_BANK_ACCOUNT'] })).toBe(false);
    expect(passes(other, { department: [NOT_RECORDED] })).toBe(true);
    expect([one, other, undefined].map((person) => passes(person, { nationality: [NON_SAUDI] }))).toEqual([true, false, false]);
    const words = { notRecorded: 'None', nonSaudi: 'Others' };
    const departments = filterOptions([other, one, one], 'department', (person) => person.org_unit_name_en, words, 'en');
    expect(departments.map(({ label }) => label)).toEqual(['Finance', 'None']);
    expect(filterOptions([other], 'nationality', () => 'Saudi', words, 'en')).toEqual([{ value: 'SAU', label: 'Saudi' }]);
    // A value that left the run hides nobody.
    const options = { department: departments, jobTitle: [], nationality: [], payment: [] };
    expect(validFilters({ department: [NOT_RECORDED, 'gone'], jobTitle: ['gone'], location: ['gone'] }, options)).toEqual({ department: [NOT_RECORDED] });
  });
});

describe('columns', () => {
  it('hides, shows and moves columns; the next visit finds them, and one press restores the standard table', async () => {
    const page = await setup();
    const first = await page.open();
    const standard = page.heads();
    await customise(first.user);
    await first.user.click(screen.getByRole('checkbox', { name: 'الأساسي' }));
    await first.user.click(screen.getByRole('checkbox', { name: 'العمل الإضافي' }));
    // The box moved to the hidden ones: the focus went with it.
    expect(screen.getByRole('checkbox', { name: 'العمل الإضافي' })).toHaveFocus();
    const earlier = () => screen.getByRole('button', { name: 'قدّم عمود الصافي' });
    await first.user.click(earlier());
    expect(earlier()).toHaveFocus();
    expect(screen.getByText('الصافي: العمود 3 من 5')).toBeInTheDocument();
    await first.user.click(earlier());
    await first.user.click(earlier());
    // At the start the arrow is off; the focus stays on the column.
    expect(earlier()).toBeDisabled();
    expect(screen.getByRole('checkbox', { name: 'الصافي' })).toHaveFocus();
    // One item of the allowances as a column of its own, not a second time when all are opened.
    await first.user.click(within(screen.getByRole('group', { name: 'بنود من البدلات والإضافات' })).getByRole('checkbox', { name: 'بدل سكن' }));
    // The table waits for the button that saves.
    expect(page.heads()).toEqual(standard);
    await saveColumns(first.user);
    expect(page.heads()).toHaveLength(standard.length - 1);
    expect(page.heads().slice(1, 3).map((head) => head.split(': ').at(-1))).toEqual(['بدل سكن', 'الصافي']);
    await first.user.click(screen.getByRole('button', { name: 'البدلات والإضافات بندًا بندًا' }));
    expect(page.heads().filter((head) => head.endsWith('بدل سكن'))).toHaveLength(1);
    const cells = within(screen.getByRole('table')).getAllByRole('row').map((row) => row.children.length);
    expect(new Set(cells).size).toBe(1);
    await first.user.click(screen.getByRole('button', { name: 'البدلات والإضافات بندًا بندًا' }));
    const chosen = page.heads();
    first.unmount();

    const second = await page.open();
    expect(page.heads()).toEqual(chosen);
    await customise(second.user);
    await second.user.click(screen.getByRole('button', { name: 'العودة للجدول الافتراضي' }));
    // The standard table is the full one: the short one was a choice too.
    expect(loadView(ME)).toMatchObject({ layout: 'grouped', columns: DEFAULT_VIEW.columns, extra: DEFAULT_VIEW.extra, hidden: [] });
    await customise(second.user);
    await second.user.click(screen.getByRole('radio', { name: 'المجاميع فقط' }));
    await saveColumns(second.user);
    expect(page.heads()).toEqual(standard);
  });

  it('a remembered item this run does not have is left out with a note, and stays remembered', async () => {
    saveView(ME, { ...DEFAULT_VIEW, layout: 'compact', columns: ['net', 'DEDUCTION:TRAFFIC_FINE'], sort: { by: 'DEDUCTION:TRAFFIC_FINE', down: true } });
    const page = await setup();
    const { user } = await page.open();
    expect(page.heads()).toHaveLength(2);
    expect(screen.getByText(/^عمود واحد من اختيارك لا يظهر/)).toBeInTheDocument();
    await toggleColumns(user, 'الأساسي');
    expect(loadView(ME).columns).toEqual(['basic', 'net', 'DEDUCTION:TRAFFIC_FINE']);
  });

  it('each person has his own view; only column ids are stored, and broken storage gives the standard table', () => {
    saveView('a', { design: 'old', layout: 'compact', columns: ['net', 'EARNING:HOUSING'], extra: ['gross'], extraOld: ['jobTitle', 'diff'], hidden: ['EARNING:HOUSING'], hideEmpty: true, hideEmptyOld: false, dense: true, sort: { by: 'net', down: true } });
    expect(window.localStorage.getItem(viewKey('a'))).toBe(
      '{"since":13,"design":"old","layout":"compact","columns":["net","EARNING:HOUSING"],"extra":["gross"],"extraOld":["jobTitle","diff"],"hidden":["EARNING:HOUSING"],"hideEmpty":true,"hideEmptyOld":false,"dense":true,"sort":{"by":"net","down":true}}',
    );
    expect(loadView('a')).toEqual({ design: 'old', layout: 'compact', columns: ['net', 'EARNING:HOUSING'], extra: ['gross'], extraOld: ['jobTitle', 'diff'], hidden: ['EARNING:HOUSING'], hideEmpty: true, hideEmptyOld: false, dense: true, sort: { by: 'net', down: true } });
    expect(loadView('b')).toEqual(DEFAULT_VIEW);
    expect(DEFAULT_VIEW.layout).toBe('grouped');
    // Nobody signed in: nothing is written, so nothing is shared (q493-2).
    const before = window.localStorage.length;
    saveView(undefined, { ...DEFAULT_VIEW, columns: ['net'] });
    expect(window.localStorage).toHaveLength(before);
    expect(loadView(undefined)).toEqual(DEFAULT_VIEW);
    // A view kept before T-0235 has no layout: it opens grouped, with the columns kept for the compact table.
    window.localStorage.setItem(viewKey('a'), '{"columns":["net","net","x y",5],"sort":{"by":"nothing"}}');
    // ... and, kept before slice 2, without additions: the table has its standard columns.
    expect(loadView('a')).toEqual({ design: 'new', layout: 'grouped', columns: ['net'], extra: DEFAULT_VIEW.extra, extraOld: [], hidden: [], hideEmpty: false, hideEmptyOld: true, dense: false, sort: null });
    // Only known additions are kept, each once.
    window.localStorage.setItem(viewKey('a'), '{"since":13,"columns":[],"extra":["department","department","payment","net",7],"extraOld":["diff","diff","net"],"design":"other"}');
    expect(loadView('a')).toMatchObject({ design: 'new', extra: ['department', 'payment'], extraOld: ['diff'] });
    // A view of before T-0278 S8 has no `extraOld`: the new standard columns come to what was added, and hidden items stay hidden.
    window.localStorage.setItem(viewKey('a'), '{"design":"old","layout":"grouped","columns":[],"extra":["department","payment"],"hidden":["EARNING:HOUSING"],"dense":true}');
    expect(loadView('a')).toMatchObject({ design: 'old', extra: [...DEFAULT_VIEW.extra, 'department'], extraOld: ['department', 'payment'], hidden: ['EARNING:HOUSING'], hideEmpty: false, hideEmptyOld: true, dense: true });
    window.localStorage.setItem(viewKey('a'), '{');
    expect(loadView('a')).toEqual(DEFAULT_VIEW);
  });

  it('a column returns to its standard place and jumps over one that is not in the run', () => {
    const offered: ColumnId[] = ['department', 'basic', 'overtime', 'net'];
    expect(withColumn(['basic', 'net'], 'overtime', true, offered)).toEqual(['basic', 'overtime', 'net']);
    expect(withColumn(['basic', 'net'], 'department', true, offered)).toEqual(['department', 'basic', 'net']);
    expect(movedColumn(['basic', 'DEDUCTION:GONE', 'net'], 'net', -1, offered)).toEqual(['net', 'basic', 'DEDUCTION:GONE']);
    expect(movedColumn(['basic', 'DEDUCTION:GONE', 'net'], 'basic', 1, offered)).toEqual(['DEDUCTION:GONE', 'net', 'basic']);
    expect(movedColumn(['basic', 'net'], 'net', 1, offered)).toEqual(['basic', 'net']);
  });
});

describe('sorting', () => {
  it('press a column: largest first, then smallest, then back to the employee number', async () => {
    const page = await setup();
    const { user } = await page.open();
    const byCode = page.names();
    const net = () => screen.getByRole('columnheader', { name: 'الصافي' });
    const amounts = () => page.names().map((id) => page.slips.find((slip) => slip.employee_id === id)!.net_amount);
    await user.click(within(net()).getByRole('button', { name: 'الصافي' }));
    expect(net()).toHaveAttribute('aria-sort', 'descending');
    expect(amounts()).toEqual([...amounts()].sort((a, b) => b - a));
    await user.click(within(net()).getByRole('button', { name: 'الصافي' }));
    expect(net()).toHaveAttribute('aria-sort', 'ascending');
    expect(amounts()).toEqual([...amounts()].sort((a, b) => a - b));
    await user.click(within(net()).getByRole('button', { name: 'الصافي' }));
    expect(net()).not.toHaveAttribute('aria-sort');
    expect(page.names()).toEqual(byCode);
  });

  it('on a phone: a choice above the table, filters as well, and the total of those shown under the names', async () => {
    setWidth(false);
    const page = await setup();
    const { user } = await page.open();
    expect(screen.queryByRole('button', { name: 'تخصيص العرض' })).toBeNull();
    await user.selectOptions(screen.getByRole('combobox', { name: 'رتّب حسب' }), 'الصافي');
    const amounts = () => page.names().map((id) => page.slips.find((slip) => slip.employee_id === id)!.net_amount);
    expect(amounts()).toEqual([...amounts()].sort((a, b) => b - a));
    await user.click(screen.getByRole('button', { name: 'تنازلي' }));
    expect(amounts()).toEqual([...amounts()].sort((a, b) => a - b));
    await filterBy(user, 'تحويل بنكي');
    const net = formatSar(amounts().reduce((all, amount) => all + amount, 0));
    expect(within(page.total()).getByRole('rowheader')).toHaveTextContent(`الصافي ${net}`);
  });

  it('empty values stand last both ways, equal rows keep their order', () => {
    const rows = [{ n: 1, v: null }, { n: 2, v: 5 }, { n: 3, v: 7 }, { n: 4, v: 5 }];
    expect(sorted(rows, true, ({ v }) => v, 'ar').map(({ n }) => n)).toEqual([3, 2, 4, 1]);
    expect(sorted(rows, false, ({ v }) => v, 'ar').map(({ n }) => n)).toEqual([2, 4, 3, 1]);
    const first = nextSort(null, 'department');
    expect([first, nextSort(first, 'department'), nextSort(nextSort(first, 'department'), 'department')]).toEqual([
      { by: 'department', down: false },
      { by: 'department', down: true },
      null,
    ]);
  });
});
