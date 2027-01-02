import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup } from '@/mocks/payGroupsMock';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';
import type { FormulaPart } from '../../formula/formulaModel';

// The whole formula of overtime (T-0280 S3n), against the mock of `attendance_items.rs` and of the company settings.
vi.setConfig({ testTimeout: 30_000 });

const ALL = ['payroll.run.read', 'payroll.component.manage', 'platform.settings.read', 'platform.settings.update', 'time.attendance.read'];
const PAGE = '/admin/settings/pay-components?tab=additions';
const KEY = 'payroll.overtime_whole_formula';
const variable = (key: string): FormulaPart => ({ type: 'VARIABLE', key });
const number = (value: string): FormulaPart => ({ type: 'NUMBER', value });
const sign = (name: 'PLUS' | 'TIMES' | 'MORE_OR_EQUAL'): FormulaPart => ({ type: 'OPERATOR', name });
/** The hours at a fixed 20 riyals. */
const TWENTY: FormulaPart[] = [variable('HOURS'), sign('TIMES'), number('20')];
const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069]/g, '');

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  const shops = addPayGroup(db, { legal_entity_id: MOCK_LEGAL_ENTITIES[0]!.id, name_ar: 'الفروع', name_en: 'Shops' });
  const writes: Array<{ group: string | null; body: unknown }> = [];
  const spy = http.put('*/v1/payroll/attendance-items/:code', async ({ request }) => {
    writes.push({ group: new URL(request.url).searchParams.get('pay_group_id'), body: await request.clone().json() });
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createSettingsHandlers({ payItems: db.payItems }), ...createPayrollHandlers(db)]);
  return { db, shops, writes, client };
}
type Api = ReturnType<typeof setup>;
const turn = (api: Api, value: boolean) => api.client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: KEY, value }] } });
async function put(api: Api, body: { expected_version: number; base?: FormulaPart[] | null; formula?: FormulaPart[] | null }, group?: string) {
  const { error } = await api.client.PUT('/v1/payroll/attendance-items/{code}', { params: { path: { code: 'OVERTIME' }, query: { pay_group_id: group } }, body });
  expect(error).toBeUndefined();
  api.writes.length = 0;
}
/** It was written while it could be, and then the company switched that off. */
async function keptFormula(api: Api, group?: string) {
  await turn(api, true);
  await put(api, { expected_version: 0, formula: TWENTY }, group);
  await turn(api, false);
}
function open(api: Api, query = '&item=OVERTIME', locale?: 'en') {
  window.history.replaceState(null, '', `${PAGE}${query}`);
  return renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(ALL), ...(locale ? { locale } : {}) });
}
type User = ReturnType<typeof open>['user'];
const way = () => screen.findByRole('combobox', { name: /^يُحسب بناء على/ });
const options = async () => within(await way()).getAllByRole('option').map((one) => one.textContent);
const press = (name: string) => screen.getByRole('button', { name });
const box = () => screen.getByRole('textbox', { name: /^المعادلة/ });
const chips = () => [...document.querySelectorAll('[data-part]')].map((one) => one.textContent);
const sentence = () => plain(document.querySelector('[data-formula-sentence]')?.textContent);
async function pick(user: User, list: 'متغير' | 'دالة', name: string) {
  await user.click(press(`إضافة ${list}`));
  await user.type(await screen.findByRole('combobox', { name: `ابحث عن ${list}` }), `${name}{Enter}`);
  await waitFor(() => expect(box()).toHaveFocus());
}

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the whole formula of overtime', () => {
  it('is not offered while the company did not switch it on', async () => {
    open(setup());
    expect(await options()).toEqual(['معادلة مخصصة']);
    expect(screen.queryByRole('button', { name: 'إضافة دالة' })).toBeNull();
    expect(screen.getByText(/تكتبه هنا وحده، وبقية المعادلة ثابتة/)).toBeInTheDocument();
  });

  it('starts from the formula in force, and is written with functions, conditions and comparisons', async () => {
    const api = setup();
    await turn(api, true);
    const { user } = open(api);
    await user.selectOptions(await way(), 'كتابة المعادلة كاملة');
    expect(await options()).toEqual(['تغيير أساس الساعة فقط', 'كتابة المعادلة كاملة']);
    expect(chips().join(' ')).toBe('( ( ( كامل الراتب ) ÷ أيام الشهر ÷ ساعات اليوم ) + ( معدل الساعة − 1 ) × ( الراتب الأساسي ÷ أيام الشهر ) ÷ ساعات اليوم ) × عدد الساعات');
    expect(screen.getByText(/^أيًا كانت المعادلة، فللساعة الإضافية حد أدنى نظامي.*قسيمة الراتب/)).toBeInTheDocument();
    await user.click(press('إزالة'));
    await pick(user, 'دالة', 'IF');
    // The cursor stands between the brackets of the function.
    expect(chips()).toEqual(['إذا', '(', ')']);
    await pick(user, 'متغير', 'عدد الساعات');
    await user.keyboard('>=10,30,max(20)');
    await user.keyboard('{End}*');
    await pick(user, 'متغير', 'عدد الساعات');
    expect(sentence()).toContain('إذا(عدد الساعات ≥ 10، 30، الأعلى من(20)) × عدد الساعات');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»\. المسيرات المحسوبة/);
    const [opens, close, comma]: [FormulaPart, FormulaPart, FormulaPart] = [{ type: 'OPEN' }, { type: 'CLOSE' }, { type: 'COMMA' }];
    expect(api.writes).toEqual([
      {
        group: null,
        body: {
          expected_version: 0,
          base: null,
          formula: [{ type: 'FUNCTION', name: 'IF' }, opens, variable('HOURS'), sign('MORE_OR_EQUAL'), number('10'), comma, number('30'), comma, { type: 'FUNCTION', name: 'MAX' }, opens, number('20'), close, close, sign('TIMES'), variable('HOURS')],
        },
      },
    ]);
  });

  it('of letters that are no function nothing is kept, and that is said', async () => {
    const api = setup();
    await turn(api, true);
    const { user } = open(api);
    await user.selectOptions(await way(), 'كتابة المعادلة كاملة');
    await user.click(press('إزالة'));
    await user.click(box());
    await user.keyboard('x');
    expect(box()).toHaveValue('');
    expect(screen.getAllByText(/أسماء الدوال بالإنجليزية فقط/).length).toBeGreaterThan(0);
    await user.keyboard('rou{Enter}');
    expect(box()).toHaveValue('ROU');
    await user.tab();
    expect(box()).toHaveValue('');
    expect(screen.getAllByText((_, one) => one?.tagName === 'P' && plain(one.textContent) === 'حُذف ROU لأنه ليس اسم دالة.').length).toBeGreaterThan(0);
  });

  it('a problem of the server stands at its place', async () => {
    const refusal = http.put('*/v1/payroll/attendance-items/:code', () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'formula.0', code: 'WRONG_NUMBER_OF_VALUES' }] } }, { status: 400 }));
    const api = setup([refusal]);
    await turn(api, true);
    const { user } = open(api);
    await user.selectOptions(await way(), 'كتابة المعادلة كاملة');
    await user.click(press('إزالة'));
    await user.click(box());
    await user.keyboard('if(1)');
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText('عدد القيم داخل الدالة غير صحيح.')).toBeInTheDocument();
    expect(document.querySelector('[data-part="0"]')).toHaveClass('bg-danger-bg');
  });

  it('saved as it was read it is the usual formula again', async () => {
    const api = setup();
    await turn(api, true);
    const { user } = open(api);
    await user.selectOptions(await way(), 'كتابة المعادلة كاملة');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»/);
    await user.click(screen.getByRole('link', { name: /^تعديل: وقت إضافي/ }));
    expect(await way()).toHaveDisplayValue('تغيير أساس الساعة فقط');
  });

  it('a pay group has its own, over that of the company, and can go back to it', async () => {
    const api = setup();
    await turn(api, true);
    await put(api, { expected_version: 0, formula: TWENTY });
    const { user } = open(api, `&group=${api.shops.id}&item=OVERTIME`);
    expect(await way()).toHaveDisplayValue('مثل الشركة');
    expect(sentence()).toContain('عدد الساعات × 20');
    await user.selectOptions(await way(), 'كتابة المعادلة كاملة');
    await user.click(box());
    await user.keyboard('{End}+5{Enter}');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»/);
    expect(api.writes).toEqual([{ group: api.shops.id, body: { expected_version: 0, base: null, formula: [...TWENTY, sign('PLUS'), number('5')] } }]);
    await user.click(screen.getByRole('link', { name: /^تعديل: وقت إضافي/ }));
    expect(await way()).toHaveDisplayValue('كتابة المعادلة كاملة');
    await user.selectOptions(await way(), 'مثل الشركة');
    await user.click(press('حفظ التغييرات'));
    await waitFor(() => expect(api.writes.at(-1)).toEqual({ group: api.shops.id, body: { expected_version: 1, base: null, formula: null } }));
  });
});

