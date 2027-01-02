import { cleanup, screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type RequestHandler, http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, placeInGroup } from '@/mocks/payGroupsMock';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunsPage } from '../PayrollRunsPage';
import type { ActivityItem } from './monthsContract';
import { actOf, byDay } from './runActivityModel';

// What the server tells of the months and of a run (T-0280): the log, who was added, the group of an employee, the salaries in order.
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.employeeRead]);
const READER = grantedPermissions([PERMISSION.payrollRunRead]);
const [LIVE] = MOCK_LEGAL_ENTITIES as [(typeof MOCK_LEGAL_ENTITIES)[number]];
const FACTORY = 'عمال المصنع';
const SEARCH = 'ابحث باسم المجموعة أو الموظف';
const broken = () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 });

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  db.month = {};
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const month = monthOf(db.today);
  const run = db.runs.find((one) => one.month === month && one.legal_entity_id === LIVE.id)!;
  calculate(db, run);
  const mine = people.employees.filter((one) => one.legal_entity_id === LIVE.id && one.status === 'ACTIVE');
  return { db, client, people, month, run, mine, factory: addPayGroup(db, { legal_entity_id: LIVE.id, name_ar: FACTORY, name_en: 'Factory workers' }) };
}
type Api = ReturnType<typeof setup>;
const show = (api: Api, permissions = HR, path = '/payroll/runs') => {
  window.history.replaceState(null, '', path);
  return renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunsPage /></ThemeScopeProvider>, { client: api.client, permissions });
};
async function choose(user: ReturnType<typeof show>['user'], item: string) {
  await screen.findByRole('link', { name: LIVE.name_ar });
  await user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${LIVE.name_ar}` }));
  await user.click(await screen.findByRole('menuitem', { name: item }));
  return within(await screen.findByRole('dialog'));
}
const act = (over: Partial<ActivityItem>): ActivityItem => ({ at: '2026-12-20T08:00:00Z', action: 'CALCULATED', actor_kind: 'USER', by: null, step: null, people_count: null, net_total: null, reason_code: null, reason: null, reason_withheld: false, ...over });

beforeEach(() => window.localStorage.clear());

describe('the log of a run', () => {
  it('by day in Riyadh, and a run opened again over a change is not called opened by hand', () => {
    const items = [act({ at: '2026-12-20T22:30:00Z' }), act({ at: '2026-12-20T20:00:00Z' })];
    expect(byDay(items).map(({ day }) => day)).toEqual(['2026-12-21', '2026-12-20']);
    expect(actOf(act({ action: 'REOPENED', reason_code: 'REOPENED_BY_HAND' }))).toBe('REOPENED');
    expect(actOf(act({ action: 'REOPENED', reason_code: 'INPUTS_CHANGED' }))).toBe('REOPENED_BY_CHANGE');
  });

  it('opens from the menu: who, what, the numbers of a calculation, the reason or that it may not be read', async () => {
    const api = setup();
    const [by] = api.mine;
    api.db.month!.activity = new Map([[api.run.id, [
      act({ action: 'RETURNED', step: 2, by: by!, reason: 'راجع البدلات' }),
      act({ action: 'REJECTED', step: 1, reason_withheld: true, actor_kind: 'SYSTEM' }),
      act({ people_count: 4, net_total: 1_234_500 }),
      act({ action: 'SOMETHING_NEW' as ActivityItem['action'] }),
    ]]]);
    const { user } = show(api, READER);
    const log = await choose(user, 'سجل النشاط');
    const rows = (await log.findAllByRole('listitem')).map((item) => item.textContent ?? '');
    expect(rows[0]).toContain('أُعيد للتعديل من الخطوة 2');
    expect(rows[0]).toContain(by!.full_name_ar);
    expect(rows[0]).toContain('راجع البدلات');
    expect(rows[1]).toContain('النظام');
    expect(rows[1]).toContain('لا تملك صلاحية قراءته');
    expect(rows[2]).toContain('4 موظفين');
    expect(rows[2]).toContain('12,345.00');
    expect(rows[3]).toContain('إجراء آخر على المسير');
  });

  it('empty and failed are said apart', async () => {
    let fails = true;
    const api = setup([http.get('*/v1/payroll/runs/:run/activity', () => (fails ? broken() : undefined))]);
    api.db.month!.activity = new Map([[api.run.id, []]]);
    const { user } = show(api);
    const log = await choose(user, 'سجل النشاط');
    const retry = await log.findByRole('button', { name: 'إعادة المحاولة' });
    expect(log.queryByText('لا نشاط مسجّل لهذا المسير.')).toBeNull();
    fails = false;
    await user.click(retry);
    expect(await log.findByText('لا نشاط مسجّل لهذا المسير.')).toBeInTheDocument();
  });
});

describe('who was added to a run', () => {
  const ITEM = 'عرض الموظفين المضافين حديثًا';
  it('new ones and those moved here stand apart; a group the reader may not see has no name', async () => {
    const api = setup();
    const [one, two, three] = api.mine as [Api['mine'][number], Api['mine'][number], Api['mine'][number]];
    api.db.month!.added = new Map([[api.run.id, [
      { employee: one, hire_date: '2026-12-10', moved_from_group: null },
      { employee: two, hire_date: '2024-01-01', moved_from_group: { pay_group_id: null, name_ar: null, name_en: null } as never },
      { employee: three, hire_date: '2024-01-01', moved_from_group: { pay_group_id: api.factory.id, name_ar: FACTORY, name_en: null } as never },
    ]]]);
    const { user } = show(api);
    const panel = await choose(user, ITEM);
    expect(await panel.findByText(one.full_name_ar)).toBeInTheDocument();
    expect(panel.getByText(/^يصرف لهم الحساب القادم/)).toBeInTheDocument();
    expect(panel.queryByText(two.full_name_ar)).toBeNull();
    await user.click(panel.getByRole('button', { name: 'منقولون (2)' }));
    expect(panel.getByText('مجموعة أخرى')).toBeInTheDocument();
    expect(panel.getByText(FACTORY)).toBeInTheDocument();
  });

  it('a draft counts from its opening, also after a skip was taken back (q1141-6)', async () => {
    const api = setup();
    api.run.status = 'DRAFT';
    expect(api.run.calculated_at).not.toBeNull();
    const { user } = show(api);
    expect(await (await choose(user, ITEM)).findByText(/^أُضيفوا بعد إنشاء المسير/)).toBeInTheDocument();
  });

  it('of a run that was sent the next calculation is not promised (q1133-6); of a locked one nobody is asked', async () => {
    const api = setup();
    api.run.status = 'REVIEWED';
    const first = show(api);
    const panel = await choose(first.user, ITEM);
    expect(await panel.findByText(/^المسير أُرسل للموافقة، ولا يشمل هؤلاء إلا إذا أُعيد/)).toBeInTheDocument();
    first.unmount();
    api.run.status = 'LOCKED';
    const { user } = show(api);
    await screen.findByRole('link', { name: LIVE.name_ar });
    await user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${LIVE.name_ar}` }));
    expect(await screen.findByRole('menuitem', { name: 'سجل النشاط' })).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: ITEM })).toBeNull();
  });
});

