import { todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { createDisciplineDb, createDisciplineHandlers } from '@/mocks/disciplineHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { holdsOf, leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { holdsApi } from '../holds/holdsApi';
import { PayrollRunPage } from '../PayrollRunPage';
import type { Violation } from '@/modules/discipline/disciplineTypes';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import type { RunEntryInput } from '../payrollTypes';
import { DEFAULT_VIEW, saveView } from '../tableView';
import { trailOf } from './trailModel';
import { violationAmounts } from './violationModel';

// The drawers of the run page (T-0278 S3): a person, one amount, and the forms that add, change and delete it.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const HR_RIGHTS = [...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.disciplineRead];
const HR = grantedPermissions(HR_RIGHTS);

async function setup({ entries = [], extra, prepare, penalties }: { /** The violations of the first one, with their parts of his pay. */ penalties?: (all: Violation[]) => Array<[Violation, number]>; entries?: Array<Partial<RunEntryInput> & { who: number }>; extra?: (db: PayrollDb) => RequestHandler[]; prepare?: (db: PayrollDb, runId: string) => void } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const discipline = createDisciplineDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const paid = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE');
  const penalty = discipline.violations.find((one) => one.deduction_status === 'DEDUCTED')!;
  db.history.sources.set(paid[0]!.id, (penalties?.(discipline.violations) ?? [[penalty, 7_500] as const]).map(([{ id }, amount]) => ({ code: 'DISCIPLINARY_DEDUCTION', record_kind: 'VIOLATION', record_id: id, amount })));
  prepare?.(db, run.id);
  const client = createMockApiClient([...(extra?.(db) ?? []), ...createPeopleHandlers(people), ...createDisciplineHandlers(discipline), ...createPayrollHandlers(db)]);
  for (const { who, ...body } of entries) {
    await payrollApi.addEntry(client, run.id, { employee_id: paid[who]!.id, kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 5_000, reason: 'فاتورة الشهر', ...body });
  }
  calculate(db, run);
  const slip = (who: number) => db.payslips.get(run.id)!.find((one) => one.employee_id === paid[who]!.id)!;
  const row = async (who: number) => {
    await screen.findByRole('table', { name: /رواتب الموظفين/ });
    return within(document.querySelector<HTMLElement>(`tr[data-employee="${paid[who]!.id}"]`)!);
  };
  return {
    db,
    run,
    client,
    paid,
    slip,
    row,
    name: (who: number) => paid[who]!.full_name_ar,
    show: (permissions = HR, locale: 'ar' | 'en' = 'ar') =>
      renderScreen(
        <ThemeScopeProvider value="payroll">
          <PayrollRunPage runId={run.id} />
        </ThemeScopeProvider>,
        { client, permissions, locale },
      ),
  };
}

const HOW = 'اكتب مبلغًا أكبر من صفر بخانتين عشريتين كحد أقصى، مثل 1,250.50 أو 12.50.';
/** What is typed, and the halalas it means; null = refused (S3 review, B1). */
const TYPED: Array<[string, number | null]> = [
  ['12,50', null],
  ['1,250', 125_000],
  ['1,2500', null],
  ['12,500.50', 1_250_050],
  [',50', null],
  ['١٢٫٥٠', 1_250],
  ['١٬٢٥٠', 125_000],
];
/** Types each of them, and checks what the form says before anything is saved. */
async function typeEach(user: { clear: (at: Element) => Promise<void>; type: (at: Element, text: string) => Promise<void>; click: (at: Element) => Promise<void> }, form: ReturnType<typeof within>, save: string) {
  const amount = form.getByLabelText(/^المبلغ/);
  for (const [typed, halalas] of TYPED) {
    await user.clear(amount);
    await user.type(amount, typed);
    const understood = form.queryByText(/^المبلغ الذي سيُحفظ/);
    if (halalas === null) {
      expect(understood).toBeNull();
      await user.click(form.getByRole('button', { name: save }));
      expect(await form.findByText(HOW)).toBeInTheDocument();
    } else if (typed === formatSar(halalas)) expect(understood).toBeNull();
    else expect(understood).toHaveTextContent(`المبلغ الذي سيُحفظ: ${formatSar(halalas)} ر.س`);
  }
}

const old = () => saveView('member-1', { ...DEFAULT_VIEW, design: 'old' });
const drawer = async (name: string | RegExp) => within(await screen.findByRole('dialog', { name }));
const openMenu = async (user: Awaited<ReturnType<typeof setup>>['show'] extends (...args: never[]) => { user: infer U } ? U : never, row: ReturnType<typeof within>) => {
  await user.click(row.getByRole('button', { name: 'إجراءات أخرى' }));
  return within(await screen.findByRole('menu'));
};
/** The lines of "who added and changed", as they are read. */
const trail = (panel: ReturnType<typeof within>) => panel.queryAllByRole('listitem').map((line: HTMLElement) => line.textContent!.replace(/[\u2066\u2069]/g, ''));

beforeEach(() => {
  window.history.replaceState(null, '', '/payroll/runs/x');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the menu of a row', () => {
  it('his details and his file; the details give the focus back to the menu', async () => {
    const api = await setup();
    const { user } = api.show();
    // A screen reader tells the menus of the rows apart by the name.
    expect((await api.row(0)).getByRole('button', { name: 'إجراءات أخرى' })).toHaveAccessibleDescription(`${api.name(0)} ${api.paid[0]!.employee_code}`);
    const menu = await openMenu(user, await api.row(0));
    expect(menu.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['تفاصيل', 'عرض ملف الموظف', 'إيقاف الراتب']);
    await user.click(menu.getByRole('menuitem', { name: 'تفاصيل' }));
    const panel = await drawer(api.name(0));
    await user.click(panel.getByRole('button', { name: 'إغلاق' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect((await api.row(0)).getByRole('button', { name: 'إجراءات أخرى' })).toHaveFocus();
  });

  it('without the right to the employees there is no way to the file', async () => {
    const api = await setup();
    const { user } = api.show(grantedPermissions([PERMISSION.payrollRunRead]));
    const menu = await openMenu(user, await api.row(0));
    expect(menu.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['تفاصيل']);
    await user.click(menu.getByRole('menuitem', { name: 'تفاصيل' }));
    expect(within(await screen.findByRole('dialog')).queryByRole('link', { name: 'عرض ملف الموظف' })).toBeNull();
  });
});

describe('stopping a salary (T-0278 S3)', () => {
  const chosen = async (api: Awaited<ReturnType<typeof setup>>, user: ReturnType<typeof api.show>['user'], name: string) =>
    user.click((await openMenu(user, await api.row(1))).getByRole('menuitem', { name }));
  const order = (api: Awaited<ReturnType<typeof setup>>) =>
    holdsApi.hold(api.client, api.paid[1]!.id, { from_month: api.run.month, reason_code: 'COURT_ORDER', document_reference: 'TEST-1', debt_kind: 'OTHER', share_bp: 1_000, month_amount: null, reason: 'أمر محكمة التنفيذ' });
  /** The form stands where his holds were read. */
  const form = async (name: string, button: string) => {
    await screen.findByRole('button', { name: button });
    return within(screen.getByRole('dialog', { name }));
  };
  const bar = () => screen.findByRole('button', { name: 'أعد الحساب' });

  it('asks for the court document, from the month of the run; then the run waits for its calculation', async () => {
    const api = await setup();
    const { user } = api.show();
    await chosen(api, user, 'إيقاف الراتب');
    const hold = await form(`حجز قضائي على راتب ${api.name(1)}`, 'احجز الراتب');
    expect(hold.getByLabelText(/^أول شهر يُحجز/)).toHaveValue(api.run.month);
    // Nothing is held without the document.
    await user.click(hold.getByRole('button', { name: 'احجز الراتب' }));
    expect(hold.getByRole('textbox', { name: /^رقم المستند القضائي/ })).toBeInvalid();
    expect(holdsOf(api.db).holds).toEqual([]);
    await user.type(hold.getByRole('textbox', { name: /^رقم المستند القضائي/ }), 'TEST-1');
    await user.click(hold.getByRole('radio', { name: /^دين آخر/ }));
    await user.type(hold.getByRole('textbox', { name: /^النسبة من الأجر/ }), '10');
    await user.type(hold.getByRole('textbox', { name: /^السبب/ }), 'أمر محكمة التنفيذ');
    await user.click(hold.getByRole('button', { name: 'احجز الراتب' }));
    expect(await screen.findByText('سُجّل الحجز على الراتب. أعد احتساب المسيرات المفتوحة.')).toBeInTheDocument();
    expect(holdsOf(api.db).holds).toHaveLength(1);
    await user.click(await bar());
    // Calculated: his row offers the way back.
    await waitFor(async () => expect(api.slip(1).lines.some(({ code }) => code === 'SALARY_HELD')).toBe(true));
    await waitFor(async () => {
      const menu = await openMenu(user, await api.row(1));
      const names = menu.getAllByRole('menuitem').map((item) => item.textContent);
      await user.keyboard('{Escape}');
      expect(names).toContain('إعادة صرف الراتب');
    });
  });

  it('paid again: the form that ends the hold, and the focus returns to his row', async () => {
    const api = await setup();
    await order(api);
    calculate(api.db, api.run);
    const { user } = api.show();
    await chosen(api, user, 'إعادة صرف الراتب');
    const release = await drawer('إنهاء الحجز على الراتب');
    await user.click(release.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect((await api.row(1)).getByRole('button', { name: 'إجراءات أخرى' })).toHaveFocus();

    await chosen(api, user, 'إعادة صرف الراتب');
    const again = await drawer('إنهاء الحجز على الراتب');
    await user.type(again.getByRole('textbox', { name: /^السبب|^سبب/ }), 'انتهى أمر المحكمة');
    await waitFor(() => expect(again.getByRole('button', { name: 'أوقف الحجز' })).toBeEnabled());
    await user.click(again.getByRole('button', { name: 'أوقف الحجز' }));
    await user.click((await drawer('إنهاء الحجز على الراتب')).getByRole('button', { name: 'إغلاق' }));
    expect(await screen.findByText(/^انتهى الحجز\. ما حجزته/)).toBeInTheDocument();
    expect(await bar()).toBeInTheDocument();
  });

  it('paid again from the list of those left out: the list closes, and the page says it', async () => {
    const api = await setup();
    await order(api);
    calculate(api.db, api.run);
    leaveOut(api.db, api.run.id, api.paid[1]!.id, 'SALARY_HELD');
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: /^الموظفون المستبعدون/ }));
    const list = await drawer('الموظفون المستبعدون');
    await user.click(await list.findByRole('button', { name: `إعادة (${api.name(1)})` }));
    const release = await drawer('إنهاء الحجز على الراتب');
    await user.type(release.getByRole('textbox', { name: /^السبب|^سبب/ }), 'انتهى أمر المحكمة');
    await waitFor(() => expect(release.getByRole('button', { name: 'أوقف الحجز' })).toBeEnabled());
    await user.click(release.getByRole('button', { name: 'أوقف الحجز' }));
    await user.click((await drawer('إنهاء الحجز على الراتب')).getByRole('button', { name: 'إغلاق' }));
    expect(await screen.findByText(/^انتهى الحجز\. ما حجزته/)).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('held since the calculation: no second form, and the way to end the one there is', async () => {
    const api = await setup();
    await order(api);
    const { user } = api.show();
    await chosen(api, user, 'إيقاف الراتب');
    const said = await form(`حجز قضائي على راتب ${api.name(1)}`, 'إنهاء الحجز');
    expect(await said.findByText(/^راتب هذا الموظف محجوز من قبل/)).toBeInTheDocument();
    await user.click(said.getByRole('button', { name: 'إنهاء الحجز' }));
    expect(await screen.findByRole('dialog', { name: 'إنهاء الحجز على الراتب' })).toBeInTheDocument();
  });

  it('ended since the calculation: the run only has to be calculated again', async () => {
    const api = await setup();
    await order(api);
    calculate(api.db, api.run);
    const { user } = api.show();
    await api.row(1);
    holdsOf(api.db).holds.length = 0;
    await chosen(api, user, 'إعادة صرف الراتب');
    const said = await drawer(`إعادة صرف راتب ${api.name(1)}`);
    expect(await said.findByText(/^لا يوجد حجز مفتوح على راتبه الآن/)).toBeInTheDocument();
    expect(said.queryByRole('button', { name: 'إنهاء الحجز' })).toBeNull();
  });

  it('his holds cannot be read: said, and read again', async () => {
    let fails = true;
    const api = await setup({ extra: () => [http.get('*/v1/payroll/employees/:id/salary-holds', () => (fails ? HttpResponse.json({}, { status: 500 }) : undefined))] });
    const { user } = api.show();
    await chosen(api, user, 'إيقاف الراتب');
    const said = await drawer(`حجز قضائي على راتب ${api.name(1)}`);
    const retry = await said.findByRole('button', { name: /مرة أخرى|إعادة المحاولة/ });
    fails = false;
    await user.click(retry);
    expect(await screen.findByRole('textbox', { name: /^رقم المستند القضائي/ })).toBeInTheDocument();
  });

  it.each([
    ['after sending', HR, 'new'],
    ['for a reader', grantedPermissions(READ), 'new'],
    ['for who changes amounts only', grantedPermissions([...READ, PERMISSION.payrollRunEditAmounts]), 'new'],
    ['in the old view', HR, 'old'],
  ] as const)('is not offered %s', async (when, rights, look) => {
    if (look === 'old') old();
    const api = await setup();
    if (when === 'after sending') sendRun(api.db, api.run);
    const { user } = api.show(rights);
    const menu = await openMenu(user, await api.row(1));
    expect(menu.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['تفاصيل', 'عرض ملف الموظف']);
    expect(menu.queryByRole('separator')).toBeNull();
  });
});

describe('one person', () => {
  it('the new look: his pay opens to its three parts, and his data with his numbers masked', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: api.name(0) }));
    const panel = await drawer(api.name(0));
    const total = panel.getByRole('button', { name: /^إجمالي الدفع/ });
    expect(total).toHaveTextContent(formatSar(api.slip(0).net_amount));
    expect(total).toHaveAttribute('aria-expanded', 'false');
    await user.click(total);
    expect(total).toHaveAttribute('aria-expanded', 'true');
    const parts = panel.getByText('الأجور والبدلات').closest('dl')!;
    expect([...parts.querySelectorAll('dt')].map((one) => one.textContent)).toEqual(['الأجور والبدلات', 'الإضافات', 'الخصومات']);
    expect(parts).toHaveTextContent(formatSar(api.slip(0).deduction_amount));

    const data = panel.getByRole('region', { name: 'بيانات الموظف' });
    expect([...data.querySelectorAll('dt')].map((one) => one.textContent)).toEqual(['المسمى الوظيفي', 'تاريخ الانضمام', 'الرقم الوظيفي', 'الجنسية', 'القسم', 'الموقع', 'وحدة العمل', 'نوع الوظيفة', 'رقم الهوية أو الإقامة', 'البنك', 'الحساب البنكي', 'طريقة الدفع']);
    expect(data).toHaveTextContent('دوام كامل');
    expect(panel.getByRole('link', { name: 'عرض ملف الموظف' })).toHaveAttribute('href', `/people/employees/${api.paid[0]!.id}?tab=pay`);
  });

  it('the old look: four figures and three lists; an item opens over them, and "back" returns', async () => {
    old();
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: api.name(0) }));
    const panel = await drawer(api.name(0));
    expect([...screen.getByRole('dialog').querySelectorAll('[data-figure]')].map((one) => one.getAttribute('data-figure'))).toEqual(['net', 'pay', 'additions', 'deductions']);
    expect(panel.getByRole('region', { name: 'الإضافات' })).toHaveTextContent('لا يوجد');
    const deductions = within(panel.getByRole('region', { name: 'المستقطعات' }));
    const phone = deductions.getByRole('button', { name: /^فاتورة هاتف/ });
    await user.click(phone);
    const amount = await drawer('فاتورة هاتف');
    await user.click(amount.getByRole('button', { name: 'عودة' }));
    await waitFor(() => expect(phone).toHaveFocus());
    // His salary leads to its source, and nothing of it is changed here.
    await user.click(within(panel.getByRole('region', { name: 'الأجور والبدلات' })).getByRole('button', { name: /^الراتب الأساسي/ }));
    const basic = await drawer('الراتب الأساسي');
    expect(basic.getByText('من العقد')).toBeInTheDocument();
    expect(basic.queryByRole('button', { name: /^(تعديل|حذف)/ })).toBeNull();
    expect(basic.getByRole('link', { name: 'راتب الموظف في ملفه' })).toBeInTheDocument();
    expect(await basic.findByText('لا يوجد سجل لهذا المبلغ في هذا المسير.')).toBeInTheDocument();
  });

  it('somebody left out: why, nothing paid, and no way to add', async () => {
    const api = await setup({ prepare: (db, runId) => leaveOut(db, runId, db.people.employees[0]!.id, 'CONTRACT_ENDED') });
    const { user } = api.show();
    const row = await api.row(0);
    expect(row.queryAllByRole('button', { name: /^أضف:/ })).toEqual([]);
    expect((await api.row(1)).getAllByRole('button', { name: /^أضف:/ }).length).toBeGreaterThan(0);
    await user.click(row.getByRole('button', { name: api.name(0) }));
    const panel = await drawer(api.name(0));
    expect(panel.getByText(/هذا الموظف مستبعد من المسير/)).toBeInTheDocument();
    expect(panel.getByRole('button', { name: /^إجمالي الدفع/ })).toHaveTextContent('0.00');
    expect(panel.queryAllByRole('button', { name: /^أضف:/, hidden: true })).toEqual([]);
  });
});

