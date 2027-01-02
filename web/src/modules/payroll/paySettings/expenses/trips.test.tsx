import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type TripMockPerson, type TripsMock, createTripsMock, tripPolicyHandlers } from '@/mocks/tripPolicyHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';
import { type PlaceDraft, type TripDraft, checkDraft, mayAddPlace, newPlace, readAmount, readDays, rebased, sameDraft, totalOf } from './tripPolicy';

// The business trip policies (T-0283), on the last tab of the pay components. People and places are made up.

const PAGE = '/admin/settings/pay-components?tab=expenses&policy=trip';
const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code, message: 'x', request_id: 'r-1', details } }, { status });

const named = (id: string, name_ar: string, name_en: string) => ({ id, name_ar, name_en });
const SALES = named('u-1', 'المبيعات', 'Sales');
const STORES = named('u-2', 'المستودعات', 'Stores');
const person = (n: number, full_name_ar: string, full_name_en: string, org_unit = SALES, active = true): TripMockPerson => ({
  employee: { id: `p-${n}`, employee_code: `E-${n}`, full_name_ar, full_name_en },
  active,
  org_unit,
  work_location: null,
  grade: null,
  position: named('j-1', 'مندوب', 'Agent'),
  legal_entity: named('l-1', 'الكيان', 'Entity'),
});
const PEOPLE = [person(1, 'موظف أول', 'Worker One'), person(2, 'موظف ثان', 'Worker Two', STORES), person(3, 'موظف ثالث', 'Worker Three')];
const CITY = [{ id: 'c-1', name: 'مدينة ألف' }, { id: 'c-2', name: 'مدينة باء' }];
const place = (city_id: string, accommodation = 50_000) => ({ city_id, travel_days: 1, accommodation, transport: 20_000, food: 15_000 });

function open({ extra = [], locale, people = PEOPLE, prepare }: { extra?: RequestHandler[]; locale?: 'en'; people?: TripMockPerson[]; prepare?: (db: TripsMock) => void } = {}) {
  const db = createTripsMock();
  db.cities = CITY.map((city) => ({ ...city }));
  prepare?.(db);
  const sent: Array<[method: string, body: unknown]> = [];
  const spy = http.all('*/v1/payroll/trip-*', async ({ request }) => {
    if (request.method !== 'GET') sent.push([request.method, request.method === 'DELETE' ? new URL(request.url).search : await request.clone().json()]);
  });
  const client = createMockApiClient([spy, ...extra, ...tripPolicyHandlers(db, () => people)]);
  window.history.replaceState(null, '', PAGE);
  return { db, sent, ...renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(['payroll.run.read']), ...(locale ? { locale } : {}) }) };
}
const stored = (id: string, name: string, employees: string[] = [], destinations = [place('c-1')]): TripsMock['policies'][number] => ({ id, name, stay_basis: 'PER_DAY', version: 1, destinations, employees });
const one = (db: TripsMock) => void db.policies.push(stored('t-1', 'سياسة أولى', ['p-1']));
const two = (db: TripsMock) => void db.policies.push(stored('t-1', 'سياسة أولى', ['p-1']), stored('t-2', 'سياسة ثانية', ['p-2'], []));

