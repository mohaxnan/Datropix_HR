import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { seedLoanEntities } from '@/mocks/loanEntityHandlers';
import { seedLoanTypes } from '@/mocks/loanTypeHandlers';
import { createLoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES } from '@/mocks/peopleData';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// The loan settings of each legal entity (T-0280 S4c). The first one follows the company; the second allows two basic wages
// and has the car loan off. The company: three full wages.

const [FIRST, SECOND] = MOCK_LEGAL_ENTITIES.map(({ id }) => id) as [string, string];
type Db = ReturnType<typeof createLoansDb>;
const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r-1', details } }, { status });

function open({ extra = [], locale, more = '', prepare }: { extra?: RequestHandler[]; locale?: 'en'; more?: string; prepare?: (db: Db) => void } = {}) {
  const db = createLoansDb();
  seedLoanTypes(db, db.loans[0]!);
  seedLoanEntities(db);
  const sent: unknown[] = [];
  const spy = http.all('*/v1/*', async ({ request }) => {
    if (request.method !== 'GET') sent.push(await request.clone().json());
  });
  const client = createMockApiClient([spy, ...extra, ...createSettingsHandlers({ loans: db }), ...createLoansHandlers(db)]);
  prepare?.(db);
  window.history.replaceState(null, '', `/admin/settings/pay-components?tab=loans${more}`);
  return { db, sent, ...renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(['loans.loan.manage']), ...(locale ? { locale } : {}) }) };
}
const pick = () => screen.findByRole('combobox', { name: 'الجهة القانونية' });
const wages = () => screen.findByRole('combobox', { name: 'أقصى عدد رواتب شهرية للسلفة' });
const wagesNow = () => screen.getByRole('combobox', { name: 'أقصى عدد رواتب شهرية للسلفة' });
const several = () => screen.getByRole('checkbox', { name: 'إتاحة أكثر من سلفة نشطة للموظف في الوقت نفسه (لا يؤثر على حد السلفة)' });
/** The policy stands first; the other limits have a button of their own. */
const save = () => screen.getAllByRole('button', { name: 'حفظ التغييرات' })[0]!;
const row = (key: string) => within(document.querySelector<HTMLElement>(`[data-item="${key}"]`)!);
const carId = (db: Db) => db.types[2]!.names.id;
const dialog = async (name: string | RegExp) => within(await screen.findByRole('dialog', { name }));
const options = (box: HTMLElement) => within(box).getAllByRole('option').map((option) => option.textContent);

afterEach(() => window.history.replaceState(null, '', '/'));

