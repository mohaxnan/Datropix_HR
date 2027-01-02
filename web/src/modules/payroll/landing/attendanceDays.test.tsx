import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { groupSettingsOf } from '@/mocks/payGroupPageMock';
import { addPayGroup, payGroupsOf } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRoutePage } from '../PayrollRoutePage';
import { PayrollRunsPage } from '../PayrollRunsPage';
import type { PayrollRun } from '../payrollTypes';
import { sheetLinks } from '../sheetLinks';
import { daysStateOf } from './AttendanceDays';
import type { MonthSteps } from './landingModel';

// The days whose attendance a run counts, where they are not those of its month (T-0288).
vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollComponentManage, PERMISSION.timeAttendanceRead]);
const READER = grantedPermissions([PERMISSION.payrollRunRead]);
const FACTORY = 'عمال المصنع';
const DAYS = 'من 01 ديسمبر إلى 25 ديسمبر 2026';

/** A group that counts attendance to the 25th, with its run of December. */
async function setup() {
  const people = createPeopleDb({ count: 4 });
  const payroll = createPayrollDb({ people, today: '2026-12-18' });
  const group = addPayGroup(payroll, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: FACTORY });
  groupSettingsOf(payroll, group.id).cutoff_day = 25;
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  await payGroupsApi.createRun(client, group.id, { month: '2026-12', is_trial: false });
  return { client, people, payroll, group, run: payroll.runs.find((run) => run.pay_group_id === group.id)! };
}
type Api = Awaited<ReturnType<typeof setup>>;
const show = (api: Api, path: string = PAYROLL_PATHS.runs, permissions = HR) => {
  window.history.replaceState(null, '', path);
  const page = path.startsWith(`${PAYROLL_PATHS.runs}/`) ? <PayrollRoutePage /> : <PayrollRunsPage />;
  return renderScreen(<ThemeScopeProvider value="payroll">{page}</ThemeScopeProvider>, { client: api.client, permissions });
};
const factoryRow = async () => within((await screen.findByRole('link', { name: FACTORY })).closest('li')!);

beforeEach(() => {
  window.localStorage.clear();
  vi.useFakeTimers({ now: new Date('2026-12-18T09:00:00Z'), toFake: ['Date'] });
  return () => vi.useRealTimers();
});

describe('on the page of the runs', () => {
  it('a second bar names the days, leads to their sheet, and changes the last one for this month alone', async () => {
    const api = await setup();
    const { user } = show(api);
    const row = await factoryRow();
    await user.click(row.getByRole('button', { name: new RegExp(`^فترة المتغيرات: ${DAYS}`) }));
    const popover = await screen.findByRole('dialog', { name: 'فترة المتغيرات' });
    expect(popover).toHaveTextContent('25 يومًا');
    // The run keeps the source it was opened with, and the page is not told which: the sentence has its condition (q1177-1).
    expect(popover).toHaveTextContent('إن كان المسير يأخذ من الحضور');
    expect(within(popover).getByRole('link', { name: 'عرض كشف الحضور' })).toHaveAttribute('href', `/time/sheet?entity=${api.run.legal_entity_id}&group=${api.group.id}&month=2026-12`);
    await user.click(within(popover).getByRole('button', { name: 'تغيير تاريخ الاستقطاع' }));
    // The settings are read first, in a dialog of their own.
    const last = await screen.findByLabelText(/^نهاية الفترة/);
    const dialog = screen.getByRole('dialog', { name: 'فترة المتغيرات: ديسمبر 2026' });
    await user.clear(last);
    await user.type(last, '2026-12-20');
    await user.click(within(dialog).getByRole('button', { name: 'تأكيد' }));
    await waitFor(() => expect(api.run.attendance_window?.to).toBe('2026-12-20'));
    expect(await (await factoryRow()).findByText(/تاريخ الاستقطاع 20 ديسمبر/)).toBeInTheDocument();
  });

  it('a group that counts its calendar month has one bar and no cut-off date', async () => {
    const api = await setup();
    api.run.attendance_window = { from: api.run.period_start, to: api.run.period_end };
    show(api);
    const row = await factoryRow();
    expect(row.queryByText(/تاريخ الاستقطاع/)).toBeNull();
    expect(row.queryByRole('button', { name: /^فترة المتغيرات/ })).toBeNull();
  });

  it('who only reads sees the date and is offered no change; nor is anybody once the run is sent', async () => {
    const api = await setup();
    const first = show(api, PAYROLL_PATHS.runs, READER);
    expect((await factoryRow()).getByText('تاريخ الاستقطاع 25 ديسمبر').closest('button')).toBeNull();
    first.unmount();
    api.run.status = 'REVIEWED';
    show(api);
    expect((await factoryRow()).getByText('تاريخ الاستقطاع 25 ديسمبر').closest('button')).toBeNull();
  });
});

