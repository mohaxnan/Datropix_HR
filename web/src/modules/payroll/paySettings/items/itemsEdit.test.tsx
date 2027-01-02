import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { seedCompanyNames } from '@/mocks/companyNameHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { monthOf } from '@/modules/leave/leaveModel';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// Add, edit, on / off and delete of the pay items (T-0280 S2), against the mock of `pay_items.rs`.
vi.setConfig({ testTimeout: 30_000 });

type Tab = 'allowances' | 'additions' | 'deductions';
const ITEMS = '*/v1/payroll/pay-items';
const ITEM = `${ITEMS}/:kind/:code`;

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  seedCompanyNames(db);
  const calls: Array<{ method: string; path: string; body: unknown }> = [];
  const spy = http.all('*', async ({ request }) => {
    const text = await request.clone().text();
    calls.push({ method: request.method, path: new URL(request.url).pathname, body: text ? JSON.parse(text) : undefined });
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createPayrollHandlers(db)]);
  const run = db.runs.find(({ month }) => month === monthOf(todayCivilDate()))!;
  return {
    db,
    run,
    client,
    writes: () => calls.filter(({ method }) => method !== 'GET'),
    use: (code: string) =>
      client.POST('/v1/payroll/runs/{run_id}/entries', { params: { path: { run_id: run.id } }, body: { employee_id: people.employees[0]!.id, kind: 'DEDUCTION', amount: 5_000, code } }),
  };
}
type Api = ReturnType<typeof setup>;

const ALL = ['payroll.run.read', 'payroll.run.manage', 'payroll.component.manage'];
async function open(tab: Tab, api: Api, { codes = ALL, locale }: { codes?: string[]; locale?: 'en' } = {}) {
  window.history.replaceState(null, '', `/admin/settings/pay-components?tab=${tab}`);
  const view = renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(codes), ...(locale ? { locale } : {}) });
  await waitFor(() => expect(document.querySelector(`[data-item="${{ allowances: 'BASIC', additions: 'BONUS', deductions: 'TRAFFIC_FINE' }[tab]}"]`)).not.toBeNull());
  return view;
}
const row = (code: string) => within(document.querySelector<HTMLElement>(`[data-item="${code}"]`)!);
const dialog = async () => within(await screen.findByRole('dialog'));
/** The form of an item has a page of its own; its buttons stand in the head over it. */
const page = async () => within(await screen.findByRole('form'));
const press = (name: string) => screen.getByRole('button', { name });
const lost = () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 });
const refuse = (status: number, field: string, code: string) => () =>
  HttpResponse.json({ error: { code: status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field, code }] } }, { status });

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the cards', () => {
  it('stand by section, and each row has only what the server allows', async () => {
    const api = setup();
    await api.use('NAME_DEMO1');
    const view = await open('allowances', api);
    const inCard = (title: string) => [...screen.getAllByRole('region', { name: title })[0]!.querySelectorAll('[data-item]')].map((one) => one.getAttribute('data-item'));
    expect(inCard('الراتب والبدلات الثابتة')).toEqual(['BASIC', 'TRANSPORT', 'HOUSING', 'COMMISSION_ALLOWANCE']);
    // Off for a company that starts now; the description is ours until the company writes one.
    expect(row('COMMISSION_ALLOWANCE').getByRole('switch')).not.toBeChecked();
    expect(row('TRANSPORT').getAllByText('مبلغ شهري لتنقل الموظف بين السكن والعمل').length).toBeGreaterThan(0);
    expect(inCard('باقي البدلات')).toEqual(['PAY_READY_REMOTE_WORK', 'PHONE', 'OTHER', 'PAY_READY_FOOD', 'PAY_READY_EDUCATION', 'PAY_READY_COST_OF_LIVING']);
    // The way the salary and housing are worked out is shown as a formula.
    expect(['BASIC', 'HOUSING', 'TRANSPORT', 'OTHER'].map((code) => row(code).queryAllByText('معادلة مخصصة').length > 0)).toEqual([true, true, false, false]);
    expect(row('BASIC').queryByRole('link')).toBeNull();
    expect(row('TRANSPORT').getByRole('switch')).toBeChecked();
    expect(row('TRANSPORT').queryByRole('button', { name: /^حذف/ })).toBeNull();
    await view.user.click(row('TRANSPORT').getByRole('button', { name: 'معلومات عن «بدل مواصلات»' }));
    expect(await screen.findByText(/عدد الموظفين: \d/)).toBeInTheDocument();
    await view.user.keyboard('{Escape}');
    // Of the other allowances each can go, but for what the contract adds up.
    expect(row('PAY_READY_FOOD').getByRole('button', { name: 'حذف: بدل الطعام' })).toBeInTheDocument();
    expect(row('OTHER').queryByRole('button', { name: /^حذف/ })).toBeNull();
    // Of the two allowance cards only the second one adds.
    expect(screen.getAllByRole('link', { name: 'إضافة بدلات' })).toHaveLength(1);
    view.unmount();
    await open('deductions', api);
    expect(screen.getByRole('link', { name: 'إضافة: الخصومات' })).toBeInTheDocument();
    expect(row('NAME_DEMO2').getByRole('button', { name: 'حذف: نقص الكاشير' })).toBeInTheDocument();
    expect(row('TRAFFIC_FINE').getByRole('button', { name: /^حذف/ })).toBeInTheDocument();
    expect(row('TRAFFIC_FINE').queryByRole('button', { name: /^دمج/ })).toBeNull();
    expect(row('TRAFFIC_FINE').getByRole('switch')).toBeChecked();
  });

  it('are read only when the server says so; joining stays with who prepares the run', async () => {
    const api = setup([
      http.get(ITEMS, async ({ request }) => {
        const answer = await other.client.GET('/v1/payroll/pay-items', { params: { query: { kind: new URL(request.url).searchParams.get('kind') as 'DEDUCTION' } } });
        return HttpResponse.json({ ...answer.data, may_change: false });
      }),
    ]);
    const other = setup();
    const reader = await open('deductions', api, { codes: ['payroll.run.read'] });
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByRole('button', { name: /حذف|دمج/ })).toBeNull();
    expect(screen.queryByRole('link', { name: /إضافة|تعديل/ })).toBeNull();
    reader.unmount();
    await open('deductions', api, { codes: ['payroll.run.read', 'payroll.run.manage'] });
    expect(row('NAME_DEMO1').getByRole('button', { name: /^دمج/ })).toBeInTheDocument();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.getByRole('link', { name: /عدّل أسماء شركتك/ })).toHaveAttribute('href', '/payroll/names');
  });
});

