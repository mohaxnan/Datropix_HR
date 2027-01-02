import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ROUTE_PERMISSIONS } from '@/app/routePermissions';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { calcSettingsOf } from '@/mocks/calcSettingsMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, defaultGroupOf } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { SECTIONS } from '@/modules/settings/settingsSections';
import { renderScreen } from '@/test/fakeApi';
import { GroupSettingsPage } from '../payGroups/GroupSettingsPage';
import { PayGroupsPage } from '../payGroups/PayGroupsPage';
import { PAYROLL_PATHS } from '../paths';
import { PayrollRunPage } from '../PayrollRunPage';
import { CalculationSettingsPage } from './CalculationSettingsPage';
import { openNotes } from '../run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const READER = grantedPermissions([PERMISSION.payrollRunRead]);
const OFFICER = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollComponentManage]);
const [LIVE] = MOCK_LEGAL_ENTITIES as [(typeof MOCK_LEGAL_ENTITIES)[number]];
const FACTORY = 'عمال المصنع';

const DAYS_30 = '30 يومًا في كل شهر';
const MONTH_DAYS = 'عدد أيام الشهر';
const BY_MONTH_DAYS = 'بنسبة أيام الشهر';
const BY_DAY_WAGE = 'بأجر اليوم';
const ONLY_ONE = 'لا يوجد غير هذا الخيار، فلا شيء تختاره هنا.';
const DAY_BASIS = 'أساس أجر اليوم';
const PART_MONTH = 'راتب الشهر غير المكتمل';

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const payroll = createPayrollDb({ people });
  /** How often each scope was read, to wait for an answer before saying what is NOT on the screen. */
  const seen = { company: 0, group: 0 };
  const client = createMockApiClient([
    ...extra,
    http.get('*/v1/payroll/calculation-settings', () => {
      seen.company += 1;
      return undefined;
    }),
    http.get('*/v1/payroll/pay-groups/:groupId/calculation-settings', () => {
      seen.group += 1;
      return undefined;
    }),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
  ]);
  const factory = addPayGroup(payroll, { legal_entity_id: LIVE.id, name_ar: FACTORY, name_en: 'Factory workers' });
  return { client, payroll, seen, factory, store: calcSettingsOf(payroll) };
}

type Api = ReturnType<typeof setup>;

/** The page of the company (no group) or of one pay group, shown once its settings are read. */
async function open(api: Api, { group, permissions = OFFICER, locale = 'ar' as 'ar' | 'en' }: { group?: string; permissions?: typeof OFFICER; locale?: 'ar' | 'en' } = {}) {
  window.history.replaceState(null, '', group ? PAYROLL_PATHS.payGroup(group) : PAYROLL_PATHS.calculationSettings);
  const view = renderScreen(group ? <GroupSettingsPage /> : <CalculationSettingsPage />, { client: api.client, permissions, locale });
  await screen.findByRole('heading', { level: 2, name: locale === 'ar' ? DAY_BASIS : 'Day wage basis' });
  return view;
}

const card = (name: string) => within(screen.getByRole('region', { name }));
const offerBoth = (api: Api) => {
  api.store.offeredDayBases = ['DAYS_30', 'CALENDAR_DAYS'];
  api.store.offeredProrations = ['CALENDAR_DAYS', 'DAY_BASIS'];
};

afterEach(() => vi.restoreAllMocks());

describe('where the payroll calculation settings are found', () => {
  it('opens for readers of payroll runs, from the payroll settings where the pay groups are', () => {
    expect(ROUTE_PERMISSIONS['/payroll/calculation-settings']).toEqual([PERMISSION.payrollRunRead]);
    const links = SECTIONS.find(({ section }) => section === 'PAYROLL')!.links;
    expect(links.map(({ id }) => id)).toEqual(expect.arrayContaining(['pay_calculation']));
    expect(links.find(({ id }) => id === 'pay_calculation')).toEqual({ id: 'pay_calculation', href: '/payroll/calculation-settings', needs: 'payroll.run.read' });
  });

  it('the pay groups screen leads to the settings of the company and of each group, for a reader too', async () => {
    const api = setup();
    window.history.replaceState(null, '', PAYROLL_PATHS.payGroups);
    renderScreen(<PayGroupsPage />, { client: api.client, permissions: READER });
    expect(await screen.findByRole('link', { name: `الإعدادات ${FACTORY}` })).toHaveAttribute('href', PAYROLL_PATHS.payGroup(api.factory.id));
    expect(screen.getByRole('link', { name: 'إعدادات حساب الرواتب' })).toHaveAttribute('href', '/payroll/calculation-settings');
  });

  it('the old address of a group leads to its settings', async () => {
    const api = setup();
    window.history.replaceState(null, '', `/payroll/calculation-settings?group=${api.factory.id}`);
    renderScreen(<CalculationSettingsPage />, { client: api.client, permissions: READER });
    await waitFor(() => expect(window.location.pathname).toBe(PAYROLL_PATHS.payGroup(api.factory.id)));
  });
});

