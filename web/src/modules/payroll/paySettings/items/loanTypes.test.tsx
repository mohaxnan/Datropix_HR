import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { seedLoanTypes } from '@/mocks/loanTypeHandlers';
import { createLoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// The company's own types of loan and the wage of the cap (T-0279 S4), on the loans tab of the pay items.

const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: 'x', request_id: 'r-1', details } }, { status });

/** Two ready types, one of the company with a loan, one of the company that is off. */
function open({ extra = [], locale, more = '', prepare }: { extra?: RequestHandler[]; locale?: 'en'; more?: string; prepare?: (db: ReturnType<typeof createLoansDb>) => void } = {}) {
  const db = createLoansDb();
  seedLoanTypes(db, db.loans[0]!);
  prepare?.(db);
  const sent: Array<[method: string, body: unknown]> = [];
  const spy = http.all('*/v1/*', async ({ request }) => {
    if (request.method !== 'GET') sent.push([request.method, request.body ? await request.clone().json() : null]);
  });
  const client = createMockApiClient([spy, ...extra, ...createSettingsHandlers({ loans: db }), ...createLoansHandlers(db)]);
  window.history.replaceState(null, '', `/admin/settings/pay-components?tab=loans${more}`);
  return { db, sent, client, ...renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(['loans.loan.manage']), ...(locale ? { locale } : {}) }) };
}
const row = (key: string) => within(document.querySelector<HTMLElement>(`[data-item="${key}"]`)!);
const car = (db: ReturnType<typeof createLoansDb>) => db.types[2]!;
const off = (db: ReturnType<typeof createLoansDb>) => db.types[3]!;
const addButton = () => screen.findByRole('link', { name: 'إضافة سلفة' });
/** The page of a type: its form, and the buttons in its head. */
const page = async (name: string) => {
  await screen.findByRole('form', { name });
  return within(document.body);
};
const dialog = async (name: string) => within(await screen.findByRole('dialog', { name }));
type Form = Awaited<ReturnType<typeof dialog>>;
const way = (form: Form, name: RegExp) => form.getByRole('checkbox', { name });

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the types of loan', () => {
  it('stand in a table with their state, description and what can be done', async () => {
    const { db, user } = open();
    await addButton();
    expect(row('LOAN').getByText('Loan')).toBeInTheDocument();
    expect(row(car(db).names.id).getAllByText('لشراء سيارة، بعد موافقة المدير المالي.').length).toBeGreaterThan(0);
    await user.click(row(car(db).names.id).getByRole('button', { name: 'معلومات عن «سلفة السيارة»' }));
    expect(await screen.findByText('عدد السلف: 1')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(row(off(db).names.id).getByText('غير نشط')).toBeInTheDocument();
    expect(row(off(db).names.id).getByRole('button', { name: 'حذف: سلفة الزواج' })).toBeInTheDocument();
    expect(row(off(db).names.id).getByRole('switch')).not.toBeChecked();
  });

  it('are read only for who may not change them', async () => {
    open({ extra: [http.get('*/v1/loan-types', () => HttpResponse.json({ items: [], may_change: false }))] });
    await screen.findByRole('table', { name: 'السلف' });
    expect(screen.queryByRole('link', { name: 'إضافة سلفة' })).toBeNull();
  });

  it('say when they cannot be read, beside a policy that still works', async () => {
    let fail = true;
    const { user } = open({ extra: [http.get('*/v1/loan-types', () => (fail ? error(500, 'INTERNAL') : undefined))] });
    const again = await screen.findByRole('button', { name: /المحاولة/ });
    expect(screen.getByRole('combobox', { name: 'يُحسب بناء على' })).toBeInTheDocument();
    fail = false;
    await user.click(again);
    expect(await addButton()).toBeInTheDocument();
  });
});