const button = (name: string | RegExp) => screen.getByRole('button', { name });
const edit = () => screen.findByRole('button', { name: 'تعديل السياسة: سياسة أولى' });
const nameField = () => screen.getByRole('textbox', { name: /اسم السياسة/ });
const save = () => button('إرسال');
const field = (name: string) => screen.getByRole('textbox', { name });
const closed = () => waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the page', () => {
  it('says how the amount of a trip is worked out, and shows each with its table', async () => {
    open({ prepare: two });
    expect(await screen.findByText(/من هذه السياسات يُحسب مبلغ الرحلة/)).toBeInTheDocument();
    const table = within(screen.getByRole('table', { name: 'وجهات السياسة: سياسة أولى' }));
    expect(table.getByRole('rowheader', { name: 'مدينة ألف' })).toBeInTheDocument();
    expect(table.getByText('يوم واحد')).toBeInTheDocument();
    // 500 + 200 + 150: added, not multiplied by days.
    expect(table.getByText(/850\.00/)).toBeInTheDocument();
    expect(screen.getByText('لا وجهات في هذه السياسة.')).toBeInTheDocument();
    expect(screen.getAllByText('الإقامة بالأيام · عدد الموظفين: 1')).toHaveLength(2);
  });

  it('reads in English', async () => {
    open({ locale: 'en', prepare: one });
    expect(await screen.findByRole('button', { name: 'Edit the policy: سياسة أولى' })).toBeInTheDocument();
    expect(screen.getByText('1 day')).toBeInTheDocument();
    expect(screen.getByText('Stay counted by day · Employees: 1')).toBeInTheDocument();
  });

  it('without a policy says so', async () => {
    open();
    expect(await screen.findByText('لا توجد سياسات لرحلات العمل بعد.')).toBeInTheDocument();
  });

  it('is read only for who may not change it', async () => {
    open({
      prepare: (db) => {
        one(db);
        db.mayChange = false;
      },
    });
    expect(await screen.findByText(/يغيّر هذه السياسة من له صلاحية/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /السياسة|سياسة/ })).toBeNull();
  });

  it('that cannot be read is read again', async () => {
    let fail = true;
    const { user } = open({ prepare: one, extra: [http.get('*/v1/payroll/trip-policies', () => (fail ? error(500, 'INTERNAL') : undefined))] });
    const again = await screen.findByRole('button', { name: /المحاولة/ });
    fail = false;
    await user.click(again);
    expect(await edit()).toBeInTheDocument();
  });
});

