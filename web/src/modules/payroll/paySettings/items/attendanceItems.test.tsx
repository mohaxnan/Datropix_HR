import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, payGroupsOf } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { setting } from '@/test/adminFixtures';
import { renderScreen } from '@/test/fakeApi';
import type { FormulaPart } from '../../formula/formulaModel';
import { type SwitchChange, switchEffects } from './attendanceEffects';

// What a day or an hour taken off is priced from, and its switch, for the company and a pay group (T-0280 S3d), against the
// mock of `attendance_items.rs`.
vi.setConfig({ testTimeout: 30_000 });

const ALL = ['payroll.run.read', 'payroll.component.manage', 'platform.settings.read', 'platform.settings.update'];
const LIST = '/admin/settings/pay-components?tab=deductions';
const ITEM = '*/v1/payroll/attendance-items/:code';
const BASIC: FormulaPart = { type: 'VARIABLE', key: 'BASIC_SALARY' };
const FULL: FormulaPart = { type: 'VARIABLE', key: 'FULL_PACKAGE' };
const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069]/g, '');

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  const shops = addPayGroup(db, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'الفروع', name_en: 'Shops' });
  const writes: Array<{ path: string; group: string | null; body: unknown }> = [];
  const spy = http.all('*', async ({ request }) => {
    const url = new URL(request.url);
    if (request.method !== 'GET' && !url.pathname.endsWith('base-check')) writes.push({ path: url.pathname.replace('/v1/payroll/attendance-items/', ''), group: url.searchParams.get('pay_group_id'), body: await request.clone().json() });
    return undefined;
  });
  const settings = http.get('*/v1/tenancy/settings', () =>
    HttpResponse.json({ settings: [setting('payroll.attendance_source', 'ATTENDANCE', 'STRING', 'CONFIRMED_SHEET', 'NONE'), setting('payroll.late_deduction', 'ATTENDANCE', 'STRING', 'MINUTE_RATE', 'NONE'), setting('payroll.early_leave_deduction', 'ATTENDANCE', 'STRING', 'NONE', 'NONE')] }),
  );
  return { db, shops, writes, client: createMockApiClient([spy, settings, ...extra, ...createPayrollHandlers(db)]) };
}
type Api = ReturnType<typeof setup>;
const put = (api: Api, code: string, body: { expected_version: number; base?: FormulaPart[] | null; enabled?: boolean | null }, group?: string) =>
  api.client.PUT('/v1/payroll/attendance-items/{code}', { params: { path: { code }, query: { pay_group_id: group } }, body });

