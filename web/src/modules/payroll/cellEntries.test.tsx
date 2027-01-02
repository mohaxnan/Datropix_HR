import { todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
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
import { formatSar } from './payrollModel';
import { payrollApi } from './payrollApi';
import type { RunEntryInput } from './payrollTypes';
import { confirmWith } from './run/runPageTestKit';

// The way back from the run's table (q444-1): a cell opens what was entered in it, and deletes it.
vi.setConfig({ testTimeout: 30_000 });
configure({ asyncUtilTimeout: 8_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  const person = people.employees[0]!;
  return {
    db,
    run,
    name: person.full_name_ar,
    nameEn: person.full_name_en,
    add: (body: Partial<RunEntryInput> = {}) =>
      payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'DEDUCTION', code: 'PHONE_BILL', amount: 500_000, ...body }),
    calculate: () => payrollApi.calculate(client, run.id),
    show: (permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }),
  };
}

const setWidth = (wide: boolean) =>
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  setWidth(true);
});
afterEach(() => vi.restoreAllMocks());

describe('a trip amount typed by hand', () => {
  const ENTRIES = '*/v1/payroll/runs/:runId/entries';
  const TWICE = /^للموظف رحلة عمل معتمدة لم تُصرف بعد، ويدخل مبلغها المسير دون إدخال/;

  it.each([true, false])('says so when an approved trip of his comes by itself: %s', async (trip) => {
    const api = setup([
      http.get(ENTRIES, () => HttpResponse.json({ items: api.db.entries.filter(({ run_id }) => run_id === api.run.id).map((entry) => ({ ...entry, ...(trip ? { also_taken_by_system: 'ADD_READY_BUSINESS_TRIP' } : {}) })), legal_warnings: [] })),
    ]);
    await api.calculate();
    await api.add({ kind: 'ADDITION', code: 'ADD_READY_BUSINESS_TRIP', amount: 90_000 });
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: new RegExp(`عدّل أو احذف.*${api.name}`) }));
    const list = within(await screen.findByRole('dialog'));
    expect((await list.findAllByText('رحلة عمل')).length).toBeGreaterThan(0);
    if (!trip) return void expect(list.queryByText(TWICE)).toBeNull();
    expect(list.getByText(TWICE)).toBeInTheDocument();
    await user.click(list.getByRole('button', { name: /^تعديل/ }));
    const amount = await screen.findByRole('textbox', { name: /المبلغ/ });
    expect(within(amount.closest<HTMLElement>('[role="dialog"]')!).getByText(TWICE)).toBeInTheDocument();
  });
});

