import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from './PayrollRunPage';
import { payrollApi } from './payrollApi';
import type { RunEntry, RunEntryInput } from './payrollTypes';
import { uncalculatedChanges } from './runEntries';
import { closePanel, openEmployees, openEntries, openNotes } from './run/runPageTestKit';

// The run's table as the place to work (T-0197): add from a row, see it at once, one bar to recalculate.
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const TABLE = { name: 'رواتب الموظفين في هذا المسير (ر.س)' };

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const person = people.employees[0]!;
  return {
    client,
    db,
    run,
    person,
    name: person.full_name_ar,
    add: (body: Partial<RunEntryInput> = {}) =>
      payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 5_000, ...body }),
    calculate: () => payrollApi.calculate(client, run.id),
    show: (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }),
  };
}

type Setup = ReturnType<typeof setup>;

function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}

const rowOf = async (api: Setup) => within(await screen.findByRole('table', TABLE)).getByRole('row', { name: new RegExp(api.name) });
const bar = () => screen.queryByRole('region', { name: 'لم يُحسب بعد' });
/** Buttons of a row other than an amount and the row's ⋮ menu (whose items follow the rights, payRunTable.test.tsx). */
const readOnlyButtons = (button: HTMLElement) => !button.hasAttribute('data-amount') && button.getAttribute('aria-haspopup') !== 'menu';

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  setWidth(true);
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('adding from the row of an employee', () => {
  it('a deduction: the employee is chosen already, the cell shows it at once, one button calculates it', async () => {
    const api = setup();
    await api.calculate();
    const { user } = api.show();
    const row = await rowOf(api);
    expect(bar()).toBeNull();
    const button = within(row).getByRole('button', { name: `أضف: حسم (${api.name})` });
    await user.click(button);
    const dialog = await screen.findByRole('dialog', { name: `حسم من راتب ${api.name}` });
    // Neither the employee nor the kind is asked again.
    expect(within(dialog).queryByLabelText(/^الموظف/)).toBeNull();
    expect(within(dialog).queryByLabelText(/^البند/)).toBeNull();
    await user.type(within(dialog).getByRole('combobox', { name: /^النوع/ }), 'كسر جهاز');
    await user.type(within(dialog).getByLabelText(/المبلغ بالريال/), '75');
    await user.type(within(dialog).getByLabelText(/^ملاحظة/), 'باتفاق مكتوب');
    await user.click(within(dialog).getByRole('button', { name: 'احفظ الحسم' }));

    expect((await within(row).findByText('لم يُحسب بعد')).parentElement).toHaveTextContent('+75.00 لم يُحسب بعد');
    expect(api.db.entries[0]).toMatchObject({ employee_id: api.person.id, kind: 'DEDUCTION', name_ar: 'كسر جهاز', amount: 7_500, note: 'باتفاق مكتوب' });
    expect(button).toHaveFocus();
    const pending = await waitFor(() => bar()!);
    expect(pending).toHaveTextContent('لم يُحسب بعد: بند جديد واحد');

    // The bar says that the totals are old, and the one main button calculates instead of sending (T-0230).
    expect(pending).toHaveTextContent('الصافي والإجماليات لا تشمل ما تغيّر');
    expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();
    const calculate = screen.getAllByRole('button', { name: 'أعد الحساب' });
    expect(calculate).toHaveLength(1);
    await user.click(calculate[0]!);
    await waitFor(() => expect(within(row).queryByText('لم يُحسب بعد')).toBeNull());
    // The same table: nothing the user typed in the search or scrolled to is lost.
    expect(row).toBeInTheDocument();
    // In the sum of the column, and as what was entered.
    expect(within(row).getAllByText('75.00')).toHaveLength(2);
    expect(bar()).toBeNull();
    expect(screen.getByRole('button', { name: 'إرسال المسير للموافقة' })).toBeInTheDocument();
  });

  it('an addition and overtime hours have their own buttons and cells; the hours ask no name', async () => {
    const api = setup();
    await api.calculate();
    const { user } = api.show(HR, 'en');
    const person = api.person.full_name_en;
    await user.click(await screen.findByRole('button', { name: `Add: Hours (${person})` }));
    let dialog = await screen.findByRole('dialog', { name: `Overtime hours: ${person}` });
    expect(within(dialog).queryByRole('combobox')).toBeNull();
    await user.type(within(dialog).getByLabelText(/Overtime hours/), '2:30');
    await user.click(within(dialog).getByRole('button', { name: 'Save hours' }));
    expect(await screen.findByText('+2:30')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: `Add: Addition (${person})` }));
    dialog = await screen.findByRole('dialog', { name: `Add to the pay of ${person}` });
    await user.type(within(dialog).getByRole('combobox', { name: /^Type/ }), 'Bonus');
    await user.type(within(dialog).getByLabelText(/Amount in SAR/), '250');
    await user.click(within(dialog).getByRole('button', { name: 'Save addition' }));
    expect(await screen.findByText('+250.00')).toBeInTheDocument();
    expect(await screen.findByText('Not calculated yet: 2 new items')).toBeInTheDocument();
  });

  it('says it in the form when the server does not pay this employee in the month', async () => {
    const api = setup([
      http.post('*/v1/payroll/runs/:runId/entries', () =>
        HttpResponse.json(
          { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'employee_id', code: 'NOT_IN_RUN' }] } },
          { status: 400 },
        ),
      ),
    ]);
    await api.calculate();
    const { user } = api.show();
    await user.click(within(await rowOf(api)).getByRole('button', { name: /^أضف: ساعات/ }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/ساعات العمل الإضافي/), '2');
    await user.click(within(dialog).getByRole('button', { name: 'احفظ الساعات' }));
    expect(await within(dialog).findByText(/هذا الموظف ليس ضمن رواتب/)).toBeInTheDocument();
  });

  it('on a phone the buttons and what is not calculated stand under the name', async () => {
    setWidth(false);
    const api = setup();
    await api.calculate();
    await api.add();
    api.show();
    const head = within(await rowOf(api)).getByRole('rowheader');
    expect(within(head).getAllByRole('button', { name: /^أضف/ })).toHaveLength(3);
    expect((await within(head).findByText('لم يُحسب بعد')).parentElement).toHaveTextContent('حسم +50.00 لم يُحسب بعد');
    // Once, not again in the column off the screen.
    expect(screen.getAllByText('+50.00')).toHaveLength(1);
  });
});

