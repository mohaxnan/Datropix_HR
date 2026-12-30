import { todayCivilDate } from '@datropix/date-utils';
import { act, configure, screen, waitFor, within } from '@testing-library/react';
import { http, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from 'vitest';
import { usePathname } from '@/app/router';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import type { RunEntry, RunEntryInput } from './payrollTypes';
import { uncalculatedChanges, withDeleted, withEdited } from './runEntries';
import { DEFAULT_VIEW, saveView } from './tableView';
import { confirmWith, filterBy, rowNote, toggleColumns } from './run/runPageTestKit';

// Correcting an entry and entering work days from the run's table (T-0197 part 3).
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const ENTRY = '*/v1/payroll/runs/:runId/entries/:entryId';

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const person = people.employees[0]!;
  return {
    db,
    run,
    person,
    client,
    name: person.full_name_ar,
    add: (body: Partial<RunEntryInput> = {}) =>
      payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 500_000, note: 'فاتورة', ...body }),
    calculate: () => payrollApi.calculate(client, run.id),
    show: () => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR }),
  };
}

/** From the cell to the open edit form. */
async function openEdit(user: ReturnType<typeof renderScreen>['user'], mark: RegExp) {
  await user.click(await screen.findByRole('button', { name: mark }));
  await user.click(within(await screen.findByRole('dialog', { name: /هذا الشهر/ })).getByRole('button', { name: /^تعديل/ }));
  return within(await screen.findByRole('dialog', { name: /^تعديل «/ }));
}

async function fill(user: ReturnType<typeof renderScreen>['user'], field: HTMLElement, text: string) {
  await user.clear(field);
  await user.type(field, text);
}