describe('which legal entity', () => {
  it('is not asked in a company with one, which changes the values of the company', async () => {
    open({ prepare: (db) => (db.entities.ids = [FIRST]) });
    await wages();
    expect(screen.queryByRole('combobox', { name: 'الجهة القانونية' })).toBeNull();
    expect(screen.queryByText(/إعداد الشركة/)).toBeNull();
  });

  it('is the first one as the page opens, and its page says that the setting of the company holds', async () => {
    open();
    expect(await pick()).toHaveValue(FIRST);
    expect(options(await pick())).toEqual(['شركة المثال للتجارة', 'مؤسسة النموذج للخدمات', 'إعداد الشركة (لكل الجهات)']);
    expect(await screen.findByText(/«شركة المثال للتجارة» ليس لها سياسة خاصة بها/)).toBeInTheDocument();
    expect(wagesNow()).toHaveValue('3');
    expect(options(wagesNow())).toHaveLength(25);
    expect(screen.queryByRole('button', { name: 'الرجوع إلى إعداد الشركة' })).toBeNull();
  });

  it('another one shows its own values and which of them follow the company', async () => {
    const { user } = open();
    await user.selectOptions(await pick(), SECOND);
    expect(await screen.findByText(/إعداد خاص بها في: .*، «يُحسب بناء على»\. والباقي من إعداد الشركة/)).toBeInTheDocument();
    expect(wagesNow()).toHaveValue('2');
    expect(screen.getByRole('combobox', { name: 'يُحسب بناء على' })).toHaveValue('BASIC_WAGE');
  });

  it('the setting of the company names who has one of his own', async () => {
    const { user } = open();
    await user.selectOptions(await pick(), '');
    expect(await screen.findByText(/جهات لها إعداد خاص: مؤسسة النموذج للخدمات/)).toBeInTheDocument();
    expect(options(wagesNow())).toHaveLength(26);
    expect(screen.getByRole('link', { name: 'إضافة سلفة' })).toBeInTheDocument();
  });

  it('the setting of the company names one he may not change, as it stands now', async () => {
    const { db, user } = open({ prepare: (now) => (now.entities.readOnly = new Set([SECOND])) });
    await pick();
    db.entities.policies.set(FIRST, { max_wage_multiple: 7, wage_basis: null, one_active: null, version: 1 });
    await user.selectOptions(await pick(), '');
    expect(await screen.findByText(/جهات لها إعداد خاص: شركة المثال للتجارة، مؤسسة النموذج للخدمات/)).toBeInTheDocument();
  });

  it('a type is turned off for the company: who has his own setting keeps it', async () => {
    const { db, user } = open();
    await user.selectOptions(await pick(), '');
    await waitFor(() => expect(row(carId(db)).getByRole('switch')).toBeChecked());
    await user.click(row(carId(db)).getByRole('switch'));
    expect((await dialog('إيقاف «سلفة السيارة»؟')).getByText('الجهة التي لها إعداد خاص بهذا النوع يبقى لها إعدادها.')).toBeInTheDocument();
  });

  it('the same in a company whose only legal entity has a setting of its own (q1016-9)', async () => {
    const { db, user } = open({ prepare: (all) => (all.entities.ids = [SECOND]) });
    await user.selectOptions(await pick(), '');
    await waitFor(() => expect(row(carId(db)).getByRole('switch')).toBeChecked());
    await user.click(row(carId(db)).getByRole('switch'));
    expect((await dialog('إيقاف «سلفة السيارة»؟')).getByText('الجهة التي لها إعداد خاص بهذا النوع يبقى لها إعدادها.')).toBeInTheDocument();
  });

  it('the search of the settings comes to the value of the company', async () => {
    open({ more: '&focus=loans.max_wage_multiple' });
    expect(await pick()).toHaveValue('');
    await waitFor(() => expect(wagesNow()).toHaveFocus());
  });

  it('only those he looks after are offered, without what is the company’s', async () => {
    const { user } = open({
      prepare: (db) => (db.entities.readsCompany = false),
      extra: [http.get('*/v1/tenancy/settings', () => error(403, 'PERMISSION_DENIED'))],
    });
    expect(options(await pick())).toEqual(['شركة المثال للتجارة', 'مؤسسة النموذج للخدمات']);
    expect(await wages()).toBeEnabled();
    expect(screen.queryByRole('heading', { name: 'حدود أخرى' })).toBeNull();
    expect(screen.queryByRole('link', { name: 'إضافة سلفة' })).toBeNull();
    await waitFor(() => expect(document.querySelector('[data-item="LOAN"]')).not.toBeNull());
    // How many loans a type has is for who reads the values of the company.
    // Not the same as "none" (q1081-4).
    expect(screen.getAllByText('عدد السلف بهذا النوع لا يظهر لك.').length).toBeGreaterThan(0);
    expect(screen.queryByText(/^عدد السلف: /)).toBeNull();
    await user.selectOptions(await pick(), SECOND);
    await waitFor(() => expect(wagesNow()).toHaveValue('2'));
  });

  it('what he may not change is text', async () => {
    open({ prepare: (db) => (db.entities.readOnly = new Set([FIRST, SECOND])) });
    expect(await screen.findByText('3 رواتب شهرية')).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'أقصى عدد رواتب شهرية للسلفة' })).toBeNull();
    await waitFor(() => expect(document.querySelector('[data-item="LOAN"]')).not.toBeNull());
    expect(row('LOAN').queryByRole('switch')).toBeNull();
  });

  it('nobody he may read: denied', async () => {
    open({ extra: [http.get('*/v1/loan-policy/legal-entities', () => error(403, 'PERMISSION_DENIED'))] });
    expect(await screen.findByText(/لا تظهر لك سياسة السلف/)).toBeInTheDocument();
  });
});