describe('a new type', () => {
  it('starts in the run as the default, which stays ticked, and is added with both names', async () => {
    const { db, sent, user } = open();
    await user.click(await addButton());
    const form = await page('إضافة سلفة');
    // The list stays mounted behind the form, and does not name the browser tab then.
    expect(document.title).toBe('إضافة سلفة - مكونات الراتب');
    expect(way(form, /داخل مسير الرواتب/)).toBeChecked();
    expect(way(form, /داخل مسير الرواتب/)).toBeDisabled();
    expect(way(form, /صرف يدوي/)).not.toBeChecked();
    // Before the two ways, so that a phone shows it above "Add".
    expect(form.getByText(/يسري اختيارك على السلف التي تُطلب بعد حفظه/).compareDocumentPosition(way(form, /داخل مسير/))).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(form.getByText(/يسري اختيارك على السلف التي تُطلب بعد حفظه/)).toBeInTheDocument();
    await user.click(form.getByRole('button', { name: 'إرسال' }));
    expect(form.getAllByText('الحقل مطلوب')).toHaveLength(2);
    await waitFor(() => expect(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ })).toHaveFocus());
    expect(sent).toEqual([]);
    await user.type(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ }), 'Urgent  loan');
    await user.type(form.getByRole('textbox', { name: /الاسم \(بالعربية\)/ }), 'سلفة عاجلة');
    await user.click(form.getByRole('button', { name: 'إرسال' }));
    expect(await screen.findByText('أُضيف «سلفة عاجلة».')).toBeInTheDocument();
    expect(sent).toEqual([['POST', { name_ar: 'سلفة عاجلة', name_en: 'Urgent loan', payout_ways: ['IN_RUN'], default_payout: 'IN_RUN' }]]);
    expect(row(db.types.at(-1)!.names.id).getByRole('switch')).toBeChecked();
  });

  it('"set as default" ticks the other way too, frees the first one and keeps the focus, by keyboard', async () => {
    const { sent, user } = open();
    await user.click(await addButton());
    const form = await page('إضافة سلفة');
    await user.type(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ }), 'A');
    await user.type(form.getByRole('textbox', { name: /الاسم \(بالعربية\)/ }), 'أ');
    form.getByRole('button', { name: 'تعيين كافتراضي: صرف يدوي خارج النظام' }).focus();
    await user.keyboard('{Enter}');
    await waitFor(() => expect(form.getByText('الإعداد الافتراضي').parentElement).toHaveFocus());
    expect(way(form, /صرف يدوي/)).toBeChecked();
    expect(way(form, /صرف يدوي/)).toBeDisabled();
    expect(way(form, /داخل مسير/)).toBeChecked();
    await user.click(way(form, /داخل مسير/));
    await user.click(form.getByRole('button', { name: 'إرسال' }));
    await waitFor(() => expect(sent).toHaveLength(1));
    expect(sent[0]![1]).toMatchObject({ payout_ways: ['OUTSIDE'], default_payout: 'OUTSIDE' });
  });

  it.each([
    ['ar', 'سلفة الزواج', 'Other', /الاسم \(بالعربية\)/],
    ['en', 'أخرى', 'marriage loan', /الاسم \(بالإنجليزية\)/],
  ])('a taken name is said at its field: %s', async (_language, name_ar, name_en, at) => {
    const { user } = open();
    await user.click(await addButton());
    const form = await page('إضافة سلفة');
    await user.type(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ }), name_en);
    await user.type(form.getByRole('textbox', { name: /الاسم \(بالعربية\)/ }), name_ar);
    await user.click(form.getByRole('button', { name: 'إرسال' }));
    await waitFor(() => expect(form.getByRole('textbox', { name: at })).toHaveAccessibleDescription(/لدى شركتك نوع سلفة بهذا الاسم/));
  });

  it('whose answer is lost is looked up and not added twice', async () => {
    let lose = true;
    const lost = http.post('*/v1/loan-types', async ({ request }) => {
      if (!lose) return undefined;
      lose = false;
      const { name_ar, name_en } = (await request.clone().json()) as { name_ar: string; name_en: string };
      api.db.types.push({ ...api.db.types[3]!, names: { id: 'n1', name_ar, name_en }, stopped_at: null });
      return error(503, 'SERVICE_UNAVAILABLE');
    });
    const api = open({ extra: [lost] });
    await api.user.click(await addButton());
    const form = await page('إضافة سلفة');
    await api.user.type(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ }), 'New');
    await api.user.type(form.getByRole('textbox', { name: /الاسم \(بالعربية\)/ }), 'جديدة');
    await api.user.click(form.getByRole('button', { name: 'إرسال' }));
    expect(await screen.findByText('أُضيف «جديدة».')).toBeInTheDocument();
    expect(api.db.types).toHaveLength(5);
  });
});