describe('the company settings', () => {
  it('with one value offered: says what is in force and asks nothing', async () => {
    const api = setup();
    api.store.offeredJoinerDifferences = ['IN_PAY'];
    api.store.offeredPaidLeaveDifferences = ['IN_PAY'];
    api.store.offeredSalaryChanges = ['WHOLE_MONTH'];
    await open(api);
    expect(screen.getByRole('heading', { level: 1, name: 'إعدادات حساب الرواتب' })).toBeInTheDocument();
    // The company's settings are read once, and no group's.
    expect(api.seen).toEqual({ company: 1, group: 0 });
    const day = card(DAY_BASIS);
    expect(day.getByText('المعمول به الآن')).toBeInTheDocument();
    expect(day.getByText(DAYS_30)).toBeInTheDocument();
    expect(day.getByText('أجر اليوم = الراتب الشهري ÷ 30، أيًّا كان عدد أيام الشهر.')).toBeInTheDocument();
    expect(day.getByText(ONLY_ONE)).toBeInTheDocument();
    const part = card(PART_MONTH);
    expect(part.getByText(BY_MONTH_DAYS)).toBeInTheDocument();
    expect(part.getByText(ONLY_ONE)).toBeInTheDocument();
    // The part month only: never the unpaid days.
    expect(part.getByText('لا يخص أيام الغياب ولا الإجازة بلا أجر: تلك تُخصم بأساس أجر اليوم.')).toBeInTheDocument();
    // No value the server does not offer, no choice, nothing to save.
    expect(screen.queryByText(MONTH_DAYS)).toBeNull();
    expect(screen.queryByText(BY_DAY_WAGE)).toBeNull();
    expect(screen.queryByRole('radio')).toBeNull();
    expect(screen.queryByRole('button', { name: 'حفظ الإعدادات' })).toBeNull();
    expect(screen.queryByText(/قريبًا|قريبا/)).toBeNull();
    // When a change applies.
    expect(screen.getByText('يسري على المسيرات التي تُنشأ بعد الحفظ.')).toBeInTheDocument();
    expect(screen.getByText(/المسير الذي أُنشئ قبل التغيير يبقى على القيم التي أُنشئ بها/)).toBeInTheDocument();
    // The company has no "own or inherited".
    expect(screen.queryByText('خاص بهذه المجموعة')).toBeNull();
    expect(screen.queryByText('كما في إعداد الشركة')).toBeNull();
  });

  it('offers exactly the values the server offers, and saves the chosen one', async () => {
    const api = setup();
    api.store.offeredDayBases = ['DAYS_30', 'CALENDAR_DAYS'];
    const { user } = await open(api);
    const day = card(DAY_BASIS);
    expect(day.getAllByRole('radio').map((radio) => radio.closest('label')!.textContent)).toEqual([
      expect.stringContaining(DAYS_30),
      expect.stringContaining(MONTH_DAYS),
    ]);
    expect(day.getByRole('radio', { name: DAYS_30 })).toBeChecked();
    // The other setting still has one value: no choice there.
    expect(card(PART_MONTH).queryByRole('radio')).toBeNull();
    expect(card(PART_MONTH).getByText(ONLY_ONE)).toBeInTheDocument();

    // Nothing changed: nothing is sent.
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('لم تغيّر شيئًا، فلا شيء يُحفظ.')).toBeInTheDocument();
    expect(api.store.saved).toHaveLength(0);

    await user.click(day.getByRole('radio', { name: MONTH_DAYS }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('حُفظت الإعدادات. تسري على المسيرات التي تُنشأ من الآن.')).toBeInTheDocument();
    // What was not stated stays not stated.
    expect(api.store.saved).toEqual([{ pay_group_id: null, input: { day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null } }]);
    expect(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS })).toBeChecked();
    expect(within(card(DAY_BASIS).getByText('المعمول به الآن').closest('dl')!).getByText(MONTH_DAYS)).toBeInTheDocument();
  });

  it('a reader sees the values and no control, even where there is a choice', async () => {
    const api = setup();
    offerBoth(api);
    await open(api, { permissions: READER });
    expect(screen.getByText('للعرض فقط. تغيير هذه الإعدادات يحتاج صلاحية «إدارة مكوّنات الأجر الثابتة ونسب التأمينات».')).toBeInTheDocument();
    expect(card(DAY_BASIS).getByText(DAYS_30)).toBeInTheDocument();
    expect(screen.queryByRole('radio')).toBeNull();
    expect(screen.queryByRole('button', { name: 'حفظ الإعدادات' })).toBeNull();
  });

  it('without the right to read: the no-right state, and no value', async () => {
    const api = setup();
    api.store.readAllowed = false;
    window.history.replaceState(null, '', PAYROLL_PATHS.calculationSettings);
    renderScreen(<CalculationSettingsPage />, { client: api.client, permissions: OFFICER });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(screen.queryByText(DAYS_30)).toBeNull();
    expect(screen.queryByRole('heading', { level: 2, name: DAY_BASIS })).toBeNull();
  });

  it('a save the server refuses for the right says which right, and keeps the choice', async () => {
    const api = setup();
    offerBoth(api);
    const { user } = await open(api);
    api.store.changeAllowed = false;
    await user.click(card(PART_MONTH).getByRole('radio', { name: BY_DAY_WAGE }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('لم يُحفظ شيء: لا تملك صلاحية «إدارة مكوّنات الأجر الثابتة ونسب التأمينات».');
    expect(api.store.saved).toHaveLength(0);
    expect(card(PART_MONTH).getByRole('radio', { name: BY_DAY_WAGE })).toBeChecked();
    // In force is still what the server holds.
    expect(within(card(PART_MONTH).getByText('المعمول به الآن').closest('dl')!).getByText(BY_MONTH_DAYS)).toBeInTheDocument();
  });

  it('a value withdrawn meanwhile is refused in a sentence, and reading again shows what is left', async () => {
    const api = setup();
    offerBoth(api);
    const { user } = await open(api);
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    api.store.offeredDayBases = ['DAYS_30'];
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(`لم يُحفظ شيء: القيمة المختارة في «${DAY_BASIS}» لم تعد متاحة. اقرأ الإعدادات من جديد واختر مما هو متاح.`);
    expect(alert).not.toHaveTextContent(/NOT_OFFERED|day_basis/);
    expect(api.store.saved).toHaveLength(0);
    await user.click(within(alert).getByRole('button', { name: 'اقرأ الإعدادات من جديد' }));
    await waitFor(() => expect(card(DAY_BASIS).queryByRole('radio')).toBeNull());
    expect(card(DAY_BASIS).getByText(ONLY_ONE)).toBeInTheDocument();
    expect(screen.queryByText(MONTH_DAYS)).toBeNull();
  });

  it('renders in English, left to right', async () => {
    const api = setup();
    api.store.offeredDayBases = ['DAYS_30', 'CALENDAR_DAYS'];
    await open(api, { locale: 'en' });
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
    expect(screen.getByRole('heading', { level: 1, name: 'Payroll calculation settings' })).toBeInTheDocument();
    const day = card('Day wage basis');
    expect(day.getByRole('radio', { name: '30 days in every month' })).toBeChecked();
    expect(day.getByRole('radio', { name: 'The days of the month' })).not.toBeChecked();
    const part = card('Pay of a part month');
    expect(part.getByText('By the share of the days of the month')).toBeInTheDocument();
    expect(part.getByText('This is the only option, so there is nothing to choose here.')).toBeInTheDocument();
    expect(part.getByText('It does not concern days of absence or unpaid leave: those are taken off by the day wage basis.')).toBeInTheDocument();
    expect(screen.getByText('It applies to the runs created after you save.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save settings' })).toBeInTheDocument();
  });

  it('renders in Arabic, right to left', async () => {
    const api = setup();
    await open(api);
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    expect(document.documentElement).toHaveAttribute('lang', 'ar');
  });
});

