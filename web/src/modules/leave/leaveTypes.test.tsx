import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, companyLeaveType, createLeaveDb, createLeaveHandlers, defaultLeaveTypes } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LeaveAdminPage } from './LeaveAdminPage';

vi.setConfig({ testTimeout: 30_000 });

function mockApi() {
  const people = createPeopleDb({ count: 6 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, withCompanyType: true });
  const client = createMockApiClient([...createPeopleHandlers(people), ...createApprovalsHandlers(approvals), ...createLeaveHandlers(db)]);
  return { client, db };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('Leave types settings (T-0248 S3)', () => {
  it('lists the law types and the company types apart, with no delete anywhere', async () => {
    const { client } = mockApi();
    renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const law = await screen.findByRole('table', { name: 'Labour law types' });
    expect(within(law).getByRole('row', { name: /Bereavement leave/ })).toHaveTextContent('Art. 113');
    expect(within(law).getByRole('row', { name: /Bereavement leave/ })).toHaveTextContent('event date required');
    const company = screen.getByRole('table', { name: 'Company types' });
    const training = within(company).getByRole('row', { name: /Training leave/ });
    expect(training).toHaveTextContent('Employees by rules');
    expect(training).toHaveTextContent('at most 15 days a year');
    expect(training).toHaveTextContent('On');
    expect(screen.queryByRole('button', { name: /delete/i })).not.toBeInTheDocument();
  });

  it('refuses below the law as it is typed, with the law value, and saves within it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const law = await screen.findByRole('table', { name: 'Labour law types' });
    await user.click(within(law).getByRole('button', { name: 'New version: Bereavement leave' }));
    const dialog = await screen.findByRole('dialog', { name: 'New version of Bereavement leave' });
    expect(within(dialog).getByText('Source: Labour law, Art. 113')).toBeInTheDocument();

    await user.selectOptions(within(dialog).getByLabelText(/^Event date/), 'NONE');
    expect(within(dialog).getByText('This type is counted from the event, so the event date stays required.')).toBeInTheDocument();
    const max = within(dialog).getByLabelText(/^Maximum per request/);
    await user.clear(max);
    await user.type(max, '3');
    expect(within(dialog).getByText('The law gives up to 5 days: the limit here is 5 or more, or empty for no limit.')).toBeInTheDocument();
    const before = db.types.length;
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(db.types).toHaveLength(before);
    expect(within(dialog).getByLabelText(/^Maximum per request/)).toHaveAttribute('aria-invalid', 'true');

    await user.selectOptions(within(dialog).getByLabelText(/^Event date/), 'REQUIRED');
    await user.clear(max);
    await user.type(max, '7');
    expect(within(dialog).queryByText(/^The law|^This type is counted/)).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/^A new version of Bereavement leave was saved/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({ code: 'BEREAVEMENT', max_days: 7, event_rule: 'REQUIRED' });
  });

  it('adds a company type with its code made from the name, and tells how approval chains see a private one', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Company types' });
    await user.click(screen.getByRole('button', { name: 'Add a company type' }));
    const dialog = await screen.findByRole('dialog', { name: 'Company leave type' });
    await user.type(within(dialog).getByLabelText(/^Arabic name/), 'إجازة تطوع');
    await user.type(within(dialog).getByLabelText(/^English name/), 'Volunteer leave');
    expect(within(dialog).getByLabelText(/^Code/)).toHaveValue('co_volunteer_leave');
    await user.selectOptions(within(dialog).getByLabelText(/^Pay/), 'UNPAID');
    await user.type(within(dialog).getByLabelText(/^Maximum per calendar year/), '5');
    await user.click(within(dialog).getByRole('checkbox', { name: 'Hide the leave type from others (a health or family reason)' }));
    expect(within(dialog).getByText(/set the chain's condition to “leave type = private”/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Add type' }));

    expect(await screen.findByText(/^Volunteer leave was added, in force from/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({
      code: 'co_volunteer_leave',
      origin: 'COMPANY',
      balance_rule: 'NONE',
      pay_bp: 0,
      max_days_per_year: 5,
      private: true,
      self_service: true,
      audience: null,
    });
    const company = await screen.findByRole('table', { name: 'Company types' });
    expect(within(company).getByRole('row', { name: /Volunteer leave/ })).toHaveTextContent('Every active employee');
  });

  it('says when the code is taken', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Company types' });
    await user.click(screen.getByRole('button', { name: 'Add a company type' }));
    const dialog = await screen.findByRole('dialog', { name: 'Company leave type' });
    await user.type(within(dialog).getByLabelText(/^Arabic name/), 'تدريب');
    await user.type(within(dialog).getByLabelText(/^English name/), 'Training');
    const code = within(dialog).getByLabelText(/^Code/);
    await user.clear(code);
    await user.type(code, 'co_training');
    const before = db.types.length;
    await user.click(within(dialog).getByRole('button', { name: 'Add type' }));
    expect(await within(dialog).findByText('The company has a type with this code (even a stopped one); choose another.')).toBeInTheDocument();
    expect(db.types).toHaveLength(before);
  });

  it('chooses who may ask, in Arabic', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    await screen.findByRole('table', { name: 'أنواع خاصة بالمنشأة' });
    await user.click(screen.getByRole('button', { name: 'إضافة نوع خاص بالمنشأة' }));
    const dialog = await screen.findByRole('dialog', { name: 'نوع إجازة خاص بالمنشأة' });
    await user.type(within(dialog).getByLabelText(/^الاسم بالعربية/), 'إجازة دراسية');
    await user.type(within(dialog).getByLabelText(/^الاسم بالإنجليزية/), 'Study leave');
    await user.click(within(dialog).getByRole('radio', { name: 'موظفون حسب شروط' }));
    const months = within(dialog).getByLabelText(/^أقل مدة خدمة بالأشهر/);
    await user.type(months, '700');
    await user.click(within(dialog).getByRole('button', { name: 'إضافة النوع' }));
    expect(within(dialog).getByText('اكتب عددًا من 1 إلى 600.')).toBeInTheDocument();
    await user.clear(months);
    await user.type(months, '12');
    await user.click(within(dialog).getByRole('button', { name: 'إضافة النوع' }));
    expect(await screen.findByText(/^أُضيف النوع إجازة دراسية/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({ code: 'co_study_leave', audience: { min_service_months: 12 } });
  });
});

