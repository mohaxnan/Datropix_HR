import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createInsurancePeopleMock, insurancePeopleHandlers } from '@/mocks/insurancePeopleMock';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { setDetails } from '@/mocks/payrollDetailsMock';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { saveBlob } from '@/modules/letters/lettersModel';
// Loaded with the file: the page loads it late, and the wait of the first test would pay for that.
import '@/modules/payroll/paySettings/PaySections';
import { SettingsRoutePage } from '@/modules/settings/SettingsRoutePage';
import { renderScreen } from '@/test/fakeApi';
import { byWeight, exportsOnly, percent, severalMonths } from './insuranceModel';

// The employees and what social insurance takes of each (T-0291 S-B), the second tab of the social insurance. Made-up people.

vi.mock('@/modules/letters/lettersModel', async (original) => ({ ...(await original<object>()), saveBlob: vi.fn() }));
vi.setConfig({ testTimeout: 20_000 });

const PATH = '*/v1/payroll/insurance/people';
const ALL = [PERMISSION.payrollRunRead, PERMISSION.payrollRunExport, PERMISSION.employeeRead, PERMISSION.companyRead];
const error = (status: number, code: string, details: Array<{ field: string; code: string }> = []) => HttpResponse.json({ error: { code, message: 'x', request_id: 'r-1', details } }, { status });

type Prepare = (api: { people: ReturnType<typeof createPeopleDb>; db: ReturnType<typeof createInsurancePeopleMock> }) => void;
function open({ count = 8, codes = ALL, first = [], locale = 'ar', tab = '?tab=people', prepare }: { count?: number; codes?: string[]; first?: RequestHandler[]; locale?: 'ar' | 'en'; tab?: string; prepare?: Prepare } = {}) {
  const people = createPeopleDb({ count });
  const db = createInsurancePeopleMock();
  prepare?.({ people, db });
  const asked: URLSearchParams[] = [];
  const note = ({ request }: { request: Request }) => {
    asked.push(new URL(request.url).searchParams);
    return undefined;
  };
  const client = createMockApiClient([
    http.get(PATH, note),
    http.get(`${PATH}/export`, note),
    ...first,
    ...insurancePeopleHandlers(people, db, { month: '2027-01', groupOf: () => 'g', contractOf: () => ({ basic_salary: 800_000, housing_allowance: 200_000 }) }),
    http.get('*/v1/tenancy/legal-entities', () => HttpResponse.json({ items: MOCK_LEGAL_ENTITIES, page: { has_more: false, next_cursor: null } })),
    http.get('*/v1/payroll/gosi-rates', () => HttpResponse.json({ items: [] })),
  ]);
  window.history.replaceState(null, '', `/admin/settings/social-insurance${tab}`);
  return { people, db, asked, ...renderScreen(<SettingsRoutePage />, { client, permissions: grantedPermissions(codes), locale }) };
}
const rowOf = (code: string) => screen.findByRole('row', { name: new RegExp(`${code}(?!\\d)`) });
const cells = async (code: string) => within(await rowOf(code)).getAllByRole('cell').map((cell) => cell.textContent);
const known = { gosi_registered: true, gosi_prior_periods: true, gosi_case: 'ACTIVE' as const };

afterEach(() => {
  window.history.replaceState(null, '', '/');
  vi.mocked(saveBlob).mockClear();
});

describe('the page', () => {
  it('has the rates first and the employees as the second tab', async () => {
    open({ tab: '' });
    expect(await screen.findByRole('link', { name: 'نسب الاشتراك' })).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('link', { name: 'الموظفون والتأمينات الاجتماعية' })).toHaveAttribute('href', '/admin/settings/social-insurance?tab=people');
    expect(screen.queryByRole('searchbox')).toBeNull();
  });

  it('who may change the rates and not read the runs has no second tab, whatever the address says', async () => {
    const { asked } = open({ codes: [PERMISSION.payrollComponentManage] });
    expect(await screen.findByRole('heading', { level: 1, name: 'التأمينات الاجتماعية' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'الموظفون والتأمينات الاجتماعية' })).toBeNull();
    expect(asked).toHaveLength(0);
  });
});

