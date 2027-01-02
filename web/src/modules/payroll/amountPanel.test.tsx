import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { itemSums, linesOf } from './amountParts';
import { PayrollRunPage } from './PayrollRunPage';
import { payrollApi } from './payrollApi';
import { formatSar, payslipColumns } from './payrollModel';
import type { PayLine, Payslip, RunEntriesInput, RunEntryInput, RunTableInput } from './payrollTypes';
import { DEFAULT_VIEW, saveView } from './tableView';
import { confirmWith, exportChoices, exportTable, pickPeople, toggleColumns, filterBy } from './run/runPageTestKit';

// What an amount of the run's table is made of, and the table as a file (T-0201 slice 2).
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);

async function setup(entries: Array<Partial<RunEntryInput> & { who: number }> = [], locale: 'ar' | 'en' = 'ar', alter?: (now: Payslip, before: Payslip) => void) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const sent: { tables: RunTableInput[]; prints: unknown[]; bulk: RunEntriesInput[] } = { tables: [], prints: [], bulk: [] };
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const spy = (path: string, to: unknown[]) =>
    http.post(path, async ({ request }) => {
      to.push(await request.clone().json());
      return undefined;
    });
  const client = createMockApiClient([
    spy('*/v1/payroll/runs/:runId/table/xlsx', sent.tables),
    spy('*/v1/payroll/runs/:runId/payslips/pdf', sent.prints),
    spy('*/v1/payroll/runs/:runId/entries/bulk', sent.bulk),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(db),
  ]);
  const paid = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE');
  for (const { who, ...body } of entries) {
    await payrollApi.addEntry(client, run.id, { employee_id: paid[who]!.id, kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 5_000, ...body });
  }
  await payrollApi.calculate(client, run.id);
  if (alter) {
    const now = db.payslips.get(run.id)![0]!;
    const before = db.runs.filter((one) => one.legal_entity_id === run.legal_entity_id && one.month < run.month).sort((a, b) => b.month.localeCompare(a.month))[0]!;
    alter(now, db.payslips.get(before.id)!.find((slip) => slip.employee_id === now.employee_id)!);
  }
  const view = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR, locale });
  await screen.findByRole('table', {}, { timeout: 10_000 });
  const slipOf = (id: string) => db.payslips.get(run.id)!.find((slip) => slip.employee_id === id)!;
  const row = (index: number) => within(document.querySelector<HTMLElement>(`tr[data-employee="${paid[index]!.id}"]`)!);
  return { ...view, db, run, client, paid, sent, slipOf, row };
}

/** The columns of this file are the compact table's (T-0201); the grouped one has its own tests (T-0235). */
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

