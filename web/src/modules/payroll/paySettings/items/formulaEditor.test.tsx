import { todayCivilDate } from '@datropix/date-utils';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { monthOf } from '@/modules/leave/leaveModel';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';
import type { FormulaPart } from '../../formula/formulaModel';

// The way an allowance is worked out and its formula (T-0280 S3), against the mock of `item_settings.rs`.
vi.setConfig({ testTimeout: 30_000 });

const SETTING = '*/v1/payroll/pay-items/:kind/:code/setting';
const ALL = ['payroll.run.read', 'payroll.run.manage', 'payroll.component.manage'];
const fixed: FormulaPart = { type: 'VARIABLE', key: 'FIXED_AMOUNT' };
const op = (name: 'PLUS' | 'MINUS' | 'TIMES' | 'DIVIDED_BY'): FormulaPart => ({ type: 'OPERATOR', name });
const number = (value: string): FormulaPart => ({ type: 'NUMBER', value });

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  // A company from before commission started off: it has it on.
  db.payItems.allowances.set('COMMISSION_ALLOWANCE', { code: 'COMMISSION_ALLOWANCE', name_ar: 'عمولة', name_en: 'Commission', description: null, stopped_at: null, version: 1 });
  const calls: Array<{ method: string; path: string; query: string; body: unknown }> = [];
  const spy = http.all('*', async ({ request }) => {
    const text = await request.clone().text();
    const url = new URL(request.url);
    calls.push({ method: request.method, path: url.pathname.replace('/v1/payroll/pay-items', ''), query: url.search, body: text ? JSON.parse(text) : undefined });
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createPayrollHandlers(db)]);
  return { db, client, run: db.runs.find(({ month }) => month === monthOf(todayCivilDate()))!, puts: () => calls.filter(({ method }) => method === 'PUT'), writes: () => calls.filter(({ method, path }) => method !== 'GET' && !path.endsWith('formula-check')) };
}
type Api = ReturnType<typeof setup>;
const set = (api: Api, code: string, formula: FormulaPart[], group?: string, version = 0) =>
  api.client.PUT('/v1/payroll/pay-items/{kind}/{code}/setting', {
    params: { path: { kind: 'ALLOWANCE', code }, query: { pay_group_id: group } },
    body: { expected_version: version, ...(group ? {} : { enabled: true }), calculation: 'FORMULA', formula },
  });