function open(api: Api, query = '', { codes = ALL, locale }: { codes?: string[]; locale?: 'en' } = {}) {
  window.history.replaceState(null, '', `${LIST}${query}`);
  return renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(codes), ...(locale ? { locale } : {}) });
}
const row = (code: string) => within(document.querySelector<HTMLElement>(`[data-item="${code}"]`)!);
const listed = () => waitFor(() => expect(document.querySelector('[data-item="LATE"]')).not.toBeNull());
const picker = () => screen.findByRole('combobox', { name: 'مجموعة الرواتب' });
const press = (name: string) => screen.getByRole('button', { name });
const sentence = () => plain(document.querySelector('[data-formula-sentence]')?.textContent);
const address = () => window.location.pathname + window.location.search;
type User = ReturnType<typeof open>['user'];
async function addVariable(user: User, name: string) {
  await user.click(press('إضافة متغير'));
  await user.type(await screen.findByRole('combobox', { name: 'ابحث عن متغير' }), `${name}{Enter}`);
}
/** What stands behind the mark beside the name of a row. */
async function behind(user: User, code: string) {
  await user.click(row(code).getByRole('button', { name: /^(معلومات|تنبيه) عن/ }));
  return within(await screen.findByRole('dialog'));
}
async function toBasic(user: User) {
  await user.click(press('إزالة'));
  await addVariable(user, 'الراتب الأساسي');
}

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the list for the company and a pay group', () => {
  it('the whole rule of a missing punch is there for everybody: in the list without the form, and in the form without the way to the settings (q1081-3)', async () => {
    const rule = /^يُخصم اليوم الذي فيه دخول بلا خروج أو العكس/;
    const reader = open(setup(), '', { codes: ['payroll.run.read'] });
    await listed();
    expect((await behind(reader.user, 'MISSING_PUNCH')).getByText(rule)).toBeInTheDocument();
    reader.unmount();
    const writer = open(setup(), '', { codes: ['payroll.run.read', 'payroll.component.manage'] });
    await listed();
    expect(row('MISSING_PUNCH').queryByRole('button', { name: /^(معلومات|تنبيه) عن/ })).toBeNull();
    await writer.user.click(row('MISSING_PUNCH').getByRole('link', { name: /^تعديل/ }));
    expect(await screen.findByText(rule)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'إعدادات الحضور' })).toBeNull();
  });

  it('says what is in force for the group, and which of it is its own', async () => {
    const api = setup();
    await put(api, 'LATE', { expected_version: 0, base: [BASIC], enabled: false }, api.shops.id);
    const { user } = open(api);
    await listed();
    // The formula stands on the form, which the pencil opens.
    expect(row('LATE').getAllByText('معادلة مخصصة').length).toBeGreaterThan(0);
    expect(row('LATE').queryByText(/÷/)).toBeNull();
    expect(row('LATE').getByText('نشطة')).toBeInTheDocument();
    await user.selectOptions(await picker(), 'الفروع');
    await waitFor(() => expect(row('LATE').getByText('غير نشط')).toBeInTheDocument());
    const about = await behind(user, 'LATE');
    expect(about.getByText('إعداد خاص بهذه المجموعة')).toBeInTheDocument();
    expect(about.getByText('التفعيل خاص بهذه المجموعة')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(row('ABSENCE').queryByRole('button', { name: /^(معلومات|تنبيه) عن/ })).toBeNull();
    expect(address()).toBe(`${LIST}&group=${api.shops.id}`);
    await user.click(screen.getByRole('button', { name: 'معلومات عن «خصومات متغيرة»' }));
    expect(await screen.findByText('القائمة واحدة لكل مجموعات الرواتب. التفعيل والإيقاف هنا لهذه المجموعة وحدها.')).toBeInTheDocument();
  });

  it('the tabs stay with the group, also by way of one that is the same for all (q1152-1)', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    for (const [tab, name] of [['additions', 'الأجور المتغيرة'], ['allowances', 'البدلات'], ['deductions', 'الخصومات']]) {
      await user.click(within(screen.getByRole('navigation', { name: 'أقسام الصفحة' })).getByRole('link', { name }));
      await waitFor(() => expect(address()).toBe(`/admin/settings/pay-components?tab=${tab}&group=${api.shops.id}`));
    }
    await listed();
    expect(await picker()).toHaveValue(api.shops.id);
  });

  it('turns lateness off for the group alone and keeps its base', async () => {
    const api = setup();
    await put(api, 'LATE', { expected_version: 0, base: [BASIC] }, api.shops.id);
    api.writes.length = 0;
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await user.click(row('LATE').getByRole('switch'));
    const question = within(await screen.findByRole('dialog'));
    expect(question.getByText(/يسري على مجموعة الرواتب «الفروع» وحدها/)).toBeInTheDocument();
    await user.click(question.getByRole('button', { name: 'إيقاف' }));
    await screen.findByText('أُوقف «تأخير» لمجموعة الرواتب «الفروع».');
    expect(row('LATE').getByText('غير نشط')).toBeInTheDocument();
    expect(api.writes).toEqual([{ path: 'LATE', group: api.shops.id, body: { expected_version: 1, base: [BASIC], enabled: false } }]);
  });

  it('absence has a switch for the company; leave has none that turns', async () => {
    const api = setup();
    const { user } = open(api);
    await listed();
    expect(row('UNPAID_LEAVE').getByRole('switch')).toBeDisabled();
    await user.click(row('ABSENCE').getByRole('switch'));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إيقاف' }));
    await screen.findByText('أُوقف «غياب».');
    expect(api.writes).toEqual([{ path: 'ABSENCE', group: null, body: { expected_version: 0, base: null, enabled: false } }]);
  });

  it('a missing punch is turned on for the group alone, and has a base of its own like the others', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await user.click(row('MISSING_PUNCH').getByRole('switch'));
    await screen.findByText(/^فُعّل «نسيان بصمة» لمجموعة الرواتب «الفروع»\. هذا خصم من الأجر/);
    expect(row('MISSING_PUNCH').getByRole('switch')).toHaveFocus();
    expect(api.writes).toEqual([{ path: 'MISSING_PUNCH', group: api.shops.id, body: { expected_version: 0, base: null, enabled: true } }]);
    expect(row('MISSING_PUNCH').getByRole('link', { name: /تعديل/ })).toHaveAttribute('href', expect.stringContaining('item=MISSING_PUNCH'));
  });

  it('a switch somebody else turned meanwhile is said, and goes through the second time', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await put(api, 'MISSING_PUNCH', { expected_version: 0, base: [BASIC] }, api.shops.id);
    await user.click(row('MISSING_PUNCH').getByRole('switch'));
    const question = within(await screen.findByRole('dialog'));
    expect(await question.findByRole('alert')).toHaveTextContent('غيّر هذا البند قبلك');
    await user.click(question.getByRole('button', { name: 'تفعيل' }));
    await screen.findByText(/^فُعّل «نسيان بصمة» لمجموعة الرواتب «الفروع»\./);
    expect(api.writes.at(-1)?.body).toEqual({ expected_version: 1, base: [BASIC], enabled: true });
  });

  it('offers the company alone where there are no groups of its own; who only reads has no form and sees the formula', async () => {
    const api = setup();
    api.shops.is_default = true;
    const { user } = open(api, '', { codes: ['payroll.run.read'] });
    await listed();
    expect(screen.getByText('ما في هذه الصفحة يسري على كل مجموعات الرواتب.')).toBeInTheDocument();
    expect(within(await picker()).getAllByRole('option').map(({ textContent }) => textContent)).toEqual(['الشركة كلها']);
    expect(row('UNPAID_LEAVE').queryByRole('link')).toBeNull();
    expect(plain((await behind(user, 'UNPAID_LEAVE')).getByText(/÷/).textContent)).toContain('كامل الراتب');
    expect(row('ABSENCE').queryByRole('switch')).toBeNull();
  });

  it('can be read again when the server did not answer', async () => {
    let down = true;
    const api = setup([http.get('*/v1/payroll/attendance-items', () => (down ? HttpResponse.error() : undefined))]);
    const { user } = open(api);
    await screen.findByText('تعذّر قراءة طريقة حساب هذه الخصومات.');
    expect(row('UNPAID_LEAVE').getAllByText('أجر اليوم × عدد الأيام').length).toBeGreaterThan(0);
    down = false;
    await user.click(within(screen.getByText('تعذّر قراءة طريقة حساب هذه الخصومات.').parentElement!).getByRole('button'));
    await waitFor(() => expect(row('UNPAID_LEAVE').getAllByText('معادلة مخصصة').length).toBeGreaterThan(0));
  });
});

