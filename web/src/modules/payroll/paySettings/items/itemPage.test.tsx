import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { navigate } from '@/app/router';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// The form of a pay item as a page of its own (T-0280 S3, S3d). What it checks and saves of a formula: `formulaEditor.test.tsx`.

vi.setConfig({ testTimeout: 30_000 });

const ITEMS = '*/v1/payroll/pay-items';
const LIST = '/admin/settings/pay-components?tab=allowances';

function setup(extra: RequestHandler[] = []) {
  const db = createPayrollDb({ people: createPeopleDb({ count: 8 }) });
  const writes: Array<{ method: string; path: string; body: unknown }> = [];
  const reads: string[] = [];
  const spy = http.all('*', async ({ request }) => {
    const text = await request.clone().text();
    if (request.method === 'GET') reads.push(new URL(request.url).pathname);
    if (request.method !== 'GET' && !request.url.endsWith('formula-check')) writes.push({ method: request.method, path: new URL(request.url).pathname, body: text ? JSON.parse(text) : undefined });
    return undefined;
  });
  return { db, writes, reads, client: createMockApiClient([spy, ...extra, ...createPayrollHandlers(db)]) };
}

function open(item: string | null, api = setup(), { codes = ['payroll.run.read', 'payroll.component.manage'], locale }: { codes?: string[]; locale?: 'en' } = {}) {
  window.history.replaceState(null, '', item ? `${LIST}&item=${item}` : LIST);
  return { api, ...renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(codes), ...(locale ? { locale } : {}) }) };
}
const address = () => window.location.pathname + window.location.search;
const description = () => screen.findByLabelText(/^الوصف/);
const row = (code: string) => within(document.querySelector<HTMLElement>(`[data-item="${code}"]`)!);

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the page of a new allowance', () => {
  it('has an address, a path and a way back, and two cards', async () => {
    open('new');
    expect(await screen.findByRole('region', { name: 'تفاصيل البدل' })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'قيمة البدل' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1, name: 'إضافة بدل جديد' })).toBeInTheDocument();
    const path = within(screen.getByRole('navigation', { name: 'الطريق إلى هذه الصفحة' }));
    expect(path.getAllByRole('link').map((link) => link.getAttribute('href'))).toEqual(['/admin/settings', LIST]);
    expect(screen.getByRole('link', { name: 'العودة إلى البدلات' })).toHaveAttribute('href', LIST);
    // The tabs and the cards of the list are not on it.
    expect(screen.queryByRole('link', { name: 'السلف' })).toBeNull();
    expect(document.querySelector('[data-item]')).toBeNull();
  });

  it('is opened from the list, saves once, and the list says it', async () => {
    const { api, user } = open(null);
    await user.click(await screen.findByRole('link', { name: 'إضافة بدلات' }));
    await user.type(await screen.findByLabelText(/^الاسم \(بالعربية\)/), 'بدل  لباس');
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Clothing allowance');
    await user.type(await description(), 'وجبات العمل');
    await user.selectOptions(screen.getByRole('combobox', { name: /^يُحسب بناء على/ }), 'قيمة ثابتة');
    await user.dblClick(screen.getByRole('button', { name: 'إرسال' }));
    const said = await screen.findByText('أُضيف «بدل لباس».');
    await waitFor(() => expect(said.closest('[role="status"]')).toHaveFocus());
    expect(address()).toBe(LIST);
    expect(screen.getByText('Clothing allowance')).toBeInTheDocument();
    expect(api.writes).toEqual([{ method: 'POST', path: '/v1/payroll/pay-items', body: { kind: 'ALLOWANCE', name_ar: 'بدل لباس', name_en: 'Clothing allowance', description: 'وجبات العمل' } }]);
    // The message is about that change alone.
    await user.click(row('TRANSPORT').getByRole('link', { name: /^تعديل/ }));
    await user.click(await screen.findByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(row('TRANSPORT').getByRole('link', { name: /^تعديل/ })).toHaveFocus());
    expect(screen.queryByText('أُضيف «بدل لباس».')).toBeNull();
  });
});

