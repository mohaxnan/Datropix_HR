import { addDays, todayCivilDate } from '@datropix/date-utils';
import { configure, fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { changeSalary, salariesOf, salaryOn } from '@/mocks/salaryChangeMock';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../../PayrollRunPage';
import { DEFAULT_VIEW, saveView } from '../../tableView';
import type { SalaryChangeInput } from './salaryApi';

// "Edit salary" of a row (T-0278 S6), against a mock with the rules of the server.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const RIGHTS = [PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage];
const HR = grantedPermissions(RIGHTS);
const SALARY = '*/v1/payroll/employees/:id/salary';
const CHANGE = '*/v1/payroll/employees/:id/salary-changes';
const EDIT = 'تعديل الراتب';
const SAVE = 'احفظ التعديل';
const plain = (text: string | null | undefined) => (text ?? '').replace(/[\u2066-\u2069\u200e\u200f]/g, '');

const refusal = (status: number, code: string, details: Array<{ field: string; code: string }> = [], request_id = 'req-1') =>
  HttpResponse.json({ error: { code, message: code, request_id, details } }, { status });

function setup({ extra, prepare }: { extra?: (db: PayrollDb) => RequestHandler[]; prepare?: (db: PayrollDb) => void } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const paid = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE');
  const him = paid[0]!;
  prepare?.(db);
  calculate(db, run);
  const client = createMockApiClient([...(extra?.(db) ?? []), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const row = async () => {
    await waitFor(() => expect(document.querySelector(`tr[data-employee="${him.id}"]`)).not.toBeNull());
    return within(document.querySelector<HTMLElement>(`tr[data-employee="${him.id}"]`)!);
  };
  const next = `${shiftMonth(run.month, 1)}-01`;
  return {
    db,
    run,
    him,
    row,
    /** The first day of the next month. */
    next,
    sent: () => salariesOf(people).sent,
    /** Somebody else saves meanwhile. */
    other: (from: string, change: Partial<SalaryChangeInput>) => {
      const now = salaryOn(db, him.id, from);
      const { basic_salary, housing_allowance, other_allowances } = now;
      return changeSalary(db, him.id, {
        effective_from: from,
        basic_salary,
        housing_allowance,
        other_allowances,
        allowances: now.allowances.map(({ id, amount }) => ({ id, amount })),
        reason: 'قرار الإدارة',
        expected_version: now.version,
        keep_later_changes: true,
        ...change,
      });
    },
    show: (permissions = HR, locale: 'ar' | 'en' = 'ar') =>
      renderScreen(
        <ThemeScopeProvider value="payroll">
          <PayrollRunPage runId={run.id} />
        </ThemeScopeProvider>,
        { client, permissions, locale },
      ),
  };
}
type Api = ReturnType<typeof setup>;
type User = ReturnType<Api['show']>['user'];

const menuOf = async (api: Api, user: User, name = 'إجراءات أخرى') => {
  await user.click((await api.row()).getByRole('button', { name }));
  return within(await screen.findByRole('menu'));
};
const namesIn = (menu: ReturnType<typeof within>) => menu.getAllByRole('menuitem').map((item: HTMLElement) => item.textContent);
/** Opens the form and waits for his pay. */
async function open(api: Api) {
  const { user } = api.show();
  await user.click((await menuOf(api, user)).getByRole('menuitem', { name: EDIT }));
  const form = within(await screen.findByRole('dialog', { name: EDIT }));
  await form.findByLabelText(/^الراتب الأساسي/);
  return { user, form };
}
type Form = Awaited<ReturnType<typeof open>>['form'];
const type = async (user: User, form: Form, label: RegExp, text: string) => {
  const box = form.getByLabelText(label);
  await user.clear(box);
  await user.type(box, text);
};
const raise = async (user: User, form: Form, basic = '9000') => {
  await type(user, form, /^الراتب الأساسي/, basic);
  await type(user, form, /^سبب التعديل/, 'زيادة سنوية');
};
const save = (user: User, form: Form) => user.click(form.getByRole('button', { name: SAVE }));
const cells = (key: string) => [...document.querySelectorAll(`[data-part="${key}"] td`)].map((cell) => plain(cell.textContent));
const at = (form: Form, day: string) => fireEvent.change(form.getByLabelText(/^يبدأ من/), { target: { value: day } });
const gone = () => waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('who is offered it', () => {
  it('stands after the file and before the stop of the salary', async () => {
    const api = setup();
    const { user } = api.show();
    expect(namesIn(await menuOf(api, user))).toEqual(['تفاصيل', 'عرض ملف الموظف', EDIT, 'إيقاف الراتب']);
  });

  it('nobody without the right to edit employees', async () => {
    const api = setup();
    const { user } = api.show(grantedPermissions(RIGHTS.filter((right) => right !== PERMISSION.employeeWrite)));
    expect(namesIn(await menuOf(api, user))).not.toContain(EDIT);
  });

  it('needs no right to run payroll', async () => {
    const api = setup();
    const { user } = api.show(grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.payrollRunRead]));
    expect(namesIn(await menuOf(api, user))).toEqual(['تفاصيل', 'عرض ملف الموظف', EDIT]);
  });

  it('not on a run that was sent, nor on a trial run', async () => {
    const sent = setup();
    sendRun(sent.db, sent.run);
    const first = sent.show();
    expect(namesIn(await menuOf(sent, first.user))).not.toContain(EDIT);
    first.unmount();
    const trial = setup();
    trial.run.is_trial = true;
    const second = trial.show();
    expect(namesIn(await menuOf(trial, second.user))).not.toContain(EDIT);
  });

  it('not in the old view, which stays as it was', async () => {
    saveView('member-1', { ...DEFAULT_VIEW, design: 'old' });
    const api = setup();
    api.show();
    await api.row();
    expect(screen.queryByRole('button', { name: EDIT })).toBeNull();
  });

  it('his own salary: says who can, and shows no form', async () => {
    const api = setup({ extra: (db) => [http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.people.employees[0]!.id }))] });
    const { user } = api.show();
    await user.click((await menuOf(api, user)).getByRole('menuitem', { name: EDIT }));
    expect(await screen.findByText(/^لا يمكنك تعديل راتبك بنفسك/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: SAVE })).toBeNull();
  });
});