describe('the company switched it off again', () => {
  it('the formula stays in force and is shown, in the list too; a base can replace it', async () => {
    const api = setup();
    await keptFormula(api);
    const { user } = open(api, '');
    await user.click(await screen.findByRole('button', { name: /عن «وقت إضافي»$/ }));
    expect(await screen.findByText('تبقى هذه المعادلة سارية. كتابتها كاملة موقوفة في الإعدادات.')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('link', { name: /^تعديل: وقت إضافي/ }));
    expect(await way()).toHaveDisplayValue('كتابة المعادلة كاملة');
    expect(screen.queryByRole('textbox', { name: /^المعادلة/ })).toBeNull();
    expect(sentence()).toBe('المعادلة السارية الآنعدد الساعات × 20');
    expect(screen.getByText(/^كتابة المعادلة كاملة موقوفة في إعدادات الشركة\. تبقى هذه المعادلة سارية/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'إعداد كتابة معادلة العمل الإضافي' })).toHaveAttribute('href', `/admin/settings/payroll?focus=${KEY}`);
    await user.selectOptions(await way(), 'تغيير أساس الساعة فقط');
    expect(chips()).toEqual(['كامل الراتب']);
    // The fixed part is not in the answer: the server says the whole sentence.
    await waitFor(() => expect(sentence()).toContain('((كامل الراتب) ÷ أيام الشهر ÷ ساعات اليوم)'), { timeout: 3000 });
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»/);
    expect(api.writes).toEqual([{ group: null, body: { expected_version: 1, base: [variable('FULL_PACKAGE')], formula: null } }]);
  });

  it('other words about overtime leave the formula as it stands', async () => {
    const api = setup();
    await keptFormula(api);
    const { user } = open(api);
    await user.type(await screen.findByRole('textbox', { name: /^الوصف/ }), 'بعد موافقة المدير');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ/);
    expect(api.writes).toEqual([{ group: null, body: { expected_version: 1, base: null, formula: TWENTY, description: 'بعد موافقة المدير' } }]);
  });

  it('a pay group that follows the company reads that the formula stays', async () => {
    const api = setup();
    await keptFormula(api);
    open(api, `&group=${api.shops.id}&item=OVERTIME`);
    expect(await options()).toEqual(['مثل الشركة', 'معادلة مخصصة']);
    expect(screen.getByText(/تبقى معادلة الشركة سارية كما هي/)).toBeInTheDocument();
    expect(sentence()).toContain('عدد الساعات × 20');
  });

  it('while somebody is writing one: nothing is saved, and what is in force is shown', async () => {
    const api = setup();
    await turn(api, true);
    const { user } = open(api);
    await user.selectOptions(await way(), 'كتابة المعادلة كاملة');
    await user.click(box());
    await user.keyboard('{End}+5{Enter}');
    await turn(api, false);
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText(/^لم يُحفظ شيء، لأن كتابة المعادلة كاملة أُوقفت/)).toBeInTheDocument();
    expect(await options()).toEqual(['معادلة مخصصة']);
    expect(chips()).toEqual(['كامل الراتب']);
  });
});

