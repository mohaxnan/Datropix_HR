import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { App } from '@/app/App';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { navigate } from '@/app/router';
import { PERMISSION } from '@/lib/permissions';
import { type GroupManagerMock, asGroupManager } from '@/mocks/groupRoleMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { GROUP_ROLES, addPayGroup, defaultGroupOf, placeInGroup, runGroupFields } from '@/mocks/payGroupsMock';
import { COLLEAGUE, trackRun } from '@/mocks/paymentsMock';
import { approveRun, calculate, createPayrollDb, createPayrollHandlers, sendRun } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { preparedByColleague } from '@/mocks/transfersMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { testSession } from '@/test/apiStub';
import { PAYROLL_PATHS } from './paths';
import type { PayrollRun } from './payrollTypes';
import { exportChoices, runAction, runActions } from './run/runPageTestKit';

// What a payroll manager of a pay group finds in the app (T-0280 S1c), over a server that allows what `group_rights.rs`
// allows and refuses everything else.
vi.setConfig({ testTimeout: 60_000 });

type Role = Schemas['GroupRole'];

/** The codes of the default role of an employee that these pages ask about: they are about himself. */
const EMPLOYEE = ['payroll.payslip.read_own', PERMISSION.leaveRead, PERMISSION.timeAttendanceRead, PERMISSION.loansRead];
const DENIED = 'لا تملك صلاحية لعرض هذه الصفحة';
const MENU = { name: 'القائمة الرئيسية' };
const ENTRY = { name: 'مسير الرواتب' };
const FACTORY = 'عمال المصنع';
const SECRET = 'رواتب الإدارة العليا';

const can = (role: Role) => ({
  prepare: role === 'PAYROLL_ADMIN' || role === 'RUN_EXECUTOR',
  exports: role !== 'PAYMENT_OFFICER',
  pays: role === 'PAYROLL_ADMIN' || role === 'PAYMENT_OFFICER',
  settings: role === 'PAYROLL_ADMIN',
});

function setup({ codes = EMPLOYEE, roleCodes = ['employee'], first = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 9 });
  const db = createPayrollDb({ people });
  const entity = MOCK_LEGAL_ENTITIES[0]!;
  const main = defaultGroupOf(db, entity.id);
  const month = monthOf(db.today);
  const run = db.runs.find((one) => one.month === month && one.legal_entity_id === entity.id)!;
  const factory = addPayGroup(db, { legal_entity_id: entity.id, name_ar: FACTORY, name_en: 'Factory workers' });
  const secret = addPayGroup(db, { legal_entity_id: entity.id, name_ar: SECRET, name_en: 'Top management' });
  const mine = people.employees.filter((one) => one.legal_entity_id === entity.id);
  placeInGroup(db, mine.at(-1)!.id, factory, month);
  placeInGroup(db, mine.at(-2)!.id, factory, month);
  const factoryRun: PayrollRun = { ...run, id: '5f000000-0000-4000-8000-000000000001', ...runGroupFields(db, entity.id, factory) };
  const secretRun: PayrollRun = { ...run, id: '5f000000-0000-4000-8000-000000000002', ...runGroupFields(db, entity.id, secret) };
  db.runs.push(factoryRun, secretRun);
  calculate(db, run);
  calculate(db, factoryRun);
  const manager: GroupManagerMock = { roles: new Map(), refused: [], asked: 0, answer: null };
  /** What the pages asked and the server refused, without what every page of the app asks. */
  const refused = () => [...new Set(manager.refused)];
  const client = createMockApiClient([
    ...first,
    http.get('*/v1/auth/session', () =>
      HttpResponse.json(testSession({ permissions: codes, memberships: [{ ...testSession().memberships[0]!, role_codes: roleCodes }] })),
    ),
    ...asGroupManager(db, manager, () => createPayrollHandlers(db)),
    ...createPayrollHandlers(db),
  ]);
  function open(path: string) {
    window.history.replaceState(null, '', path);
    const user = userEvent.setup();
    render(
      <AppProviders i18n={createI18n()} apiClient={client}>
        <App />
      </AppProviders>,
    );
    return { user };
  }
  const lock = (one: PayrollRun) => {
    Object.assign(one, { status: 'LOCKED', locked_at: '2026-12-29T08:00:00Z', approved_at: '2026-12-29T08:00:00Z' });
    trackRun(db, one);
  };
  return { db, people, manager, refused, open, lock, main, factory, secret, run, factoryRun, secretRun, month };
}

