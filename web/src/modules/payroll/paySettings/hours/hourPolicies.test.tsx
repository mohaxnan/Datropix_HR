import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { type HoursMock, createHoursMock, hourPolicyHandlers } from '@/mocks/hourPolicyHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { allSettings } from '@/test/adminFixtures';
import type { TripMockPerson } from '@/mocks/tripPolicyHandlers';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';

// The hour rate policies (T-0285), at the top of the attendance policies. The people are made up.

const PATH = '*/v1/payroll/hour-policies';
const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r-1', details } }, { status });
const person = (n: number, full_name_ar: string, full_name_en: string, active = true): TripMockPerson => ({
  employee: { id: `p-${n}`, employee_code: `E-${n}`, full_name_ar, full_name_en },
  active,
  org_unit: null,
  work_location: null,
  grade: null,
  position: { id: 'j-1', name_ar: 'مندوب', name_en: 'Agent' },
  legal_entity: { id: 'l-1', name_ar: 'الكيان', name_en: 'Entity' },
});
const PEOPLE = [person(1, 'موظف أول', 'Worker One'), person(2, 'موظف ثان', 'Worker Two'), person(3, 'موظف ثالث', 'Worker Three')];
const policy = (id: string, name_ar: string, hours: number, is_default = false): HoursMock['policies'][number] => ({ id, name_ar, name_en: null, hours, is_default, version: 1 });

function two(db: HoursMock) {
  db.policies.push(policy('h-6', 'ست ساعات', 6), policy('h-9', 'تسع ساعات', 9));
  db.placed.set('p-1', 'h-6').set('p-2', 'h-9');
}
function open({ extra = [], locale, people = PEOPLE, prepare, rights = ['payroll.run.read'] }: { extra?: RequestHandler[]; locale?: 'en'; people?: TripMockPerson[]; prepare?: (db: HoursMock) => void; rights?: string[] } = {}) {
  const db = createHoursMock();
  prepare?.(db);
  const sent: Array<[method: string, body: unknown]> = [];
  const spy = http.all(`${PATH}*`, async ({ request }) => {
    if (request.method !== 'GET') sent.push([request.method, request.method === 'DELETE' ? new URL(request.url).search : await request.clone().json()]);
  });
  const settings = http.get('*/v1/tenancy/settings', () => HttpResponse.json({ settings: [] }));
  const client = createMockApiClient([spy, ...extra, settings, ...hourPolicyHandlers(db, () => people)]);
  window.history.replaceState(null, '', '/admin/settings/payroll');
  return { db, sent, ...renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(rights), ...(locale ? { locale } : {}) }) };
}

const button = (name: string | RegExp) => screen.getByRole('button', { name });
const edit = (name = 'ست ساعات') => screen.findByRole('button', { name: `تعديل السياسة: ${name}` });
const nameField = () => screen.getByRole('textbox', { name: /اسم السياسة بالعربية/ });
const hoursField = () => screen.getByRole('combobox', { name: /ساعات العمل/ });
const save = () => screen.getByRole('button', { name: /^(تحديث|حفظ)$/ });
const closed = () => waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
const row = (name: RegExp) => screen.findByRole('row', { name });

afterEach(() => window.history.replaceState(null, '', '/'));

describe('the table', () => {
  it('without a policy the contract decides, which is the first row', async () => {
    open();
    expect(await row(/كما في العقد افتراضية/)).toHaveTextContent('كل من لم يوضع في سياسة');
    expect(screen.getAllByRole('row')).toHaveLength(2);
    // Whoever may not read the settings below still sees the policies, and no denied page under them.
    expect(screen.queryByText(/ليست لديك صلاحية/)).toBeNull();
  });

  it('lists the policies by hours with their people; the default takes the place of the contract and cannot be deleted', async () => {
    open({
      prepare: (db) => {
        two(db);
        db.policies[1]!.is_default = true;
      },
    });
    expect(await row(/تسع ساعات افتراضية/)).toHaveTextContent('9');
    expect(screen.queryByText('كما في العقد')).toBeNull();
    expect(button('حذف السياسة: ست ساعات')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'حذف السياسة: تسع ساعات' })).toBeNull();
    expect(screen.getByText(/لا تُحذف السياسة الافتراضية/)).toBeInTheDocument();
  });

  it('reads in English, and only reads for who may not change', async () => {
    open({
      locale: 'en',
      prepare: (db) => {
        two(db);
        db.mayChange = false;
      },
    });
    expect(await screen.findByText('As in the contract')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add a new hour rate' })).toBeNull();
    expect(screen.queryByRole('button', { name: /^Edit the policy/ })).toBeNull();
  });

  it('is not there without the right to read the payroll', async () => {
    open({ rights: ['platform.settings.read'] });
    await screen.findByRole('heading', { level: 1 });
    expect(screen.queryByText('سياسات أجر الساعة')).toBeNull();
  });

  it('says when it cannot be read, and reads again', async () => {
    let down = true;
    const { user } = open({ extra: [http.get(PATH, () => (down ? error(503, 'SERVICE_UNAVAILABLE') : undefined))] });
    const again = await screen.findByRole('button', { name: /إعادة المحاولة|حاول/ });
    down = false;
    await user.click(again);
    expect(await screen.findByText('كما في العقد')).toBeInTheDocument();
  });
});

