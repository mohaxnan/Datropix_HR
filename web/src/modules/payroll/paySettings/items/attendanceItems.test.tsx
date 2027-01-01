import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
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
async function toBasic(user: User) {
  await user.click(press('إزالة'));
  await addVariable(user, 'الراتب الأساسي');
}

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the list for the company and a pay group', () => {
  it('says what is in force for the group, and which of it is its own', async () => {
    const api = setup();
    await put(api, 'LATE', { expected_version: 0, base: [BASIC], enabled: false }, api.shops.id);
    const { user } = open(api);
    await listed();
    expect(plain(row('LATE').getAllByText(/÷/)[0]!.textContent)).toContain('الأجر الكامل');
    expect(row('LATE').getByText('نشطة')).toBeInTheDocument();
    await user.selectOptions(await picker(), 'الفروع');
    await waitFor(() => expect(document.querySelector('[data-item="LATE"]')?.textContent).toContain('الراتب الأساسي'));
    expect(row('LATE').getByText('غير نشط')).toBeInTheDocument();
    expect(row('LATE').getAllByText('إعداد خاص بهذه المجموعة').length).toBeGreaterThan(0);
    expect(row('LATE').getAllByText('التفعيل خاص بهذه المجموعة').length).toBeGreaterThan(0);
    expect(row('ABSENCE').queryByText('إعداد خاص بهذه المجموعة')).toBeNull();
    expect(address()).toBe(`${LIST}&group=${api.shops.id}`);
    expect(screen.getByText('هذه القائمة واحدة لكل مجموعات الرواتب.')).toBeInTheDocument();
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
    await screen.findByText('أُوقف «خصم التأخير».');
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
    await screen.findByText('أُوقف «خصم الغياب».');
    expect(api.writes).toEqual([{ path: 'ABSENCE', group: null, body: { expected_version: 0, base: null, enabled: false } }]);
  });

  it('a missing punch is turned on for the group alone, and has a base of its own like the others', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await user.click(row('MISSING_PUNCH').getByRole('switch'));
    const question = within(await screen.findByRole('dialog'));
    expect(question.getByText(/قُرر في كشف الحضور المؤكد أن الموظف لم يعمل يومها/)).toBeInTheDocument();
    await user.click(question.getByRole('button', { name: 'تفعيل' }));
    await screen.findByText('فُعّل «خصم البصمة الناقصة».');
    expect(api.writes).toEqual([{ path: 'MISSING_PUNCH', group: api.shops.id, body: { expected_version: 0, base: null, enabled: true } }]);
    expect(row('MISSING_PUNCH').getByRole('link', { name: /تعديل/ })).toHaveAttribute('href', expect.stringContaining('item=MISSING_PUNCH'));
  });

  it('a switch somebody else turned meanwhile is said, and goes through the second time', async () => {
    const api = setup();
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await user.click(row('MISSING_PUNCH').getByRole('switch'));
    const question = within(await screen.findByRole('dialog'));
    await put(api, 'MISSING_PUNCH', { expected_version: 0, base: [BASIC] }, api.shops.id);
    await user.click(question.getByRole('button', { name: 'تفعيل' }));
    expect(await question.findByRole('alert')).toHaveTextContent('غيّر هذا البند قبلك');
    await user.click(question.getByRole('button', { name: 'تفعيل' }));
    await screen.findByText('فُعّل «خصم البصمة الناقصة».');
    expect(api.writes.at(-1)?.body).toEqual({ expected_version: 1, base: [BASIC], enabled: true });
  });

  it('has no picker in a company without groups of its own, and no form for who only reads', async () => {
    const api = setup();
    api.shops.is_default = true;
    open(api, '', { codes: ['payroll.run.read'] });
    await listed();
    expect(screen.getByText('ما في هذه الصفحة يسري على كل مجموعات الرواتب.')).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'مجموعة الرواتب' })).toBeNull();
    expect(row('UNPAID_LEAVE').queryByRole('link')).toBeNull();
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