const menu = () => screen.findByRole('navigation', MENU);
const table = () => screen.findByRole('table', { name: /رواتب الموظفين/ });
const button = (name: string | RegExp) => screen.queryByRole('button', { name });
/** The window comes back into sight. */
const comeBack = () => act(async () => void document.dispatchEvent(new Event('visibilitychange')));

beforeAll(async () => {
  await Promise.all([import('./PayrollRunsPage'), import('./PayrollRoutePage'), import('./landing/GroupRunsPage'), import('./payGroups/GroupSettingsPage')]);
}, 90_000);

afterEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe.each(GROUP_ROLES)('the role %s in one group', (role) => {
  const rights = can(role);

  it('has the menu entry and sees his group alone, with nothing of the whole company', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    const { user } = api.open(PAYROLL_PATHS.runs);
    expect(await screen.findByRole('button', { name: `إجراءات مجموعة ${FACTORY}` }, { timeout: 10_000 })).toBeInTheDocument();
    const nav = within(await menu());
    expect(nav.getByRole('link', ENTRY)).toHaveAttribute('href', '/payroll/runs');
    expect(nav.queryByRole('link', { name: /تصحيح|أسماء|إدارة السلف/ })).not.toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(SECRET);
    expect(document.body).not.toHaveTextContent('المجموعة الأساسية');
    expect(screen.queryByRole('link', { name: 'إنشاء مجموعة مسير رواتب' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${FACTORY}` }));
    const items = (await screen.findAllByRole('menuitem')).map((item) => item.textContent);
    expect(items).toEqual([...(rights.prepare ? ['إرسال المسير للموافقة'] : []), 'عرض الموظفين المضافين حديثًا', 'سجل النشاط', 'عرض جميع المسيرات', ...(rights.settings ? ['فترة المتغيرات'] : []), 'الإعدادات']);
    expect(api.refused()).toEqual([]);
  });

  it('starts a run of a month without one only where he prepares runs, by its group', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    api.db.runs.splice(api.db.runs.indexOf(api.factoryRun), 1);
    const { user } = api.open(PAYROLL_PATHS.runs);
    await screen.findByRole('button', { name: `إجراءات مجموعة ${FACTORY}` });
    const start = button(new RegExp('^بدء إعداد كشف الرواتب'));
    expect(!!start).toBe(rights.prepare);
    if (!start) return;
    await user.click(start);
    const dialog = within(await screen.findByRole('dialog'));
    const choice = dialog.getByRole('combobox', { name: /مجموعة الرواتب/ });
    expect(within(choice).getAllByRole('option').map((one) => one.textContent)).toEqual([FACTORY]);
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    await waitFor(() => expect(api.db.runs.some((one) => one.pay_group_id === api.factory.id && one.month === api.month)).toBe(true));
    expect(api.refused()).toEqual([]);
  });

  it('on the page of a calculated run he has the buttons of his role, and everybody has a name', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    const { user } = api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    const rows = await table();
    const person = api.people.employees.find(({ id }) => id === api.db.payslips.get(api.factoryRun.id)![0]!.employee_id)!;
    expect(within(rows).getAllByText(person.full_name_ar, { exact: false }).length).toBeGreaterThan(0);
    expect(rows).not.toHaveTextContent('موظف غير معروف');
    // The legal entity is not his to read: the run is named by its group.
    expect(screen.getAllByText(FACTORY).length).toBeGreaterThan(0);
    expect(!!button(/^إرسال المسير للموافقة/)).toBe(rights.prepare);
    const actions = await runActions(user);
    expect(actions.includes('أعد الحساب')).toBe(rights.prepare);
    for (const closed of ['تخطّي هذا الشهر', 'حذف المسير', 'إعادة فتح المسير']) expect(actions.join()).not.toContain(closed);
    expect((await exportChoices(user)).join().includes('تنزيل قالب الإدخال')).toBe(rights.prepare);
    await user.click(within(rows).getAllByRole('button', { name: 'إجراءات أخرى' })[0]!);
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['تفاصيل']);
    await user.keyboard('{Escape}');
    expect(api.refused()).toEqual([]);
  });

  it('enters amounts only where his role lets him', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    const { user } = api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    await table();
    await runAction(user, 'الإضافات والخصومات والعمل الإضافي');
    await screen.findByRole('region', { name: 'الإضافات والخصومات والعمل الإضافي' });
    expect(!!button('إضافة بند')).toBe(rights.prepare);
    expect(!!button(/رفع/)).toBe(rights.prepare);
    if (rights.prepare) {
      await user.click(button('إضافة بند')!);
      const dialog = within(await screen.findByRole('dialog'));
      const names = within(dialog.getAllByRole('combobox')[0]!).getAllByRole('option').slice(1);
      expect(names).toHaveLength(api.db.payslips.get(api.factoryRun.id)!.length);
    }
    expect(api.refused()).toEqual([]);
  });

  it('locks an approved run only with a role that locks', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    sendRun(api.db, api.factoryRun);
    approveRun(api.db, api.factoryRun.id);
    api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    await table();
    expect(!!button(/^أقفل المسير/)).toBe(rights.prepare);
    expect(api.refused()).toEqual([]);
  });

  it('on a locked run: payments for all to read, recorded by who pays, files for who exports', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    api.lock(api.factoryRun);
    const { user } = api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    await table();
    const actions = (await runActions(user)).join();
    expect(actions.includes('ملف البنك')).toBe(rights.exports);
    expect(actions).not.toContain('تقرير');
    await user.click(screen.getByRole('link', { name: /^الانتقال للدفع/ }));
    await screen.findByText('سجّل هنا من دفعت لهم. النظام لا يحوّل أي مبلغ.');
    expect(screen.queryAllByRole('button', { name: /^تسجيل الصرف|^تسجيل صرف الباقين/ }).length > 0).toBe(rights.pays);
    // The transfers of his run, and then its people one by one.
    await user.click(screen.getByRole('link', { name: 'متابعة حالة الدفع' }));
    expect(await screen.findByText('لا دفعات بهذا البحث أو هذه التصفية.')).toBeInTheDocument();
    await user.click(screen.getByRole('link', { name: 'العودة إلى صرف المسير' }));
    await user.click(await screen.findByRole('link', { name: 'حسب الموظف' }));
    await screen.findByRole('group', { name: 'حالة الصرف' });
    expect(screen.queryAllByRole('button', { name: /^سجّل الصرف/ }).length > 0).toBe(rights.pays);
    expect(screen.queryByRole('button', { name: /^اجعله مع الراتب القادم/ })).not.toBeInTheDocument();
    expect(screen.getByText(/لا تظهر لك هنا تصحيحات القسائم/)).toBeInTheDocument();
    expect(api.refused()).toEqual([]);
  });

  it('what is paid by hand outside a locked run: read by all, recorded by who pays (S3m-4)', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    Object.assign(api.factoryRun, { status: 'LOCKED', locked_at: '2026-12-28T09:00:00Z' });
    api.db.payslips.get(api.factoryRun.id)!.at(-1)!.facts.outside_run = [{ code: 'BONUS', name_ar: 'مكافأة', name_en: 'Bonus', amount: 500_00 }];
    api.open(PAYROLL_PATHS.outsidePayments(api.factoryRun.id));
    await screen.findByText('لم يُسجَّل دفعه');
    expect(!!screen.queryByRole('button', { name: /^سجّل الدفع/ })).toBe(rights.pays);
    expect(!!screen.queryByText(/^للاطلاع فقط/)).toBe(!rights.pays);
    expect(api.manager.refused).toEqual([]);
  });

  it('the payslip of a locked run: the payment is recorded by who pays, and carried by none (q988-2)', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    api.lock(api.factoryRun);
    const slip = api.db.payslips.get(api.factoryRun.id)![0]!;
    api.open(PAYROLL_PATHS.payslip(api.factoryRun.id, slip.employee_id));
    const block = within(await screen.findByRole('region', { name: 'الصرف' }));
    await waitFor(() => expect(block.queryAllByRole('status', { name: /تحميل/ })).toHaveLength(0));
    await block.findByText(/لم يُصرف/);
    expect(!!block.queryByRole('button', { name: /^سجّل/ })).toBe(rights.pays);
    expect(block.queryByRole('button', { name: /القادم/ })).not.toBeInTheDocument();
    expect(api.refused()).toEqual([]);
  });

  it('reads whom his group pays, and moves nobody: the list of the others is never asked for', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    api.open(PAYROLL_PATHS.payGroup(api.factory.id, 'people'));
    const people = within(await screen.findByRole('table', { name: 'موظفي المسير' }));
    expect(people.getAllByRole('row')).toHaveLength(3);
    expect(people.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(button(/^إضافة موظفين|^إزالة/)).not.toBeInTheDocument();
    expect(api.refused()).toEqual([]);
  });

  it('opens the settings of his group, and changes them only with that right', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, role);
    api.open(PAYROLL_PATHS.payGroup(api.factory.id));
    expect(await screen.findByRole('heading', { level: 1, name: new RegExp(FACTORY) })).toBeInTheDocument();
    await screen.findByText('عمال المصنع', { selector: 'bdi' });
    // The menu of the payroll settings leads to pages that are closed to him: he keeps his own.
    expect(within(await menu()).getByRole('link', ENTRY)).toBeInTheDocument();
    expect(document.querySelector('a[href="/admin/settings"]')).toBeNull();
    await screen.findByText('متى يسري التغيير؟');
    expect(screen.queryByText(/^للعرض فقط/) === null).toBe(rights.settings);
    expect(button(/تعديل الاسم|إيقاف/)).not.toBeInTheDocument();
    // His own choices of the group: a control only for who may change them, the words for everybody (T-0280 S1d).
    expect(await screen.findByRole('heading', { name: 'مشاركة قسيمة الراتب' })).toBeInTheDocument();
    expect(!!screen.queryByRole('combobox', { name: 'تاريخ صرف الحوالة' })).toBe(rights.settings);
    expect(!!screen.queryByRole('switch', { name: 'إدراج كشف الحضور والإنصراف في مسير الرواتب' })).toBe(rights.settings);
    expect(!!screen.queryByText('الموظفون يعرضون قسائمهم ويحمّلونها')).toBe(!rights.settings);
    expect(api.refused()).toEqual([]);
  });
});

it('whoever has a role in a group reads who works on it, and changes nothing there', async () => {
  const api = setup();
  api.manager.roles.set(api.factory.id, 'PAYROLL_ADMIN');
  api.open(PAYROLL_PATHS.payGroup(api.factory.id, 'roles'));
  expect(await screen.findByRole('heading', { name: 'مدراء المسير' })).toBeInTheDocument();
  expect(button(/إضافة معتمد|إضافة زميل/)).not.toBeInTheDocument();
  expect(screen.queryByRole('switch')).not.toBeInTheDocument();
  expect(api.refused()).toEqual([]);
});

it('a sent run offers no link to a request that the server does not open to him', async () => {
  const api = setup({ first: [http.get('*/v1/approvals/requests/:id', () => HttpResponse.json({ error: { code: 'NOT_FOUND', message: '', request_id: 'r', details: [] } }, { status: 404 }))] });
  api.manager.roles.set(api.factory.id, 'RUN_EXECUTOR');
  sendRun(api.db, api.factoryRun);
  api.open(PAYROLL_PATHS.run(api.factoryRun.id));
  await table();
  await waitFor(() => expect(screen.queryAllByRole('status', { name: /تحميل/ })).toHaveLength(0));
  expect(button(/^إرسال المسير للموافقة/)).not.toBeInTheDocument();
  expect(screen.queryByRole('link', { name: 'افتح طلب الموافقة' })).not.toBeInTheDocument();
});

describe('what a role does not open', () => {
  it.each([
    ['another group', (api: ReturnType<typeof setup>) => PAYROLL_PATHS.groupRuns(api.secret.id)],
    ['a group that is not there', () => PAYROLL_PATHS.groupRuns('9d100000-0000-4000-8000-00000000ffff')],
    ['the settings of another group', (api: ReturnType<typeof setup>) => PAYROLL_PATHS.payGroup(api.secret.id)],
    ['a run of another group', (api: ReturnType<typeof setup>) => PAYROLL_PATHS.run(api.secretRun.id)],
    ['its payments', (api: ReturnType<typeof setup>) => PAYROLL_PATHS.payments(api.secretRun.id)],
    ['a transfer of it', (api: ReturnType<typeof setup>) => PAYROLL_PATHS.transfer(preparedByColleague(api.db, api.secretRun, api.db.payslips.get(api.run.id)!.slice(0, 1), COLLEAGUE).id)],
    ['what it pays by hand', (api: ReturnType<typeof setup>) => PAYROLL_PATHS.outsidePayments(api.secretRun.id)],
    ['a run that is not there', () => PAYROLL_PATHS.run('5f000000-0000-4000-8000-00000000ffff')],
    ['a new group', () => PAYROLL_PATHS.newGroup],
    ['its calculation settings', () => PAYROLL_PATHS.calculationSettings],
    ['its names', () => PAYROLL_PATHS.names],
    ['its corrections', () => PAYROLL_PATHS.corrections],
  ])('%s: the same answer as for a page he may not open, and no name', async (_, path) => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'PAYROLL_ADMIN');
    api.open(path(api));
    expect(await screen.findByText(DENIED)).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(SECRET);
  });

  it('the list of groups holds his groups alone, with no way to a new one or to the settings of the company', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'PAYROLL_ADMIN').set(api.main.id, 'RUN_VIEWER');
    api.open(PAYROLL_PATHS.payGroups);
    expect(await screen.findByRole('heading', { level: 3, name: FACTORY })).toBeInTheDocument();
    expect(screen.getAllByRole('heading', { level: 3 })).toHaveLength(2);
    expect(document.body).not.toHaveTextContent(SECRET);
    expect(document.body).not.toHaveTextContent('—');
    for (const href of [PAYROLL_PATHS.newGroup, PAYROLL_PATHS.calculationSettings]) expect(document.querySelector(`main a[href="${href}"]`)).toBeNull();
    expect(api.refused()).toEqual([]);
  });

  it('without a role the menu has no entry and the page is closed; a refusal of his roles means none', async () => {
    const api = setup();
    api.manager.answer = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: '', request_id: null, details: [] } }, { status: 403 });
    api.open(PAYROLL_PATHS.runs);
    expect(await screen.findByText(DENIED)).toBeInTheDocument();
    expect(within(await menu()).queryByRole('link', ENTRY)).not.toBeInTheDocument();
  });

  it('with every payroll right of the company nobody asks for a role', async () => {
    const all = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.payrollRunPayOutside, PERMISSION.payrollRunLock, PERMISSION.payrollRunExport, PERMISSION.payrollComponentManage];
    const api = setup({ codes: all, roleCodes: ['payroll_manager'] });
    api.manager.company = true;
    api.open(PAYROLL_PATHS.runs);
    expect(within(await menu()).getAllByRole('link', ENTRY).length).toBeGreaterThan(0);
    await screen.findByRole('button', { name: `إجراءات مجموعة ${SECRET}` });
    expect(api.manager.asked).toBe(0);
  });
});

describe('two groups, two roles', () => {
  it('each run has the buttons of its own group', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'RUN_VIEWER').set(api.main.id, 'RUN_EXECUTOR');
    const { user } = api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    await table();
    expect(button(/^إرسال المسير للموافقة/)).not.toBeInTheDocument();
    act(() => navigate(PAYROLL_PATHS.run(api.run.id)));
    expect(await screen.findByRole('button', { name: /^إرسال المسير للموافقة/ })).toBeInTheDocument();
    expect(await runActions(user)).toContain('أعد الحساب');
    expect(api.refused()).toEqual([]);
  });

  it('a run is started only for the group where he prepares it', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'RUN_VIEWER').set(api.main.id, 'RUN_EXECUTOR');
    api.db.runs.splice(0, api.db.runs.length);
    api.open(PAYROLL_PATHS.runs);
    await screen.findByRole('button', { name: `إجراءات مجموعة ${FACTORY}` });
    expect(screen.getAllByRole('button', { name: /^بدء إعداد كشف الرواتب/ })).toHaveLength(1);
    expect(button(`بدء إعداد كشف الرواتب (${FACTORY})`)).not.toBeInTheDocument();
  });

  it('a role adds to the right of the company to read', async () => {
    const api = setup({ codes: [...EMPLOYEE, PERMISSION.payrollRunRead], roleCodes: ['hr'] });
    api.manager.company = true;
    api.manager.roles.set(api.factory.id, 'RUN_EXECUTOR');
    api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    expect(await screen.findByRole('button', { name: /^إرسال المسير للموافقة/ })).toBeInTheDocument();
  });
});

describe('a role taken while the page is open', () => {
  it('closes the page of the run and the menu entry when the window comes back', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'RUN_EXECUTOR');
    api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    await table();
    api.manager.roles.clear();
    await comeBack();
    expect(await screen.findByText(DENIED)).toBeInTheDocument();
    expect(within(await menu()).queryByRole('link', ENTRY)).not.toBeInTheDocument();
  });

  it('a refused button asks again: with a smaller role the page stays and the button goes', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'RUN_EXECUTOR');
    const { user } = api.open(PAYROLL_PATHS.run(api.factoryRun.id));
    await table();
    api.manager.roles.set(api.factory.id, 'RUN_VIEWER');
    await runAction(user, 'أعد الحساب');
    await waitFor(() => expect(button(/^إرسال المسير للموافقة/)).not.toBeInTheDocument());
    expect(await table()).toBeInTheDocument();
  });

  it('takes the group from the landing page', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'RUN_VIEWER').set(api.main.id, 'RUN_VIEWER');
    api.open(PAYROLL_PATHS.runs);
    await screen.findByRole('button', { name: `إجراءات مجموعة ${FACTORY}` });
    api.manager.roles.delete(api.factory.id);
    await comeBack();
    await waitFor(() => expect(button(`إجراءات مجموعة ${FACTORY}`)).not.toBeInTheDocument());
    expect(button('إجراءات مجموعة المجموعة الأساسية')).toBeInTheDocument();
  });
});

describe('the roles are late or cannot be read', () => {
  it.each([PAYROLL_PATHS.runs, 'run'])('waits, says it, and tries again: %s', async (where) => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'RUN_EXECUTOR');
    let answer: (response: Response) => void = () => {};
    api.manager.answer = () => new Promise<Response>((resolve) => (answer = resolve));
    const { user } = api.open(where === 'run' ? PAYROLL_PATHS.run(api.factoryRun.id) : where);
    await waitFor(() => expect(api.manager.asked).toBe(1));
    expect(await screen.findByRole('main')).not.toHaveTextContent(DENIED);
    expect(button(/^إرسال المسير للموافقة|^إجراءات مجموعة/)).not.toBeInTheDocument();
    answer(HttpResponse.json({ error: { code: 'INTERNAL', message: '', request_id: null, details: [] } }, { status: 500 }));
    const retry = await screen.findByRole('button', { name: /حاول مرة أخرى|أعد المحاولة|إعادة المحاولة/ });
    expect(document.body).not.toHaveTextContent(DENIED);
    api.manager.answer = null;
    await user.click(retry);
    expect(await screen.findByRole('button', { name: where === 'run' ? /^إرسال المسير للموافقة/ : /^إجراءات مجموعة/ })).toBeInTheDocument();
  });

  it('a reader of the company keeps his page, and is told that a button may be missing', async () => {
    const api = setup({ codes: [...EMPLOYEE, PERMISSION.payrollRunRead], roleCodes: ['hr'] });
    api.manager.company = true;
    api.manager.answer = () => HttpResponse.json({ error: { code: 'INTERNAL', message: '', request_id: null, details: [] } }, { status: 500 });
    api.open(PAYROLL_PATHS.runs);
    expect(await screen.findByText(/تعذّرت معرفة دورك في مجموعات الرواتب/)).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: `إجراءات مجموعة ${SECRET}` })).toBeInTheDocument();
    expect(screen.queryByText(DENIED)).not.toBeInTheDocument();
  });
});

it.each([
  ['البدلات', 'allowances'],
  ['السلف', 'loans'],
])('the calculation part of a group leads to the tab «%s»', async (name, tab) => {
  const api = setup({ codes: [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.settingsRead], roleCodes: ['payroll_manager'] });
  api.manager.company = true;
  const { user } = api.open(PAYROLL_PATHS.payGroup(api.factory.id, 'calc'));
  await user.click(await screen.findByRole('link', { name: `الذهاب إلى الإعدادات ${name}` }));
  const tabs = within(await screen.findByRole('navigation', { name: 'أقسام الصفحة' }, { timeout: 20_000 }));
  expect(tabs.getByRole('link', { current: 'page' })).toHaveTextContent(name);
  expect(window.location.pathname + window.location.search).toBe(`/admin/settings/pay-components?tab=${tab}`);
});

describe('the social insurance of the people of his group (T-0291)', () => {
  const INSURANCE = '/admin/settings/social-insurance';

  it('is in his menu, has his people without the rates, and says whose people the report holds', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'PAYROLL_ADMIN').set(api.secret.id, 'PAYMENT_OFFICER');
    const { user } = api.open('/');
    await user.click(await within(await menu()).findByRole('link', { name: 'التأمينات الاجتماعية' }));
    expect(await screen.findByText('عرض 2 من 2')).toBeInTheDocument();
    expect(window.location.pathname).toBe(INSURANCE);
    expect(screen.queryByRole('link', { name: 'نسب الاشتراك' })).toBeNull();
    expect(screen.getByText(new RegExp(`^يضم التقرير موظفي هذه المجموعات فقط.*: ${FACTORY}\\.$`))).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تنزيل التقرير' }));
    expect(await screen.findByText(new RegExp(`^نُزّل التقرير، وفيه من يطابق.*: ${FACTORY}\\.$`))).toBeInTheDocument();
    expect(api.refused()).toEqual([]);
  });

  it('is not refused while his roles are read or cannot be, and is refused without a role', async () => {
    const api = setup();
    api.manager.roles.set(api.factory.id, 'PAYMENT_OFFICER');
    let release = () => {};
    const waits = new Promise<void>((done) => {
      release = done;
    });
    api.manager.answer = async () => {
      await waits;
      return HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 });
    };
    const { user } = api.open(INSURANCE);
    await screen.findByRole('heading', { level: 1, name: 'التأمينات الاجتماعية' });
    expect(screen.queryByText(DENIED)).toBeNull();
    release();
    const again = await screen.findByRole('button', { name: 'إعادة المحاولة' });
    expect(screen.queryByText(DENIED)).toBeNull();
    api.manager.answer = null;
    await user.click(again);
    expect(await screen.findByText('عرض 2 من 2')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تنزيل التقرير' })).toBeNull();
    api.manager.roles.clear();
    await comeBack();
    expect(await screen.findByText(DENIED)).toBeInTheDocument();
  });

  it('a reader of every run is told why the report is missing when his roles cannot be read', async () => {
    const api = setup({ codes: [...EMPLOYEE, PERMISSION.payrollRunRead], roleCodes: ['hr'] });
    api.manager.company = true;
    api.manager.roles.set(api.factory.id, 'PAYROLL_ADMIN');
    api.manager.answer = () => HttpResponse.json({ error: { code: 'INTERNAL', message: '', request_id: null, details: [] } }, { status: 500 });
    const { user } = api.open(`${INSURANCE}?tab=people`);
    expect(await screen.findByText(/تعذّرت معرفة دورك في مجموعات الرواتب/)).toBeInTheDocument();
    expect(await screen.findByText(/^عرض \d+ من \d+$/)).toBeInTheDocument();
    expect(button('تنزيل التقرير')).toBeNull();
    api.manager.answer = null;
    await user.click(screen.getByRole('button', { name: 'حاول مرة أخرى' }));
    expect(await screen.findByRole('button', { name: 'تنزيل التقرير' })).toBeInTheDocument();
    expect(screen.queryByText(/تعذّرت معرفة دورك/)).toBeNull();
  });
});