describe('Leave types settings: review follow-ups (T-0116 u889, q889)', () => {
  // u889-3: the column also holds a reference to the regulation, so its title names neither.
  it.each([
    ['en', 'Labour law types', 'Legal source', /Law article/],
    ['ar', 'أنواع نظام العمل', 'المصدر النظامي', /المادة في النظام/],
  ] as const)('the column of the law reference has a neutral title (%s)', async (locale, table, title, old) => {
    const { client } = mockApi();
    renderScreen(<LeaveAdminPage />, { client, locale });
    const law = await screen.findByRole('table', { name: table });
    expect(within(law).getByRole('columnheader', { name: title })).toBeInTheDocument();
    expect(law).not.toHaveTextContent(old);
  });

  // u889-1: the paper rule in the list takes the plural form of its days.
  it.each([
    ['en', 'Labour law types', /Sick leave/, 1, 'a paper is needed for more than 1 day', /more than 1 days/],
    ['en', 'Labour law types', /Sick leave/, 2, 'a paper is needed for more than 2 days', /more than 2 day( |$)/],
    ['ar', 'أنواع نظام العمل', /إجازة مرضية/, 1, 'يلزم مستند إذا تجاوزت الإجازة هذه المدة: يوم واحد', /المدة: 1/],
    ['ar', 'أنواع نظام العمل', /إجازة مرضية/, 3, 'يلزم مستند إذا تجاوزت الإجازة هذه المدة: 3 أيام', /زادت الأيام عن 3/],
  ] as const)('the paper rule of a type counts its days in words (%s, %i)', async (locale, table, row, days, sentence, wrong) => {
    const { client, db } = mockApi();
    db.types.find((type) => type.code === 'SICK')!.paper_after_days = days;
    renderScreen(<LeaveAdminPage />, { client, locale });
    const sick = within(await screen.findByRole('table', { name: table })).getByRole('row', { name: row });
    expect(sick).toHaveTextContent(sentence);
    expect(sick).not.toHaveTextContent(wrong);
  });

  // q889-1: two demo types had one id, so the list logged a duplicate key.
  it('every demo leave type has its own id, and the list logs no duplicate key', async () => {
    const ids = [...defaultLeaveTypes(), companyLeaveType()].map((type) => type.id);
    expect(new Set(ids).size).toBe(ids.length);
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const { client } = mockApi();
      renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
      const law = await screen.findByRole('table', { name: 'Labour law types' });
      expect(within(law).getByRole('row', { name: /Paternity leave/ })).toBeInTheDocument();
      expect(within(law).getByRole('row', { name: /Bereavement leave/ })).toBeInTheDocument();
      expect(logged.mock.calls.filter((call) => /same key/.test(String(call[0])))).toEqual([]);
    } finally {
      logged.mockRestore();
    }
  });
});