describe('the policy of a legal entity', () => {
  it('only what is changed becomes its own; the rest stays with the company', async () => {
    const { db, sent, user } = open();
    await user.selectOptions(await wages(), '25');
    expect(wagesNow()).toHaveAccessibleDescription(/يصبح خاصًا بهذه الجهة بعد الحفظ/);
    await user.click(save());
    expect(await screen.findByText(/حُفظت سياسة السلف لـ«شركة المثال للتجارة»/)).toBeInTheDocument();
    expect(sent).toEqual([{ expected_version: 0, max_wage_multiple: 25, wage_basis: null, one_active: null }]);
    expect(wagesNow()).toHaveAccessibleDescription(/خاص بهذه الجهة/);
    expect(db.entities.company.max_wage_multiple).toBe(3);
    await user.click(several());
    await user.click(save());
    await waitFor(() => expect(sent).toHaveLength(2));
    expect(sent[1]).toEqual({ expected_version: 1, max_wage_multiple: 25, wage_basis: null, one_active: true });
  });

  it('"no limit" stands there while the company has none, and cannot be stated', async () => {
    const { user } = open({ prepare: (db) => (db.entities.company.max_wage_multiple = 0) });
    expect(await wages()).toHaveValue('0');
    expect(options(wagesNow())).toHaveLength(26);
    expect(wagesNow()).toHaveAccessibleDescription(/الشركة بلا حد/);
    await user.selectOptions(wagesNow(), '4');
    await user.click(save());
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(options(wagesNow())).toHaveLength(25);
  });

  it('goes back to that of the company after a question', async () => {
    const { db, sent, user } = open();
    await user.selectOptions(await pick(), SECOND);
    await user.click(await screen.findByRole('button', { name: 'الرجوع إلى إعداد الشركة' }));
    const ask = await dialog('الرجوع إلى إعداد الشركة');
    await user.click(ask.getByRole('button', { name: 'ارجع إلى إعداد الشركة' }));
    expect(await screen.findByText('رجعت «مؤسسة النموذج للخدمات» إلى إعداد الشركة.')).toBeInTheDocument();
    expect(sent).toEqual([{ expected_version: 1, max_wage_multiple: null, wage_basis: null, one_active: null }]);
    expect(wagesNow()).toHaveValue('3');
    expect(db.entities.policies.get(SECOND)).toMatchObject({ max_wage_multiple: null });
  });

  it('one value becomes its own with the number the company has', async () => {
    const { sent, user } = open();
    await wages();
    await user.click(screen.getByRole('button', { name: 'اجعله خاصًا بهذه الجهة: أقصى عدد رواتب شهرية للسلفة' }));
    expect(wagesNow()).toHaveAccessibleDescription(/يصبح خاصًا بهذه الجهة بعد الحفظ/);
    await user.click(save());
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(sent).toEqual([{ expected_version: 0, max_wage_multiple: 3, wage_basis: null, one_active: null }]);
    expect(wagesNow()).toHaveAccessibleDescription(/خاص بهذه الجهة\./);
    expect(screen.queryByRole('button', { name: /^اجعله خاصًا بهذه الجهة: أقصى/ })).toBeNull();
  });

  it('a value made its own is let go when the company has "no limit" meanwhile (q1016-10)', async () => {
    const { db, sent, user } = open();
    await wages();
    await user.click(screen.getByRole('button', { name: 'اجعله خاصًا بهذه الجهة: أقصى عدد رواتب شهرية للسلفة' }));
    await user.click(several());
    db.entities.company.max_wage_multiple = 0;
    db.entities.policies.set(FIRST, { max_wage_multiple: null, wage_basis: 'BASIC_WAGE', one_active: null, version: 1 });
    await user.click(save());
    await screen.findByText(/لم يُحفظ شيء/);
    expect(wagesNow()).toHaveValue('0');
    await user.click(save());
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(sent.at(-1)).toMatchObject({ max_wage_multiple: null, one_active: true });
  });

  it('one value goes back to that of the company, the others stay its own', async () => {
    const { sent, user } = open();
    await user.selectOptions(await pick(), SECOND);
    await user.click(await screen.findByRole('button', { name: 'الرجوع إلى إعداد الشركة: أقصى عدد رواتب شهرية للسلفة' }));
    const ask = await dialog('الرجوع إلى إعداد الشركة');
    expect(ask.getByText(/في: «أقصى عدد رواتب شهرية للسلفة»\./)).toBeInTheDocument();
    await user.click(ask.getByRole('button', { name: 'ارجع إلى إعداد الشركة' }));
    expect(await screen.findByText('رجعت «مؤسسة النموذج للخدمات» إلى إعداد الشركة في: «أقصى عدد رواتب شهرية للسلفة».')).toBeInTheDocument();
    expect(sent).toEqual([{ expected_version: 1, max_wage_multiple: null, wage_basis: 'BASIC_WAGE', one_active: null }]);
    expect(wagesNow()).toHaveValue('3');
    expect(screen.getByRole('combobox', { name: 'يُحسب بناء على' })).toHaveValue('BASIC_WAGE');
  });

  it('no other legal entity can be chosen while it is saved', async () => {
    let answer = () => {};
    const slow = http.put('*/v1/loan-policy/legal-entities/:id', async () => {
      await new Promise<void>((done) => (answer = done));
      return error(403, 'PERMISSION_DENIED');
    });
    const { user } = open({ extra: [slow] });
    await user.selectOptions(await wages(), '5');
    await user.click(save());
    expect(await pick()).toBeDisabled();
    answer();
    await waitFor(async () => expect(await pick()).toBeEnabled());
  });

  it('changed by somebody else first: his value is shown, the other choice stays', async () => {
    const { db, user } = open();
    await user.selectOptions(await wages(), '5');
    await user.click(several());
    db.entities.policies.set(FIRST, { max_wage_multiple: 7, wage_basis: null, one_active: null, version: 1 });
    await user.click(save());
    expect(await screen.findByText(/لم يُحفظ شيء\. غيّر شخص آخر هذه القيم قبلك/)).toBeInTheDocument();
    expect(wagesNow()).toHaveValue('7');
    expect(several()).not.toBeChecked();
    await user.click(save());
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(db.entities.policies.get(FIRST)).toMatchObject({ max_wage_multiple: 7, one_active: true });
  });

  it.each([
    ['saved', true, /حُفظت سياسة السلف/],
    ['not saved', false, /القيمة القديمة هي المحفوظة/],
  ])('no answer: %s', async (_what, kept, text) => {
    const lost = http.put('*/v1/loan-policy/legal-entities/:id', () => {
      if (kept) api.db.entities.policies.set(FIRST, { max_wage_multiple: 5, wage_basis: null, one_active: null, version: 1 });
      return error(503, 'SERVICE_UNAVAILABLE');
    });
    const api = open({ extra: [lost] });
    await api.user.selectOptions(await wages(), '5');
    await api.user.click(save());
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(wagesNow()).toHaveValue('5');
  });

  it('a choice that is not saved is not lost by choosing another entity', async () => {
    const { user } = open();
    await user.selectOptions(await wages(), '5');
    await user.selectOptions(await pick(), SECOND);
    const ask = await dialog('عندك تغييرات لم تُحفظ');
    await user.click(ask.getAllByRole('button', { name: 'ابقَ في الصفحة' })[0]!);
    expect(wagesNow()).toHaveValue('5');
    expect(await pick()).toHaveValue(FIRST);
    await user.selectOptions(await pick(), SECOND);
    await user.click((await dialog('عندك تغييرات لم تُحفظ')).getByRole('button', { name: 'غيّر الجهة بلا حفظ' }));
    await waitFor(() => expect(wagesNow()).toHaveValue('2'));
  });

  it('has a history of its own', async () => {
    const event = (legal_entity_id: string, after: number) => ({
      id: `${legal_entity_id}-${after}`, action: 'loans.entity_policy.update', entity_type: 'loan_entity_policy', entity_id: 'p', occurred_at: '2027-01-01T08:00:00Z', actor_kind: 'SYSTEM', actor_employee: null,
      before: { legal_entity_id, max_wage_multiple: null, wage_basis: null, one_active: null }, after: { legal_entity_id, max_wage_multiple: after, wage_basis: null, one_active: null },
    });
    const asked: Array<string | null> = [];
    const log = http.get('*/v1/audit/events', ({ request }) => {
      asked.push(new URL(request.url).searchParams.get('entity_type'));
      return HttpResponse.json({ items: [event(FIRST, 6), event(SECOND, 9)], page: { has_more: false, next_cursor: null } });
    });
    const { user } = open({ extra: [log] });
    await wages();
    await user.click(screen.getByRole('button', { name: 'سجل التغييرات' }));
    expect(await screen.findByText(/حسب إعداد الشركة.*6 رواتب شهرية/)).toBeInTheDocument();
    expect(screen.queryByText(/«?9 رواتب/, { selector: 'li span' })).toBeNull();
    expect(asked).toEqual(['loan_entity_policy']);
  });
});