describe('the bar', () => {
  it('a deleted item that was calculated stays marked in its cell until the recalculation', async () => {
    const api = setup();
    await api.add();
    await api.calculate();
    const { user } = api.show();
    await rowOf(api);
    await openEntries(user);
    await user.click(await screen.findByRole('button', { name: /^حذف (?!المسير)/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'حذف' }));
    expect(await screen.findByText('لم يُحسب بعد: بند محذوف واحد')).toBeInTheDocument();
    await openEmployees(user);
    const row = await rowOf(api);
    expect(within(row).getByText('لم يُحسب بعد').parentElement).toHaveTextContent('-50.00 لم يُحسب بعد');
    await user.click(screen.getByRole('button', { name: 'أعد الحساب' }));
    await waitFor(() => expect(within(row).queryByText('لم يُحسب بعد')).toBeNull());
    expect(row).toBeInTheDocument();
  });

  it('does not invent a number when only the server knows that something changed', async () => {
    const api = setup();
    await api.calculate();
    api.run.needs_recalculation = true;
    api.show();
    expect(await screen.findByText('تغيّر شيء يؤثر في الرواتب بعد حساب المسير.')).toBeInTheDocument();
  });

  it('a failed recalculation is said in the bar; the items stay marked', async () => {
    // The calculation and the entry in one millisecond: a fast machine does that (T-0197).
    vi.useFakeTimers({ toFake: ['Date'], now: Date.now() });
    const api = setup();
    await api.calculate();
    await api.add();
    expect(Date.parse(api.db.entries[0]!.created_at)).toBeGreaterThan(Date.parse(api.run.calculated_at!));
    vi.useRealTimers();
    const failing = createMockApiClient([
      http.post('*/v1/payroll/runs/:runId/calculate', () => HttpResponse.error()),
      ...createPeopleHandlers(api.db.people),
      ...createPayrollHandlers(api.db),
    ]);
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: failing, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'أعد الحساب' }));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(await screen.findByText('+50.00')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'أعد الحساب' })).toBeEnabled();
  });

  it('counts by the calculation, not by the clock of the browser', () => {
    const entry = (over: Partial<RunEntry>): RunEntry => ({
      id: 'a', run_id: 'r', employee_id: 'e', kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 100, overtime_minutes: null, note: null, file_count: 0, created_at: '2026-12-02T08:00:00Z', ...over,
    });
    const at = '2026-12-02T09:00:00Z';
    const later = entry({ id: 'b', created_at: '2026-12-02T09:00:00.5Z', amount: 250 });
    const changes = uncalculatedChanges([entry({}), later], [{ entry: entry({ id: 'c' }), calculatedAt: at }, { entry: later, calculatedAt: at }], at);
    expect([changes.added, changes.removed]).toEqual([1, 1]);
    expect(changes.of('e', 'DEDUCTION')).toEqual({ added: { value: 250, days: 0 }, removed: { value: 100, days: 0 } });
    expect(changes.of('e', 'ADDITION')).toBeNull();
    expect(uncalculatedChanges([entry({})], [], null).added).toBe(1);
    // Calculated again: the old deletion is in the numbers.
    expect(uncalculatedChanges([], [{ entry: entry({}), calculatedAt: at }], '2026-12-02T10:00:00Z').removed).toBe(0);
  });
});