describe('before it is saved', () => {
  it('shows every part of his pay, then old and new and the total', async () => {
    const api = setup();
    const { user, form } = await open(api);
    expect(form.getAllByRole('textbox').map((box) => (box as HTMLInputElement).value)).toEqual(['8,000.00', '2,000.00', '500.00', '500.00', '']);
    expect(form.getByLabelText(/^يبدأ من/)).toHaveValue(api.run.period_start);
    expect(cells('total')).toEqual(['11,000.00', '11,000.00']);
    expect(await form.findByText('اكتب مبلغًا جديدًا ليظهر هنا أول شهر يُصرف به.')).toBeInTheDocument();
    expect(form.getAllByRole('columnheader').map((head) => head.textContent)).toEqual(['البند', 'قبل', 'بعد']);
    await type(user, form, /^الراتب الأساسي/, '9,000.50');
    await type(user, form, /^بدل مواصلات/, '0');
    expect(cells('basic_salary')).toEqual(['8,000.00', '9,000.50']);
    expect(cells('allowance:TRANSPORT')).toEqual(['500.00', 'يتوقف']);
    expect(cells('total')).toEqual(['11,000.00', '11,500.50']);
    expect(form.getByText(/^أول شهر يُصرف بالراتب الجديد: .+، وهو شهر هذا المسير\.$/)).toBeInTheDocument();
    // No day of the month is before its first one.
    expect(form.queryByText(/لا يُقسم بين راتبين/)).toBeNull();
    expect(form.getByText('يلزم حساب المسير من جديد ليدخل فيه الراتب الجديد.')).toBeInTheDocument();
  });

  const DAYS_BEFORE = /^الأيام التي قبل .+ في مسير .+ هذا تُصرف بالراتب السابق\.$/;
  const fromItsDay = (api: Api) => (api.run.day_rules = { ...api.run.day_rules!, salary_change_in_month: 'FROM_ITS_DAY' });

  it('a run that pays from its day: the days before the date keep the old salary, and only a date inside its month has some', async () => {
    const api = setup();
    fromItsDay(api);
    const { user, form } = await open(api);
    await raise(user, form);
    expect(form.queryByText(DAYS_BEFORE)).toBeNull();
    at(form, addDays(api.run.period_start, 9));
    expect(await form.findByText(DAYS_BEFORE)).toBeInTheDocument();
    at(form, api.next);
    await waitFor(() => expect(form.queryByText(DAYS_BEFORE)).toBeNull());
    expect(form.queryByText(/لا يُقسم بين راتبين/)).toBeNull();
  });

  it('another amount later in the month: some days may be paid with it, before and after it is saved', async () => {
    const api = setup();
    fromItsDay(api);
    api.other(addDays(api.run.period_start, 19), { basic_salary: 1_100_000 });
    calculate(api.db, api.run);
    const { user, form } = await open(api);
    at(form, addDays(api.run.period_start, 9));
    await form.findByLabelText(/^الراتب الأساسي/);
    await raise(user, form, '9500');
    expect(await form.findByText(/^الراتب الأساسي: قد يُصرف المبلغ الجديد لبعض أيام .+ فقط/)).toBeInTheDocument();
    expect(form.queryByText(/لا تتغير بهذا التعديل|لا يتغير به أي شهر/)).toBeNull();
    await user.click(form.getByRole('checkbox', { name: /^أبقِ المسجَّل/ }));
    await save(user, form);
    await gone();
    expect(await screen.findByText(/أعد حساب المسير: قد يدخل فيه لبعض أيام الشهر فقط\.$/)).toBeInTheDocument();
  });

  it('refuses 12,50, an empty reason and a form without a change, and sends nothing', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await type(user, form, /^الراتب الأساسي/, '12,50');
    expect(cells('total')[1]).toBe('—');
    await save(user, form);
    expect(form.getByLabelText(/^الراتب الأساسي/)).toBeInvalid();
    expect(form.getByLabelText(/^الراتب الأساسي/)).toHaveValue('12,50');
    expect(form.getByText('اكتب سبب التعديل.')).toBeInTheDocument();
    await type(user, form, /^الراتب الأساسي/, '8000');
    await type(user, form, /^سبب التعديل/, 'زيادة سنوية');
    await save(user, form);
    expect(await form.findByText('لم يتغير أي مبلغ، فلا شيء يُحفظ.')).toBeInTheDocument();
    expect(api.sent()).toEqual([]);
  });

  it('another date shows the pay of that date and keeps what was typed', async () => {
    const api = setup();
    api.other(api.next, { housing_allowance: 300_000 });
    const { user, form } = await open(api);
    await type(user, form, /^الراتب الأساسي/, '9000');
    at(form, api.next);
    await waitFor(() => expect(form.getByLabelText(/^بدل سكن/)).toHaveValue('3,000.00'));
    expect(form.getByLabelText(/^الراتب الأساسي/)).toHaveValue('9000');
    expect(await form.findByText(/^مسير .+ هذا لا يتغير\.$/)).toBeInTheDocument();
  });

  it('an allowance not paid on the date: what was typed for it is said to be left out', async () => {
    const api = setup({
      prepare: (db) => {
        const mine = db.components.find((one) => one.employee_id === db.people.employees[0]!.id)!;
        mine.effective_to = addDays(`${shiftMonth(monthOf(todayCivilDate()), 1)}-01`, -1);
      },
    });
    const { user, form } = await open(api);
    expect(form.getByText(/^ينتهي في .+، وينتهي معه المبلغ الجديد/)).toBeInTheDocument();
    await type(user, form, /^بدل مواصلات/, '0');
    expect(form.getByText(/^له تاريخ انتهاء: .+ صار بلا تاريخ انتهاء\.$/)).toBeInTheDocument();
    await type(user, form, /^بدل مواصلات/, '700');
    at(form, api.next);
    expect(await form.findByText(/^لا يُصرف له في .+: بدل مواصلات\. ما كتبته لذلك لن يُحفظ/)).toBeInTheDocument();
    expect(form.queryByLabelText(/^بدل مواصلات/)).toBeNull();
  });

  it('a date in a closed month is not sent; a cleared date shows no pay', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await raise(user, form);
    at(form, addDays(api.run.period_start, -1));
    await form.findByLabelText(/^الراتب الأساسي/);
    // What the closed months owe is shown first (`pastMonths.test.tsx`).
    await waitFor(() => expect(form.getByRole('button', { name: 'احسب فرق الأشهر المقفلة' })).toBeEnabled());
    expect(form.queryByRole('button', { name: SAVE })).toBeNull();
    expect(api.sent()).toEqual([]);
    at(form, '');
    expect(form.queryByLabelText(/^الراتب الأساسي/)).toBeNull();
    expect(form.getByRole('button', { name: SAVE })).toBeDisabled();
    at(form, api.run.period_start);
    expect(await form.findByLabelText(/^الراتب الأساسي/)).toHaveValue('9000');
  });

  it('without the right to allowances they are shown and stay', async () => {
    const api = setup({ prepare: (db) => (salariesOf(db.people).mayChangeAllowances = false) });
    const { user, form } = await open(api);
    expect(form.queryByLabelText(/^بدل مواصلات/)).toBeNull();
    expect(cells('allowance:TRANSPORT')).toEqual(['500.00', '500.00']);
    expect(form.getByText(/^لا تملك صلاحية تعديل البدلات الشهرية/)).toBeInTheDocument();
    await raise(user, form);
    await save(user, form);
    await gone();
    expect(api.sent()[0]!.allowances).toEqual([expect.objectContaining({ amount: 50_000 })]);
  });

  it('his pay that cannot be read has a way to try again', async () => {
    let fail = true;
    const api = setup({ extra: () => [http.get(SALARY, () => (fail ? refusal(500, 'INTERNAL') : undefined))] });
    const { user } = api.show();
    await user.click((await menuOf(api, user)).getByRole('menuitem', { name: EDIT }));
    const form = within(await screen.findByRole('dialog', { name: EDIT }));
    const again = await form.findByRole('button', { name: /حاول|إعادة المحاولة/ });
    expect(form.getByRole('button', { name: SAVE })).toBeDisabled();
    fail = false;
    await user.click(again);
    expect(await form.findByLabelText(/^الراتب الأساسي/)).toHaveValue('8,000.00');
  });

  it('no contract on the date: says it at the date', async () => {
    const api = setup({ extra: () => [http.get(SALARY, () => refusal(409, 'CONFLICT', [{ field: 'effective_from', code: 'NO_CONTRACT' }]))] });
    const { user } = api.show();
    await user.click((await menuOf(api, user)).getByRole('menuitem', { name: EDIT }));
    expect(await screen.findByText('لا عقد لهذا الموظف. أضف عقده في ملفه أولًا.')).toBeInTheDocument();
  });
});

