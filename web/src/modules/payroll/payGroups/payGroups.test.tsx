import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ROUTE_PERMISSIONS } from '@/app/routePermissions';
import { callApi } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, defaultGroupOf, payGroupsOf, placeInGroup } from '@/mocks/payGroupsMock';
import { trackRun } from '@/mocks/paymentsMock';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunPage } from '../PayrollRunPage';
import { PayrollRunsPage } from '../PayrollRunsPage';
import type { PayrollRun } from '../payrollTypes';
import { payGroupsApi } from './payGroupsApi';
import { placeRefusal } from './payGroupsModel';
import { GroupSettingsPage } from './GroupSettingsPage';
import { PayGroupsPage } from './PayGroupsPage';
import { PLACE_LIST_SIZE } from './useMemberPages';
import { GroupRunsPage } from '../landing/GroupRunsPage';
import { closePanel, openNotes, runActions } from '../run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const READ = [PERMISSION.payrollRunRead];
const MANAGE = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.employeeRead];
const HR = grantedPermissions(MANAGE);
/** The first entity has a locked run of last month and a draft of this month; the second has none. */
const [LIVE, FRESH] = MOCK_LEGAL_ENTITIES as [(typeof MOCK_LEGAL_ENTITIES)[number], (typeof MOCK_LEGAL_ENTITIES)[number]];
const MAIN = 'المجموعة الأساسية';
const FACTORY = 'عمال المصنع';
const NOBODY = 'لا أحد يُصرف له';
const BANK_FILE = 'ملف البنك (حماية الأجور)';
const LOCKED_AT = '2026-12-02T07:00:00Z';

/** A month as the screens say it in Arabic. */
const arMonth = (month: string) =>
  new Intl.DateTimeFormat('ar-SA-u-ca-gregory-nu-latn', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));

function setup(first: RequestHandler[] = [], count = 8) {
  const people = createPeopleDb({ count });
  const payroll = createPayrollDb({ people });
  /** How often the list of groups was read, to wait for it before saying what is NOT on the screen. */
  const seen = { groups: 0 };
  const client = createMockApiClient([
    ...first,
    http.get('*/v1/payroll/pay-groups', () => {
      seen.groups += 1;
      return undefined;
    }),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  return { client, people, payroll, seen, thisMonth: monthOf(payroll.today), lastMonth: shiftMonth(monthOf(payroll.today), -1), store: payGroupsOf(payroll) };
}

const factoryOf = (api: ReturnType<typeof setup>) => addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: FACTORY, name_en: 'Factory workers' });

/** A run of a group, made the way the screen makes it. */
async function groupRun(api: ReturnType<typeof setup>, groupId: string, month = api.thisMonth): Promise<PayrollRun> {
  const created = await payGroupsApi.createRun(api.client, groupId, { month });
  return api.payroll.runs.find(({ id }) => id === created.data!.id)!;
}

async function openGroups(api: ReturnType<typeof setup>, permissions = HR) {
  const view = renderScreen(<PayGroupsPage />, { client: api.client, permissions });
  await screen.findByRole('heading', { level: 2, name: LIVE.name_ar });
  return view;
}

/** The card of a group on the first page of the payroll settings. */
const cardOf = (name: string) => within(screen.getByRole('heading', { level: 3, name }).closest('li')!);

/** The settings page of a group, one part of it. */
async function openGroup(api: ReturnType<typeof setup>, groupId: string, part?: 'people' | 'roles' | 'calc', permissions = HR) {
  window.history.replaceState(null, '', PAYROLL_PATHS.payGroup(groupId, part));
  const view = renderScreen(<GroupSettingsPage />, { client: api.client, permissions });
  await screen.findByRole('heading', { level: 1, name: /\(.+\)$/ });
  return view;
}

beforeEach(() => window.history.replaceState(null, '', '/payroll/pay-groups'));
afterEach(() => vi.restoreAllMocks());

