import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ROUTE_PERMISSIONS } from '@/app/routePermissions';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { calcSettingsOf } from '@/mocks/calcSettingsMock';
import { reachedBy } from './calcSettingsModel';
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

const DAYS_30 = 'على 30 يومًا بشكل ثابت';
const MONTH_DAYS = 'عدد الأيام حسب التقويم';
const BY_MONTH_DAYS = 'بنسبة أيام الشهر';
const BY_DAY_WAGE = 'بأجر اليوم';
const ONLY_ONE = 'لا يوجد غير هذا الخيار، فلا شيء تختاره هنا.';
const DAY_BASIS = 'طريقة احتساب الراتب';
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
  await screen.findByRole('heading', { level: 2, name: locale === 'ar' ? DAY_BASIS : 'Salary calculation method' });
  return view;
}

const card = (name: string) => within(screen.getByRole('region', { name }));
const SAVED_OPEN = `حُفظت الإعدادات. تسري على المسيرات التي تُنشأ من الآن. والمسيرات المفتوحة التي ظهرت لك تأخذ منها: ${DAY_BASIS}.`;
/** The question before a change that reaches open runs. */
const confirm = async (user: ReturnType<typeof renderScreen>['user']) => user.click(within(await screen.findByRole('dialog', { name: 'التغيير يصل إلى مسيرات مفتوحة' })).getByRole('button', { name: 'احفظ التغيير' }));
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
    api.store.offeredDayBases = ['DAYS_30'];
    api.store.offeredProrations = ['CALENDAR_DAYS'];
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
    expect(day.getByText('يتم تقسيم الراتب دائمًا على 30 يومًا، بغض النظر عن العدد الفعلي لأيام الشهر.')).toBeInTheDocument();
    expect(day.getByText(ONLY_ONE)).toBeInTheDocument();
    const part = card(PART_MONTH);
    expect(part.getByText(BY_MONTH_DAYS)).toBeInTheDocument();
    expect(part.getByText(ONLY_ONE)).toBeInTheDocument();
    // The part month only: never the unpaid days.
    expect(part.getByText('لا يخص أيام الغياب ولا الإجازة بلا أجر: تلك تُخصم بأجر اليوم.')).toBeInTheDocument();
    // No value the server does not offer, no choice, nothing to save.
    expect(screen.queryByText(MONTH_DAYS)).toBeNull();
    expect(screen.queryByText(BY_DAY_WAGE)).toBeNull();
    expect(screen.queryByRole('radio')).toBeNull();
    expect(screen.queryByRole('button', { name: 'حفظ الإعدادات' })).toBeNull();
    expect(screen.queryByText(/قريبًا|قريبا/)).toBeNull();
    // When a change applies.
    expect(screen.getByText('يسري على المسيرات التي تُنشأ بعد الحفظ.')).toBeInTheDocument();
    expect(screen.getByText(/المسير المفتوح الذي لم يُقفل من قبل يأخذ الجديد من «طريقة احتساب الراتب» و«راتب الشهر غير المكتمل»/)).toBeInTheDocument();
    // The company has no "own or inherited".
    expect(screen.queryByText('خاص بهذه المجموعة')).toBeNull();
    expect(screen.queryByText('كما في إعداد الشركة')).toBeNull();
  });

  it('offers exactly the values the server offers, and saves the chosen one', async () => {
    const api = setup();
    api.store.offeredDayBases = ['DAYS_30', 'CALENDAR_DAYS'];
    api.store.offeredProrations = ['CALENDAR_DAYS'];
    const { user } = await open(api);
    const day = card(DAY_BASIS);
    expect(day.getAllByRole('radio').map((radio) => radio.closest('label')!.textContent)).toEqual([
      expect.stringContaining(MONTH_DAYS),
      expect.stringContaining(DAYS_30),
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
    await confirm(user);
    expect(await screen.findByText(SAVED_OPEN)).toBeInTheDocument();
    // What was not stated stays not stated.
    expect(api.store.saved).toEqual([{ pay_group_id: null, input: { day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 } }]);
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
    await confirm(user);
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
    await confirm(user);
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
    api.store.offeredProrations = ['CALENDAR_DAYS'];
    await open(api, { locale: 'en' });
    expect(document.documentElement).toHaveAttribute('dir', 'ltr');
    expect(screen.getByRole('heading', { level: 1, name: 'Payroll calculation settings' })).toBeInTheDocument();
    const day = card('Salary calculation method');
    expect(day.getByRole('radio', { name: 'Always 30 days' })).toBeChecked();
    expect(day.getByRole('radio', { name: 'By the days of the calendar' })).not.toBeChecked();
    const part = card('Pay of a part month');
    expect(part.getByText('By the share of the days of the month')).toBeInTheDocument();
    expect(part.getByText('This is the only option, so there is nothing to choose here.')).toBeInTheDocument();
    expect(part.getByText('It does not concern days of absence or unpaid leave: those are taken off by the rate of a day.')).toBeInTheDocument();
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

describe('the four ways to divide the salary (T-0286)', () => {
  const costOf = () => within(screen.getByRole('group', { name: 'مثال على أجر اليوم' }));

  it('two cards, the calendar first; the fixed one has its number of days inside, when it is chosen', async () => {
    const api = setup();
    const { user } = await open(api);
    const day = card(DAY_BASIS);
    expect(day.getAllByRole('radio').map((radio) => document.getElementById(radio.getAttribute('aria-labelledby')!)?.textContent)).toEqual([MONTH_DAYS, DAYS_30]);
    const select = day.getByRole('combobox', { name: 'عدد الأيام' });
    expect(within(select).getAllByRole('option').map((option) => option.textContent)).toEqual(['30 يومًا', '24 يومًا', '26 يومًا']);
    await user.selectOptions(select, 'DAYS_26');
    expect(day.getByRole('radio', { name: 'على 26 يومًا بشكل ثابت' })).toBeChecked();
    await user.click(day.getByRole('radio', { name: MONTH_DAYS }));
    expect(day.queryByRole('combobox')).toBeNull();
    // Back to the fixed one: the number chosen before is still there.
    await user.click(day.getByRole('radio', { name: 'على 26 يومًا بشكل ثابت' }));
    expect(day.getByRole('combobox')).toHaveValue('DAYS_26');
    expect(api.store.saved).toEqual([]);
  });

  it('shows what a day costs and adds before it is saved, and warns where a day taken off would be more than 1 / 30', async () => {
    const { user } = await open(setup());
    const day = card(DAY_BASIS);
    // 6,000 by 30: the same in every month, and nothing to warn about.
    expect(costOf().getAllByRole('row')).toHaveLength(2);
    expect(costOf().getAllByRole('cell').map((cell) => cell.textContent)).toEqual([expect.stringContaining('200.00'), expect.stringContaining('200.00')]);
    expect(costOf().getByRole('status')).toBeEmptyDOMElement();
    await user.selectOptions(day.getByRole('combobox'), 'DAYS_24');
    // A day taken off stays 200, a day added is 250.
    expect(costOf().getAllByRole('cell').map((cell) => cell.textContent)).toEqual([expect.stringContaining('200.00'), expect.stringContaining('250.00')]);
    expect(costOf().getByRole('status')).toHaveTextContent(/بالقسمة على 24 وحدها.*250\.00.*200\.00.*اليوم المضاف وساعة العمل الإضافي أعلى/);
    await user.click(day.getByRole('radio', { name: MONTH_DAYS }));
    expect(costOf().getAllByRole('rowheader').map((cell) => cell.textContent)).toEqual(['28 يومًا', '30 يومًا', '31 يومًا']);
    expect(costOf().getByRole('status')).toHaveTextContent(/أيامها 28، 29.*214\.29.*في شهر من 28 يومًا.*200\.00/);
    expect(costOf().getByRole('status')).toHaveTextContent('في شهر من 31 يومًا يقل خصم اليوم.');
  });

  it('asks with the open runs the change reaches, and says which have to be calculated again', async () => {
    const api = setup();
    const run = api.payroll.runs.at(-1)!;
    Object.assign(run, { status: 'CALCULATED', needs_recalculation: false });
    const { user } = await open(api);
    await user.selectOptions(card(DAY_BASIS).getByRole('combobox'), 'DAYS_24');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    const question = within(await screen.findByRole('dialog'));
    expect(question.getByRole('listitem')).toHaveTextContent('محسوب، ويحتاج إعادة حساب');
    // Nothing is saved before the yes, and closing keeps the choice.
    await user.keyboard('{Escape}');
    expect(api.store.saved).toEqual([]);
    expect(card(DAY_BASIS).getByRole('combobox')).toHaveValue('DAYS_24');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await confirm(user);
    const said = within((await screen.findByText(SAVED_OPEN)).closest<HTMLElement>('[role="status"]')!);
    expect(said.getByRole('link')).toHaveAttribute('href', PAYROLL_PATHS.run(run.id));
    expect(run.needs_recalculation).toBe(true);
  });

  it('a run not calculated yet takes it at once; a run of a group with its own basis is not reached', async () => {
    const api = setup();
    const run = api.payroll.runs.at(-1)!;
    Object.assign(run, { status: 'DRAFT' });
    const { user } = await open(api);
    await user.selectOptions(card(DAY_BASIS).getByRole('combobox'), 'DAYS_24');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(within(await screen.findByRole('dialog')).getByRole('listitem')).toHaveTextContent('لم يُحسب بعد، ويأخذه فورًا');
    await confirm(user);
    const said = within((await screen.findByText(SAVED_OPEN)).closest<HTMLElement>('[role="status"]')!);
    expect(said.queryByRole('link')).toBeNull();
    expect(run.day_rules?.day_basis).toBe('DAYS_24');

    // Its own from now on: the company's change is saved without a question.
    api.store.groups.set(run.pay_group_id!, { day_basis: 'DAYS_24', proration: null, joiner_difference: null });
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText('حُفظت الإعدادات. تسري على المسيرات التي تُنشأ من الآن.')).toBeInTheDocument();
    expect(run.day_rules?.day_basis).toBe('DAYS_24');
  });

  it('with another setting in the same save: only what the open runs take is named to them', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(card('الأيام قبل المباشرة').getByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByText(`هذه المسيرات مفتوحة ولم تُقفل من قبل. ستأخذ من تغييرك: ${DAY_BASIS}.`)).toBeInTheDocument();
    await confirm(user);
    expect(await screen.findByText(SAVED_OPEN)).toBeInTheDocument();
  });

  it('two settings reach open runs, and one of a group that states one itself: that is said', () => {
    const run = (follows_day_basis: boolean, follows_proration: boolean) => ({ run_id: `${follows_proration}`, month: '2027-01', pay_group_id: 'g', pay_group_name_ar: 'أ', pay_group_name_en: null, status: 'DRAFT' as const, is_trial: false, follows_day_basis, follows_proration });
    const now = { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', open_runs: [run(true, true), run(true, false)] } as unknown as Parameters<typeof reachedBy>[0];
    expect(reachedBy(now, { day_basis: 'DAYS_26', proration: 'DAY_BASIS' }, null)).toMatchObject({ settings: ['day_basis', 'proration'], mixed: true });
    expect(reachedBy(now, { day_basis: 'DAYS_26' }, null)).toMatchObject({ settings: ['day_basis'], mixed: false });
    expect(reachedBy(now, { day_basis: 'DAYS_30' }, null)).toEqual({ runs: [], settings: [], mixed: false });
  });

  it('only how days are shown is changed: open runs keep it, so nothing is asked', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(card('الأيام قبل المباشرة').getByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(1));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it.each(['before the question', 'after it'])('somebody else saved first, %s: nothing is saved over it, and what holds now is shown', async (when) => {
    const api = setup();
    const { user } = await open(api);
    const other = () => {
      api.store.company = { day_basis: 'DAYS_26', proration: null, joiner_difference: null };
      api.store.versions.set('', 1);
    };
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    if (when === 'before the question') other();
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    if (when === 'after it') {
      await screen.findByRole('dialog');
      other();
      await confirm(user);
    }
    expect(await screen.findByRole('alert')).toHaveTextContent(/^لم يُحفظ شيء: غيّر شخص آخر هذه الإعدادات\./);
    expect(api.store.saved).toEqual([]);
    expect(card(DAY_BASIS).getByRole('combobox')).toHaveValue('DAYS_26');
    // And the next save goes through.
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await confirm(user);
    await waitFor(() => expect(api.store.saved.at(-1)?.input).toMatchObject({ day_basis: 'CALENDAR_DAYS', expected_version: 1 }));
  });

  it('a group follows the company, and its example is that of the company, until it has its own', async () => {
    const api = setup();
    api.store.company = { day_basis: 'DAYS_24', proration: null, joiner_difference: null };
    const { user } = await open(api, { group: api.factory.id });
    const day = card(DAY_BASIS);
    expect(await day.findByRole('radio', { name: 'كما في إعداد الشركة (الآن: على 24 يومًا بشكل ثابت)' })).toBeChecked();
    expect(day.queryByRole('combobox')).toBeNull();
    expect(costOf().getAllByRole('cell')[1]).toHaveTextContent('250.00');
    await user.click(day.getByRole('radio', { name: DAYS_30 }));
    expect(costOf().getAllByRole('cell')[1]).toHaveTextContent('200.00');
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved.at(-1)).toMatchObject({ pay_group_id: api.factory.id, input: { day_basis: 'DAYS_30' } }));
  });

  it('a reader sees the example of what holds', async () => {
    await open(setup(), { permissions: READER });
    expect(costOf().getAllByRole('cell')[0]).toHaveTextContent('200.00');
  });

  it('reads in English', async () => {
    const api = setup();
    const { user } = await open(api, { locale: 'en' });
    const day = card('Salary calculation method');
    await user.selectOptions(day.getByRole('combobox', { name: 'Number of days' }), 'DAYS_26');
    expect(day.getByRole('radio', { name: 'Always 26 days' })).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Save settings' }));
    expect(await screen.findByRole('dialog', { name: 'The change reaches open runs' })).toBeInTheDocument();
  });
});

describe('a part month by the wage of a day and the days of service (T-0287)', () => {
  const PARTS = 'أجر اليوم × أيام الخدمة حسب التقويم';
  const PARTS_26 = 'أجر اليوم × أيام الخدمة على 26 يومًا بشكل ثابت';
  const example = () => screen.findByRole('group', { name: /ولم يكمل الشهر$/ });
  const rows = async () => within(await example()).getAllByRole('row').slice(1).map((row) => row.textContent);

  it('is chosen for a pay group with its number of days, shown in amounts before it is saved, and kept by another change', async () => {
    const api = setup();
    const { user } = await open(api, { group: api.factory.id });
    const part = card(PART_MONTH);
    await user.click(part.getByRole('radio', { name: PARTS }));
    // 6,000 by 30: 16 days of a month of 31 are 16 x 200.
    await waitFor(async () => expect(await rows()).toContainEqual(expect.stringMatching(/^باشر يوم 16\s*16\s*3,200\.00$/)));
    const days = part.getByRole('combobox', { name: 'أيام الخدمة' });
    expect(within(days).getAllByRole('option').map((option) => option.textContent)).toEqual(['حسب التقويم', '24 يومًا بشكل ثابت', '26 يومًا بشكل ثابت', '30 يومًا بشكل ثابت']);
    await user.selectOptions(days, 'BY_PARTS_26');
    // 26 x 200 is less than 30 of the 31 days: the page says what is paid instead, and why.
    await waitFor(async () => expect(await rows()).toContainEqual(expect.stringMatching(/^باشر يوم 2\s*30\s*5,806\.45رُفع إلى نصيب أيامه من الشهر$/)));
    expect(within(await example()).getByText(/^في الحالات المرفوعة يعطي هذا الاختيار وحده أقل/)).toBeInTheDocument();
    await user.selectOptions(within(await example()).getByRole('combobox', { name: 'أيام الشهر' }), '28');
    expect(await rows()).toContainEqual(expect.stringMatching(/^آخر يوم له 15/));
    expect(api.store.previews.at(-1)).toEqual({ pay_group_id: api.factory.id, day_basis: 'DAYS_30', proration: 'BY_PARTS', worked_days: { by: 'FIXED', days: 26 }, monthly_wage: 600_000 });
    expect(part.getByText('لا يشمل هذا الاختيار حتى الآن ما يُدفع عن أيام الإجازة.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(1));
    expect(api.store.saved[0]!.input).toMatchObject({ day_basis: null, proration: 'BY_PARTS', worked_days: { by: 'FIXED', days: 26 } });
    await waitFor(() => expect(within(part.getByText('المعمول به الآن').closest('dl')!).getByText(PARTS_26)).toBeInTheDocument());

    await user.click(card('الأيام قبل المباشرة').getByRole('radio', { name: 'في عمود مستقل' }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(2));
    expect(api.store.saved[1]!.input).toMatchObject({ proration: 'BY_PARTS', worked_days: { by: 'FIXED', days: 26 }, joiner_difference: 'OWN_LINES' });
  });

  it('cannot be chosen with 24 or 26 days, and the two are not sent together', async () => {
    const api = setup();
    const { user } = await open(api);
    const part = card(PART_MONTH);
    await user.selectOptions(card(DAY_BASIS).getByRole('combobox'), 'DAYS_26');
    expect(part.getByRole('radio', { name: PARTS })).toBeDisabled();
    expect(part.getByText(/^غير متاح مع قسمة الراتب على 24 أو 26 يومًا/)).toBeInTheDocument();
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    await user.click(part.getByRole('radio', { name: PARTS }));
    await user.click(card(DAY_BASIS).getByRole('radio', { name: 'على 26 يومًا بشكل ثابت' }));
    expect(part.getByText(/غيّر أحدهما قبل الحفظ/)).toBeInTheDocument();
    expect(screen.queryByRole('group', { name: /ولم يكمل الشهر$/ })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(/^لم يُحفظ شيء: «أجر اليوم × أيام الخدمة» غير متاح/);
    expect(api.store.saved).toEqual([]);
  });

  it('when a pay group that follows the company would have the two, the refusal says where to look', async () => {
    const api = setup();
    api.store.groups.set(api.factory.id, { day_basis: 'DAYS_24', proration: null, joiner_difference: null });
    const { user } = await open(api);
    await user.click(card(PART_MONTH).getByRole('radio', { name: PARTS }));
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await confirm(user);
    expect(await screen.findByRole('alert')).toHaveTextContent(/وقد يجتمع الاثنان في مجموعة رواتب/);
    expect(api.store.saved).toEqual([]);
  });

  it('an example that cannot be read is said, asked for again, and does not stop the choice', async () => {
    let fail = true;
    const api = setup([http.post('*/v1/payroll/calculation-settings/preview', () => (fail ? HttpResponse.error() : undefined))]);
    const { user } = await open(api);
    const again = await screen.findByRole('button', { name: 'حاول مرة أخرى' });
    expect(card(PART_MONTH).getByRole('radio', { name: PARTS })).toBeEnabled();
    fail = false;
    await user.click(again);
    expect(await example()).toBeInTheDocument();
  });

  it('a reader sees the example of what holds, in English too', async () => {
    const api = setup();
    api.store.company = { day_basis: null, proration: 'BY_PARTS', joiner_difference: null };
    await open(api, { permissions: READER, locale: 'en' });
    const part = card('Pay of a part month');
    expect(part.getByText('Wage of a day × days of service by the calendar')).toBeInTheDocument();
    expect(part.queryByRole('radio')).toBeNull();
    expect(await part.findByText('Started on day 16')).toBeInTheDocument();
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
    expect(api.store.saved.at(-1)).toEqual({ pay_group_id: api.factory.id, input: { day_basis: 'DAYS_30', proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 } });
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
    expect(api.store.saved.at(-1)).toEqual({ pay_group_id: api.factory.id, input: { day_basis: null, proration: null, joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null, expected_version: 1 } });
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
    expect(api.store.saved.at(-1)!.input).toEqual({ day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: 'OWN_LINES', paid_leave_difference: null, salary_change_in_month: null, expected_version: 1 });
  });

  it('what somebody else saved meanwhile stays: only what was touched here changes', async () => {
    const api = setup();
    offerBoth(api);
    const { user } = await open(api, { group: api.factory.id });
    await user.click(card(DAY_BASIS).getByRole('radio', { name: MONTH_DAYS }));
    api.store.groups.set(api.factory.id, { day_basis: null, proration: 'DAY_BASIS', joiner_difference: 'OWN_LINES' });
    await user.click(screen.getByRole('button', { name: 'حفظ الإعدادات' }));
    await waitFor(() => expect(api.store.saved).toHaveLength(1));
    expect(api.store.saved[0]!.input).toEqual({ day_basis: 'CALENDAR_DAYS', proration: 'DAY_BASIS', joiner_difference: 'OWN_LINES', paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 });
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
    api.store.offeredDayBases = ['DAYS_30'];
    api.store.offeredProrations = ['CALENDAR_DAYS'];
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
    api.store.offeredDayBases = ['DAYS_30'];
    api.store.groups.set(api.factory.id, { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', joiner_difference: null });
    const { user } = await open(api, { group: api.factory.id });
    const day = () => card(DAY_BASIS);
    expect(day().getByText('خاص بهذه المجموعة')).toBeInTheDocument();
    expect(day().getByText('لا يوجد غير هذا الخيار. ويمكنك أن تعيد المجموعة إلى اتباع إعداد الشركة.')).toBeInTheDocument();
    await user.click(day().getByRole('button', { name: `اتبع إعداد الشركة (${DAY_BASIS})` }));
    expect(await screen.findByText(/صارت المجموعة تتبع إعداد الشركة في هذا البند/)).toBeInTheDocument();
    // Only that setting goes back: the other keeps its own value.
    expect(api.store.saved).toEqual([{ pay_group_id: api.factory.id, input: { day_basis: null, proration: 'CALENDAR_DAYS', joiner_difference: null, paid_leave_difference: null, salary_change_in_month: null, expected_version: 0 } }]);
    expect(day().getByText('كما في إعداد الشركة')).toBeInTheDocument();
    expect(day().queryByRole('button')).toBeNull();
    expect(card(PART_MONTH).getByText('خاص بهذه المجموعة')).toBeInTheDocument();
  });

  it('a reader of a group with its own value sees it marked, without the way back', async () => {
    const api = setup();
    api.store.offeredDayBases = ['DAYS_30'];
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
    api.store.offeredDayBases = ['DAYS_30'];
    api.store.groups.set(api.factory.id, { day_basis: 'DAYS_30', proration: null, joiner_difference: null });
    await open(api, { group: api.factory.id, locale: 'en' });
    expect(screen.getByRole('heading', { level: 1, name: /Factory workers/ })).toBeInTheDocument();
    expect(card('Salary calculation method').getByText('Own value of this group')).toBeInTheDocument();
    expect(card('Salary calculation method').getByRole('button', { name: 'Follow the company setting (Salary calculation method)' })).toBeInTheDocument();
    expect(card('Pay of a part month').getByText('Same as the company setting')).toBeInTheDocument();
  });
});

describe('the day rules of a run, on its page', () => {
  const permissions = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);

  it('says nothing while the run agrees with the settings of its group', async () => {
    const api = setup();
    const run = api.payroll.runs.at(-1)!;
    expect(run.day_rules).toEqual({ day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', worked_days: { by: 'CALENDAR', days: null }, joiner_difference: 'IN_PAY', paid_leave_difference: 'IN_PAY', salary_change_in_month: 'WHOLE_MONTH' });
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
    expect(note.getByText(/يأخذ المسير القيمة الحالية عند إعادة حسابه في: طريقة احتساب الراتب/)).toBeInTheDocument();
    expect(note.getByRole('link', { name: 'إعدادات حساب الرواتب' })).toHaveAttribute('href', PAYROLL_PATHS.payGroup(run.pay_group_id!));
  });

  it.each([
    ['only the method, and the run was locked before', null, /^هذا المسير يبقى على القيم التي أُنشئ بها، ولا يصله الإعداد الجديد\./],
    ['another setting too, and it takes the method', 'OWN_LINES' as const, /عند إعادة حسابه في: طريقة احتساب الراتب\. أما بقية الفروق فيبقى فيها على القيم التي أُنشئ بها\./],
  ])('a run that cannot be opened again says what it takes and what it keeps: %s', async (_, joiner, text) => {
    const api = setup();
    const run = api.payroll.runs.at(-1)!;
    api.store.company = { day_basis: 'CALENDAR_DAYS', proration: null, joiner_difference: joiner };
    if (joiner) run.reviewed_at = '2027-01-01T08:00:00Z';
    else run.status = 'LOCKED';
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client: api.client, permissions });
    await openNotes(user);
    const note = within(await screen.findByRole('region', { name: 'هذا المسير يُحسب بغير الإعداد الحالي' }));
    expect(note.getByText(text)).toBeInTheDocument();
  });
});