describe('saving', () => {
  it('records it, says it, and the row and the run wait for a calculation', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await raise(user, form);
    await save(user, form);
    await gone();
    expect(await screen.findByText(/^حُفظ الراتب الجديد، من .+\. أعد حساب المسير ليدخل فيه\.$/)).toBeInTheDocument();
    expect(api.sent()).toEqual([expect.objectContaining({ effective_from: api.run.period_start, basic_salary: 900_000, housing_allowance: 200_000, reason: 'زيادة سنوية', keep_later_changes: false })]);
    const note = 'تغيّر راتبه بعد آخر حساب. أعد حساب المسير ليدخل الراتب الجديد فيه.';
    const sign = () => document.querySelector<HTMLElement>(`tr[data-employee="${api.him.id}"] [data-row-note]`);
    await waitFor(() => expect(sign()).toHaveAttribute('data-row-note', 'general'));
    await user.click(sign()!);
    expect(await screen.findByText(note)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(await screen.findByRole('button', { name: 'أعد الحساب' }));
    await waitFor(() => expect(sign()).toBeNull());
    await waitFor(() => expect(plain(document.querySelector(`tr[data-employee="${api.him.id}"]`)!.textContent)).toContain('9,000.00'));
  });

  it('a double press saves once', async () => {
    let posts = 0;
    const api = setup({ extra: () => [http.post(CHANGE, () => void posts++)] });
    const { user, form } = await open(api);
    await raise(user, form);
    const button = form.getByRole('button', { name: SAVE });
    fireEvent.click(button);
    fireEvent.click(button);
    await gone();
    expect(posts).toBe(1);
  });

  it('from the next month on: this run does not change', async () => {
    const api = setup();
    const { user, form } = await open(api);
    at(form, api.next);
    await waitFor(() => expect(form.getByRole('button', { name: SAVE })).toBeEnabled());
    await raise(user, form);
    await save(user, form);
    await gone();
    expect(await screen.findByText(/هذا المسير لا يتغير\.$/)).toBeInTheDocument();
    expect(screen.queryByText(/^تغيّر راتبه بعد آخر حساب/)).toBeNull();
  });

  it('later changes: named with their amounts, agreed to, and what moved is shown', async () => {
    const api = setup();
    api.other(api.next, { housing_allowance: 300_000 });
    const { user, form } = await open(api);
    const item = form.getByText(/^تعديل راتب من/);
    expect(plain(item.textContent)).toMatch(/بدل سكن 3,000\.00 ر\.س$/);
    await raise(user, form);
    await save(user, form);
    expect(await form.findByText('أكّد أن المسجَّل من تاريخ لاحق يبقى، ثم احفظ.')).toBeInTheDocument();
    expect(api.sent()).toEqual([]);
    await user.click(form.getByRole('checkbox', { name: /^أبقِ المسجَّل/ }));
    await save(user, form);
    // Its housing was entered for that date; its basic follows the new salary.
    await waitFor(() => expect(document.querySelector('[data-moved]')).not.toBeNull());
    expect(plain(document.querySelector('[data-moved] li')!.textContent)).toMatch(/الراتب الأساسي 9,000\.00.*بدل سكن 3,000\.00/);
    expect(api.sent()[0]).toMatchObject({ keep_later_changes: true });
    await user.click(screen.getByRole('button', { name: 'إغلاق' }));
    await gone();
    expect(await screen.findByText(/أعد حساب المسير ليدخل فيه\.$/)).toBeInTheDocument();
  });

  it('a later date in the same month: that month is paid by it', async () => {
    const api = setup();
    api.other(addDays(api.run.period_start, 9), { basic_salary: 850_000 });
    const { user, form } = await open(api);
    await raise(user, form);
    expect(await form.findByText(/^الراتب الأساسي: لا يتغير به أي شهر، لأن مبلغًا آخر سُجّل من .+\.$/)).toBeInTheDocument();
    expect(form.queryByText(/^أول شهر يُصرف بالراتب الجديد/)).toBeNull();
    // Another part is paid by the month: each is said by itself.
    await type(user, form, /^بدل سكن/, '2500');
    expect(form.getByText(/^بدل سكن: أول شهر يُصرف بالمبلغ الجديد/)).toBeInTheDocument();
    expect(form.getByText(/^يدخل في مسير .+ هذا: بدل سكن\.$/)).toBeInTheDocument();
  });

  it('housing recorded for later in the month: the raise is paid this month, as said', async () => {
    const api = setup();
    api.other(addDays(api.run.period_start, 9), { housing_allowance: 300_000 });
    const { user, form } = await open(api);
    await raise(user, form);
    expect(await form.findByText(/^أول شهر يُصرف بالراتب الجديد: .+، وهو شهر هذا المسير\.$/)).toBeInTheDocument();
    await user.click(form.getByRole('checkbox', { name: /^أبقِ المسجَّل/ }));
    await save(user, form);
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'إغلاق' }));
    calculate(api.db, api.run);
    expect(api.db.payslips.get(api.run.id)!.find((slip) => slip.employee_id === api.him.id)!.lines.find((line) => line.code === 'BASIC')!.amount).toBe(900_000);
  });

  it('his contracts cannot be read: no month is claimed', async () => {
    const api = setup({ extra: () => [http.get('*/v1/people/employees/:id/contracts', () => refusal(403, 'FORBIDDEN'))] });
    const { user, form } = await open(api);
    await raise(user, form);
    expect(await form.findByText(/^تعذّر تحميل عقوده وآخر يوم عمل له/)).toBeInTheDocument();
    expect(form.queryByText(/^أول شهر يُصرف/)).toBeNull();
  });

  it('nothing of this run changes: said before and after, and his row has no sign', async () => {
    const api = setup();
    api.other(addDays(api.run.period_start, 9), { basic_salary: 850_000 });
    const { user, form } = await open(api);
    await raise(user, form);
    expect(await form.findByText(/^مبالغ مسير .+ هذا لا تتغير بهذا التعديل\.$/)).toBeInTheDocument();
    await user.click(form.getByRole('checkbox', { name: /^أبقِ المسجَّل/ }));
    await save(user, form);
    await gone();
    expect(await screen.findByText(/مبالغ هذا المسير لا تتغير به، لكن يلزم حسابه من جديد\.$/)).toBeInTheDocument();
    expect(document.querySelector(`tr[data-employee="${api.him.id}"] [data-row-note="general"]`)).toBeNull();
  });
});