describe('before the run is started', () => {
  const bar = async () => (await factoryRow()).findByRole('button', { name: /^فترة المتغيرات/ });
  /** The same group without its run. */
  async function waiting() {
    const api = await setup();
    api.payroll.runs.splice(api.payroll.runs.indexOf(api.run), 1);
    return api;
  }

  it('a bar says that the data is collected, of which days, what counts until the last of them, and leads to both', async () => {
    const api = await waiting();
    const { user } = show(api);
    const button = await bar();
    expect(button).toHaveTextContent('جارٍ جمع بيانات الحضور');
    expect(button).toHaveAccessibleName(expect.stringContaining('إلى 25 ديسمبر 2026'));
    // The run comes after them.
    expect((await factoryRow()).getAllByText(/^لم يبدأ مسير الرواتب/).length).toBeGreaterThan(0);
    await user.click(button);
    const popover = within(await screen.findByRole('dialog', { name: 'فترة المتغيرات' }));
    expect(popover.getByText('تاريخ الاستقطاع 25 ديسمبر')).toBeInTheDocument();
    expect(popover.queryByText(/إن كان المسير/)).toBeNull();
    expect(popover.getByText(/حتى 25 ديسمبر تدخل في مسير ديسمبر 2026/)).toBeInTheDocument();
    expect(popover.getByRole('link', { name: 'عرض كشف الحضور' })).toHaveAttribute('href', expect.stringContaining(`group=${api.group.id}&month=2026-12`));
    await user.click(popover.getByRole('button', { name: 'تغيير تاريخ الاستقطاع' }));
    expect(await screen.findByLabelText(/^نهاية الفترة/)).toBeInTheDocument();
  });

  it('who may not open the sheet sees why', async () => {
    const { user } = show(await waiting(), PAYROLL_PATHS.runs, READER);
    await user.click(await bar());
    const popover = within(await screen.findByRole('dialog', { name: 'فترة المتغيرات' }));
    expect(popover.getByRole('button', { name: 'عرض كشف الحضور' })).toHaveAccessibleDescription('ليست لديك صلاحية فتح كشف الحضور.');
    expect(popover.queryByRole('button', { name: 'تغيير تاريخ الاستقطاع' })).toBeNull();
    await user.click(popover.getByRole('button', { name: 'إغلاق' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('claims nothing of a month the server does not name, or when the settings cannot be read', async () => {
    const api = await waiting();
    const first = show(api, `${PAYROLL_PATHS.runs}?month=2027-01`);
    expect((await factoryRow()).queryByRole('button', { name: /^فترة المتغيرات/ })).toBeNull();
    first.unmount();
    const client = createMockApiClient([http.get('*/v1/payroll/pay-groups/:id/settings', () => HttpResponse.error()), ...createPeopleHandlers(api.people), ...createPayrollHandlers(api.payroll)]);
    show({ ...api, client });
    const row = await factoryRow();
    await waitFor(() => expect(row.getAllByText(/^لم يبدأ مسير الرواتب/).length).toBeGreaterThan(0));
    expect(row.queryByRole('button', { name: /^فترة المتغيرات/ })).toBeNull();
    // ... and that they could not be read is said, by name (q1177-4).
    const said = (await screen.findByText(/^تعذّر تحميل أيام الحضور لهذه المجموعات/)).closest<HTMLElement>('[role="alert"]')!;
    expect(said).toHaveTextContent(FACTORY);
    expect(within(said).getByRole('button', { name: 'حاول مرة أخرى' })).toBeInTheDocument();
  });

  it.each(['the group', 'the company'])('runs that take no attendance, chosen by %s, have no bar of it (q1177-1)', async (whose) => {
    const api = await waiting();
    const settings = groupSettingsOf(api.payroll, api.group.id);
    if (whose === 'the group') settings.attendance_source = 'NONE';
    else payGroupsOf(api.payroll).companySource = 'NONE';
    const asked = vi.fn();
    const client = createMockApiClient([http.get('*/v1/payroll/pay-groups/:id/settings', ({ params }) => void asked(params.id)), ...createPeopleHandlers(api.people), ...createPayrollHandlers(api.payroll)]);
    const first = show({ ...api, client });
    await factoryRow();
    await waitFor(() => expect(asked).toHaveBeenCalledWith(api.group.id));
    // Time for the answer to reach the page.
    await new Promise((done) => setTimeout(done, 100));
    const row = await factoryRow();
    expect(row.queryByRole('button', { name: /^فترة المتغيرات/ })).toBeNull();
    expect(row.queryByText(/جارٍ جمع بيانات الحضور/)).toBeNull();
    expect(row.getAllByText(/^لم يبدأ مسير الرواتب/).length).toBeGreaterThan(0);
    first.unmount();
    // Its own choice goes before that of the company.
    settings.attendance_source = 'LIVE';
    show(api);
    expect(await bar()).toBeInTheDocument();
  });

  it('the people of the group are listed, and the list of those left out says when it is known', async () => {
    const api = await waiting();
    // The default group has everybody; its run of the month is taken away too.
    const [other] = api.payroll.runs.splice(api.payroll.runs.findIndex((run) => run.month === '2026-12' && run.legal_entity_id === api.group.legal_entity_id), 1);
    const { user } = show(api);
    await user.click((await factoryRow()).getByRole('button', { name: /^موظفي المسير/ }));
    expect(await screen.findByText('لا موظفين في هذه المجموعة في هذا الشهر.')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click((await factoryRow()).getByRole('button', { name: /^قائمة المستثنين/ }));
    expect(within(await screen.findByRole('dialog')).getByText(/قبل أول احتساب/)).toBeInTheDocument();
    await user.keyboard('{Escape}');

    await user.click(within(document.querySelector<HTMLElement>(`[data-group-row="${other!.pay_group_id}"]`)!).getByRole('button', { name: /^موظفي المسير/ }));
    expect(await screen.findByRole('rowheader', { name: api.people.employees[0]!.full_name_ar })).toBeInTheDocument();
  });
});

it('the list of the groups has it too, and it opens the same change (T-0280)', async () => {
  const { user } = show(await setup(), `${PAYROLL_PATHS.runs}?view=list`);
  const row = (await screen.findByRole('rowheader', { name: new RegExp(FACTORY) })).closest('tr')!;
  await user.click(within(row).getByRole('button', { name: `تاريخ الاستقطاع 25 ديسمبر (${FACTORY})` }));
  expect(await screen.findByRole('dialog', { name: 'فترة المتغيرات: ديسمبر 2026' })).toBeInTheDocument();
});

it('the page of the group has the cut-off date of each month', async () => {
  const api = await setup();
  show(api, PAYROLL_PATHS.groupRuns(api.group.id));
  const table = await screen.findByRole('table', { name: 'كل كشوف الرواتب' });
  expect(within(table).getByRole('columnheader', { name: 'تاريخ الاستقطاع' })).toBeInTheDocument();
  expect(within(table).getByRole('cell', { name: '25 ديسمبر 2026' })).toBeInTheDocument();
});

it('the head of the run has the days of its attendance under the days it pays', async () => {
  const api = await setup();
  show(api, PAYROLL_PATHS.run(api.run.id));
  expect(await screen.findByText('من 01 ديسمبر إلى 31 ديسمبر')).toBeInTheDocument();
  expect(screen.getByText('الحضور من 01 ديسمبر إلى 25 ديسمبر')).toBeInTheDocument();
});

it('says of the days only what is known', () => {
  const days = { from: '2026-12-01', to: '2026-12-25' };
  const steps = (attendance: MonthSteps['attendance']): MonthSteps => ({ runId: null, attendance, collected: false });
  expect(daysStateOf({ status: 'DRAFT' }, days, '2026-12-25', null)).toBe('collecting');
  expect(daysStateOf({ status: 'DRAFT' }, days, '2026-12-26', null)).toBe('period');
  expect(daysStateOf({ status: 'REVIEWED' }, days, '2026-12-20', null)).toBe('period');
  expect(daysStateOf({ status: 'DRAFT' }, days, '2026-12-26', steps('DONE'))).toBe('collected');
});

it('leads to each sheet of a run: that of the group, and the one of who moved in the month', () => {
  const run = { legal_entity_id: 'le', month: '2026-12', pay_group_id: 'g1', attendance_window: { from: '2026-11-26', to: '2026-12-25' } } as PayrollRun;
  expect(sheetLinks(run, []).map(({ href }) => href)).toEqual(['/time/sheet?entity=le&group=g1&month=2026-12']);
  expect(sheetLinks(run, [{ legal_entity_id: 'le', pay_group_id: 'g1' }, { legal_entity_id: 'le', pay_group_id: null }]).map(({ key }) => key)).toEqual(['le|g1', 'le|']);
  expect(sheetLinks({ ...run, attendance_window: { from: '2026-12-01', to: '2026-12-31' } }, [])[0]!.href).toBe('/time/sheet?entity=le&month=2026-12');
});