describe('minutes, which a pay group turns on by itself too', () => {
  it('over a company that does not take them, in the list', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    expect(row('EARLY_LEAVE').getByRole('switch')).toBeEnabled();
    await user.click(row('EARLY_LEAVE').getByRole('switch'));
    await screen.findByText(/^فُعّل «خروج مبكر» لمجموعة الرواتب «الفروع»\./);
    expect(api.writes).toEqual([{ path: 'EARLY_LEAVE', group: api.shops.id, body: { expected_version: 0, base: null, enabled: true } }]);
  });

  it('and in the form', async () => {
    const api = setup();
    open(api, `&group=${api.shops.id}&item=SHORT_HOURS`);
    expect(within(await screen.findByRole('combobox', { name: 'الخصم' })).getAllByRole('option').map((one) => one.textContent)).toEqual(['مثل الشركة', 'مفعّل', 'موقوف']);
  });

  it('on and without effect (`has_effect`): it is off in the list, with the reason', async () => {
    const api = setup();
    payGroupsOf(api.db).companySource = 'LIVE';
    await put(api, 'MISSING_PUNCH', { expected_version: 0, enabled: true }, api.shops.id);
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    expect(row('MISSING_PUNCH').getByRole('switch')).toBeChecked();
    expect(row('MISSING_PUNCH').getAllByText('غير نشط').length).toBeGreaterThan(0);
    expect((await behind(user, 'MISSING_PUNCH')).getByText(/يحتاج أن يأخذ المسير الحضور من الكشف المؤكد/)).toBeInTheDocument();
    expect(row('LATE').queryByText(/^لا يُخصم الآن/)).toBeNull();
  });
});

describe('the example line in the form', () => {
  const example = () => within(document.querySelector<HTMLElement>('[data-example]')!);
  it('says what a made-up employee would lose, and follows what is typed', async () => {
    const api = setup();
    const { user } = open(api, '&item=UNPAID_LEAVE');
    // (6,000 + 1,500) ÷ 30 × 1 day.
    expect(await screen.findByText(/^يُخصم من الراتب: 250\.00/, {}, { timeout: 3000 })).toBeInTheDocument();
    await user.clear(example().getByRole('textbox', { name: 'عدد الأيام' }));
    await user.type(example().getByRole('textbox', { name: 'عدد الأيام' }), '2');
    expect(await screen.findByText(/^يُخصم من الراتب: 500\.00/, {}, { timeout: 3000 })).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: /^يُحسب بناء على/ }), 'FORMULA');
    await toBasic(user);
    expect(await screen.findByText(/^يُخصم من الراتب: 400\.00/, {}, { timeout: 3000 })).toBeInTheDocument();
    // The formula was without a part in between: what is typed here stays.
    expect(example().getByRole('textbox', { name: 'عدد الأيام' })).toHaveValue('2');
    expect(api.writes).toEqual([]);
  });

  it('asks nothing with a number it cannot use, and says so at the field', async () => {
    const { user } = open(setup(), '&item=LATE');
    await screen.findByText(/^يُخصم من الراتب: /, {}, { timeout: 3000 });
    const hours = example().getByRole('textbox', { name: 'عدد الساعات' });
    await user.clear(hours);
    await user.type(hours, '40');
    expect(hours).toHaveAccessibleDescription('اكتب رقمًا من 1 إلى 31.');
    expect(example().queryByText(/^يُخصم من الراتب/)).toBeNull();
  });

  it('of days, a month has 30 at most', async () => {
    const { user } = open(setup(), '&item=UNPAID_LEAVE');
    await screen.findByText(/^يُخصم من الراتب: /, {}, { timeout: 3000 });
    const days = example().getByRole('textbox', { name: 'عدد الأيام' });
    await user.clear(days);
    await user.type(days, '31');
    expect(days).toHaveAccessibleDescription('اكتب رقمًا من 1 إلى 30.');
  });

  it('leaves housing out while the company switched it off', async () => {
    const api = setup();
    for (const contracts of api.db.people.contracts.values()) for (const contract of contracts) contract.housing_allowance = 0;
    const off = await api.client.PATCH('/v1/payroll/pay-items/{kind}/{code}', { params: { path: { kind: 'ALLOWANCE', code: 'HOUSING' } }, body: { expected_version: 0, stopped: true } });
    expect(off.response.status).toBe(200);
    open(api, '&item=UNPAID_LEAVE');
    // 6,000 ÷ 30 × 1 day.
    expect(await screen.findByText(/^يُخصم من الراتب: 200\.00/, {}, { timeout: 3000 })).toBeInTheDocument();
    expect(example().getAllByRole('textbox')).toHaveLength(2);
  });
});

