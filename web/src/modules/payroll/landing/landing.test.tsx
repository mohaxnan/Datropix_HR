import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type RequestHandler, http } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TODAY_REFRESH_MS } from '@/lib/date';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, defaultGroupOf, payGroupsOf, placeInGroup } from '@/mocks/payGroupsMock';
import { groupSettingsOf } from '@/mocks/payGroupPageMock';
import { trackRun } from '@/mocks/paymentsMock';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRoutePage } from '../PayrollRoutePage';
import { PayrollRunsPage } from '../PayrollRunsPage';
import { readAllRuns } from './landingData';

vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunExport, PERMISSION.employeeRead]);
const READER = grantedPermissions([PERMISSION.payrollRunRead]);
const [LIVE, FRESH] = MOCK_LEGAL_ENTITIES as [(typeof MOCK_LEGAL_ENTITIES)[number], (typeof MOCK_LEGAL_ENTITIES)[number]];
const FACTORY = 'عمال المصنع';

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const payroll = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  const thisMonth = monthOf(payroll.today);
  return { client, people, payroll, thisMonth, lastMonth: shiftMonth(thisMonth, -1) };
}

const show = (api: ReturnType<typeof setup>, permissions = HR, path = '/payroll/runs') => {
  window.history.replaceState(null, '', path);
  const page = path.startsWith('/payroll/runs/') ? <PayrollRoutePage /> : <PayrollRunsPage />;
  return renderScreen(<ThemeScopeProvider value="payroll">{page}</ThemeScopeProvider>, { client: api.client, permissions });
};
const factoryOf = (api: ReturnType<typeof setup>) => addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: FACTORY, name_en: 'Factory workers' });
const rowOf = async (name: string) => within((await screen.findByRole('link', { name })).closest('li')!);

/** The runs one by one on a page, whatever page size is asked for. */
function onePerPage(over: { broken?: boolean } = {}) {
  const asked: Array<string | null> = [];
  const holder: { api?: ReturnType<typeof setup> } = {};
  const handler = http.get('*/v1/payroll/runs', ({ request }) => {
    const cursor = new URL(request.url).searchParams.get('cursor');
    asked.push(cursor);
    const at = Number(cursor ?? 0);
    const all = holder.api!.payroll.runs;
    const more = at + 1 < all.length;
    return HttpResponse.json({ items: all.slice(at, at + 1), page: { has_more: more, next_cursor: more && !over.broken ? String(at + 1) : null } });
  });
  const api = setup([handler]);
  holder.api = api;
  return { api, asked };
}

beforeEach(() => window.localStorage.clear());

it.each(['/payroll/runs', '/payroll/runs/groups/0e000000-0000-4000-8000-00000000000a'])('%s without the right to read payroll is the no-permission page, and asks for nothing (F9)', async (path) => {
  const asked: string[] = [];
  const api = setup([http.all('*/v1/*', ({ request }) => void asked.push(request.url))]);
  show(api, grantedPermissions([PERMISSION.employeeRead]), path);
  expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  expect(asked).toEqual([]);
});

describe('the runs over several pages', () => {
  it('a run on the last page is on the screen: its month is not offered a second time', async () => {
    const { api, asked } = onePerPage();
    const factory = factoryOf(api);
    await payGroupsApi.createRun(api.client, factory.id, { month: api.thisMonth, is_trial: false });
    // The run of this month comes last.
    const last = api.payroll.runs.find((run) => run.pay_group_id === factory.id)!;
    api.payroll.runs = [...api.payroll.runs.filter((run) => run !== last), last];
    show(api);
    const row = await rowOf(FACTORY);
    expect(row.getByRole('link', { name: `فتح المسير (${FACTORY})` })).toHaveAttribute('href', PAYROLL_PATHS.run(last.id));
    expect(row.queryByRole('button', { name: /^بدء إعداد كشف الرواتب/ })).toBeNull();
    expect(asked).toEqual([null, ...api.payroll.runs.slice(1).map((_, index) => String(index + 1))]);
  });

  it('a list that cannot be completed is a failure, not a shorter list', async () => {
    const { api } = onePerPage({ broken: true });
    await expect(readAllRuns(api.client)).rejects.toThrow();
    show(api);
    expect(await screen.findByRole('button', { name: 'إعادة المحاولة' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^بدء إعداد كشف الرواتب/ })).toBeNull();
  });
});

describe('a read that fails', () => {
  it.each(['*/v1/payroll/runs', '*/v1/payroll/pay-groups'])('%s: says so with a retry, and no empty list', async (path) => {
    let failing = true;
    const api = setup([http.get(path, () => (failing ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))]);
    const { user } = show(api);
    const retry = await screen.findByRole('button', { name: 'إعادة المحاولة' });
    expect(screen.queryByRole('region', { name: /^الجدول الزمني/ })).toBeNull();
    expect(screen.queryByText(/^لا مجموعات|^لم تبدأ/)).toBeNull();
    failing = false;
    await user.click(retry);
    expect(await screen.findByRole('region', { name: /^الجدول الزمني/ })).toBeInTheDocument();
  });
});