describe('the pay groups screen (T-0250 S1)', () => {
  it('opens for readers of payroll runs', () => {
    expect(ROUTE_PERMISSIONS['/payroll/pay-groups']).toEqual([PERMISSION.payrollRunRead]);
    expect(PAYROLL_PATHS.payGroups).toBe('/payroll/pay-groups');
  });

  it('a card for each group under its legal entity: how many it pays, and the way to its settings', async () => {
    const api = setup();
    const factory = factoryOf(api);
    addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'فرع قديم', active: false });
    placeInGroup(api.payroll, api.people.employees[0]!.id, factory, api.lastMonth);
    await openGroups(api);
    expect(screen.getByRole('heading', { level: 2, name: FRESH.name_ar })).toBeInTheDocument();
    // The main group of either legal entity carries the name of that entity, so no two cards look the same (q976-13).
    for (const { name_ar } of [LIVE, FRESH]) expect(cardOf(name_ar).getByText(MAIN)).toBeInTheDocument();
    expect(screen.queryByRole('heading', { level: 3, name: MAIN })).toBeNull();
    const card = cardOf(FACTORY);
    await waitFor(() => expect(card.getByText('موظفين').closest('div')).toHaveTextContent(/1$/));
    expect(card.getByRole('link', { name: `الإعدادات ${FACTORY}` })).toHaveAttribute('href', PAYROLL_PATHS.payGroup(factory.id));
    expect(cardOf('فرع قديم').getByText('موقوفة')).toBeInTheDocument();
    // The server counts groups that are on only: no number is made up for the other.
    expect(cardOf('فرع قديم').getByText('غير محسوب')).toBeInTheDocument();
  });

  describe('with one group alone', () => {
    /** A company of one legal entity and its main group. */
    const alone = () => {
      const api = setup([http.get('*/v1/payroll/pay-groups', () => HttpResponse.json({ items: [only] }))]);
      const only = defaultGroupOf(api.payroll, LIVE.id);
      return { api, only };
    };

    it('its page opens at once, and has what the list had for all of them', async () => {
      const { api, only } = alone();
      const first = renderScreen(<PayGroupsPage />, { client: api.client, permissions: HR });
      await waitFor(() => expect(window.location.pathname).toBe(PAYROLL_PATHS.payGroup(only.id)));
      expect(screen.queryByRole('link', { name: /^الإعدادات/ })).toBeNull();
      first.unmount();
      await openGroup(api, only.id);
      expect(screen.getByRole('link', { name: 'مجموعة جديدة' })).toHaveAttribute('href', PAYROLL_PATHS.newGroup);
      expect(await screen.findByRole('link', { name: 'إعدادات حساب الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.calculationSettings);
    });

    it('a reader gets no way to a new one', async () => {
      const { api, only } = alone();
      await openGroup(api, only.id, undefined, grantedPermissions(READ));
      expect(await screen.findByRole('link', { name: 'إعدادات حساب الرواتب' })).toBeInTheDocument();
      expect(screen.queryByRole('link', { name: 'مجموعة جديدة' })).toBeNull();
    });
  });

  it('beside other groups the page of one has neither the new one nor what holds for all', async () => {
    const api = setup();
    await openGroup(api, factoryOf(api).id);
    await screen.findByRole('heading', { name: 'مشاركة قسيمة الراتب' });
    expect(screen.queryByRole('link', { name: 'مجموعة جديدة' })).toBeNull();
    expect(screen.queryByRole('link', { name: 'إعدادات حساب الرواتب' })).toBeNull();
  });

  it('the card names the currency the company pays in, to who may read its settings', async () => {
    const api = setup(createSettingsHandlers());
    const first = await openGroups(api, grantedPermissions([...MANAGE, PERMISSION.settingsRead]));
    await waitFor(() => expect(cardOf(LIVE.name_ar).getByText('العملة').closest('div')).toHaveTextContent('ر.س'));
    first.unmount();
    await openGroups(api);
    expect(screen.queryByText('العملة')).toBeNull();
  });

  it('a number that cannot be read is said so, and the cards still work', async () => {
    const api = setup([http.get('*/v1/payroll/months/overview', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }))]);
    await openGroups(api);
    const live = within(screen.getByRole('region', { name: LIVE.name_ar }));
    expect(await live.findByText('تعذّرت القراءة')).toBeInTheDocument();
    expect(live.getByRole('link', { name: `الإعدادات ${LIVE.name_ar}` })).toBeInTheDocument();
  });

  it('a reader sees the cards and the settings without any control; a new group needs the right', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const reader = await openGroups(api, grantedPermissions(READ));
    expect(screen.queryByRole('link', { name: 'مجموعة جديدة' })).toBeNull();
    reader.unmount();
    api.store.settingsAllowed = false;
    const page = await openGroup(api, factory.id, undefined, grantedPermissions(READ));
    await screen.findByRole('heading', { name: 'طريقة احتساب الراتب' });
    expect(within(document.querySelector('main') ?? document.body).queryByRole('button')).toBeNull();
    // The pay components are his to read since T-0280 S2, so the calculation part leads there.
    expect(within(screen.getByRole('navigation', { name: 'أقسام إعدادات المجموعة' })).getAllByRole('link').map((link) => link.textContent)).toEqual(['البيانات', 'موظفي المسير', 'المتعاونون والأدوار', 'طريقة الإحتساب']);
    page.unmount();

    const manager = await openGroups(api, grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]));
    expect(screen.getByRole('link', { name: 'مجموعة جديدة' })).toHaveAttribute('href', PAYROLL_PATHS.newGroup);
    manager.unmount();
    // Whom the group pays is read with the group, so the right to read employees is not needed (#987).
    await openGroup(api, factory.id, 'people', grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]));
    expect(await screen.findByRole('button', { name: 'إضافة موظفين' })).toBeInTheDocument();
  });

  it('says so when the reader may not read pay groups', async () => {
    const api = setup();
    api.store.readAllowed = false;
    renderScreen(<PayGroupsPage />, { client: api.client, permissions: HR });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(screen.queryByRole('table')).toBeNull();
  });

  it('renames a group, and the change is refused without payroll.run.manage on the server', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { user } = await openGroup(api, factory.id);
    await user.click(await screen.findByRole('button', { name: 'تغيير الاسم' }));
    const dialog = within(await screen.findByRole('dialog'));
    const name = dialog.getByLabelText(/الاسم بالعربية/);
    expect(name).toHaveValue(FACTORY);
    // The legal entity of a group never changes.
    expect(dialog.queryByRole('combobox')).toBeNull();
    await user.clear(name);
    await user.type(name, 'عمال المستودع');

    api.store.manageAllowed = false;
    await user.click(dialog.getByRole('button', { name: 'حفظ الاسم' }));
    expect(await dialog.findByRole('alert')).toBeInTheDocument();
    expect(factory.name_ar).toBe(FACTORY);

    api.store.manageAllowed = true;
    await user.click(dialog.getByRole('button', { name: 'حفظ الاسم' }));
    expect(await screen.findByText('تغيّر اسم المجموعة إلى «عمال المستودع».')).toBeInTheDocument();
    expect(factory).toMatchObject({ name_ar: 'عمال المستودع', name_en: 'Factory workers' });
    expect(screen.getByRole('heading', { level: 1, name: `إعدادات مسير رواتب (عمال المستودع — ${LIVE.name_ar})` })).toBeInTheDocument();
  });

  it('turns a group off and on again; a group that is off takes no employee', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { user } = await openGroup(api, factory.id);
    await user.click(await screen.findByRole('button', { name: 'إيقاف المجموعة' }));
    let dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/لا يُنشأ لهذه المجموعة مسير جديد ولا يُنقل إليها موظف/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'إيقاف المجموعة' }));
    expect(await screen.findByText(`أُوقفت المجموعة «${FACTORY}».`)).toBeInTheDocument();
    expect(factory.active).toBe(false);
    expect(screen.getByText('موقوفة')).toBeInTheDocument();
    await user.click(screen.getByRole('link', { name: 'موظفي المسير' }));
    expect(await screen.findByText('لا يُنشأ لها مسير جديد ولا يُنقل إليها موظف.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إضافة موظفين' })).toBeNull();

    await user.click(screen.getByRole('link', { name: 'البيانات' }));
    await user.click(await screen.findByRole('button', { name: 'تفعيل المجموعة' }));
    dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'تفعيل المجموعة' }));
    expect(await screen.findByText(`فُعّلت المجموعة «${FACTORY}».`)).toBeInTheDocument();
    expect(factory.active).toBe(true);
    expect(screen.getByText('مفعّلة')).toBeInTheDocument();
  });

  it('a group with an unrun past month is not turned off, and the sentence names that month', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const employee = api.people.employees[0]!;
    const unrun = shiftMonth(api.thisMonth, -2);
    // He was in the group for two months that it has no run for, and is back in the default group.
    placeInGroup(api.payroll, employee.id, factory, unrun);
    placeInGroup(api.payroll, employee.id, defaultGroupOf(api.payroll, LIVE.id), api.thisMonth);
    const { user } = await openGroup(api, factory.id);
    await user.click(await screen.findByRole('button', { name: 'إيقاف المجموعة' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إيقاف المجموعة' }));

    const alert = await dialog.findByRole('alert');
    expect(alert).toHaveTextContent(`لم تُوقف المجموعة: كان فيها موظفون في ${arMonth(unrun)}، وليس لها مسير لذلك الشهر.`);
    expect(alert).toHaveTextContent(`أنشئ مسير ${arMonth(unrun)} لهذه المجموعة، ثم أقفله أو تخطَّ شهره من صفحته، ثم أوقفها.`);
    expect(factory.active).toBe(true);
    await user.click(dialog.getByRole('button', { name: 'إبقاؤها مفعّلة' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.getByText('مفعّلة')).toBeInTheDocument();
  });

  it('a group that still pays somebody is not turned off, and the sentence says what to do', async () => {
    const api = setup();
    const factory = factoryOf(api);
    placeInGroup(api.payroll, api.people.employees[0]!.id, factory, shiftMonth(api.thisMonth, 1));
    const { user } = await openGroup(api, factory.id);
    await user.click(await screen.findByRole('button', { name: 'إيقاف المجموعة' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إيقاف المجموعة' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('لم تُوقف المجموعة: ما زالت تدفع لموظفين هذا الشهر أو في شهر قادم. انقلهم إلى مجموعة أخرى، ولو إلى الأساسية.');
    expect(factory.active).toBe(true);
  });

  it('the default group is never turned off, and its people leave it only into another group', async () => {
    const api = setup();
    const { user } = await openGroup(api, defaultGroupOf(api.payroll, LIVE.id).id);
    expect(await screen.findByText('تدفع لكل من لم يُنقل إلى مجموعة أخرى، وتبقى مفعّلة دائمًا.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إيقاف المجموعة' })).toBeNull();
    await user.click(screen.getByRole('link', { name: 'موظفي المسير' }));
    expect(await screen.findByRole('table', { name: 'موظفي المسير' })).toBeInTheDocument();
    // There is no other group yet to move anybody to.
    expect(screen.queryByRole('checkbox')).toBeNull();
    expect(screen.queryByRole('button', { name: /^إزالة|^نقل/ })).toBeNull();
    expect(screen.getByText(/^هذه هي المجموعة الأساسية/)).toBeInTheDocument();
  });

  it('another name of the default group shows in the title, on its card and on its row', async () => {
    const api = setup();
    const main = defaultGroupOf(api.payroll, LIVE.id);
    const { user, unmount } = await openGroup(api, main.id);
    expect(screen.getByRole('heading', { level: 1, name: `إعدادات مسير رواتب (${LIVE.name_ar})` })).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: 'تغيير الاسم' }));
    const dialog = within(await screen.findByRole('dialog'));
    const name = dialog.getByLabelText(/الاسم بالعربية/);
    await user.clear(name);
    await user.type(name, 'رواتب الإدارة');
    await user.click(dialog.getByRole('button', { name: 'حفظ الاسم' }));
    expect(await screen.findByRole('heading', { level: 1, name: `إعدادات مسير رواتب (رواتب الإدارة — ${LIVE.name_ar})` })).toBeInTheDocument();
    unmount();
    const cards = await openGroups(api);
    // It is still told from the others.
    expect(cardOf('رواتب الإدارة').getByText(MAIN)).toBeInTheDocument();
    cards.unmount();
    window.history.replaceState(null, '', PAYROLL_PATHS.groupRuns(main.id));
    renderScreen(<GroupRunsPage groupId={main.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByRole('heading', { level: 1, name: /رواتب الإدارة/ })).toBeInTheDocument();
  });

  it('a group that is not there is said so, with the way to the groups', async () => {
    const api = setup();
    window.history.replaceState(null, '', PAYROLL_PATHS.payGroup('90000000-0000-4000-8000-00000000dead'));
    renderScreen(<GroupSettingsPage />, { client: api.client, permissions: HR });
    expect(await screen.findByRole('heading', { level: 1, name: 'هذه المجموعة غير موجودة' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'مجموعات الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.payGroups);
  });

  it('says from which run on a change counts: after the latest one, or the first when there is none', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const first = await openGroup(api, factory.id);
    expect(await screen.findByText('ليس لهذه المجموعة مسير بعد، فيُعمل بالتغيير من أول مسير يُنشأ لها.')).toBeInTheDocument();
    first.unmount();
    // An open run takes the salary calculation method when it is calculated again, so nothing is said of it (T-0286).
    const open = await openGroup(api, defaultGroupOf(api.payroll, LIVE.id).id);
    await screen.findByRole('heading', { name: 'طريقة احتساب الراتب' });
    expect(screen.queryByText(/^آخر مسير لهذه المجموعة/)).toBeNull();
    open.unmount();
    for (const run of api.payroll.runs) if (run.month === api.thisMonth) run.status = 'REVIEWED';
    await openGroup(api, defaultGroupOf(api.payroll, LIVE.id).id);
    expect(await screen.findByText(`آخر مسير لهذه المجموعة هو مسير ${arMonth(api.thisMonth)}، ويبقى على ما أُنشئ به. يُعمل بالتغيير من مسير ${arMonth(shiftMonth(api.thisMonth, 1))}.`)).toBeInTheDocument();
  });

  it('the browser tab names the part that is open, then the group', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const first = await openGroup(api, factory.id);
    await waitFor(() => expect(document.title).toMatch(new RegExp(`^البيانات - .*${FACTORY}`)));
    first.unmount();
    await openGroup(api, factory.id, 'people');
    await waitFor(() => expect(document.title).toMatch(new RegExp(`^موظفي المسير - .*${FACTORY}`)));
  });

  it('the currency is read only, in the head of its card; whether the group is on comes last', async () => {
    const api = setup(createSettingsHandlers());
    await openGroup(api, factoryOf(api).id, undefined, grantedPermissions([...MANAGE, PERMISSION.settingsRead]));
    const currency = (await screen.findByRole('heading', { name: 'عملة الدفع' })).closest('section')!;
    expect(currency).toHaveTextContent('SAR');
    expect(within(currency).queryByRole('button')).toBeNull();
    await screen.findByRole('heading', { name: 'طريقة احتساب الراتب' });
    const heads = screen.getAllByRole('heading', { level: 2 }).map((one) => one.textContent);
    expect(heads.slice(0, 2)).toEqual(['معلومات مسير الرواتب', 'عملة الدفع']);
    expect(heads.at(-1)).toBe('حالة المجموعة');
  });

  it('the calculation part leads to the pages that exist, and only to those this reader opens', async () => {
    const api = setup();
    const factory = factoryOf(api);
    await openGroup(api, factory.id, 'calc', grantedPermissions([...MANAGE, 'eos.settlement.read', PERMISSION.loansManage]));
    const links = await screen.findAllByRole('link', { name: /^الذهاب إلى الإعدادات/ });
    expect(links.map((link) => [link.textContent, link.getAttribute('href')])).toEqual([
      ['الذهاب إلى الإعدادات البدلات', '/admin/settings/pay-components?tab=allowances'],
      ['الذهاب إلى الإعدادات السلف', '/admin/settings/pay-components?tab=loans'],
      ['الذهاب إلى الإعدادات الأجور المتغيرة', `/admin/settings/pay-components?tab=additions&group=${factory.id}`],
      ['الذهاب إلى الإعدادات الخصومات', `/admin/settings/pay-components?tab=deductions&group=${factory.id}`],
      ['الذهاب إلى الإعدادات مخالصة الإجازة', `/admin/settings/eos?tab=leave&group=${factory.id}`],
      ['الذهاب إلى الإعدادات تسوية نهاية الخدمة', `/admin/settings/eos?tab=eos&group=${factory.id}`],
    ]);
  });
});

describe('placing an employee in a pay group (T-0250 S1)', () => {
  /** The panel that chooses the people of the factory group. */
  async function openPicker(api: ReturnType<typeof setup>, groupId: string) {
    const { user } = await openGroup(api, groupId, 'people');
    await user.click(await screen.findByRole('button', { name: 'إضافة موظفين' }));
    const panel = within(await screen.findByRole('dialog', { name: 'إختر الموظفين' }));
    await panel.findByRole('table');
    return { user, panel, submit: () => user.click(panel.getByRole('button', { name: 'اختيار الموظفين' })) };
  }

  /** His checkbox, once the list is that of a month he can be moved in. */
  async function free(panel: Awaited<ReturnType<typeof openPicker>>['panel'], code: string) {
    await waitFor(() => expect(panel.getByRole('checkbox', { name: new RegExp(code) })).toBeEnabled());
    return panel.getByRole('checkbox', { name: new RegExp(code) });
  }
  /** The factory group, which pays this person since last month. */
  function factoryMember(api: ReturnType<typeof setup>) {
    const factory = factoryOf(api);
    const person = api.people.employees.find((employee) => employee.legal_entity_id === LIVE.id)!;
    placeInGroup(api.payroll, person.id, factory, api.lastMonth);
    return { factory, person };
  }

  it('proposes the first month somebody can be moved in; a run made meanwhile refuses it, a later month places them', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const [one, two] = api.people.employees.filter((person) => person.legal_entity_id === LIVE.id) as [(typeof api.people.employees)[number], (typeof api.people.employees)[number]];
    const [next, later] = [shiftMonth(api.thisMonth, 1), shiftMonth(api.thisMonth, 2)];
    const { user, panel, submit } = await openPicker(api, factory.id);
    const month = panel.getByLabelText(/ابتداءً من شهر/);
    // This month has a run of the group that pays them now.
    await waitFor(() => expect(month).toHaveValue(next));
    // Only the employees of the group's legal entity are offered.
    await waitFor(() => expect(panel.getAllByRole('checkbox')[1]).toBeEnabled());
    const offered = panel.getAllByRole('checkbox').slice(1).map((box) => box.getAttribute('aria-label')!.split(' · ')[1]);
    expect([...offered].sort()).toEqual(api.people.employees.filter((person) => person.legal_entity_id === LIVE.id && (!person.end_date || person.end_date >= `${next}-01`)).map((person) => person.employee_code).sort());

    // Nobody chosen yet.
    await submit();
    expect(await panel.findByText('اختر موظفًا واحدًا على الأقل.')).toBeInTheDocument();

    await user.click(panel.getByRole('checkbox', { name: new RegExp(one.employee_code) }));
    await user.click(panel.getByRole('checkbox', { name: new RegExp(two.employee_code) }));
    // Their group gets a run of that month while the panel is open: one reason, both names, and they stay chosen.
    await groupRun(api, defaultGroupOf(api.payroll, LIVE.id).id, next);
    await submit();
    const alert = await panel.findByRole('alert');
    expect(alert).toHaveTextContent(
      `لمجموعته الحالية أو لهذه المجموعة مسير لشهر ${arMonth(next)} (ولو مسودة أو تجريبيًا)، والشهر الذي له مسير لا تتغيّر مجموعة موظفيه. اختر شهرًا بعد آخر مسير للمجموعتين.`,
    );
    expect(within(alert).getAllByRole('listitem')).toHaveLength(2);
    expect(api.store.members).toHaveLength(0);
    expect(panel.getByText('عدد المختارين: 2')).toBeInTheDocument();
    // The list was read again and says from when each can be moved.
    expect((await panel.findAllByText(`يمكن نقله ابتداءً من ${arMonth(later)}.`)).length).toBeGreaterThan(1);

    fireEvent.change(month, { target: { value: later } });
    await submit();
    expect(await screen.findByText(`تدفع المجموعة «${FACTORY}» لمن اخترتهم ابتداءً من ${arMonth(later)}. عددهم: 2.`)).toBeInTheDocument();
    expect(api.store.members).toEqual([one, two].map(({ id }) => ({ employee_id: id, pay_group_id: factory.id, from_month: later })));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('who cannot be moved in the month cannot be chosen, and the reason stands at his name', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { panel } = await openPicker(api, factory.id);
    await waitFor(() => expect(panel.getByRole('checkbox', { name: 'اختيار كل من في القائمة' })).toBeEnabled());
    fireEvent.change(panel.getByLabelText(/ابتداءً من شهر/), { target: { value: api.thisMonth } });
    await waitFor(() => expect(panel.getByRole('checkbox', { name: 'اختيار كل من في القائمة' })).toBeDisabled());
    const [box] = panel.getAllByRole('checkbox').slice(1);
    expect(box).toBeDisabled();
    expect(box).toHaveAccessibleDescription(`يمكن نقله ابتداءً من ${arMonth(shiftMonth(api.thisMonth, 1))}.`);
  });

  it('one is placed, the other was moved meanwhile: both are said, and closing keeps what was done', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const other = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'المستودع' });
    const [one, two] = api.people.employees.filter((person) => person.legal_entity_id === LIVE.id) as [(typeof api.people.employees)[number], (typeof api.people.employees)[number]];
    const next = shiftMonth(api.thisMonth, 1);
    const { user, panel, submit } = await openPicker(api, factory.id);
    await user.click(await free(panel, one.employee_code));
    await user.click(panel.getByRole('checkbox', { name: new RegExp(two.employee_code) }));
    placeInGroup(api.payroll, two.id, other, next);
    await submit();
    expect(await panel.findByRole('alert')).toHaveTextContent(new RegExp(`نُقل إلى مجموعة أخرى بعد أن فتحت القائمة، فلم نغيّر شيئًا\\..*${two.employee_code}`));
    expect(api.store.members.filter(({ pay_group_id: id }) => id === factory.id)).toEqual([{ employee_id: one.id, pay_group_id: factory.id, from_month: next }]);
    expect(panel.getByText('نُقل هؤلاء:').parentElement).toHaveTextContent(one.employee_code);
    // The list was read again: the one is no longer among the others, and the other stands with his group of now.
    await waitFor(() => expect(panel.queryByRole('checkbox', { name: new RegExp(one.employee_code) })).toBeNull());
    expect(panel.getByRole('row', { name: new RegExp(`${two.employee_code}.*المستودع`) })).toBeInTheDocument();
    await user.click(panel.getAllByRole('button', { name: 'إغلاق' })[0]!);
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${FACTORY}» للموظف .*${one.employee_code} ابتداءً من ${arMonth(next)}`))).toBeInTheDocument();
  });

  it('an answer that is lost is said as not known, and the next try finds him placed', async () => {
    const lost = { on: true };
    const api = setup([
      http.post('*/v1/payroll/pay-groups/:id/members', async ({ request, params }) => {
        if (!lost.on) return undefined;
        lost.on = false;
        const body = (await request.clone().json()) as { employee_id: string; from_month: string };
        // The server did it; only the answer was lost.
        api.store.members.push({ employee_id: body.employee_id, pay_group_id: String(params.id), from_month: body.from_month });
        return HttpResponse.error();
      }),
    ]);
    const factory = factoryOf(api);
    const person = api.people.employees.find((employee) => employee.legal_entity_id === LIVE.id)!;
    const { user, panel, submit } = await openPicker(api, factory.id);
    await user.click(await free(panel, person.employee_code));
    await submit();
    expect(await panel.findByRole('alert')).toHaveTextContent(/لم يصل رد الخادم، فلا نعرف هل نُقل هؤلاء/);
    expect(panel.getByText('عدد المختارين: 1')).toBeInTheDocument();
    await submit();
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${FACTORY}» للموظف .*${person.employee_code}`))).toBeInTheDocument();
    expect(api.store.members).toHaveLength(1);
  });

  it('without the right on the server nothing is tried further, and the choice stays', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { user, panel, submit } = await openPicker(api, factory.id);
    const all = panel.getByRole('checkbox', { name: 'اختيار كل من في القائمة' });
    await waitFor(() => expect(all).toBeEnabled());
    await user.click(all);
    const said = panel.getByText(/^عدد المختارين: \d+$/).textContent!;
    api.store.manageAllowed = false;
    await submit();
    expect((await panel.findAllByRole('alert')).length).toBeGreaterThan(0);
    expect(panel.queryByText('لم يُنقل هؤلاء:')).toBeNull();
    expect(panel.getByText(said)).toBeInTheDocument();
    expect(api.store.members).toHaveLength(0);
  });

  it('the people come from the server for a month and a search; removing puts them in the default group from the first month that works', async () => {
    const api = setup();
    const { factory, person } = factoryMember(api);
    const second = api.people.employees.filter((employee) => employee.legal_entity_id === LIVE.id)[1]!;
    placeInGroup(api.payroll, second.id, factory, api.lastMonth);
    const next = shiftMonth(api.thisMonth, 1);
    const { user } = await openGroup(api, factory.id, 'people');
    expect(await screen.findByText(`عدد من تدفع لهم المجموعة في ${arMonth(api.thisMonth)}: 2`)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^إزالة/ }));
    expect(await screen.findByText('اختر موظفًا واحدًا على الأقل.')).toBeInTheDocument();
    await user.type(screen.getByRole('searchbox', { name: 'ابحث عن الموظف' }), person.employee_code);
    expect(await screen.findByText(`نتائج البحث في ${arMonth(api.thisMonth)}: 1`)).toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: new RegExp(person.employee_code) }));
    await user.click(screen.getByRole('button', { name: /^إزالة/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(within(dialog.getByRole('list', { name: 'من سيُزالون' })).getAllByRole('listitem')).toHaveLength(1);
    // The default group has a run of this month, so the next one is proposed.
    expect(dialog.getByLabelText(/ابتداءً من شهر/)).toHaveValue(next);
    expect(dialog.getByText(`أول شهر يمكن نقلهم كلهم فيه هو ${arMonth(next)}.`)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'إزالة' }));
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${MAIN}» للموظف .*${person.employee_code}`))).toBeInTheDocument();
    expect(api.store.members.at(-1)).toEqual({ employee_id: person.id, pay_group_id: defaultGroupOf(api.payroll, LIVE.id).id, from_month: next });

    // This month he is still paid here, and the move that is kept is said; in the next month he is not in the list.
    expect(await screen.findByText(`له نقل محفوظ إلى «${MAIN}» ابتداءً من ${arMonth(next)}. لا شهر متاح لنقله إلى «${MAIN}» قبل نقله المحفوظ.`)).toBeInTheDocument();
    await user.clear(screen.getByRole('searchbox', { name: 'ابحث عن الموظف' }));
    fireEvent.change(screen.getByLabelText('الشهر'), { target: { value: next } });
    expect(await screen.findByText(`عدد من تدفع لهم المجموعة في ${arMonth(next)}: 1`)).toBeInTheDocument();
    expect(screen.queryByText(`#${person.employee_code}`)).toBeNull();
    expect(screen.getByText(`#${second.employee_code}`)).toBeInTheDocument();
    expect(screen.getByText('عرض 1 من 1')).toBeInTheDocument();
  });

  describe('the file and the salary of a person in the list (T-0280 S6)', () => {
    const FILE = { name: /^فتح ملف / };
    const PAY = { name: /^تعديل راتب / };
    const rights = (...codes: string[]) => grantedPermissions([PERMISSION.payrollRunRead, ...codes]);

    it('each is offered by its own right', async () => {
      const api = setup();
      const { factory } = factoryMember(api);
      const view = await openGroup(api, factory.id, 'people', rights());
      await screen.findByText('عرض 1 من 1');
      expect(screen.queryByRole('link', FILE)).toBeNull();
      expect(screen.queryByRole('link', PAY)).toBeNull();
      view.unmount();
      await openGroup(api, factory.id, 'people', rights(PERMISSION.employeeRead));
      expect(await screen.findByRole('link', FILE)).toBeInTheDocument();
      expect(screen.queryByRole('link', PAY)).toBeNull();
    });

    it('without an open run of the month the salary is changed in his file', async () => {
      const api = setup();
      const { factory, person } = factoryMember(api);
      await openGroup(api, factory.id, 'people', rights(PERMISSION.employeeRead, PERMISSION.employeeWrite));
      expect(await screen.findByRole('link', FILE)).toHaveAttribute('href', `/people/employees/${person.id}`);
      expect(screen.getByRole('link', PAY)).toHaveAttribute('href', `/people/employees/${person.id}?tab=pay`);
    });

    it('with one, the drawer of the run opens over the page', async () => {
      const api = setup();
      const { factory, person } = factoryMember(api);
      await groupRun(api, factory.id, api.lastMonth);
      const { user } = await openGroup(api, factory.id, 'people', rights(PERMISSION.employeeRead, PERMISSION.employeeWrite));
      await user.click(await screen.findByRole('button', PAY));
      expect(await screen.findByRole('dialog')).toHaveTextContent(person.employee_code);
      expect(window.location.pathname).toBe(PAYROLL_PATHS.payGroup(factory.id));
    });
  });

  it('from the default group they are moved into the group that is chosen, from the first month without a run on', async () => {
    const api = setup();
    const factory = factoryOf(api);
    addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'فرع قديم', active: false });
    addPayGroup(api.payroll, { legal_entity_id: FRESH.id, name_ar: 'كيان آخر' });
    const person = api.people.employees.find((employee) => employee.legal_entity_id === LIVE.id)!;
    const next = shiftMonth(api.thisMonth, 1);
    const { user } = await openGroup(api, defaultGroupOf(api.payroll, LIVE.id).id, 'people');
    const box = await screen.findByRole('checkbox', { name: new RegExp(person.employee_code) });
    // The button stands in the line that says how many are shown or chosen, not in the head of the card.
    const line = screen.getByRole('button', { name: 'نقل الموظف لمسير أخر' }).parentElement!.parentElement!;
    expect(line).toHaveTextContent(/^عرض \d+ من \d+/);
    expect(screen.getAllByText(/^عرض \d+ من \d+$/)).toHaveLength(1);
    await user.click(screen.getByRole('button', { name: 'نقل الموظف لمسير أخر' }));
    expect(screen.getByRole('alert')).toHaveTextContent('اختر موظفًا واحدًا على الأقل.');
    await user.click(box);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(line).toHaveTextContent(/^عدد المختارين: 1 من \d+/);
    await user.click(screen.getByRole('button', { name: 'نقل الموظف لمسير أخر' }));
    const dialog = within(await screen.findByRole('dialog'));
    const target = dialog.getByRole('combobox', { name: /المجموعة التي ستدفع لهم/ });
    // Neither a group that is off nor one of another legal entity.
    expect(within(target).getAllByRole('option').map((one) => one.textContent)).toEqual(['اختر المجموعة', FACTORY]);
    expect(dialog.getByLabelText(/ابتداءً من شهر/)).toHaveValue(next);
    await user.click(dialog.getByRole('button', { name: 'نقل' }));
    expect(dialog.getByText('اختر المجموعة.')).toBeInTheDocument();
    expect(api.store.members).toHaveLength(0);
    await user.selectOptions(target, factory.id);
    await user.click(dialog.getByRole('button', { name: 'نقل' }));
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${FACTORY}» للموظف .*${person.employee_code}`))).toBeInTheDocument();
    expect(api.store.members).toEqual([{ employee_id: person.id, pay_group_id: factory.id, from_month: next }]);
  });

  it('nobody in the month is said, and an unreadable list can be read again', async () => {
    const down = { on: true };
    const api = setup([http.get('*/v1/payroll/pay-groups/:id/members', () => (down.on ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))]);
    const { user } = await openGroup(api, factoryOf(api).id, 'people');
    const again = await screen.findByRole('button', { name: /حاول|إعادة/ });
    down.on = false;
    await user.click(again);
    expect(await screen.findByText('لا تدفع المجموعة لأحد في هذا الشهر.')).toBeInTheDocument();
  });

  it('removed, the answer lost, pressed again: he is found moved and nothing is written twice (q976-14)', async () => {
    const lost = { on: true };
    const api = setup([
      http.post('*/v1/payroll/pay-groups/:id/members', async ({ request, params }) => {
        if (!lost.on) return undefined;
        lost.on = false;
        const body = (await request.clone().json()) as { employee_id: string; from_month: string };
        api.store.members.push({ employee_id: body.employee_id, pay_group_id: String(params.id), from_month: body.from_month });
        return HttpResponse.error();
      }),
    ]);
    const { factory, person } = factoryMember(api);
    const { user } = await openGroup(api, factory.id, 'people');
    await user.click(await screen.findByRole('checkbox', { name: new RegExp(person.employee_code) }));
    await user.click(screen.getByRole('button', { name: /^إزالة/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إزالة' }));
    expect(await dialog.findByText(/لم يصل رد الخادم/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'إزالة' }));
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${MAIN}» للموظف .*${person.employee_code}`))).toBeInTheDocument();
    // His first placing and the one move out.
    expect(api.store.members).toHaveLength(2);
  });

  it('a month before the latest run of the new group is refused even when he has a later move (q919-4)', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const office = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'موظفو المكتب' });
    const trying = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'مجموعة تجريبية' });
    const employee = api.people.employees.find((person) => person.legal_entity_id === LIVE.id)!;
    const [early, latest, after] = [1, 3, 4].map((months) => shiftMonth(api.thisMonth, months)) as [string, string, string];
    // He moves to the office group in the month of the factory group's latest run; no run covers the months between.
    placeInGroup(api.payroll, employee.id, office, latest);
    await groupRun(api, factory.id, latest);
    await payGroupsApi.createRun(api.client, trying.id, { month: latest, is_trial: true });
    const place = (groupId: string, from_month: string) => callApi(() => payGroupsApi.place(api.client, groupId, { employee_id: employee.id, from_month }));

    const refused = await place(factory.id, early);
    expect(refused.ok).toBe(false);
    expect(placeRefusal(refused.ok ? null : refused.failure)).toEqual({ code: 'MONTH_OPENED', month: latest });
    expect(api.store.members).toHaveLength(1);
    // A trial run is no month of the payroll: the group is joined before it.
    expect((await place(trying.id, early)).ok).toBe(true);
    // After the latest run it is as before.
    expect((await place(factory.id, after)).ok).toBe(true);
    expect(api.store.members).toHaveLength(3);
  });

  it('moved elsewhere while the page was open: he is not taken out of the other group (q976-1)', async () => {
    const api = setup();
    const { factory, person } = factoryMember(api);
    const other = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'المستودع' });
    const { user } = await openGroup(api, factory.id, 'people');
    await user.click(await screen.findByRole('checkbox', { name: new RegExp(person.employee_code) }));
    await user.click(screen.getByRole('button', { name: /^إزالة/ }));
    const dialog = within(await screen.findByRole('dialog'));
    placeInGroup(api.payroll, person.id, other, shiftMonth(api.thisMonth, 1));
    const before = structuredClone(api.store.members);
    await user.click(dialog.getByRole('button', { name: 'إزالة' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent(/نُقل إلى مجموعة أخرى بعد أن فتحت القائمة/);
    expect(api.store.members).toEqual(before);
  });


  it('people placed from different months in one panel: each month is named with its people', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const other = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'المستودع' });
    const [one, two] = api.people.employees.filter((person) => person.legal_entity_id === LIVE.id) as [(typeof api.people.employees)[number], (typeof api.people.employees)[number]];
    const [first, second] = [shiftMonth(api.thisMonth, 1), shiftMonth(api.thisMonth, 2)];
    placeInGroup(api.payroll, two.id, other, api.thisMonth);
    await groupRun(api, other.id);
    const { user, panel, submit } = await openPicker(api, factory.id);
    await user.click(await free(panel, one.employee_code));
    await user.click(panel.getByRole('checkbox', { name: new RegExp(two.employee_code) }));
    // The second one's group gets a trial run of the first month meanwhile.
    (await groupRun(api, other.id, first)).is_trial = true;
    await submit();
    await panel.findByRole('alert');
    fireEvent.change(panel.getByLabelText(/ابتداءً من شهر/), { target: { value: second } });
    await submit();
    const said = await screen.findByText(new RegExp(`للموظف .*${one.employee_code} ابتداءً من ${arMonth(first)}`));
    expect(said).toHaveTextContent(new RegExp(`للموظف .*${two.employee_code} ابتداءً من ${arMonth(second)}`));
    expect(said).not.toHaveTextContent('عددهم');
  });

  it('closing after a break still says who is not known and who was not tried', async () => {
    let calls = 0;
    const api = setup([
      http.post('*/v1/payroll/pay-groups/:id/members', () => {
        calls += 1;
        return calls === 2 ? HttpResponse.error() : undefined;
      }),
    ]);
    const factory = factoryOf(api);
    const three = api.people.employees.filter((person) => person.legal_entity_id === LIVE.id).slice(0, 3);
    const { user, panel, submit } = await openPicker(api, factory.id);
    await free(panel, three[0]!.employee_code);
    for (const { employee_code: code } of three) await user.click(panel.getByRole('checkbox', { name: new RegExp(code) }));
    await submit();
    expect(await panel.findByText('توقفنا قبل أن نصل إلى هؤلاء، فلم يُنقلوا:')).toBeInTheDocument();
    await user.click(panel.getAllByRole('button', { name: 'إغلاق' })[0]!);
    const said = await screen.findByText(new RegExp(`^تدفع المجموعة «${FACTORY}» للموظف .*${three[0]!.employee_code}`));
    expect(said).toHaveTextContent(new RegExp(`لا نعرف|فلا نعرف هل نُقلوا: .*${three[1]!.employee_code}`));
    expect(said).toHaveTextContent(new RegExp(`لم نحاول نقل هؤلاء: .*${three[2]!.employee_code}`));
  });

  it('closing when only the answer was lost does not go by without a word', async () => {
    const api = setup([http.post('*/v1/payroll/pay-groups/:id/members', () => HttpResponse.error())]);
    const factory = factoryOf(api);
    const person = api.people.employees.find((employee) => employee.legal_entity_id === LIVE.id)!;
    const { user, panel, submit } = await openPicker(api, factory.id);
    await user.click(await free(panel, person.employee_code));
    await submit();
    await panel.findByRole('alert');
    await user.click(panel.getAllByRole('button', { name: 'إغلاق' })[0]!);
    expect(await screen.findByText(new RegExp(`فلا نعرف هل نُقلوا: .*${person.employee_code}`))).toBeInTheDocument();
  });

  it('more than one page of employees can be chosen, all of them at once', async () => {
    const api = setup([], 90);
    const factory = factoryOf(api);
    const next = shiftMonth(api.thisMonth, 1);
    const all = api.people.employees.filter((person) => person.legal_entity_id === LIVE.id && (!person.end_date || person.end_date >= `${next}-01`)).length;
    expect(all).toBeGreaterThan(PLACE_LIST_SIZE);
    const { user, panel } = await openPicker(api, factory.id);
    const everybody = panel.getByRole('checkbox', { name: 'اختيار كل من في القائمة' });
    await waitFor(() => expect(everybody).toBeEnabled());
    expect(panel.getByText(`عرض ${PLACE_LIST_SIZE} من ${all}`)).toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: 'عرض المزيد' }));
    await waitFor(() => expect(panel.queryByRole('button', { name: 'عرض المزيد' })).toBeNull());
    expect(panel.getAllByRole('checkbox')).toHaveLength(all + 1);
    await user.click(everybody);
    expect(panel.getByText(`عدد المختارين: ${all}`)).toBeInTheDocument();
  });

  it('the month offered is after a trial run too', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { data } = await payGroupsApi.createRun(api.client, factory.id, { month: shiftMonth(api.thisMonth, 1), is_trial: true });
    expect(data?.is_trial).toBe(true);
    const { panel } = await openPicker(api, factory.id);
    await waitFor(() => expect(panel.getByLabelText(/ابتداءً من شهر/)).toHaveValue(shiftMonth(api.thisMonth, 2)));
  });

  it('finds an employee by his number; who was chosen before the search stays chosen', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const [one, two] = api.people.employees.filter((person) => person.legal_entity_id === LIVE.id) as [(typeof api.people.employees)[number], (typeof api.people.employees)[number]];
    const { user, panel } = await openPicker(api, factory.id);
    await user.click(await free(panel, one.employee_code));
    await user.type(panel.getByRole('searchbox', { name: 'ابحث عن الموظف' }), two.employee_code);
    await waitFor(() => expect(panel.getAllByRole('row')).toHaveLength(2));
    await user.click(panel.getByRole('checkbox', { name: new RegExp(two.employee_code) }));
    expect(panel.getByText('عدد المختارين: 2')).toBeInTheDocument();
  });
});