describe('a policy', () => {
  it('is added with a new city, its amounts and its employees', async () => {
    const { db, sent, user } = open();
    await user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    expect(save()).toBeDisabled();
    await user.type(nameField(), 'سياسة المدن');
    await user.click(screen.getByRole('radio', { name: 'بالليلة' }));
    expect(screen.getByRole('radio', { name: 'بالليلة' })).toHaveAccessibleDescription(/رحلة من 3 أيام تُحسب 2/);

    await user.click(button('إضافة وجهة'));
    await waitFor(() => expect(screen.getByRole('combobox', { name: /المدينة/ })).toHaveFocus());
    expect(button('إضافة وجهة')).toBeDisabled();
    await user.click(button('إضافة مدينة جديدة'));
    await user.type(await screen.findByRole('textbox', { name: /اسم المدينة/ }), 'مدينة جيم{Enter}');
    await waitFor(() => expect(screen.getByRole('combobox', { name: /المدينة/ })).toHaveDisplayValue('مدينة جيم'));
    expect(screen.getByText(/^كل المبالغ صفر، فلا تدفع السياسة شيئًا/)).toBeInTheDocument();
    for (const [label, value] of [['أيام السفر', '2'], ['السكن (ريال)', '٥٠٠'], ['المواصلات (ريال)', '200'], ['الطعام (ريال)', '150.50']] as const) {
      await user.clear(field(label));
      await user.type(field(label), value);
    }
    const added = within(screen.getByRole('group', { name: 'مدينة جيم' }));
    expect(added.getByText(/850\.50/)).toBeInTheDocument();
    expect(screen.queryByText(/^كل المبالغ صفر/)).toBeNull();
    expect(added.getByText('الإجمالي هو مجموع المبالغ الثلاثة، مهما كان عدد الأيام.')).toBeInTheDocument();
    expect(nameField()).toHaveAccessibleDescription('الاسم باللغة الإنجليزية');

    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: 'موظف ثان · E-2' }));
    await user.click(button('اعتماد الاختيار'));
    expect(await screen.findByText('عدد الموظفين: 1')).toBeInTheDocument();
    await user.click(save());

    expect(await screen.findByText('حُفظت السياسة: سياسة المدن.')).toBeInTheDocument();
    await closed();
    expect(sent.at(-1)).toEqual(['POST', { name: 'سياسة المدن', stay_basis: 'PER_NIGHT', destinations: [{ city_id: db.cities[2]!.id, travel_days: 2, accommodation: 50_000, transport: 20_000, food: 15_050 }], employee_ids: ['p-2'] }]);
    expect(screen.getByRole('table', { name: 'وجهات السياسة: سياسة المدن' })).toBeInTheDocument();
  });

  it('with something wrong is not sent: each field says what, and the first has the focus', async () => {
    const { sent, user } = open();
    await user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    await user.click(button('إضافة وجهة'));
    await user.clear(field('أيام السفر'));
    await user.type(field('أيام السفر'), '366');
    await user.clear(field('الطعام (ريال)'));
    await user.type(field('الطعام (ريال)'), '-1');
    await user.click(save());
    await waitFor(() => expect(nameField()).toHaveFocus());
    expect(nameField()).toHaveAccessibleDescription(/مطلوب/);
    expect(screen.getByRole('combobox', { name: /المدينة/ })).toHaveAccessibleDescription(/مطلوب/);
    expect(field('أيام السفر')).toHaveAccessibleDescription('اكتب عددًا صحيحًا من 0 إلى 365.');
    expect(field('الطعام (ريال)')).toHaveAccessibleDescription(/اكتب مبلغًا بالريال/);
    expect(sent).toEqual([]);
  });

  it('is changed, and a destination taken out', async () => {
    const { db, sent, user } = open({ prepare: one });
    await user.click(await edit());
    await screen.findByRole('dialog');
    expect(save()).toBeDisabled();
    // A saved destination keeps its city; it is folded, with its total.
    expect(screen.queryByRole('combobox')).toBeNull();
    await user.click(button('حذف الوجهة: مدينة ألف'));
    await waitFor(() => expect(button('إضافة وجهة')).toHaveFocus());
    await user.click(save());
    await closed();
    expect(sent).toEqual([['PUT', { name: 'سياسة أولى', stay_basis: 'PER_DAY', destinations: [], employee_ids: ['p-1'], expected_version: 1 }]]);
    expect(db.policies[0]).toMatchObject({ version: 2, destinations: [] });
  });

  it('with a name that is taken stays in the form', async () => {
    const { user } = open({ prepare: two });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.clear(nameField());
    await user.type(nameField(), 'سياسة ثانية');
    await user.click(save());
    await waitFor(() => expect(nameField()).toHaveAccessibleDescription(/توجد سياسة بهذا الاسم\./));
    expect(nameField()).toHaveValue('سياسة ثانية');
  });

  it('changed by somebody else: his values are shown, what is typed stays, and nothing of his is lost', async () => {
    const { db, user } = open({ prepare: one });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.clear(nameField());
    await user.type(nameField(), 'اسم جديد');
    db.policies[0] = { ...stored('t-1', 'سياسة أولى', ['p-1', 'p-3'], [place('c-1', 90_000), place('c-2')]), version: 2 };
    await user.click(save());
    expect(await screen.findByText(/غيّر شخص آخر هذه السياسة قبلك: الموظفون، وجهة مدينة ألف، وجهة مدينة باء\./)).toBeInTheDocument();
    expect(nameField()).toHaveValue('اسم جديد');
    expect(screen.getByText('عدد الموظفين: 2')).toBeInTheDocument();
    expect(db.policies[0].name).toBe('سياسة أولى');
    await user.click(save());
    await closed();
    expect(db.policies[0]).toMatchObject({ name: 'اسم جديد', version: 3, employees: ['p-1', 'p-3'], destinations: [{ accommodation: 90_000 }, { city_id: 'c-2' }] });
  });

  it('deleted by somebody else can be added again with what is typed', async () => {
    const { db, sent, user } = open({ prepare: one });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.type(nameField(), ' ب');
    db.policies = [];
    await user.click(save());
    expect(await screen.findByText(/حذف شخص آخر هذه السياسة/)).toBeInTheDocument();
    await user.click(save());
    await closed();
    expect(sent.map(([method]) => method)).toEqual(['PUT', 'POST']);
    expect(db.policies).toMatchObject([{ name: 'سياسة أولى ب', employees: ['p-1'] }]);
  });

  it('without an answer: not saved is said so, and one that was added is found and not added twice', async () => {
    let lose: 'before' | 'after' | null = 'before';
    const lost = http.post('*/v1/payroll/trip-policies', () => {
      if (!lose) return undefined;
      if (lose === 'after') api.db.policies.push(stored('t-9', 'سياسة ضائعة', [], []));
      lose = lose === 'before' ? 'after' : null;
      return error(503, 'SERVICE_UNAVAILABLE');
    });
    const api = open({ extra: [lost] });
    await api.user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    await api.user.type(nameField(), 'سياسة ضائعة');
    await api.user.click(save());
    const notice = await screen.findByRole('alert');
    expect(notice).toBeInTheDocument();
    expect(nameField()).toHaveValue('سياسة ضائعة');
    await api.user.click(save());
    expect(await screen.findByText('حُفظت السياسة: سياسة ضائعة.')).toBeInTheDocument();
    expect(api.db.policies).toHaveLength(1);
  });

  it('never takes the place of one that somebody else added with this name: it can be opened, or the new one gets another name', async () => {
    let lose = true;
    const lost = http.post('*/v1/payroll/trip-policies', () => {
      if (!lose) return undefined;
      lose = false;
      api.db.policies.push(stored('t-9', 'سياسة الشمال', ['p-1', 'p-2']));
      return error(503, 'SERVICE_UNAVAILABLE');
    });
    const api = open({ extra: [lost] });
    await api.user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    await api.user.type(nameField(), 'سياسة الشمال');
    await api.user.click(save());
    expect(await screen.findByText(/توجد الآن سياسة باسم «سياسة الشمال»/)).toBeInTheDocument();
    // Sent again as it is, it is refused again and his policy stays.
    await api.user.click(save());
    const told = await screen.findByText(/توجد الآن سياسة باسم «سياسة الشمال»/);
    await waitFor(() => expect(told.closest('[tabindex="-1"]:not([role])')).toHaveFocus());
    expect(api.sent.map(([method]) => method)).toEqual(['POST', 'POST']);
    expect(api.db.policies).toMatchObject([{ id: 't-9', version: 1, employees: ['p-1', 'p-2'] }]);

    await api.user.type(nameField(), ' ب');
    await api.user.click(save());
    expect(await screen.findByText('حُفظت السياسة: سياسة الشمال ب.')).toBeInTheDocument();
    expect(api.db.policies).toMatchObject([{ id: 't-9', version: 1, employees: ['p-1', 'p-2'] }, { name: 'سياسة الشمال ب', employees: [] }]);
  });

  it('that somebody else added with this name can be opened from there', async () => {
    const lost = http.post('*/v1/payroll/trip-policies', () => {
      api.db.policies.push(stored('t-9', 'سياسة الشمال', ['p-1', 'p-2']));
      return error(503, 'SERVICE_UNAVAILABLE');
    });
    const api = open({ extra: [lost] });
    await api.user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    await api.user.type(nameField(), 'سياسة الشمال');
    await api.user.click(save());
    await api.user.click(await screen.findByRole('button', { name: 'فتح تلك السياسة بدل ما كتبته' }));
    expect(screen.getByRole('dialog', { name: 'سياسة رحلة العمل' })).toBeInTheDocument();
    expect(screen.getByText('عدد الموظفين: 2')).toBeInTheDocument();
    expect(save()).toBeDisabled();
    await api.user.click(screen.getByRole('radio', { name: 'بالليلة' }));
    await api.user.click(save());
    await closed();
    expect(api.db.policies).toMatchObject([{ id: 't-9', version: 2, stay_basis: 'PER_NIGHT', employees: ['p-1', 'p-2'] }]);
  });

  it('that cannot be opened, or was deleted meanwhile, says so', async () => {
    let fail = true;
    const { db, user } = open({ prepare: one, extra: [http.get('*/v1/payroll/trip-policies/:id', ({ params }) => (fail && params.id === 't-1' ? error(500, 'INTERNAL') : undefined))] });
    await user.click(await edit());
    expect(await screen.findByText('تعذّر فتح السياسة. حاول مرة أخرى.')).toBeInTheDocument();
    fail = false;
    db.policies = [];
    await user.click(await edit());
    expect(await screen.findByText('حذف شخص آخر هذه السياسة.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /تعديل السياسة/ })).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('is deleted after a question, and not when it changed meanwhile', async () => {
    const { db, sent, user } = open({ prepare: one });
    await user.click(await screen.findByRole('button', { name: 'حذف السياسة: سياسة أولى' }));
    const question = within(await screen.findByRole('dialog', { name: 'حذف سياسة «سياسة أولى»؟' }));
    db.policies[0]!.version = 2;
    await user.click(question.getByRole('button', { name: 'حذف' }));
    expect(await question.findByText(/غيّر شخص آخر هذه السياسة قبلك/)).toBeInTheDocument();
    expect(db.policies).toHaveLength(1);
    await user.click(question.getByRole('button', { name: 'حذف' }));
    expect(await screen.findByText('حُذفت السياسة: سياسة أولى.')).toBeInTheDocument();
    expect(sent.map(([, search]) => search)).toEqual(['?expected_version=1', '?expected_version=2']);
    expect(screen.getByText('لا توجد سياسات لرحلات العمل بعد.')).toBeInTheDocument();
  });
});