describe('the page of a type', () => {
  it('stands in the place of the tab; leaving with something typed asks, and the link gets the focus back', async () => {
    const { sent, user } = open();
    await user.click(await addButton());
    const form = await page('إضافة سلفة');
    expect(form.queryByRole('table', { name: 'السلف' })).toBeNull();
    expect(form.getByRole('heading', { level: 1, name: 'إضافة سلفة' })).toBeInTheDocument();
    await user.type(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ }), 'Trip');
    await user.click(form.getByRole('link', { name: 'العودة إلى السلف' }));
    await user.click((await dialog('عندك تغييرات لم تُحفظ')).getByRole('button', { name: 'اخرج بلا حفظ' }));
    await waitFor(() => expect(screen.queryByRole('form', { name: 'إضافة سلفة' })).toBeNull());
    await waitFor(() => expect(screen.getByRole('link', { name: 'إضافة سلفة' })).toHaveFocus());
    expect(sent).toEqual([]);
  });

  it('opens from its address; an unknown one shows the list and says so', async () => {
    const first = open({ more: '&item=new' });
    await page('إضافة سلفة');
    first.unmount();
    open({ more: '&item=nobody' });
    expect(await screen.findByText(/^لا يوجد نوع سلفة بهذا العنوان/)).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'السلف' })).toBeInTheDocument();
  });

  it('after a save the list says what was saved, and has the focus there', async () => {
    const { db, user } = open();
    await addButton();
    await user.click(row(car(db).names.id).getByRole('link', { name: /تعديل/ }));
    const form = await page('تعديل سلفة السيارة');
    await user.type(form.getByRole('textbox', { name: /الوصف/ }), ' ثانية');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(screen.getByText('حُفظ «سلفة السيارة».').closest('[role="status"]')).toHaveFocus());
    expect(window.location.search).toBe('?tab=loans');
  });
});