/** The cells of this file are the compact table's (T-0201); the grouped one has its own tests (T-0235). */
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  saveView('member-1', { ...DEFAULT_VIEW, layout: 'compact' });
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('editing an entry', () => {
  it('5000 becomes 500 in its place: only the change is sent, and the table says what is not calculated', async () => {
    const sent: unknown[] = [];
    const api = setup([
      http.patch(ENTRY, async ({ request }) => {
        sent.push(await request.clone().json());
      }),
    ]);
    await api.add();
    await api.calculate();
    const { user } = api.show();
    const form = await openEdit(user, /^5,000\.00 أُدخل هذا الشهر/);
    expect(form.getByRole('combobox', { name: /^النوع/ })).not.toHaveValue('');
    expect(form.getByLabelText(/^ملاحظة/)).toHaveValue('فاتورة');
    await fill(user, form.getByLabelText(/المبلغ بالريال/), '500');
    await confirmWith(user, form, 'احفظ التعديل');
    await waitFor(() => expect(screen.queryByRole('dialog', { name: /^تعديل/ })).toBeNull());
    expect(sent).toEqual([{ expected_version: 1, amount: 50_000, reason: 'طلب الإدارة' }]);
    expect(api.db.entries).toMatchObject([{ amount: 50_000, version: 2, note: 'فاتورة' }]);
    // The list is still open, with the new amount.
    const list = within(screen.getByRole('dialog', { name: /هذا الشهر/ }));
    expect(list.getByRole('listitem')).toHaveTextContent('500.00 ر.س');
    expect(list.getByRole('listitem')).toHaveTextContent('لم يُحسب بعد');
    await user.click(list.getByRole('button', { name: 'إغلاق' }));
    // One mark says both (T-0222); the minus is only the difference from last month.
    expect(await screen.findByRole('button', { name: /^كان 5,000\.00 سيصبح 500\.00 لم يُحسب بعد عدّل أو احذف/ })).toBeInTheDocument();
    expect(screen.getAllByText('-5,000.00')).toHaveLength(1);
    expect(screen.getByText('لم يُحسب بعد: بند معدّل واحد')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'أعد الحساب' }));
    expect(await screen.findByRole('button', { name: /^500\.00 أُدخل هذا الشهر/ })).toBeInTheDocument();
  });

  it('after a reload a corrected entry says so, and does not claim to be uncalculated', async () => {
    const api = setup();
    await api.add();
    await api.calculate();
    const { id } = api.db.entries[0]!;
    await payrollApi.updateEntry(api.client, api.run.id, id, { expected_version: 1, note: 'فاتورة نوفمبر' });
    const first = api.show();
    // Only the note: nothing to recalculate, and the cell does not change.
    await first.user.click(await screen.findByRole('button', { name: /^5,000\.00 أُدخل هذا الشهر عدّل أو احذف \(/ }));
    expect(within(screen.getByRole('dialog')).getByText('عُدّل هذا البند بعد إدخاله.')).toBeInTheDocument();
    first.unmount();

    await payrollApi.updateEntry(api.client, api.run.id, id, { expected_version: 2, amount: 50_000 });
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: /^500\.00 أُدخل هذا الشهر وعُدّل/ }));
    const item = within(screen.getByRole('dialog')).getByRole('listitem');
    expect(item).toHaveTextContent('قد لا يشمل آخر حساب هذا التعديل');
    expect(item).not.toHaveTextContent('لم يُحسب بعد');
  });

  it('nothing changed: nothing is sent', async () => {
    const patched = vi.fn();
    const api = setup([http.patch(ENTRY, () => patched())]);
    await api.add();
    const { user } = api.show();
    const form = await openEdit(user, /^\+5,000\.00/);
    // Nor can it be saved: the server would not keep its reason (q966-6).
    expect(form.getByRole('button', { name: 'احفظ التعديل' })).toBeDisabled();
    await user.type(form.getByLabelText(/^سبب التعديل/), 'سبب بلا تعديل{Enter}');
    expect(form.getByRole('button', { name: 'احفظ التعديل' })).toBeDisabled();
    expect(patched).not.toHaveBeenCalled();
  });

  it('somebody else changed it meanwhile: his content is shown, and a second save replaces it on purpose', async () => {
    const api = setup();
    await api.add();
    const { user } = api.show();
    const form = await openEdit(user, /^\+5,000\.00/);
    await payrollApi.updateEntry(api.client, api.run.id, api.db.entries[0]!.id, { expected_version: 1, amount: 70_000 });
    await fill(user, form.getByLabelText(/المبلغ بالريال/), '500');
    await confirmWith(user, form, 'احفظ التعديل');
    expect(await form.findByText(/غيّر شخص آخر هذا البند.*700\.00/)).toBeInTheDocument();
    expect(form.getByLabelText(/المبلغ بالريال/)).toHaveValue('500');
    expect(api.db.entries).toMatchObject([{ amount: 70_000 }]);
    await confirmWith(user, form, 'احفظ التعديل');
    await waitFor(() => expect(api.db.entries).toMatchObject([{ amount: 50_000, version: 3 }]));
  });

  it('somebody else deleted it meanwhile: the form says so', async () => {
    const api = setup();
    await api.add();
    const { user } = api.show();
    const form = await openEdit(user, /^\+5,000\.00/);
    api.db.entries.length = 0;
    await fill(user, form.getByLabelText(/المبلغ بالريال/), '500');
    await confirmWith(user, form, 'احفظ التعديل');
    expect(await form.findByText(/حذف شخص آخر هذا البند/)).toBeInTheDocument();
  });

  it('a server that sends no version: no edit button, and the list says how to correct', async () => {
    const api = setup();
    await api.add();
    delete api.db.entries[0]!.version;
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: /^\+5,000\.00/ }));
    const list = within(await screen.findByRole('dialog'));
    expect(list.queryByRole('button', { name: /^تعديل/ })).toBeNull();
    expect(list.getByText(/احذف البند ثم أضفه من جديد/)).toBeInTheDocument();
    // Its files are one press away.
    expect(list.getByRole('button', { name: /ملف/ })).toBeInTheDocument();
  });
});

