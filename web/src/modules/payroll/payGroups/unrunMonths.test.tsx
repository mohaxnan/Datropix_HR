import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, defaultGroupOf, oldestUnrunMonth, placeInGroup, unrunMonthsOf } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { MonthPage } from '../MonthPage';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { payrollApi } from '../payrollApi';
import { payGroupsApi } from './payGroupsApi';
import { hasLaterRun, unrunGroupsOf, unrunMonthRefusal } from './payGroupsModel';

vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.payrollRunRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.employeeRead]);
const [LIVE] = MOCK_LEGAL_ENTITIES as [(typeof MOCK_LEGAL_ENTITIES)[number]];
const FACTORY = 'عمال المصنع';
const TITLE_ONE = 'مجموعة رواتب واحدة لها شهر بلا مسير';

/** A month as the screens say it. */
const sayMonth = (month: string, locale: 'ar' | 'en' = 'ar') =>
  new Intl.DateTimeFormat(locale === 'ar' ? 'ar-SA-u-ca-gregory-nu-latn' : 'en-GB', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(
    new Date(`${month}-01T00:00:00Z`),
  );

function setup({ withoutField = false } = {}) {
  const people = createPeopleDb({ count: 8 });
  const payroll = createPayrollDb({ people });
  const seen = { state: 0 };
  const client = createMockApiClient([
    http.get('*/v1/payroll/months/state', () => {
      seen.state += 1;
      return undefined;
    }),
    ...(withoutField
      ? // An older server: neither answer has the list.
        [
          http.get('*/v1/payroll/months/state', async ({ request }) => {
            const answer = (await (await fetchThrough(request)).json()) as Record<string, unknown>;
            delete answer.unrun_pay_group_months;
            return HttpResponse.json(answer);
          }),
          http.get('*/v1/payroll/months/check', async ({ request }) => {
            const answer = (await (await fetchThrough(request)).json()) as Record<string, unknown>;
            delete answer.unrun_pay_group_months;
            return HttpResponse.json(answer);
          }),
        ]
      : []),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  /** The answer of the mock server itself, for the handlers above that change it. */
  const inner = createMockApiClient(createPayrollHandlers(payroll));
  function fetchThrough(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const path = url.pathname.endsWith('/state') ? '/v1/payroll/months/state' : '/v1/payroll/months/check';
    return inner.GET(path as '/v1/payroll/months/state', {
      params: { query: { legal_entity_id: url.searchParams.get('legal_entity_id')!, month: url.searchParams.get('month')! } },
    }).then(({ data }) => HttpResponse.json(data));
  }
  const thisMonth = monthOf(payroll.today);
  const factory = addPayGroup(payroll, { legal_entity_id: LIVE.id, name_ar: FACTORY, name_en: 'Factory workers' });
  const employee = people.employees.find((one) => one.legal_entity_id === LIVE.id)!;
  return { client, payroll, people, seen, factory, employee, thisMonth, lastMonth: shiftMonth(thisMonth, -1) };
}

type Api = ReturnType<typeof setup>;

function showMonth(api: Api, permissions = HR, locale: 'ar' | 'en' = 'ar') {
  window.history.replaceState(null, '', PAYROLL_PATHS.month(LIVE.id, api.thisMonth));
  return renderScreen(<MonthPage />, { client: api.client, permissions, locale });
}

afterEach(() => vi.restoreAllMocks());

describe('a pay group whose month was never run, as the server tells it (T-0250 q852-6)', () => {
  it('the mock names the oldest month of a group that has people and no run of it', async () => {
    const api = setup();
    expect(unrunMonthsOf(api.payroll, LIVE.id, api.thisMonth)).toEqual([]);
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    expect(oldestUnrunMonth(api.payroll, api.factory.id, shiftMonth(api.thisMonth, 1))).toBe(api.lastMonth);
    expect(unrunMonthsOf(api.payroll, LIVE.id, api.thisMonth)).toEqual([
      { pay_group_id: api.factory.id, name_ar: FACTORY, name_en: 'Factory workers', is_default: false, month: api.lastMonth },
    ]);
    // A trial run is no run of the month; a live one is.
    await payGroupsApi.createRun(api.client, api.factory.id, { month: api.lastMonth, is_trial: true });
    expect(unrunMonthsOf(api.payroll, LIVE.id, api.thisMonth)).toHaveLength(1);
    api.payroll.runs = api.payroll.runs.filter((run) => !run.is_trial);
    await payGroupsApi.createRun(api.client, api.factory.id, { month: api.lastMonth });
    expect(unrunMonthsOf(api.payroll, LIVE.id, api.thisMonth)).toEqual([
      { pay_group_id: api.factory.id, name_ar: FACTORY, name_en: 'Factory workers', is_default: false, month: api.thisMonth },
    ]);
  });

  it('reads the list of either answer, and nothing when it is left out', () => {
    const group = { pay_group_id: 'g', name_ar: FACTORY, name_en: null, is_default: false, month: '2026-11' };
    expect(unrunGroupsOf({ unrun_pay_group_months: [group] })).toEqual([group]);
    expect(unrunGroupsOf({ unrun_pay_group_months: [] })).toEqual([]);
    expect(unrunGroupsOf({})).toEqual([]);
    expect(unrunGroupsOf(null)).toEqual([]);
    expect(unrunGroupsOf({ unrun_pay_group_months: [{ ...group, month: 'soon' }] })).toEqual([]);
  });

  it('reads the refusal of a new run after a month never run', () => {
    const failure = (details: ApiFailure['details'], code = 'CONFLICT'): ApiFailure => ({ kind: 'error', code, requestId: null, details });
    expect(unrunMonthRefusal(failure([{ field: 'month', code: 'MEMBER_MONTH_UNRUN' }, { field: 'unrun_month:2026-10', code: 'NO_RUN' }]))).toEqual({ month: '2026-10' });
    expect(unrunMonthRefusal(failure([{ field: 'month', code: 'MEMBER_MONTH_UNRUN' }]))).toEqual({ month: null });
    expect(unrunMonthRefusal(failure([{ field: 'month', code: 'DUPLICATE' }]))).toBeNull();
    expect(unrunMonthRefusal(failure([{ field: 'active', code: 'GROUP_HAS_UNRUN_MONTHS' }, { field: 'unrun_month:2026-10', code: 'NO_RUN' }]))).toBeNull();
    expect(unrunMonthRefusal(null)).toBeNull();
  });
});

/** A live run of the factory in `month`, stored as data from before the month order was kept per group. */
async function laterRunOf(api: Api, month: string) {
  await payGroupsApi.createRun(api.client, api.factory.id, { month });
  expect(api.payroll.runs.some((run) => run.pay_group_id === api.factory.id && run.month === month)).toBe(true);
}

describe('a group that has a run of a later month: the server refuses the older one', () => {
  it('counts live runs of later months only', () => {
    expect(hasLaterRun([{ month: '2026-12', is_trial: false }], '2026-11')).toBe(true);
    expect(hasLaterRun([{ month: '2026-12' }], '2026-11')).toBe(true);
    expect(hasLaterRun([{ month: '2026-12', is_trial: true }], '2026-11')).toBe(false);
    expect(hasLaterRun([{ month: '2026-11' }, { month: '2026-10' }], '2026-11')).toBe(false);
    expect(hasLaterRun([], '2026-11')).toBe(false);
  });

  it('the month page names the month and says why, without a button', async () => {
    const api = setup();
    await laterRunOf(api, api.thisMonth);
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    showMonth(api);
    const block = within(await screen.findByRole('region', { name: TITLE_ONE }));
    const month = sayMonth(api.lastMonth);
    expect(block.getByText(`أقدم شهر بلا مسير: ${month}`)).toBeInTheDocument();
    expect(await block.findByText(new RegExp(`^للمجموعة مسير لشهر بعده، فلا يُنشأ مسير ${month} الآن`))).toBeInTheDocument();
    // Both ways out: the later run is deleted, or, once it was sent, the people go back to their previous group.
    expect(block.getByText(new RegExp(`إلى مجموعتهم السابقة ابتداءً من ${month} نفسه`))).toBeInTheDocument();
    // q919-5: that second way works only while the previous group has no run of that month or a later one.
    expect(block.getByText(new RegExp(`يُقبل هذا النقل ما دام ليس لمجموعتهم السابقة مسير لشهر ${month} ولا لشهر بعده، وإلا رُفض\\.$`))).toBeInTheDocument();
    expect(block.queryByRole('link')).toBeNull();
    expect(block.queryByText(/^أنشئ مسير المجموعة لذلك الشهر/)).toBeNull();
  });

  it('offers no button when the runs of the group cannot be read', async () => {
    const api = setup();
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    const read = vi.spyOn(payrollApi, 'listRuns').mockRejectedValue(new Error('offline'));
    showMonth(api);
    const block = within(await screen.findByRole('region', { name: TITLE_ONE }));
    await waitFor(() => expect(read).toHaveBeenCalled());
    await screen.findByText(/^آخر فحص/);
    expect(block.queryByRole('link')).toBeNull();
    expect(block.queryByText(/^للمجموعة مسير لشهر بعده/)).toBeNull();
  });

  it.each([
    ['ar', 'إنشاء المسير', /ولها مسير لشهر بعده.*إلى مجموعتهم السابقة.*يُقبل هذا النقل ما دام ليس لمجموعتهم السابقة مسير لشهر .* ولا لشهر بعده، وإلا رُفض\.$/, /^اختر /],
    ['en', 'Create run', /It also has a run of a later month.*back in their previous group.*accepted only while their previous group has no run of .* or of a later month; otherwise it is refused\.$/, /^Choose /],
  ] as const)('the new run dialog says it without a button (%s)', async (locale, create, sentence, choose) => {
    const api = setup();
    await laterRunOf(api, api.lastMonth);
    placeInGroup(api.payroll, api.employee.id, api.factory, shiftMonth(api.thisMonth, -2));
    window.history.replaceState(null, '', PAYROLL_PATHS.newRun(LIVE.id, api.thisMonth, api.factory.id));
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR, locale });
    const dialog = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(dialog.getAllByRole('combobox')).toHaveLength(2));
    await user.click(dialog.getByRole('button', { name: create }));
    expect(await dialog.findByText(sentence)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: choose })).toBeNull();
  });
});