describe('minutes, which a pay group cannot turn on by itself', () => {
  const WHY = /لا يُفعّل هذا الخصم لمجموعة وحدها/;
  const choices = async () => within(await screen.findByRole('combobox', { name: 'الخصم' })).getAllByRole('option').map((one) => one.textContent);

  it('the company does not take them: no switch to press in the list, and why', async () => {
    const api = setup();
    open(api, `&group=${api.shops.id}`);
    await listed();
    for (const code of ['EARLY_LEAVE', 'SHORT_HOURS']) {
      expect(row(code).getByRole('switch')).toBeDisabled();
      expect(row(code).getAllByText(WHY).length).toBeGreaterThan(0);
    }
    for (const code of ['LATE', 'MISSING_PUNCH', 'ABSENCE']) {
      expect(row(code).getByRole('switch')).toBeEnabled();
      expect(row(code).queryByText(WHY)).toBeNull();
    }
  });

  it('the company takes them and the group does not: "on" is to follow the company again', async () => {
    const api = setup();
    await put(api, 'LATE', { expected_version: 0, base: [BASIC], enabled: false }, api.shops.id);
    api.writes.length = 0;
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await waitFor(() => expect(row('LATE').getByRole('switch')).toBeEnabled());
    await user.click(row('LATE').getByRole('switch'));
    const question = within(await screen.findByRole('dialog'));
    expect(question.getByText(/«الفروع» إعداد الشركة، وهو الآن مفعّل/)).toBeInTheDocument();
    await user.click(question.getByRole('button', { name: 'تفعيل' }));
    await screen.findByText('فُعّل «خصم التأخير».');
    expect(api.writes).toEqual([{ path: 'LATE', group: api.shops.id, body: { expected_version: 1, base: [BASIC], enabled: null } }]);
    expect(row('LATE').queryByText('التفعيل خاص بهذه المجموعة')).toBeNull();
  });

  it('the company stopped taking them meanwhile: that is said, not "turned on"', async () => {
    const api = setup();
    await put(api, 'LATE', { expected_version: 0, enabled: false }, api.shops.id);
    const { user } = open(api, `&group=${api.shops.id}`);
    await listed();
    await waitFor(() => expect(row('LATE').getByRole('switch')).toBeEnabled());
    await user.click(row('LATE').getByRole('switch'));
    const question = within(await screen.findByRole('dialog'));
    api.db.payItems.minutes.set('LATE', false);
    await user.click(question.getByRole('button', { name: 'تفعيل' }));
    expect(await screen.findByText(/إعداد الشركة، وهو الآن موقوف/)).toBeInTheDocument();
    expect(screen.queryByText(/^فُعّل/)).toBeNull();
    expect(row('LATE').getByRole('switch')).toBeDisabled();
  });

  it('the form offers "as the company" and "off", with the reason; the others keep "on"', async () => {
    const api = setup();
    const page = open(api, `&group=${api.shops.id}&item=SHORT_HOURS`);
    expect(await choices()).toEqual(['مثل الشركة', 'موقوف']);
    expect(screen.getByRole('combobox', { name: 'الخصم' })).toHaveAccessibleDescription(WHY);
    page.unmount();
    open(api, `&group=${api.shops.id}&item=MISSING_PUNCH`);
    expect(await choices()).toEqual(['مثل الشركة', 'مفعّل', 'موقوف']);
    expect(screen.queryByText(WHY)).toBeNull();
  });

  it('the server refuses "on" for them', async () => {
    const api = setup();
    const { error } = await put(api, 'LATE', { expected_version: 0, enabled: true }, api.shops.id);
    expect(error?.error.details).toEqual([{ field: 'enabled', code: 'NOT_OFFERED' }]);
  });
});