describe('adding', () => {
  it('asks for the name and the hours, and offers no hours another policy has', async () => {
    const { user, sent } = open({ prepare: two });
    await user.click(await screen.findByRole('button', { name: 'إضافة سعر ساعة جديد' }));
    expect(save()).toBeDisabled();
    // What it reaches, in the form itself (q1060-2, -3).
    const form = within(screen.getByRole('dialog'));
    expect(form.getByText(/كل بدل أو خصم تستخدم معادلته «ساعات اليوم»/)).toBeInTheDocument();
    expect(form.getByText(/يسري على كامل كل شهر لم يُرسل مسيره بعد/)).toBeInTheDocument();
    expect(within(hoursField()).getByRole('option', { name: /^9 \(/ })).toBeDisabled();
    expect(within(hoursField()).getAllByRole('option')).toHaveLength(11);
    await user.type(screen.getByRole('textbox', { name: /اسم السياسة بالإنجليزية/ }), 'Seven');
    await user.click(save());
    expect(nameField()).toBeInvalid();
    expect(hoursField()).toBeInvalid();
    await waitFor(() => expect(nameField()).toHaveFocus());
    expect(sent).toEqual([]);
  });

  it('places the chosen and says before and after who leaves another policy', async () => {
    const { user, sent } = open({ prepare: two });
    await user.click(await screen.findByRole('button', { name: 'إضافة سعر ساعة جديد' }));
    await user.type(nameField(), '  سبع   ساعات ');
    await user.selectOptions(hoursField(), '7');
    await user.click(button('اختيار الموظفين'));
    const one = await screen.findByRole('checkbox', { name: 'موظف أول · E-1' });
    expect(one).toHaveAccessibleDescription(/في سياسة «ست ساعات».*إذا اخترته خرج منها/);
    await user.click(one);
    await user.click(screen.getByRole('checkbox', { name: 'موظف ثالث · E-3' }));
    await user.click(button('اعتماد الاختيار'));
    expect(await screen.findByText('الموظفون فيها: 2')).toBeInTheDocument();
    expect(screen.getByText('موظفون يخرجون من سياسة أخرى إلى هذه: 1')).toBeInTheDocument();
    await user.click(save());
    await closed();
    expect(sent).toEqual([['POST', { name_ar: 'سبع ساعات', name_en: null, hours: 7, is_default: false, employee_ids: ['p-1', 'p-3'] }]]);
    expect(await screen.findByText('حُفظت السياسة «سبع ساعات».')).toBeInTheDocument();
    expect(screen.getByText('موظف أول: كان في «ست ساعات»')).toBeInTheDocument();
    expect(await row(/سبع ساعات 7 2/)).toBeInTheDocument();
  });

  it('everybody at once', async () => {
    const { user, sent } = open();
    await user.click(await screen.findByRole('button', { name: 'إضافة سعر ساعة جديد' }));
    await user.type(nameField(), 'للجميع');
    await user.selectOptions(hoursField(), '8');
    await user.click(screen.getByRole('radio', { name: 'كل الموظفين' }));
    await user.click(screen.getByRole('checkbox', { name: 'تعيين كافتراضي' }));
    await user.click(save());
    await closed();
    expect(sent[0]![1]).toEqual({ name_ar: 'للجميع', name_en: null, hours: 8, is_default: true, all_employees: true });
    expect(await row(/للجميع افتراضية 8 3/)).toBeInTheDocument();
  });

  it('says at the field what somebody else took meanwhile', async () => {
    const { user, db } = open();
    await user.click(await screen.findByRole('button', { name: 'إضافة سعر ساعة جديد' }));
    await user.type(nameField(), 'ست ساعات');
    await user.selectOptions(hoursField(), '6');
    two(db);
    await user.click(save());
    expect(await screen.findByText('توجد سياسة بهذا الاسم.')).toBeInTheDocument();
    expect(screen.getByText('هذا العدد لسياسة أخرى.')).toBeInTheDocument();
    expect(nameField()).toHaveValue('ست ساعات');
  });

  it('a lost answer does not make a second policy: the found one is saved over', async () => {
    let lost = true;
    const { user, db, sent } = open({
      extra: [
        http.post(PATH, () => {
          if (!lost) return undefined;
          lost = false;
          db.policies.push(policy('h-new', 'سبع', 7));
          return HttpResponse.error();
        }),
      ],
    });
    await user.click(await screen.findByRole('button', { name: 'إضافة سعر ساعة جديد' }));
    await user.type(nameField(), 'سبع');
    await user.selectOptions(hoursField(), '7');
    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: 'موظف أول · E-1' }));
    await user.click(button('اعتماد الاختيار'));
    await user.click(save());
    expect(await screen.findByText(/لم يصل رد الخادم، وللسياسة الآن نسخة أحدث/)).toBeInTheDocument();
    await user.click(save());
    await closed();
    expect(sent.map(([method]) => method)).toEqual(['POST', 'PUT']);
    expect(db.policies).toHaveLength(1);
    expect(db.placed.get('p-1')).toBe('h-new');
  });
});