describe('adding', () => {
  it('a deduction asks what allows it before anything is sent', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await user.click(screen.getByRole('link', { name: 'إضافة: الخصومات' }));
    const form = await page();
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), 'عجز مخزون');
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Stock');
    await user.click(press('إرسال'));
    const basis = form.getByRole('combobox', { name: /^السند النظامي/ });
    expect(await form.findByText(/اختر ما الذي يجيز هذا الخصم/)).toBeInTheDocument();
    await waitFor(() => expect(basis).toHaveFocus());
    expect(api.writes()).toEqual([]);
    await user.selectOptions(basis, 'VIOLATION_OR_DAMAGE');
    await user.click(press('إرسال'));
    await screen.findByText('أُضيف «عجز مخزون».');
    expect(api.db.entryNames.at(-1)).toMatchObject({ name_ar: 'عجز مخزون', legal_basis: 'VIOLATION_OR_DAMAGE' });
  });

  it.each([
    ['زي العمل', /لدى شركتك هذا الاسم من قبل/],
    ['مخالفة مرورية', /من الأسماء الجاهزة لكل الشركات/],
    ['تأخير', /هذا اسم بند يحسبه النظام بنفسه/],
    ['***', /اكتب اسمًا فيه حرف أو رقم/],
  ])('refuses the name «%s» under its field', async (name, text) => {
    const { user } = await open('deductions', setup());
    await user.click(screen.getByRole('link', { name: 'إضافة: الخصومات' }));
    const form = await page();
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), name);
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Stock');
    await user.selectOptions(form.getByRole('combobox'), 'COURT_ORDER');
    await user.click(press('إرسال'));
    expect(await form.findByText(text)).toBeInTheDocument();
    expect(form.getByLabelText(/^الاسم \(بالعربية\)/)).toBeInvalid();
  });

  it.each([
    ['غياب', 'Days', /قد يخصم النظام الغياب بنفسه.*مرتين/],
    ['اشتراك شهري', 'GOSI', /قد يخصم النظام التأمينات بنفسه.*مرتين/],
  ])('a deduction may be called «%s» (%s), with a warning', async (arabic, english, text) => {
    const { user } = await open('deductions', setup());
    await user.click(screen.getByRole('link', { name: 'إضافة: الخصومات' }));
    const form = await page();
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), arabic);
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), english);
    expect(form.getByText(text)).toBeInTheDocument();
    await user.selectOptions(form.getByRole('combobox'), 'COURT_ORDER');
    await user.click(press('إرسال'));
    expect(await screen.findByText(/^أُضيف «/)).toBeInTheDocument();
  });

  it('an answer that was lost after the save is found in the list, and nothing is added twice', async () => {
    let tries = 0;
    const api: Api = setup([
      http.post(ITEMS, async ({ request }) => {
        tries += 1;
        if (tries > 1) return undefined;
        api.db.entryNames.push({ code: 'NAME_LOST', kind: 'ADDITION', ...((await request.clone().json()) as { name_ar: string; name_en: string }), listed: false });
        return lost();
      }),
    ]);
    const { user } = await open('additions', api);
    await user.click(screen.getByRole('link', { name: 'إضافة: إضافات متغيرة' }));
    await user.type((await page()).getByLabelText(/^الاسم \(بالعربية\)/), 'بدل رمضان');
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Stock');
    await user.click(press('إرسال'));
    expect(await screen.findByText('أُضيف «بدل رمضان».')).toBeInTheDocument();
    expect(tries).toBe(1);
  });

  it('an earlier try that was saved otherwise is never called added: the difference is named, then saved (q992-1)', async () => {
    let tries = 0;
    let blind = false;
    const api: Api = setup([
      http.get(ITEMS, () => (blind ? lost() : undefined)),
      http.post(ITEMS, async ({ request }) => {
        tries += 1;
        if (tries > 1) return undefined;
        const { name_ar, name_en } = (await request.clone().json()) as { name_ar: string; name_en: string };
        api.db.entryNames.push({ code: 'NAME_LOST', kind: 'DEDUCTION', name_ar, name_en, listed: false, legal_basis: 'COURT_ORDER' });
        blind = true;
        return lost();
      }),
    ]);
    const { user } = await open('deductions', api);
    await user.click(screen.getByRole('link', { name: 'إضافة: الخصومات' }));
    const form = await page();
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), 'عجز مخزون');
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Stock');
    await user.selectOptions(form.getByRole('combobox'), 'COURT_ORDER');
    await user.click(press('إرسال'));
    expect(await form.findByRole('alert')).toHaveTextContent('فلا نعرف هل حُفظ التغيير');
    blind = false;
    await user.type(form.getByLabelText(/^الاسم \(بالإنجليزية\)/), ' shortage');
    await user.type(form.getByLabelText(/^ملاحظة على السند/), 'حكم 12');
    await user.click(press('إرسال'));
    await waitFor(() => expect(form.getByRole('alert')).toHaveTextContent('يختلف عمّا كتبته هنا في: الاسم بالإنجليزية، ملاحظة السند'));
    expect(screen.queryByText(/^أُضيف/)).toBeNull();
    await user.click(press('حفظ التغييرات'));
    await waitFor(() => expect(screen.queryByRole('form')).toBeNull());
    expect(api.writes().at(-1)).toMatchObject({ method: 'PATCH', body: { name_en: 'Stock shortage', legal_basis_note: 'حكم 12', expected_version: 1 } });
    expect(api.db.entryNames.filter(({ name_ar }) => name_ar === 'عجز مخزون')).toEqual([expect.objectContaining({ name_en: 'Stock shortage', legal_basis_note: 'حكم 12' })]);
  });

  it('says that nothing was saved when the list does not have it, and keeps the form', async () => {
    const { user } = await open('additions', setup([http.post(ITEMS, lost)]));
    await user.click(screen.getByRole('link', { name: 'إضافة: إضافات متغيرة' }));
    const form = await page();
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), 'بدل رمضان');
    await user.type(screen.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Stock');
    await user.click(press('إرسال'));
    expect(await form.findByRole('alert')).toHaveTextContent('لم يُحفظ التغيير حتى الآن');
    expect(form.getByLabelText(/^الاسم \(بالعربية\)/)).toHaveValue('بدل رمضان');
  });
});