describe('the settings of one pay group', () => {
  it('marks what follows the company and what is its own, and saves a value of its own and the way back', async () => {
    const api = setup();
    offerBoth(api);
    api.store.company = { day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: null };
    const { user } = await open(api, { group: api.factory.id });
    expect(screen.getByRole('heading', { level: 1, name: `إعدادات مسير رواتب (${FACTORY} — ${MOCK_LEGAL_ENTITIES[0]!.name_ar})` })).toBeInTheDocument();

    // It states nothing: the company's value holds, and is named in the choice.
    const day = () => card(DAY_BASIS);
    const inForce = () => within(day().getByText('المعمول به الآن').closest('dl')!);
    expect(inForce().getByText(MONTH_DAYS)).toBeInTheDocument();
    expect(inForce().getByText('كما في إعداد الشركة')).toBeInTheDocument();
    expect(await day().findByRole('radio', { name: `كما في إعداد الشركة (الآن: ${MONTH_DAYS})` })).toBeChecked();
    expect(day().getAllByRole('radio')).toHaveLength(3);

    // A value of its own.
    await user.click(day().getByRole('radio', { name: DAYS_30 }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('حُفظت الإعدادات. تسري على المسيرات التي تُنشأ من الآن.')).toBeInTheDocument();
    expect(api.store.saved.at(-1)).toEqual({ pay_group_id: api.factory.id, input: { day_basis: 'DAYS_30', proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null } });
    expect(inForce().getByText(DAYS_30)).toBeInTheDocument();
    expect(inForce().getByText('خاص بهذه المجموعة')).toBeInTheDocument();
    // The company and the other groups are not touched.
    expect(api.store.company).toEqual({ day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: null });
    expect(api.store.groups.has(defaultGroupOf(api.payroll, LIVE.id).id)).toBe(false);
    // The other setting still follows the company.
    expect(within(card(PART_MONTH).getByText('المعمول به الآن').closest('dl')!).getByText('كما في إعداد الشركة')).toBeInTheDocument();

    // And back to the company.
    await user.click(day().getByRole('radio', { name: `كما في إعداد الشركة (الآن: ${MONTH_DAYS})` }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(2));
    expect(api.store.saved.at(-1)).toEqual({ pay_group_id: api.factory.id, input: { day_basis: null, proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null } });
    await waitFor(() => expect(inForce().getByText(MONTH_DAYS)).toBeInTheDocument());
    expect(inForce().getByText('كما في إعداد الشركة')).toBeInTheDocument();
  });

  it('the days before joining can be chosen here, and another change does not clear the choice (s6b-2)', async () => {
    const api = setup();
    offerBoth(api);
    const { user } = await open(api, { group: api.factory.id });
    const joiner = card('الأيام قبل المباشرة');
    await user.click(joiner.getByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(1));
    expect(await joiner.findByText('خاص بهذه المجموعة')).toBeInTheDocument();
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(2));
    expect(api.store.saved.at(-1)!.input).toEqual({ day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: 'OWN_LINES', paid_leave_difference: null, salary_change_in_month: null });
  });

  it('what somebody else saved meanwhile stays: only what was touched here changes', async () => {
    const api = setup();
    offerBoth(api);
    const { user } = await open(api, { group: api.factory.id });
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    api.store.groups.set(api.factory.id, { day_basis: null, proration: 'DAY_BASIS', joiner_difference: 'OWN_LINES' });
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(1));
    expect(api.store.saved[0]!.input).toEqual({ day_basis: 'CALENDAR_DAYS', proration: 'DAY_BASIS', joiner_difference: 'OWN_LINES', paid_leave_difference: null, salary_change_in_month: null });
    // And the page now says what holds.
    await waitFor(() => expect(card(PART_MONTH).getByRole('radio', { name: BY_DAY_WAGE })).toBeChecked());
  });

  it('when the settings cannot be read before the save, nothing is sent and that is said', async () => {
    let fail = false;
    const api = setup([http.get('*/v1/payroll/pay-groups/:groupId/calculation-settings', () => (fail ? HttpResponse.error() : undefined))]);
    offerBoth(api);
    const { user } = await open(api, { group: api.factory.id });
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    fail = true;
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/^لم يُحفظ شيء: تعذّرت قراءة الإعدادات/);
    expect(api.store.saved).toEqual([]);
    expect(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS })).toBeChecked();
  });

  it('with one value offered: a group that follows the company has nothing to choose', async () => {
    const api = setup();
    api.store.offeredJoinerDifferences = ['IN_PAY'];
    api.store.offeredPaidLeaveDifferences = ['IN_PAY'];
    api.store.offeredSalaryChanges = ['WHOLE_MONTH'];
    await open(api, { group: api.factory.id });
    expect(card(DAY_BASIS).getByText(DAYS_30)).toBeInTheDocument();
    expect(card(DAY_BASIS).getByText('كما في إعداد الشركة')).toBeInTheDocument();
    expect(card(DAY_BASIS).getByText(ONLY_ONE)).toBeInTheDocument();
    expect(screen.queryByRole('radio')).toBeNull();
    expect(screen.queryByRole('button', { name: /اتبع إعداد الشركة|حفظ الإعدادات/ })).toBeNull();
  });

  it('with one value offered: a group with its own value can go back to following the company', async () => {
    const api = setup();
    api.store.groups.set(api.factory.id, { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', joiner_difference: null });
    const { user } = await open(api, { group: api.factory.id });
    const day = () => card(DAY_BASIS);
    expect(day().getByText('خاص بهذه المجموعة')).toBeInTheDocument();
    expect(day().getByText('لا يوجد غير هذا الخيار. ويمكنك أن تعيد المجموعة إلى اتباع إعداد الشركة.')).toBeInTheDocument();
    await user.click(day().getByRole('button', { name: `اتبع إعداد الشركة (${DAY_BASIS})` }));
    expect(await screen.findByText(/صارت المجموعة تتبع إعداد الشركة في هذا البند/)).toBeInTheDocument();
    // Only that setting goes back: the other keeps its own value.
    expect(api.store.saved).toEqual([{ pay_group_id: api.factory.id, input: { day_basis: null, proration: 'CALENDAR_DAYS', joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null } }]);
    expect(day().getByText('كما في إعداد الشركة')).toBeInTheDocument();
    expect(day().queryByRole('button')).toBeNull();
    expect(card(PART_MONTH).getByText('خاص بهذه المجموعة')).toBeInTheDocument();
  });

  it('a reader of a group with its own value sees it marked, without the way back', async () => {
    const api = setup();
    api.store.groups.set(api.factory.id, { day_basis: 'DAYS_30', proration: null, joiner_difference: null });
    await open(api, { group: api.factory.id, permissions: READER });
    expect(card(DAY_BASIS).getByText('خاص بهذه المجموعة')).toBeInTheDocument();
    expect(card(DAY_BASIS).getByText(ONLY_ONE)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /اتبع إعداد الشركة/ })).toBeNull();
  });

  it('a group that does not exist is said so, with the way to the groups', async () => {
    const api = setup();
    window.history.replaceState(null, '', PAYROLL_PATHS.payGroup('9d100000-0000-4000-8000-00000000dead'));
    renderScreen(<GroupSettingsPage />, { client: api.client, permissions: OFFICER });
    expect(await screen.findByRole('heading', { level: 1, name: 'هذه المجموعة غير موجودة' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { level: 2, name: DAY_BASIS })).toBeNull();
  });

  it('renders the marks in English', async () => {
    const api = setup();
    api.store.groups.set(api.factory.id, { day_basis: 'DAYS_30', proration: null, joiner_difference: null });
    await open(api, { group: api.factory.id, locale: 'en' });
    expect(screen.getByRole('heading', { level: 1, name: /Factory workers/ })).toBeInTheDocument();
    expect(card('Day wage basis').getByText('Own value of this group')).toBeInTheDocument();
    expect(card('Day wage basis').getByRole('button', { name: 'Follow the company setting (Day wage basis)' })).toBeInTheDocument();
    expect(card('Pay of a part month').getByText('Same as the company setting')).toBeInTheDocument();
  });
});