describe('overtime, on the tab of the additions', () => {
  const ADDITIONS = '/admin/settings/pay-components?tab=additions';
  const openAdditions = (api: Api, query = '', options: Parameters<typeof open>[2] & { extra?: string } = {}) => {
    window.history.replaceState(null, '', `${ADDITIONS}${query}`);
    return renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(options.codes ?? [...ALL, 'time.attendance.read']), ...(options.locale ? { locale: options.locale } : {}) });
  };

  it('shows its formula, for the company and the chosen pay group', async () => {
    const api = setup();
    await put(api, 'OVERTIME', { expected_version: 0, base: [BASIC] }, api.shops.id);
    const { user } = openAdditions(api);
    await waitFor(() => expect(row('OVERTIME').getByRole('link', { name: /^تعديل/ })).toBeInTheDocument());
    expect(row('OVERTIME').getByRole('switch')).toBeDisabled();
    await user.selectOptions(await picker(), api.shops.id);
    await waitFor(() => expect(row('OVERTIME').getByRole('button', { name: 'معلومات عن «وقت إضافي»' })).toBeInTheDocument());
    expect((await behind(user, 'OVERTIME')).getByText('إعداد خاص بهذه المجموعة')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(address()).toBe(`${ADDITIONS}&group=${api.shops.id}`);
    await user.click(screen.getByRole('button', { name: 'معلومات عن «إضافات متغيرة»' }));
    expect(await screen.findByText('القائمة واحدة لكل مجموعات الرواتب. التفعيل والإيقاف هنا لهذه المجموعة وحدها.')).toBeInTheDocument();
  });

  it('its form: the amount, the floor of the law, the policy; saved for the group', async () => {
    const api = setup();
    const { user } = openAdditions(api, `&group=${api.shops.id}&item=OVERTIME`);
    const amount = within(await screen.findByRole('region', { name: 'مبلغ الإضافة المتغيرة' }));
    // The built-in full wage has no floor: its hour follows the company's day for overtime.
    const floor = /^حين تُحسب الساعة الإضافية من أساس غير كامل الراتب فلها حد أدنى نظامي.*على يوم لا يزيد على 8 ساعات/;
    const ofFullWage = /^تُحسب الساعة الآن من كامل الراتب.*«كيف تُحسب الساعة»/;
    expect(amount.getByText(ofFullWage)).toBeInTheDocument();
    expect(amount.queryByText(floor)).toBeNull();
    expect(amount.queryByText(/لا يُخصم أكثر/)).toBeNull();
    expect(screen.getByRole('link', { name: 'سياسة العمل الإضافي' })).toHaveAttribute('href', '/admin/time/policies');
    await user.selectOptions(amount.getByRole('combobox', { name: /^يُحسب بناء على/ }), 'FORMULA');
    await toBasic(user);
    expect(amount.getByText(floor)).toBeInTheDocument();
    expect(amount.queryByText(ofFullWage)).toBeNull();
    expect(sentence()).toContain('((الراتب الأساسي) ÷ أيام الشهر ÷ ساعات اليوم) + (معدل الساعة − 1) × (الراتب الأساسي ÷ أيام الشهر) ÷ ساعات اليوم');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»\. المسيرات المحسوبة/);
    expect(address()).toBe(`${ADDITIONS}&group=${api.shops.id}`);
    expect(api.writes).toEqual([{ path: 'OVERTIME', group: api.shops.id, body: { expected_version: 0, base: [BASIC], formula: null } }]);
  });

  it('who may not change it finds the policy in the list', async () => {
    openAdditions(setup(), '', { codes: ['payroll.run.read', 'time.attendance.read'] });
    await waitFor(() => expect(row('OVERTIME').getByRole('link')).toHaveAttribute('href', '/admin/time/policies'));
  });

  it('is not opened from the tab of the deductions', async () => {
    open(setup(), '&item=OVERTIME');
    expect(await screen.findByText(/^لا يوجد خصم بهذا العنوان/)).toBeInTheDocument();
  });
});

