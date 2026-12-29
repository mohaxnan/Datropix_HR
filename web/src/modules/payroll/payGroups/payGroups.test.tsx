import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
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
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunPage } from '../PayrollRunPage';
import { PayrollRunsPage } from '../PayrollRunsPage';
import type { PayrollRun } from '../payrollTypes';
import { payGroupsApi } from './payGroupsApi';
import { placeRefusal } from './payGroupsModel';
import { PayGroupsPage } from './PayGroupsPage';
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

function setup() {
  const people = createPeopleDb({ count: 8 });
  const payroll = createPayrollDb({ people });
  /** How often the list of groups was read, to wait for it before saying what is NOT on the screen. */
  const seen = { groups: 0 };
  const client = createMockApiClient([
    http.get('*/v1/payroll/pay-groups', () => {
      seen.groups += 1;
      return undefined;
    }),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  return { client, people, payroll, seen, thisMonth: monthOf(payroll.today), store: payGroupsOf(payroll) };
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

const groupsTable = (entity = LIVE) => within(screen.getByRole('table', { name: `مجموعات الرواتب في ${entity.name_ar}` }));
const rowOf = (name: string, entity = LIVE) => within(groupsTable(entity).getByRole('rowheader', { name: new RegExp(name) }).closest('tr')!);
const button = (action: string, group: string) => new RegExp(`^${action}\\s+${group}$`);

beforeEach(() => window.history.replaceState(null, '', '/payroll/pay-groups'));
afterEach(() => vi.restoreAllMocks());

describe('the pay groups screen (T-0250 S1)', () => {
  it('opens for readers of payroll runs', () => {
    expect(ROUTE_PERMISSIONS['/payroll/pay-groups']).toEqual([PERMISSION.payrollRunRead]);
    expect(PAYROLL_PATHS.payGroups).toBe('/payroll/pay-groups');
  });

  it('lists the groups of each legal entity and marks the default one, which is never turned off', async () => {
    const api = setup();
    factoryOf(api);
    await openGroups(api);
    expect(screen.getByRole('heading', { level: 2, name: FRESH.name_ar })).toBeInTheDocument();
    const main = rowOf(MAIN);
    expect(main.getByText('الأساسية')).toBeInTheDocument();
    expect(main.getByText('مفعّلة')).toBeInTheDocument();
    expect(main.getByRole('button', { name: button('تغيير الاسم', MAIN) })).toBeInTheDocument();
    expect(main.queryByRole('button', { name: /^إيقاف/ })).toBeNull();
    const factory = rowOf(FACTORY);
    expect(factory.getByText('Factory workers')).toBeInTheDocument();
    expect(factory.queryByText('الأساسية')).toBeNull();
    expect(factory.getByRole('button', { name: button('إيقاف', FACTORY) })).toBeInTheDocument();
    expect(factory.getByRole('button', { name: button('نقل موظف إليها', FACTORY) })).toBeInTheDocument();
    // The other entity has its default group only.
    expect(groupsTable(FRESH).getAllByRole('row')).toHaveLength(2);
  });

  it('shows the list without any control to a reader, and no placement without the right to read employees', async () => {
    const api = setup();
    factoryOf(api);
    const reader = await openGroups(api, grantedPermissions(READ));
    expect(groupsTable().getByRole('rowheader', { name: new RegExp(FACTORY) })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'مجموعة جديدة' })).toBeNull();
    expect(screen.queryByRole('columnheader', { name: 'الإجراءات' })).toBeNull();
    expect(screen.queryByRole('button', { name: /تغيير الاسم|إيقاف|نقل موظف/ })).toBeNull();
    reader.unmount();

    await openGroups(api, grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage]));
    expect(screen.getByRole('button', { name: 'مجموعة جديدة' })).toBeInTheDocument();
    expect(rowOf(FACTORY).getByRole('button', { name: button('إيقاف', FACTORY) })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /نقل موظف/ })).toBeNull();
  });

  it('says so when the reader may not read pay groups', async () => {
    const api = setup();
    api.store.readAllowed = false;
    renderScreen(<PayGroupsPage />, { client: api.client, permissions: HR });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(screen.queryByRole('table')).toBeNull();
  });

  it('creates a group of a legal entity; a missing or a taken name is said under the field', async () => {
    const api = setup();
    const { user } = await openGroups(api);
    await user.click(screen.getByRole('button', { name: 'مجموعة جديدة' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByRole('combobox', { name: /الكيان النظامي/ }), LIVE.id);

    await user.click(dialog.getByRole('button', { name: 'إنشاء المجموعة' }));
    expect(await dialog.findByText('اكتب اسم المجموعة.')).toBeInTheDocument();
    expect(api.store.groups.filter((group) => !group.is_default)).toHaveLength(0);

    await user.type(dialog.getByLabelText(/الاسم بالعربية/), MAIN);
    await user.click(dialog.getByRole('button', { name: 'إنشاء المجموعة' }));
    expect(await dialog.findByText('في هذا الكيان النظامي مجموعة بهذا الاسم. اختر اسمًا آخر.')).toBeInTheDocument();

    await user.clear(dialog.getByLabelText(/الاسم بالعربية/));
    await user.type(dialog.getByLabelText(/الاسم بالعربية/), `  ${FACTORY} `);
    await user.type(dialog.getByLabelText(/الاسم بالإنجليزية/), 'Factory workers');
    await user.click(dialog.getByRole('button', { name: 'إنشاء المجموعة' }));

    expect(await screen.findByText(`أُنشئت المجموعة «${FACTORY}».`)).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.store.groups.find((group) => !group.is_default)).toMatchObject({
      legal_entity_id: LIVE.id,
      name_ar: FACTORY,
      name_en: 'Factory workers',
      active: true,
      is_default: false,
    });
    expect(rowOf(FACTORY).getByText('مفعّلة')).toBeInTheDocument();
  });

  it('renames a group, and the change is refused without payroll.run.manage on the server', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { user } = await openGroups(api);
    await user.click(rowOf(FACTORY).getByRole('button', { name: button('تغيير الاسم', FACTORY) }));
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
    expect(groupsTable().getByRole('rowheader', { name: /عمال المستودع/ })).toBeInTheDocument();
  });

  it('turns a group off and on again; a group that is off takes no employee', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const { user } = await openGroups(api);
    await user.click(rowOf(FACTORY).getByRole('button', { name: button('إيقاف', FACTORY) }));
    let dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/لا يُنشأ لهذه المجموعة مسير جديد ولا يُنقل إليها موظف/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'إيقاف المجموعة' }));
    expect(await screen.findByText(`أُوقفت المجموعة «${FACTORY}».`)).toBeInTheDocument();
    expect(factory.active).toBe(false);
    expect(rowOf(FACTORY).getByText('موقوفة')).toBeInTheDocument();
    expect(rowOf(FACTORY).queryByRole('button', { name: /نقل موظف/ })).toBeNull();

    await user.click(rowOf(FACTORY).getByRole('button', { name: button('تفعيل', FACTORY) }));
    dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'تفعيل المجموعة' }));
    expect(await screen.findByText(`فُعّلت المجموعة «${FACTORY}».`)).toBeInTheDocument();
    expect(factory.active).toBe(true);
    expect(rowOf(FACTORY).getByText('مفعّلة')).toBeInTheDocument();
  });

  it('a group with an unrun past month is not turned off, and the sentence names that month', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const employee = api.people.employees[0]!;
    const unrun = shiftMonth(api.thisMonth, -2);
    // He was in the group for two months that it has no run for, and is back in the default group.
    placeInGroup(api.payroll, employee.id, factory, unrun);
    placeInGroup(api.payroll, employee.id, defaultGroupOf(api.payroll, LIVE.id), api.thisMonth);
    const { user } = await openGroups(api);
    await user.click(rowOf(FACTORY).getByRole('button', { name: button('إيقاف', FACTORY) }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إيقاف المجموعة' }));

    const alert = await dialog.findByRole('alert');
    expect(alert).toHaveTextContent(`لم تُوقف المجموعة: كان فيها موظفون في ${arMonth(unrun)}، وليس لها مسير لذلك الشهر، فلم يُصرف لهم منها.`);
    expect(alert).toHaveTextContent(`أنشئ مسير ${arMonth(unrun)} لهذه المجموعة، ثم أقفله أو تخطَّ شهره من صفحته، ثم أوقفها.`);
    expect(factory.active).toBe(true);
    await user.click(dialog.getByRole('button', { name: 'إبقاؤها مفعّلة' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(rowOf(FACTORY).getByText('مفعّلة')).toBeInTheDocument();
  });

  it('a group that still pays somebody is not turned off, and the sentence says what to do', async () => {
    const api = setup();
    const factory = factoryOf(api);
    placeInGroup(api.payroll, api.people.employees[0]!.id, factory, shiftMonth(api.thisMonth, 1));
    const { user } = await openGroups(api);
    await user.click(rowOf(FACTORY).getByRole('button', { name: button('إيقاف', FACTORY) }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إيقاف المجموعة' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('لم تُوقف المجموعة: ما زالت تدفع لموظفين هذا الشهر أو في شهر قادم. انقلهم إلى مجموعة أخرى، ولو إلى الأساسية.');
    expect(factory.active).toBe(true);
  });
});

describe('placing an employee in a pay group (T-0250 S1)', () => {
  it('a month that a run opened already is refused with that month; a later month places him', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const employee = api.people.employees[0]!;
    const next = shiftMonth(api.thisMonth, 1);
    const { user } = await openGroups(api);
    await user.click(rowOf(FACTORY).getByRole('button', { name: button('نقل موظف إليها', FACTORY) }));
    const dialog = within(await screen.findByRole('dialog'));
    const select = dialog.getByRole('combobox', { name: /^الموظف/ }) as HTMLSelectElement;
    await waitFor(() => expect(select).toBeEnabled());
    // Only the employees of the group's legal entity are offered.
    const offered = [...select.options].map(({ value }) => value).filter(Boolean);
    expect([...offered].sort()).toEqual(api.people.employees.filter((person) => person.legal_entity_id === LIVE.id).map(({ id }) => id).sort());

    // Nobody chosen yet.
    await user.click(dialog.getByRole('button', { name: 'انقل الموظف' }));
    expect(await dialog.findByText('اختر الموظف.')).toBeInTheDocument();

    await user.selectOptions(select, employee.id);
    const month = dialog.getByLabelText(/ابتداءً من شهر/);
    expect(month).toHaveValue(api.thisMonth);
    // This month has a run of his current (default) group.
    await user.click(dialog.getByRole('button', { name: 'انقل الموظف' }));
    expect(
      await dialog.findByText(
        `لمجموعته الحالية أو لهذه المجموعة مسير لشهر ${arMonth(api.thisMonth)} (ولو مسودة أو تجريبيًا)، والشهر الذي له مسير لا تتغيّر مجموعة موظفيه. اختر شهرًا بعد آخر مسير للمجموعتين.`,
      ),
    ).toBeInTheDocument();
    expect(api.store.members).toHaveLength(0);

    fireEvent.change(month, { target: { value: next } });
    await user.click(dialog.getByRole('button', { name: 'انقل الموظف' }));
    const done = await screen.findByText(new RegExp(`^تدفع المجموعة «${FACTORY}» للموظف`));
    expect(done).toHaveTextContent(`${employee.full_name_ar} · ${employee.employee_code} ابتداءً من ${arMonth(next)}.`);
    expect(api.store.members).toEqual([{ employee_id: employee.id, pay_group_id: factory.id, from_month: next }]);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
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

  it('finds an employee by his number, and says when he is in the group already', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const employee = api.people.employees[1]!;
    const next = shiftMonth(api.thisMonth, 1);
    placeInGroup(api.payroll, employee.id, factory, next);
    const { user } = await openGroups(api);
    await user.click(rowOf(FACTORY).getByRole('button', { name: button('نقل موظف إليها', FACTORY) }));
    const dialog = within(await screen.findByRole('dialog'));
    const select = dialog.getByRole('combobox', { name: /^الموظف/ }) as HTMLSelectElement;
    await user.type(dialog.getByRole('searchbox', { name: 'ابحث عن الموظف' }), employee.employee_code);
    await waitFor(() => expect([...select.options].map(({ value }) => value)).toEqual(['', employee.id]));
    await waitFor(() => expect(select).toBeEnabled());
    await user.selectOptions(select, employee.id);
    fireEvent.change(dialog.getByLabelText(/ابتداءً من شهر/), { target: { value: next } });
    await user.click(dialog.getByRole('button', { name: 'انقل الموظف' }));
    expect(await dialog.findByText('هذه المجموعة تدفع لهذا الموظف في ذلك الشهر من قبل، فلا حاجة لنقله.')).toBeInTheDocument();
  });
});

describe('pay groups on the runs (T-0250 S1)', () => {
  beforeEach(() => window.history.replaceState(null, '', '/payroll/runs'));

  it('a company with default groups only sees no group, no filter and no choice', async () => {
    const api = setup();
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const table = within(await screen.findByRole('table'));
    await waitFor(() => expect(api.seen.groups).toBeGreaterThan(0));
    await screen.findByRole('option', { name: FRESH.name_ar });
    expect(table.queryByText(MAIN)).toBeNull();
    expect(screen.queryByRole('combobox', { name: 'مجموعة الرواتب' })).toBeNull();

    await user.selectOptions(screen.getByRole('combobox', { name: 'الكيان النظامي' }), FRESH.id);
    // The entity has no run yet: the header and the empty list both offer a new one.
    await waitFor(() => expect(screen.queryByRole('table')).toBeNull());
    await user.click((await screen.findAllByRole('button', { name: 'مسير جديد' }))[0]!);
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByRole('combobox', { name: /الكيان النظامي/ })).toHaveValue(FRESH.id);
    expect(dialog.queryByRole('combobox', { name: /مجموعة الرواتب/ })).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/payroll\/runs\/.+/));
    // Made as before: the run of the legal entity, which is the run of its default group.
    expect(api.payroll.runs.at(-1)).toMatchObject({ legal_entity_id: FRESH.id, pay_group_id: defaultGroupOf(api.payroll, FRESH.id).id });
  });

  it('names the group of each run and filters the list by it', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const run = await groupRun(api, factory.id);
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: grantedPermissions(READ) });
    const table = within(await screen.findByRole('table'));
    expect(await table.findByText(FACTORY)).toBeInTheDocument();
    // The default group is named once the groups are read: its entity has another group.
    await waitFor(() => expect(table.getAllByText(MAIN)).toHaveLength(2));
    await screen.findByRole('option', { name: FRESH.name_ar });
    expect(table.getAllByRole('row')).toHaveLength(4);
    expect(screen.getByRole('link', { name: 'مجموعات الرواتب' })).toHaveAttribute('href', '/payroll/pay-groups');

    const filter = screen.getByRole('combobox', { name: 'مجموعة الرواتب' }) as HTMLSelectElement;
    // Without a chosen entity the entity tells two groups of one name apart.
    expect([...filter.options].map(({ text }) => text)).toContain(`${MAIN} · ${FRESH.name_ar}`);
    fireEvent.change(filter, { target: { value: factory.id } });
    await waitFor(() => expect(new URLSearchParams(window.location.search).get('group')).toBe(factory.id));
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2));
    expect(within(screen.getByRole('table')).getByRole('link')).toHaveAttribute('href', PAYROLL_PATHS.run(run.id));
  });

  it('a new run asks for the group where there is a choice and makes the run of that group', async () => {
    const api = setup();
    const factory = factoryOf(api);
    window.history.replaceState(null, '', PAYROLL_PATHS.runsOf(LIVE.id));
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: 'مسير جديد' }));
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
    window.history.replaceState(null, '', PAYROLL_PATHS.runsOf(LIVE.id));
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await screen.findByRole('table');
    await user.click(await screen.findByRole('button', { name: 'إنشاء مسير تجريبي' }));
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
    expect(notes.getByText(/ليس له خطوة صرف ولا ملف بنك\. أرسله للاعتماد وأقفله كأي مسير، ليمكن إنشاء مسير الشهر التالي لمجموعته\./)).toBeInTheDocument();
    await closePanel(user);
    // Its own list in the path, not the default group's.
    expect(await screen.findByRole('link', { name: FACTORY })).toHaveAttribute('href', PAYROLL_PATHS.runsOf(run.legal_entity_id, run.pay_group_id));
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
    expect(screen.queryByRole('link', { name: 'صرف الرواتب' })).toBeNull();
    // No bank file and no handover sheet either (u866-7).
    const offered = await runActions(empty.user);
    expect(offered).not.toContain(BANK_FILE);
    expect(offered).not.toContain('كشف تسليم الرواتب');
    empty.unmount();

    const other = renderScreen(<ThemeScopeProvider value="payroll"><PayrollRunPage runId={paying.id} /></ThemeScopeProvider>, { client: api.client, permissions });
    await screen.findByRole('heading', { level: 1 });
    const ways = await screen.findAllByRole('link', { name: 'صرف الرواتب' });
    expect(ways.some((link) => link.getAttribute('href') === PAYROLL_PATHS.payments(paying.id))).toBe(true);
    expect(within(screen.getByRole('list', { name: 'مراحل المسير' })).getAllByRole('listitem')).toHaveLength(3);
    expect(await runActions(other.user)).toContain(BANK_FILE);
    expect((await openNotes(other.user)).queryByText(NOBODY)).toBeNull();
  });

  it('says "nobody to pay" in the list instead of the way to its payments', async () => {
    const api = setup();
    const run = await emptyRun(api);
    lock(api, run);
    window.history.replaceState(null, '', '/payroll/runs');
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const table = await screen.findByRole('table');
    const row = (await within(table).findByText(FACTORY)).closest('tr')!;
    expect(within(row).getAllByText(NOBODY).length).toBeGreaterThan(0);
    expect(row.querySelector(`a[href="${PAYROLL_PATHS.payments(run.id)}"]`)).toBeNull();
  });
});