describe('the list', () => {
  it('shows each with his rates and the worst remark; what nobody can say is not a zero', async () => {
    const { people } = open({
      prepare: ({ people, db }) => {
        const [one, two, three] = people.employees.map(({ id }) => id) as [string, string, string];
        setDetails(people, one, known);
        setDetails(people, two, { gosi_registered: false });
        db.over.set(three, { issues: ['REGISTRATION_ASSUMED', 'NO_CONTRACT'], employee_rate_bp: null, employer_rate_bp: null, total_rate_bp: null, age: null, id_number: null });
      },
    });
    const [one, two, three] = people.employees.map(({ employee_code }) => employee_code) as [string, string, string];
    const first = await cells(one);
    expect(first[0]).toMatch(/^\*+\d{4}$/);
    expect(first.slice(1, 9)).toEqual(['السعودية', expect.stringMatching(/^\d+$/), 'نظام التأمينات الاجتماعية القديم', '11.75%', '9.75%', '21.5%', 'بيانات الموظف اليوم', '—']);
    expect((await cells(two)).slice(4, 7)).toEqual(['0%', '0%', '0%']);
    const third = await cells(three);
    expect(third[0]).toBe('—');
    expect([...third.slice(4, 7), third[8]]).toEqual(['—', '—', '—', 'بلا عقدو1 غيرها']);
  });

  it('somebody whom two runs pay has two rows, told apart by their month', async () => {
    const { people } = open({
      first: [
        http.get(PATH, async () => {
          const people = createPeopleDb({ count: 1 });
          const base = insurancePeopleHandlers(people, createInsurancePeopleMock(), { month: '2027-01', groupOf: () => 'g', contractOf: () => null });
          const client = createMockApiClient(base);
          const { data } = await client.GET('/v1/payroll/insurance/people', { params: { query: {} } });
          const [row] = data!.items;
          return HttpResponse.json({ total: 2, items: [row, { ...row, pay_group_id: 'other', month: '2027-02' }], page: { has_more: false, next_cursor: null } });
        }),
      ],
    });
    expect(await screen.findByText('يناير 2027')).toBeInTheDocument();
    expect(screen.getByText('فبراير 2027')).toBeInTheDocument();
    expect(people).toBeDefined();
    expect(screen.getByText(/^ما تأخذه التأمينات الاجتماعية من كل موظف/)).toBeInTheDocument();
  });

  it('asks the server for what is typed, and says when nobody matches', async () => {
    const { user, asked, people } = open();
    const code = people.employees[2]!.employee_code;
    await rowOf(code);
    await user.type(screen.getByRole('searchbox'), code);
    await waitFor(() => expect(screen.getAllByRole('row')).toHaveLength(2));
    expect(asked.at(-1)?.get('q')).toBe(code);
    await user.type(screen.getByRole('searchbox'), 'xx');
    expect(await screen.findByText(`لا نتائج لـ «${code}xx»`)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'مسح البحث' }));
    await rowOf(people.employees[0]!.employee_code);
  });

  it('filters by what the server filters, counts the filters and clears them with the establishment', async () => {
    const { user, asked } = open();
    await screen.findAllByRole('row');
    await user.click(screen.getByRole('button', { name: /تصفية النتائج/ }));
    const drawer = within(await screen.findByRole('dialog'));
    expect(drawer.getAllByRole('combobox').map((one) => one.closest('div')?.querySelector('label')?.textContent)).toEqual(['الجنسية', 'المشكلة', 'النظام', 'التسجيل في التأمينات', 'حالته في التأمينات', 'أساس الحساب']);
    await user.selectOptions(drawer.getByRole('combobox', { name: 'الجنسية' }), 'SAUDI');
    await user.selectOptions(drawer.getByRole('combobox', { name: 'المشكلة' }), 'NO_RATE');
    await user.click(drawer.getAllByRole('button').at(-1)!);
    expect(await screen.findByText('لا أحد يطابق هذه التصفية')).toBeInTheDocument();
    expect(Object.fromEntries(asked.at(-1)!)).toEqual({ nationality_group: 'SAUDI', issue: 'NO_RATE', limit: '50' });
    expect(screen.getByText('عوامل تصفية مفعّلة: 2')).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'الكيان النظامي' }), MOCK_LEGAL_ENTITIES[1]!.id);
    await waitFor(() => expect(asked.at(-1)?.get('legal_entity_id')).toBe(MOCK_LEGAL_ENTITIES[1]!.id));
    await user.click(screen.getAllByRole('button', { name: 'مسح كل عوامل التصفية' })[0]!);
    await waitFor(() => expect(Object.fromEntries(asked.at(-1)!)).toEqual({ limit: '50' }));
    await screen.findAllByRole('row');
  });

  it('reads the next page, keeps what is shown when that fails, and begins again when the list changed', async () => {
    let answer: 'fail' | 'moved' | null = 'fail';
    const { user } = open({
      count: 70,
      first: [http.get(PATH, ({ request }) => (new URL(request.url).searchParams.has('cursor') && answer ? (answer === 'fail' ? error(503, 'SERVICE_UNAVAILABLE') : error(400, 'VALIDATION_FAILED', [{ field: 'cursor', code: 'INVALID_VALUE' }])) : undefined))],
    });
    const more = () => screen.findByRole('button', { name: 'عرض المزيد' });
    await user.click(await more());
    await waitFor(() => expect(screen.getAllByRole('status').some((one) => /تعذّر/.test(one.textContent ?? ''))).toBe(true));
    expect(screen.getAllByRole('row')).toHaveLength(51);
    answer = 'moved';
    await user.click(await more());
    await waitFor(() => expect(screen.getAllByRole('status').some((one) => /تعذّر/.test(one.textContent ?? ''))).toBe(false));
    answer = null;
    await user.click(await more());
    await waitFor(() => expect(screen.getAllByRole('row').length).toBeGreaterThan(51));
    expect(screen.queryByRole('button', { name: 'عرض المزيد' })).toBeNull();
  });

  it('nobody is paid yet, no right, and no answer are said as what they are', async () => {
    const empty = open({ prepare: ({ people }) => people.employees.splice(0) });
    expect(await screen.findByText('لا يوجد موظفون بعد')).toBeInTheDocument();
    empty.unmount();
    const denied = open({ first: [http.get(PATH, () => error(403, 'FORBIDDEN'))] });
    expect(await screen.findByRole('heading', { name: /صلاحية/ })).toBeInTheDocument();
    denied.unmount();
    let down = true;
    const { user, people } = open({ first: [http.get(PATH, () => (down ? error(503, 'SERVICE_UNAVAILABLE') : undefined))] });
    const again = await screen.findByRole('button', { name: /إعادة المحاولة|حاول/ });
    down = false;
    await user.click(again);
    await rowOf(people.employees[0]!.employee_code);
  });
});