async function open(api: Api, locale?: 'en') {
  window.history.replaceState(null, '', '/admin/settings/pay-components?tab=allowances');
  const view = renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(ALL), ...(locale ? { locale } : {}) });
  await waitFor(() => expect(row('BASIC')).not.toBeNull());
  return view;
}
const row = (code: string) => document.querySelector<HTMLElement>(`[data-item="${code}"]`);
/** The form of an allowance is a page: its actions stand in the head, outside the form itself. */
const page = async () => {
  await screen.findByRole('form');
  return within(document.body);
};
async function edit(user: Awaited<ReturnType<typeof open>>['user'], code: string) {
  await user.click(within(row(code)!).getByRole('link', { name: /^(تعديل|Edit)/ }));
  const form = await page();
  await form.findByRole('combobox', { name: /^(يُحسب بناء على|Calculated based)/ });
  return form;
}
type Form = Awaited<ReturnType<typeof page>>;
const way = (form: Form) => form.getByRole('combobox', { name: /^(يُحسب بناء على|Calculated based)/ });
const box = (form: Form) => form.findByRole('textbox', { name: /^(المعادلة|Formula)/ });
const chips = () => [...document.querySelectorAll('[data-part]')].map((one) => one.textContent);
const words = () => document.querySelector('[data-formula-sentence]')?.textContent?.replace(/[\u2066-\u2069]/g, '') ?? null;
async function pick(user: Awaited<ReturnType<typeof open>>['user'], form: Form, list: RegExp, search: string) {
  await user.click(form.getByRole('button', { name: list }));
  await user.type(await form.findByRole('combobox', { name: /^(ابحث|Search)/ }), `${search}{Enter}`);
}

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the formula field', () => {
  it('is written with the keyboard alone: lists, digits, signs, arrows and deleting', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    expect(way(form)).toHaveValue('FIXED_AMOUNT');
    await user.selectOptions(way(form), 'معادلة مخصصة');
    const input = await box(form);
    expect(form.getByRole('button', { name: 'إزالة' })).toBeDisabled();
    await pick(user, form, /^إضافة متغير/, 'المحدد');
    await waitFor(() => expect(input).toHaveFocus());
    await user.keyboard('/30*12.5');
    expect(chips()).toEqual(['المبلغ المحدد للموظف', '÷', '30', '×']);
    // A second point of one number is not taken, and that is said.
    await user.keyboard('.');
    expect(input).toHaveValue('12.5');
    expect(form.getAllByText(/الفاصلة العشرية مرة واحدة/).length).toBeGreaterThan(0);
    await user.keyboard('{Enter}');
    expect(chips().at(-1)).toBe('12.5');
    expect(words()).toContain('المبلغ المحدد للموظف ÷ 30 × 12.5');
    // The page runs from right to left: the right arrow goes back.
    await user.keyboard('{ArrowRight}{ArrowRight}');
    expect(form.getByText('المؤشر بين 30 وضرب')).toBeInTheDocument();
    await user.keyboard('{Backspace}28{Enter}');
    expect(chips()).toEqual(['المبلغ المحدد للموظف', '÷', '28', '×', '12.5']);
    await user.keyboard('{Home}(');
    await user.keyboard('{End}');
    expect(screen.getByRole('form')).toBeInTheDocument();
    await pick(user, form, /^أضف عوامل المعادلة/, 'مغلق');
    await waitFor(() => expect(input).toHaveFocus());
    expect(words()).toContain('(المبلغ المحدد للموظف ÷ 28 × 12.5)');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText('حُفظ «بدل مواصلات».');
    expect(api.writes()).toEqual([
      {
        method: 'PUT',
        path: '/ALLOWANCE/TRANSPORT/setting',
        query: '',
        body: { expected_version: 0, enabled: true, payment_way: null, calculation: 'FORMULA', formula: [{ type: 'OPEN' }, fixed, op('DIVIDED_BY'), number('28'), op('TIMES'), number('12.5'), { type: 'CLOSE' }] },
      },
    ]);
    expect(within(row('TRANSPORT')!).getAllByText('معادلة مخصصة').length).toBeGreaterThan(0);
  });

  it('has the keyboard again at once after a choice, so that the next key is not lost', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.selectOptions(way(form), 'معادلة مخصصة');
    const input = await box(form);
    for (const choose of [(search: HTMLElement) => fireEvent.keyDown(search, { key: 'Enter' }), () => fireEvent.click(within(form.getByRole('listbox')).getAllByRole('option')[0]!)]) {
      // The list takes the letters as soon as it is open, and the field as soon as something is chosen: nothing is awaited in between.
      fireEvent.click(form.getByRole('button', { name: /^إضافة متغير/ }));
      const search = form.getByRole('combobox', { name: /^ابحث/ });
      expect(search).toHaveFocus();
      choose(search);
      expect(input).toHaveFocus();
    }
    await waitFor(() => expect(form.queryByRole('listbox')).toBeNull());
    expect(input).toHaveFocus();
    expect(chips()).toHaveLength(2);
  });

  it('puts the cursor where it is pressed, and clears without asking', async () => {
    const api = setup();
    await set(api, 'TRANSPORT', [fixed, op('TIMES'), number('2')]);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    const input = await box(form);
    const sign = document.querySelector<HTMLElement>('[data-part="1"]')!;
    sign.getBoundingClientRect = () => ({ x: 100, width: 20 }) as DOMRect;
    // The left half is the far side of it in Arabic.
    fireEvent.mouseDown(sign, { clientX: 102 });
    await user.keyboard('5+');
    expect(chips()).toEqual(['المبلغ المحدد للموظف', '×', '5', '+', '2']);
    fireEvent.mouseDown(document.querySelector<HTMLElement>('[data-part="1"]')!, { clientX: 118 });
    await user.keyboard('{Delete}');
    expect(chips()).toEqual(['المبلغ المحدد للموظف', '5', '+', '2']);
    await user.click(form.getByRole('button', { name: 'إزالة' }));
    expect(chips()).toEqual([]);
    expect(input).toHaveFocus();
  });

  it('says what is wrong once he leaves it, and sends nothing until it is right', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.selectOptions(way(form), 'معادلة مخصصة');
    const input = await box(form);
    await user.type(input, '5/0+');
    expect(form.queryByText(/لا تنتهي المعادلة/)).toBeNull();
    await user.click(form.getByLabelText(/^الوصف/));
    expect(await form.findByText(/لا تنتهي المعادلة بعملية حسابية/)).toBeInTheDocument();
    expect(input).toHaveAccessibleDescription(/لا تنتهي المعادلة/);
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(input).toHaveFocus());
    await user.keyboard('{End}{Backspace}');
    expect(await form.findByText('القسمة على صفر غير ممكنة.')).toBeInTheDocument();
    expect(document.querySelector('[data-part="1"]')).toHaveClass('text-danger-fg');
    expect(api.writes()).toEqual([]);
  });

  it('asks the server about a circle, which it cannot see itself', async () => {
    const api = setup();
    await set(api, 'COMMISSION_ALLOWANCE', [{ type: 'ITEM', code: 'TRANSPORT' }, op('TIMES'), number('2')]);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await box(form);
    await pick(user, form, /^إضافة متغير/, 'عمولة');
    await user.click(form.getByLabelText(/^الوصف/));
    const line = await form.findByText(/في دائرة.*بدل مواصلات/);
    expect(line.textContent!.replace(/[\u2066-\u2069]/g, '')).toContain('«بدل مواصلات»، «عمولة»');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(api.puts()).toHaveLength(1);
  });

  it('runs from left to right in English, and folds a long sentence', async () => {
    const api = setup();
    await set(api, 'TRANSPORT', [fixed, ...Array.from({ length: 60 }, () => [op('PLUS'), number('10')]).flat()]);
    const { user } = await open(api, 'en');
    const form = await edit(user, 'TRANSPORT');
    await user.click(await box(form));
    await user.keyboard('{ArrowLeft}');
    expect(form.getByText('The cursor is between plus and 10')).toBeInTheDocument();
    const more = form.getByRole('button', { name: 'Show the whole formula' });
    expect(more).toHaveAttribute('aria-expanded', 'false');
    await user.click(more);
    expect(form.getByRole('button', { name: 'Fold the formula' })).toHaveAttribute('aria-expanded', 'true');
  });

  it('says in the list what the name of a variable does not say', async () => {
    const api = setup();
    await set(api, 'TRANSPORT', [number('1')]);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await box(form);
    await user.click(form.getByRole('button', { name: /^إضافة متغير/ }));
    // In the text of the option itself, so a screen reader says it with the name.
    const leave = await form.findByRole('option', { name: /^أيام إجازة صُرف راتبها مقدمًا.*قيمتها 0 في المسير العادي/ });
    expect(form.getByRole('option', { name: 'أيام الشهر' })).toBeInTheDocument();
    expect(form.queryByRole('option', { name: /^نوع الأيام/ })).toBeNull();
    await user.click(leave);
    expect(document.querySelector('[data-formula-notes]')).toHaveTextContent('أيام الإجازة السنوية المأخوذة هذا الشهر محسوبة ضمن أيام الخدمة');
  });

  it('never shows a code, also not of something it has no name for', async () => {
    const api = setup();
    await set(api, 'TRANSPORT', [{ type: 'ITEM', code: 'PHONE' }]);
    api.db.payItems.settings.get('TRANSPORT')!.get('')!.formula = [{ type: 'ITEM', code: 'PAY_X7Q' }, op('PLUS'), { type: 'VARIABLE', key: 'NEWER_THAN_THIS' } as unknown as FormulaPart];
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await box(form);
    expect(chips()).toEqual(['متغير غير متاح', '+', 'متغير غير متاح']);
    expect(screen.getByRole('form')).not.toHaveTextContent(/PAY_X7Q|NEWER_THAN/);
  });
});