describe('a type that is there', () => {
  it('sends only what changed, and its loans take the new name', async () => {
    const { db, sent, user } = open();
    await addButton();
    await user.click(row(car(db).names.id).getByRole('link', { name: 'تعديل: سلفة السيارة' }));
    const form = await page('تعديل سلفة السيارة');
    const name = form.getByRole('textbox', { name: /الاسم \(بالعربية\)/ });
    await user.clear(name);
    await user.type(name, 'سلفة مركبة');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await screen.findByText('حُفظ «سلفة مركبة».')).toBeInTheDocument();
    expect(sent).toEqual([['PATCH', { name_ar: 'سلفة مركبة', expected_version: 1 }]]);
    expect(db.loans[0]!.loan_type!.name_ar).toBe('سلفة مركبة');
  });

  it('changed by somebody else first: his values are shown, and what was typed stays', async () => {
    const { db, user } = open();
    await addButton();
    await user.click(row(car(db).names.id).getByRole('link', { name: /تعديل/ }));
    const form = await page('تعديل سلفة السيارة');
    const about = form.getByRole('textbox', { name: /الوصف/ });
    await user.clear(about);
    await user.type(about, 'وصفي');
    car(db).names.name_en = 'Vehicle loan';
    car(db).version = 2;
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    expect(await form.findByRole('alert')).toHaveTextContent(/غيّر شخص آخر هذه القيم قبلك: الاسم بالإنجليزية/);
    expect(form.getByRole('textbox', { name: /الاسم \(بالإنجليزية\)/ })).toHaveValue('Vehicle loan');
    expect(about).toHaveValue('وصفي');
    await user.click(form.getByRole('button', { name: 'حفظ التغييرات' }));
    await waitFor(() => expect(car(db).description).toBe('وصفي'));
  });

  it('is deleted after a question; used meanwhile, it is not and the reason is said', async () => {
    const { client, db, unmount, user } = open();
    await addButton();
    await user.click(row(off(db).names.id).getByRole('button', { name: /حذف/ }));
    db.loans[1]!.loan_type = off(db).names;
    const question = await dialog('حذف «سلفة الزواج»؟');
    await user.click(question.getByRole('button', { name: 'حذف' }));
    expect(await question.findByRole('alert')).toHaveTextContent('سلفة واحدة على الأقل مسجلة به');
    db.loans[1]!.loan_type = db.types[0]!.names;
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    // The list was read again and says how many there are; it is read anew with the next visit.
    expect(row(off(db).names.id).getByRole('button', { name: /^معلومات عن/ })).toBeInTheDocument();
    unmount();
    window.history.replaceState(null, '', '/admin/settings/pay-components?tab=loans');
    const again = renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(['loans.loan.manage']) });
    await addButton();
    await again.user.click(row(off(db).names.id).getByRole('button', { name: /حذف/ }));
    await again.user.click((await dialog('حذف «سلفة الزواج»؟')).getByRole('button', { name: 'حذف' }));
    expect(await screen.findByText('حُذف «سلفة الزواج».')).toBeInTheDocument();
    expect(db.types).toHaveLength(3);
  });

  it('one that loans have, and a ready one, stay: how many, and turned off in place of it', async () => {
    const { db, sent, user } = open();
    await addButton();
    await user.click(row('LOAN').getByRole('button', { name: /حذف/ }));
    const ready = await dialog('حذف «سلفة»؟');
    expect(ready.getByRole('alert')).toHaveTextContent('هذا نوع جاهز لكل الشركات');
    expect(ready.queryByRole('button', { name: 'حذف' })).toBeNull();
    await user.keyboard('{Escape}');
    await user.click(row(car(db).names.id).getByRole('button', { name: /حذف/ }));
    const used = await dialog('حذف «سلفة السيارة»؟');
    expect(used.getByRole('alert')).toHaveTextContent('عدد السلف: 1');
    await user.click(used.getByRole('button', { name: 'إيقافه بدلًا من حذفه' }));
    expect(await screen.findByText('أُوقف «سلفة السيارة».')).toBeInTheDocument();
    expect(sent).toEqual([['PATCH', { stopped: true, expected_version: 1 }]]);
  });

  it('is turned off after a question and on at once, by keyboard too', async () => {
    const { db, sent, user } = open();
    const toggle = await screen.findByRole('switch', { name: 'استخدام «سلفة على الراتب»' });
    toggle.focus();
    await user.keyboard(' ');
    const question = await dialog('إيقاف «سلفة على الراتب»؟');
    expect(sent).toEqual([]);
    await user.click(question.getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «سلفة على الراتب».')).toBeInTheDocument();
    expect(sent).toEqual([['PATCH', { stopped: true, expected_version: 1 }]]);
    expect(row('ADVANCE').getByText('غير نشط')).toBeInTheDocument();
    await user.click(row('ADVANCE').getByRole('switch'));
    await waitFor(() => expect(db.types[1]!.stopped_at).toBeNull());
  });

  it('held back by the policy, it is not active, and turning it on changes the policy', async () => {
    const api = open();
    await addButton();
    // As the settings page of before left it.
    await api.client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: 'loans.advance_enabled', value: false }] } });
    api.unmount();
    window.history.replaceState(null, '', '/admin/settings/pay-components?tab=loans&focus=loans.advance_enabled');
    const { user } = renderScreen(<SettingsRoutePage />, { client: api.client, permissions: grantedPermissions(['loans.loan.manage']) });
    const toggle = await screen.findByRole('switch', { name: 'استخدام «سلفة على الراتب»' });
    await waitFor(() => expect(toggle).toHaveFocus());
    expect(toggle).not.toBeChecked();
    await user.click(toggle);
    // Nobody was asked, so it is said.
    expect(await screen.findByText(/^فُعّل «سلفة على الراتب»\. يتغير معه إعداد للشركة أيضًا/)).toBeInTheDocument();
    expect(api.db.advanceEnabled).toBe(true);
    expect(api.sent.filter(([, body]) => body && 'stopped' in (body as object))).toEqual([]);
  });

  const turnOn = (user: ReturnType<typeof open>['user']) => user.click(row('ADVANCE').getByRole('switch'));
  /** A change that did not end well shows its question. */
  const asked = async (user: ReturnType<typeof open>['user']) => {
    const question = await dialog('تفعيل «سلفة على الراتب»؟');
    return { question, press: () => user.click(question.getByRole('button', { name: 'تفعيل' })) };
  };
  const policyOff = (client: ReturnType<typeof open>['client']) => client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: 'loans.advance_enabled', value: false }] } });
  const policySent = (sent: Array<[string, unknown]>) => sent.filter(([, body]) => JSON.stringify(body).includes('"value":true'));

  it('held back by somebody else after the page opened: turning it on turns the policy on too, and says so', async () => {
    const { client, db, sent, user } = open();
    await addButton();
    await policyOff(client);
    // Any change reads the types again; the settings on the page still say "on".
    await user.click(row(car(db).names.id).getByRole('switch'));
    await user.click((await dialog('إيقاف «سلفة السيارة»؟')).getByRole('button', { name: 'إيقاف' }));
    await waitFor(() => expect(row('ADVANCE').getByText('غير نشط')).toBeInTheDocument());
    await turnOn(user);
    expect(await screen.findByText(/^فُعّل «سلفة على الراتب»\. يتغير معه إعداد للشركة أيضًا/)).toBeInTheDocument();
    expect(policySent(sent)).toHaveLength(1);
    expect(db.advanceEnabled).toBe(true);
    expect(row('ADVANCE').getByRole('switch')).toBeChecked();
  });

  it('stopped, and the policy turned off unseen: not called active, and the setting changes only after he is asked', async () => {
    const { client, db, sent, user } = open({ prepare: (before) => (before.types[1]!.stopped_at = '2026-12-01T00:00:00Z') });
    await addButton();
    await policyOff(client);
    await turnOn(user);
    const { question, press } = await asked(user);
    expect(await question.findByRole('alert')).toHaveTextContent('إعداد الشركة «السلفة على الراتب» موقوف');
    expect(policySent(sent)).toEqual([]);
    expect(question.getByText(/يتغير معه إعداد للشركة أيضًا/)).toBeInTheDocument();
    await press();
    expect(await screen.findByText('فُعّل «سلفة على الراتب».')).toBeInTheDocument();
    expect(db.advanceEnabled).toBe(true);
  });

  it('the type is saved and the policy is not: says which half, and trying again sends only the other', async () => {
    let fail = false;
    const { client, db, sent, unmount } = open({
      prepare: (before) => (before.types[1]!.stopped_at = '2026-12-01T00:00:00Z'),
      extra: [http.patch('*/v1/tenancy/settings', () => (fail ? error(403, 'FORBIDDEN') : undefined))],
    });
    await addButton();
    await policyOff(client);
    unmount();
    const again = renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(['loans.loan.manage']) });
    await addButton();
    fail = true;
    await turnOn(again.user);
    const { question, press } = await asked(again.user);
    expect(await question.findByText(/^حُفظ تفعيل «سلفة على الراتب»، أما إعداد الشركة «السلفة على الراتب» فلم يُحفظ\./)).toBeInTheDocument();
    expect(question.getByText(/ليست لديك صلاحية لإجراء هذا التغيير/)).toBeInTheDocument();
    expect(db.types[1]!.stopped_at).toBeNull();
    expect(screen.queryByText('فُعّل «سلفة على الراتب».')).toBeNull();
    fail = false;
    await press();
    expect(await screen.findByText('فُعّل «سلفة على الراتب».')).toBeInTheDocument();
    expect(sent.filter(([, body]) => body && 'stopped' in (body as object))).toHaveLength(1);
  });

  it('the last one on offer warns that nobody can ask for a loan then', async () => {
    const { user } = open({ prepare: (db) => db.types.splice(1) });
    await user.click(await screen.findByRole('switch'));
    expect((await dialog('إيقاف «سلفة»؟')).getByText(/هذا آخر نوع متاح/)).toBeInTheDocument();
  });
});