describe('the employees', () => {
  it('of another policy cannot be chosen, and the list says which', async () => {
    const { user } = open({ prepare: two });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.click(button('اختيار الموظفين'));
    const other = await screen.findByRole('checkbox', { name: 'موظف ثان · E-2' });
    expect(other).toBeDisabled();
    expect(other).toHaveAccessibleDescription(/سياسة ثانية/);
    await user.click(screen.getByRole('checkbox', { name: 'اختيار كل من في القائمة' }));
    expect(other).not.toBeChecked();
    expect(screen.getByText('عدد المختارين: 2')).toBeInTheDocument();
  });

  it('are searched and filtered, and who was chosen stays so', async () => {
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: 'موظف أول · E-1' }));
    await user.click(button('تصفية'));
    await user.selectOptions(screen.getByRole('combobox', { name: 'القسم' }), 'المستودعات');
    await waitFor(() => expect(screen.queryByRole('checkbox', { name: /E-1/ })).toBeNull());
    expect(await screen.findByRole('checkbox', { name: /E-2/ })).toBeInTheDocument();
    expect(screen.getByText('عدد المختارين: 1')).toBeInTheDocument();
    await user.click(button('مسح التصفية'));
    await user.type(screen.getByRole('searchbox'), 'three');
    await waitFor(() => expect(screen.queryByRole('checkbox', { name: /E-2/ })).toBeNull());
    expect(await screen.findByRole('checkbox', { name: /E-3/ })).toBeInTheDocument();
    await user.click(button('اعتماد الاختيار'));
    expect(await screen.findByText('عدد الموظفين: 1')).toBeInTheDocument();
  });

  it('cannot be filtered by grade or location by who may not read the employee file', async () => {
    const { user } = open({
      prepare: (db) => {
        db.readsPeople = false;
      },
    });
    await user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    await user.click(button('اختيار الموظفين'));
    await screen.findByRole('checkbox', { name: /E-1/ });
    await user.click(button('تصفية'));
    expect(screen.getByRole('combobox', { name: 'القسم' })).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'الدرجة' })).toBeNull();
    expect(screen.queryByRole('combobox', { name: 'موقع العمل' })).toBeNull();
  });

  it('who got another policy meanwhile are named with it, and can be taken out', async () => {
    const { db, user } = open({ prepare: one });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: /E-3/ }));
    await user.click(button('اعتماد الاختيار'));
    db.policies.push(stored('t-2', 'سياسة ثانية', ['p-3'], []));
    await user.click(save());
    expect(await screen.findByText('موظف ثالث: في سياسة «سياسة ثانية»')).toBeInTheDocument();
    expect(db.policies[0]!.employees).toEqual(['p-1']);
    await user.click(button('إخراجهم من هذه السياسة'));
    expect(screen.getByText('عدد الموظفين: 1')).toBeInTheDocument();
  });

  it('who left stay in their policy until they are taken out', async () => {
    const { db, user } = open({ prepare: one, people: [person(1, 'موظف أول', 'Worker One', SALES, false), PEOPLE[1]!] });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.click(button('اختيار الموظفين'));
    const left = await screen.findByRole('checkbox', { name: /E-1/ });
    expect(left).toBeChecked();
    expect(left).toHaveAccessibleDescription(/ترك العمل/);
    await user.click(left);
    await user.click(button('اعتماد الاختيار'));
    await user.click(save());
    await closed();
    expect(db.policies[0]!.employees).toEqual([]);
  });
});