describe('penalties', () => {
  it('start from the basic salary, have no switch, and a change holds for violations recorded from now on', async () => {
    const api = setup();
    const { user } = open(api, '&item=DISCIPLINARY_DEDUCTION', { codes: [...ALL, 'discipline.rule.manage'] });
    const amount = within(await screen.findByRole('region', { name: 'مبلغ الخصم' }));
    expect(sentence()).toContain('(الراتب الأساسي) ÷ أيام الشهر) × عدد الأيام');
    expect(amount.queryByRole('combobox', { name: 'الخصم' })).toBeNull();
    expect(amount.getByText(/الجزاءات المسجّلة قبله تبقى على مبلغها/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'جدول المخالفات والجزاءات' })).toHaveAttribute('href', '/discipline/table');
    await user.click(press('إزالة'));
    await addVariable(user, 'كامل الراتب');
    expect(screen.queryByText(/تحتاج إعادة حساب/)).toBeNull();
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/يسري على المخالفات التي تُسجَّل بعد الآن\.$/);
    expect(api.writes).toEqual([{ path: 'DISCIPLINARY_DEDUCTION', group: null, body: { expected_version: 0, base: [FULL] } }]);
    expect(row('DISCIPLINARY_DEDUCTION').getByRole('switch')).toBeDisabled();
  });
});

describe('the words of the company about one (s3m-1)', () => {
  const field = () => screen.findByLabelText<HTMLTextAreaElement>(/^الوصف/);
  it('are written in the form, shown in the list, and a run is not calculated again for them', async () => {
    const api = setup();
    const { user } = open(api, '&item=LATE');
    expect(await field()).toHaveValue('');
    expect(screen.getByText(/^إن تركته فارغًا ظهر وصفنا الجاهز: دقائق الوصول/)).toBeInTheDocument();
    await user.type(await field(), ' حسب لائحة الشركة ');
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText('حُفظ «تأخير».')).toBeInTheDocument();
    expect(api.writes).toEqual([{ path: 'LATE', group: null, body: { expected_version: 0, base: null, description: 'حسب لائحة الشركة' } }]);
    await waitFor(() => expect(row('LATE').getAllByText('حسب لائحة الشركة').length).toBeGreaterThan(0));
    await user.click(row('LATE').getByRole('link', { name: 'تعديل: تأخير' }));
    await user.clear(await field());
    await user.click(press('حفظ التغييرات'));
    await waitFor(() => expect(row('LATE').getAllByText(/^دقائق الوصول/).length).toBeGreaterThan(0));
    expect(api.writes[1]!.body).toMatchObject({ description: '' });
  });

  it('are the same for a pay group, where they are only read', async () => {
    const api = setup();
    await api.client.PUT('/v1/payroll/attendance-items/{code}', { params: { path: { code: 'LATE' } }, body: { expected_version: 0, description: 'نص الشركة' } });
    api.writes.length = 0;
    const { user } = open(api, `&item=LATE&group=${api.shops.id}`);
    expect(await field()).toHaveValue('نص الشركة');
    expect(await field()).toBeDisabled();
    expect(screen.getByText('لا يُغيّر الوصف هنا، فهو واحد لكل مجموعات الرواتب. يُغيّر من إعداد الشركة.')).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: /^الخصم/ }), 'OFF');
    await user.click(press('حفظ التغييرات'));
    await waitFor(() => expect(api.writes).toHaveLength(1));
    expect(api.writes[0]!.body).not.toHaveProperty('description');
  });

  it('too long, or refused by the server: said at the field, and nothing is lost', async () => {
    const api = setup([http.put(ITEM, () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'description', code: 'INVALID_VALUE' }] } }, { status: 400 }))]);
    const { user } = open(api, '&item=LATE');
    await user.click(await field());
    await user.paste('ا'.repeat(501));
    await user.click(press('حفظ التغييرات'));
    expect(await field()).toHaveAccessibleDescription(/الوصف طويل/);
    expect(api.writes).toEqual([]);
    await user.clear(await field());
    await user.type(await field(), 'نص');
    await user.click(press('حفظ التغييرات'));
    await waitFor(async () => expect(await field()).toHaveAccessibleDescription(/لا يمكن حفظ هذا الوصف/));
    expect(await field()).toHaveValue('نص');
  });
});