describe('editing', () => {
  it('sends only what changed; a ready name has its description only', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await user.click(row('TRAFFIC_FINE').getByRole('link', { name: /^تعديل/ }));
    const form = await page();
    for (const name of form.getAllByLabelText(/^الاسم/)) expect(name).toBeDisabled();
    expect(form.queryByRole('combobox')).toBeNull();
    await user.type(form.getByLabelText(/^الوصف/), 'مخالفات سيارات الشركة');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText('حُفظ «مخالفة مرورية».');
    expect(api.writes().map(({ body }) => body)).toEqual([{ description: 'مخالفات سيارات الشركة', expected_version: 0 }]);
  });

  it('the ready penalty says that the system may take it too, also over a description of the company (s3m-1)', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    expect(row('DED_READY_PENALTY').getAllByText('خصم عن مخالفة غير مسجّلة في المخالفات، فالمسجّلة يخصمها المسير تلقائيًا').length).toBeGreaterThan(0);
    expect(row('DED_READY_ADJUSTMENT').getAllByText('خصم لمرة واحدة يصحح مبلغًا في راتب هذا الشهر').length).toBeGreaterThan(0);
    await user.click(row('DED_READY_PENALTY').getByRole('button', { name: 'تنبيه عن «خصم جزائي»' }));
    expect(await screen.findByText(/^قد يخصم النظام جزاء المخالفة المسجّلة بنفسه/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(row('TRAFFIC_FINE').queryByRole('button', { name: /^(معلومات|تنبيه) عن/ })).toBeNull();
    await user.click(row('DED_READY_PENALTY').getByRole('link', { name: /^تعديل/ }));
    const form = await page();
    expect(form.getByText(/^قد يخصم النظام جزاء المخالفة المسجّلة بنفسه/)).toBeInTheDocument();
    await user.type(form.getByLabelText(/^الوصف/), 'جزاءات الفروع');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText('حُفظ «خصم جزائي».');
    expect(row('DED_READY_PENALTY').getAllByText('جزاءات الفروع').length).toBeGreaterThan(0);
    expect(row('DED_READY_PENALTY').getByRole('button', { name: 'تنبيه عن «خصم جزائي»' })).toBeInTheDocument();
  });

  it('a rename of a used name says which run to calculate again', async () => {
    const api = setup();
    await api.use('NAME_DEMO1');
    api.run.status = 'CALCULATED';
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO1').getByRole('link', { name: /^تعديل/ }));
    const form = await page();
    await user.clear(form.getByLabelText(/^الاسم \(بالعربية\)/));
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), 'فرق الصندوق');
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText(/حُفظ «فرق الصندوق»\. أعد حساب المسير قبل إرساله/)).toBeInTheDocument();
    expect(api.run.needs_recalculation).toBe(true);
  });

  it('a basis that is there can be changed and not taken away', async () => {
    const api = setup();
    api.db.entryNames[0]!.legal_basis = 'COURT_ORDER';
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO1').getByRole('link', { name: /^تعديل/ }));
    const form = await page();
    await user.selectOptions(form.getByRole('combobox'), '');
    await user.click(press('حفظ التغييرات'));
    expect(await form.findByText(/اختر ما الذي يجيز هذا الخصم/)).toBeInTheDocument();
    expect(api.writes()).toEqual([]);
  });

  it('of somebody faster: his value is shown, what was typed elsewhere stays, and the second save goes through', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO1').getByRole('link', { name: /^تعديل/ }));
    const form = await page();
    await user.type(form.getByLabelText(/^الوصف/), 'وصفي');
    Object.assign(api.db.entryNames[0]!, { name_ar: 'عجز الدرج', version: 2 });
    await user.click(press('حفظ التغييرات'));
    expect(await form.findByRole('alert')).toHaveTextContent('غيّر شخص آخر هذه القيم قبلك: الاسم بالعربية');
    expect(form.getByLabelText(/^الاسم \(بالعربية\)/)).toHaveValue('عجز الدرج');
    expect(form.getByLabelText(/^الوصف/)).toHaveValue('وصفي');
    await user.click(press('حفظ التغييرات'));
    await screen.findByText('حُفظ «عجز الدرج».');
    expect(api.writes().at(-1)?.body).toEqual({ description: 'وصفي', expected_version: 2 });
    expect(api.db.entryNames[0]).toMatchObject({ name_ar: 'عجز الدرج', description: 'وصفي' });
  });

  it('a name of another item leads to joining the two', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO2').getByRole('link', { name: /^تعديل/ }));
    const form = await page();
    await user.clear(form.getByLabelText(/^الاسم \(بالعربية\)/));
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), 'عجز الصندوق');
    await user.click(press('حفظ التغييرات'));
    await user.click(await form.findByRole('button', { name: 'ادمجه في «عجز الصندوق»' }));
    await user.click(await (await dialog()).findByRole('button', { name: /ادمج/ }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(row('NAME_DEMO2').getByText('مدموج')).toBeInTheDocument();
    expect(row('NAME_DEMO2').queryByRole('button', { name: /^(حذف|دمج)/ })).toBeNull();
  });

  it('a name that was joined meanwhile is closed and said', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO2').getByRole('link', { name: /^تعديل/ }));
    const form = await page();
    await user.type(form.getByLabelText(/^الوصف/), 'x');
    Object.assign(api.db.entryNames[1]!, { joined_into: 'NAME_DEMO1', stopped_at: '2026-12-01T00:00:00Z', version: 2 });
    await user.click(press('حفظ التغييرات'));
    expect(await screen.findByText('لم يُحفظ شيء: دُمج «نقص الكاشير» في اسم آخر.')).toBeInTheDocument();
    expect(screen.queryByRole('form')).toBeNull();
  });
});