describe('search by employee', () => {
  it('leaves the group that pays him in the month and names it; a payslip is not called paid (q1133-2)', async () => {
    const api = setup();
    const him = api.mine[0]!;
    const { user } = show(api);
    await screen.findByRole('link', { name: FACTORY });
    await user.type(screen.getByRole('searchbox', { name: SEARCH }), him.employee_code);
    const found = within(await screen.findByRole('region', { name: 'الموظفون الذين وجدهم البحث' }));
    const line = found.getByRole('listitem');
    expect(line).toHaveTextContent(him.full_name_ar);
    expect(line).not.toHaveTextContent(/صُرف|مدفوع/);
    expect(found.getByRole('link', { name: 'قسيمته' })).toHaveAttribute('href', PAYROLL_PATHS.payslip(api.run.id, him.id));
    expect(screen.queryByRole('link', { name: FACTORY })).toBeNull();
    expect(screen.getByRole('link', { name: LIVE.name_ar })).toBeInTheDocument();
  });

  const findHim = async (api: Api) => {
    const him = api.mine[0]!;
    const { user } = show(api);
    await user.type(await screen.findByRole('searchbox', { name: SEARCH }), him.employee_code);
    return within(await screen.findByRole('region', { name: 'الموظفون الذين وجدهم البحث' })).getByRole('listitem');
  };
  it.each([
    ['CALCULATED', /لا قسيمة له في المسير بعد/],
    ['LOCKED', /ليس في هذا المسير، وهو مقفل/],
    ['SKIPPED', /تُخطّي مسير هذا الشهر/],
  ] as const)('without a payslip in a %s run: "yet" only while one can still come', async (status, text) => {
    const api = setup();
    api.db.payslips.set(api.run.id, api.db.payslips.get(api.run.id)!.filter((slip) => slip.employee_id !== api.mine[0]!.id));
    api.run.status = status;
    const line = await findHim(api);
    expect(line).toHaveTextContent(text);
    if (status !== 'CALCULATED') expect(line).not.toHaveTextContent(/بعد/);
  });

  it('a payslip is not a payment: who was left out of the run is said to be', async () => {
    const api = setup();
    api.db.month!.leftOut = new Set([api.mine[0]!.id]);
    const line = await findHim(api);
    expect(within(line).getByRole('link', { name: 'قسيمته' })).toBeInTheDocument();
    expect(line).toHaveTextContent(/استبعده المسير، فلا يصرف له/);
  });

  it('a payslip of a trial run is called so (q1141-4); without a group it is not said that nobody pays him (q1141-5)', async () => {
    const api = setup([http.get('*/v1/payroll/months/of-employee', () => (none ? HttpResponse.json({ employee: { id: api.mine[0]!.id, employee_code: api.mine[0]!.employee_code, full_name_ar: 'س', full_name_en: null }, items: [] }) : undefined))]);
    let none = false;
    api.run.is_trial = true;
    const line = await findHim(api);
    expect(within(line).getByRole('link', { name: 'قسيمته في المسير التجريبي' })).toBeInTheDocument();
    none = true;
    cleanup();
    expect(await findHim(api)).toHaveTextContent(/لا تظهر له مجموعة رواتب في/);
  });

  it('a failed search is said, and the groups are still found by name', async () => {
    const api = setup([http.get('*/v1/payroll/months/of-employee', broken)]);
    const { user } = show(api);
    await screen.findByRole('link', { name: FACTORY });
    await user.type(screen.getByRole('searchbox', { name: SEARCH }), api.mine[0]!.employee_code);
    expect(await screen.findByText(/^لم نستطع البحث عن الموظفين/)).toBeInTheDocument();
    await user.clear(screen.getByRole('searchbox', { name: SEARCH }));
    await user.type(screen.getByRole('searchbox', { name: SEARCH }), 'المصنع');
    expect(await screen.findByRole('link', { name: FACTORY })).toBeInTheDocument();
  });

  it('without the right to read employees only groups are searched, and nobody is asked for', async () => {
    const asked: string[] = [];
    const api = setup([http.get('*/v1/people/employees', ({ request }) => void asked.push(request.url))]);
    const { user } = show(api, READER);
    await user.type(await screen.findByRole('searchbox', { name: 'البحث باسم المجموعة' }), 'المصنع');
    await waitFor(() => expect(screen.queryByRole('link', { name: LIVE.name_ar })).toBeNull());
    await new Promise((done) => setTimeout(done, 400));
    expect(asked).toEqual([]);
  });
});