describe('the form of one', () => {
  it('writes the base, shows the fixed part around it, and saves for the company', async () => {
    const api = setup();
    const { user } = open(api);
    await listed();
    await user.click(row('UNPAID_LEAVE').getByRole('link', { name: 'تعديل: إجازة غير مدفوعة' }));
    await screen.findByRole('region', { name: 'مبلغ الخصم' });
    for (const name of screen.getAllByLabelText(/^الاسم/)) expect(name).toBeDisabled();
    expect(sentence()).toContain('((كامل الراتب) ÷ أيام الشهر) × عدد الأيام');
    await toBasic(user);
    expect(sentence()).toContain('((الراتب الأساسي) ÷ أيام الشهر) × عدد الأيام');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «إجازة غير مدفوعة»/);
    expect(address()).toBe(LIST);
    expect(api.writes).toEqual([{ path: 'UNPAID_LEAVE', group: null, body: { expected_version: 0, base: [BASIC] } }]);
  });

  it('a group follows the company until it has a base of its own, and can go back to it', async () => {
    const api = setup();
    const group = `&group=${api.shops.id}`;
    const { user } = open(api, `${group}&item=LATE`);
    const way = await screen.findByRole('combobox', { name: /^يُحسب بناء على/ });
    expect(way).toHaveDisplayValue('مثل الشركة');
    expect(screen.getByText('يسري على مجموعة الرواتب: الفروع')).toBeInTheDocument();
    await user.selectOptions(way, 'معادلة مخصصة');
    await toBasic(user);
    await user.selectOptions(screen.getByRole('combobox', { name: 'الخصم' }), 'موقوف');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «تأخير»/);
    expect(address()).toBe(`${LIST}${group}`);
    expect(api.writes.at(-1)).toEqual({ path: 'LATE', group: api.shops.id, body: { expected_version: 0, base: [BASIC], enabled: false } });
    await listed();
    await user.click(row('LATE').getByRole('link'));
    await user.selectOptions(await screen.findByRole('combobox', { name: /^يُحسب بناء على/ }), 'مثل الشركة');
    await waitFor(() => expect(sentence()).toContain('كامل الراتب'));
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «تأخير»/);
    expect(api.writes.at(-1)?.body).toEqual({ expected_version: 1, base: null, enabled: false });
  });

  it('of somebody faster: what is saved now is said, what was typed stays, and the second save goes through', async () => {
    const api = setup();
    const { user } = open(api, '&item=ABSENCE');
    await screen.findByRole('region', { name: 'مبلغ الخصم' });
    await toBasic(user);
    await put(api, 'ABSENCE', { expected_version: 0, base: [FULL, { type: 'OPERATOR', name: 'MINUS' }, BASIC], enabled: false });
    await user.click(press('حفظ التغييرات'));
    const alert = await screen.findByText(/غيّر هذا الخصم قبلك/);
    expect(plain(alert.textContent)).toContain('كامل الراتب − الراتب الأساسي');
    expect(alert).toHaveTextContent('(موقوف)');
    expect(sentence()).toContain('((الراتب الأساسي) ÷');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «غياب»/);
    // The switch he turned stays as he turned it.
    expect(api.writes.at(-1)?.body).toEqual({ expected_version: 1, base: [BASIC], enabled: false });
  });

  it('a lost answer is looked up: saved', async () => {
    let real = false;
    const api: Api = setup([
      http.put(ITEM, async () => {
        if (real) return undefined;
        real = true;
        await put(api, 'ABSENCE', { expected_version: 0, base: [BASIC] });
        return HttpResponse.error();
      }),
    ]);
    const { user } = open(api, '&item=ABSENCE');
    await screen.findByRole('region', { name: 'مبلغ الخصم' });
    await toBasic(user);
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «غياب»/);
  });

  it('an empty base is refused at the field, and a problem of the server stands there too', async () => {
    const api = setup([http.put(ITEM, () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'base.0', code: 'ITEM_OFF' }] } }, { status: 400 }))]);
    const { user } = open(api, '&item=LATE');
    await screen.findByRole('region', { name: 'مبلغ الخصم' });
    await user.click(press('إزالة'));
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText('المعادلة فارغة.')).toBeInTheDocument();
    expect(api.writes).toEqual([]);
    // The field takes the focus a frame later.
    await waitFor(() => expect(screen.getByRole('textbox', { name: /^المعادلة/ })).toHaveFocus());
    await new Promise((done) => requestAnimationFrame(done));
    await addVariable(user, 'الراتب الأساسي');
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText(/هذا البند موقوف/)).toBeInTheDocument();
  });

  it('a group that is not there any more: back to the list, and said', async () => {
    const api = setup([http.put(ITEM, () => HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'x', request_id: 'r', details: [] } }, { status: 404 }))]);
    const { user } = open(api, `&group=${api.shops.id}&item=ABSENCE`);
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الخصم' }), 'موقوف');
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText('مجموعة الرواتب غير موجودة الآن، فلم يُحفظ شيء.')).toBeInTheDocument();
  });

  it('"cancel" goes back to the same group and pencil without a question, a link asks', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await user.click(row('LATE').getByRole('link'));
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الخصم' }), 'موقوف');
    await user.click(screen.getByRole('link', { name: 'العودة إلى الخصومات' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' })).getAllByRole('button', { name: 'ابقَ في الصفحة' })[0]!);
    await user.click(press('إلغاء'));
    await waitFor(() => expect(row('LATE').getByRole('link')).toHaveFocus());
    expect(address()).toBe(`${LIST}&group=${api.shops.id}`);
    expect(api.writes).toEqual([]);
  });

  it('is not for who may not change it', async () => {
    open(setup(), '&item=LATE', { codes: ['payroll.run.read'] });
    expect(await screen.findByRole('heading', { name: /صلاحية/ })).toBeInTheDocument();
  });

  it('reads in English', async () => {
    const api = setup();
    open(api, `&group=${api.shops.id}&item=SICK_LEAVE_REDUCED`, { locale: 'en' });
    expect(await screen.findByRole('region', { name: 'Deduction amount' })).toBeInTheDocument();
    expect(screen.getByText('Holds for the pay group: Shops')).toBeInTheDocument();
    await waitFor(() => expect(sentence()).toContain('(((Full wage) ÷ Days of the month) × Value) × Multiplier'));
    // Leave has no switch.
    expect(screen.queryByRole('combobox', { name: 'Deduction' })).toBeNull();
  });
});

