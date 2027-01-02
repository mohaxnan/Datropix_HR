import { todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from './PayrollRunPage';
import { lineSource } from './lineSource';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import type { PayLine, RunEntry, RunEntryInput } from './payrollTypes';
import { confirmWith } from './run/runPageTestKit';

// The employee beside the run's table (T-0197): every item with its source, and what was entered.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);

function setup() {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const person = people.employees[0]!;
  const name = person.full_name_ar;
  return {
    db,
    run,
    person,
    name,
    add: (body: Partial<RunEntryInput> = {}) =>
      payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 5_000, note: 'فاتورة نوفمبر', ...body }),
    calculate: () => payrollApi.calculate(client, run.id),
    slip: () => db.payslips.get(run.id)!.find((one) => one.employee_id === person.id)!,
    async open(permissions = HR) {
      const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions });
      const opener = await screen.findByRole('button', { name });
      await user.click(opener);
      const panel = within(await screen.findByRole('dialog', { name }));
      const more = panel.queryByText('المزيد عن راتبه هذا الشهر');
      if (more) await user.click(more);
      return { user, opener, panel };
    },
  };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe("the employee's panel", () => {
  it('says nothing of the price of an hour before the first calculation (q1046-5)', async () => {
    const api = setup();
    await api.add({ kind: 'OVERTIME', code: undefined, amount: undefined, overtime_minutes: 120, note: 'جرد' });
    const { panel } = await api.open();
    expect(await panel.findByText(/جرد/)).toBeInTheDocument();
    expect(screen.queryByText(/قيمة ساعة العمل الإضافي/)).toBeNull();
  });

  it('shows the net and every item with its source and note, and gives the focus back', async () => {
    const api = setup();
    await api.add();
    await api.add({ kind: 'OVERTIME', code: undefined, amount: undefined, overtime_minutes: 120, note: 'جرد' });
    await api.calculate();
    const { user, opener, panel } = await api.open();
    const earnings = within(panel.getByRole('table', { name: 'الاستحقاقات' }));
    expect(earnings.getByRole('row', { name: /الراتب الأساسي من العقد/ })).toBeInTheDocument();
    expect(earnings.getByRole('row', { name: /بند ثابت للموظف/ })).toBeInTheDocument();
    expect(earnings.getByRole('row', { name: /أُدخل هذا الشهر · 2:00 ساعة.* ملاحظة: جرد/ })).toBeInTheDocument();
    expect(panel.getByText(/قيمة ساعة العمل الإضافي: أجر الساعة كاملًا/)).toBeInTheDocument();
    const deductions = within(panel.getByRole('table', { name: 'الخصومات' }));
    expect(deductions.getByRole('row', { name: /أُدخل هذا الشهر ملاحظة: فاتورة نوفمبر 50\.00/ })).toBeInTheDocument();
    expect(panel.getByRole('button', { name: /^إجمالي الدفع/ })).toHaveTextContent((api.slip().net_amount / 100).toLocaleString('en-US', { minimumFractionDigits: 2 }));
    expect(panel.queryByText(/أعد الحساب|تعيد الحساب/)).toBeNull();
    expect(panel.getByRole('link', { name: 'قسيمة الراتب' })).toHaveAttribute('href', PAYROLL_PATHS.payslip(api.run.id, api.person.id));
    expect(panel.getByRole('link', { name: 'عرض ملف الموظف' })).toHaveAttribute('href', `/people/employees/${api.person.id}?tab=pay`);
    await user.click(panel.getByRole('button', { name: 'إغلاق' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(opener).toHaveFocus();
  });

  it('adds, corrects and deletes without closing: the net says that it does not have them', async () => {
    const api = setup();
    await api.calculate();
    const { user, panel } = await api.open();
    expect(panel.getByText('لم يُدخل شيء لهذا الموظف هذا الشهر.')).toBeInTheDocument();
    await user.click(panel.getByRole('button', { name: `أضف: خصم (${api.name})` }));
    const form = within(await screen.findByRole('dialog', { name: `خصم من راتب ${api.name}` }));
    await user.type(form.getByRole('combobox', { name: /^النوع/ }), 'كسر جهاز');
    await user.type(form.getByLabelText(/المبلغ بالريال/), '75');
    await confirmWith(user, form, 'احفظ الخصم');
    const item = await panel.findByRole('listitem');
    expect(item).toHaveTextContent(/كسر جهاز \(خصم\)\s*75\.00 ر\.س\s*لم يُحسب بعد/);
    expect(panel.getByText(/الصافي هنا لا يشملها/)).toBeInTheDocument();

    await user.click(within(item).getByRole('button', { name: /^تعديل/ }));
    const edit = within(await screen.findByRole('dialog', { name: /^تعديل «/ }));
    await user.clear(edit.getByLabelText(/المبلغ بالريال/));
    await user.type(edit.getByLabelText(/المبلغ بالريال/), '60');
    await confirmWith(user, edit, 'احفظ التعديل');
    await waitFor(() => expect(panel.getByRole('listitem')).toHaveTextContent('60.00'));

    await user.click(panel.getByRole('button', { name: /^حذف/ }));
    await confirmWith(user, within(await screen.findByRole('dialog', { name: /^حذف/ })), 'حذف');
    expect(await panel.findByText('لم يُدخل شيء لهذا الموظف هذا الشهر.')).toBeInTheDocument();
    expect(api.db.entries).toEqual([]);
    // Not lost behind the panel.
    const dialog = screen.getByRole('dialog', { name: api.name });
    await waitFor(() => expect(dialog).toContainElement(document.activeElement as HTMLElement));
  });

  it('before the first calculation: what was entered, and no salary', async () => {
    const api = setup();
    await api.add();
    const { panel } = await api.open();
    expect(panel.getByText(/لم يُحسب المسير بعد، فلا راتب هنا/)).toBeInTheDocument();
    expect(panel.getByRole('listitem')).toHaveTextContent('فاتورة نوفمبر');
    expect(panel.queryByRole('table')).toBeNull();
    expect(panel.queryByRole('link', { name: 'قسيمة الراتب' })).toBeNull();
  });

  it('a reader sees the items and can change nothing', async () => {
    const api = setup();
    await api.add();
    await api.calculate();
    const { panel } = await api.open(READER);
    expect(panel.getByRole('listitem')).toHaveTextContent('50.00');
    expect(panel.getAllByRole('button').map((button) => button.getAttribute('aria-label') ?? button.textContent)).toEqual(['إغلاق النافذة', expect.stringMatching(/السابق/), expect.stringMatching(/التالي/), expect.stringMatching(/^إجمالي الدفع/), expect.stringMatching(/^ملاحظات \(0\)/), 'إغلاق']);
  });

  it('knows where an item comes from', () => {
    const line = (code: string, kind: PayLine['kind'] = 'DEDUCTION', name_ar: string | null = null) => ({ code, kind, name_ar });
    const byHand: RunEntry = {
      id: 'a', run_id: 'r', employee_id: 'e', kind: 'DEDUCTION', code: 'ADVANCE_RECOVERY', amount: 100, overtime_minutes: null, note: null, file_count: 0, created_at: '2026-12-02T08:00:00Z',
    };
    expect(lineSource(line('ADVANCE_RECOVERY'), [])).toBe('loan');
    expect(lineSource(line('ADVANCE_RECOVERY'), [byHand])).toBe('entered');
    // One code paid and deducted: only the same side counts.
    expect(lineSource(line('ADVANCE_RECOVERY', 'EARNING'), [byHand])).toBe('loan');
    // The entry was deleted after the calculation; the line still comes from it.
    expect(lineSource(line('PHONE_BILL'), [])).toBe('entered');
    expect(lineSource(line('N_1', 'EARNING', 'مكافأة موقع'), [])).toBe('entered');
    expect(lineSource(line('ABSENCE'), [])).toBe('attendance');
    const formula = { sentence: { ar: 'س', en: 'x' }, values: [] };
    expect(lineSource({ ...line('HOUSING', 'EARNING'), formula }, [])).toBe('formula');
    expect(lineSource({ ...line('HOUSING', 'EARNING'), formula: { ...formula, raised_to: 1 } }, [])).toBe('contract');
    expect(lineSource(line('HOUSING', 'EARNING'), [])).toBe('contract');
    expect(lineSource(line('SICK_LEAVE_REDUCED'), [])).toBe('leave');
    expect(lineSource(line('DISCIPLINARY_DEDUCTION'), [])).toBe('penalty');
    expect(lineSource(line('CUSTODY_DAMAGE'), [])).toBe('custody');
    expect(lineSource(line('TRANSPORT', 'EARNING'), [])).toBe('component');
  });
});