describe('the day rules of a run, on its page', () => {
  const permissions = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);

  it('says nothing while the run agrees with the settings of its group', async () => {
    const api = setup();
    const run = api.payroll.runs.at(-1)!;
    expect(run.day_rules).toEqual({ day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', joiner_difference: 'IN_PAY', paid_leave_difference: 'IN_PAY', salary_change_in_month: 'WHOLE_MONTH' });
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client: api.client, permissions });
    await screen.findByRole('heading', { level: 1 });
    await openNotes(user);
    await waitFor(() => expect(api.seen.group).toBeGreaterThan(0));
    expect(screen.queryByText('هذا المسير يُحسب بغير الإعداد الحالي')).toBeNull();
  });

  it('says which values the run kept when the settings changed after it was opened', async () => {
    const api = setup();
    const run = api.payroll.runs.at(-1)!;
    // Changed after the run was opened: the run keeps its own.
    api.store.company = { day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: null };
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client: api.client, permissions });
    await openNotes(user);
    const note = within(await screen.findByRole('region', { name: 'هذا المسير يُحسب بغير الإعداد الحالي' }));
    expect(note.getByText(`${DAY_BASIS}: في هذا المسير «${DAYS_30}»، وفي الإعداد الآن «${MONTH_DAYS}».`)).toBeInTheDocument();
    expect(note.getAllByRole('listitem')).toHaveLength(1);
    expect(note.getByText(/لحسابه بالإعداد الحالي احذفه ثم أنشئه من جديد\./)).toBeInTheDocument();
    expect(note.getByRole('link', { name: 'إعدادات حساب الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.payGroup(run.pay_group_id!));
  });
});