describe('a new city', () => {
  it('that somebody added meanwhile is chosen', async () => {
    const { db, user } = open();
    await user.click(await screen.findByRole('button', { name: 'إضافة سياسة جديدة' }));
    await user.click(button('إضافة وجهة'));
    await waitFor(() => expect(screen.getByRole('combobox', { name: /المدينة/ })).toBeEnabled());
    db.cities.push({ id: 'c-7', name: 'مدينة دال' });
    await user.click(button('إضافة مدينة جديدة'));
    await user.type(await screen.findByRole('textbox', { name: /اسم المدينة/ }), 'مدينة دال{Enter}');
    await waitFor(() => expect(screen.getByRole('combobox', { name: /المدينة/ })).toHaveValue('c-7'));
    expect(db.cities).toHaveLength(3);
  });

  it('that the policy has already is refused', async () => {
    const { sent, user } = open({ prepare: one });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.click(button('إضافة وجهة'));
    await user.click(button('إضافة مدينة جديدة'));
    const city = await screen.findByRole('textbox', { name: /اسم المدينة/ });
    await user.type(city, 'مدينة  ألف{Enter}');
    expect(city).toHaveAccessibleDescription('هذه المدينة من وجهات السياسة.');
    expect(sent).toEqual([]);
  });
});

describe('something typed', () => {
  it('is asked about on Escape, and stays on staying', async () => {
    const { user } = open({ prepare: one });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.type(nameField(), ' ب');
    await user.keyboard('{Escape}');
    const question = within(await screen.findByRole('dialog', { name: 'إغلاق دون حفظ؟' }));
    await waitFor(() => expect(question.getAllByRole('button', { name: 'متابعة الكتابة' }).some((stay) => stay === document.activeElement)).toBe(true));
    await user.keyboard('{Enter}');
    expect(nameField()).toHaveValue('سياسة أولى ب');
    await user.keyboard('{Escape}');
    await user.click(await screen.findByRole('button', { name: 'إغلاق دون حفظ' }));
    await closed();
    await waitFor(async () => expect(await edit()).toHaveFocus());
  });

  it('unchanged closes without a question', async () => {
    const { user } = open({ prepare: one });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    await closed();
  });

  it('is not left while it is being saved', async () => {
    let answer = () => {};
    const slow = http.put('*/v1/payroll/trip-policies/:id', () => new Promise<undefined>((done) => (answer = () => done(undefined))));
    const { user } = open({ prepare: one, extra: [slow] });
    await user.click(await edit());
    await screen.findByRole('dialog');
    await user.type(nameField(), ' ب');
    await user.click(save());
    expect(nameField()).toBeDisabled();
    await user.keyboard('{Escape}');
    expect(await screen.findByText(/انتظر حتى ينتهي الحفظ/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إغلاق دون حفظ' })).toBeNull();
    answer();
    expect(await screen.findByText('حُفظت السياسة: سياسة أولى ب.')).toBeInTheDocument();
    await closed();
  });
});

describe('the draft', () => {
  const row = (over: Partial<PlaceDraft>): PlaceDraft => ({ ...newPlace(), ...over });
  const draft = (over: Partial<TripDraft> = {}): TripDraft => ({ name: 'أ', basis: 'PER_DAY', places: [], people: [], ...over });
  const people = (...ids: string[]) => ids.map((id) => ({ id, code: id, name_ar: id, name_en: id, active: true }));

  it('reads days and amounts; empty is 0', () => {
    expect([readDays(''), readDays('365'), readDays('366'), readDays('1.5'), readDays('-1'), readDays('٣')]).toEqual([0, 365, null, null, null, 3]);
    expect([readAmount(''), readAmount('10000000'), readAmount('10000000.01'), readAmount('1.234'), readAmount('-1')]).toEqual([0, 1_000_000_000, null, null, null]);
  });
  it('has a total only when each amount can be read', () => {
    expect(totalOf(row({ accommodation: '500', transport: '200', food: '150', days: '9' }))).toBe(85_000);
    expect(totalOf(row({ food: 'x' }))).toBeNull();
  });
  it('takes one more destination only when each has its city', () => {
    expect([mayAddPlace(draft()), mayAddPlace(draft({ places: [row({})] })), mayAddPlace(draft({ places: [row({ city: 'a' })] }))]).toEqual([true, false, true]);
    expect(checkDraft(draft({ places: [row({ city: 'a' })] })).places.size).toBe(0);
  });
  it('is the same with an amount written in another way', () => {
    expect(sameDraft(draft({ places: [row({ city: 'a', food: '5' })] }), draft({ places: [row({ city: 'a', food: '5.00' })] }))).toBe(true);
  });
  it('over a newer policy keeps both changes of the employees and of other destinations', () => {
    const base = draft({ people: people('1', '2'), places: [row({ city: 'a' }), row({ city: 'b' })] });
    const typed = draft({ people: people('1', '3'), places: [row({ city: 'a', food: '7' }), row({ city: 'b' }), row({ city: 'd' })] });
    const now = draft({ people: people('1', '2', '4'), places: [row({ city: 'a' }), row({ city: 'c' })] });
    const { draft: next, taken } = rebased(typed, base, now);
    expect(next.people.map(({ id }) => id)).toEqual(['1', '4', '3']);
    expect(next.places.map(({ city, food }) => [city, food])).toEqual([['a', '7'], ['d', '0'], ['c', '0']]);
    expect(taken).toEqual({ name: false, basis: false, people: true, cities: ['b', 'c'] });
  });
});