describe('editing', () => {
  it('sends of the people only what changes; whoever left the company is said', async () => {
    const people = [...PEOPLE, person(4, 'موظف سابق', 'Worker Gone', false)];
    const { user, sent } = open({
      people,
      prepare: (db) => {
        two(db);
        db.placed.set('p-4', 'h-6');
      },
    });
    await user.click(await edit());
    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: 'موظف ثالث · E-3' }));
    await user.selectOptions(screen.getByRole('combobox', { name: 'عرض' }), 'own');
    const gone = await screen.findByRole('checkbox', { name: 'موظف سابق · E-4' });
    expect(gone).toBeChecked();
    expect(gone).toHaveAccessibleDescription(/.+/);
    await user.click(gone);
    // Ticked and unticked again is no change.
    const one = screen.getByRole('checkbox', { name: 'موظف أول · E-1' });
    await user.click(one);
    await user.click(one);
    await user.click(button('اعتماد الاختيار'));
    await user.click(save());
    await closed();
    expect(sent).toEqual([['PUT', { name_ar: 'ست ساعات', name_en: null, hours: 6, is_default: false, add_employee_ids: ['p-3'], remove_employee_ids: ['p-4'], expected_version: 1 }]]);
  });

  it('back to the contract: the default is taken off', async () => {
    const { user } = open({ prepare: (db) => void db.policies.push(policy('h-6', 'ست ساعات', 6, true)) });
    await user.click(await edit());
    await user.click(screen.getByRole('checkbox', { name: 'تعيين كافتراضي' }));
    expect(screen.getByText(/لن تبقى سياسة افتراضية/)).toBeInTheDocument();
    await user.click(save());
    await closed();
    expect(await row(/كما في العقد افتراضية/)).toBeInTheDocument();
  });

  it('takes what somebody else changed first and keeps the rest', async () => {
    const { user, db, sent } = open({ prepare: two });
    await user.click(await edit());
    await user.clear(nameField());
    await user.type(nameField(), 'اسم جديد');
    Object.assign(db.policies[0]!, { hours: 5, version: 2 });
    await user.click(save());
    expect(await screen.findByText(/غيّر شخص آخر هذه السياسة قبلك: ساعات العمل/)).toBeInTheDocument();
    expect(nameField()).toHaveValue('اسم جديد');
    expect(hoursField()).toHaveValue('5');
    await user.click(save());
    await closed();
    expect(sent[1]![1]).toMatchObject({ name_ar: 'اسم جديد', hours: 5, expected_version: 2 });
  });

  it('a deleted policy is added anew with what was typed', async () => {
    const { user, db, sent } = open({ prepare: two });
    await user.click(await edit());
    await user.selectOptions(hoursField(), '5');
    db.policies.splice(0, 1);
    await user.click(save());
    expect(await screen.findByText(/حذف شخص آخر هذه السياسة/)).toBeInTheDocument();
    await user.click(save());
    await closed();
    expect(sent.map(([method]) => method)).toEqual(['PUT', 'POST']);
  });

  it('a lost answer: saved when the policy is as typed, not saved when it is as before', async () => {
    let keep = false;
    const { user, db } = open({
      prepare: two,
      extra: [
        http.put(`${PATH}/:id`, () => {
          if (keep) Object.assign(db.policies[0]!, { hours: 5, version: 2 });
          return HttpResponse.error();
        }),
      ],
    });
    await user.click(await edit());
    await user.selectOptions(hoursField(), '5');
    await user.click(save());
    expect(await screen.findByText(/لم يُحفظ|لم يصل/)).toBeInTheDocument();
    keep = true;
    await user.click(save());
    await closed();
    expect(await screen.findByText('حُفظت السياسة «ست ساعات».')).toBeInTheDocument();
  });

  // `mine`: no answer came to this save, which is in the policy. Otherwise somebody else placed them first.
  it.each([
    ['a lost answer', true],
    ['a newer version', false],
  ])('%s counts nobody twice: only the people who are left are still to be moved', async (_, mine) => {
    let first = true;
    const { user, db, sent } = open({
      prepare: two,
      extra: [
        http.put(`${PATH}/:id`, () => {
          if (!first) return undefined;
          first = false;
          // Worker Two is in and Worker One is out; the hours are still to be saved.
          db.placed.set('p-2', 'h-6').delete('p-1');
          db.policies[0]!.version = 2;
          return mine ? HttpResponse.error() : error(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
        }),
      ],
    });
    await user.click(await edit());
    await user.selectOptions(hoursField(), '5');
    await user.click(button('اختيار الموظفين'));
    for (const name of ['موظف أول · E-1', 'موظف ثان · E-2', 'موظف ثالث · E-3']) await user.click(await screen.findByRole('checkbox', { name }));
    await user.click(button('اعتماد الاختيار'));
    expect(screen.getByText('الموظفون فيها: 2')).toBeInTheDocument();
    expect(screen.getByText(/^موظفون يخرجون من سياسة أخرى/)).toBeInTheDocument();
    await user.click(save());
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    // One is in it now, and one is to come.
    expect(screen.getByText('الموظفون فيها: 2')).toBeInTheDocument();
    expect(screen.queryByText(/^موظفون يخرجون من سياسة أخرى/)).toBeNull();
    await user.click(button('اختيار الموظفين'));
    expect(await screen.findByText('عدد المختارين: 2')).toBeInTheDocument();
    await user.click(button('اعتماد الاختيار'));
    await user.click(save());
    await closed();
    expect(sent[1]![1]).toMatchObject({ add_employee_ids: ['p-3'], remove_employee_ids: [], expected_version: 2 });
  });

  // Mine is not in it: another value is, and nothing of mine is left to save. A default alone has no third value, so it comes with the hours.
  it.each([
    ['ساعات العمل', { hours: 7 }],
    ['اسم السياسة بالعربية', { name_ar: 'اسم غيري' }],
    ['ساعات العمل، تعيين كافتراضي', { hours: 7, is_default: true }],
  ])('another value of somebody else is named, and never said to be as I wanted: %s', async (names, theirs) => {
    const { user, db } = open({ prepare: two });
    await user.click(await edit());
    if ('hours' in theirs) await user.selectOptions(hoursField(), '5');
    else await user.type(nameField(), ' جديد');
    Object.assign(db.policies[0]!, theirs, { version: 2 });
    await user.click(save());
    expect(await screen.findByText(`غيّر شخص آخر هذه السياسة قبلك: ${names}. ما غيّره ظاهر الآن. إن أردت غيره فغيّره ثم احفظ.`)).toBeInTheDocument();
    expect(screen.queryByText(/السياسة الآن كما أردتها/)).toBeNull();
    expect(save()).toBeDisabled();
  });

  it('a newer version with all of it in place: says that nothing is left to save', async () => {
    const { user, db } = open({ prepare: two });
    await user.click(await edit());
    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: 'موظف ثالث · E-3' }));
    await user.click(button('اعتماد الاختيار'));
    db.placed.set('p-3', 'h-6');
    db.policies[0]!.version = 2;
    await user.click(save());
    expect(await screen.findByText('السياسة الآن كما أردتها، ولم يبق شيء تحفظه.')).toBeInTheDocument();
    expect(screen.queryByText(/ثم احفظ/)).toBeNull();
    expect(save()).toBeDisabled();
  });

  it('a lost answer: with all the people in place there is nothing left to save', async () => {
    const { user, db, sent } = open({
      prepare: two,
      extra: [
        http.put(`${PATH}/:id`, () => {
          db.placed.set('p-3', 'h-6');
          db.policies[0]!.version = 2;
          return HttpResponse.error();
        }),
      ],
    });
    await user.click(await edit());
    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: 'موظف ثالث · E-3' }));
    await user.click(button('اعتماد الاختيار'));
    await user.click(save());
    await closed();
    expect(sent).toHaveLength(1);
  });

  it('names who is no active employee any more and takes him out', async () => {
    const people = [...PEOPLE];
    const { user, sent } = open({ people, prepare: two });
    await user.click(await edit());
    await user.click(button('اختيار الموظفين'));
    await user.click(await screen.findByRole('checkbox', { name: 'موظف ثان · E-2' }));
    await user.click(screen.getByRole('checkbox', { name: 'موظف ثالث · E-3' }));
    await user.click(button('اعتماد الاختيار'));
    people[2] = { ...people[2]!, active: false };
    await user.click(save());
    const alert = await screen.findByRole('alert');
    expect(within(alert).getByText('موظف ثالث')).toBeInTheDocument();
    await user.click(within(alert).getByRole('button'));
    await user.click(save());
    await closed();
    expect(sent[1]![1]).toMatchObject({ add_employee_ids: ['p-2'] });
  });

  it('asks before something typed is lost', async () => {
    const { user } = open({ prepare: two });
    await user.click(await edit());
    await user.selectOptions(hoursField(), '5');
    await user.keyboard('{Escape}');
    expect(screen.getAllByRole('dialog', { hidden: true }).length).toBeGreaterThan(1);
  });
});