describe('what the review of #1046 found', () => {
  it('a save that drops half a word saves nothing and says so; the next one saves what stands there (q1046-1)', async () => {
    const api = setup();
    await turn(api, true);
    await put(api, { expected_version: 0, formula: TWENTY });
    const { user } = open(api);
    await way();
    await user.click(box());
    await user.keyboard('{End}+5{Enter}+ma');
    expect(box()).toHaveValue('MA');
    await user.click(press('حفظ التغييرات'));
    expect(screen.getAllByText((_, one) => one?.tagName === 'P' && plain(one.textContent) === 'حُذف MA لأنه ليس اسم دالة.').length).toBeGreaterThan(0);
    await waitFor(() => expect(box()).toHaveFocus());
    expect(api.writes).toEqual([]);

    await user.keyboard('1{Enter}');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»/);
    expect(api.writes).toEqual([{ group: null, body: { expected_version: 1, base: null, formula: [...TWENTY, sign('PLUS'), number('5'), sign('PLUS'), number('1')] } }]);
  });

  it('the same when the rest is a whole formula already: one press stays, the second saves (q1046-1)', async () => {
    const api = setup();
    await turn(api, true);
    await put(api, { expected_version: 0, formula: TWENTY });
    const { user } = open(api);
    await way();
    await user.click(box());
    await user.keyboard('{End}+5{Enter}ma');
    await user.click(press('حفظ التغييرات'));
    await waitFor(() => expect(box()).toHaveFocus());
    expect(api.writes).toEqual([]);
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»/);
    expect(api.writes).toHaveLength(1);
  });

  it('whose message is gone because he went on with a list: saved at once (q1046-6)', async () => {
    const api = setup();
    await turn(api, true);
    await put(api, { expected_version: 0, formula: TWENTY });
    const { user } = open(api);
    await way();
    await user.click(box());
    await user.keyboard('{End}+5+ma');
    await user.tab();
    expect(screen.getAllByText(/لأنه ليس اسم دالة/).length).toBeGreaterThan(0);
    await pick(user, 'متغير', 'عدد الساعات');
    expect(screen.queryByText(/لأنه ليس اسم دالة/)).toBeNull();
    await user.click(press('حفظ التغييرات'));
    await screen.findByText(/^حُفظ «وقت إضافي»/);
    expect(api.writes).toHaveLength(1);
  });

  it('nothing is said of the formula of the company while it could not be read (q1046-2)', async () => {
    let down = false;
    const api = setup([http.get('*/v1/payroll/attendance-items', ({ request }) => (down && !new URL(request.url).searchParams.get('pay_group_id') ? HttpResponse.error() : undefined))]);
    await keptFormula(api, api.shops.id);
    down = true;
    const { user } = open(api, `&group=${api.shops.id}&item=OVERTIME`);
    await user.selectOptions(await way(), 'مثل الشركة');
    expect(document.querySelector('[data-formula-sentence]')).toBeNull();
    expect(screen.queryByText(/تبقى معادلة الشركة سارية/)).toBeNull();
    expect(document.body.textContent).not.toContain('عدد الساعات × 20');
  });

  it('a sure refusal stays sure when nothing can be read after it (q1046-3)', async () => {
    let down = false;
    const api = setup([http.get('*/v1/payroll/attendance-items', () => (down ? HttpResponse.error() : undefined))]);
    await turn(api, true);
    const { user } = open(api);
    await user.selectOptions(await way(), 'كتابة المعادلة كاملة');
    await user.click(box());
    await user.keyboard('{End}+5{Enter}');
    await turn(api, false);
    down = true;
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText(/^لم يُحفظ شيء، لأن كتابة المعادلة كاملة أُوقفت/)).toBeInTheDocument();
    expect(await options()).toEqual(['معادلة مخصصة']);
  });

  it('switched on while the form is open: the fresh read brings what may be written (q1046-4)', async () => {
    const api = setup();
    const { user } = open(api);
    expect(await options()).toEqual(['معادلة مخصصة']);
    await user.type(screen.getByRole('textbox', { name: /^الوصف/ }), 'بعد موافقة المدير');
    await turn(api, true);
    await put(api, { expected_version: 0, formula: TWENTY });
    await user.click(press('حفظ التغييرات'));
    await waitFor(async () => expect(await options()).toEqual(['تغيير أساس الساعة فقط', 'كتابة المعادلة كاملة']));
    expect(box()).toBeEnabled();
    await user.click(press('إضافة دالة'));
    expect(await screen.findByRole('combobox', { name: 'ابحث عن دالة' })).toBeInTheDocument();
  });
});

it('the setting stands beside how an hour is counted, and opens the writing', async () => {
  const api = setup();
  window.history.replaceState(null, '', `/admin/settings/payroll?focus=${KEY}`);
  const { user } = renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(ALL) });
  const control = await screen.findByRole('checkbox', { name: /^كتابة معادلة العمل الإضافي كاملة/ });
  expect(control).not.toBeChecked();
  expect(screen.getByText(/تغيير هذا الإعداد وحده لا يغيّر راتب أحد/)).toBeInTheDocument();
  await user.click(control);
  await user.click(press('حفظ التغييرات'));
  await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /^حفظ/ }));
  await waitFor(() => expect(api.db.payItems.wholeFormula).toBe(true));
});

it('reads in English', async () => {
  const api = setup();
  await turn(api, true);
  const { user } = open(api, '&item=OVERTIME', 'en');
  await user.selectOptions(await screen.findByRole('combobox', { name: /^Calculated based/ }), 'Write the whole formula');
  expect(screen.getByRole('button', { name: 'Add a function' })).toBeInTheDocument();
  expect(screen.getByText(/^Whatever the formula is, the law sets the least/)).toBeInTheDocument();
});