describe('the form', () => {
  const fill = async (user: Awaited<ReturnType<typeof open>>['user'], form: Form) => {
    await user.type(form.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Clothing allowance');
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), 'بدل لباس');
  };

  it('asks for both names and the way before it sends a new allowance', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(screen.getByRole('link', { name: 'إضافة بدلات' }));
    const form = await page();
    await user.click(form.getByRole('button', { name: 'إرسال' }));
    expect(await form.findByText('اختر ما يُحسب البدل بناء عليه.')).toBeInTheDocument();
    expect(form.getByRole('alert')).toHaveTextContent('راجع الحقول المحددة قبل الحفظ.');
    await waitFor(() => expect(form.getByLabelText(/^الاسم \(بالإنجليزية\)/)).toHaveFocus());
    expect(form.getByLabelText(/^الاسم \(بالعربية\)/)).toBeInvalid();
    expect(api.writes()).toEqual([]);
  });

  it('adds one with a formula in two steps', async () => {
    const api = setup();
    const { user } = await open(api);
    await user.click(screen.getByRole('link', { name: 'إضافة بدلات' }));
    const form = await page();
    await fill(user, form);
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await box(form);
    await pick(user, form, /^إضافة متغير/, 'بدل مواصلات');
    await user.keyboard('*2');
    await user.click(form.getByRole('button', { name: 'إرسال' }));
    await screen.findByText('أُضيف «بدل لباس».');
    const [post, put] = api.writes();
    expect(post!.body).toEqual({ kind: 'ALLOWANCE', name_ar: 'بدل لباس', name_en: 'Clothing allowance' });
    expect(put!.body).toMatchObject({ expected_version: 0, enabled: true, calculation: 'FORMULA', formula: [{ type: 'ITEM', code: 'TRANSPORT' }, op('TIMES'), number('2')] });
    expect(api.writes()).toHaveLength(2);
  });

  it('goes on with the added one when only its formula was not saved', async () => {
    let fail = true;
    const api = setup([http.put(SETTING, () => (fail ? HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }) : undefined))]);
    const { user } = await open(api);
    await user.click(screen.getByRole('link', { name: 'إضافة بدلات' }));
    const form = await page();
    await fill(user, form);
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await user.type(await box(form), '300');
    await user.click(form.getByRole('button', { name: 'إرسال' }));
    expect(await form.findByText('أُضيف «بدل لباس». لم تُحفظ طريقة الحساب حتى الآن. حاول مرة أخرى.')).toBeInTheDocument();
    fail = false;
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText('أُضيف «بدل لباس».');
    expect(api.writes().map(({ method }) => method)).toEqual(['POST', 'PUT', 'PUT']);
  });

  it('keeps what was chosen when somebody else was faster', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await user.type(await box(form), '300');
    await set(api, 'TRANSPORT', [number('100')]);
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await form.findByText(/لأن شخصًا آخر غيّرها قبلك/)).toBeInTheDocument();
    expect(chips()).toEqual(['300']);
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText('حُفظ «بدل مواصلات».');
    expect(api.db.payItems.settings.get('TRANSPORT')!.get('')).toMatchObject({ version: 2, formula: [number('300')] });
  });

  it('saves a description although the stored formula names something that is off now', async () => {
    const api = setup();
    await set(api, 'TRANSPORT', [number('5')]);
    api.db.payItems.settings.get('TRANSPORT')!.get('')!.formula = [{ type: 'ITEM', code: 'PAY_X7Q' }];
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await box(form);
    await user.type(form.getByLabelText(/^الوصف/), 'شهري');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText('حُفظ «بدل مواصلات».');
    expect(api.writes().slice(1).map(({ method }) => method)).toEqual(['PATCH']);
  });

  it('only shows a stored formula with a condition, whole, and sends it nowhere', async () => {
    const api = setup();
    await set(api, 'TRANSPORT', [number('5')]);
    const stored: FormulaPart[] = [{ type: 'FUNCTION', name: 'MAX' }, { type: 'OPEN' }, fixed, { type: 'COMMA' }, number('5'), { type: 'CLOSE' }];
    api.db.payItems.settings.get('TRANSPORT')!.get('')!.formula = stored;
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    expect(words()).toMatch(/MAX.*المبلغ المحدد للموظف.*5\)/);
    expect(form.getByText(/فتُعرض هنا ولا تُعدَّل/)).toBeInTheDocument();
    expect(form.queryByRole('textbox', { name: /^المعادلة/ })).toBeNull();
    await user.type(form.getByLabelText(/^الوصف/), 'شهري');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText('حُفظ «بدل مواصلات».');
    expect(api.writes().slice(1)).toEqual([expect.objectContaining({ method: 'PATCH', body: { description: 'شهري', expected_version: expect.any(Number) } })]);
    expect(api.db.payItems.settings.get('TRANSPORT')!.get('')!.formula).toEqual(stored);
  });

  it('shows and keeps the formula somebody else saved meanwhile, when it is one this page only shows', async () => {
    const api = setup();
    const stored = (least: string): FormulaPart[] => [{ type: 'FUNCTION', name: 'MAX' }, { type: 'OPEN' }, fixed, { type: 'COMMA' }, number(least), { type: 'CLOSE' }];
    const ofCompany = () => api.db.payItems.settings.get('TRANSPORT')!.get('')!;
    await set(api, 'TRANSPORT', [number('5')]);
    ofCompany().formula = stored('5');
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.selectOptions(way(form), 'FIXED_AMOUNT');
    await set(api, 'TRANSPORT', [number('900')], undefined, 1);
    ofCompany().formula = stored('900');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await form.findByText(/لأن شخصًا آخر غيّرها قبلك/)).toBeInTheDocument();
    expect(way(form)).toHaveValue('FIXED_AMOUNT');
    await user.selectOptions(way(form), 'FORMULA');
    expect(words()).toMatch(/MAX.*900\)/);
    const before = api.puts().length;
    await user.type(form.getByLabelText(/^الوصف/), 'شهري');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText('حُفظ «بدل مواصلات».');
    expect(api.puts()).toHaveLength(before);
    expect(ofCompany()).toMatchObject({ version: 2, formula: stored('900') });
  });

  it('locks both names of a ready allowance, not those of the company', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    expect(form.getByLabelText(/^الاسم \(بالعربية\)/)).toBeDisabled();
    expect(form.getByLabelText(/^الاسم \(بالإنجليزية\)/)).toBeDisabled();
    expect(form.getByLabelText(/^الوصف/)).toBeEnabled();
    await user.click(form.getByRole('button', { name: 'إلغاء' }));
    const own = await edit(user, 'PHONE');
    expect(own.getByLabelText(/^الاسم \(بالعربية\)/)).toBeEnabled();
  });

  const gone = () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 });
  const newGroup = async (api: Api) => (await api.client.POST('/v1/payroll/pay-groups', { body: { legal_entity_id: api.run.legal_entity_id, name_ar: 'مجموعة الفروع' } })).data!.id;
  const save = (form: Form) => form.getByRole('button', { name: 'حفظ التغييرات' });
  /** The way and the formula of a pay group, typed in the open form. */
  async function typeForGroup(user: Awaited<ReturnType<typeof open>>['user'], form: Form, group: string, text: string) {
    await user.selectOptions(await form.findByRole('combobox', { name: 'يسري على' }), group);
    await waitFor(() => expect(way(form)).toHaveValue('AS_COMPANY'));
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await user.type(await box(form), text);
  }

  it('never takes back what somebody else saved for a scope nobody touched here', async () => {
    let down = false;
    const api = setup([http.put(SETTING, () => (down ? gone() : undefined)), http.get(SETTING, () => (down ? gone() : undefined))]);
    const group = await newGroup(api);
    await set(api, 'TRANSPORT', [number('100')]);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await typeForGroup(user, form, group, '300');
    down = true;
    await user.click(save(form));
    expect(await form.findByText(/لا نعرف هل حُفظت طريقة الحساب/)).toBeInTheDocument();
    down = false;
    await set(api, 'TRANSPORT', [number('777')], undefined, 1);
    await user.click(save(form));
    await screen.findByText(/حُفظ «بدل مواصلات»/);
    const kept = api.db.payItems.settings.get('TRANSPORT')!;
    expect(kept.get('')).toMatchObject({ version: 2, formula: [number('777')] });
    expect(kept.get(group)).toMatchObject({ formula: [number('300')] });
  });

  it('says so when the unanswered scope was changed by somebody else meanwhile', async () => {
    let down = false;
    const api = setup([http.put(SETTING, () => (down ? gone() : undefined)), http.get(SETTING, () => (down ? gone() : undefined))]);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await user.type(await box(form), '300');
    down = true;
    await user.click(save(form));
    await form.findByText(/لا نعرف هل حُفظت طريقة الحساب/);
    down = false;
    await set(api, 'TRANSPORT', [number('777')]);
    await user.click(save(form));
    expect(await form.findByText(/لأن شخصًا آخر غيّرها قبلك/)).toBeInTheDocument();
    expect(api.db.payItems.settings.get('TRANSPORT')!.get('')).toMatchObject({ formula: [number('777')] });
    await user.click(save(form));
    await screen.findByText(/حُفظ «بدل مواصلات»/);
    expect(api.db.payItems.settings.get('TRANSPORT')!.get('')).toMatchObject({ version: 2, formula: [number('300')] });
  });

  it('names the pay group a circle would arise in', async () => {
    const api = setup([
      http.put(SETTING, () =>
        HttpResponse.json(
          { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'formula', code: 'CIRCLE' }, { field: 'circle:TRANSPORT', code: 'CIRCLE' }, { field: 'circle:COMMISSION_ALLOWANCE', code: 'CIRCLE' }, { field: `pay_group:${id}`, code: 'CIRCLE' }] } },
          { status: 400 },
        ),
      ),
    ]);
    let id = '';
    id = await newGroup(api);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await form.findByRole('combobox', { name: 'يسري على' });
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await user.type(await box(form), '300');
    await user.click(save(form));
    const line = await form.findByText(/في دائرة في مجموعة الرواتب/);
    expect(line.textContent!.replace(/[\u2066-\u2069]/g, '')).toMatch(/«مجموعة الفروع».*«بدل مواصلات»، «عمولة»/);
  });

  it('says that a following group shows what is saved, while the company has an unsaved change; nothing is typed while it is saved', async () => {
    let answer = () => {};
    const waiting = new Promise<void>((done) => (answer = done));
    const api = setup([http.put(SETTING, async () => {
      if (hold) await waiting;
      return undefined;
    })]);
    let hold = false;
    const group = await newGroup(api);
    await set(api, 'TRANSPORT', [number('100')]);
    hold = true;
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.type(await box(form), '+5{Enter}');
    const scope = await form.findByRole('combobox', { name: 'يسري على' });
    await user.selectOptions(scope, group);
    expect(await form.findByText(/هذا هو المحفوظ للشركة الآن/)).toBeInTheDocument();
    await user.selectOptions(scope, '');
    await user.click(save(form));
    await waitFor(() => expect(way(form)).toBeDisabled());
    expect(form.getByRole('textbox', { name: /^المعادلة/ })).toBeDisabled();
    answer();
    await screen.findByText(/حُفظ «بدل مواصلات»/);
  });

  it('offers only the ways the server offers', async () => {
    const other = setup();
    const api = setup([
      http.get(SETTING, async () => {
        const { data } = await other.client.GET('/v1/payroll/pay-items/{kind}/{code}/setting', { params: { path: { kind: 'ALLOWANCE', code: 'TRANSPORT' } } });
        return HttpResponse.json({ ...data, offered_calculations: ['FIXED_AMOUNT'] });
      }),
    ]);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    expect(within(way(form)).getAllByRole('option').map(({ textContent }) => textContent)).toEqual(['قيمة ثابتة']);
  });

  it('sets a pay group apart from the company, and saves each that was changed', async () => {
    const api = setup();
    const made = await api.client.POST('/v1/payroll/pay-groups', { body: { legal_entity_id: api.run.legal_entity_id, name_ar: 'مجموعة الفروع' } });
    await set(api, 'TRANSPORT', [fixed, op('TIMES'), number('2')]);
    const { user } = await open(api);
    const form = await edit(user, 'TRANSPORT');
    await user.selectOptions(await form.findByRole('combobox', { name: 'يسري على' }), made.data!.id);
    await waitFor(() => expect(way(form)).toHaveValue('AS_COMPANY'));
    await waitFor(() => expect(words()).toMatch(/معادلة الشركة.*المبلغ المحدد للموظف × 2/));
    await user.selectOptions(way(form), 'قيمة ثابتة');
    expect(form.getByRole('option', { name: 'مجموعة الفروع (لم يُحفظ)' })).toBeInTheDocument();
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText(/حُفظ «بدل مواصلات»/);
    expect(api.puts().slice(1)).toEqual([
      { method: 'PUT', path: '/ALLOWANCE/TRANSPORT/setting', query: `?pay_group_id=${made.data!.id}`, body: { expected_version: 0, payment_way: null, calculation: 'FIXED_AMOUNT', formula: null } },
    ]);
    // The list shows the way of the company.
    expect(within(row('TRANSPORT')!).getAllByText('معادلة مخصصة').length).toBeGreaterThan(0);
  });

  it('opens housing of the contract for its value alone, and says what the contract keeps', async () => {
    const api = setup();
    const { user } = await open(api);
    expect(within(row('BASIC')!).queryByRole('link')).toBeNull();
    expect(within(row('HOUSING')!).getByRole('switch')).toBeChecked();
    expect(row('HOUSING')).toHaveTextContent('معادلة مخصصة');
    const form = await edit(user, 'HOUSING');
    expect(form.getByRole('textbox', { name: /الاسم \(بالعربية\)/ })).toBeDisabled();
    expect(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ })).toBeDisabled();
    expect(form.getByRole('textbox', { name: /الوصف/ })).toBeEnabled();
    // The formula of every company: shown with what its words mean, and not written here.
    expect(words()).toContain('إذا(نوع الأيام = إجازة صُرف راتبها مقدمًا، أيام إجازة صُرف راتبها مقدمًا، أيام الخدمة في الشهر)');
    const notes = document.querySelector('[data-formula-notes]')!;
    expect([...notes.querySelectorAll('dt')].map(({ textContent }) => textContent)).toEqual(['أيام إجازة صُرف راتبها مقدمًا', 'نوع الأيام']);
    expect(notes).toHaveTextContent('قيمتها 0 في المسير العادي');
    await user.click(form.getByRole('button', { name: 'إزالة وكتابة معادلة أخرى' }));
    await waitFor(() => expect(form.getByRole('textbox', { name: /^المعادلة/ })).toHaveFocus());
    // The way back to the formula that is gone (q1008-9).
    await user.selectOptions(form.getByRole('combobox', { name: /^يُحسب بناء على/ }), 'قيمة ثابتة');
    expect(form.getByText(/وهذه نتيجة المعادلة الجاهزة نفسها/)).toBeInTheDocument();
    await user.selectOptions(form.getByRole('combobox', { name: /^يُحسب بناء على/ }), 'معادلة مخصصة');
    expect(form.getByText(/توقّف إرسال المسير حتى تُصحَّح/)).toBeInTheDocument();
    expect(form.getByText(/لا يقل ما يُصرف عن بدل السكن في العقد/)).toBeInTheDocument();
    expect(form.getByText(/التأمينات الاجتماعية تُحسب على المبلغ المكتوب في العقد/)).toBeInTheDocument();
    expect(form.queryByText(/نهاية الخدمة/)).toBeNull();
    await user.type(await box(form), '2000');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText(/المسيرات المحسوبة التي يشملها التغيير ولم تُرسل بعد تحتاج إعادة حساب/)).toBeInTheDocument();
    expect(api.writes()).toEqual([expect.objectContaining({ method: 'PUT', path: '/ALLOWANCE/HOUSING/setting', body: { expected_version: 0, enabled: true, payment_way: null, calculation: 'FORMULA', formula: [number('2000')] } })]);
    await waitFor(() => expect(row('HOUSING')).toHaveTextContent('معادلة مخصصة'));
  });

  it('closes housing without sending anything when nothing was changed', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'HOUSING');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(screen.queryByRole('form')).toBeNull());
    expect(api.writes()).toEqual([]);
  });

  it('housing: the description of the company and the formula are saved together, and again after that (s3c-1)', async () => {
    const api = setup();
    const { user } = await open(api);
    expect(row('HOUSING')).toHaveTextContent('بدل السكن المنصوص عليه في عقد الموظف، ومبلغه من العقد');
    const form = await edit(user, 'HOUSING');
    expect(form.getByText(/إن تركته فارغًا ظهر وصفنا الجاهز: بدل السكن المنصوص عليه/)).toBeInTheDocument();
    const description = () => form.getByRole('textbox', { name: /^الوصف/ });
    await user.type(description(), 'سكن الموظفين');
    await user.click(form.getByRole('button', { name: 'إزالة وكتابة معادلة أخرى' }));
    await user.type(await box(form), '2000');
    await user.click(save(form));
    // One version for both: the second save starts from the state the first one made.
    expect(await screen.findByText(/حُفظ «بدل سكن»/)).toBeInTheDocument();
    expect(api.writes()).toEqual([
      expect.objectContaining({ method: 'PATCH', body: { description: 'سكن الموظفين', expected_version: 0 } }),
      expect.objectContaining({ method: 'PUT', body: expect.objectContaining({ expected_version: 1, formula: [number('2000')] }) }),
    ]);
    await waitFor(() => expect(row('HOUSING')).toHaveTextContent('سكن الموظفين'));
    // Emptied, ours stands there again, and the formula stays.
    const again = await edit(user, 'HOUSING');
    await user.clear(again.getByRole('textbox', { name: /^الوصف/ }));
    await user.click(save(again));
    await waitFor(() => expect(row('HOUSING')).toHaveTextContent('بدل السكن المنصوص عليه'));
    expect(api.writes()).toHaveLength(3);
    expect(api.db.payItems.settings.get('HOUSING')?.get('')).toMatchObject({ version: 3, calculation: 'FORMULA', formula: [number('2000')] });
  });

  it('housing: after only the company was saved, its description can still be changed here (s3c-1)', async () => {
    let down = true;
    const api = setup([http.put(SETTING, ({ request }) => (down && new URL(request.url).searchParams.has('pay_group_id') ? HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }) : undefined))]);
    const id = await newGroup(api);
    const { user } = await open(api);
    const form = await edit(user, 'HOUSING');
    const scope = await form.findByRole('combobox', { name: 'يسري على' });
    await user.selectOptions(way(form), 'قيمة ثابتة');
    await user.selectOptions(scope, id);
    await waitFor(() => expect(way(form)).toBeEnabled());
    await user.selectOptions(way(form), 'معادلة مخصصة');
    await user.type(await box(form), '2000');
    await user.click(save(form));
    expect(await form.findByText(/لم تُحفظ طريقة الحساب حتى الآن/)).toBeInTheDocument();
    down = false;
    await user.type(form.getByRole('textbox', { name: /^الوصف/ }), 'سكن');
    await user.click(save(form));
    expect(await screen.findByText(/حُفظ «بدل سكن»/)).toBeInTheDocument();
    expect(api.db.payItems.settings.get('HOUSING')?.get('')).toMatchObject({ version: 2, calculation: 'FIXED_AMOUNT', description: 'سكن' });
    expect(api.db.payItems.settings.get('HOUSING')?.get(id)).toMatchObject({ calculation: 'FORMULA' });
  });

  const describeHousing = async (api: Api, description: string) => {
    const expected_version = api.db.payItems.settings.get('HOUSING')?.get('')?.version ?? 0;
    const { response } = await api.client.PATCH('/v1/payroll/pay-items/{kind}/{code}', { params: { path: { kind: 'ALLOWANCE', code: 'HOUSING' } }, body: { description, expected_version } });
    expect(response.status).toBe(200);
  };
  const housing = (api: Api, scope = '') => api.db.payItems.settings.get('HOUSING')?.get(scope);
  const description = (form: Form) => form.getByRole('textbox', { name: /^الوصف/ });

  it('housing: a formula is saved over a description somebody else wrote meanwhile, and the list has his description (q1009-6)', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'HOUSING');
    await user.selectOptions(way(form), 'قيمة ثابتة');
    await describeHousing(api, 'كتبه زميل');
    await user.click(save(form));
    expect(await screen.findByText(/حُفظ «بدل سكن»/)).toBeInTheDocument();
    expect(api.puts().map(({ body }) => (body as { expected_version: number }).expected_version)).toEqual([0, 1]);
    expect(housing(api)).toMatchObject({ version: 2, calculation: 'FIXED_AMOUNT', description: 'كتبه زميل' });
    await waitFor(() => expect(row('HOUSING')).toHaveTextContent('كتبه زميل'));
  });

  it('housing: never says that the way was changed while only the description keeps changing (q1009-6)', async () => {
    const api: Api = setup([
      http.put(SETTING, () => {
        const scopes = api.db.payItems.settings.get('HOUSING')!;
        scopes.set('', { ...scopes.get('')!, version: scopes.get('')!.version + 1 });
        return undefined;
      }),
    ]);
    await describeHousing(api, 'أول');
    const { user } = await open(api);
    const form = await edit(user, 'HOUSING');
    await user.selectOptions(way(form), 'قيمة ثابتة');
    await user.click(save(form));
    expect(await form.findByText(/لم تُحفظ طريقة الحساب حتى الآن/)).toBeInTheDocument();
    expect(form.queryByText(/لأن شخصًا آخر غيّرها/)).toBeNull();
    expect(way(form)).toHaveValue('FIXED_AMOUNT');
    expect(api.puts()).toHaveLength(3);
  });

  it('housing: a formula somebody else wrote is still not overwritten without a word (q1009-6)', async () => {
    const api = setup();
    const { user } = await open(api);
    const form = await edit(user, 'HOUSING');
    await user.selectOptions(way(form), 'قيمة ثابتة');
    await set(api, 'HOUSING', [number('900')]);
    await user.click(save(form));
    expect(await form.findByText(/لأن شخصًا آخر غيّرها قبلك/)).toBeInTheDocument();
    expect(housing(api)).toMatchObject({ version: 1, formula: [number('900')] });
  });

  it('housing: after half a save the form has the description of the other one, and does not send the old one back (q1009-6)', async () => {
    let down = true;
    const api = setup([http.put(SETTING, ({ request }) => (down && new URL(request.url).searchParams.has('pay_group_id') ? gone() : undefined))]);
    const id = await newGroup(api);
    const { user } = await open(api);
    const form = await edit(user, 'HOUSING');
    await user.selectOptions(way(form), 'قيمة ثابتة');
    await typeForGroup(user, form, id, '2000');
    await describeHousing(api, 'كتبه زميل');
    await user.click(save(form));
    expect(await form.findByText(/لم تُحفظ طريقة الحساب حتى الآن/)).toBeInTheDocument();
    await waitFor(() => expect(description(form)).toHaveValue('كتبه زميل'));
    down = false;
    await user.click(save(form));
    expect(await screen.findByText(/حُفظ «بدل سكن»/)).toBeInTheDocument();
    expect(housing(api)).toMatchObject({ version: 2, calculation: 'FIXED_AMOUNT', description: 'كتبه زميل' });
    expect(housing(api, id)).toMatchObject({ formula: [number('2000')] });
  });

  it('housing: a refused description shows the formula somebody else wrote, and keeps what was chosen here for a group (q1009-7)', async () => {
    const api = setup();
    const id = await newGroup(api);
    const { user } = await open(api);
    const form = await edit(user, 'HOUSING');
    await typeForGroup(user, form, id, '2000');
    await user.selectOptions(form.getByRole('combobox', { name: 'يسري على' }), '');
    await user.type(description(form), 'سكن');
    await set(api, 'HOUSING', [number('900')]);
    await user.click(save(form));
    expect(await form.findByText(/لم يُحفظ شيء، لأن شخصًا آخر غيّر هذا البند قبلك/)).toBeInTheDocument();
    await waitFor(() => expect(chips()).toEqual(['900']));
    expect(description(form)).toHaveValue('سكن');
    await user.click(save(form));
    expect(await screen.findByText(/حُفظ «بدل سكن»/)).toBeInTheDocument();
    expect(housing(api)).toMatchObject({ version: 2, formula: [number('900')], description: 'سكن' });
    expect(housing(api, id)).toMatchObject({ formula: [number('2000')] });
  });

  it('names the formulas that use an item, when it is to be turned off', async () => {
    const api = setup();
    await set(api, 'TRANSPORT', [{ type: 'ITEM', code: 'COMMISSION_ALLOWANCE' }]);
    const { user } = await open(api);
    await user.click(within(row('COMMISSION_ALLOWANCE')!).getByRole('switch'));
    const form = within(await screen.findByRole('dialog'));
    await user.click(form.getByRole('button', { name: /إيقاف/ }));
    expect(await form.findByText(/معادلات هذه البنود تستخدمه: «\u2068بدل مواصلات\u2069»/)).toBeInTheDocument();
  });
});
