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
    if (!['GET', 'DELETE'].includes(request.method)) sent.push(await request.clone().json());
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
const row = (key: string) => within(document.querySelector<HTMLElement>(`[data-item="${key}"]`)!);
const carId = (db: Db) => db.types[2]!.names.id;
type User = ReturnType<typeof open>['user'];
const WAGES = 'أقصى عدد رواتب شهرية للسلفة';
/** What stands behind the mark beside a name. */
const behind = async (user: User, name: string) => {
  await user.click(await screen.findByRole('button', { name: new RegExp(`^(معلومات|تنبيه) عن «${name}»$`) }));
  return within(await screen.findByRole('dialog', { name: new RegExp(`عن «${name}»$`) }));
};
const POLICY = 'السياسة العامة للسلف';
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
    const { user } = open();
    expect(await pick()).toHaveValue(FIRST);
    expect(options(await pick())).toEqual(['شركة المثال للتجارة', 'مؤسسة النموذج للخدمات', 'إعداد الشركة (لكل الجهات)']);
    expect(await wages()).toHaveValue('3');
    const about = await behind(user, POLICY);
    expect(about.getByText(/«شركة المثال للتجارة» ليس لها سياسة خاصة بها/)).toBeInTheDocument();
    expect(options(wagesNow())).toHaveLength(25);
    expect(about.queryByRole('button', { name: 'الرجوع إلى إعداد الشركة' })).toBeNull();
  });

  it('another one shows its own values and which of them follow the company', async () => {
    const { user } = open();
    await user.selectOptions(await pick(), SECOND);
    await waitFor(() => expect(wagesNow()).toHaveValue('2'));
    expect((await behind(user, POLICY)).getByText(/إعداد خاص بها في: .*، «يُحسب بناء على»\. والباقي من إعداد الشركة/)).toBeInTheDocument();
    expect(screen.getByRole('combobox', { name: 'يُحسب بناء على' })).toHaveValue('BASIC_WAGE');
  });

  it('the setting of the company names who has one of his own', async () => {
    const { user } = open();
    await user.selectOptions(await pick(), '');
    expect((await behind(user, POLICY)).getByText(/جهات لها إعداد خاص: مؤسسة النموذج للخدمات/)).toBeInTheDocument();
    expect(options(wagesNow())).toHaveLength(26);
    expect(screen.getByRole('link', { name: 'إضافة سلفة' })).toBeInTheDocument();
  });

  it('the setting of the company names one he may not change, as it stands now', async () => {
    const { db, user } = open({ prepare: (now) => (now.entities.readOnly = new Set([SECOND])) });
    await pick();
    db.entities.policies.set(FIRST, { max_wage_multiple: 7, wage_basis: null, one_active: null, version: 1 });
    await user.selectOptions(await pick(), '');
    await behind(user, POLICY);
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
    const about = await behind(user, 'سلفة');
    expect(about.getByText('عدد السلف بهذا النوع لا يظهر لك.')).toBeInTheDocument();
    expect(about.queryByText(/^عدد السلف: /)).toBeNull();
    await user.keyboard('{Escape}');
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
    expect(await screen.findByText(/حُفظت سياسة السلف لـ«شركة المثال للتجارة»/)).toBeInTheDocument();
    expect(sent).toEqual([{ expected_version: 0, max_wage_multiple: 25, wage_basis: null, one_active: null }]);
    expect((await behind(user, WAGES)).getByText('خاص بهذه الجهة.')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(db.entities.company.max_wage_multiple).toBe(3);
    await user.click(several());
    await waitFor(() => expect(sent).toHaveLength(2));
    expect(sent[1]).toEqual({ expected_version: 1, max_wage_multiple: 25, wage_basis: null, one_active: true });
  });

  it('"no limit" stands there while the company has none, and cannot be stated', async () => {
    const { user } = open({ prepare: (db) => (db.entities.company.max_wage_multiple = 0) });
    expect(await wages()).toHaveValue('0');
    expect(options(wagesNow())).toHaveLength(26);
    const about = await behind(user, WAGES);
    expect(about.getByText(/الشركة بلا حد/)).toBeInTheDocument();
    expect(about.queryByRole('button')).toBeNull();
    await user.keyboard('{Escape}');
    await user.selectOptions(wagesNow(), '4');
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(options(wagesNow())).toHaveLength(25);
  });

  it('goes back to that of the company with one press', async () => {
    const { db, sent, user } = open();
    await user.selectOptions(await pick(), SECOND);
    await waitFor(() => expect(wagesNow()).toHaveValue('2'));
    await user.click((await behind(user, POLICY)).getByRole('button', { name: 'الرجوع إلى إعداد الشركة' }));
    expect(await screen.findByText('رجعت «مؤسسة النموذج للخدمات» إلى إعداد الشركة.')).toBeInTheDocument();
    expect(sent).toEqual([{ expected_version: 1, max_wage_multiple: null, wage_basis: null, one_active: null }]);
    expect(wagesNow()).toHaveValue('3');
    expect(db.entities.policies.get(SECOND)).toMatchObject({ max_wage_multiple: null });
  });

  it('one value becomes its own with the number the company has', async () => {
    const { sent, user } = open();
    await wages();
    await user.click((await behind(user, WAGES)).getByRole('button', { name: 'اجعله خاصًا بهذه الجهة' }));
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(sent).toEqual([{ expected_version: 0, max_wage_multiple: 3, wage_basis: null, one_active: null }]);
    const about = await behind(user, WAGES);
    expect(about.getByText('خاص بهذه الجهة.')).toBeInTheDocument();
    expect(about.queryByRole('button', { name: 'اجعله خاصًا بهذه الجهة' })).toBeNull();
  });

  it('a value is not made its own when the company has "no limit" meanwhile (q1016-10)', async () => {
    const { db, sent, user } = open();
    await wages();
    const about = await behind(user, WAGES);
    db.entities.company.max_wage_multiple = 0;
    db.entities.policies.set(FIRST, { max_wage_multiple: null, wage_basis: 'BASIC_WAGE', one_active: null, version: 1 });
    await user.click(about.getByRole('button', { name: 'اجعله خاصًا بهذه الجهة' }));
    await screen.findByText(/لم يُحفظ شيء/);
    expect(wagesNow()).toHaveValue('0');
    expect(sent).toHaveLength(1);
  });

  it('one value goes back to that of the company, the others stay its own', async () => {
    const { sent, user } = open();
    await user.selectOptions(await pick(), SECOND);
    await waitFor(() => expect(wagesNow()).toHaveValue('2'));
    await user.click((await behind(user, WAGES)).getByRole('button', { name: 'الرجوع إلى إعداد الشركة' }));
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
    expect(await pick()).toBeDisabled();
    answer();
    await waitFor(async () => expect(await pick()).toBeEnabled());
  });

  it('changed by somebody else first: his value is shown', async () => {
    const { db, user } = open();
    await wages();
    db.entities.policies.set(FIRST, { max_wage_multiple: 7, wage_basis: null, one_active: null, version: 1 });
    await user.selectOptions(wagesNow(), '5');
    expect(await screen.findByText(/لم يُحفظ شيء\. غيّر شخص آخر هذه القيم قبلك/)).toBeInTheDocument();
    expect(wagesNow()).toHaveValue('7');
    expect(db.entities.policies.get(FIRST)).toMatchObject({ max_wage_multiple: 7 });
  });

  it('another value changed by somebody else does not stand in the way: both are kept', async () => {
    const { db, sent, user } = open();
    await wages();
    db.entities.policies.set(FIRST, { max_wage_multiple: 7, wage_basis: null, one_active: null, version: 1 });
    await user.click(several());
    await screen.findByText(/حُفظت سياسة السلف/);
    expect(sent).toHaveLength(2);
    expect(db.entities.policies.get(FIRST)).toMatchObject({ max_wage_multiple: 7, one_active: true });
    expect(wagesNow()).toHaveValue('7');
    expect(several()).toHaveFocus();
  });

  it('two choices made quickly are both saved, one after the other', async () => {
    const { db, user } = open();
    await user.selectOptions(await wages(), '5');
    await user.click(several());
    await waitFor(() => expect(db.entities.policies.get(FIRST)).toMatchObject({ max_wage_multiple: 5, one_active: true }));
    expect(screen.queryByText(/لم يُحفظ/)).toBeNull();
  });

  it.each([
    ['saved', true, /حُفظت سياسة السلف/, '5'],
    ['not saved', false, /القيمة القديمة هي المحفوظة/, '3'],
  ])('no answer: %s', async (_what, kept, text, value) => {
    const lost = http.put('*/v1/loan-policy/legal-entities/:id', () => {
      if (kept) api.db.entities.policies.set(FIRST, { max_wage_multiple: 5, wage_basis: null, one_active: null, version: 1 });
      return error(503, 'SERVICE_UNAVAILABLE');
    });
    const api = open({ extra: [lost] });
    await api.user.selectOptions(await wages(), '5');
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(wagesNow()).toHaveValue(value);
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
    expect((await behind(user, 'سلفة السيارة')).getByText('كله من إعداد الشركة')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(row(carId(db)).getByRole('switch'));
    const question = await screen.findByText(/^(إيقاف «سلفة السيارة»؟|أُوقف «سلفة السيارة» في .*)$/);
    if (question.textContent?.endsWith('؟')) await user.click((await dialog('إيقاف «سلفة السيارة»؟')).getByRole('button', { name: 'إيقاف' }));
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

  it('one that no loan has is deleted from there too, and he is told that it leaves every legal entity', async () => {
    const { db, user } = open();
    await ready(db);
    const marriage = db.types[3]!.names.id;
    await user.click(row(marriage).getByRole('button', { name: 'حذف: سلفة الزواج' }));
    const question = await dialog('حذف «سلفة الزواج»؟');
    expect(question.getByText(/ويختفي عند كل الجهات القانونية، لا عند هذه الجهة وحدها\.$/)).toBeInTheDocument();
    await user.click(question.getByRole('button', { name: 'حذف' }));
    await waitFor(() => expect(document.querySelector(`[data-item="${marriage}"]`)).toBeNull());
    expect(db.types.some(({ names }) => names.id === marriage)).toBe(false);
  });

  it('is on there although the company has it off', async () => {
    const { db, sent, user } = open();
    await ready(db);
    const marriage = db.types[3]!.names.id;
    await user.click(row(marriage).getByRole('switch'));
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
    const { db, user } = open({ prepare: (now) => (now.advanceEnabled = false) });
    await ready(db);
    expect(row('ADVANCE').queryByRole('switch')).toBeNull();
    expect((await behind(user, 'سلفة على الراتب')).getByText(/لأن إعداد الشركة «السلفة على الراتب» موقوف/)).toBeInTheDocument();
  });

  it('are in English too', async () => {
    const { db, user } = open({ locale: 'en' });
    await ready(db);
    expect(screen.getByRole('combobox', { name: 'Legal entity' })).toHaveValue(FIRST);
    await user.click(screen.getByRole('button', { name: 'About “General loan policy”' }));
    expect(screen.getByText(/has no policy of its own, so the company's setting holds/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(row(carId(db)).getByRole('button', { name: /^About/ }));
    expect(await screen.findByText('All as the company has it')).toBeInTheDocument();
  });
});