describe('the status card before anybody asks for a check', () => {
  const card = async () => within(await screen.findByRole('region', { name: /^حالة مسير الرواتب/ }));
  it('shows the salaries in order of the last calculation, and names the group it does not hold', async () => {
    const api = setup();
    placeInGroup(api.db, api.mine[1]!.id, api.factory, api.month);
    show(api);
    const health = await card();
    expect(await health.findByText(/^حسب آخر حساب للرواتب/)).toBeInTheDocument();
    expect(health.getByRole('img')).toHaveAccessibleName(/^رواتب بلا سبب يوقفها: \d+% \(لما حُسب فقط\)$/);
    expect(health.getByText(new RegExp(`^لم يُحسب بعد: .*${FACTORY}`))).toBeInTheDocument();
    expect(health.getByRole('button', { name: 'افحص الآن' })).toBeInTheDocument();
  });

  it('is not good while a group has an earlier month without its run', async () => {
    const api = setup();
    placeInGroup(api.db, api.mine[1]!.id, api.factory, shiftMonth(api.month, -1));
    show(api);
    const health = await card();
    expect(await health.findByText('مجموعة واحدة لها شهر سابق لم يكتمل.')).toBeInTheDocument();
    expect(health.queryByText(/^جيد/)).toBeNull();
  });
});

it('months that were never run: all are named up to this month, a later one is not, and nobody is called unpaid (q1133-3, -4)', async () => {
  const api = setup();
  placeInGroup(api.db, api.mine[1]!.id, api.factory, shiftMonth(api.month, -2));
  const later = { ...api.run, id: '90000000-0000-4000-8000-000000000999', month: shiftMonth(api.month, 1), status: 'DRAFT' as const, calculated_at: null };
  api.db.runs.push(later);
  show(api, HR, `/payroll/runs?month=${later.month}`);
  const more = await screen.findByText(/^وبلا مسير أيضًا:/);
  const label = (month: string) => new Intl.DateTimeFormat('ar-SA-u-ca-gregory-nu-latn', { month: 'long', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));
  expect(more).toHaveTextContent(label(api.month));
  expect(more).not.toHaveTextContent(label(later.month));
  expect(screen.queryByText(/لم يُصرف/)).toBeNull();
});