describe('the form of one', () => {
  it('writes the base, shows the fixed part around it, and saves for the company', async () => {
    const api = setup();
    const { user } = open(api);
    await listed();
    await user.click(row('UNPAID_LEAVE').getByRole('link', { name: 'تعديل: إجازة بدون راتب' }));
    await screen.findByRole('region', { name: 'مبلغ الخصم' });
    for (const name of screen.getAllByLabelText(/^الاسم/)) expect(name).toBeDisabled();
    expect(sentence()).toContain('((الأجر الكامل) ÷ أيام الشهر) × عدد الأيام');
    await toBasic(user);
    expect(sentence()).toContain('((الراتب الأساسي) ÷ أيام الشهر) × عدد الأيام');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «إجازة بدون راتب»/);
    expect(address()).toBe(LIST);
    expect(api.writes).toEqual([{ path: 'UNPAID_LEAVE', group: null, body: { expected_version: 0, base: [BASIC] } }]);
    await waitFor(() => expect(document.querySelector('[data-item="UNPAID_LEAVE"]')?.textContent).toContain('الراتب الأساسي'));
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
    await screen.findByText(/^حُفظ «خصم التأخير»/);
    expect(address()).toBe(`${LIST}${group}`);
    expect(api.writes.at(-1)).toEqual({ path: 'LATE', group: api.shops.id, body: { expected_version: 0, base: [BASIC], enabled: false } });
    await listed();
    await user.click(row('LATE').getByRole('link'));
    await user.selectOptions(await screen.findByRole('combobox', { name: /^يُحسب بناء على/ }), 'مثل الشركة');
    await waitFor(() => expect(sentence()).toContain('الأجر الكامل'));
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «خصم التأخير»/);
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
    expect(plain(alert.textContent)).toContain('الأجر الكامل − الراتب الأساسي');
    expect(alert).toHaveTextContent('(موقوف)');
    expect(sentence()).toContain('((الراتب الأساسي) ÷');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «خصم الغياب»/);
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
    await screen.findByText(/^حُفظ «خصم الغياب»/);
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

const SETTINGS_OF_GROUP = '*/v1/payroll/pay-groups/:id/settings';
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
    expect(effects()).toContain('شهر أُكد كشفه');
    expect(effects()).toContain('تحتاج إعادة حساب');
    await user.selectOptions(take, 'موقوف');
    expect(effects()).not.toContain('سنده النظامي');
    // A month confirmed while the company deducted it does change.
    expect(effects()).not.toContain('هو لا يُخصم الآن');
    expect(effects()).toContain('يتوقف الخصم عنه');
    expect(effects()).toContain('يسري أيضًا على شهر أُكد كشفه');
    await user.selectOptions(take, 'مثل الشركة');
    expect(document.querySelector('[data-effects]')).toBeNull();
  });

  it('says that it stays idle while the runs of the group take nothing from attendance', async () => {
    const api = setup([http.get(SETTINGS_OF_GROUP, () => HttpResponse.json({ attendance_source: 'NONE', company_attendance_source: 'CONFIRMED_SHEET' }))]);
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

  describe('a month confirmed under another rule of the company than that of today', () => {
    const t = (key: string) => key.replace('paySettings.items.', '');
    const said = (change: Partial<SwitchChange>) => switchEffects(t as Parameters<typeof switchEffects>[0], { code: 'LATE', was: false, on: false, group: 'Shops', source: 'CONFIRMED_SHEET', ...change });

    it('the group off, the company off since: following the company takes it again there, and is not called a change for nobody', () => {
      for (const source of ['CONFIRMED_SHEET', undefined]) {
        expect(said({ asCompany: true, source })).toEqual(['turn.asCompanyOff', 'turn.asCompanySheet', 'turn.reach.runs']);
      }
    });

    it('the group follows, the company off since: turning it off stops a deduction there', () => {
      expect(said({})).toEqual(['turn.offEffect.stays', 'turn.onlyGroup', 'turn.onlyGroupSheet', 'turn.reach.runs']);
    });

    it('the company on now, off at the confirmation: following it leaves that month without', () => {
      expect(said({ on: true, asCompany: true })).toEqual(['turn.LATE', 'turn.asCompanyOn', 'turn.asCompanySheet', 'turn.reach.runs']);
    });

    it('nobody\'s pay changes only where nothing is taken from attendance for it, and for absence', () => {
      expect(said({ source: 'NONE' })[0]).toBe('turn.offEffect.nothing');
      expect(said({ code: 'EARLY_LEAVE', source: 'LIVE', asCompany: true })).toEqual(['turn.offEffect.nothing', 'waits.sheet', 'turn.asCompanyOff', 'turn.reach.runs']);
      expect(said({ code: 'ABSENCE' })[0]).toBe('turn.offEffect.nothing');
      // Live attendance has no confirmed sheet.
      expect(said({ source: 'LIVE', asCompany: true })).toEqual(['turn.asCompanyOff', 'turn.reach.runs']);
    });

    it('is said in the form of the group', async () => {
      const api = setup();
      await put(api, 'MISSING_PUNCH', { expected_version: 0, enabled: false }, api.shops.id);
      const { user } = open(api, `&group=${api.shops.id}&item=MISSING_PUNCH`);
      await user.selectOptions(await screen.findByRole('combobox', { name: 'الخصم' }), 'مثل الشركة');
      expect(effects()).toContain('الشهر الذي أُكد كشفه يأخذ القاعدة التي أُكد بها، وقد تختلف عن إعداد الشركة اليوم');
      expect(effects()).not.toContain('هو لا يُخصم الآن');
    });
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
  await screen.findByText(/^حُفظ «خصم الغياب»/);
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
    await user.click(alert.getByRole('link', { name: 'فتح نموذج «خصم الغياب»' }));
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
  await user.click(question.getByRole('button', { name: 'إيقاف' }));
  await waitFor(() => expect(plain(question.getByRole('alert').textContent)).toContain('«خصم التأخير»'));
});