it('a policy tried and put back does not let a change of the settings below go without a question', async () => {
  const { user } = open({ prepare: two, rights: ['payroll.run.read', 'payroll.component.manage'], extra: [http.get('*/v1/tenancy/settings', () => HttpResponse.json({ settings: allSettings() }))] });
  await user.click(await edit());
  await user.selectOptions(hoursField(), '5');
  await user.selectOptions(hoursField(), '6');
  await user.click(button('إلغاء'));
  await closed();
  await user.type(await screen.findByLabelText('رقم الإعفاء من صرف الأجور عن طريق البنك'), 'M-1');
  await user.click(screen.getByRole('link', { name: 'الإعدادات' }));
  expect(await screen.findByRole('dialog', { name: 'لديك تغييرات غير محفوظة' })).toBeInTheDocument();
  expect(window.location.pathname).toBe('/admin/settings/payroll');
});

describe('deleting', () => {
  it('says who decides for its people then, and deletes', async () => {
    const { user, db, sent } = open({ prepare: two });
    await user.click(await screen.findByRole('button', { name: 'حذف السياسة: ست ساعات' }));
    expect(await screen.findByRole('dialog')).toHaveAccessibleDescription('الموظفون فيها: 1. يُحسبون بعدها بعقودهم.');
    await user.click(button('حذف'));
    await closed();
    expect(sent).toEqual([['DELETE', '?expected_version=1']]);
    expect(db.placed.has('p-1')).toBe(false);
    expect(await screen.findByText('حُذفت السياسة «ست ساعات».')).toBeInTheDocument();
  });

  it('asks again when somebody else changed it', async () => {
    const { user, db, sent } = open({ prepare: two });
    await user.click(await screen.findByRole('button', { name: 'حذف السياسة: ست ساعات' }));
    db.policies[0]!.version = 2;
    await user.click(button('حذف'));
    expect(await screen.findByText(/هل تحذفها مع ذلك/)).toBeInTheDocument();
    await user.click(button('حذف'));
    await closed();
    expect(sent.at(-1)).toEqual(['DELETE', '?expected_version=2']);
  });
});