describe('one amount', () => {
  it('entered by hand: its total, source and history, and the same item of the next people', async () => {
    const api = await setup({ entries: [{ who: 0 }, { who: 2, amount: 9_000, reason: 'فاتورتان' }] });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    const panel = await drawer('فاتورة هاتف');
    expect(panel.getByText('إجمالي فاتورة هاتف').parentElement).toHaveTextContent('-50.00');
    expect(panel.getByText('أُدخل يدويًا في المسير')).toBeInTheDocument();
    await waitFor(() => expect(trail(panel)).toEqual([expect.stringMatching(/أُضيف بمبلغ 50\.00: فاتورة الشهر$/)]));
    expect(panel.getByRole('button', { name: 'الموظف السابق' })).toHaveAttribute('aria-disabled', 'true');
    await user.click(panel.getByRole('button', { name: 'الموظف التالي' }));
    // Everybody in the order of the table, also who has nothing of it.
    expect(panel.getByText(api.name(1))).toBeInTheDocument();
    expect(panel.getByText('لا شيء من هذا البند في راتبه لهذا الشهر.')).toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: 'الموظف التالي' }));
    expect(panel.getByText(api.name(2))).toBeInTheDocument();
    await waitFor(() => expect(trail(panel)).toEqual([expect.stringMatching(/أُضيف بمبلغ 90\.00: فاتورتان$/)]));
  });

  it('a change needs an amount and a reason, and comes back to the drawer with one line more', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    const panel = await drawer('فاتورة هاتف');
    await user.click(panel.getByRole('button', { name: 'تعديل' }));
    const form = await drawer('تعديل: فاتورة هاتف');
    const amount = form.getByLabelText(/^المبلغ/);
    expect(amount).toHaveValue('50.00');
    // A reason alone would be lost: there is nothing to save yet, and that is said (q966-6).
    const save = form.getByRole('button', { name: 'احفظ التعديل' });
    expect(save).toBeDisabled();
    const why = form.getByLabelText(/^سبب التعديل/);
    expect(why).toHaveAccessibleDescription(/لا تكتب تفاصيل صحية أو شخصية حساسة/);
    await user.type(why, 'سبب بلا تعديل');
    expect(form.getByText('لم يتغيّر شيء غير السبب، فلا يوجد ما يُحفظ.')).toBeInTheDocument();
    expect(save).toBeDisabled();
    await user.clear(why);
    await user.clear(amount);
    await user.type(amount, '0');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    expect(form.getByText(HOW)).toBeInTheDocument();
    expect(form.getByText('اكتب سبب التعديل.')).toBeInTheDocument();
    await waitFor(() => expect(amount).toHaveFocus());
    await user.clear(amount);
    await user.type(amount, '80');
    await user.type(form.getByLabelText(/^سبب التعديل/), 'لا');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    expect(await form.findByText('اكتب السبب من 3 أحرف إلى 300 حرف.')).toBeInTheDocument();
    expect(api.db.entries[0]!.amount).toBe(5_000);
    await user.type(form.getByLabelText(/^سبب التعديل/), ' تطابق الفاتورة');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'تعديل: فاتورة هاتف' })).toBeNull());
    await waitFor(() =>
      expect(trail(panel)).toEqual([expect.stringMatching(/تغيّر من 50\.00 إلى 80\.00: لا تطابق الفاتورة$/), expect.stringMatching(/أُضيف بمبلغ 50\.00/)]),
    );
    // The calculated figure stays what it is, and says so.
    expect(panel.getByText('إجمالي فاتورة هاتف').parentElement).toHaveTextContent('-50.00');
    expect(panel.getByText(/تغيّر ما أُدخل بعد آخر حساب/)).toBeInTheDocument();
  });

  it('closing a form asks before typed values are dropped, and only then (q978-1)', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    const panel = await drawer('فاتورة هاتف');
    await user.click(panel.getByRole('button', { name: 'تعديل' }));
    await drawer('تعديل: فاتورة هاتف');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'تعديل: فاتورة هاتف' })).toBeNull());
    await user.click(panel.getByRole('button', { name: 'تعديل' }));
    const form = await drawer('تعديل: فاتورة هاتف');
    await user.type(form.getByLabelText(/^سبب التعديل/), 'سبب');
    await user.keyboard('{Escape}');
    const question = within(await screen.findByRole('dialog', { name: 'إغلاق دون حفظ؟' }));
    await user.click(question.getByRole('button', { name: 'متابعة الكتابة' }));
    expect(form.getByLabelText(/^سبب التعديل/)).toHaveValue('سبب');
    await user.keyboard('{Escape}');
    await user.click(within(await screen.findByRole('dialog', { name: 'إغلاق دون حفظ؟' })).getByRole('button', { name: 'إغلاق دون حفظ' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'تعديل: فاتورة هاتف' })).toBeNull());
    expect(await drawer('فاتورة هاتف')).toBeTruthy();
  });

  it('the edit form reads a comma only between thousands, and says what it understood', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    await user.click((await drawer('فاتورة هاتف')).getByRole('button', { name: 'تعديل' }));
    const form = await drawer('تعديل: فاتورة هاتف');
    expect(form.queryByText(/^المبلغ الذي سيُحفظ/)).toBeNull();
    await user.type(form.getByLabelText(/^سبب التعديل/), 'قراءة المبلغ');
    await typeEach(user, form, 'احفظ التعديل');
    expect(api.db.entries[0]!.amount).toBe(5_000);
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    await waitFor(() => expect(api.db.entries[0]!.amount).toBe(125_000));
  });

  it('a change sends the amount alone: the note somebody else wrote meanwhile stays (q967-1)', async () => {
    const sent: unknown[] = [];
    const api = await setup({
      entries: [{ who: 0, note: 'ملاحظة أولى' }],
      extra: () => [http.patch('*/v1/payroll/runs/:runId/entries/:id', async ({ request }) => void sent.push(await request.clone().json()))],
    });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    await user.click((await drawer('فاتورة هاتف')).getByRole('button', { name: 'تعديل' }));
    const form = await drawer('تعديل: فاتورة هاتف');
    Object.assign(api.db.entries[0]!, { note: 'ملاحظة شخص آخر', version: (api.db.entries[0]!.version ?? 0) + 1 });
    await user.clear(form.getByLabelText(/^المبلغ/));
    await user.type(form.getByLabelText(/^المبلغ/), '80');
    await user.type(form.getByLabelText(/^سبب التعديل/), 'فاتورة أصح');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    // Refused once, as somebody changed it; the second press is on what he sees now.
    expect(await form.findByText(/ملاحظة شخص آخر/)).toBeInTheDocument();
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    await waitFor(() => expect(api.db.entries[0]).toMatchObject({ amount: 8_000, note: 'ملاحظة شخص آخر' }));
    expect(sent).toHaveLength(2);
    for (const body of sent) expect(Object.keys(body as object).sort()).toEqual(['amount', 'expected_version', 'reason']);
  });

  it('a court hold says where it comes from, with the way to his pay (q967-2)', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    api.slip(0).lines.push({ code: 'SALARY_HELD', kind: 'DEDUCTION', amount: 40_000, quantity: null, unit: null, rate_bp: null });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^400\.00 .*\(حجز بأمر قضائي، / }));
    const panel = await drawer('حجز بأمر قضائي');
    expect(panel.getByText('من حجز الراتب بأمر قضائي')).toBeInTheDocument();
    expect(panel.getByRole('link', { name: 'راتب الموظف في ملفه' })).toHaveAttribute('href', `/people/employees/${api.paid[0]!.id}?tab=pay`);
    expect(panel.queryByRole('button', { name: /^(تعديل|حذف)/ })).toBeNull();
  });

  it('entries that cannot be read: why nothing can be changed here, and a way to read them again (q967-3)', async () => {
    let broken = true;
    const api = await setup({
      entries: [{ who: 0 }],
      extra: () => [http.get('*/v1/payroll/runs/:runId/entries', () => (broken ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))],
    });
    const first = api.show();
    const open = async (user: typeof first.user) => {
      await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
      return drawer('فاتورة هاتف');
    };
    const panel = await open(first.user);
    expect(await panel.findByText(/فلا يمكن تعديل المبلغ أو حذفه الآن/)).toBeInTheDocument();
    expect(panel.queryByRole('button', { name: /^(تعديل|حذف)/ })).toBeNull();
    broken = false;
    await first.user.click(panel.getByRole('button', { name: /مرة أخرى|المحاولة/ }));
    expect(await panel.findByRole('button', { name: 'تعديل' })).toBeInTheDocument();
    expect(panel.queryByText(/فلا يمكن تعديل المبلغ أو حذفه الآن/)).toBeNull();
    first.unmount();
    // A reader never could change it: nothing is said to him.
    broken = true;
    const reader = api.show(grantedPermissions(READ));
    expect((await open(reader.user)).queryByText(/فلا يمكن تعديل/)).toBeNull();
  });

  it('the first Escape closes the drawer, also while a message is on the screen (q967-6)', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    const message = () => document.querySelector('[data-run-toast]');
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    await user.click((await drawer('فاتورة هاتف')).getByRole('button', { name: 'تعديل' }));
    const form = await drawer('تعديل: فاتورة هاتف');
    await user.clear(form.getByLabelText(/^المبلغ/));
    await user.type(form.getByLabelText(/^المبلغ/), '80');
    await user.type(form.getByLabelText(/^سبب التعديل/), 'فاتورة أصح');
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    await waitFor(() => expect(message()).not.toBeNull());
    await waitFor(() => expect(screen.getAllByRole('dialog')).toHaveLength(1));
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(message()).toBeNull();
  });

  it('deleting asks why; the drawer stays with the history and without the buttons', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    const panel = await drawer('فاتورة هاتف');
    await user.click(panel.getByRole('button', { name: 'حذف' }));
    const confirm = await drawer(/^حذف «فاتورة هاتف»/);
    await user.click(confirm.getByRole('button', { name: 'حذف' }));
    expect(confirm.getByText('اكتب سبب الحذف.')).toBeInTheDocument();
    expect(api.db.entries).toHaveLength(1);
    await user.type(confirm.getByLabelText(/^سبب الحذف/), 'أُدخلت مرتين');
    await user.click(confirm.getByRole('button', { name: 'حذف' }));
    await waitFor(() => expect(trail(panel)).toEqual([expect.stringMatching(/حُذف مبلغ 50\.00: أُدخلت مرتين$/), expect.stringMatching(/أُضيف بمبلغ 50\.00/)]));
    expect(panel.queryByRole('button', { name: /^(تعديل|حذف)/ })).toBeNull();
    expect(screen.getByRole('dialog', { name: 'فاتورة هاتف' })).toContainElement(document.activeElement as HTMLElement);
  });

  it.each([
    ['a change', 'تعديل', 'احفظ التعديل', 'لم يُحفظ تعديل', 'amount'],
    ['a deletion', 'حذف', 'حذف', 'لم يُحذف', 'amount'],
    // From his details (q977-1).
    ['a change in his details', 'تعديل', 'احفظ التعديل', 'لم يُحفظ تعديل', 'details'],
  ])('%s refused while he left the run: the drawer closes, and the page says what was not saved (q974-13)', async (_case, open, save, title, from) => {
    const refuse = (db: PayrollDb) => {
      const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
      run.status = 'LOCKED';
      run.calculated_at = '2031-01-01T00:00:00Z';
      db.payslips.set(run.id, db.payslips.get(run.id)!.filter((one) => !one.lines.some(({ code }) => code === 'PHONE_BILL')));
      return HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'status', code: 'RUN_NOT_OPEN' }] } }, { status: 409 });
    };
    const api = await setup({ entries: [{ who: 1 }], extra: (db) => [http.patch('*/v1/payroll/runs/:id/entries/:entry', () => refuse(db)), http.delete('*/v1/payroll/runs/:id/entries/:entry', () => refuse(db))] });
    if (from === 'details') old();
    const { user } = api.show();
    if (from === 'amount') await user.click((await api.row(1)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    else await user.click((await openMenu(user, await api.row(1))).getByRole('menuitem', { name: 'تفاصيل' }));
    const panel = within(await screen.findByRole('dialog'));
    await user.click(panel.getByRole('button', { name: from === 'amount' ? open : /^تعديل/ }));
    const form = within(screen.getAllByRole('dialog').at(-1)!);
    if (open === 'تعديل') {
      await user.clear(form.getByLabelText(/^المبلغ/));
      await user.type(form.getByLabelText(/^المبلغ/), '70');
    }
    await user.type(form.getByLabelText(/^سبب|^السبب/), 'خطأ في الإدخال');
    await user.click(form.getByRole('button', { name: save }));
    const message = await waitFor(() => (expect(document.querySelector('[data-unread]')).not.toBeNull(), document.querySelector<HTMLElement>('[data-unread]')!));
    expect(message).toHaveTextContent(title);
    expect(message).toHaveTextContent(api.name(1));
    expect(message).toHaveTextContent('تغيّرت حالة المسير');
    expect(message).toHaveTextContent('راجع بنود المسير كما هي الآن');
    expect(screen.queryByRole('dialog')).toBeNull();
    await user.click(within(message).getByRole('button', { name: 'قرأتها' }));
    expect(document.querySelector('[data-unread]')).toBeNull();
  });

  it('a penalty is not changed here: it opens its violation, for who may read it', async () => {
    const api = await setup();
    const first = api.show();
    const open = async (user: typeof first.user) => {
      await user.click((await api.row(0)).getByRole('button', { name: /^75\.00 .*\(.*، / }));
      return within(await screen.findByRole('dialog'));
    };
    const panel = await open(first.user);
    expect(panel.getByText('لائحة الجزاءات')).toBeInTheDocument();
    // One alone is the amount above it: no heading, and no second box for where it comes from.
    expect(panel.queryByRole('heading', { name: /^تفاصيل المبلغ/ })).toBeNull();
    expect(panel.queryByText('المصدر')).toBeNull();
    expect(panel.queryByRole('button', { name: /^(تعديل|حذف)/ })).toBeNull();
    await waitFor(() => expect(trail(panel)).toEqual([expect.stringMatching(/^النظام.*حُسب بمبلغ 75\.00$/)]));
    await first.user.click(panel.getByRole('button', { name: 'تفاصيل المخالفة' }));
    const record = await drawer('تفاصيل المخالفة');
    expect(await record.findByText('الغياب يومًا دون عذر')).toBeInTheDocument();
    expect([...screen.getByRole('dialog', { name: 'تفاصيل المخالفة' }).querySelectorAll('dt')].map((one) => one.textContent)).toEqual(['المخالفة', 'التاريخ', 'الجزاء', 'أجر اليوم', 'مبلغ الجزاء', 'خُصم حتى الآن', 'الحالة']);
    await first.user.click(record.getByRole('button', { name: 'عودة' }));
    await waitFor(() => expect(panel.getByRole('button', { name: 'تفاصيل المخالفة' })).toHaveFocus());
    first.unmount();

    const other = api.show(grantedPermissions(READ));
    const seen = await open(other.user);
    expect(seen.queryByRole('button', { name: 'تفاصيل المخالفة' })).toBeNull();
    expect(seen.getByRole('region', { name: /^تفاصيل المبلغ 1: / })).toHaveTextContent('75.00');
    expect(seen.queryByText('أجر اليوم')).toBeNull();
  });

  it('a penalty given back in full says what was taken before (q1196-1)', () => {
    const violation = { penalty: { kind: 'DEDUCTION', deduction_bp: 5_000, suspension_days: null }, daily_wage: 20_000, deduction_amount: 10_000, effective_amount: 10_000, deducted_amount: 10_000 } as const;
    expect(violationAmounts(violation, 10_000, true).at(-1)).toEqual({ key: 'deducted', halalas: 10_000 });
    // Taken whole in this run: the amount above says it.
    expect(violationAmounts(violation, 10_000).map(({ key }) => key)).toEqual(['dailyWage', 'amount']);
    // A record that does not know what was taken claims nothing.
    expect(violationAmounts({ ...violation, deducted_amount: 0 }, 10_000, true).map(({ key }) => key)).toEqual(['dailyWage', 'amount']);
  });

  it('the card and the record of a penalty given back in full show what was taken (q1196-1)', async () => {
    const api = await setup({
      penalties: (all) => {
        const one = all.find(({ penalty }) => penalty.kind === 'DEDUCTION')!;
        return [[Object.assign(one, { deduction_amount: 10_000, effective_amount: 10_000, deducted_amount: 10_000 }), 10_000]];
      },
      prepare: (db) => db.history.sources.forEach((sources) => sources.forEach((source) => Object.assign(source, { code: 'DISCIPLINARY_REFUND' }))),
    });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^100\.00 .*استرداد مبلغ جزاء/ }));
    const panel = within(await screen.findByRole('dialog'));
    expect((await panel.findByText('خُصم حتى الآن')).parentElement).toHaveTextContent('100.00');
    await user.click(panel.getByRole('button', { name: 'تفاصيل المخالفة' }));
    expect((await (await drawer('تفاصيل المخالفة')).findByText('خُصم حتى الآن')).parentElement).toHaveTextContent('100.00');
  });

  it('two violations in one amount: a card for each, with its amount and how it was worked out', async () => {
    const api = await setup({
      penalties: (all) => {
        const [spread, amended] = all.filter((one) => one.penalty.kind === 'DEDUCTION');
        // Three days of 166.67 that were counted before rounding; a part of them was taken by an earlier run.
        Object.assign(spread!, { penalty: { kind: 'DEDUCTION', deduction_bp: 30_000, suspension_days: null }, daily_wage: 16_667, deduction_amount: 50_000, effective_amount: 50_000, deducted_amount: 20_000 });
        Object.assign(amended!, { penalty: { kind: 'DEDUCTION', deduction_bp: 5_000, suspension_days: null }, daily_wage: 20_000, deduction_amount: 10_000, effective_amount: 4_000, deducted_amount: 0 });
        return [[spread!, 30_000], [amended!, 4_000]];
      },
    });
    const first = api.show();
    await first.user.click((await api.row(0)).getByRole('button', { name: /^340\.00 .*\(.*، / }));
    const card = async (n: number) => within(await screen.findByRole('region', { name: new RegExp(`^تفاصيل المبلغ ${n}: `) }));
    const facts = (one: Awaited<ReturnType<typeof card>>) => one.getAllByRole('term').map((term) => [term.textContent, term.nextElementSibling!.textContent!.replace(/[^\d.]/g, '').replace(/\.$/, '')]);
    await waitFor(async () =>
      expect(facts(await card(1))).toEqual([['المبلغ', '300.00'], ['الجزاء', expect.stringContaining('3')], ['أجر اليوم', '166.67'], ['مبلغ الجزاء', '500.00'], ['خُصم حتى الآن', '200.00'], ['محسوب على', '']]),
    );
    expect((await card(1)).getByRole('heading', { name: /^تفاصيل المبلغ 1: / })).toBeInTheDocument();
    expect((await card(1)).getByText(/مقسومًا على 30.*معروض هنا مقرّبًا/)).toBeInTheDocument();
    await waitFor(async () => expect(facts(await card(2))).toEqual([['المبلغ', '40.00'], ['الجزاء', expect.stringContaining('50')], ['أجر اليوم', '200.00'], ['مبلغ الجزاء', '100.00'], ['المبلغ بعد الاعتراض', '40.00'], ['محسوب على', '']]));
    expect((await card(2)).queryByText(/مقرّبًا/)).toBeNull();
    await first.user.click((await card(2)).getByRole('button', { name: 'تفاصيل المخالفة (2)' }));
    expect(await (await drawer('تفاصيل المخالفة')).findByText('المبلغ بعد الاعتراض')).toBeInTheDocument();
  });

  it('done by a user without an employee record, without a reason or a place; a payslip without its records', async () => {
    const values = { code: 'PHONE_BILL', name_ar: null, name_en: null, amount: 5_000, overtime_minutes: null, days: null, consent_on: null };
    const event = { at: '2026-12-01T08:00:00Z', action: 'ADDED', actor_kind: 'USER', by: null, source: null, before: null, after: values, note_changed: false, reason: null };
    let events: unknown[] = [event];
    const api = await setup({
      entries: [{ who: 0 }],
      extra: () => [http.get('*/entry-history', ({ request }) => HttpResponse.json({ run_id: 'r', employee_id: request.url, entries: [{ entry_id: 'a', kind: 'DEDUCTION', deleted: false, events }] }))],
    });
    const first = api.show();
    await first.user.click((await api.row(0)).getByRole('button', { name: /^50\.00.*هاتف/ }));
    await waitFor(() => expect(trail(within(screen.getByRole('dialog')))).toHaveLength(1));
    expect(trail(within(screen.getByRole('dialog')))[0]).toMatch(/^مستخدم بلا ملف موظف.*أُضيف بمبلغ 50\.00$/);
    first.unmount();
    // An entry from before the history was kept: that is said, and never "not changed".
    events = [];
    const second = api.show();
    await second.user.click((await api.row(0)).getByRole('button', { name: /^50\.00.*هاتف/ }));
    expect(await screen.findByText('لا يوجد سجل لهذا المبلغ في هذا المسير.')).toBeInTheDocument();
  });

  it('a history that cannot be read is said, and can be read again', async () => {
    let broken = true;
    const api = await setup({
      entries: [{ who: 0 }],
      extra: () => [http.get('*/v1/payroll/runs/:runId/employees/:id/entry-history', () => (broken ? HttpResponse.json({}, { status: 500 }) : undefined))],
    });
    const { user } = api.show();
    await user.click((await api.row(0)).getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
    const panel = await drawer('فاتورة هاتف');
    expect(await panel.findByText('تعذّر تحميل سجل هذا المبلغ.')).toBeInTheDocument();
    broken = false;
    await user.click(panel.getByRole('button', { name: 'حاول مرة أخرى' }));
    await waitFor(() => expect(trail(panel)).toHaveLength(1));
  });
});