let files: string[];
beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  saveView('member-1', { ...DEFAULT_VIEW, layout: 'compact' });
  files = [];
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    files.push(this.download);
  });
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the parts of an amount', () => {
  it('the deductions of one person: each line with its source and note, they add up, and the focus goes back', async () => {
    const page = await setup([{ who: 0, note: 'فاتورة نوفمبر' }, { who: 0, code: 'TRAFFIC_FINE', amount: 12_345 }]);
    const amount = page.row(0).getByRole('button', { name: /^173\.45 \(الخصومات، / });
    await page.user.click(amount);
    const panel = within(await screen.findByRole('dialog', { name: `تفصيل الخصومات: ${page.paid[0]!.full_name_ar}` }));
    const rows = panel.getAllByRole('row').map((one) => one.textContent);
    expect(rows.some((text) => text!.includes('فاتورة هاتف') && text!.includes('50.00') && text!.includes('فاتورة نوفمبر'))).toBe(true);
    expect(rows.some((text) => text!.includes('مخالفة مرورية') && text!.includes('123.45'))).toBe(true);
    expect(rows.at(-1)).toContain('173.45');
    await page.user.keyboard('{Escape}');
    await waitFor(() => expect(amount).toHaveFocus());
  });

  it('the net: earnings less deductions; from here the whole pay opens, and its focus finds the way back too', async () => {
    const page = await setup([{ who: 0 }]);
    const slip = page.slipOf(page.paid[0]!.id);
    const net = page.row(0).getByRole('button', { name: new RegExp(`^${formatSar(slip.net_amount)} \\(الصافي،`) });
    await page.user.click(net);
    const panel = within(await screen.findByRole('dialog', { name: /^تفصيل الصافي: / }));
    expect(panel.getByText('الصافي = الاستحقاقات ناقص الخصومات.')).toBeInTheDocument();
    expect(panel.getByRole('table', { name: 'الاستحقاقات' })).toHaveTextContent(formatSar(slip.gross_amount));
    expect(panel.getByRole('table', { name: 'الخصومات' })).toHaveTextContent(formatSar(slip.deduction_amount));
    await page.user.click(panel.getByRole('button', { name: 'افتح راتبه كاملًا' }));
    expect(await screen.findByRole('dialog', { name: page.paid[0]!.full_name_ar })).toBeInTheDocument();
    await page.user.keyboard('{Escape}');
    await waitFor(() => expect(net).toHaveFocus());
  });

  it('overtime: the hours and how the hour was priced, as the server sent it', async () => {
    const page = await setup([{ who: 0, kind: 'OVERTIME', code: undefined, amount: undefined, overtime_minutes: 120 }]);
    const line = page.slipOf(page.paid[0]!.id).lines.find(({ code }) => code === 'OVERTIME')!;
    await page.user.click(page.row(0).getByRole('button', { name: new RegExp(`^${formatSar(line.amount)} \\(العمل الإضافي،`) }));
    const panel = within(await screen.findByRole('dialog', { name: /^تفصيل العمل الإضافي: / }));
    expect(panel.getByRole('table')).toHaveTextContent('2:00');
    if (line.overtime) expect(panel.getByRole('table')).toHaveTextContent(formatSar(line.overtime.hour_amount));
  });

  it('the difference from last month: each item with what it was and what it is (T-0230)', async () => {
    const { user, row, slipOf, paid } = await setup([{ who: 1 }]);
    const buttons = row(1).getAllByRole('button').filter((button) => 'amount' in button.dataset);
    await user.click(buttons.at(-1)!);
    const panel = within(await screen.findByRole('dialog'));
    const items = await panel.findAllByText(/كان لا شيء، أصبح/);
    const phone = slipOf(paid[1]!.id).lines.find((line) => line.code === 'PHONE_BILL')!;
    expect(items.map((item) => item.textContent).join(' ')).toContain(`-${(phone.amount / 100).toFixed(2)}`);
    expect(items.map((item) => item.textContent).join(' ')).toContain('300.00');
  });

  it('a raise in a month with leave shown apart is a raise, not a cut (q1066-1)', async () => {
    const line = (code: string, amount: number, of_code?: string) => ({ code, kind: 'EARNING', amount, quantity: null, unit: null, rate_bp: null, ...(of_code ? { of_code } : {}) }) as PayLine;
    const pay = (slip: Payslip, lines: PayLine[]) => {
      const sum = lines.reduce((all, { amount }) => all + amount, 0);
      Object.assign(slip, { lines, gross_amount: sum, net_amount: sum, deduction_amount: 0 });
    };
    const page = await setup([], 'ar', (now, before) => {
      pay(before, [line('BASIC', 1_000_000), line('HOUSING', 250_000), line('OTHER', 30_000)]);
      pay(now, [line('BASIC', 733_333), line('HOUSING', 200_000), line('OTHER', 20_000), line('PAID_LEAVE_BASIC', 366_667, 'BASIC'), line('PAID_LEAVE_ALLOWANCE', 100_000, 'HOUSING'), line('PAID_LEAVE_ALLOWANCE', 10_000, 'OTHER')]);
    });
    const buttons = within(document.querySelector<HTMLElement>('tr[data-employee]')!).getAllByRole('button').filter((button) => 'amount' in button.dataset);
    await page.user.click(buttons.at(-1)!);
    const panel = within(await screen.findByRole('dialog'));
    const items = (await panel.findAllByText(/كان .*أصبح/)).map((one) => one.textContent!);
    // Basic and housing went up; the third did not change.
    expect(items).toHaveLength(2);
    expect(items[0]).toMatch(/10,000\.00.*11,000\.00/);
    expect(items[1]).toMatch(/2,500\.00.*3,000\.00/);
  });

  it('the total of the run opens into its items, with how many people have each', async () => {
    const page = await setup([{ who: 0 }, { who: 1, amount: 7_500 }, { who: 1, code: 'TRAFFIC_FINE', amount: 100 }]);
    const total = within(screen.getByRole('table')).getByRole('row', { name: /المبلغ الإجمالي/ });
    await page.user.click(within(total).getByRole('button', { name: /^126\.00 \(الخصومات، إجمالي المسير/ }));
    const panel = within(await screen.findByRole('dialog', { name: 'تفصيل الخصومات: إجمالي المسير' }));
    expect(panel.getByRole('row', { name: /^فاتورة هاتف موظفان 125\.00/ })).toBeInTheDocument();
    expect(panel.getByRole('row', { name: /^مخالفة مرورية موظف واحد 1\.00/ })).toBeInTheDocument();
    expect(panel.getByRole('row', { name: /^المجموع 126\.00/ })).toBeInTheDocument();
  });

  it('every column takes exactly its own lines', async () => {
    const page = await setup([{ who: 0 }, { who: 0, kind: 'ADDITION', code: 'BONUS', amount: 99 }]);
    for (const slip of page.db.payslips.get(page.run.id)!) {
      const columns = payslipColumns(slip);
      for (const id of ['basic', 'allowances', 'overtime', 'deductions', 'gosi'] as const) {
        expect(linesOf(slip.lines, id).reduce((sum, line) => sum + line.amount, 0)).toBe(columns[id]);
      }
    }
    const line = (code: string, amount: number) => ({ code, kind: 'DEDUCTION', amount }) as PayLine;
    // What is shown apart of the basic pay is in the basic pay, as in the file (q1066-3).
    const apart = Object.entries({ BASIC: 70, PAID_LEAVE_BASIC: 30, JOINER_DIFFERENCE_BASIC: -5, HOUSING: 20, PAID_LEAVE_ALLOWANCE: 10, JOINER_DIFFERENCE_ALLOWANCE: -1 }).map(([code, amount]) => ({ ...line(code, amount), kind: 'EARNING' as const }));
    expect(payslipColumns({ lines: apart, gross_amount: 124, net_amount: 124 })).toMatchObject({ basic: 95, allowances: 29, overtime: 0 });
    expect(linesOf(apart, 'basic')).toHaveLength(3);
    const slips = [{ lines: [line('LATE', 33), line('LATE', 34)] }, { lines: [line('LATE', 1)] }];
    expect(itemSums(slips, (lines) => [...lines])).toMatchObject([{ people: 2, amount: 68 }]);
    // The days before joining of two allowances in one row are not those of the first one (q1009-8).
    const before = (of_code: string) => ({ ...line('JOINER_DIFFERENCE_ALLOWANCE', -10), kind: 'EARNING' as const, of_code });
    expect(itemSums([{ lines: [before('HOUSING'), before('TRANSPORT')] }], (lines) => [...lines])).toMatchObject([{ amount: -20, line: { of_code: null } }]);
    expect(itemSums([{ lines: [before('HOUSING')] }], (lines) => [...lines])).toMatchObject([{ line: { of_code: 'HOUSING' } }]);
  });
});