describe('what the rate is for, and the example', () => {
  const group = (id: string, name_ar: string, more = {}) => ({ id, name_ar, name_en: null, legal_entity_id: 'l-1', is_default: false, active: true, pay_day: null, created_at: '2026-01-01T00:00:00Z', ...more });
  const basis = (day_basis: string, fixed: number | null) => ({
    day_basis,
    day_basis_choices: [
      { day_basis, day_cost: { deducted_above_thirtieth: false, months: [], by_month: [28, 29, 30, 31].map((days_in_month) => ({ days_in_month, chosen: fixed ?? days_in_month, taken_off: Math.max(fixed ?? days_in_month, 30), added: Math.min(fixed ?? days_in_month, 30) })) } },
    ],
  });
  const groups = (...items: unknown[]) => http.get('*/v1/payroll/pay-groups', () => HttpResponse.json({ items }));
  const settings = http.get('*/v1/payroll/pay-groups/:id/calculation-settings', ({ params }) => HttpResponse.json({ g30: basis('DAYS_30', 30), gCal: basis('CALENDAR_DAYS', null), g26: basis('DAYS_26', 26) }[String(params.id)]));

  it('says what the rate prices, in the columns of the table', async () => {
    open({ prepare: two });
    expect(await screen.findByText(/يُحسب العمل الإضافي، وتُحسب خصميات التأخير والخروج المبكر/)).toBeInTheDocument();
    await row(/ست ساعات/);
    expect(screen.getAllByRole('columnheader').slice(0, 3).map((one) => one.textContent)).toEqual(['الاسم', 'ساعات العمل', 'الموظفين']);
  });

  it('with one group on 30 days it is one line, and nothing to choose', async () => {
    open({ extra: [groups(group('g30', 'الرئيسية', { is_default: true })), settings] });
    expect(await screen.findByText('6,000.00 ÷ 30 ÷ 8 = 25.00 ر.س')).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'مجموعة الرواتب' })).toBeNull();
    expect(screen.queryByRole('table', { name: 'سعر الساعة في المثال' })).toBeNull();
    // The rule has limits of the run, said where it stands (q1143-1).
    expect(within(screen.getByRole('list', { name: /^ولا يتجاوز المسير هذين الحدين/ })).getAllByRole('listitem').map((one) => one.textContent)).toEqual([
      expect.stringContaining('8 ساعات على الأكثر'),
      expect.stringContaining('لا تُخصم الساعة بأكثر من أجر ساعة من يومه في العقد'),
    ]);
  });

  it('follows the days of the chosen group, and the two limits of the run', async () => {
    const { user } = open({ extra: [groups(group('gCal', 'المكتب'), group('g30', 'الرئيسية', { is_default: true }), group('g26', 'المصنع'), group('off', 'موقوفة', { active: false })), settings] });
    const choice = await screen.findByRole('combobox', { name: 'مجموعة الرواتب' });
    expect(choice).toHaveValue('g30');
    expect(within(choice).queryByRole('option', { name: 'موقوفة' })).toBeNull();
    await user.selectOptions(choice, 'gCal');
    const table = within(await screen.findByRole('table', { name: 'سعر الساعة في المثال' }));
    // An hour taken off is never by fewer than 30 days, an overtime hour never by more.
    const long = table.getByRole('row', { name: /^31 يومًا/ });
    expect(long).toHaveTextContent('6,000.00 ÷ 31 ÷ 8 = 24.19 ر.س');
    expect(long).toHaveTextContent('6,000.00 ÷ 30 ÷ 8 = 25.00 ر.س');
    expect(table.getByRole('row', { name: /^28 يومًا/ })).toHaveTextContent('6,000.00 ÷ 28 ÷ 8 = 26.79 ر.س');
    expect(screen.getByRole('link', { name: 'إعدادات حساب المجموعة' })).toHaveAttribute('href', '/payroll/pay-groups/gCal');
    await user.selectOptions(choice, 'g26');
    expect(await screen.findByRole('row', { name: /^أي شهر.*÷ 30 ÷ 8 = 25\.00 ر\.س.*÷ 26 ÷ 8 = 28\.85 ر\.س/ })).toBeInTheDocument();
  });

  it('without the days there is no example, and the policies stay', async () => {
    let down = true;
    const { user } = open({ prepare: two, extra: [groups(group('g30', 'الرئيسية', { is_default: true })), http.get('*/calculation-settings', () => (down ? error(503, 'SERVICE_UNAVAILABLE') : undefined)), settings] });
    expect(await screen.findByText(/فلا نعرض مثالًا على سعر الساعة/)).toBeInTheDocument();
    await row(/ست ساعات/);
    down = false;
    await user.click(button('اقرأها من جديد'));
    expect(await screen.findByText(/÷ 30 ÷ 8 = 25\.00/)).toBeInTheDocument();
  });
});