describe('the page of an allowance that is there', () => {
  it('asks before typed text is lost to a link or to Back', async () => {
    const { api, user } = open(null);
    await waitFor(() => expect(document.querySelector('[data-item="TRANSPORT"]')).not.toBeNull());
    await user.click(row('TRANSPORT').getByRole('link', { name: /^تعديل/ }));
    await user.type(await description(), 'للمواصلات');
    await user.click(screen.getByRole('link', { name: 'العودة إلى البدلات' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' })).getAllByRole('button', { name: 'ابقَ في الصفحة' })[0]!);
    expect(await description()).toHaveValue('للمواصلات');
    window.history.back();
    await user.click(within(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' })).getByRole('button', { name: 'اخرج بلا حفظ' }));
    await waitFor(() => expect(document.querySelector('[data-item="TRANSPORT"]')).not.toBeNull());
    expect(address()).toBe(LIST);
    expect(api.writes).toEqual([]);
  });

  it('is left by "cancel" without a question', async () => {
    const { user } = open('TRANSPORT');
    await user.type(await description(), 'للمواصلات');
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(address()).toBe(LIST));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks also when only the way of working out was changed', async () => {
    const { user } = open('TRANSPORT');
    await user.selectOptions(await screen.findByRole('combobox', { name: /^يُحسب بناء على/ }), 'معادلة مخصصة');
    await user.click(screen.getByRole('link', { name: 'مكونات الراتب' }));
    expect(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' })).toBeInTheDocument();
  });

  it('goes back to the list and says so when the item was deleted meanwhile', async () => {
    const api = setup();
    const { data: made } = await api.client.POST('/v1/payroll/pay-items', { body: { kind: 'ALLOWANCE', name_ar: 'بدل لباس', name_en: 'Clothing allowance' } });
    const { user } = open(made!.code, api);
    await user.type(await description(), 'x');
    const path = { kind: 'ALLOWANCE', code: made!.code } as const;
    expect((await api.client.DELETE('/v1/payroll/pay-items/{kind}/{code}', { params: { path, query: { expected_version: made!.version } } })).response.ok).toBe(true);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText(/حذف شخص آخر «.+» قبلك/)).toBeInTheDocument();
    expect(address()).toBe(LIST);
  });

  it.each(['BASIC', 'NOT_THERE'])('says so when %s cannot be changed here', async (code) => {
    open(code);
    expect(await screen.findByText(/لا يوجد بدل بهذا العنوان يمكن تعديله/)).toBeInTheDocument();
    expect(screen.queryByRole('form')).toBeNull();
    expect(screen.getByRole('link', { name: 'العودة إلى البدلات' })).toBeInTheDocument();
  });

  it('of the other allowances of the contract only the description is changed, and can be taken out again (s3m-1)', async () => {
    const api = setup();
    const { user } = open('OTHER', api);
    const form = within(await screen.findByRole('form'));
    for (const name of form.getAllByLabelText(/^الاسم/)) expect(name).toBeDisabled();
    expect(form.getByText('هذا بند من عقد الموظف، فلا يتغيّر اسمه هنا ولا يُوقف. يمكنك تغيير وصفه.')).toBeInTheDocument();
    expect(form.getByText(/^إن تركته فارغًا ظهر وصفنا الجاهز: مجموع البدلات الأخرى/)).toBeInTheDocument();
    expect(form.queryByRole('combobox')).toBeNull();
    await user.type(await description(), 'بدل طبيعة عمل');
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText(/^حُفظ «/);
    const shown = () => within(document.querySelector<HTMLElement>('[data-item="OTHER"]')!);
    expect(shown().getAllByText('بدل طبيعة عمل').length).toBeGreaterThan(0);
    expect(shown().queryByRole('switch')).toBeNull();
    await user.click(shown().getByRole('link', { name: /^تعديل/ }));
    await user.clear(await description());
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(shown().getAllByText(/^مجموع البدلات الأخرى/).length).toBeGreaterThan(0));
  });

  it.each(['new', 'TRANSPORT'])('is not for who only reads: %s', async (item) => {
    const other = setup();
    const api = setup([
      http.get(ITEMS, async () => {
        const { data } = await other.client.GET('/v1/payroll/pay-items', { params: { query: { kind: 'ALLOWANCE' } } });
        return HttpResponse.json({ ...data, may_change: false });
      }),
    ]);
    open(item, api, { codes: ['payroll.run.read'] });
    expect(await screen.findByRole('heading', { name: /صلاحية/ })).toBeInTheDocument();
    expect(screen.queryByRole('form')).toBeNull();
  });

  it('can be tried again when the list cannot be read', async () => {
    let down = true;
    const api = setup([http.get(ITEMS, () => (down ? HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }) : undefined))]);
    const { user } = open('TRANSPORT', api);
    const again = await screen.findByRole('button', { name: /مرة أخرى|إعادة المحاولة|حاول/ });
    down = false;
    await user.click(again);
    expect(await screen.findByRole('heading', { level: 1, name: 'تعديل بدل مواصلات' })).toBeInTheDocument();
  });

  it('reads in English', async () => {
    open('TRANSPORT', setup(), { locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'Edit Transportation' })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Allowance details' })).toBeInTheDocument();
    expect(await screen.findByRole('option', { name: 'Fixed value' })).toBeInTheDocument();
  });
});

describe.each([
  ['additions', 'BONUS', { add: 'إضافة: إضافات متغيرة', title: 'إضافات متغيرة', card: 'تفاصيل الإضافة المتغيرة', back: 'العودة إلى الأجور المتغيرة', leave: 'إذا خرجت الآن يضيع ما غيّرته في هذه الإضافة.', none: /لا توجد إضافة بهذا العنوان/, hints: ['أدخل الاسم باللغة الإنجليزية', 'أدخل الاسم باللغة العربية'], en: ['Variable additions', 'Variable addition details', 'Back to variable pay'] }],
  ['deductions', 'TRAFFIC_FINE', { add: 'إضافة: الخصومات', title: 'الخصومات', card: 'تفاصيل الخصم', back: 'العودة إلى الخصومات', leave: 'إذا خرجت الآن يضيع ما غيّرته في هذا الخصم.', none: /لا يوجد خصم بهذا العنوان/, hints: ['أضرار في الأصول', 'أضرار في الأصول'], en: ['Deductions', 'Deduction details', 'Back to the deductions'] }],
] as const)('the page of one of the %s', (tab, ready, words) => {
  const list = `/admin/settings/pay-components?tab=${tab}`;
  function at(item: string | null, locale?: 'en') {
    const api = setup();
    window.history.replaceState(null, '', item ? `${list}&item=${item}` : list);
    return { api, ...renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(['payroll.run.read', 'payroll.component.manage']), ...(locale ? { locale } : {}) }) };
  }

  it('opens in place of the list, asks for both names, and "cancel" goes back without a question', async () => {
    const { api, user } = at(null);
    await user.click(await screen.findByRole('link', { name: words.add }));
    const card = within(await screen.findByRole('region', { name: words.card }));
    expect(address()).toBe(`${list}&item=new`);
    expect(screen.getByRole('heading', { level: 1, name: words.title })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: words.back })).toHaveAttribute('href', list);
    expect(document.querySelector('[data-item]')).toBeNull();
    // The amount is written in the run: there is no card for it.
    expect(screen.queryByRole('combobox', { name: /^يُحسب بناء على/ })).toBeNull();
    const names = card.getAllByLabelText(/^الاسم/);
    expect(names.map((name) => [name.getAttribute('lang'), name.getAttribute('placeholder')])).toEqual([['en', words.hints[0]], ['ar', words.hints[1]]]);
    await user.click(screen.getByRole('button', { name: 'إرسال' }));
    await waitFor(() => expect(names[0]).toHaveFocus());
    for (const name of names) expect(name).toBeInvalid();
    await user.type(names[0]!, 'x');
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(screen.getByRole('link', { name: words.add })).toHaveFocus());
    expect(address()).toBe(list);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(api.writes).toEqual([]);
  });

  it('a ready one: the names are locked, the description is saved, and a link asks first', async () => {
    const { api, user } = at(ready);
    await user.type(await description(), 'وصف');
    for (const name of screen.getAllByLabelText(/^الاسم/)) expect(name).toBeDisabled();
    await user.click(screen.getByRole('link', { name: words.back }));
    const question = within(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' }));
    expect(question.getByText(words.leave)).toBeInTheDocument();
    await user.click(question.getAllByRole('button', { name: 'ابقَ في الصفحة' })[0]!);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText(/^حُفظ «/);
    expect(address()).toBe(list);
    expect(api.writes.map(({ body }) => body)).toEqual([{ description: 'وصف', expected_version: 0 }]);
  });

  it('reads nothing of the way an allowance is worked out (q1011-4)', async () => {
    const { api } = at(ready);
    await description();
    await act(() => new Promise((done) => setTimeout(done, 100)));
    // An addition has its own setting: how it is paid. A deduction has none.
    expect(api.reads.filter((path) => /\/(setting|formula-variables)$/.test(path))).toEqual(tab === 'additions' ? [`/v1/payroll/pay-items/ADDITION/${ready}/setting`] : []);
  });

  it('says so when there is none at the address', async () => {
    at('NOT_THERE');
    expect(await screen.findByText(words.none)).toBeInTheDocument();
  });

  it('reads in English', async () => {
    at('new', 'en');
    expect(await screen.findByRole('region', { name: words.en[1] })).toBeInTheDocument();
    expect(screen.getByRole('heading', { level: 1, name: words.en[0] })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: words.en[2] })).toBeInTheDocument();
  });
});