describe('the types in a legal entity', () => {
  const ready = async (db: Db) => waitFor(() => expect(document.querySelector(`[data-item="${carId(db)}"]`)).not.toBeNull());

  it('one is turned off there alone, and goes back to the company’s', async () => {
    const { db, sent, user } = open();
    await ready(db);
    expect(row(carId(db)).getAllByText('كله من إعداد الشركة').length).toBeGreaterThan(0);
    await user.click(row(carId(db)).getByRole('switch'));
    await user.click((await dialog('إيقاف «سلفة السيارة»؟')).getByRole('button', { name: 'إيقاف' }));
    expect(await screen.findByText('أُوقف «سلفة السيارة» في «شركة المثال للتجارة».')).toBeInTheDocument();
    expect(sent).toEqual([{ expected_version: 0, stopped: true, payout_ways: null, default_payout: null }]);
    expect(db.types[2]!.stopped_at).toBeNull();
    expect(row(carId(db)).getByRole('switch')).not.toBeChecked();
    await user.click(row(carId(db)).getByRole('button', { name: 'الرجوع إلى إعداد الشركة: سلفة السيارة' }));
    await user.click((await dialog(/الرجوع إلى إعداد الشركة في/)).getByRole('button', { name: 'ارجع إلى إعداد الشركة' }));
    await screen.findByText(/رجع «سلفة السيارة»/);
    expect(sent[1]).toEqual({ expected_version: 1, stopped: null, payout_ways: null, default_payout: null });
    expect(row(carId(db)).getByRole('switch')).toBeChecked();
  });

  it('is on there although the company has it off', async () => {
    const { db, sent, user } = open();
    await ready(db);
    const marriage = db.types[3]!.names.id;
    await user.click(row(marriage).getByRole('switch'));
    await user.click((await dialog('تفعيل «سلفة الزواج»؟')).getByRole('button', { name: 'تفعيل' }));
    await screen.findByText(/فُعّل «سلفة الزواج»/);
    expect(sent[0]).toMatchObject({ stopped: false });
    expect(db.types[3]!.stopped_at).not.toBeNull();
    expect(row(marriage).getByRole('switch')).toBeChecked();
  });

  it('has its own ways of payout, and keeps what it states of the switch', async () => {
    const { db, sent, user } = open();
    await user.selectOptions(await pick(), SECOND);
    await waitFor(() => expect(row(carId(db)).getByRole('switch')).not.toBeChecked());
    await user.click(row(carId(db)).getByRole('button', { name: 'تعديل طريقة الصرف: سلفة السيارة' }));
    const form = await dialog('طريقة صرف «سلفة السيارة»');
    await user.click(form.getByRole('button', { name: 'تعيين كافتراضي: داخل مسير الرواتب' }));
    await user.click(form.getByRole('checkbox', { name: /صرف يدوي/ }));
    await user.click(form.getByRole('button', { name: /حفظ/ }));
    await screen.findByText(/حُفظت طريقة صرف «سلفة السيارة»/);
    expect(sent).toEqual([{ expected_version: 1, stopped: true, payout_ways: ['IN_RUN'], default_payout: 'IN_RUN' }]);
    expect(db.types[2]!.default_payout).toBe('OUTSIDE');
  });

  it('changed by somebody else first: nothing is saved and he decides again', async () => {
    const { db, user } = open();
    await ready(db);
    await user.click(row(carId(db)).getByRole('switch'));
    const ask = await dialog('إيقاف «سلفة السيارة»؟');
    db.entities.types.set(`${carId(db)} ${FIRST}`, { stopped: null, payout: { payout_ways: ['IN_RUN'], default_payout: 'IN_RUN' }, version: 1 });
    await user.click(ask.getByRole('button', { name: 'إيقاف' }));
    expect(await ask.findByText(/لم يُحفظ شيء، لأن شخصًا آخر غيّر هذا النوع قبلك/)).toBeInTheDocument();
    await user.click(ask.getByRole('button', { name: 'إيقاف' }));
    await screen.findByText(/أُوقف «سلفة السيارة»/);
    expect(db.entities.types.get(`${carId(db)} ${FIRST}`)).toMatchObject({ stopped: true, payout: { default_payout: 'IN_RUN' } });
  });

  it('an advance the company holds back has no switch, and the row says why', async () => {
    const { db } = open({ prepare: (now) => (now.advanceEnabled = false) });
    await ready(db);
    expect(row('ADVANCE').getAllByText(/لأن إعداد الشركة «السلفة على الراتب» موقوف/).length).toBeGreaterThan(0);
    expect(row('ADVANCE').queryByRole('switch')).toBeNull();
  });

  it('are in English too', async () => {
    const { db } = open({ locale: 'en' });
    await ready(db);
    expect(screen.getByRole('combobox', { name: 'Legal entity' })).toHaveValue(FIRST);
    expect(screen.getByText(/has no policy of its own, so the company's setting holds/)).toBeInTheDocument();
    expect(row(carId(db)).getAllByText('All as the company has it').length).toBeGreaterThan(0);
  });
});