describe('the server refuses', () => {
  it.each<[string, () => Response, RegExp]>([
    ['busy', () => refusal(409, 'CONFLICT', [{ field: 'run', code: 'PAYROLL_BUSY' }]), /^يعمل شخص آخر على رواتب هذه المنشأة الآن/],
    ['a right that is gone', () => refusal(403, 'FORBIDDEN'), /^لم يُحفظ التعديل\. تعديل الراتب يحتاج صلاحية/],
    ['his own record', () => refusal(409, 'CONFLICT', [{ field: 'employee_id', code: 'OWN_RECORD' }]), /^لا يمكنك تعديل راتبك بنفسك/],
    ['nobody there', () => refusal(404, 'NOT_FOUND'), /^لم نعد نجد هذا الموظف/],
    ['nothing changed', () => refusal(400, 'VALIDATION_FAILED', [{ field: 'salary', code: 'NO_CHANGE' }]), /^لم يتغير أي مبلغ/],
    ['an amount', () => refusal(400, 'VALIDATION_FAILED', [{ field: 'basic_salary', code: 'OUT_OF_RANGE' }]), /^اكتب المبلغ بخانتين/],
    ['the reason', () => refusal(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'LENGTH' }]), /^اكتب السبب من 3 أحرف/],
    ['after the last working day', () => refusal(409, 'CONFLICT', [{ field: 'effective_from', code: 'AFTER_LAST_WORKING_DAY' }]), /^هذا التاريخ بعد آخر يوم عمل له/],
    ['its own failure', () => refusal(500, 'INTERNAL'), /./],
  ])('%s: said in words, and nothing typed is lost', async (_, answer, words) => {
    const api = setup({ extra: () => [http.post(CHANGE, answer)] });
    const { user, form } = await open(api);
    await raise(user, form);
    await save(user, form);
    if (words.source === '.') expect(await form.findByRole('alert')).toBeInTheDocument();
    else expect(await form.findByText(words)).toBeInTheDocument();
    expect(form.getByLabelText(/^الراتب الأساسي/)).toHaveValue('9000');
    expect(form.getByLabelText(/^سبب التعديل/)).toHaveValue('زيادة سنوية');
    await waitFor(() => expect(form.getByRole('button', { name: SAVE })).toBeEnabled());
  });

  it('the month was sent meanwhile: named, and the page shows the run as it is', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await raise(user, form);
    sendRun(api.db, api.run);
    await save(user, form);
    expect(await form.findByText(/^مسير .+ أُرسل للاعتماد ولم يُقفل بعد\. أقفله أو أعده أولًا، أو اختر تاريخًا بعد ذلك الشهر\.$/)).toBeInTheDocument();
    expect(form.getByLabelText(/^الراتب الأساسي/)).toHaveValue('9000');
    expect(await form.findByText(/وما بعده يدخل الراتب الجديد في المسيرات المفتوحة/)).toBeInTheDocument();
  });

  it('somebody else saved first: says what changed, keeps what was typed, and saves over it on the next press', async () => {
    const seen = vi.spyOn(Element.prototype, 'scrollIntoView');
    const api = setup();
    const { user, form } = await open(api);
    await raise(user, form);
    api.other(api.run.period_start, { housing_allowance: 250_000 });
    await save(user, form);
    expect(await form.findByText(/^تغيّر راتبه المسجّل بعد أن فتحت هذه النافذة/)).toBeInTheDocument();
    // It stands under the form: it is brought into sight.
    expect(seen).toHaveBeenCalled();
    expect(form.getAllByRole('listitem').map((line) => plain(line.textContent))).toEqual(['بدل سكن: كان 2,000.00 ر.س وصار 2,500.00 ر.س']);
    expect(form.getAllByRole('listitem')[0]!.querySelectorAll('[data-slot="riyal"]')).toHaveLength(2);
    expect(form.getByLabelText(/^بدل سكن/)).toHaveValue('2,500.00');
    expect(form.getByLabelText(/^الراتب الأساسي/)).toHaveValue('9000');
    await save(user, form);
    await gone();
    expect(salaryOn(api.db, api.him.id, api.run.period_start)).toMatchObject({ basic_salary: 900_000, housing_allowance: 250_000 });
  });

  it('an allowance taken away and given back meanwhile has lost its last day: said (q970-14)', async () => {
    const mine = (db: PayrollDb) => db.components.find((one) => one.employee_id === db.people.employees[0]!.id)!;
    const api = setup({ prepare: (db) => (mine(db).effective_to = addDays(`${shiftMonth(monthOf(todayCivilDate()), 6)}-01`, -1)) });
    const { user, form } = await open(api);
    expect(form.queryByText('بلا تاريخ انتهاء.')).toBeNull();
    await raise(user, form);
    mine(api.db).effective_to = null;
    await save(user, form);
    expect(await form.findByText('بدل مواصلات: صار بلا تاريخ انتهاء')).toBeInTheDocument();
    expect(form.queryByText(/لم يتغير؛ التغيير في تاريخ آخر/)).toBeNull();
    expect(form.getByLabelText(/^بدل مواصلات/)).toHaveAccessibleDescription('بلا تاريخ انتهاء.');
  });

  it('a later change that came meanwhile must be agreed to', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await raise(user, form);
    api.other(api.next, { basic_salary: 950_000 });
    await save(user, form);
    expect(await form.findByText(/^تغيّر المسجَّل من تاريخ لاحق أيضًا/)).toBeInTheDocument();
    expect(form.getByRole('checkbox', { name: /^أبقِ المسجَّل/ })).not.toBeChecked();
  });
});