describe('an address that is not written in full (q1011-1)', () => {
  it.each([
    ['?item=TRANSPORT', 'tab=allowances'],
    ['?tab=&item=TRANSPORT', 'tab=allowances'],
  ])('%s: the form closes after the save', async (query, tab) => {
    const api = setup();
    window.history.replaceState(null, '', `/admin/settings/pay-components${query}`);
    const { user } = renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(['payroll.run.read', 'payroll.component.manage']) });
    await user.type(await description(), 'وصف');
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText(/^حُفظ «/);
    expect(address()).toBe(`/admin/settings/pay-components?${tab}`);
    expect(screen.queryByRole('form')).toBeNull();
  });
});

describe('while and after saving', () => {
  const SETTING = `${ITEMS}/:kind/:code/setting`;
  const broken = () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 });
  /** The save of the formula waits until `answer` is called. */
  function slow(outcome: () => Response | undefined = () => undefined) {
    let answer = () => {};
    const waiting = new Promise<void>((done) => (answer = done));
    const asked = vi.fn();
    const api = setup([
      http.put(SETTING, async () => {
        asked();
        await waiting;
        return outcome();
      }),
    ]);
    return { api, asked, answer: () => answer() };
  }
  type User = ReturnType<typeof open>['user'];
  const way = () => screen.findByRole('combobox', { name: /^يُحسب بناء على/ });
  async function writeFormula(user: User) {
    await user.selectOptions(await way(), 'معادلة مخصصة');
    await user.type(await screen.findByRole('textbox', { name: /^المعادلة/ }), '300{Enter}');
  }
  async function fillNew(user: User) {
    await user.type(await screen.findByLabelText(/^الاسم \(بالعربية\)/), 'بدل لباس');
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Clothing allowance');
    await writeFormula(user);
    await user.click(screen.getByRole('button', { name: 'إرسال' }));
  }

  it('says that it is being saved, and does not offer to leave without saving (B1)', async () => {
    const { api, asked, answer } = slow();
    const { user } = open('TRANSPORT', api);
    await writeFormula(user);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(asked).toHaveBeenCalled());
    await user.click(screen.getByRole('link', { name: 'العودة إلى البدلات' }));
    const question = within(await screen.findByRole('dialog', { name: 'جارٍ الحفظ…' }));
    expect(question.queryByRole('button', { name: 'اخرج بلا حفظ' })).toBeNull();
    expect(address()).toBe(`${LIST}&item=TRANSPORT`);
    answer();
    expect(await screen.findByText(/حُفظ «بدل مواصلات»/)).toBeInTheDocument();
    expect(address()).toBe(LIST);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('asks the usual question again when the save failed while the reader waited', async () => {
    const { api, asked, answer } = slow(broken);
    const { user } = open('TRANSPORT', api);
    await writeFormula(user);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(asked).toHaveBeenCalled());
    window.history.back();
    await screen.findByRole('dialog', { name: 'جارٍ الحفظ…' });
    answer();
    const question = within(await screen.findByRole('dialog', { name: 'عندك تغييرات لم تُحفظ' }));
    expect(question.getByRole('button', { name: 'اخرج بلا حفظ' })).toBeInTheDocument();
  });

  it('does not take the reader off another page when the answer comes late (B1)', async () => {
    const { api, asked, answer } = slow();
    const { user } = open('TRANSPORT', api);
    await writeFormula(user);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(asked).toHaveBeenCalled());
    // No link and no Back: the app itself opens another page.
    act(() => navigate('/admin/settings/eos'));
    await waitFor(() => expect(screen.queryByRole('form')).toBeNull());
    answer();
    await waitFor(() => expect(api.db.payItems.settings.get('TRANSPORT')?.get('')).toBeDefined());
    await act(() => new Promise((done) => setTimeout(done, 100)));
    expect(address()).toBe('/admin/settings/eos');
  });

  it('half a save: the address is that of the item, and "cancel" says in the list what was saved (q1008-4, q1008-5)', async () => {
    const api = setup([http.put(SETTING, broken)]);
    const { user } = open('new', api);
    await fillNew(user);
    await screen.findByText(/أُضيف «بدل لباس»\. لم تُحفظ طريقة الحساب/);
    const code = [...api.db.payItems.allowances.values()].find(({ name_ar }) => name_ar === 'بدل لباس')!.code;
    await waitFor(() => expect(address()).toBe(`${LIST}&item=${code}`));
    // The same form goes on, with what was typed.
    expect(document.querySelector('[data-part]')).toHaveTextContent('300');
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    expect(await screen.findByText('«بدل لباس» في القائمة الآن بقيمة ثابتة، ولم تُحفظ معادلته.')).toBeInTheDocument();
    expect(address()).toBe(LIST);
  });

  it('half a change that reaches a calculated run says that it is to be calculated again (q1008-4)', async () => {
    const api = setup([http.put(SETTING, broken)]);
    const { user } = open('PHONE', api);
    await user.type(await screen.findByLabelText(/^الاسم \(بالعربية\)/), ' الجديد');
    await writeFormula(user);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText(/حُفظ الاسم والوصف/);
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    const said = await screen.findByText(/^حُفظ جزء مما غيّرته في «بدل الاتصال الجديد»/);
    const calculated = api.db.runs.some(({ status }) => status === 'CALCULATED');
    expect(/أعد حساب المسير قبل إرساله/.test(said.textContent!)).toBe(calculated);
  });

  it('no answer at all: "cancel" says that nobody knows whether it was saved, never that it was not (q1008-8)', async () => {
    let sent = false;
    const api = setup([
      http.put(SETTING, () => ((sent = true), broken())),
      // Nor can it be read again afterwards.
      http.get(SETTING, () => (sent ? broken() : undefined)),
    ]);
    const { user } = open('TRANSPORT', api);
    await writeFormula(user);
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    await screen.findByText(/فلا نعرف هل حُفظت طريقة الحساب/);
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    expect(await screen.findByText(/فلا نعرف هل حُفظت طريقة حساب «بدل مواصلات»\. افتحه وراجعها/)).toBeInTheDocument();
    expect(address()).toBe(LIST);
  });

  it('the same for a new one, which is in the list for certain (q1008-8)', async () => {
    let sent = false;
    const api = setup([http.put(SETTING, () => ((sent = true), broken())), http.get(SETTING, () => (sent ? broken() : undefined))]);
    const { user } = open('new', api);
    await fillNew(user);
    await screen.findByText(/فلا نعرف هل حُفظت طريقة الحساب/);
    await user.click(screen.getByRole('button', { name: 'إلغاء' }));
    expect(await screen.findByText(/«بدل لباس» في القائمة الآن، لكن لم يصل رد الخادم، فلا نعرف هل حُفظت معادلته/)).toBeInTheDocument();
    expect(screen.queryByText(/ولم تُحفظ معادلته/)).toBeNull();
  });

  it('a new one that somebody deleted before its formula was saved: said, and added again with what is typed (q1008-3)', async () => {
    let down = true;
    const api = setup([http.put(SETTING, () => (down ? broken() : undefined))]);
    const { user } = open('new', api);
    await fillNew(user);
    await screen.findByText(/أُضيف «بدل لباس»\. لم تُحفظ طريقة الحساب/);
    const mine = () => [...api.db.payItems.allowances.values()].find(({ name_ar }) => name_ar === 'بدل لباس')!;
    const first = mine().code;
    api.db.payItems.allowances.delete(first);
    down = false;
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText(/حذف شخص آخر «بدل لباس» قبلك\. بقي ما كتبته هنا/)).toBeInTheDocument();
    expect(screen.getByLabelText(/^الاسم \(بالعربية\)/)).toHaveValue('بدل لباس');
    await waitFor(() => expect(address()).toBe(`${LIST}&item=new`));
    await user.click(screen.getByRole('button', { name: 'إرسال' }));
    await screen.findByText('أُضيف «بدل لباس».');
    expect(mine().code).not.toBe(first);
    expect(api.db.payItems.settings.get(mine().code)!.get('')).toMatchObject({ formula: [{ type: 'NUMBER', value: '300' }] });
  });

  it('a name that became a ready one has the sentence of ready names (q1008-7)', async () => {
    const api = setup([http.patch(`${ITEMS}/:kind/:code`, () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'name_ar', code: 'NOT_ALLOWED' }] } }, { status: 400 }))]);
    const { user } = open('PHONE', api);
    await user.type(await screen.findByLabelText(/^الاسم \(بالعربية\)/), ' الجديد');
    await user.click(screen.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText(/هذا اسم جاهز لكل الشركات فلا يُغيّر/)).toBeInTheDocument();
  });

  it('the mock takes the names a ready allowance has, and no other (q1008-6)', async () => {
    const { client } = setup();
    const rename = (name_ar: string) => client.PATCH('/v1/payroll/pay-items/{kind}/{code}', { params: { path: { kind: 'ALLOWANCE', code: 'PAY_READY_FOOD' } }, body: { expected_version: 0, name_ar } });
    expect((await rename('بدل الطعام')).response.status).toBe(200);
    expect((await rename('بدل الوجبات')).error).toMatchObject({ error: { details: [{ field: 'name_ar', code: 'NOT_ALLOWED' }] } });
  });
});