describe('taking a wrong entry back from the table', () => {
  it('5000 instead of 500, not calculated yet: the mark opens it, one confirmation deletes it, "+" is next', async () => {
    const api = setup();
    await api.calculate();
    await api.add({ note: 'فاتورة أكتوبر' });
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: `+5,000.00 لم يُحسب بعد عدّل أو احذف (${api.name})` }));
    const list = within(await screen.findByRole('dialog', { name: `خصومات هذا الشهر: ${api.name}` }));
    const [item] = list.getAllByRole('listitem');
    expect(item).toHaveTextContent('5,000.00 ر.س');
    expect(item).toHaveTextContent('فاتورة أكتوبر');
    expect(item).toHaveTextContent('لم يُحسب بعد');
    await user.click(list.getByRole('button', { name: /^حذف/ }));
    expect(api.db.entries).toHaveLength(1);
    const confirm = within(await screen.findByRole('dialog', { name: /^حذف/ }));
    await confirmWith(user, confirm, 'حذف');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.db.entries).toEqual([]);
    expect(screen.queryByText('+5,000.00')).toBeNull();
    // The right amount comes next.
    await waitFor(() => expect(screen.getByRole('button', { name: `أضف: فاتورة هاتف (${api.name})` })).toHaveFocus());
  });

  it('after a recalculation the cell still says what was entered, and opens it', async () => {
    const api = setup();
    await api.add();
    await api.add({ amount: 2_000 });
    await api.calculate();
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: `5,020.00 (فاتورة هاتف، ${api.name})` }));
    const list = within(await screen.findByRole('dialog'));
    expect(list.getAllByRole('button', { name: /^تعديل/ })).toHaveLength(2);
    expect(list.queryByText('لم يُحسب بعد')).toBeNull();
    await user.click(list.getAllByRole('button', { name: /^حذف/ })[0]!);
    await confirmWith(user, within(await screen.findByRole('dialog', { name: /^حذف/ })), 'حذف');
    // The amount stays what was calculated, and says that it is not up to date.
    await waitFor(() => expect(list.getAllByRole('button', { name: /^تعديل/ })).toHaveLength(1));
    expect(list.getByText(/تغيّر ما أُدخل بعد آخر حساب/)).toBeInTheDocument();
    await user.click(list.getByRole('button', { name: 'إغلاق' }));
    await waitFor(() => expect(screen.getByRole('button', { name: `5,020.00 (فاتورة هاتف، ${api.name})` })).toHaveFocus());
    // What was deleted is still in the net: said, but there is nothing to open.
    expect(screen.getByText('-5,000.00')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^-5,000/ })).toBeNull();
  });

  it('each cell opens its own kind; hours have their unit in a column of riyals', async () => {
    const api = setup();
    await api.calculate();
    await api.add({ kind: 'OVERTIME', code: 'OVERTIME', amount: undefined, overtime_minutes: 120 });
    await api.add({ kind: 'ADDITION', code: 'BONUS', amount: 30_000 });
    const { user } = api.show(HR, 'en');
    await user.click(await screen.findByRole('button', { name: `+2:00 h not calculated yet edit or delete (${api.nameEn})` }));
    const list = within(await screen.findByRole('dialog', { name: `This month's overtime hours: ${api.nameEn}` }));
    expect(list.getAllByRole('listitem')).toHaveLength(1);
    expect(list.getByText('2:00 h')).toBeInTheDocument();
    // Nobody here knows yet whether the company has a formula of its own (q1046-5).
    expect(list.queryByText(/full hourly wage/)).toBeNull();
    await user.click(list.getByRole('button', { name: 'Close' }));
    await user.click(screen.getByRole('button', { name: 'Recalculate' }));
    // How the value came about: behind the amount, the hours and what one of them was worth.
    await waitFor(() => expect(screen.queryByRole('button', { name: /not calculated yet/ })).toBeNull());
    const line = api.db.payslips.get(api.run.id)!.find((slip) => slip.employee_id === api.db.entries[0]!.employee_id)!.lines.find((one) => one.code === 'OVERTIME')!;
    await user.click(screen.getAllByRole('button', { name: new RegExp(`^${formatSar(line.amount)} \\(Overtime,`) })[0]!);
    const parts = await screen.findByRole('dialog');
    expect(parts).toHaveTextContent('2:00');
    if (line.overtime) expect(parts).toHaveTextContent(formatSar(line.overtime.hour_amount));
  });

  it('more hours after a calculation by the usual formula: what an hour is worth is said', async () => {
    const api = setup();
    await api.add({ kind: 'OVERTIME', code: 'OVERTIME', amount: undefined, overtime_minutes: 120 });
    await api.calculate();
    await api.add({ kind: 'OVERTIME', code: 'OVERTIME', amount: undefined, overtime_minutes: 60 });
    const { user } = api.show(HR, 'en');
    await user.click(await screen.findByRole('button', { name: /not calculated yet edit or delete/ }));
    const list = within(await screen.findByRole('dialog', { name: `This month's overtime hours: ${api.nameEn}` }));
    expect(list.getByText(/full hourly wage plus a share of the hourly basic salary\. The share comes from the employee's overtime policy and is never below 50%/)).toBeInTheDocument();
  });

  it('the run was closed meanwhile: nothing is deleted and the words say why', async () => {
    const closed = http.delete('*/v1/payroll/runs/:runId/entries/:entryId', () =>
      HttpResponse.json(
        { error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'status', code: 'RUN_CLOSED' }] } },
        { status: 409 },
      ),
    );
    const api = setup([closed]);
    await api.add();
    await api.calculate();
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: `5,000.00 (فاتورة هاتف، ${api.name})` }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /^حذف/ }));
    const confirm = within(await screen.findByRole('dialog', { name: /^حذف/ }));
    await confirmWith(user, confirm, 'حذف');
    expect(await confirm.findByRole('alert')).toBeInTheDocument();
    expect(api.db.entries).toHaveLength(1);
  });

  it('somebody changed it after it was opened: nothing is deleted and the words say why (q552-2)', async () => {
    const api = setup();
    await api.add();
    await api.calculate();
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: `5,000.00 (فاتورة هاتف، ${api.name})` }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /^حذف/ }));
    const confirm = within(await screen.findByRole('dialog', { name: /^حذف/ }));
    // Changed in another tab while the confirmation was open.
    api.db.entries[0]!.version = 2;
    await confirmWith(user, confirm, 'حذف');
    expect(await confirm.findByText('غيّر شخص آخر هذا البند بعد أن فتحته، فلم يُحذف. أغلق النافذة لترى البند كما هو الآن.')).toBeInTheDocument();
    expect(confirm.queryByRole('button', { name: 'حذف' })).toBeNull();
    expect(api.db.entries).toHaveLength(1);
  });

  it('a closed run, or a reader: the list can be read, nothing can be deleted', async () => {
    const api = setup();
    await api.add({ note: 'فاتورة أكتوبر' });
    await api.calculate();
    api.run.status = 'LOCKED';
    const { user, unmount } = api.show();
    for (const again of [false, true]) {
      if (again) {
        unmount();
        api.run.status = 'CALCULATED' as typeof api.run.status;
        api.show(READER);
      }
      await user.click(await screen.findByRole('button', { name: `5,000.00 (فاتورة هاتف، ${api.name})` }));
      const list = within(await screen.findByRole('dialog'));
      expect(list.getByText(/فاتورة أكتوبر/)).toBeInTheDocument();
      expect(list.queryByRole('button', { name: /^حذف/ })).toBeNull();
    }
  });

  it('before the first calculation, and on a phone, the mark opens the list too', async () => {
    setWidth(false);
    const api = setup();
    await api.add();
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: `خصم +5,000.00 لم يُحسب بعد عدّل أو احذف (${api.name})` }));
    expect(within(await screen.findByRole('dialog')).getAllByRole('listitem')).toHaveLength(1);
  });
});
