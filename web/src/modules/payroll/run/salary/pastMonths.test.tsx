import { todayCivilDate } from '@datropix/date-utils';
import { configure, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { changeSalary, salariesOf, salaryOn } from '@/mocks/salaryChangeMock';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayslipPage } from '../../PayslipPage';
import { PayrollRunPage } from '../../PayrollRunPage';
import { PAYROLL_PATHS } from '../../paths';
import { NotCalculated } from './PastMonths';
import { owesNothing } from './pastModel';
import type { SalaryChangeInput, SalaryPreview } from './salaryApi';

// A salary that starts in a closed month (T-0280 S7): what each month owes is shown, and saved as it was shown.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const CHANGE = '*/v1/payroll/employees/:id/salary-changes';
const SHOW = 'احسب فرق الأشهر المقفلة';
const SAVE = 'احفظ التعديل والفروق';
const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069\u200e\u200f]/g, '').replace(/\s+/g, ' ');

function setup({ extra, prepare }: { extra?: (db: PayrollDb) => RequestHandler[]; prepare?: (db: PayrollDb, him: string, closed: PayrollDb['runs'][number]) => void } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const closed = db.runs.find((one) => one.month === shiftMonth(run.month, -1) && one.legal_entity_id === run.legal_entity_id)!;
  const him = people.employees.find((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE')!;
  prepare?.(db, him.id, closed);
  calculate(db, run);
  const client = createMockApiClient([...(extra?.(db) ?? []), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { db, run, closed, him, client, store: salariesOf(people) };
}
type Api = ReturnType<typeof setup>;

/** The form with a new basic salary, dated on the first day of the closed month. */
async function open(api: Api, basic = '9000') {
  const { user } = renderScreen(
    <ThemeScopeProvider value="payroll">
      <PayrollRunPage runId={api.run.id} />
    </ThemeScopeProvider>,
    { client: api.client, permissions: HR },
  );
  await waitFor(() => expect(document.querySelector(`tr[data-employee="${api.him.id}"]`)).not.toBeNull());
  await user.click(within(document.querySelector<HTMLElement>(`tr[data-employee="${api.him.id}"]`)!).getByRole('button', { name: 'إجراءات أخرى' }));
  await user.click(within(await screen.findByRole('menu')).getByRole('menuitem', { name: 'تعديل الراتب' }));
  const form = within(await screen.findByRole('dialog', { name: 'تعديل الراتب' }));
  await form.findByLabelText(/^الراتب الأساسي/);
  fireEvent.change(form.getByLabelText(/^يبدأ من/), { target: { value: api.closed.period_start } });
  await form.findByRole('button', { name: SHOW });
  await retype(user, form, basic);
  return { user, form };
}
type User = Awaited<ReturnType<typeof open>>['user'];
type Form = Awaited<ReturnType<typeof open>>['form'];
async function retype(user: User, form: Form, basic: string) {
  const box = form.getByLabelText(/^الراتب الأساسي/);
  await user.clear(box);
  await user.type(box, basic);
}
const press = (user: User, form: Form, name: string) => user.click(form.getByRole('button', { name }));
const because = (user: User, form: Form) => user.type(form.getByLabelText(/^سبب التعديل/), 'زيادة سنوية');
const shown = () => waitFor(() => expect(document.querySelector('[data-past]')).not.toBeNull()).then(() => document.querySelector<HTMLElement>('[data-past]')!);
const saved = () => waitFor(() => expect(document.querySelector('[data-saved-months]')).not.toBeNull()).then(() => document.querySelector<HTMLElement>('[data-saved-months]')!);

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('a salary that starts in a closed month', () => {
  it('shows what the month owes without a reason, saves it as shown, and says where it stands', async () => {
    const api = setup();
    const { user, form } = await open(api);
    expect(form.getByText(/هذا التاريخ في شهر مقفل/)).toBeInTheDocument();
    await press(user, form, SHOW);
    const past = await shown();
    const row = within(past).getByRole('row', { name: /^الراتب الأساسي/ });
    expect(within(row).getAllByRole('cell').map((cell) => plain(cell.textContent))).toEqual(['8,000.00', '9,000.00', '+1,000.00']);
    expect(api.store.sent).toHaveLength(0);
    expect(api.db.fixes).toHaveLength(0);

    await press(user, form, SAVE);
    expect(form.getByText('اكتب سبب التعديل.')).toBeInTheDocument();
    await because(user, form);
    await press(user, form, SAVE);
    const after = await saved();
    expect(api.store.sent.at(-1)!.check).toBeTruthy();
    expect(plain(after.textContent)).toContain('1,0');
    expect(within(after).getByRole('link', { name: /^تصحيح قسيمة/ })).toHaveAttribute('href', PAYROLL_PATHS.payslip(api.closed.id, api.him.id));
    expect(api.db.fixes).toHaveLength(1);
  });

  it('another amount from the first day of the open month: the run pays the difference, and nothing says that it stays the same (B1)', async () => {
    const api = setup();
    const change = (on: string, basic: number): SalaryChangeInput => {
      const now = salaryOn(api.db, api.him.id, on);
      return { effective_from: on, basic_salary: basic, housing_allowance: now.housing_allowance, other_allowances: now.other_allowances, allowances: now.allowances.map(({ id, amount }) => ({ id, amount })), reason: 'زيادة', expected_version: now.version, keep_later_changes: true };
    };
    changeSalary(api.db, api.him.id, change(api.run.period_start, 950_000));
    calculate(api.db, api.run);
    const net = () => api.db.payslips.get(api.run.id)!.find(({ employee_id }) => employee_id === api.him.id)!.net_amount;
    const was = net();
    const { user, form } = await open(api);
    await user.click(form.getByRole('checkbox', { name: /^أبقِ المسجَّل/ }));
    await press(user, form, SHOW);
    await shown();
    const same = /لا تتغير بهذا|لا يتغير به|هذا لا يتغير/;
    expect(screen.getByRole('dialog').textContent).not.toMatch(same);
    await because(user, form);
    await press(user, form, SAVE);
    await saved();
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'إغلاق' }));
    expect(await screen.findByText(/احسب المسير من جديد لتظهر مبالغه\.$/)).toBeInTheDocument();
    await waitFor(() => expect(document.querySelector(`tr[data-employee="${api.him.id}"] [data-row-note="general"]`)).not.toBeNull());
    calculate(api.db, api.run);
    expect(net()).toBe(was + 100_000);
  });

  const notWorkedOut = (over: Partial<SalaryPreview>) => (db: PayrollDb) => [
    http.post(`${CHANGE}/preview`, async ({ request, params }) => HttpResponse.json({ ...(changeSalary(db, String(params.id), (await request.clone().json()) as SalaryChangeInput, true) as SalaryPreview), ...over })),
  ];
  it('months that nobody worked out: never "nothing is owed", and named again after saving (B2, q1097-3)', async () => {
    const api = setup({ extra: notWorkedOut({ months: [], total: 0, not_calculated: [{ month: '2026-10', reason: 'SKIPPED' }] }) });
    const { user, form } = await open(api);
    await press(user, form, SHOW);
    const past = await shown();
    expect(past).not.toHaveTextContent('لا فرق له عن الأشهر المقفلة');
    expect(past).toHaveTextContent('أكتوبر 2026: تُخطّي هذا الشهر.');
    await because(user, form);
    await press(user, form, SAVE);
    await screen.findByText(/^حُفظ الراتب الجديد/);
    const after = screen.getByRole('dialog');
    expect(after).toHaveTextContent('أكتوبر 2026: تُخطّي هذا الشهر.');
    expect(after).toHaveTextContent('إن كان له فرق عنها فادفعه خارج النظام.');
  });

  it('a month paid with a later run: what is missing is entered, not paid outside the system (q1097-5)', async () => {
    const { client } = setup();
    const later = { month: '2026-10', reason: 'PAID_WITH_LATER_RUN' } as unknown as SalaryPreview['not_calculated'][number];
    const view = renderScreen(<NotCalculated months={[later]} />, { client });
    expect(screen.getByText(/أدخل ما يزيده الراتب الجديد عنه يدويًا/)).toBeInTheDocument();
    expect(screen.queryByText(/فادفعه خارج النظام/)).toBeNull();
    view.unmount();
    renderScreen(<NotCalculated months={[later, { month: '2026-09', reason: 'SKIPPED' }]} />, { client });
    expect(screen.getByText('إن كان له فرق عن بقية الأشهر فادفعه خارج النظام.')).toBeInTheDocument();
  });

  it.each<[string, Partial<SalaryPreview>, boolean]>([
    ['nothing at all', { months: [], not_calculated: [] }, true],
    ['a month that was not worked out', { months: [], not_calculated: [{ month: '2026-10', reason: 'NO_RUN' }] }, false],
    ['days settled outside payroll', { months: [{ items: [], days_settled_outside: ['2026-10-04'] } as unknown as SalaryPreview['months'][number]], not_calculated: [] }, false],
  ])('nothing is owed only when every month says so: %s', (_, preview, nothing) => expect(owesNothing(preview as SalaryPreview)).toBe(nothing));

  it('a try without an answer was saved after all, then another amount: not said that it was not saved (q1097-2)', async () => {
    let held: (() => void) | null = null;
    const api = setup({
      extra: (db) => [
        http.post(CHANGE, async ({ request, params }) => {
          if (held) return undefined;
          const input = (await request.clone().json()) as SalaryChangeInput;
          // It reaches the server only after the form looked.
          held = () => void changeSalary(db, String(params.id), input);
          return HttpResponse.error();
        }),
      ],
    });
    const { user, form } = await open(api);
    await press(user, form, SHOW);
    await shown();
    await because(user, form);
    await press(user, form, SAVE);
    await form.findByText(/^لم يصل رد، فلا يُعرف هل حُفظ التعديل/);
    held!();
    await retype(user, form, '9500');
    await press(user, form, 'احسب الفرق من جديد');
    expect(await form.findByText(/^لم يصل رد على الحفظ، وراتبه المسجّل الآن غير ما كتبته/)).toBeInTheDocument();
    expect(form.queryByText(/ولم يُحفظ تعديلك/)).toBeNull();
    expect(api.db.fixes).toHaveLength(1);
  });

  it('another amount is another difference: it is worked out again before it can be saved', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await press(user, form, SHOW);
    await shown();
    await retype(user, form, '9500');
    expect(form.getByText(/احسبه من جديد قبل الحفظ/)).toBeInTheDocument();
    expect(form.queryByRole('button', { name: SAVE })).toBeNull();
    await press(user, form, 'احسب الفرق من جديد');
    expect(within(await shown()).getByText('+1,500.00')).toBeInTheDocument();
  });

  it('something changed since it was shown: nothing is saved, and the new figures are shown to be agreed to', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await press(user, form, SHOW);
    await shown();
    await because(user, form);
    api.store.settledOutside.set(api.closed.month, [`${api.closed.month}-10`]);
    await press(user, form, SAVE);
    expect(await form.findByText(/تغيّر شيء في هذه الأشهر بعد أن رأيتها، ولم يُحفظ التعديل/)).toBeInTheDocument();
    expect(form.getByText(/أيام سُوّي تغيير حضورها خارج الرواتب/)).toBeInTheDocument();
    expect(api.db.fixes).toHaveLength(0);
    await press(user, form, SAVE);
    expect(within(await saved()).getByText(/أيام سُوّي تغيير حضورها خارج الرواتب/)).toBeInTheDocument();
    expect(api.db.fixes).toHaveLength(1);
  });

  it('the answer is lost: what was saved is found, with the months as they were shown', async () => {
    let lost = false;
    const api = setup({
      extra: (db) => [
        http.post(CHANGE, async ({ request, params }) => {
          if (lost) return undefined;
          lost = true;
          changeSalary(db, String(params.id), (await request.clone().json()) as SalaryChangeInput);
          return HttpResponse.error();
        }),
      ],
    });
    const { user, form } = await open(api);
    await press(user, form, SHOW);
    await shown();
    await because(user, form);
    await press(user, form, SAVE);
    const after = await saved();
    expect(within(after).getByText(/لم يصل رد على الحفظ\. هذه المبالغ كما ظهرت لك قبله/)).toBeInTheDocument();
    expect(within(after).getAllByRole('link')).toHaveLength(1);
    expect(api.db.fixes).toHaveLength(1);
  });

  it('overtime paid by hand stands apart from the difference, before and after, and with the correction', async () => {
    const api = setup({
      prepare: (db, him, closed) => {
        const slip = db.payslips.get(closed.id)!.find(({ employee_id }) => employee_id === him)!;
        slip.facts.outside_run = [{ code: 'OVERTIME', name_ar: 'العمل الإضافي', name_en: 'Overtime', amount: 50_000, minutes: 600 }];
      },
    });
    const { user, form } = await open(api);
    await press(user, form, SHOW);
    const before = await shown();
    const hand = before.querySelector<HTMLElement>('[data-by-hand]')!;
    expect(hand).toHaveTextContent('هذا ليس ضمن الفرق أعلاه ولا يصرفه المسير');
    const month = api.closed.month;
    await because(user, form);
    await press(user, form, SAVE);
    expect((await saved()).querySelector('[data-by-hand]')).toHaveTextContent('لا يصرفه المسير');
    const difference = api.db.fixes[0]!.salary_change!.outside_run!.difference;
    expect(difference).toBeGreaterThan(0);
    calculate(api.db, api.run);
    const slip = api.db.payslips.get(api.run.id)!.find(({ employee_id }) => employee_id === api.him.id)!;
    expect(slip.facts.outside_run).toContainEqual(expect.objectContaining({ code: `SALARY_DIFFERENCE_${month.replace('-', '_')}`, amount: difference }));
    expect(slip.lines.filter(({ correction }) => correction).map(({ amount }) => amount)).toEqual([api.db.fixes[0]!.rightLines[0]!.amount - api.db.fixes[0]!.wrongLines[0]!.amount]);
  });

  it('a lower salary is refused in words, with the way to the correction of the payslip', async () => {
    const api = setup();
    const { user, form } = await open(api, '7000');
    await press(user, form, SHOW);
    expect(await form.findByText(/لا يُخفَّض الراتب في شهر مقفل/)).toBeInTheDocument();
    expect(await form.findByRole('link', { name: /^صحّح قسيمة/ })).toHaveAttribute('href', PAYROLL_PATHS.correct(api.closed.id, api.him.id));
  });

  it.each([
    ['FORMULA_STOPPED', /لا يمكن حساب معادلة أحد بدلاته في/],
    ['CHANGED_DAY_UNKNOWN', /يوم تغيّر حضوره وسُوّي في راتب لاحق/],
  ])('%s: said at the date, with the month', async (code, words) => {
    const api = setup();
    api.store.cannot.set(api.closed.month, code);
    const { user, form } = await open(api);
    await press(user, form, SHOW);
    expect(await form.findByText(words)).toBeInTheDocument();
    expect(form.getByLabelText(/^يبدأ من/)).toBeInvalid();
    expect(document.querySelector('[data-past]')).toBeNull();
  });
});