describe('Leave types settings in Arabic (T-0116 u635)', () => {
  it('counts days with their plural form and names the law article in Arabic (u635-2, u635-4)', async () => {
    const { client } = mockApi();
    renderScreen(<LeaveAdminPage />, { client });
    const law = await screen.findByRole('table', { name: 'أنواع نظام العمل' });
    const annual = within(law).getByRole('row', { name: /إجازة سنوية/ });
    expect(annual).toHaveTextContent('21 يومًا في السنة، ثم 30 يومًا بعد 5 سنوات');
    expect(annual).toHaveTextContent('نظام العمل، المادة 109');
    const hajj = within(law).getByRole('row', { name: /إجازة حج/ });
    expect(hajj).toHaveTextContent('الحد الأدنى: 10 أيام · الحد الأعلى: 15 يومًا');
    expect(hajj).toHaveTextContent('أقل خدمة: 730 يومًا');
    expect(law).not.toHaveTextContent(/Art\./);
    expect(law).not.toHaveTextContent(/\d+ يوم( |$)/);
  });

  it('a refusal below the law counts its days in Arabic and says what to do (u635-4, u635-6)', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    const law = await screen.findByRole('table', { name: 'أنواع نظام العمل' });
    await user.click(within(law).getByRole('button', { name: 'إصدار جديد: إجازة وفاة' }));
    const dialog = await screen.findByRole('dialog', { name: 'إصدار جديد من إجازة وفاة' });
    expect(within(dialog).getByText('المصدر: نظام العمل، المادة 113')).toBeInTheDocument();
    const max = within(dialog).getByLabelText(/^الحد الأعلى للطلب/);
    await user.clear(max);
    await user.type(max, '3');
    expect(max).toHaveAccessibleDescription('الحد الأعلى في النظام: 5 أيام. يكون الحد هنا 5 أو أكثر، أو يُترك فارغًا بلا حد.');
    // A type the law gives to everyone with no service condition: the refusal says the number to write, not «0 يوم».
    const service = within(dialog).getByLabelText(/^أقل مدة خدمة/);
    await user.clear(service);
    await user.type(service, '90');
    expect(service).toHaveAccessibleDescription('النظام لا يشترط مدة خدمة لهذا النوع، فيكون العدد هنا 0.');
  });

  it('«خاص» means the company\'s own only: the privacy flag is «إخفاء», the table says «مخفي» (u635-10)', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    const law = await screen.findByRole('table', { name: 'أنواع نظام العمل' });
    expect(within(law).getByRole('row', { name: /إجازة عدة/ })).toHaveTextContent('مخفي (يظهر لغير المخوّلين «إجازة»)');
    expect(law).not.toHaveTextContent('نوع خاص');
    await user.click(screen.getByRole('button', { name: 'إضافة نوع خاص بالمنشأة' }));
    const dialog = await screen.findByRole('dialog', { name: 'نوع إجازة خاص بالمنشأة' });
    const hide = within(dialog).getByRole('checkbox', { name: 'إخفاء نوع الإجازة عن غير المخوّلين (سبب صحي أو عائلي)' });
    expect(hide).not.toBeChecked();
    // The only «خاص» left on the form is the title's "the company's own".
    expect(within(dialog).queryByRole('checkbox', { name: /خاص/ })).toBeNull();
    expect(db.types.some((type) => type.origin === 'COMPANY' && type.private)).toBe(false);
  });
});