describe('the month page names the groups with a month never run', () => {
  it('names each group with its oldest month and leads to where that run is opened', async () => {
    const api = setup();
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    showMonth(api);
    const block = within(await screen.findByRole('region', { name: TITLE_ONE }));
    const item = within(block.getByText(FACTORY).closest('li')!);
    expect(item.getByText(`أقدم شهر بلا مسير: ${sayMonth(api.lastMonth)}`)).toBeInTheDocument();
    expect(await item.findByRole('link', { name: `أنشئ مسير ${sayMonth(api.lastMonth)} (${FACTORY})` })).toHaveAttribute(
      'href',
      `/payroll/runs?entity=${LIVE.id}&group=${api.factory.id}&new=${api.lastMonth}`,
    );
    // Somebody placed there may have left since: nobody is called unpaid (q1133-3).
    expect(block.getByText(/وليس لها مسير لذلك الشهر\. الخطوات والفحص/)).toBeInTheDocument();
    expect(block.getByText(/أنشئ مسير المجموعة لذلك الشهر، ثم أكمله وأقفله، أو تخطَّ الشهر من صفحة المسير/)).toBeInTheDocument();
    // Said once on the page, although both answers carry it.
    expect(screen.getAllByText(FACTORY)).toHaveLength(1);
  });

  it('the main group is named too, and its run is opened as the run of the legal entity', async () => {
    const api = setup();
    const main = defaultGroupOf(api.payroll, LIVE.id);
    // Moved to the factory and back: the main group has him again from this month, and its run of this month exists.
    placeInGroup(api.payroll, api.employee.id, api.factory, shiftMonth(api.thisMonth, -3));
    placeInGroup(api.payroll, api.employee.id, main, shiftMonth(api.thisMonth, -2));
    const first = showMonth(api);
    const before = within(await screen.findByRole('region', { name: 'مجموعتا رواتب لهما شهر بلا مسير' }));
    // The run of this month stands after the main group's month: only the factory's run can be created.
    expect(await before.findByText(/^للمجموعة مسير لشهر بعده/)).toBeInTheDocument();
    expect(before.getAllByRole('link')).toHaveLength(1);
    expect(before.queryByRole('link', { name: new RegExp(`\\(${main.name_ar}\\)$`) })).toBeNull();
    first.unmount();
    api.payroll.runs = api.payroll.runs.filter((run) => run.legal_entity_id !== LIVE.id);
    showMonth(api);
    const block = within(await screen.findByRole('region', { name: 'مجموعتا رواتب لهما شهر بلا مسير' }));
    const names = block.getAllByRole('listitem').map((item) => item.querySelector('bdi')!.textContent);
    expect(names).toEqual([main.name_ar, FACTORY]);
    expect(await block.findByRole('link', { name: new RegExp(`\\(${main.name_ar}\\)$`) })).toHaveAttribute(
      'href',
      `/payroll/runs?entity=${LIVE.id}&new=${shiftMonth(api.thisMonth, -2)}`,
    );
  });

  it('shows nothing when no group has such a month', async () => {
    const api = setup();
    showMonth(api);
    await screen.findByRole('list', { name: 'خطوات الشهر' });
    await screen.findByText(/^آخر فحص/);
    expect(screen.queryByText(/شهر بلا مسير/)).toBeNull();
    expect(screen.queryByText(FACTORY)).toBeNull();
  });

  it('shows nothing when the server leaves the list out', async () => {
    const api = setup({ withoutField: true });
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    showMonth(api);
    await screen.findByRole('list', { name: 'خطوات الشهر' });
    await screen.findByText(/^آخر فحص/);
    expect(screen.queryByText(/شهر بلا مسير/)).toBeNull();
  });

  it('a reader sees the groups without the way to create, and who can', async () => {
    const api = setup();
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    showMonth(api, grantedPermissions(READ));
    const block = within(await screen.findByRole('region', { name: TITLE_ONE }));
    expect(block.getByText(FACTORY)).toBeInTheDocument();
    expect(block.queryByRole('link')).toBeNull();
    expect(block.getByText('إنشاء المسير يحتاج صلاحية «إعداد مسير الرواتب واحتسابه وإرساله للموافقة». أبلغ من يُعدّ الرواتب.')).toBeInTheDocument();
  });

  it('renders in English', async () => {
    const api = setup();
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    showMonth(api, HR, 'en');
    const block = within(await screen.findByRole('region', { name: '1 pay group has a month with no run' }));
    expect(block.getByText('Factory workers')).toBeInTheDocument();
    expect(block.getByText(`Oldest month with no run: ${sayMonth(api.lastMonth, 'en')}`)).toBeInTheDocument();
    expect(await block.findByRole('link', { name: `Create the run of ${sayMonth(api.lastMonth, 'en')} (Factory workers)` })).toBeInTheDocument();
  });
});