describe('pay groups on the runs (T-0250 S1)', () => {
  beforeEach(() => window.history.replaceState(null, '', '/payroll/runs'));

  it('a company with default groups only sees its legal entities, and no choice of a group', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const rows = await screen.findAllByRole('heading', { level: 4 });
    await screen.findByRole('link', { name: FRESH.name_ar });
    expect(rows).toHaveLength(2);
    expect(screen.queryByText(MAIN)).toBeNull();

    await user.click(screen.getByRole('button', { name: 'تصفية' }));
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الكيان النظامي' }), FRESH.id);
    await waitFor(() => expect(screen.getAllByRole('heading', { level: 4 })).toHaveLength(1));
    await user.click(screen.getByRole('button', { name: `بدء إعداد كشف الرواتب (${FRESH.name_ar})` }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByRole('combobox', { name: /الكيان النظامي/ })).toHaveValue(FRESH.id);
    expect(dialog.queryByRole('combobox', { name: /مجموعة الرواتب/ })).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/payroll\/runs\/.+/));
    // Made as before: the run of the legal entity, which is the run of its default group.
    expect(api.payroll.runs.at(-1)).toMatchObject({ legal_entity_id: FRESH.id, pay_group_id: defaultGroupOf(api.payroll, FRESH.id).id });
  });

  it('names each group with what tells it apart, and leads to its own runs', async () => {
    const api = setup();
    const factory = factoryOf(api);
    await groupRun(api, factory.id);
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: grantedPermissions(READ) });
    await waitFor(() => expect(screen.getAllByRole('heading', { level: 4 }).map((row) => row.textContent)).toEqual([`${LIVE.name_ar}${MAIN}`, FACTORY, FRESH.name_ar]));
    expect(screen.getByRole('link', { name: FACTORY })).toHaveAttribute('href', PAYROLL_PATHS.groupRuns(factory.id));
  });

  it('a link to the runs of one group opens the page of that group', async () => {
    const api = setup();
    const factory = factoryOf(api);
    window.history.replaceState(null, '', `/payroll/runs?entity=${LIVE.id}&group=${factory.id}`);
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await waitFor(() => expect(window.location.pathname).toBe(PAYROLL_PATHS.groupRuns(factory.id)));
  });

  it('a new run asks for the group where there is a choice and makes the run of that group', async () => {
    const api = setup();
    const factory = factoryOf(api);
    window.history.replaceState(null, '', PAYROLL_PATHS.newRun(LIVE.id, api.thisMonth));
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const dialog = within(await screen.findByRole('dialog'));
    const group = (await dialog.findByRole('combobox', { name: /مجموعة الرواتب/ })) as HTMLSelectElement;
    expect([...group.options].map(({ value }) => value)).toEqual([defaultGroupOf(api.payroll, LIVE.id).id, factory.id]);
    expect(group).toHaveValue(defaultGroupOf(api.payroll, LIVE.id).id);

    // The default group has its run of this month already, and the sentence speaks of the group.
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    expect(await dialog.findByText('يوجد مسير لهذه المجموعة في هذا الشهر. افتحه من القائمة.')).toBeInTheDocument();

    await user.selectOptions(group, factory.id);
    // Turned off in another tab meanwhile: the server refuses, and the field says why.
    factory.active = false;
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    expect(await dialog.findByText('هذه المجموعة موقوفة ولا يُنشأ لها مسير. اختر مجموعة أخرى أو فعّلها من مجموعات الرواتب.')).toBeInTheDocument();
    expect(api.payroll.runs.some((run) => run.pay_group_id === factory.id)).toBe(false);

    factory.active = true;
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/payroll\/runs\/.+/));
    expect(api.payroll.runs.find((run) => run.pay_group_id === factory.id)).toMatchObject({
      legal_entity_id: LIVE.id,
      month: api.thisMonth,
      status: 'DRAFT',
      is_trial: false,
      pay_group: { name_ar: FACTORY, is_default: false },
    });
  });

  it('a trial run is offered for the group that never locked a run, in an entity whose default group did', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    // The default group has a run of this month and locked one before: its menu has no trial run.
    await user.click(await screen.findByRole('button', { name: `إجراءات مجموعة ${LIVE.name_ar}` }));
    expect(screen.getByRole('menuitem', { name: 'عرض جميع المسيرات' })).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: 'إنشاء مسير تجريبي' })).toBeNull();
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${FACTORY}` }));
    await user.click(await screen.findByRole('menuitem', { name: 'إنشاء مسير تجريبي' }));
    const dialog = within(await screen.findByRole('dialog'));
    const group = dialog.getByRole('combobox', { name: /مجموعة الرواتب/ }) as HTMLSelectElement;
    expect([...group.options].map(({ value }) => value)).toEqual([factory.id]);
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير التجريبي' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/payroll\/runs\/.+/));
    expect(api.payroll.runs.find((run) => run.is_trial)).toMatchObject({ legal_entity_id: LIVE.id, pay_group_id: factory.id, month: api.thisMonth });
  });
});

describe('a run that pays nobody (T-0250 S1)', () => {
  /** A calculated run of a group that holds nobody. */
  async function emptyRun(api: ReturnType<typeof setup>) {
    const run = await groupRun(api, factoryOf(api).id);
    calculate(api.payroll, run);
    return run;
  }
  const lock = (api: ReturnType<typeof setup>, run: PayrollRun) => {
    Object.assign(run, { status: 'LOCKED', reviewed_at: LOCKED_AT, approved_at: LOCKED_AT, locked_at: LOCKED_AT, approval_request_id: '92000000-0000-4000-8000-00000000aaaa' });
    trackRun(api.payroll, run);
  };

  it('pays only the people its group holds in its month', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const employee = api.people.employees[0]!;
    placeInGroup(api.payroll, employee.id, factory, api.thisMonth);
    const run = await groupRun(api, factory.id);
    calculate(api.payroll, run);
    expect(run).toMatchObject({ employee_count: 1, nobody_to_pay: false });
    expect(api.payroll.payslips.get(run.id)!.map(({ employee_id }) => employee_id)).toEqual([employee.id]);
    // The default group's run of the same month no longer pays him.
    const main = api.payroll.runs.find((other) => other.month === api.thisMonth && other.pay_group_id === defaultGroupOf(api.payroll, LIVE.id).id)!;
    calculate(api.payroll, main);
    expect(api.payroll.payslips.get(main.id)!.some(({ employee_id }) => employee_id === employee.id)).toBe(false);
  });

  it('says "nobody to pay" on its page with its group, and what to do next', async () => {
    const api = setup();
    const run = await emptyRun(api);
    expect(run).toMatchObject({ status: 'CALCULATED', employee_count: 0, nobody_to_pay: true });
    const { user } = renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunPage runId={run.id} /></ThemeScopeProvider>, { client: api.client, permissions: HR });
    await screen.findByRole('heading', { level: 1 });
    const notes = await openNotes(user);
    expect(notes.getByText(NOBODY)).toBeInTheDocument();
    expect(notes.getByText(/ليس له خطوة صرف ولا ملف بنك\. أرسله للموافقة وأقفله كأي مسير، ليمكن إنشاء مسير الشهر التالي لمجموعته\./)).toBeInTheDocument();
    await closePanel(user);
    // Its own list in the path, not the default group's.
    expect(await screen.findByRole('link', { name: FACTORY })).toHaveAttribute('href', PAYROLL_PATHS.groupRuns(run.pay_group_id!));
  });

  it('has no payment step once it is locked, while a locked run that pays people has one', async () => {
    const api = setup();
    const run = await emptyRun(api);
    lock(api, run);
    const paying = api.payroll.runs.find(({ status, id }) => status === 'LOCKED' && id !== run.id)!;
    trackRun(api.payroll, paying);
    const permissions = grantedPermissions([...MANAGE, PERMISSION.payrollRunLock, PERMISSION.payrollRunExport]);

    const empty = renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunPage runId={run.id} /></ThemeScopeProvider>, { client: api.client, permissions });
    await screen.findByRole('heading', { level: 1 });
    const notes = await openNotes(empty.user);
    expect(notes.getByText(NOBODY)).toBeInTheDocument();
    expect(notes.getByText(/ليس له خطوة صرف ولا ملف بنك\. أُقفل ليمكن إنشاء مسير الشهر التالي لمجموعته\./)).toBeInTheDocument();
    await closePanel(empty.user);
    expect(within(screen.getByRole('list', { name: 'مراحل المسير' })).getAllByRole('listitem').map((item) => item.textContent)).toEqual([expect.stringContaining('احتساب'), expect.stringContaining('مراجعة')]);
    expect(screen.queryByRole('link', { name: 'الانتقال للدفع' })).toBeNull();
    // No bank file and no handover sheet either (u866-7).
    const offered = await runActions(empty.user);
    expect(offered).not.toContain(BANK_FILE);
    expect(offered).not.toContain('كشف تسليم الرواتب');
    empty.unmount();

    const other = renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunPage runId={paying.id} /></ThemeScopeProvider>, { client: api.client, permissions });
    await screen.findByRole('heading', { level: 1 });
    const ways = await screen.findAllByRole('link', { name: 'الانتقال للدفع' });
    expect(ways.some((link) => link.getAttribute('href') === PAYROLL_PATHS.payments(paying.id))).toBe(true);
    expect(within(screen.getByRole('list', { name: 'مراحل المسير' })).getAllByRole('listitem')).toHaveLength(3);
    expect(await runActions(other.user)).toContain(BANK_FILE);
    expect((await openNotes(other.user)).queryByText(NOBODY)).toBeNull();
  });

  it('says "nobody to pay" in the list instead of the way to its payments', async () => {
    const api = setup();
    const run = await emptyRun(api);
    lock(api, run);
    window.history.replaceState(null, '', PAYROLL_PATHS.monthRuns({ month: run.month, view: 'list' }));
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const table = await screen.findByRole('table');
    const row = (await within(table).findByText(FACTORY)).closest('tr')!;
    expect(within(row).getAllByText(NOBODY).length).toBeGreaterThan(0);
    expect(row.querySelector(`a[href="${PAYROLL_PATHS.payments(run.id)}"]`)).toBeNull();
  });
});