describe('the wage of the cap', () => {
  it('stands beside the number of wages and is saved as it is chosen; what it means stands behind its mark', async () => {
    const { sent, user } = open();
    const wage = await screen.findByRole('combobox', { name: 'يُحسب بناء على' });
    expect(within(wage).getAllByRole('option').map((option) => option.textContent)).toEqual(['كامل الراتب', 'الراتب الأساسي']);
    await user.click(screen.getByRole('button', { name: 'معلومات عن «يُحسب بناء على»' }));
    expect(await screen.findByText(/^كامل الراتب: الأساسي والسكن/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.selectOptions(wage, 'الراتب الأساسي');
    expect(await screen.findByText('حُفظت سياسة السلف. تُطبّق على الطلبات الجديدة فقط.')).toBeInTheDocument();
    expect(sent).toEqual([['PATCH', { changes: [{ key: 'loans.wage_basis', value: 'BASIC_WAGE' }] }]]);
  });

  it('is in English too, with the form', async () => {
    const { user } = open({ locale: 'en' });
    expect(await screen.findByRole('combobox', { name: 'Worked out from' })).toHaveDisplayValue('Full wage');
    await user.click(await screen.findByRole('link', { name: 'Add a loan type' }));
    const form = await page('Add a loan type');
    expect(form.getByText(/Your choice holds for loans asked for after it is saved/)).toBeInTheDocument();
    expect(form.getByRole('button', { name: 'Set as default: By hand, outside the system' })).toBeInTheDocument();
  });
});