describe('closing with something typed', () => {
  it('asks first, on Escape, beside the drawer and by its buttons; what was typed stays', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await raise(user, form);
    await user.keyboard('{Escape}');
    const question = within(await screen.findByRole('dialog', { name: 'إغلاق دون حفظ؟' }));
    await user.click(question.getByRole('button', { name: 'متابعة الكتابة' }));
    expect(form.getByLabelText(/^الراتب الأساسي/)).toHaveValue('9000');
    await user.click(form.getByRole('button', { name: 'إغلاق' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'إغلاق دون حفظ؟' })).getByRole('button', { name: 'إغلاق دون حفظ' }));
    await gone();
    expect(api.sent()).toEqual([]);
  });

  it('does not ask when nothing was typed, or an amount was put back', async () => {
    const api = setup();
    const { user, form } = await open(api);
    await type(user, form, /^الراتب الأساسي/, '9000');
    await type(user, form, /^الراتب الأساسي/, '8000');
    await user.tab();
    await user.keyboard('{Escape}');
    await gone();
  });
});

describe('the date while a save is running (B2)', () => {
  /** The answer comes when the test says so. */
  function held(answer: (db: PayrollDb) => Response | undefined) {
    let release = () => {};
    const wait = new Promise<void>((resolve) => (release = resolve));
    let first = true;
    return {
      release: () => release(),
      extra: (db: PayrollDb) => [
        http.post(CHANGE, async () => {
          if (!first) return undefined;
          first = false;
          await wait;
          return answer(db);
        }),
      ],
    };
  }

  it.each<[string, () => Response]>([
    ['lost', () => HttpResponse.error()],
    ['stale', () => refusal(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }])],
  ])('a %s answer: every field is locked, and the next save is of the date in the field', async (what, answer) => {
    const post = held(answer);
    const api = setup({ extra: post.extra });
    const { user, form } = await open(api);
    await raise(user, form);
    // Sent with the Enter key: the focus is in a field that is locked now.
    await user.click(form.getByLabelText(/^سبب التعديل/));
    await user.keyboard('{Enter}');
    for (const box of [/^يبدأ من/, /^الراتب الأساسي/, /^سبب التعديل/]) expect(form.getByLabelText(box)).toBeDisabled();
    post.release();
    await form.findByRole('alert');
    expect(form.getByLabelText(/^يبدأ من/)).toBeEnabled();
    expect(form.getByLabelText(/^يبدأ من/)).toHaveValue(api.run.period_start);
    if (what === 'lost') await waitFor(() => expect(form.getByLabelText(/^سبب التعديل/)).toHaveFocus());
    at(form, api.next);
    await waitFor(() => expect(form.getByRole('button', { name: SAVE })).toBeEnabled());
    await save(user, form);
    await gone();
    expect(api.sent().map(({ effective_from }) => effective_from)).toEqual([api.next]);
  });

  it('"check again" after another date was chosen keeps that date, and the form shows its pay', async () => {
    const post = held(() => HttpResponse.error());
    const api = setup({ extra: post.extra });
    api.other(api.next, { housing_allowance: 300_000 });
    const { user, form } = await open(api);
    await raise(user, form);
    await user.click(form.getByRole('checkbox', { name: /^أبقِ المسجَّل/ }));
    post.release();
    await save(user, form);
    await form.findByRole('button', { name: 'تحقق مرة أخرى' });
    at(form, api.next);
    await waitFor(() => expect(form.getByLabelText(/^بدل سكن/)).toHaveValue('3,000.00'));
    await user.click(form.getByRole('button', { name: 'تحقق مرة أخرى' }));
    await waitFor(() => expect(form.getByRole('button', { name: SAVE })).toBeEnabled());
    expect(form.getByLabelText(/^يبدأ من/)).toHaveValue(api.next);
    expect(form.getByLabelText(/^بدل سكن/)).toHaveValue('3,000.00');
    await save(user, form);
    await gone();
    expect(api.sent().map(({ effective_from, housing_allowance }) => [effective_from, housing_allowance])).toEqual([[api.next, 300_000]]);
  });
});