const LISTS = '*/v1/payroll/attendance-items';
const effects = () => plain(document.querySelector('[data-effects]')?.textContent);

describe('what a change does, before it is saved', () => {
  it('the switch of a group: the legal basis, that it leaves the company, confirmed months, and the runs', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}&item=MISSING_PUNCH`);
    const take = await screen.findByRole('combobox', { name: 'الخصم' });
    expect(document.querySelector('[data-effects]')).toBeNull();
    await user.selectOptions(take, 'مفعّل');
    expect(effects()).toContain('تحقق من سنده النظامي');
    expect(effects()).toContain('قُرر في كشف الحضور المؤكد أن الموظف لم يعمل يومها');
    expect(effects()).toContain('«الفروع» وحدها، ولا يتغيّر بعدها إذا تغيّر إعداد الشركة');
    expect(effects()).toContain('أُكد كشفه');
    expect(effects()).toContain('تحتاج إعادة حساب');
    await user.selectOptions(take, 'موقوف');
    expect(effects()).not.toContain('سنده النظامي');
    expect(effects()).toContain('هو لا يُخصم الآن');
    expect(effects()).toContain('الشهر الذي أُكد كشفه يبقى على ما أُكد به');
    await user.selectOptions(take, 'مثل الشركة');
    expect(document.querySelector('[data-effects]')).toBeNull();
  });

  it('says that it stays idle while the runs of the group take nothing from attendance', async () => {
    const api = setup();
    payGroupsOf(api.db).companySource = 'NONE';
    const { user } = open(api, `&group=${api.shops.id}&item=ABSENCE`);
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الخصم' }), 'موقوف');
    await waitFor(() => expect(effects()).toContain('لا يُخصم الآن، لأن الحضور لا يؤثر على الراتب.'));
  });

  it('back to the company: what the company does now', async () => {
    const api = setup();
    await put(api, 'ABSENCE', { expected_version: 0, enabled: false }, api.shops.id);
    const { user } = open(api, `&group=${api.shops.id}&item=ABSENCE`);
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الخصم' }), 'مثل الشركة');
    expect(effects()).toContain('تتبع مجموعة الرواتب «الفروع» إعداد الشركة، وهو الآن مفعّل');
    expect(effects()).toContain('سنده النظامي');
  });

  it('a confirmed month keeps what it was confirmed with; absence and live attendance have no such month', () => {
    const t = (key: string) => key.replace('paySettings.items.', '');
    const said = (change: Partial<SwitchChange>) => switchEffects(t as Parameters<typeof switchEffects>[0], { code: 'LATE', was: false, on: false, group: 'Shops', hasEffect: true, source: 'CONFIRMED_SHEET', ...change });
    expect(said({ was: true })).toEqual(['turn.offEffect.stays', 'turn.onlyGroup', 'turn.confirmedSheet', 'turn.reach.runs']);
    expect(said({ on: true, asCompany: true, source: undefined })).toEqual(['turn.LATE', 'turn.asCompanyOn', 'turn.confirmedSheet', 'turn.reach.runs']);
    expect(said({ asCompany: true })).toEqual(['turn.offEffect.nothing', 'turn.asCompanyOff', 'turn.confirmedSheet', 'turn.reach.runs']);
    expect(said({ code: 'EARLY_LEAVE', on: true, hasEffect: false, source: 'LIVE' })).toEqual(['turn.EARLY_LEAVE', 'waits.sheet', 'turn.onlyGroup', 'turn.reach.runs']);
    // Of the company another group may differ; a server that does not say `has_effect` is not read as "no effect".
    expect(said({ code: 'EARLY_LEAVE', on: true, group: null, hasEffect: false, source: 'LIVE' })).toEqual(['turn.EARLY_LEAVE', 'waits.sheet', 'waits.groups', 'turn.everyone', 'turn.reach.runs']);
    expect(said({ was: true, hasEffect: undefined })).toEqual(['turn.offEffect.stays', 'turn.onlyGroup', 'turn.confirmedSheet', 'turn.reach.runs']);
    expect(said({ code: 'ABSENCE', group: null })).toEqual(['turn.offEffect.nothing', 'turn.everyone', 'turn.reach.runs']);
    expect(said({ source: 'LIVE', was: true })).toEqual(['turn.offEffect.stays', 'turn.onlyGroup', 'turn.reach.runs']);
  });

  it('a changed base: which runs are calculated again', async () => {
    const { user } = open(setup(), '&item=ABSENCE');
    await screen.findByRole('region', { name: 'مبلغ الخصم' });
    expect(screen.queryByText(/تحتاج إعادة حساب/)).toBeNull();
    await toBasic(user);
    expect(screen.getByText(/تحتاج إعادة حساب/)).toBeInTheDocument();
  });
});

it('after a lost answer that was saved all the same, another choice stays, blames nobody and is saved', async () => {
  let lost = false;
  let down = false;
  const api: Api = setup([
    http.put(ITEM, async () => {
      if (lost) return undefined;
      lost = true;
      await put(api, 'ABSENCE', { expected_version: 0, base: null, enabled: false }, api.shops.id);
      down = true;
      return HttpResponse.error();
    }),
    http.get(LISTS, () => (down ? HttpResponse.error() : undefined)),
  ]);
  const { user } = open(api, `&group=${api.shops.id}&item=ABSENCE`);
  const take = await screen.findByRole('combobox', { name: 'الخصم' });
  await user.selectOptions(take, 'موقوف');
  await user.click(press('حفظ التغييرات'));
  await screen.findByText(/لا نعرف هل حُفظ التغيير/);
  down = false;
  await user.selectOptions(take, 'مثل الشركة');
  await user.click(press('حفظ التغييرات'));
  const alert = await screen.findByText(/لم تُحفظ هذه المحاولة/);
  expect(alert).toHaveTextContent('(موقوف)');
  expect(screen.queryByText(/شخصًا آخر/)).toBeNull();
  expect(take).toHaveDisplayValue('مثل الشركة');
  await user.click(press('حفظ التغييرات'));
  await screen.findByText(/^حُفظ «غياب»/);
  expect(api.writes.at(-1)?.body).toEqual({ expected_version: 1, base: null, enabled: null });
});

describe('the pay group of the address', () => {
  const GONE = 'مجموعة الرواتب التي في الرابط غير موجودة أو موقوفة. المعروض الآن هو ما يسري على الشركة.';
  it.each([
    ['deleted', '', () => '00000000-0000-4000-8000-00000000dead'],
    ['deleted, with a form', '&item=LATE', () => '00000000-0000-4000-8000-00000000dead'],
    ['stopped', '', (api: Api) => addPayGroup(api.db, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'قديمة', active: false }).id],
    ['stopped, with a form', '&item=LATE', (api: Api) => addPayGroup(api.db, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'قديمة', active: false }).id],
  ])('%s: it is said, and the company is shown', async (_, item, idOf) => {
    const api = setup();
    open(api, `&group=${idOf(api)}${item}`);
    expect(await screen.findByText(GONE)).toBeInTheDocument();
    await listed();
    expect(address()).toBe(LIST);
    expect(await picker()).toHaveDisplayValue('الشركة كلها');
  });

  it('while the groups load nothing is said about all of them', async () => {
    let go = () => {};
    const api = setup([http.get('*/v1/payroll/pay-groups', () => new Promise<undefined>((done) => (go = () => done(undefined))))]);
    open(api);
    await listed();
    expect(screen.getByText('جارٍ تحميل مجموعات الرواتب…')).toBeInTheDocument();
    expect(screen.queryByText('ما في هذه الصفحة يسري على كل مجموعات الرواتب.')).toBeNull();
    go();
    expect(await picker()).toBeInTheDocument();
  });
});

describe('a stored base the server no longer takes, while only the switch is turned', () => {
  const refusal = http.put(ITEM, () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'base.0', code: 'ITEM_OFF' }] } }, { status: 400 }));

  it('in the list: the message leads to the form', async () => {
    const api = setup([refusal]);
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await user.click(row('ABSENCE').getByRole('switch'));
    const question = within(await screen.findByRole('dialog'));
    await user.click(question.getByRole('button', { name: 'إيقاف' }));
    const alert = within(await question.findByRole('alert'));
    expect(alert.getByText(/المعادلة المحفوظة لهذا الخصم لم تعد مقبولة/)).toBeInTheDocument();
    await user.click(alert.getByRole('link', { name: 'فتح نموذج «غياب»' }));
    expect(await screen.findByRole('region', { name: 'مبلغ الخصم' })).toBeInTheDocument();
    expect(address()).toBe(`${LIST}&group=${api.shops.id}&item=ABSENCE`);
  });

  it('in the form: the problem stands at the formula, and above', async () => {
    const api = setup([refusal]);
    await put(createdWithoutRefusal(api), 'LATE', { expected_version: 0, base: [BASIC] }, api.shops.id);
    const { user } = open(api, `&group=${api.shops.id}&item=LATE`);
    await user.selectOptions(await screen.findByRole('combobox', { name: 'الخصم' }), 'موقوف');
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText(/هذا البند موقوف/)).toBeInTheDocument();
    expect(screen.getByText('راجع الحقول المحددة قبل الحفظ.')).toBeInTheDocument();
  });
});
/** The same company, before the server refused anything. */
const createdWithoutRefusal = (api: Api): Api => ({ ...api, client: createMockApiClient(createPayrollHandlers(api.db)) });

it('an allowance a base names cannot be turned off, and the deduction is named', async () => {
  const api = setup();
  await put(api, 'LATE', { expected_version: 0, base: [{ type: 'ITEM', code: 'PAY_READY_FOOD' }] });
  window.history.replaceState(null, '', '/admin/settings/pay-components?tab=allowances');
  const { user } = renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(ALL) });
  await waitFor(() => expect(document.querySelector('[data-item="PAY_READY_FOOD"]')).not.toBeNull());
  await user.click(row('PAY_READY_FOOD').getByRole('switch'));
  const question = within(await screen.findByRole('dialog'));
  await waitFor(() => expect(plain(question.getByRole('alert').textContent)).toContain('«تأخير»'));
});