describe('the table as Excel', () => {
  it('asks for the people and columns on screen in their order, and sends no amount', async () => {
    const page = await setup([{ who: 0 }]);
    await toggleColumns(page.user, 'الأساسي', 'الجنسية');
    await page.user.click(within(screen.getByRole('table')).getByRole('button', { name: 'الخصومات بندًا بندًا' }));
    await page.user.click(within(screen.getByRole('columnheader', { name: /^الصافي/ })).getByRole('button', { name: /^الصافي/ }));
    await filterBy(page.user, 'تحويل بنكي');
    const onScreen = [...document.querySelectorAll('tr[data-employee]')].map((one) => one.getAttribute('data-employee'));
    expect(onScreen.length).toBeLessThan(page.paid.length);
    await exportTable(page.user, `ملف إكسل للظاهرين فقط (${onScreen.length})`);
    expect(await screen.findByText(/^نُزّل ملف فيه/)).toBeInTheDocument();
    expect(page.sent.tables).toEqual([
      {
        calculated_at: page.run.calculated_at,
        employee_ids: onScreen,
        columns: [
          { column: 'NATIONALITY' },
          { column: 'ALLOWANCES' },
          { column: 'OVERTIME' },
          { column: 'DEDUCTIONS' },
          { column: 'ITEM', code: 'PHONE_BILL', kind: 'DEDUCTION' },
          { column: 'GOSI' },
          { column: 'NET' },
          { column: 'DIFFERENCE' },
        ],
        language: 'AR',
      },
    ]);
    expect(files).toEqual([`payroll-${page.run.month}-${onScreen.length}.xlsx`]);
    // Another table: the old answer is gone.
    await page.user.click(screen.getByRole('button', { name: /^أزل التصفية/ }));
    expect(screen.queryByText(/^نُزّل ملف فيه/)).toBeNull();
    expect(await exportChoices(page.user)).toContain(`ملف إكسل للمسير كله (${page.paid.length})`);
  });

  it('the run was calculated again somewhere else: no file, the table is read again, and the next try works', async () => {
    const page = await setup();
    await new Promise((resolve) => setTimeout(resolve, 5));
    await payrollApi.calculate(page.client, page.run.id);
    await exportTable(page.user, /^ملف إكسل للمسير كله/);
    expect(await screen.findByText(/^حُسب المسير من جديد/)).toBeInTheDocument();
    expect(files).toEqual([]);
    await waitFor(async () => {
      await exportTable(page.user, /^ملف إكسل للمسير كله/);
      expect(await screen.findByText(/^نُزّل ملف فيه/)).toBeInTheDocument();
    });
  });
});