describe('a new run after a month the group never ran (409 MEMBER_MONTH_UNRUN)', () => {
  it('names the month and the next step, and one press chooses that month', async () => {
    const api = setup();
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    // The way the month page leads here, for this month instead of the unrun one.
    window.history.replaceState(null, '', PAYROLL_PATHS.newRun(LIVE.id, api.thisMonth, api.factory.id));
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const dialog = within(await screen.findByRole('dialog'));
    const group = (await dialog.findByRole('combobox', { name: /مجموعة الرواتب/ })) as HTMLSelectElement;
    expect(group).toHaveValue(api.factory.id);
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    const month = sayMonth(api.lastMonth);
    expect(
      await dialog.findByText(
        `لم يُنشأ المسير: في هذه المجموعة موظفون في ${month}، وليس لها مسير لذلك الشهر. أنشئ مسير ${month} أولًا، ثم أقفله أو تخطَّ شهره من صفحته، وبعدها أنشئ مسير الشهر الذي اخترته.`,
      ),
    ).toBeInTheDocument();
    expect(dialog.queryByText(/MEMBER_MONTH_UNRUN|unrun_month/)).toBeNull();
    expect(api.payroll.runs.some((run) => run.pay_group_id === api.factory.id)).toBe(false);

    await user.click(dialog.getByRole('button', { name: `اختر ${month}` }));
    expect(dialog.getByLabelText(/^الشهر/)).toHaveValue(api.lastMonth);
    expect(dialog.queryByRole('button', { name: `اختر ${month}` })).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'إنشاء المسير' }));
    await waitFor(() => expect(window.location.pathname).toMatch(/^\/payroll\/runs\/.+/));
    expect(api.payroll.runs.find((run) => run.pay_group_id === api.factory.id)).toMatchObject({ month: api.lastMonth, is_trial: false });
  });

  it('says it in English', async () => {
    const api = setup();
    placeInGroup(api.payroll, api.employee.id, api.factory, api.lastMonth);
    window.history.replaceState(null, '', PAYROLL_PATHS.newRun(LIVE.id, api.thisMonth, api.factory.id));
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR, locale: 'en' });
    const dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('combobox', { name: /Pay group/ });
    await user.click(dialog.getByRole('button', { name: 'Create run' }));
    const month = sayMonth(api.lastMonth, 'en');
    expect(await dialog.findByText(new RegExp(`^The run was not created: this group has employees in ${month} and no run for that month`))).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: `Choose ${month}` })).toBeInTheDocument();
  });
});