describe('no answer', () => {
  /** The server gets it, and does it or not; the answer is lost. */
  const losing = (does: boolean) => (db: PayrollDb) => {
    let lost = false;
    return [
      http.post(CHANGE, async ({ request, params }) => {
        if (lost) return undefined;
        lost = true;
        if (does) changeSalary(db, String(params.id), (await request.clone().json()) as SalaryChangeInput);
        return HttpResponse.error();
      }),
    ];
  };

  it('saved after all: found in his pay, and said so', async () => {
    const api = setup({ extra: losing(true) });
    const { user, form } = await open(api);
    await raise(user, form);
    await save(user, form);
    expect(await screen.findByText(/^لم يصل رد على الحفظ، لكن راتبه من .+ هو الآن كما كتبته\.$/)).toBeInTheDocument();
    expect(screen.getByText('أعد حساب كل مسير مفتوح من هذا التاريخ وما بعده.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'إغلاق' }));
    await gone();
    expect(await screen.findByRole('button', { name: 'أعد الحساب' })).toBeInTheDocument();
  });

  it('not seen in his pay: not known, look again, and saving again records it once', async () => {
    const api = setup({ extra: losing(false) });
    const { user, form } = await open(api);
    await raise(user, form);
    await save(user, form);
    expect(await form.findByText(/^لم يصل رد، فلا يُعرف هل حُفظ التعديل\. لا يظهر في راتبه حتى الآن/)).toBeInTheDocument();
    await user.click(form.getByRole('button', { name: 'تحقق مرة أخرى' }));
    await waitFor(() => expect(form.getByRole('button', { name: 'تحقق مرة أخرى' })).toBeEnabled());
    await waitFor(() => expect(form.getByRole('button', { name: 'تحقق مرة أخرى' })).toHaveFocus());
    expect(form.getByLabelText(/^الراتب الأساسي/)).toHaveValue('9000');
    await save(user, form);
    await gone();
    expect(salariesOf(api.db.people).rows.get(salaryOn(api.db, api.him.id, api.run.period_start).contract_id)).toHaveLength(1);
  });

  it('a page of a gateway, also with a request id, is no answer of the server', async () => {
    const api = setup({ extra: () => [http.post(CHANGE, () => new HttpResponse('<html></html>', { status: 502, headers: { 'x-request-id': 'edge-1', 'content-type': 'text/html' } }))] });
    const { user, form } = await open(api);
    await raise(user, form);
    await save(user, form);
    expect(await form.findByText(/^لم يصل رد، فلا يُعرف هل حُفظ التعديل\. لا يظهر في راتبه حتى الآن/)).toBeInTheDocument();
  });

  it('his pay cannot be read either: said, and found on the next look', async () => {
    let dead = false;
    const api = setup({
      extra: (db) => [
        http.post(CHANGE, async ({ request, params }) => {
          changeSalary(db, String(params.id), (await request.clone().json()) as SalaryChangeInput);
          dead = true;
          return HttpResponse.error();
        }),
        http.get(SALARY, () => (dead ? HttpResponse.error() : undefined)),
      ],
    });
    const { user, form } = await open(api);
    await raise(user, form);
    await save(user, form);
    expect(await form.findByText(/وتعذّرت قراءة راتبه للتأكد\.$/)).toBeInTheDocument();
    dead = false;
    await user.click(form.getByRole('button', { name: 'تحقق مرة أخرى' }));
    expect(await screen.findByText(/هو الآن كما كتبته\.$/)).toBeInTheDocument();
  });

  it('pressed again after it was saved: found, not recorded twice', async () => {
    let dead = false;
    const api = setup({
      extra: (db) => [
        http.post(CHANGE, async ({ request, params }) => {
          if (dead) {
            dead = false;
            return undefined;
          }
          changeSalary(db, String(params.id), (await request.clone().json()) as SalaryChangeInput);
          dead = true;
          return HttpResponse.error();
        }),
        http.get(SALARY, () => (dead ? HttpResponse.error() : undefined)),
      ],
    });
    const { user, form } = await open(api);
    await raise(user, form);
    await save(user, form);
    await form.findByText(/وتعذّرت قراءة راتبه للتأكد\.$/);
    await save(user, form);
    expect(await screen.findByText(/هو الآن كما كتبته\.$/)).toBeInTheDocument();
    expect(salariesOf(api.db.people).rows.get(salaryOn(api.db, api.him.id, api.run.period_start).contract_id)).toHaveLength(1);
  });
});

it('in English', async () => {
  const api = setup();
  const { user } = api.show(HR, 'en');
  await user.click((await menuOf(api, user, 'More actions')).getByRole('menuitem', { name: 'Edit salary' }));
  const form = within(await screen.findByRole('dialog', { name: 'Edit salary' }));
  await user.clear(await form.findByLabelText(/^Basic Salary/));
  await user.type(form.getByLabelText(/^Basic Salary/), '9000');
  expect(form.getByLabelText(/^Transportation/)).toHaveValue('500.00');
  expect(form.getByText(/^The first month paid with the new salary is .+, the month of this run\.$/)).toBeInTheDocument();
  await user.click(form.getByRole('button', { name: /^Save/ }));
  expect(await form.findByText('Write the reason for the change.')).toBeInTheDocument();
});