describe('the correction that a salary change made', () => {
  const made = (prepare?: Parameters<typeof setup>[0]) => {
    const api = setup(prepare);
    const { him, closed, db } = api;
    const input = (check?: string): SalaryChangeInput => {
      const contract = db.people.contracts.get(him.id)![0]!;
      const components = db.components.filter((one) => one.employee_id === him.id);
      return { effective_from: closed.period_start, basic_salary: contract.basic_salary + 100_000, housing_allowance: contract.housing_allowance, other_allowances: contract.other_allowances, allowances: components.map(({ id, amount }) => ({ id, amount })), reason: 'زيادة سنوية', expected_version: version, keep_later_changes: true, ...(check ? { check } : {}) };
    };
    const version = salaryOn(db, him.id, closed.period_start).version;
    const preview = changeSalary(db, him.id, input(), true);
    changeSalary(db, him.id, input(preview.check));
    return api;
  };

  it('says why it is there and the wage for social insurance; taken back, the new salary stays', async () => {
    const api = made();
    const { user } = renderScreen(<PayslipPage runId={api.closed.id} employeeId={api.him.id} />, { client: api.client, permissions: HR });
    const card = within(await screen.findByRole('article', { name: /^تصحيح \d/ }));
    expect(card.getByText('بسبب تعديل راتب يبدأ في شهر مقفل')).toBeInTheDocument();
    await user.click(card.getByRole('button', { name: 'إلغاء التصحيح' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/لا يلغي الراتب الجديد/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'نعم، ألغِ التصحيح' }));
    await waitFor(() => expect(api.db.fixes[0]!.cancel_reason).toBe('MISTAKE'));
  });

  it('a later sent run priced a day at it: named with its month', async () => {
    const api = made({
      extra: () => [
        http.post('*/v1/payroll/payslip-corrections/:id/cancel', () =>
          HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field: 'status', code: 'DAY_PRICED' }, { field: 'priced_month:2026-11', code: 'REVIEWED' }] } }, { status: 409 }),
        ),
      ],
    });
    const { user } = renderScreen(<PayslipPage runId={api.closed.id} employeeId={api.him.id} />, { client: api.client, permissions: HR });
    await user.click(within(await screen.findByRole('article', { name: /^تصحيح \d/ })).getByRole('button', { name: 'إلغاء التصحيح' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'نعم، ألغِ التصحيح' }));
    expect(await screen.findByText(/حُسب يوم متغيّر من هذا الشهر بالراتب الذي في هذا التصحيح، ودخل في مسير نوفمبر 2026 \(حالته: بانتظار الموافقة\)/)).toBeInTheDocument();
  });

  it('nothing but overtime paid by hand: it is open, and no run owes money', async () => {
    const api = made();
    const fix = api.db.fixes[0]!;
    fix.rightLines = fix.wrongLines;
    fix.salary_change!.outside_run = { minutes: 600, before: 50_000, now: 56_250, difference: 6_250 };
    renderScreen(<PayslipPage runId={api.closed.id} employeeId={api.him.id} />, { client: api.client, permissions: HR });
    const card = await screen.findByRole('article', { name: /^تصحيح \d/ });
    expect(plain(card.textContent)).toMatch(/عمل إضافي يُدفع يدويًا: .*62\.50/);
    expect(within(card).getByText('ينتظر')).toBeInTheDocument();
  });
});