describe('off and on', () => {
  it('an entry in a trial run stands in the way too, as on the server (q992-7)', async () => {
    const api = setup();
    await api.use('NAME_DEMO1');
    api.run.is_trial = true;
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO1').getByRole('switch'));
    expect((await dialog()).getByRole('alert')).toHaveTextContent('هذه المسيرات فيها مبالغ منه:');
  });

  it('says before that whoever has the allowance keeps it, then turns it off and on', async () => {
    const api = setup();
    api.run.status = 'REVIEWED';
    const { user } = await open('allowances', api);
    row('TRANSPORT').getByRole('switch').focus();
    await user.keyboard(' ');
    const question = await dialog();
    expect(question.getByText('لن يُعرض هذا البدل، ولن يُقبل لموظف جديد.')).toBeInTheDocument();
    expect(question.getByText(/يبقى له ويُصرف له، حتى تنهيه في بيانات راتبه/)).toBeInTheDocument();
    expect(api.writes()).toEqual([]);
    await user.click(question.getByRole('button', { name: 'إيقاف' }));
    await screen.findByText('أُوقف «بدل مواصلات».');
    expect(row('TRANSPORT').getByText('غير نشط')).toBeInTheDocument();
    await user.click(row('TRANSPORT').getByRole('switch'));
    await screen.findByText('فُعّل «بدل مواصلات».');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(row('TRANSPORT').getByRole('switch')).toBeChecked();
  });

  it('names the months of the open runs, looks again, and goes on when they were sent', async () => {
    const api = setup();
    await api.use('NAME_DEMO1');
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO1').getByRole('switch'));
    const question = await dialog();
    // The list does not say that they stand in the way: a pay group may have a switch of its own. The refusal does.
    expect(question.getByRole('alert')).toHaveTextContent('هذه المسيرات فيها مبالغ منه:');
    expect(question.getByText(/^يسري على كل موظفي الشركة، إلا مجموعة رواتب لها تفعيل أو إيقاف خاص بها/)).toBeInTheDocument();
    expect(question.getByRole('link')).toHaveAttribute('href', `/payroll/runs/${api.run.id}`);
    // Whose run it is (s3k-2): two groups can have one of the same month.
    expect(question.getByRole('link')).toHaveTextContent(/ · \S/);
    expect(question.queryByRole('button', { name: 'إيقاف' })).toBeNull();
    await user.click(question.getByRole('button', { name: 'تحقق مرة أخرى' }));
    await waitFor(() => expect(question.getByRole('button', { name: 'تحقق مرة أخرى' })).toBeEnabled());
    expect(question.getByRole('alert')).toHaveTextContent('لا يمكن إيقافه الآن، لأن له مبالغ في مسيرات لم تُرسل بعد');
    api.run.status = 'REVIEWED';
    await user.click(question.getByRole('button', { name: 'تحقق مرة أخرى' }));
    await screen.findByText('أُوقف «عجز الصندوق».');
  });

  it('an amount written meanwhile: the refusal names the month', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await api.use('NAME_DEMO1');
    await user.click(row('NAME_DEMO1').getByRole('switch'));
    const month = new Intl.DateTimeFormat('ar-SA-u-ca-gregory-nu-latn', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${api.run.month}-01T00:00:00Z`));
    expect(await (await dialog()).findByRole('link', { name: new RegExp(`^${month} · `) })).toBeInTheDocument();
    expect(api.db.entryNames[0]!.stopped_at ?? null).toBeNull();
  });

  it('a lost answer is looked up: saved, or not', async () => {
    let save = false;
    const api: Api = setup([
      http.patch(ITEM, () => {
        if (save) Object.assign(api.db.entryNames[0]!, { stopped_at: '2026-12-30T00:00:00Z', version: 2 });
        return HttpResponse.error();
      }),
    ]);
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO1').getByRole('switch'));
    const question = await dialog();
    expect(await question.findByRole('alert')).toHaveTextContent('لم يُحفظ التغيير حتى الآن');
    save = true;
    await user.click(question.getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «عجز الصندوق».')).toBeInTheDocument();
  });
});

describe('switches with a rule of their own', () => {
  it('what no page fills yet is locked, and says why to everybody', async () => {
    const { user } = await open('additions', setup());
    const why = 'لا يُوقف هذا البند ولا يُحذف الآن، لأن الصفحة التي تملؤه لم تتوفر بعد.';
    expect(row('ADD_READY_EXPENSE_CLAIM').getByRole('switch')).toBeDisabled();
    expect(row('ADD_READY_EXPENSE_CLAIM').getByRole('switch')).toHaveAccessibleName(expect.stringContaining(why));
    expect(row('ADD_READY_BUSINESS_TRIP').getByRole('switch')).toBeEnabled();
    await user.click(row('ADD_READY_EXPENSE_CLAIM').getByRole('button', { name: /^معلومات عن/ }));
    expect(await screen.findByText(why)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(row('ADD_READY_EXPENSE_CLAIM').getByRole('button', { name: /^حذف/ }));
    expect((await dialog()).queryByRole('button', { name: 'حذف' })).toBeNull();
  });

  const OPEN_TRIPS = /^لا يُوقف هذا البند ولا يُحذف الآن، لأن رحلات عمل تنتظر القرار، أو اعتُمدت بمبلغ لم يدخل مسيرًا بعد\. عددها: 3\./;
  const openTrips = (field: string) => () =>
    HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field, code: 'IN_OPEN_TRIPS' }, { field: 'trip_count', code: '3' }] } }, { status: 409 });

  it('business trips stay on while trips are open, with their number and the way to them; else they go off', async () => {
    let held = true;
    const api = setup([http.patch(ITEM, () => (held ? openTrips('stopped')() : undefined))]);
    const { user } = await open('additions', api, { codes: [...ALL, 'payroll.trip.read', 'payroll.trip.manage'] });
    await user.click(row('ADD_READY_BUSINESS_TRIP').getByRole('switch'));
    const question = await dialog();
    expect(await question.findByText(OPEN_TRIPS)).toBeInTheDocument();
    expect(question.getByRole('link', { name: 'افتح رحلات الموظفين' })).toHaveAttribute('href', '/trips/manage');
    expect(question.getByText('لا يمكن طلب رحلة عمل جديدة ما دام موقوفًا.')).toBeInTheDocument();
    held = false;
    await user.click(question.getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «رحلة عمل».')).toBeInTheDocument();
  });

  it('flight tickets stay on while requests are open, with their number and the way to them (T-0297)', async () => {
    const api = setup([
      http.patch(ITEM, () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field: 'stopped', code: 'IN_OPEN_TICKETS' }, { field: 'ticket_count', code: '4' }] } }, { status: 409 })),
    ]);
    const { user } = await open('additions', api, { codes: [...ALL, 'payroll.ticket.read', 'payroll.ticket.manage'] });
    await user.click(row('ADD_READY_FLIGHT_TICKET').getByRole('switch'));
    const question = await dialog();
    expect(await question.findByText(/لأن طلبات تذاكر تنتظر القرار.*عددها: 4\./)).toBeInTheDocument();
    expect(question.getByRole('link', { name: 'افتح تذاكر الموظفين' })).toHaveAttribute('href', '/tickets/manage');
    expect(question.getByText('لا يمكن طلب تذاكر طيران جديدة ما دام موقوفًا.')).toBeInTheDocument();
  });

  it('deleting it is refused the same way; who may not open the trips gets no link', async () => {
    const api = setup([http.delete(ITEM, openTrips('code'))]);
    const { user } = await open('additions', api);
    await user.click(row('ADD_READY_BUSINESS_TRIP').getByRole('button', { name: /^حذف/ }));
    const question = await dialog();
    await user.click(question.getByRole('button', { name: 'حذف' }));
    expect(await question.findByText(OPEN_TRIPS)).toBeInTheDocument();
    expect(question.queryByRole('link')).toBeNull();
  });

  it('housing stays on while somebody has it in the contract, with the number of people; else it goes off at once', async () => {
    const api = setup();
    const { user } = await open('allowances', api);
    await user.click(row('HOUSING').getByRole('switch'));
    expect(await (await dialog()).findByText(/^لا يُوقف بدل السكن ما دام في عقود موظفين\. عدد الموظفين: [1-9]/)).toBeInTheDocument();
    expect(screen.queryByText('ليس عند أي موظف الآن.')).toBeNull();
    expect(row('HOUSING').getByRole('switch', { hidden: true })).toBeChecked();
    for (const contracts of api.db.people.contracts.values()) for (const contract of contracts) contract.housing_allowance = 0;
    await user.keyboard('{Escape}');
    await user.click(row('HOUSING').getByRole('switch'));
    expect(await screen.findByText('أُوقف «بدل سكن».')).toBeInTheDocument();
    expect(row('HOUSING').getByText('غير نشط')).toBeInTheDocument();
  });
});

describe('deleting', () => {
  it('one that is used stays: how often, and turned off in place of it', async () => {
    const api = setup();
    await api.use('NAME_DEMO1');
    api.run.status = 'REVIEWED';
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO1').getByRole('button', { name: /^حذف/ }));
    const question = await dialog();
    expect(question.getByRole('alert')).toHaveTextContent(/هذا البند مستخدم، فلا يُحذف\. .*مرات الاستخدام: 1/);
    expect(question.queryByRole('button', { name: 'حذف' })).toBeNull();
    // What turning it off leaves as it is, before it is pressed (q1102-4).
    expect(question.getByText('البنود المسجلة به من قبل (عددها 1) تبقى بمبالغها.')).toBeInTheDocument();
    await user.click(question.getByRole('button', { name: 'إيقافه بدلًا من حذفه' }));
    expect(await screen.findByText('أُوقف «عجز الصندوق».')).toBeInTheDocument();
    expect(api.writes().at(-1)?.body).toEqual({ stopped: true, expected_version: 1 });
  });

  it('an allowance somebody has: turning it off in place of it says that he keeps it (q1102-4)', async () => {
    const { user } = await open('allowances', setup());
    await user.click(row('PHONE').getByRole('button', { name: /^حذف/ }));
    const question = await dialog();
    expect(question.getByText(/^من عنده البدل الآن أو من تاريخ قادم \(عددهم [1-9]\d*\) يبقى له ويُصرف له/)).toBeInTheDocument();
    expect(question.getByRole('button', { name: 'إيقافه بدلًا من حذفه' })).toBeInTheDocument();
  });

  it('used meanwhile: the server says by how many people and runs', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await api.use('NAME_DEMO1');
    await user.click(row('NAME_DEMO1').getByRole('button', { name: /^حذف/ }));
    const question = await dialog();
    await user.click(question.getByRole('button', { name: 'حذف' }));
    expect(await question.findByText('عدد الموظفين: 1')).toBeInTheDocument();
    expect(question.getByText('عدد المسيرات: 1')).toBeInTheDocument();
    expect(question.getByRole('button', { name: 'إيقافه بدلًا من حذفه' })).toBeInTheDocument();
  });

  it('a ready one leaves the list, is offered in the form of a new one, and comes back turned on', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await user.click(row('TRAFFIC_FINE').getByRole('button', { name: /^حذف/ }));
    // The server alone knows whether it was used (q1102-3).
    expect((await dialog()).getByText(/^إن لم يستخدمه أحد من قبل، يختفي من القائمة.*وإن كان مستخدمًا فلن يُحذف\.$/)).toBeInTheDocument();
    await user.click((await dialog()).getByRole('button', { name: 'حذف' }));
    await screen.findByText(/^حُذف «مخالفة مرورية» من القائمة\. لإعادته افتح نموذج الإضافة/);
    expect(document.querySelector('[data-item="TRAFFIC_FINE"]')).toBeNull();
    await user.click(screen.getByRole('link', { name: 'إضافة: الخصومات' }));
    await page();
    await user.click(screen.getByRole('button', { name: 'إعادة: مخالفة مرورية' }));
    expect(await screen.findByText('عاد «مخالفة مرورية» إلى القائمة، وهو مفعّل.')).toBeInTheDocument();
    expect(row('TRAFFIC_FINE').getByRole('switch')).toBeChecked();
    expect(screen.queryByRole('form')).toBeNull();
  });

  it('the name of one that was taken off leads to putting it back; what is typed stays while another comes back', async () => {
    const api = setup();
    api.db.payItems.removed.add('DEDUCTION DAMAGE_OR_LOSS').add('DEDUCTION PHONE_BILL');
    const { user } = await open('deductions', api);
    await user.click(screen.getByRole('link', { name: 'إضافة: الخصومات' }));
    const form = await page();
    await user.type(form.getByLabelText(/^الاسم \(بالإنجليزية\)/), 'Damage');
    await user.type(form.getByLabelText(/^الاسم \(بالعربية\)/), 'أضرار في أصول');
    await user.click(screen.getByRole('button', { name: 'إعادة: فاتورة هاتف' }));
    expect(await screen.findByText('عاد «فاتورة هاتف» إلى القائمة، وهو مفعّل.')).toBeInTheDocument();
    expect(form.getByLabelText(/^الاسم \(بالعربية\)/)).toHaveValue('أضرار في أصول');
    await user.selectOptions(form.getByRole('combobox', { name: /سند/ }), within(form.getByRole('combobox', { name: /سند/ })).getAllByRole('option')[1]!);
    await user.click(press('إرسال'));
    await user.click(await screen.findByRole('button', { name: 'إعادة «أضرار في أصول»' }));
    expect(await screen.findByText('عاد «أضرار في أصول» إلى القائمة، وهو مفعّل.')).toBeInTheDocument();
    expect(api.db.payItems.removed.size).toBe(0);
  });

  it('a name another one was joined into: the question and the refusal are true (q992-4)', async () => {
    const api = setup();
    Object.assign(api.db.entryNames[0]!, { joined_into: 'NAME_DEMO2', stopped_at: '2026-12-01T00:00:00Z' });
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO2').getByRole('button', { name: /^حذف/ }));
    const question = await dialog();
    expect(question.getByText(/وإن دُمج فيه اسم آخر فلن يُحذف/)).toBeInTheDocument();
    await user.click(question.getByRole('button', { name: 'حذف' }));
    expect(await question.findByRole('alert')).toHaveTextContent('أو دُمج فيه اسم آخر');
  });

  it('asks, then takes the unused item away', async () => {
    const api = setup();
    const { user } = await open('deductions', api);
    await user.click(row('NAME_DEMO2').getByRole('button', { name: /^حذف/ }));
    await user.click((await dialog()).getByRole('button', { name: 'حذف' }));
    await screen.findByText('حُذف «نقص الكاشير».');
    expect(document.querySelector('[data-item="NAME_DEMO2"]')).toBeNull();
    expect(api.db.entryNames.some(({ code }) => code === 'NAME_DEMO2')).toBe(false);
  });

  it.each([
    ['code', 'ITEM_USED', /استُخدم من قبل في مسير أو راتب أو قسيمة، أو دُمج فيه اسم آخر/],
    ['code', 'READY_ITEM', /بند جاهز لكل الشركات، فلا يُحذف/],
    ['code', 'CONTRACT_ITEM', /جزء من عقد الموظف/],
  ])('the refusal %s %s has its own sentence', async (field, code, text) => {
    const { user } = await open('deductions', setup([http.delete(ITEM, refuse(409, field, code))]));
    await user.click(row('NAME_DEMO2').getByRole('button', { name: /^حذف/ }));
    const question = await dialog();
    await user.click(question.getByRole('button', { name: 'حذف' }));
    expect(await question.findByText(text)).toBeInTheDocument();
    expect(question.getAllByRole('alert')).toHaveLength(1);
  });
});

it('reads in English', async () => {
  const { user } = await open('allowances', setup(), { locale: 'en' });
  await user.click(row('TRANSPORT').getByRole('switch', { name: 'Use “Transportation”' }));
  expect(await (await dialog()).findByText(/amounts in runs that were not sent yet/)).toBeInTheDocument();
});