describe('work days', () => {
  it('two days taken off with a note: no amount or name is sent, the cell shows days, the payslip their price', async () => {
    const sent: RunEntryInput[] = [];
    const api = setup([
      http.post('*/v1/payroll/runs/:runId/entries', async ({ request }) => {
        sent.push((await request.clone().json()) as RunEntryInput);
      }),
    ]);
    await api.calculate();
    const { user, unmount } = api.show();
    await user.click(await screen.findByRole('button', { name: `أضف: خصم (${api.name})` }));
    const form = within(await screen.findByRole('dialog'));
    await user.click(form.getByRole('button', { name: 'أو أدخل أيام عمل بدل المبلغ' }));
    const days = form.getByLabelText(/عدد أيام العمل/);
    await waitFor(() => expect(days).toHaveFocus());
    expect(form.queryByRole('combobox', { name: /^النوع/ })).toBeNull();
    await user.type(days, '2');
    expect(form.getByText(/سيُحسم من راتب .* أجر: يومان/)).toBeInTheDocument();
    await confirmWith(user, form, 'احفظ الخصم');
    expect(await form.findByText('اكتب في الملاحظة سبب إضافة الأيام أو خصمها.')).toBeInTheDocument();
    expect(sent).toEqual([]);
    await user.type(form.getByLabelText(/^ملاحظة/), 'انصرف مبكرًا مرتين');
    await confirmWith(user, form, 'احفظ الخصم');
    expect(await screen.findByRole('button', { name: /^-?\+2 يوم لم يُحسب بعد/ })).toBeInTheDocument();
    expect(sent[0]).toEqual({ idempotency_key: expect.any(String), employee_id: api.person.id, kind: 'DEDUCTION', days: 2, note: 'انصرف مبكرًا مرتين', reason: 'طلب الإدارة' });

    await user.click(screen.getByRole('button', { name: 'أعد الحساب' }));
    expect(await screen.findByRole('button', { name: /^2 يوم أُدخل هذا الشهر/ })).toBeInTheDocument();
    const slip = api.db.payslips.get(api.run.id)!.find((one) => one.employee_id === api.person.id)!;
    const of = slip.work_days!.days_in_month;
    // Said beside the name, because something moved the days; as a column on request.
    const row = within(screen.getByRole('row', { name: new RegExp(api.name) }));
    expect(await rowNote(user, screen.getByRole('row', { name: new RegExp(api.name) }))).toHaveTextContent(`الأيام المدفوعة: ${of - 2} من ${of}`);
    await user.keyboard('{Escape}');
    await toggleColumns(user, 'الأيام المدفوعة');
    expect(row.getByRole('cell', { name: `${of - 2} من ${of} يومًا` })).toBeInTheDocument();
    unmount();

    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.person.id} />, { client: api.client });
    const table = within(await screen.findByRole('table', { name: 'أيام العمل' }));
    expect(table.getByRole('row', { name: /^خصم أيام عمل 2 -/ })).toBeInTheDocument();
  });

  it('a day added stands apart from the days of the month, in the row and on the payslip', async () => {
    const api = setup();
    await api.add({ code: undefined, kind: 'ADDITION', amount: undefined, days: 1, note: 'سبب' });
    await api.calculate();
    const of = api.db.payslips.get(api.run.id)!.find((one) => one.employee_id === api.person.id)!.work_days!.days_in_month;
    const text = `الأيام المدفوعة: ${of} من ${of}، وأيام مضافة: 1`;
    const slip = renderScreen(<PayslipPage runId={api.run.id} employeeId={api.person.id} />, { client: api.client });
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(screen.getByText('أيام الخدمة في الشهر')).toBeInTheDocument();
    slip.unmount();
    const { user } = api.show();
    expect(await rowNote(user, await screen.findByRole('row', { name: new RegExp(api.name) }))).toHaveTextContent(text);
  });

  it.each(['the link', 'the Back button'])('row, panel, payslip and back by %s: ends at his row, once', async (way) => {
    const api = setup();
    await api.calculate();
    // Not the first row: that one is where a visit starts anyway.
    const { employee_id: id } = api.db.payslips.get(api.run.id)!.at(-1)!;
    const name = api.db.people.employees.find((one) => one.id === id)!.full_name_ar;
    const slipPath = PAYROLL_PATHS.payslip(api.run.id, id);
    function Pages() {
      return usePathname() === slipPath ? <PayslipPage runId={api.run.id} employeeId={id} /> : <PayrollRunPage runId={api.run.id} />;
    }
    window.history.replaceState(null, '', PAYROLL_PATHS.run(api.run.id));
    const scrolled = vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(() => undefined);
    const { user, unmount } = renderScreen(<Pages />, { client: api.client, permissions: HR });
    await user.click(await screen.findByRole('button', { name }));
    await user.click(within(await screen.findByRole('dialog', { name })).getByRole('link', { name: 'قسيمة الراتب' }));
    const back = await screen.findByRole('link', { name: 'العودة إلى المسير' });
    expect(window.location.pathname).toBe(slipPath);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(scrolled).not.toHaveBeenCalled();

    if (way === 'the link') await user.click(back);
    else act(() => window.history.back());
    const opener = await screen.findByRole('button', { name });
    await waitFor(() => expect(opener).toHaveFocus());
    expect(scrolled.mock.contexts).toEqual([opener.closest('tr')]);
    // The table again, not the panel over it.
    expect(screen.queryByRole('dialog')).toBeNull();
    unmount();
    // Once only: the next visit starts at the top.
    api.show();
    await screen.findByRole('button', { name });
    expect(scrolled).toHaveBeenCalledTimes(1);
  });

  it('days that may be deducted twice come first beside the name and are named before sending; the month\'s own warning is not his (walk 8)', async () => {
    const api = setup();
    api.db.attendanceRecorded = false;
    api.db.unpaid.set(api.person.id, [{ reason: 'UNPAID_LEAVE', days: 1, unpaid_bp: 10_000, amount: 40_000 }]);
    await api.add({ code: undefined, amount: undefined, days: 1, note: 'سبب' });
    await api.calculate();
    const { user } = api.show();
    const row = await screen.findByRole('row', { name: new RegExp(api.name) });
    expect(await rowNote(user, row)).toHaveTextContent(/^قد يُحسم اليوم نفسه مرتين/);
    expect(document.querySelectorAll('[data-row-note="money"]')).toHaveLength(1);
    await user.keyboard('{Escape}');

    const rows = () => within(screen.getByRole('table')).getAllByRole('row').length;
    const before = rows();
    await filterBy(user, 'مَن قد يكون راتبه خطأ فقط (1)');
    expect(before).toBeGreaterThan(3);
    // The head, him, the total.
    expect(rows()).toBe(3);

    await user.click(screen.getByRole('button', { name: 'إرسال المسير للموافقة' }));
    const doubt = await within(await screen.findByRole('dialog')).findByRole('alert');
    expect(doubt).toHaveTextContent('راجع هؤلاء قبل الإرسال');
    await waitFor(() => expect(within(doubt).getByRole('listitem')).toHaveTextContent(`${api.name}: قد يُحسم اليوم نفسه مرتين`));
  });

  it('an entry in days can become one with an amount and a name', async () => {
    const api = setup();
    await api.add({ code: undefined, amount: undefined, days: 3, note: 'سبب' });
    const { user } = api.show();
    const form = await openEdit(user, /^\+3 أيام/);
    // A slow frame: a focus that comes with it would take the keys from the next field.
    const waiting = new Set<number>();
    const frames = vi.spyOn(window, 'requestAnimationFrame').mockImplementation((frame) => {
      const id = Number(setTimeout(() => (waiting.delete(id), frame(0)), 200));
      waiting.add(id);
      return id;
    });
    const cancels = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation((id) => clearTimeout(id));
    // Passed or failed: a frame of the toast must not come when the page is gone.
    onTestFinished(() => {
      waiting.forEach((id) => clearTimeout(id));
      frames.mockRestore();
      cancels.mockRestore();
    });
    expect(form.getByLabelText(/عدد أيام العمل/)).toHaveValue('3');
    await user.click(form.getByRole('button', { name: 'أو أدخل مبلغًا بدل الأيام' }));
    expect(form.getByLabelText(/المبلغ بالريال/)).toHaveFocus();
    await user.type(form.getByRole('combobox', { name: /^النوع/ }), 'كسر جهاز');
    await user.type(form.getByLabelText(/المبلغ بالريال/), '90');
    await confirmWith(user, form, 'احفظ التعديل');
    await waitFor(() => expect(api.db.entries).toMatchObject([{ amount: 9_000, name_ar: 'كسر جهاز' }]));
    expect(api.db.entries[0]!.days).toBeUndefined();
  });

  it('the payslip says which days are not paid, why, and what is not known', async () => {
    const api = setup();
    api.db.unpaid.set(api.person.id, [
      { reason: 'ABSENCE', days: 2, unpaid_bp: 10_000, amount: 80_000 },
      { reason: 'SICK_LEAVE', days: 4, unpaid_bp: 2_500, amount: 40_000 },
      { reason: 'NOT_EMPLOYED', days: 1, unpaid_bp: 10_000, amount: null },
    ]);
    await api.calculate();
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.person.id} />, { client: api.client });
    const table = within(await screen.findByRole('table', { name: 'أيام العمل' }));
    expect(table.getByRole('row', { name: 'غياب 2 -800.00' })).toBeInTheDocument();
    // Paid in part: not counted as lost days.
    expect(table.getByRole('row', { name: /إجازة مرضية \(لا يُدفع 25٪ من كل يوم\) 4 -400\.00/ })).toBeInTheDocument();
    expect(table.getByRole('row', { name: 'خارج فترة العمل 1 غير معروف' })).toBeInTheDocument();
    const of = api.db.payslips.get(api.run.id)![0]!.work_days!.days_in_month;
    expect(screen.getByText(`الأيام المدفوعة: ${of - 3} من ${of}`)).toBeInTheDocument();
  });
});