describe('the groups of a month', () => {
  it('no groups at all: says what is missing', async () => {
    show(setup([http.get('*/v1/payroll/pay-groups', () => HttpResponse.json({ items: [] }))]));
    expect(await screen.findByRole('heading', { name: 'لا توجد كيانات نظامية' })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: /^الجدول الزمني/ })).toBeNull();
  });

  it('one group: no search and no choice of a legal entity', async () => {
    const only: { items: unknown[] } = { items: [] };
    const api = setup([
      http.get('*/v1/tenancy/legal-entities', () => HttpResponse.json({ items: [LIVE], page: { has_more: false, next_cursor: null } })),
      http.get('*/v1/payroll/pay-groups', () => HttpResponse.json(only as { items: string[] })),
    ]);
    only.items = [defaultGroupOf(api.payroll, LIVE.id)];
    show(api);
    await rowOf(LIVE.name_ar);
    expect(screen.queryByRole('searchbox')).toBeNull();
    expect(screen.queryByRole('button', { name: 'تصفية' })).toBeNull();
  });

  it('several groups: found by name, and the list form keeps the month and the entity', async () => {
    const api = setup();
    factoryOf(api);
    const { user } = show(api, HR, `/payroll/runs?month=${api.lastMonth}&entity=${LIVE.id}`);
    await rowOf(FACTORY);
    await user.type(screen.getByRole('searchbox', { name: 'ابحث باسم المجموعة أو الموظف' }), 'المصنع');
    expect(screen.getAllByRole('heading', { level: 4 })).toHaveLength(1);
    await user.clear(screen.getByRole('searchbox'));
    await user.type(screen.getByRole('searchbox'), 'لا أحد');
    expect(await screen.findByText('لا مجموعة ولا موظف بهذا الاسم')).toBeInTheDocument();
    await user.clear(screen.getByRole('searchbox'));

    await user.click(screen.getByRole('button', { name: 'قائمة المجموعات' }));
    expect(Object.fromEntries(new URLSearchParams(window.location.search))).toEqual({ month: api.lastMonth, entity: LIVE.id, view: 'list' });
    const rows = within(await screen.findByRole('table')).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(2);
    expect(within(rows[1]!).getByText(FACTORY)).toBeInTheDocument();
    // A confirmed month leads to its figures.
    expect(within(rows[0]!).getByRole('link', { name: /^عرض حساب المسير/ })).toHaveAttribute('href', PAYROLL_PATHS.run(api.payroll.runs.find((run) => run.month === api.lastMonth)!.id));
  });

  it('goes a month back and on, and never past this month', async () => {
    const api = setup();
    const { user } = show(api);
    await rowOf(LIVE.name_ar);
    expect(screen.getByRole('button', { name: 'الشهر التالي' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'الشهر السابق' }));
    expect(new URLSearchParams(window.location.search).get('month')).toBe(api.lastMonth);
    expect((await rowOf(LIVE.name_ar)).getByText('مؤكدة')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^اختيار الشهر/ }));
    const months = within(await screen.findByRole('dialog', { name: 'اختيار الشهر' }));
    await user.click(months.getByRole('button', { name: 'السنة السابقة' }));
    await user.click(months.getAllByRole('button', { pressed: false })[0]!);
    expect(new URLSearchParams(window.location.search).get('month')).toMatch(/^\d{4}-01$/);
  });

  it('an earlier open month blocks the start, says which, and can be skipped here', async () => {
    const api = setup();
    const factory = factoryOf(api);
    await payGroupsApi.createRun(api.client, factory.id, { month: api.lastMonth, is_trial: false });
    const { user } = show(api);
    const row = await rowOf(FACTORY);
    const start = row.getByRole('button', { name: /^بدء إعداد كشف الرواتب/ });
    expect(start).toHaveAttribute('aria-disabled', 'true');
    expect(start).toHaveAccessibleDescription(/يرجى إغلاق مسير رواتب .* قبل بدء .*\.$/);
    await user.click(start);
    expect(screen.queryByRole('dialog')).toBeNull();
    // Reached by the keyboard, so that its reason is read out.
    expect(start).toHaveFocus();
    expect(row.getByRole('link', { name: /^عرض الكل/ })).toHaveAttribute('href', PAYROLL_PATHS.groupRuns(factory.id));

    await user.click(row.getByRole('button', { name: /^تخطي/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByRole('textbox'), 'دُفعت أجور هذا الشهر من النظام السابق قبل التشغيل');
    await user.click(dialog.getByRole('button', { name: 'تخطَّ الشهر' }));
    await waitFor(() => expect(api.payroll.runs.find((run) => run.pay_group_id === factory.id)).toMatchObject({ status: 'SKIPPED' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await waitFor(() => expect(screen.getByRole('button', { name: `بدء إعداد كشف الرواتب (${FACTORY})` })).not.toHaveAttribute('aria-disabled'));
    expect(screen.queryByText(/يرجى إغلاق/)).toBeNull();
  });

  it('the list form: the action of a row follows its state, and the reason stands with the group', async () => {
    const api = setup();
    const factory = factoryOf(api);
    await payGroupsApi.createRun(api.client, factory.id, { month: api.lastMonth, is_trial: false });
    const first = show(api, HR, '/payroll/runs?view=list');
    const open = api.payroll.runs.find((run) => run.month === api.thisMonth)!;
    expect(await screen.findByRole('link', { name: `فتح المسير (${LIVE.name_ar})` })).toHaveAttribute('href', PAYROLL_PATHS.run(open.id));
    expect(screen.getByRole('button', { name: `بدء إعداد كشف الرواتب (${FACTORY})` })).toHaveAccessibleDescription(/^يرجى إغلاق/);
    await first.user.click(screen.getByRole('button', { name: `بدء إعداد كشف الرواتب (${FRESH.name_ar})` }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByRole('combobox', { name: /الكيان النظامي/ })).toHaveValue(FRESH.id);
    expect(dialog.getByLabelText(/^الشهر/)).toHaveValue(api.thisMonth);
    first.unmount();

    const locked = api.payroll.runs.find((run) => run.status === 'LOCKED')!;
    trackRun(api.payroll, locked);
    show(api, HR, `/payroll/runs?view=list&month=${api.lastMonth}`);
    expect(await screen.findByRole('link', { name: /^عرض حساب المسير/ })).toHaveAttribute('href', PAYROLL_PATHS.run(locked.id));
    expect(screen.getByRole('link', { name: /^عرض الدفع للمسير/ })).toHaveAttribute('href', PAYROLL_PATHS.payments(locked.id));
  });

  it('the legal entity is chosen behind one button, which says when it is on', async () => {
    const { user } = show(setup());
    await rowOf(FRESH.name_ar);
    await user.click(screen.getByRole('button', { name: 'تصفية' }));
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الكيان النظامي' }), FRESH.id);
    expect(new URLSearchParams(window.location.search).get('entity')).toBe(FRESH.id);
    expect(screen.getByRole('button', { name: `تصفية مفعّلة: ${FRESH.name_ar}` })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: LIVE.name_ar })).toBeNull();
  });

  it('the people of a calculated run, by name and number', async () => {
    const api = setup();
    const { user } = show(api, HR, `/payroll/runs?month=${api.lastMonth}`);
    const row = await rowOf(LIVE.name_ar);
    await user.click(row.getByRole('button', { name: /^موظفي المسير/ }));
    const list = within(await screen.findByRole('dialog', { name: 'قائمة الموظفين' }));
    const locked = api.payroll.runs.find((run) => run.month === api.lastMonth)!;
    expect((await list.findAllByRole('row')).length - 1).toBe(locked.employee_count);
    expect(list.getByRole('link', { name: 'إعدادات مسيرات الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.payGroup(locked.pay_group_id!, 'people'));
  });

  it('people of a month never run: that month comes first and can be made from here', async () => {
    const api = setup();
    const factory = factoryOf(api);
    placeInGroup(api.payroll, api.people.employees[0]!.id, factory, api.lastMonth);
    const { user } = show(api);
    await rowOf(FACTORY);
    await user.click(await screen.findByRole('button', { name: /^أنشئ مسير / }));
    expect(within(await screen.findByRole('dialog')).getByLabelText(/^الشهر/)).toHaveValue(api.lastMonth);
  });
});

describe('a reader without the right to prepare runs', () => {
  it('a group of a legal entity he cannot see: nobody is added to it from its menu (q964-5)', async () => {
    let hidden = false;
    const api = setup([http.get('*/v1/tenancy/legal-entities', () => (hidden ? HttpResponse.json({ items: [], page: { has_more: false, next_cursor: null } }) : undefined))]);
    factoryOf(api);
    const offered = async () => {
      const view = show(api);
      await rowOf(FACTORY);
      await view.user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${FACTORY}` }));
      const names = (await screen.findAllByRole('menuitem')).map((item) => item.textContent);
      view.unmount();
      return names;
    };
    expect(await offered()).toContain('موظفين');
    hidden = true;
    expect(await offered()).not.toContain('موظفين');
  });

  it('sees how the months stand and nothing to create or change', async () => {
    const api = setup();
    const factory = factoryOf(api);
    await payGroupsApi.createRun(api.client, factory.id, { month: api.lastMonth, is_trial: false });
    const { user } = show(api, READER);
    await rowOf(FACTORY);
    expect(screen.getByText(/يرجى إغلاق مسير رواتب/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'إنشاء مجموعة مسير رواتب' })).toBeNull();
    expect(screen.queryByRole('button', { name: /^بدء إعداد|^تخطي/ })).toBeNull();
    await user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${FACTORY}` }));
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['عرض جميع المسيرات', 'الإعدادات']);
  });

  it('a link to a new run opens no dialog, and the page of a new group is refused', async () => {
    const api = setup();
    const first = show(api, READER, PAYROLL_PATHS.newRun(FRESH.id, api.thisMonth));
    await rowOf(FRESH.name_ar);
    expect(screen.queryByRole('dialog')).toBeNull();
    first.unmount();
    show(api, READER, PAYROLL_PATHS.newGroup);
    expect(await screen.findByText('إنشاء مجموعة رواتب يحتاج صلاحية إعداد مسير الرواتب.')).toBeInTheDocument();
    expect(screen.queryByRole('textbox')).toBeNull();
  });
});

it('the status card is put off and brought back; the money that waits stays in view', async () => {
  const { user } = show(setup());
  await user.click(await screen.findByRole('button', { name: 'ذكرني لاحقًا' }));
  expect(screen.queryByRole('region', { name: /^حالة مسير الرواتب/ })).toBeNull();
  const back = screen.getByRole('button', { name: 'إظهار حالة مسير الرواتب' });
  expect(back).toHaveFocus();
  await user.click(back);
  expect(screen.getByRole('region', { name: /^حالة مسير الرواتب/ })).toBeInTheDocument();
});

describe('the status card', () => {
  const check = (stopped: number, notes: string[] = []) => HttpResponse.json({ stopped_count: stopped, employee_count: 5, items: [], month_notes: notes, open_differences: [] } as unknown as { items: string[] });
  const refused = (status: 403 | 500, code: 'FORBIDDEN' | 'INTERNAL') => HttpResponse.json({ error: { code, message: 'x', request_id: 'r', details: [] } }, { status });

  it.each([
    [403, 'FORBIDDEN', /^لا تملك صلاحية فحص: /],
    [500, 'INTERNAL', /^تعذّر فحص: /],
  ] as const)('one sentence for the page; an entity that answers %s is named, not counted as fine', async (status, code, sentence) => {
    const asked: string[] = [];
    const api = setup([
      http.get('*/v1/payroll/months/check', ({ request }) => {
        const entity = new URL(request.url).searchParams.get('legal_entity_id')!;
        asked.push(entity);
        return entity === LIVE.id ? check(0) : refused(status, code);
      }),
    ]);
    const { user } = show(api);
    const card = within(await screen.findByRole('region', { name: /^حالة مسير الرواتب/ }));
    expect(card.getByText('لم يُفحص في هذه الزيارة.')).toBeInTheDocument();
    expect(asked).toEqual([]);
    await user.click(card.getByRole('button', { name: 'افحص الآن' }));
    expect(await card.findByText(sentence)).toHaveTextContent(FRESH.name_ar);
    expect(card.getByText('ما فُحص (1 من 2): لا راتب موقوف')).toBeInTheDocument();
    // The word is of a part, and says so (q1098-4).
    expect(card.queryByText('جيد')).toBeNull();
    expect(card.getByText('جيد (لما فُحص فقط)')).toBeInTheDocument();
    expect(asked).toEqual([LIVE.id, FRESH.id]);
    expect(card.getAllByRole('link', { name: 'تفاصيل' })).toHaveLength(1);
  });

  it('nobody stopped and the attendance sheet not confirmed: said with its name, and no reason to lower the word: the run may be sent without it (q1098-1, q1110-2)', async () => {
    let notes = ['ATTENDANCE_NOT_CONFIRMED'];
    const api = setup([http.get('*/v1/payroll/months/check', ({ request }) => check(0, new URL(request.url).searchParams.get('legal_entity_id') === FRESH.id ? notes : []))]);
    const { user } = show(api);
    const card = within(await screen.findByRole('region', { name: /^حالة مسير الرواتب/ }));
    await user.click(card.getByRole('button', { name: 'افحص الآن' }));
    expect(await card.findByText(/كشف حضور هذا الشهر لم يُؤكد/)).toHaveTextContent(new RegExp(`^${FRESH.name_ar}: `));
    expect(card.getByText('جيد')).toBeInTheDocument();
    notes = [];
    await user.click(card.getByRole('button', { name: 'افحص مرة أخرى' }));
    await waitFor(() => expect(card.queryByText(/لم يُؤكد/)).toBeNull());
    expect(card.getByText('جيد')).toBeInTheDocument();
  });

  it('adds up what the entities answer', async () => {
    const api = setup([http.get('*/v1/payroll/months/check', () => check(2))]);
    const { user } = show(api);
    await user.click(await screen.findByRole('button', { name: 'افحص الآن' }));
    expect(await screen.findByText('4 رواتب لن تُدفع')).toBeInTheDocument();
    expect(screen.queryByText(/^ما فُحص/)).toBeNull();
  });
});

describe('what the page cannot tell, it says', () => {
  const broken = (status: 403 | 500) => HttpResponse.json({ error: { code: status === 403 ? 'FORBIDDEN' : 'INTERNAL', message: 'x', request_id: 'r', details: [] } } as const, { status });
  const START = /^بدء إعداد كشف الرواتب/;

  it.each([
    [500, /^تعذّرت قراءة الكيانات النظامية/],
    [403, /^لا تملك صلاحية الاطلاع على الكيانات النظامية/],
  ] as const)('legal entities that answer %s: a failure with a retry, and nothing to start, skip or create until they are named', async (status, sentence) => {
    let failing = true;
    const api = setup([http.get('*/v1/tenancy/legal-entities', () => (failing ? broken(status) : undefined))]);
    const factory = factoryOf(api);
    await payGroupsApi.createRun(api.client, factory.id, { month: api.lastMonth, is_trial: false });
    const { user } = show(api);
    expect(await screen.findByText(sentence)).toBeInTheDocument();
    await rowOf(FACTORY);
    expect(screen.queryByRole('button', { name: /^بدء إعداد|^تخطي/ })).toBeNull();
    expect(screen.queryByRole('link', { name: 'إنشاء مجموعة مسير رواتب' })).toBeNull();
    failing = false;
    await user.click(screen.getByRole('button', { name: 'إعادة المحاولة' }));
    expect(await screen.findByRole('button', { name: `بدء إعداد كشف الرواتب (${FRESH.name_ar})` })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^تخطي/ })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: /^حالة مسير الرواتب/ })).toBeInTheDocument();
    expect(screen.queryByText(sentence)).toBeNull();
  });

  it.each(['*/v1/payroll/runs', '*/v1/payroll/pay-groups', '*/v1/tenancy/legal-entities'])('a link to a new run of a group opens its dialog only when %s was read', async (path) => {
    let failing = true;
    const api = setup([http.get(path, () => (failing ? broken(500) : undefined))]);
    const factory = factoryOf(api);
    const { user } = show(api, HR, PAYROLL_PATHS.newRun(LIVE.id, api.thisMonth, factory.id));
    const retry = await screen.findByRole('button', { name: 'إعادة المحاولة' });
    expect(screen.queryByRole('dialog')).toBeNull();
    failing = false;
    await user.click(retry);
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByRole('combobox', { name: /الكيان النظامي/ })).toHaveValue(LIVE.id);
    expect(dialog.getByRole('combobox', { name: /مجموعة/ })).toHaveValue(factory.id);
  });

  it('a link to a group that is not there opens nothing, instead of a run of the default group', async () => {
    const api = setup();
    factoryOf(api);
    show(api, HR, PAYROLL_PATHS.newRun(LIVE.id, api.thisMonth, '90000000-0000-4000-8000-00000000dead'));
    expect(await screen.findByText(/^المجموعة المذكورة في الرابط غير موجودة/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('the status sentence names the legal entity of which only the default group was checked', async () => {
    const api = setup();
    factoryOf(api);
    const { user } = show(api);
    await rowOf(FACTORY);
    await user.click(screen.getByRole('button', { name: 'افحص الآن' }));
    expect(await screen.findByText(`يشمل الفحص المجموعة الأساسية فقط، لا المجموعات الأخرى، في: ${LIVE.name_ar}.`)).toBeInTheDocument();
  });

  it.each(['landing', 'group'] as const)('months never run that cannot be read: the %s page says so with a retry, and the start waits', async (where) => {
    let failing = true;
    const api = setup([http.get('*/v1/payroll/months/overview', () => (failing ? broken(500) : undefined))]);
    const factory = factoryOf(api);
    const { user } = show(api, HR, where === 'group' ? PAYROLL_PATHS.groupRuns(factory.id) : '/payroll/runs');
    expect(await screen.findByText(/^تعذّر التحقق من وجود شهر سابق مفتوح/)).toBeInTheDocument();
    if (where === 'landing') {
      const start = (await rowOf(FACTORY)).getByRole('button', { name: START });
      expect(start).toHaveAttribute('aria-disabled', 'true');
      expect(start).toHaveAccessibleDescription(/^تعذّر التحقق/);
    } else expect(screen.queryByRole('button', { name: START })).toBeNull();
    failing = false;
    await user.click(screen.getByRole('button', { name: `إعادة المحاولة (${FACTORY})` }));
    await waitFor(() => expect(screen.queryByText(/^تعذّر التحقق/)).toBeNull());
    const start = where === 'group' ? screen.getByRole('button', { name: START }) : (await rowOf(FACTORY)).getByRole('button', { name: START });
    expect(start).not.toHaveAttribute('aria-disabled');
  });
});

describe('the page of a group', () => {
  it('while the months never run are read the start waits, and no trial run is offered', async () => {
    let answer: () => void = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    const api = setup([http.get('*/v1/payroll/months/overview', async () => { await held; })]);
    const factory = factoryOf(api);
    const { user } = show(api, HR, PAYROLL_PATHS.groupRuns(factory.id));
    const start = await screen.findByRole('button', { name: /^بدء إعداد كشف الرواتب/ });
    expect(start).toBeDisabled();
    const offered = async () => {
      await user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${FACTORY}` }));
      const names = (await screen.findAllByRole('menuitem')).map((item) => item.textContent);
      await user.keyboard('{Escape}');
      return names.filter((name) => name?.includes('تجريبي'));
    };
    expect(await offered()).toEqual([]);
    answer();
    await waitFor(() => expect(start).toBeEnabled());
    expect(await offered()).toHaveLength(1);
  });

  it('the month to work on and every run, with view, pay period and the files of each', async () => {
    const api = setup();
    const main = defaultGroupOf(api.payroll, LIVE.id);
    const mine = api.payroll.runs.filter((run) => run.pay_group_id === main.id);
    const { user } = show(api, HR, PAYROLL_PATHS.groupRuns(main.id));
    expect(await screen.findByRole('heading', { level: 1, name: `مسير ${LIVE.name_ar}` })).toBeInTheDocument();
    const current = within(screen.getByRole('region', { name: 'كشف الرواتب الحالي' }));
    expect(current.getByRole('link', { name: 'الذهاب لمسير الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.run(mine.find((run) => run.month === api.thisMonth)!.id));
    const rows = () => within(screen.getByRole('table')).getAllByRole('row').slice(1);
    expect(rows()).toHaveLength(mine.length);

    await user.click(screen.getByRole('button', { name: /^تصفية الكشوف/ }));
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الحالة' }), 'confirmed');
    expect(rows()).toHaveLength(1);
    await user.keyboard('{Escape}');
    const locked = within(rows()[0]!);
    expect(locked.getByRole('link', { name: 'عرض' })).toHaveAccessibleDescription(/\d{4}/);
    await user.click(locked.getByRole('button', { name: 'فترة الدفع' }));
    expect(await screen.findByText(/^من 01 .* إلى \d+ .*\d{4}$/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(locked.getByRole('button', { name: 'تصدير' }));
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(expect.arrayContaining(['ملف البنك (حماية الأجور)']));
    await user.click(screen.getByRole('menuitem', { name: 'ملف البنك (حماية الأجور)' }));
    expect(await screen.findByRole('dialog')).toBeInTheDocument();
  });

  it('a reader without the export right gets no files, and a group that is not there is not found', async () => {
    const api = setup();
    const first = show(api, READER, PAYROLL_PATHS.groupRuns(defaultGroupOf(api.payroll, LIVE.id).id));
    await screen.findByRole('table');
    expect(screen.queryByRole('button', { name: /^تصدير/ })).toBeNull();
    first.unmount();
    show(api, READER, PAYROLL_PATHS.groupRuns('90000000-0000-4000-8000-00000000dead'));
    await waitFor(() => expect(screen.queryByRole('table')).toBeNull());
    expect(screen.queryByText('كشف الرواتب الحالي')).toBeNull();
  });

  it('ten runs a page', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const base = api.payroll.runs.find((run) => run.status === 'LOCKED')!;
    for (let back = 1; back <= 12; back += 1) {
      api.payroll.runs.push({ ...base, id: `90000000-0000-4000-8000-0000000001${String(back).padStart(2, '0')}`, pay_group_id: factory.id, month: shiftMonth(api.thisMonth, -back) });
    }
    const { user } = show(api, HR, PAYROLL_PATHS.groupRuns(factory.id));
    const table = await screen.findByRole('table');
    expect(within(table).getAllByRole('row')).toHaveLength(11);
    await user.click(screen.getByRole('button', { name: 'الصفحة التالية' }));
    expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(3);
  });

  it('a failed read has a retry', async () => {
    const api = setup([http.get('*/v1/payroll/runs', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }))]);
    show(api, HR, PAYROLL_PATHS.groupRuns(defaultGroupOf(api.payroll, LIVE.id).id));
    expect(await screen.findByRole('button', { name: 'إعادة المحاولة' })).toBeInTheDocument();
    expect(screen.queryByText('لا توجد بيانات')).toBeNull();
  });
});

describe('a new group', () => {
  it('says the currency of the company, which nobody chooses for a group', async () => {
    const api = setup(createSettingsHandlers());
    show(api, grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.settingsRead]), PAYROLL_PATHS.newGroup);
    const name = await screen.findByText('العملة');
    expect(name.closest('div')).toHaveTextContent('SAR');
    expect(screen.queryByRole('combobox', { name: 'العملة' })).toBeNull();
  });

  it('checks the names, makes the group, adds people one by one, and ends on its page', async () => {
    const api = setup();
    const { user } = show(api, HR, PAYROLL_PATHS.newGroup);
    await user.click(await screen.findByRole('button', { name: 'التالي' }));
    const entity = screen.getByRole('combobox', { name: /الكيان النظامي/ });
    await waitFor(() => expect(entity).toHaveFocus());
    expect(screen.getByText('اكتب اسم المجموعة.')).toBeInTheDocument();
    await screen.findByRole('option', { name: FRESH.name_ar });
    await user.selectOptions(entity, FRESH.id);
    await user.type(screen.getByRole('textbox', { name: /الاسم بالعربية/ }), FACTORY);
    await user.click(screen.getByRole('button', { name: 'التالي' }));

    const heading = await screen.findByRole('heading', { level: 2, name: `أضف موظفي «${FACTORY}»` });
    await waitFor(() => expect(heading).toHaveFocus());
    await user.click(screen.getByRole('button', { name: 'إضافة موظف' }));
    const dialog = within(await screen.findByRole('dialog'));
    const person = api.people.employees.find((employee) => employee.legal_entity_id === FRESH.id)!;
    await user.click(await dialog.findByRole('checkbox', { name: new RegExp(person.employee_code) }));
    await user.click(dialog.getByRole('button', { name: 'اختيار الموظفين' }));
    expect(await screen.findByText(new RegExp(`^تدفع المجموعة «${FACTORY}» للموظف .*${person.employee_code}`))).toBeInTheDocument();
    expect(within(screen.getByRole('list', { name: 'من أُضيفوا' })).getByRole('listitem')).toHaveTextContent(person.employee_code);
    await user.click(await screen.findByRole('link', { name: 'إنهاء' }));
    expect(window.location.pathname).toMatch(/^\/payroll\/runs\/groups\/.+/);
  });

  describe('who was added by mistake', () => {
    async function addOne(api: ReturnType<typeof setup>) {
      const user = await named(api, HR);
      await user.click(screen.getByRole('button', NEXT));
      await user.click(await screen.findByRole('button', { name: 'إضافة موظف' }));
      const dialog = within(await screen.findByRole('dialog'));
      const person = api.people.employees.find((employee) => employee.legal_entity_id === FRESH.id)!;
      await user.click(await dialog.findByRole('checkbox', { name: new RegExp(person.employee_code) }));
      await user.click(dialog.getByRole('button', { name: 'اختيار الموظفين' }));
      return { user, person, remove: await screen.findByRole('button', { name: new RegExp(`^إزالة .*${person.employee_code}`) }) };
    }

    it('goes back to the group that paid him, from the same month on', async () => {
      const api = setup();
      const { user, person, remove } = await addOne(api);
      const [placed] = payGroupsOf(api.payroll).members;
      await user.click(remove);
      expect(await screen.findByText('لم يُضف أحد بعد.')).toBeInTheDocument();
      expect(payGroupsOf(api.payroll).members).toEqual([{ ...placed, pay_group_id: defaultGroupOf(api.payroll, FRESH.id).id }]);
      const said = screen.getByText(new RegExp(`^تدفع المجموعة .*${person.employee_code}`));
      expect(said).toHaveFocus();
    });

    describe('added from two months', () => {
      /** From the later month first, then from the one before it: two moves are saved. */
      async function addTwice(api: ReturnType<typeof setup>) {
        const user = await named(api, HR);
        await user.click(screen.getByRole('button', NEXT));
        const person = api.people.employees.find((employee) => employee.legal_entity_id === FRESH.id)!;
        let earlier = '';
        for (const step of [1, 0]) {
          await user.click(await screen.findByRole('button', { name: 'إضافة موظف' }));
          const dialog = within(await screen.findByRole('dialog'));
          const month = dialog.getByLabelText<HTMLInputElement>(/^ابتداءً من شهر/);
          earlier ||= month.value;
          fireEvent.change(month, { target: { value: shiftMonth(earlier, step) } });
          await user.click(await dialog.findByRole('checkbox', { name: new RegExp(person.employee_code) }));
          await user.click(dialog.getByRole('button', { name: 'اختيار الموظفين' }));
          await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
        }
        const later = shiftMonth(earlier, 1);
        const home = defaultGroupOf(api.payroll, FRESH.id);
        const fresh = payGroupsOf(api.payroll).groups.find(({ name_ar: name }) => name === FACTORY)!;
        const payer = () => Object.fromEntries(payGroupsOf(api.payroll).members.filter(({ employee_id: id }) => id === person.id).map(({ from_month: month, pay_group_id: id }) => [month, id]));
        expect(payer()).toEqual({ [earlier]: fresh.id, [later]: fresh.id });
        return { user, person, earlier, later, home, fresh, payer, remove: screen.getByRole('button', { name: new RegExp(`^إزالة .*${person.employee_code}`) }) };
      }

      it('is taken out of both (q1152-5)', async () => {
        const api = setup();
        const { user, home, earlier, later, payer, remove } = await addTwice(api);
        await user.click(remove);
        expect(await screen.findByText('لم يُضف أحد بعد.')).toBeInTheDocument();
        expect(payer()).toEqual({ [earlier]: home.id, [later]: home.id });
      });

      it('stays in the list with the month that is still stored when that one is refused', async () => {
        let refuse: string | null = null;
        const api = setup([
          http.post('*/v1/payroll/pay-groups/:id/members', async ({ request }) =>
            ((await request.clone().json()) as { from_month: string }).from_month === refuse ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined,
          ),
        ]);
        const { user, person, home, fresh, earlier, later, payer, remove } = await addTwice(api);
        refuse = earlier;
        await user.click(remove);
        expect(await screen.findByRole('alert')).toBeInTheDocument();
        expect(payer()).toEqual({ [earlier]: fresh.id, [later]: home.id });
        const list = screen.getByRole('list', { name: 'من أُضيفوا' });
        expect(list).toHaveTextContent(person.employee_code);
        expect(list).toHaveTextContent(/ابتداءً من .* حتى .*، ثم تدفع له المجموعة/);
        refuse = null;
        await user.click(screen.getByRole('button', { name: new RegExp(`^إزالة .*${person.employee_code}`) }));
        expect(await screen.findByText('لم يُضف أحد بعد.')).toBeInTheDocument();
        expect(payer()).toEqual({ [earlier]: home.id, [later]: home.id });
      });
    });

    it('stays in the list with the reason when he is refused', async () => {
      const api = setup();
      const { user, person, remove } = await addOne(api);
      const home = payGroupsOf(api.payroll).groups.find(({ id }) => id === defaultGroupOf(api.payroll, FRESH.id).id)!;
      home.active = false;
      await user.click(remove);
      expect(await screen.findByRole('alert')).toBeInTheDocument();
      expect(screen.getByRole('list', { name: 'من أُضيفوا' })).toHaveTextContent(person.employee_code);
    });
  });

  const NEXT = { name: 'التالي' };
  const PAY_DAY = { name: 'تاريخ صرف الحوالة' };
  const SETTER = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.employeeRead, PERMISSION.payrollComponentManage]);
  async function named(api: ReturnType<typeof setup>, permissions: typeof HR) {
    const { user } = show(api, permissions, PAYROLL_PATHS.newGroup);
    await screen.findByRole('option', { name: FRESH.name_ar });
    await user.selectOptions(screen.getByRole('combobox', { name: /الكيان النظامي/ }), FRESH.id);
    await user.type(screen.getByRole('textbox', { name: /الاسم بالعربية/ }), FACTORY);
    return user;
  }
  const settingsOfNew = (api: ReturnType<typeof setup>) => {
    const group = payGroupsOf(api.payroll).groups.find(({ name_ar: name }) => name === FACTORY)!;
    return payGroupsOf(api.payroll).settings.get(group.id);
  };

  it('takes the pay day and the attendance choice with it, for who may change the settings', async () => {
    const api = setup();
    const user = await named(api, SETTER);
    await user.selectOptions(screen.getByRole('combobox', PAY_DAY), '27');
    await user.click(await screen.findByRole('switch'));
    await user.click(screen.getByRole('button', NEXT));
    await screen.findByRole('heading', { level: 2, name: `أضف موظفي «${FACTORY}»` });
    expect(settingsOfNew(api)).toMatchObject({ pay_day: 27, attendance_source: 'NONE' });
    expect(screen.queryByText(/لم يتأكد حفظ/)).toBeNull();
  });

  it('untouched it follows the company and nothing is sent; without the right nothing is offered', async () => {
    const puts = vi.fn();
    const api = setup([http.put('*/v1/payroll/pay-groups/:id/settings', () => void puts())]);
    const user = await named(api, SETTER);
    // There and back is no choice of its own.
    await user.click(await screen.findByRole('switch'));
    await user.click(screen.getByRole('switch'));
    await user.click(screen.getByRole('button', NEXT));
    await screen.findByRole('heading', { level: 2, name: `أضف موظفي «${FACTORY}»` });
    expect(puts).not.toHaveBeenCalled();
  });

  it('without the right to change settings neither is offered', async () => {
    await named(setup(), HR);
    expect(screen.queryByRole('combobox', PAY_DAY)).toBeNull();
    expect(screen.queryByRole('switch')).toBeNull();
  });

  it('a choice that was not saved is said, with the way to the settings of the group that is there', async () => {
    const api = setup([http.put('*/v1/payroll/pay-groups/:id/settings', () => HttpResponse.json({ error: { code: 'INTERNAL', message: '', request_id: null, details: [] } }, { status: 500 }))]);
    const user = await named(api, SETTER);
    await user.selectOptions(screen.getByRole('combobox', PAY_DAY), '27');
    await user.click(screen.getByRole('button', NEXT));
    expect(await screen.findByText(/لم يتأكد حفظ تاريخ الصرف/)).toBeInTheDocument();
    const group = payGroupsOf(api.payroll).groups.find(({ name_ar: name }) => name === FACTORY)!;
    expect(screen.getByRole('link', { name: 'إعدادات المجموعة' })).toHaveAttribute('href', PAYROLL_PATHS.payGroup(group.id, 'data'));
  });

  it('a group whose answer was lost is found again and gets what was chosen with it (q1026-6)', async () => {
    let posts = 0;
    const api = setup([
      http.post('*/v1/payroll/pay-groups', async ({ request }) => {
        posts += 1;
        addPayGroup(api.payroll, (await request.json()) as { legal_entity_id: string; name_ar: string });
        return HttpResponse.error();
      }),
    ]);
    const user = await named(api, SETTER);
    await user.selectOptions(screen.getByRole('combobox', PAY_DAY), '27');
    await user.click(screen.getByRole('button', NEXT));
    await screen.findByRole('heading', { level: 2, name: `أضف موظفي «${FACTORY}»` });
    expect(settingsOfNew(api)).toMatchObject({ pay_day: 27 });
    expect(posts).toBe(1);
  });

  it('a group of that name that was there before is never taken for the new one', async () => {
    const api = setup([http.post('*/v1/payroll/pay-groups', () => HttpResponse.error())]);
    const old = addPayGroup(api.payroll, { legal_entity_id: FRESH.id, name_ar: FACTORY });
    const user = await named(api, SETTER);
    await user.selectOptions(screen.getByRole('combobox', PAY_DAY), '27');
    await user.click(screen.getByRole('button', NEXT));
    await waitFor(() => expect(screen.getByRole('button', NEXT)).not.toHaveAttribute('aria-busy'));
    expect(screen.getByRole('alert')).toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: /الاسم بالعربية/ })).toHaveValue(FACTORY);
    expect(payGroupsOf(api.payroll).settings.get(old.id)?.pay_day ?? null).toBeNull();
  });

  it('ends with the approvers and managers for who may choose them, and asks before an unsaved choice is left', async () => {
    const api = setup();
    const user = await named(api, grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.employeeRead, PERMISSION.approvalsTypeManage]));
    await user.click(screen.getByRole('button', NEXT));
    await screen.findByRole('heading', { level: 2, name: `أضف موظفي «${FACTORY}»` });
    expect(screen.queryByRole('link', { name: 'إنهاء' })).toBeNull();
    await user.click(screen.getByRole('button', NEXT));
    const heading = await screen.findByRole('heading', { level: 2, name: 'من يعتمد مسير هذه المجموعة ومن يعمل عليه؟' });
    await waitFor(() => expect(heading).toHaveFocus());
    await user.click(await screen.findByRole('switch'));
    await user.click(screen.getByRole('link', { name: 'إنهاء' }));
    expect(await screen.findByRole('dialog')).toBeInTheDocument();
    expect(window.location.pathname).toBe(PAYROLL_PATHS.newGroup);
  });
});

describe('the row of a group', () => {
  it.each(['time', 'list'] as const)('%s: the alert of a late group stands inside its own row, and in no other', async (view) => {
    const api = setup();
    const factory = factoryOf(api);
    await payGroupsApi.createRun(api.client, factory.id, { month: api.lastMonth, is_trial: false });
    show(api, HR, PAYROLL_PATHS.monthRuns({ view }));
    const alert = await screen.findByText(/^يرجى إغلاق مسير رواتب/);
    expect(alert.closest('[data-group-row]')).toHaveAttribute('data-group-row', factory.id);
    expect(screen.getAllByText(/^يرجى إغلاق مسير رواتب/)).toHaveLength(1);
  });

  it('above the step stands whom it waits for; the names open by the keyboard', async () => {
    const api = setup();
    factoryOf(api);
    const [first, second] = api.people.employees as [(typeof api.people.employees)[number], (typeof api.people.employees)[number]];
    api.payroll.month = { waitsFor: [first, second] };
    const { user } = show(api);
    const person = await screen.findByRole('button', { name: `بانتظار (${LIVE.name_ar})` });
    expect(person).toHaveTextContent('+1');
    expect(person.compareDocumentPosition((await rowOf(LIVE.name_ar)).getByText('خطوة الاحتساب'))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    person.focus();
    await user.keyboard('{Enter}');
    const names = within(await screen.findByRole('dialog', { name: 'بانتظار' }));
    expect(names.getAllByRole('listitem').map((item) => item.textContent)).toEqual([first.full_name_ar, second.full_name_ar]);
    // The server speaks of every group, those of the company's own too (T-0280).
    expect(screen.getByRole('button', { name: `بانتظار (${FRESH.name_ar})` })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: `بانتظار (${FACTORY})` })).toBeInTheDocument();
  });

  it.each([
    ['DRAFT', {}, ['فتح المسير']],
    ['REVIEWED', {}, ['فتح المسير']],
    ['APPROVED', {}, ['فتح المسير']],
    ['SKIPPED', {}, ['فتح المسير']],
    ['LOCKED', {}, ['عرض الدفع للمسير', 'عرض حساب المسير']],
    // Nobody is paid: there is no payment page behind a button.
    ['LOCKED', { nobody_to_pay: true }, ['عرض حساب المسير']],
  ] as const)('list, a %s run %o: %j, the same for a reader', async (status, over, texts) => {
    const api = setup();
    const run = api.payroll.runs.find((one) => one.month === api.thisMonth)!;
    if (status === 'LOCKED') Object.assign(run, { calculated_at: run.created_at });
    Object.assign(run, { status, ...over });
    if (status === 'LOCKED' && !('nobody_to_pay' in over)) trackRun(api.payroll, run);
    for (const permissions of [HR, READER]) {
      const view = show(api, permissions, '/payroll/runs?view=list');
      const own = within((await screen.findByRole('rowheader', { name: new RegExp(LIVE.name_ar) })).closest('tr')!);
      const buttons = own.getAllByRole('link').filter((link) => link.textContent?.includes(`(${LIVE.name_ar})`));
      expect(buttons.map((link) => link.textContent)).toEqual(texts.map((text) => `${text} (${LIVE.name_ar})`));
      // The payment first, then the calculation.
      expect(buttons.at(-1)).toHaveAttribute('href', PAYROLL_PATHS.run(run.id));
      if (buttons[1]) expect(buttons[0]).toHaveAttribute('href', PAYROLL_PATHS.payments(run.id));
      view.unmount();
    }
  });
});

describe('the next step of a row', () => {
  it('a locked run that waits for its payment leads to the payment first, then to its calculation', async () => {
    const api = setup();
    const run = api.payroll.runs.find((one) => one.month === api.lastMonth && one.status === 'LOCKED')!;
    trackRun(api.payroll, run);
    show(api, HR, PAYROLL_PATHS.monthRuns({ month: api.lastMonth }));
    const row = await rowOf(LIVE.name_ar);
    const pay = row.getByRole('link', { name: `عرض الدفع للمسير (${LIVE.name_ar})` });
    const calculation = row.getByRole('link', { name: `عرض حساب المسير (${LIVE.name_ar})` });
    expect([pay, calculation].map((link) => link.getAttribute('href'))).toEqual([PAYROLL_PATHS.payments(run.id), PAYROLL_PATHS.run(run.id)]);
    expect(pay.compareDocumentPosition(calculation)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(row.queryByRole('link', { name: /^فتح المسير/ })).toBeNull();
  });

  it.each(['time', 'list'] as const)('%s: a pay day that is today is said in the row of its own group only', async (view) => {
    const api = setup();
    factoryOf(api);
    groupSettingsOf(api.payroll, defaultGroupOf(api.payroll, LIVE.id).id).pay_day = Number(api.payroll.today.slice(8));
    show(api, HR, PAYROLL_PATHS.monthRuns({ view }));
    const chip = await screen.findByText('اليوم يوم الصرف');
    expect(chip.closest('[data-group-row]')).toHaveAttribute('data-group-row', defaultGroupOf(api.payroll, LIVE.id).id);
  });
});

describe('a pay day that is over', () => {
  /** The group pays on the first; its run of last month. */
  const late = (over: object) => {
    const api = setup();
    const group = defaultGroupOf(api.payroll, LIVE.id).id;
    groupSettingsOf(api.payroll, group).pay_day = 1;
    const run = api.payroll.runs.find((one) => one.month === api.lastMonth && one.status === 'LOCKED')!;
    Object.assign(run, { pay_date: `${api.lastMonth}-01`, ...over });
    return { api, group, run };
  };
  const rowText = async (group: string) => {
    await screen.findAllByRole('link', { name: new RegExp(`\\(${LIVE.name_ar}\\)`) });
    return document.querySelector(`[data-group-row="${group}"]`)!;
  };

  it.each(['time', 'list'] as const)('%s: is said of a run that waits for its approval', async (view) => {
    const { api, group } = late({ status: 'REVIEWED' });
    show(api, HR, PAYROLL_PATHS.monthRuns({ view, month: api.lastMonth }));
    const row = await rowText(group);
    await waitFor(() => expect(row).toHaveTextContent(/متأخر/));
  });

  it('is said of a locked run that is not paid, also on the page of its group, where the payment comes first', async () => {
    const { api, group, run } = late({});
    trackRun(api.payroll, run);
    const first = show(api, HR, PAYROLL_PATHS.monthRuns({ month: api.lastMonth }));
    expect(await rowText(group)).toHaveTextContent(/متأخر/);
    first.unmount();

    // The page of the group works on the current month: this one is locked and not paid.
    const now = api.payroll.runs.find((one) => one.month === api.thisMonth)!;
    api.payroll.runs = api.payroll.runs.filter((one) => one !== now);
    Object.assign(run, { month: api.thisMonth, pay_date: `${api.lastMonth}-01` });
    show(api, HR, PAYROLL_PATHS.groupRuns(group));
    const current = within(await screen.findByRole('region', { name: 'كشف الرواتب الحالي' }));
    expect(current.getByText(/^متأخر/)).toBeInTheDocument();
    expect(current.getAllByRole('link').map((link) => link.getAttribute('href')).filter((href) => href === PAYROLL_PATHS.payments(run.id) || href === PAYROLL_PATHS.run(run.id)).slice(0, 2)).toEqual([PAYROLL_PATHS.payments(run.id), PAYROLL_PATHS.run(run.id)]);
  });

  it('is not said of a month without a run that nobody is to be paid for (q1084-3)', async () => {
    const api = setup();
    const empty = factoryOf(api);
    groupSettingsOf(api.payroll, empty.id).pay_day = 1;
    show(api, HR, PAYROLL_PATHS.monthRuns({ month: api.lastMonth }));
    await rowOf(FACTORY);
    await waitFor(() => expect(screen.getByText(/^عدد الموظفين/)).toHaveTextContent(/: \d+$/));
    expect(document.querySelector(`[data-group-row="${empty.id}"]`)).not.toHaveTextContent(/متأخر/);
  });
});

describe('midnight in Riyadh', () => {
  afterEach(() => vi.useRealTimers());

  it('turns "a day left" into "today" while the page is open', async () => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
    vi.setSystemTime(new Date('2026-12-14T20:59:30Z')); // 23:59:30 on the 14th
    const api = setup();
    groupSettingsOf(api.payroll, defaultGroupOf(api.payroll, LIVE.id).id).pay_day = 15;
    show(api);
    expect(await screen.findByText('باقٍ يوم على الصرف')).toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(TODAY_REFRESH_MS));
    expect(screen.getByText('اليوم يوم الصرف')).toBeInTheDocument();
    expect(screen.queryByText('باقٍ يوم على الصرف')).toBeNull();
  });
});

it('the page of a group leads to the other groups that are on', async () => {
  const api = setup();
  const factory = factoryOf(api);
  addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: 'مجموعة موقوفة', active: false });
  const { user } = show(api, HR, PAYROLL_PATHS.groupRuns(defaultGroupOf(api.payroll, LIVE.id).id));
  await user.click(await screen.findByRole('button', { name: 'مجموعات الرواتب الأخرى' }));
  const others = await screen.findAllByRole('menuitem');
  expect(others.map((item) => item.getAttribute('href'))).toContain(PAYROLL_PATHS.groupRuns(factory.id));
  expect(others.map((item) => item.getAttribute('href'))).not.toContain(PAYROLL_PATHS.groupRuns(defaultGroupOf(api.payroll, LIVE.id).id));
  expect(others.map((item) => item.textContent).join()).not.toContain('مجموعة موقوفة');
});

it('the actions of a run on the page of its group say their word at the keyboard, as under the pointer', async () => {
  const api = setup();
  const { user } = show(api, HR, PAYROLL_PATHS.groupRuns(defaultGroupOf(api.payroll, LIVE.id).id));
  const row = within(within(await screen.findByRole('table')).getAllByRole('row').at(-1)!);
  for (const [role, name] of [['link', 'عرض'], ['button', 'فترة الدفع'], ['button', 'تصدير']] as const) {
    await user.hover(row.getByRole(role, { name }));
    await waitFor(() => expect(screen.getByRole('tooltip')).toHaveTextContent(name));
  }
});

describe('the bar over the groups', () => {
  const count = () => screen.getByText(/^عدد الموظفين/);

  it('the number of employees follows what is shown; a group without a run has one too', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const [one, two] = api.people.employees.filter((person) => person.legal_entity_id === LIVE.id);
    for (const person of [one!, two!]) placeInGroup(api.payroll, person.id, factory, api.thisMonth);
    const all = api.people.employees.filter((person) => person.status === 'ACTIVE').length;
    const { user } = show(api, HR, '/payroll/runs?view=list');
    await waitFor(() => expect(count()).toHaveTextContent(`عدد الموظفين: ${all}`));
    expect(within((await screen.findByRole('rowheader', { name: new RegExp(FACTORY) })).closest('tr')!).getByRole('cell', { name: '2' })).toBeInTheDocument();
    await user.type(screen.getByRole('searchbox'), 'المصنع');
    expect(count()).toHaveTextContent('عدد الموظفين: 2');
  });

  it('a count that cannot be read is said with a retry, never shown as a smaller number', async () => {
    let failing = true;
    const api = setup([http.get('*/v1/payroll/months/overview', () => (failing ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))]);
    const { user } = show(api);
    expect(await screen.findByText(/^تعذّرت قراءة عدد موظفي المجموعات/)).toBeInTheDocument();
    expect(count()).toHaveTextContent('عدد الموظفين: —');
    // The rows do not wait for it.
    expect(screen.getByRole('link', { name: LIVE.name_ar })).toBeInTheDocument();
    failing = false;
    await user.click(screen.getByRole('button', { name: 'إعادة المحاولة' }));
    await waitFor(() => expect(count()).toHaveTextContent(/: \d+$/));
    expect(screen.queryByText(/^تعذّرت قراءة عدد/)).toBeNull();
  });

  it('filters by a state that occurs, keeps it in the address, and says when nothing has it', async () => {
    const api = setup();
    const factory = factoryOf(api);
    await payGroupsApi.createRun(api.client, factory.id, { month: api.lastMonth, is_trial: false });
    const { user } = show(api);
    await rowOf(FACTORY);
    await user.click(screen.getByRole('button', { name: 'تصفية' }));
    const state = await screen.findByRole('combobox', { name: 'الحالة' });
    expect(within(state).getAllByRole('option').map((option) => option.textContent)).toEqual(['كل الحالات', 'شهر سابق لم يُغلق', 'لم تبدأ', 'تحت الإنشاء']);
    await user.selectOptions(state, 'late');
    expect(screen.getAllByRole('heading', { level: 4 }).map((heading) => heading.textContent)).toEqual([FACTORY]);
    expect(new URLSearchParams(window.location.search).get('state')).toBe('late');
    expect(screen.getByRole('button', { name: 'تصفية مفعّلة: شهر سابق لم يُغلق' })).toBeInTheDocument();
    await user.keyboard('{Escape}');

    await user.click(screen.getByRole('button', { name: 'الشهر السابق' }));
    expect(await screen.findByRole('heading', { name: 'لا مجموعات بهذه الحالة' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إلغاء تصفية الحالة' }));
    await rowOf(FACTORY);
    expect(new URLSearchParams(window.location.search).get('state')).toBeNull();
  });
});

describe('nothing is cut off in silence', () => {
  it('a legal entity on a later page has its name and its start button (q964-6)', async () => {
    const asked: Array<string | null> = [];
    const api = setup([
      http.get('*/v1/tenancy/legal-entities', ({ request }) => {
        const cursor = new URL(request.url).searchParams.get('cursor');
        asked.push(cursor);
        return HttpResponse.json({ items: [cursor ? FRESH : LIVE], page: { has_more: !cursor, next_cursor: cursor ? null : 'next' } });
      }),
    ]);
    show(api);
    expect(await screen.findByRole('button', { name: `بدء إعداد كشف الرواتب (${FRESH.name_ar})` })).toBeInTheDocument();
    expect(asked).toEqual([null, 'next']);
  });

  it('a group that is off keeps its row in a month it ran, though the month overview leaves it out (q965-1)', async () => {
    const api = setup();
    const off = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: FACTORY, active: false });
    const base = api.payroll.runs.find((run) => run.status === 'LOCKED')!;
    api.payroll.runs.push({ ...base, id: '90000000-0000-4000-8000-000000000777', pay_group_id: off.id, employee_count: 3 });
    show(api, HR, `/payroll/runs?view=list&month=${api.lastMonth}`);
    const row = within((await screen.findByRole('rowheader', { name: new RegExp(FACTORY) })).closest('tr')!);
    expect(row.getByRole('cell', { name: '3' })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByText(/^عدد الموظفين/)).toHaveTextContent(/: \d+$/));
  });
});

describe('the filter for late groups while the months never run are not known (q973-1)', () => {
  const NOBODY = 'لا مجموعات بهذه الحالة';
  const neverRun = (extra: RequestHandler[]) => {
    const api = setup(extra);
    placeInGroup(api.payroll, api.people.employees[0]!.id, factoryOf(api), api.lastMonth);
    return api;
  };
  const count = () => screen.getByText(/^عدد الموظفين/);

  it('slow: waits, and says neither "none" nor zero', async () => {
    let answer: () => void = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    const { user } = show(neverRun([http.get('*/v1/payroll/months/overview', async () => { await held; })]), HR, '/payroll/runs?state=late');
    await user.click(await screen.findByRole('button', { name: /^تصفية مفعّلة/ }));
    // Offered although nothing is known to be late yet.
    expect(await screen.findByRole('option', { name: 'شهر سابق لم يُغلق' })).toBeInTheDocument();
    await waitFor(() => expect(count()).toHaveTextContent('عدد الموظفين: —'));
    expect(screen.queryByText(NOBODY)).toBeNull();
    answer();
    await rowOf(FACTORY);
    expect(screen.getAllByRole('heading', { level: 4 })).toHaveLength(1);
    expect(count()).toHaveTextContent('عدد الموظفين: 1');
  });

  it('failed: the groups in question stay, with the reason and a retry', async () => {
    let failing = true;
    const { user } = show(
      neverRun([http.get('*/v1/payroll/months/overview', () => (failing ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))]),
      HR,
      '/payroll/runs?state=late',
    );
    expect(await screen.findByText(/^تعذّر التحقق من وجود شهر سابق مفتوح لبعض المجموعات/)).toBeInTheDocument();
    await rowOf(FACTORY);
    expect(screen.queryByText(NOBODY)).toBeNull();
    failing = false;
    await user.click(screen.getByRole('button', { name: 'إعادة المحاولة' }));
    await waitFor(() => expect(screen.queryByText(/^تعذّر التحقق/)).toBeNull());
    expect((await rowOf(FACTORY)).getByRole('button', { name: /^أنشئ مسير / })).toBeInTheDocument();
  });

  it.each(['none', 'preparing', 'missing', 'confirmed', 'skipped', 'review'])('%s does not wait for that read', async (state) => {
    show(neverRun([http.get('*/v1/payroll/months/overview', () => new Promise<undefined>(() => {}))]), HR, `/payroll/runs?state=${state}`);
    if (state === 'none') await rowOf(FACTORY);
    else if (state === 'preparing') await rowOf(LIVE.name_ar);
    else expect(await screen.findByRole('heading', { name: NOBODY })).toBeInTheDocument();
  });
});

describe('the number of employees says what it means', () => {
  const count = () => screen.getByText(/^عدد الموظفين/);

  it('a group that is off and was not calculated is left out by name, not the whole number (q973-2)', async () => {
    const api = setup();
    const off = addPayGroup(api.payroll, { legal_entity_id: LIVE.id, name_ar: FACTORY, active: false });
    const draft = api.payroll.runs.find((run) => run.month === api.thisMonth)!;
    api.payroll.runs.push({ ...draft, id: '90000000-0000-4000-8000-000000000778', pay_group_id: off.id });
    show(api);
    expect(await screen.findByText(new RegExp(`^العدد لا يشمل: ${FACTORY}، `))).toBeInTheDocument();
    expect(count()).toHaveTextContent(/: \d+$/);
  });

  it('a skipped month adds nobody, and an old calculation is called so (q973-3)', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const base = api.payroll.runs.find((run) => run.status === 'LOCKED')!;
    api.payroll.runs = [
      { ...base, id: '90000000-0000-4000-8000-000000000779', month: api.thisMonth, status: 'SKIPPED', calculated_at: null, employee_count: 0 },
      { ...base, id: '90000000-0000-4000-8000-000000000780', month: api.thisMonth, status: 'CALCULATED', needs_recalculation: true, employee_count: 3, pay_group_id: factory.id },
    ];
    show(api, HR, '/payroll/runs?view=list');
    const fresh = api.people.employees.filter((person) => person.status === 'ACTIVE' && person.legal_entity_id === FRESH.id).length;
    await waitFor(() => expect(count()).toHaveTextContent(`عدد الموظفين: ${3 + fresh}`));
    expect(screen.getByText(/^لا يُحسب موظفو الشهر المتخطّى\. مجموعات عددها من احتساب قديم يلزم إعادته: 1\.$/)).toBeInTheDocument();
    const cell = (name: string) => within(screen.getAllByRole('rowheader').find((head) => head.textContent?.startsWith(name))!.closest('tr')!);
    expect(cell(FACTORY).getByRole('cell', { name: '3 من احتساب قديم' })).toBeInTheDocument();
    expect(cell(LIVE.name_ar).getByRole('cell', { name: '—' })).toBeInTheDocument();
  });

  it('another month while the count is slow: no number of the month before (q973-4)', async () => {
    let answer: () => void = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    const holder: { slow?: string } = {};
    const api = setup([http.get('*/v1/payroll/months/overview', async ({ request }) => { if (new URL(request.url).searchParams.get('month') === holder.slow) await held; })]);
    holder.slow = api.lastMonth;
    const { user } = show(api);
    await waitFor(() => expect(count()).toHaveTextContent(/: \d+$/));
    await user.click(screen.getByRole('button', { name: 'الشهر السابق' }));
    await rowOf(LIVE.name_ar);
    expect(count()).toHaveTextContent('عدد الموظفين: —');
    expect(screen.queryByText(/^العدد لا يشمل/)).toBeNull();
    answer();
    await waitFor(() => expect(count()).toHaveTextContent(/: \d+$/));
  });
});

describe('what can be done from a row', () => {
  const menuOf = async (user: ReturnType<typeof show>['user'], name: string) => {
    await user.click(screen.getByRole('button', { name: `إجراءات مجموعة ${name}` }));
    return (await screen.findAllByRole('menuitem')).map((item) => item.textContent);
  };
  const runOf = (api: ReturnType<typeof setup>) => api.payroll.runs.find((one) => one.month === api.thisMonth)!;

  it('a calculated run is sent from its menu: the run page opens with the question; a reader is not offered it', async () => {
    const api = setup();
    calculate(api.payroll, runOf(api));
    const first = show(api, READER);
    await rowOf(LIVE.name_ar);
    expect(await menuOf(first.user, LIVE.name_ar)).toEqual(['عرض الموظفين المضافين حديثًا', 'سجل النشاط', 'عرض جميع المسيرات']);
    first.unmount();

    const { user } = show(api);
    await rowOf(LIVE.name_ar);
    const names = await menuOf(user, LIVE.name_ar);
    expect(names).toEqual(expect.arrayContaining(['إرسال المسير للموافقة', 'تخطّي هذا الشهر']));
    expect(names).not.toContain('اعتماد المسير');
    await user.click(screen.getByRole('menuitem', { name: 'إرسال المسير للموافقة' }));
    expect(`${window.location.pathname}${window.location.search}`).toBe(PAYROLL_PATHS.runAsk(runOf(api).id, 'send'));
  });

  it('a run that only may be out of date is sent from its menu and its number is not called old; one that must be calculated again is not sent (T-0290)', async () => {
    for (const recalculation of ['POSSIBLE', 'NEEDED'] as const) {
      const api = setup();
      calculate(api.payroll, runOf(api));
      Object.assign(runOf(api), { needs_recalculation: true, recalculation });
      const shown = show(api, HR, '/payroll/runs?view=list');
      await screen.findByRole('button', { name: `إجراءات مجموعة ${LIVE.name_ar}` });
      const possible = recalculation === 'POSSIBLE';
      expect((await menuOf(shown.user, LIVE.name_ar)).includes('إرسال المسير للموافقة'), recalculation).toBe(possible);
      await shown.user.keyboard('{Escape}');
      expect(screen.queryAllByText('من احتساب قديم').length > 0, recalculation).toBe(!possible);
      shown.unmount();
    }
  });

  it.each(['time', 'list'] as const)('%s: a run that waits for the reader is approved or rejected from its menu', async (view) => {
    let mine = true;
    const api = setup();
    const person = { ...api.people.employees[0]! };
    calculate(api.payroll, runOf(api));
    runOf(api).status = 'REVIEWED';
    const offered = async () => {
      api.payroll.month = { attendanceConfirmedAt: '2026-01-01T00:00:00Z', waitsFor: [person], waitsForYou: mine };
      const shown = show(api, READER, PAYROLL_PATHS.monthRuns({ view }));
      await screen.findByRole('link', { name: new RegExp(`^فتح المسير .*${LIVE.name_ar}`) });
      // The steps come after the rows.
      let names: Array<string | null> = [];
      await waitFor(async () => {
        names = await menuOf(shown.user, LIVE.name_ar);
        await shown.user.keyboard('{Escape}');
        expect(names.includes('اعتماد المسير')).toBe(mine);
      });
      shown.unmount();
      return names;
    };
    expect(await offered()).toEqual(expect.arrayContaining(['اعتماد المسير', 'رفض المسير']));
    mine = false;
    expect(await offered()).not.toContain('رفض المسير');
  });

  it('the name of the step opens the steps of the run and how its attendance sheet stands', async () => {
    const api = setup();
    const { user } = show(api);
    await rowOf(LIVE.name_ar);
    await user.click(screen.getByRole('button', { name: `خطوة الاحتساب (${LIVE.name_ar})` }));
    const steps = within(await screen.findByRole('dialog', { name: 'خطوات المسير' }));
    expect(steps.getAllByRole('listitem').map((item) => item.textContent)).toEqual([expect.stringContaining('احتساب'), expect.stringContaining('مراجعة'), expect.stringContaining('دفع')]);
    expect(steps.getAllByRole('listitem')[0]).toHaveAttribute('aria-current', 'step');
    expect(await steps.findByText(/كشف الحضور/)).toBeInTheDocument();
  });

  it.each(['time', 'list', 'group'] as const)('%s: a skipped month is taken back, until a later month has its run', async (view) => {
    const api = setup();
    const run = runOf(api);
    Object.assign(run, { status: 'SKIPPED', skip_reason: 'لا رواتب', skipped_at: run.created_at });
    const { user } = show(api, HR, view === 'group' ? PAYROLL_PATHS.groupRuns(run.pay_group_id!) : PAYROLL_PATHS.monthRuns({ view }));
    await user.click((await screen.findAllByRole('button', { name: /^التراجع عن التخطّي/ }))[0]!);
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'تراجع عن التخطّي' }));
    expect(await screen.findByText(/^تم التراجع عن التخطّي/)).toBeInTheDocument();
    expect(run.status).toBe('DRAFT');
    await waitFor(() => expect(screen.queryByRole('button', { name: /^التراجع عن التخطّي/ })).toBeNull());
  });
});

describe('the page of a group, its head and its next month', () => {
  it('the menu of the head adds people and leads to the check of the month; the check not for a group it would say nothing of', async () => {
    const api = setup();
    const factory = factoryOf(api);
    const main = defaultGroupOf(api.payroll, LIVE.id);
    const first = show(api, HR, PAYROLL_PATHS.groupRuns(main.id));
    await first.user.click(await screen.findByRole('button', { name: 'إجراءات أخرى للمجموعة' }));
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['فحص رواتب الشهر', 'إضافة موظفين']);
    await first.user.click(screen.getByRole('menuitem', { name: 'فحص رواتب الشهر' }));
    expect(`${window.location.pathname}${window.location.search}`).toBe(PAYROLL_PATHS.month(LIVE.id, api.thisMonth));
    first.unmount();
    const { user } = show(api, HR, PAYROLL_PATHS.groupRuns(factory.id));
    await user.click(await screen.findByRole('button', { name: 'إجراءات أخرى للمجموعة' }));
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['إضافة موظفين']);
  });

  it('once this month is finished the next one can be started, and only then', async () => {
    const api = setup();
    const run = api.payroll.runs.find((one) => one.month === api.thisMonth)!;
    const first = show(api, HR, PAYROLL_PATHS.groupRuns(run.pay_group_id!));
    await screen.findByRole('link', { name: 'الذهاب لمسير الرواتب' });
    expect(screen.queryByRole('button', { name: /^بدء مسير رواتب/ })).toBeNull();
    first.unmount();
    Object.assign(run, { status: 'LOCKED', calculated_at: run.created_at });
    const { user } = show(api, HR, PAYROLL_PATHS.groupRuns(run.pay_group_id!));
    await user.click(await screen.findByRole('button', { name: /^بدء مسير رواتب/ }));
    expect(within(await screen.findByRole('dialog')).getByLabelText(/^الشهر/)).toHaveValue(shiftMonth(api.thisMonth, 1));
  });
});