describe('the details', () => {
  const show = async (api: ReturnType<typeof open>) => {
    await api.user.click(await screen.findByRole('button', { name: `عرض تأمينات ${api.people.employees[0]!.full_name_ar}` }));
    return within(await screen.findByRole('dialog', { name: 'تأمينات الموظف' }));
  };
  /** The first employee with these values in his row. */
  const withRow = (over: Parameters<ReturnType<typeof createInsurancePeopleMock>['over']['set']>[1], codes = ALL) => open({ codes, prepare: ({ people, db }) => db.over.set(people.employees[0]!.id, over) });

  it('say the month, what is taken with its branches, and each remark with its meaning; the facts are changed in his file', async () => {
    const api = open({ prepare: ({ people }) => setDetails(people, people.employees[0]!.id, { ...known, gosi_registered: null }) });
    const drawer = await show(api);
    expect(drawer.getByRole('heading', { name: 'الاشتراك في مسير يناير 2027' })).toBeInTheDocument();
    expect(drawer.getByText('لا يحدد ملفه هل هو مسجل في التأمينات، فحُسب كأنه مسجل.')).toBeInTheDocument();
    expect(drawer.getAllByRole('row').map((row) => row.textContent)).toEqual(['الفرعصاحب العملالموظف', 'المعاشات9%9%', 'التعطل عن العمل (ساند)0.75%0.75%', 'الأخطار المهنية2%0%', 'الإجمالي11.75%9.75%']);
    expect(drawer.getByText('10,000.00')).toBeInTheDocument();
    expect(drawer.getByText('975.00')).toBeInTheDocument();
    expect(drawer.queryByText(/عمولة|قسيمته/)).toBeNull();
    expect(drawer.getByRole('link', { name: 'بيانات التأمينات في ملفه' })).toHaveAttribute('href', expect.stringContaining(api.people.employees[0]!.id));
  });

  it('a commission explains the wage; without a right on files there is no way to his', async () => {
    const drawer = await show(withRow({ insurable_commission: 150_000, id_number: null, age: null }, [PERMISSION.payrollRunRead]));
    expect(drawer.getByText(/عمولة شهرية ثابتة، قدرها عن شهر كامل/)).toHaveTextContent('1,500.00');
    expect(drawer.queryByRole('link', { name: 'بيانات التأمينات في ملفه' })).toBeNull();
  });

  it('the figures of a run that was sent are those of the payslip, and that is said', async () => {
    const api = withRow({ from_payslip: true, gosi_rate_id: null, reduction: 'NOT_REGISTERED' });
    expect((await cells(api.people.employees[0]!.employee_code))[7]).toBe('قسيمة المسير المرسل للاعتماد');
    const drawer = await show(api);
    expect(drawer.getByText('قسيمة المسير المرسل للاعتماد')).toBeInTheDocument();
    const note = drawer.getByText(/^النظام وأساس الحساب والنسب والمبالغ من قسيمته كما حُسبت/);
    // Before the remarks, which are of his file today; and the reason is the one of then.
    expect(note.compareDocumentPosition(drawer.getByRole('heading', { name: 'المشكلات' })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(drawer.getByText(/لأن ملفه كان يقول عند حساب القسيمة إنه غير مسجل/)).toBeInTheDocument();
    expect(drawer.queryByText(/لأن ملفه يقول/)).toBeNull();
  });

  it('without rates in force there is a way to them, and no amount', async () => {
    const drawer = await show(withRow({ issues: ['NO_RATE'], insurable_wage: null, employee_share: null, employer_share: null, branches: [] }));
    expect(drawer.getByRole('link', { name: 'نسب الاشتراك' })).toHaveAttribute('href', '/admin/settings/social-insurance?tab=rates');
    expect(drawer.queryByText('0.00')).toBeNull();
  });
});

describe('the report', () => {
  it('has everybody of the list on screen', async () => {
    const { user, asked, people } = open();
    const code = people.employees[0]!.employee_code;
    await rowOf(code);
    await user.type(screen.getByRole('searchbox'), code);
    await waitFor(() => expect(screen.getAllByRole('row')).toHaveLength(2));
    await user.click(screen.getByRole('button', { name: 'تنزيل التقرير' }));
    expect(await screen.findByText('نُزّل التقرير، وفيه كل من يطابق البحث والتصفية.')).toBeInTheDocument();
    expect(Object.fromEntries(asked.at(-1)!)).toEqual({ q: code });
    expect(saveBlob).toHaveBeenCalledWith('social-insurance-employees.xlsx', expect.anything());
  });

  it('says why there is no file, and is not offered without the right', async () => {
    const api = open({
      prepare: ({ db }) => {
        db.maxRows = 3;
      },
    });
    await screen.findAllByRole('row');
    await api.user.click(screen.getByRole('button', { name: 'تنزيل التقرير' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('ضيّق القائمة بالتصفية');
    expect(saveBlob).not.toHaveBeenCalled();
    api.unmount();
    open({ codes: [PERMISSION.payrollRunRead] });
    await screen.findAllByRole('row');
    expect(screen.queryByRole('button', { name: 'تنزيل التقرير' })).toBeNull();
  });
});

it('reads in English', async () => {
  open({ locale: 'en' });
  expect(await screen.findByRole('columnheader', { name: 'Employee share' })).toBeInTheDocument();
  expect(screen.getByRole('button', { name: 'Download report' })).toBeInTheDocument();
});

it('puts what stops the shares before what is assumed, and says a rate without useless zeros', () => {
  expect(byWeight(['REGIME_ASSUMED', 'NO_RATE'])).toEqual(['NO_RATE', 'REGIME_ASSUMED']);
  expect([percent(null), percent(0), percent(975)]).toEqual(['—', '0%', '9.75%']);
});

it('knows whose people the report holds: everybody, or only the groups he may both read and export', () => {
  const role = (name_ar: string, ...rights: Array<'VIEW' | 'EXPORT'>) => ({ name_ar, name_en: null, rights });
  const [both, seen, filed] = [role('أ', 'VIEW', 'EXPORT'), role('ب', 'VIEW'), role('ج', 'EXPORT')];
  const only = (codes: string[], ...roles: Array<typeof both>) => exportsOnly((code) => codes.includes(code), roles);
  expect(only([PERMISSION.payrollRunRead, PERMISSION.payrollRunExport], both)).toBeNull();
  expect(only([PERMISSION.payrollRunExport], seen)).toBeNull();
  expect(only([PERMISSION.payrollRunRead], both, seen, filed)).toEqual({ groups: [both, filed], partly: true });
  expect(only([], both, seen)).toEqual({ groups: [both], partly: true });
  expect(only([], both)).toEqual({ groups: [both], partly: false });
  expect(only([], seen)?.groups).toEqual([]);
});

it('a list of one month does not repeat it in every row', () => {
  const rows = (...months: string[]) => months.map((month) => ({ month }) as Parameters<typeof severalMonths>[0][number]);
  expect([severalMonths(rows('2027-01', '2027-01')), severalMonths(rows('2027-01', '2027-02')), severalMonths([])]).toEqual([false, true, false]);
});