describe('a run that was never calculated', () => {
  it('lists the employees of the entity, so the month can be filled in before calculating', async () => {
    const api = setup();
    const { user } = api.show();
    const table = await screen.findByRole('table', { name: 'بنود الموظفين لهذا الشهر قبل حساب المسير (ر.س)' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 5);
    await user.click(within(table).getByRole('button', { name: `أضف: إضافة (${api.name})` }));
    const dialog = await screen.findByRole('dialog', { name: `إضافة إلى راتب ${api.name}` });
    await user.type(within(dialog).getByRole('combobox', { name: /^النوع/ }), 'مكافأة');
    await user.type(within(dialog).getByLabelText(/المبلغ بالريال/), '300');
    await user.click(within(dialog).getByRole('button', { name: 'احفظ الإضافة' }));
    expect(await within(table).findByText('+300.00')).toBeInTheDocument();
    const buttons = await waitFor(() => {
      expect(bar()).not.toBeNull();
      return screen.getAllByRole('button', { name: 'احسب المسير' });
    });
    expect(buttons).toHaveLength(1);
    await user.click(buttons[0]!);
    expect(within(await rowOf(api)).queryByText('لم يُحسب بعد')).toBeNull();
    expect(bar()).toBeNull();
  });
});

describe('a run that cannot be changed', () => {
  it.each([
    ['REVIEWED', /إذا أعاده المعتمِد للتعديل أو رفضه/],
    ['APPROVED', /ولا يوجد إجراء يعيد فتحه/],
    ['LOCKED', /لا يُعيد فتحَه إلا من لديه صلاحية إعادة فتح المسيرات/],
  ] as const)('%s: says why and who can open it, and offers nothing to change', async (status, words) => {
    const api = setup();
    await api.calculate();
    api.run.status = status;
    const { user } = api.show();
    await rowOf(api);
    expect((await openNotes(user)).getByText(words)).toBeInTheDocument();
    await closePanel(user);
    // Only the name, the amounts, which open a panel to read, and the row's menu (it offers nothing to change: T-0235).
    expect(within(await rowOf(api)).getAllByRole('button').filter(readOnlyButtons).map((button) => button.textContent)).toEqual([api.name]);
    expect(screen.queryByText(/اضغط الزر «\+»/)).toBeNull();
  });

  it('an open run without the right to change it says who has it', async () => {
    const api = setup();
    await api.calculate();
    const { user } = api.show(grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]));
    await rowOf(api);
    expect((await openNotes(user)).getByText(/لا تملك صلاحية تعديله/)).toBeInTheDocument();
    await closePanel(user);
    // Only the name, the amounts, which open a panel to read, and the row's menu.
    expect(within(await rowOf(api)).getAllByRole('button').filter(readOnlyButtons).map((button) => button.textContent)).toEqual([api.name]);
  });
});