describe('a filter is on', () => {
  it('"all" and "those shown" are two buttons with their numbers (q493-1)', async () => {
    const page = await setup();
    const before = await exportChoices(page.user);
    expect(before).toContain(`طباعة كل قسائم المسير (${page.paid.length})`);
    expect(before.filter((name) => name.startsWith('طباعة قسائم الظاهرين'))).toEqual([]);
    await filterBy(page.user, 'تحويل بنكي');
    const shown = page.paid.filter((one) => one.iban).map((one) => one.id);
    await exportTable(page.user, `طباعة قسائم الظاهرين (${shown.length})`);
    await waitFor(() => expect(files).toEqual([`payslips-${page.run.month}-${shown.length}.pdf`]));
    expect(page.sent.prints).toEqual([{ employee_ids: shown, language: 'AR' }]);
    expect(await exportChoices(page.user)).toContain(`طباعة كل قسائم المسير (${page.paid.length})`);
  });

  it('people ticked under one filter stay the ones who get the entry under another (q493-3)', async () => {
    const page = await setup();
    await pickPeople(page.user);
    await filterBy(page.user, 'لا حساب بنكي مسجل');
    await page.user.click(screen.getByRole('checkbox', { name: /^اختر كل الموظفين الظاهرين/ }));
    // The other value instead of the first.
    await filterBy(page.user, 'لا حساب بنكي مسجل', 'تحويل بنكي');
    const bar = within(screen.getByRole('region', { name: 'الموظفون المحددون' }));
    expect(bar.getByText(/ليس في الجدول الظاهر أمامك|ليسوا في الجدول الظاهر أمامك/)).toBeInTheDocument();
    await page.user.click(bar.getByRole('button', { name: /^أضف: ساعات/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await page.user.type(dialog.getByLabelText(/ساعات العمل الإضافي/), '2');
    await confirmWith(page.user, dialog, 'احفظ الساعات');
    await waitFor(() => expect(page.sent.bulk).toHaveLength(1));
    expect(page.sent.bulk[0]!.employee_ids).toEqual(page.paid.filter((one) => !one.iban).map((one) => one.id));
  });

  it('sending is about the whole run and says so (q493-4)', async () => {
    const page = await setup();
    await filterBy(page.user, 'تحويل بنكي');
    await page.user.click(screen.getByRole('button', { name: 'إرسال المسير للموافقة' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(String(page.run.employee_count))).toBeInTheDocument();
    expect(dialog.getByText(formatSar(page.run.net_total))).toBeInTheDocument();
  });
});