describe('what an edit leaves to calculate', () => {
  const at = '2026-12-02T09:00:00Z';
  const entry = (over: Partial<RunEntry>): RunEntry => ({
    id: 'a', run_id: 'r', employee_id: 'e', kind: 'DEDUCTION', code: 'X', amount: 100, overtime_minutes: null, note: null, file_count: 0, created_at: '2026-12-01T09:00:00Z', ...over,
  });

  it('the calculation still has the first content, through several edits and a deletion', () => {
    const [first, second, third] = [entry({}), entry({ amount: 200 }), entry({ amount: 300 })];
    let changed = withEdited([], first, second, at);
    changed = withEdited(changed, second, third, at);
    const edited = uncalculatedChanges([third], changed, at);
    expect([edited.added, edited.edited, edited.removed]).toEqual([0, 1, 0]);
    expect(edited.correction('e', 'DEDUCTION')).toEqual({ before: { value: 100, days: 0 }, after: { value: 300, days: 0 } });
    expect(edited.of('e', 'DEDUCTION')).toBeNull();
    changed = withDeleted(changed, third, at);
    const gone = uncalculatedChanges([], changed, at);
    expect([gone.edited, gone.removed]).toEqual([0, 1]);
    expect(gone.correction('e', 'DEDUCTION')).toBeNull();
    expect(gone.of('e', 'DEDUCTION')).toEqual({ added: { value: 0, days: 0 }, removed: { value: 100, days: 0 } });
  });

  it('a note alone leaves nothing, a new name is counted, and an entry never calculated stays new', () => {
    expect(withEdited([], entry({}), entry({ note: 'x' }), at)).toEqual([]);
    const renamed = entry({ code: 'Y' });
    const changes = uncalculatedChanges([renamed], withEdited([], entry({}), renamed, at), at);
    expect([changes.edited, changes.isNew(renamed), changes.of('e', 'DEDUCTION')]).toEqual([1, true, null]);
    const later = entry({ created_at: '2026-12-03T09:00:00Z' });
    expect(withEdited([], later, { ...later, amount: 5 }, at)).toEqual([]);
  });
});