describe('adding in the column of an item', () => {
  it('asks the amount and why, and keeps both in the entry', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    const plus = (await api.row(1)).getByRole('button', { name: `أضف: فاتورة هاتف (${api.name(1)})` });
    await user.click(plus);
    const form = await drawer('إضافة: فاتورة هاتف');
    expect(form.getByText(api.paid[1]!.employee_code)).toBeInTheDocument();
    expect(form.getByLabelText(/^المبلغ/)).toHaveFocus();
    await user.click(form.getByRole('button', { name: 'إضافة إلى المسير' }));
    expect(form.getByText('اكتب مبلغًا أكبر من صفر.')).toBeInTheDocument();
    expect(form.getByText('اكتب السبب.')).toBeInTheDocument();
    await user.type(form.getByLabelText(/^المبلغ/), '120');
    await user.type(form.getByLabelText(/^السبب/), 'مكالمات دولية');
    await user.click(form.getByRole('button', { name: 'إضافة إلى المسير' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    const added = api.db.entries.at(-1)!;
    expect(added).toMatchObject({ employee_id: api.paid[1]!.id, code: 'PHONE_BILL', amount: 12_000, note: null });
    expect(api.db.history.records.get(added.id)!.record.events[0]!.reason).toBe('مكالمات دولية');
    expect(plus).toHaveFocus();
  });

  it('reads a comma only between thousands, and says what it understood', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(1)).getByRole('button', { name: `أضف: فاتورة هاتف (${api.name(1)})` }));
    const form = await drawer('إضافة: فاتورة هاتف');
    await user.type(form.getByLabelText(/^السبب/), 'مكالمات دولية');
    await typeEach(user, form, 'إضافة إلى المسير');
    expect(api.db.entries).toHaveLength(1);
    await user.click(form.getByRole('button', { name: 'إضافة إلى المسير' }));
    await waitFor(() => expect(api.db.entries.at(-1)).toMatchObject({ employee_id: api.paid[1]!.id, amount: 125_000 }));
  });

  it('"other" and days say with the reason what they are; an automatic item has no "+"', async () => {
    const api = await setup({ entries: [{ who: 0, kind: 'ADDITION', code: 'OTHER_ADDITION', note: 'بدل ندوة' }, { who: 0, code: undefined, amount: undefined, days: 1, note: 'خصم يوم' }] });
    const { user } = api.show();
    const row = await api.row(1);
    const pluses = row.getAllByRole('button', { name: /^أضف:/ }).map((one) => one.textContent!);
    expect(pluses.some((text) => /جزاء تأديبي|التأمينات|قسط|الغياب|المرضية/.test(text))).toBe(false);
    await user.click(row.getByRole('button', { name: /^أضف: إضافات أخرى/ }));
    const form = await drawer(/^إضافة: إضافات أخرى/);
    await user.type(form.getByLabelText(/^المبلغ/), '10');
    // The reason is kept in two places here, and that is said; none of it is cut (q967-4).
    expect(form.getByLabelText(/^السبب/)).toHaveAccessibleDescription(/ويُحفظ أيضًا ملاحظةً للبند/);
    expect(form.getByLabelText(/^السبب/)).toHaveAttribute('maxlength', '200');
    await user.type(form.getByLabelText(/^السبب/), 'ندوة الرياض');
    await user.click(form.getByRole('button', { name: 'إضافة إلى المسير' }));
    await waitFor(() => expect(api.db.entries.at(-1)).toMatchObject({ code: 'OTHER_ADDITION', note: 'ندوة الرياض' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await user.click(row.getByRole('button', { name: /^أضف: خصم أيام عمل/ }));
    const days = within(await screen.findByRole('dialog'));
    await user.type(days.getByLabelText(/^عدد أيام العمل/), '2');
    await user.type(days.getByLabelText(/^السبب/), 'غياب بلا عذر');
    await user.click(days.getByRole('button', { name: 'إضافة إلى المسير' }));
    await waitFor(() => expect(api.db.entries.at(-1)).toMatchObject({ code: 'WORK_DAYS_DEDUCTED', days: 2, note: 'غياب بلا عذر' }));
  });

  it('a penalty typed by hand: the drawer says that a recorded one may be taken as well (s3m-1)', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    await user.click((await api.row(1)).getByRole('button', { name: /^أضف: خصم جزائي/ }));
    expect(await within(await screen.findByRole('dialog')).findByText(/^قد يخصم النظام جزاء المخالفة المسجّلة بنفسه/)).toBeInTheDocument();
  });

  it('after sending, and for a reader, every way to change is gone', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const look = async (permissions = HR) => {
      const { user, unmount } = api.show(permissions);
      const row = await api.row(0);
      expect(row.queryAllByRole('button', { name: /^أضف:/ })).toEqual([]);
      const menu = await openMenu(user, row);
      expect(menu.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['تفاصيل', 'عرض ملف الموظف']);
      await user.keyboard('{Escape}');
      await user.click(row.getByRole('button', { name: /^50\.00 .*\(فاتورة هاتف، / }));
      const panel = await drawer('فاتورة هاتف');
      expect(panel.queryByRole('button', { name: /^(تعديل|حذف)/ })).toBeNull();
      await waitFor(() => expect(trail(panel)).toHaveLength(1));
      unmount();
    };
    await look(grantedPermissions(READ));
    sendRun(api.db, api.run);
    await look();
  });

  it('reads in English', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show(HR, 'en');
    await screen.findByRole('table');
    const row = within(document.querySelector<HTMLElement>(`tr[data-employee="${api.paid[0]!.id}"]`)!);
    await user.click(row.getByRole('button', { name: /^50\.00 .*\(Phone bill, /i }));
    const panel = await drawer(/^Phone bill$/i);
    expect(panel.getByText('Who added and changed it')).toBeInTheDocument();
    await waitFor(() => expect(trail(panel)[0]).toMatch(/Added with the amount 50\.00: /));
  });
});

describe('on a phone, where the table has no column for an item', () => {
  beforeEach(() => {
    vi.spyOn(window, 'matchMedia').mockImplementation(
      (query) => ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
    );
  });

  it('the menu of the row stops a salary and opens the details; from there the history of an amount', async () => {
    const api = await setup({ entries: [{ who: 0 }] });
    const { user } = api.show();
    const menu = await openMenu(user, await api.row(0));
    expect(menu.getAllByRole('menuitem').map((item) => item.textContent)).toEqual(['تفاصيل', 'عرض ملف الموظف', 'إيقاف الراتب']);
    await user.click(menu.getByRole('menuitem', { name: 'تفاصيل' }));
    await user.click((await drawer(api.name(0))).getByRole('button', { name: /^فاتورة هاتف 50\.00/ }));
    const panel = await drawer('فاتورة هاتف');
    await waitFor(() => expect(trail(panel)[0]).toMatch(/أُضيف بمبلغ 50\.00: فاتورة الشهر/));
  });

  it('its add form says the amount that will be saved', async () => {
    const api = await setup();
    const { user } = api.show();
    await user.click((await api.row(1)).getByRole('button', { name: /^أضف: خصم/ }));
    const form = within(await screen.findByRole('dialog'));
    await user.type(form.getByLabelText(/^المبلغ/), '1250.5');
    expect(form.getByText(/^المبلغ الذي سيُحفظ/)).toHaveTextContent('المبلغ الذي سيُحفظ: 1,250.50 ر.س');
    await user.clear(form.getByLabelText(/^المبلغ/));
    await user.type(form.getByLabelText(/^المبلغ/), '12,50');
    expect(form.queryByText(/^المبلغ الذي سيُحفظ/)).toBeNull();
  });
});

describe('the history of an item', () => {
  const values = (code: string, amount: number) => ({ code, name_ar: null, name_en: null, amount, overtime_minutes: null, days: null, consent_on: null });
  const event = (at: string, action: 'ADDED' | 'CHANGED' | 'DELETED', before: ReturnType<typeof values> | null, after: ReturnType<typeof values> | null) => ({ at, action, actor_kind: 'USER' as const, by: null, source: null, before, after, note_changed: false, reason: null });

  it('holds what had this name once, tells what changed, and never mixes an addition with a deduction', () => {
    const history = {
      run_id: 'r',
      employee_id: 'e',
      entries: [
        { entry_id: 'a', kind: 'DEDUCTION' as const, deleted: false, events: [event('2026-12-01T08:00:00Z', 'ADDED', null, values('PHONE_BILL', 1)), event('2026-12-02T08:00:00Z', 'CHANGED', values('PHONE_BILL', 1), values('TRAFFIC_FINE', 1)), event('2026-12-03T08:00:00Z', 'CHANGED', values('TRAFFIC_FINE', 1), values('TRAFFIC_FINE', 1))] },
        { entry_id: 'b', kind: 'ADDITION' as const, deleted: false, events: [event('2026-12-02T08:00:00Z', 'ADDED', null, values('PHONE_BILL', 2))] },
        { entry_id: 'c', kind: 'DEDUCTION' as const, deleted: true, events: [] },
      ],
    };
    expect(trailOf(history, 'PHONE_BILL', 'DEDUCTION').map(({ what }) => what)).toEqual(['note', 'name', 'added']);
    expect(trailOf(history, 'PHONE_BILL', 'EARNING').map(({ what }) => what)).toEqual(['added']);
    expect(trailOf(history, 'BONUS', 'EARNING')).toEqual([]);
    // Its name was joined into another one, which leaves no event; an old entry has no events at all.
    expect(trailOf(history, 'BONUS', 'EARNING', ['b']).map(({ what }) => what)).toEqual(['added']);
    expect(trailOf(history, 'OLD', 'DEDUCTION', ['c'])).toEqual([]);
  });
});
