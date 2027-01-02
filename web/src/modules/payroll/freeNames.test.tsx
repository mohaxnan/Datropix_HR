import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { newEntryKey } from './entryMonth';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';
import { PayTab } from './PayTab';
import type { RunEntryInput } from './payrollTypes';
import { confirmWith, customise, openEntries, openSheetState, saveView } from './run/runPageTestKit';

// Free names of additions and deductions, the run's item columns, lost answers (T-0180, T-0182).
vi.setConfig({ testTimeout: 30_000 });

const THIS = monthOf(todayCivilDate());
const ALL = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
/** Reads only: no add buttons between the numbers. */
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);
const TILL = 'عجز الصندوق';

function setup(extra: (db: PayrollDb) => RequestHandler[] = () => []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra(db), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === THIS)!;
  const path = { params: { path: { run_id: run.id } } };
  const file = (index: number) => {
    const person = people.employees[index]!;
    return { id: person.id, legal_entity_id: person.legal_entity_id, name: person.full_name_ar, code: person.employee_code };
  };
  return {
    client,
    db,
    run,
    file,
    calculate: () => client.POST('/v1/payroll/runs/{run_id}/calculate', path),
    add: (body: Partial<RunEntryInput>, index = 0) =>
      client.POST('/v1/payroll/runs/{run_id}/entries', {
        ...path,
        body: { employee_id: file(index).id, kind: 'DEDUCTION', amount: 5_000, ...body },
      }),
  };
}

type Setup = ReturnType<typeof setup>;

async function openDialog(api: Setup, name = 'إضافة خصم', index = 0) {
  const view = renderScreen(<PayTab employee={api.file(index)} />, { client: api.client, permissions: ALL });
  await view.user.click(await screen.findByRole('button', { name }));
  const dialog = await screen.findByRole('dialog');
  await within(dialog).findByText(/ · مسودة$/);
  return { ...view, dialog, type: within(dialog).getByRole('combobox', { name: /^النوع/ }), amount: within(dialog).getByLabelText(/المبلغ بالريال/) };
}

/** The offered names on screen (the kind select has options of its own). */
const offers = (dialog: HTMLElement) =>
  within(within(dialog).getByRole('listbox', { hidden: true })).queryAllByRole('option').map((option) => option.textContent);


/** The run table opens its columns on wide screens only; jsdom has no width. */
function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}

beforeEach(() => window.history.replaceState(null, '', '/'));
afterEach(() => vi.restoreAllMocks());

describe('the name of an addition or a deduction', () => {
  it('any name is saved, offered to the next employee while typing, and one spelling variant finds it', async () => {
    const api = setup();
    const first = await openDialog(api);
    await first.user.type(first.type, TILL);
    // The English name is offered by now, and Tab still goes to the amount.
    expect(within(first.dialog).getByLabelText(/الاسم بالإنجليزية/)).toBeInTheDocument();
    await first.user.tab();
    expect(first.amount).toHaveFocus();
    await first.user.type(first.amount, '50');
    expect(await within(first.dialog).findByText(/^اسم جديد/)).toBeInTheDocument();
    expect(within(first.dialog).getByText(/الاسم وحده لا يجعل الخصم نظاميًا/)).toBeInTheDocument();
    expect(within(first.dialog).getByText('ملاحظة داخلية للموارد البشرية، لا تظهر للموظف ولا في قسيمته.')).toBeInTheDocument();
    expect(within(first.dialog).getByText(/سيُخصم 50.00/)).toHaveTextContent(`باسم «${TILL}»`);
    await first.user.type(within(first.dialog).getByLabelText(/الاسم بالإنجليزية/), 'Till shortage');
    await confirmWith(first.user, within(first.dialog), /^احفظ/);
    expect(await screen.findByRole('button', { name: `حذف ${TILL}` })).toBeInTheDocument();
    expect(api.db.entries[0]).toMatchObject({ kind: 'DEDUCTION', name_ar: TILL, name_en: 'Till shortage', amount: 5_000 });
    first.unmount();

    const next = await openDialog(api, 'إضافة خصم', 1);
    await next.user.type(next.type, 'عج');
    const option = await within(next.dialog).findByRole('option', { name: new RegExp(TILL) });
    expect(option).toHaveTextContent('اسم محفوظ');
    // The keyboard alone: ↓ marks, Enter picks and does not save.
    await next.user.keyboard('{ArrowDown}{Enter}');
    expect(next.type).toHaveValue(TILL);
    expect(next.type).toHaveAttribute('aria-expanded', 'false');
    expect(api.db.entries).toHaveLength(1);
    // A known name asks for no English name.
    expect(within(next.dialog).queryByLabelText(/الاسم بالإنجليزية/)).toBeNull();
    await next.user.clear(next.type);
    await next.user.type(next.type, 'عَجز  الصندوق');
    await next.user.type(next.amount, '20');
    await waitFor(() => expect(within(next.dialog).getByText(/سيُخصم 20.00/)).toHaveTextContent(`باسم «${TILL}»`));
    await confirmWith(next.user, within(next.dialog), /^احفظ/);
    await waitFor(() => expect(api.db.entries).toHaveLength(2));
    expect(api.db.entries[1]!.code).toBe(api.db.entries[0]!.code);
    expect(api.db.entryNames).toHaveLength(1);
  });

  it('additions and deductions stay apart: not offered, and the dialog says where the name is', async () => {
    const api = setup();
    await api.add({ name_ar: TILL });
    const { user, dialog, type, amount } = await openDialog(api, 'إضافة مبلغ');
    await user.type(type, TILL);
    expect(await within(dialog).findByText(`«${TILL}» محفوظ عندكم كخصم. سيُحفظ هنا كإضافة، ويبقى كل منهما اسمًا مستقلًا.`)).toBeInTheDocument();
    expect(offers(dialog)).toEqual([]);
    await user.type(amount, '10');
    await confirmWith(user, within(dialog), /^احفظ/);
    await waitFor(() => expect(api.db.entryNames.map((item) => item.kind)).toEqual(['DEDUCTION', 'ADDITION']));
    expect(api.db.entryNames[0]!.code).not.toBe(api.db.entryNames[1]!.code);
  });

  it('refuses under the field and keeps what was typed: empty, symbols, too long, a calculated name', async () => {
    const api = setup();
    const { user, dialog, type, amount } = await openDialog(api);
    await user.type(amount, '50');
    const refusedWith = async (text: string, message: RegExp) => {
      await user.clear(type);
      if (text) await user.type(type, text);
      await confirmWith(user, within(dialog), /^احفظ/);
      await waitFor(() => expect(type).toHaveAccessibleDescription(message));
      expect(type).toHaveValue(text);
      expect(type).toBeInvalid();
      expect(amount).toHaveValue('50');
    };
    await refusedWith('', /هذا الحقل مطلوب/);
    await refusedWith('--', /لا رموزًا فقط/);
    await refusedWith('س'.repeat(61), /60 حرفًا كحد أقصى/);
    await refusedWith('التأخير', /بند يحسبه النظام بنفسه، مثل التأخير وقسط السلفة/);
    await waitFor(() => expect(type).toHaveFocus());
    expect(api.db.entries).toHaveLength(0);
  });

  it('the ready penalty says that the system may take a recorded one by itself (s3m-1)', async () => {
    const { user, dialog, type } = await openDialog(setup());
    await user.type(type, 'خصم جزائي');
    expect(await within(dialog).findByText(/^قد يخصم النظام جزاء المخالفة المسجّلة بنفسه/)).toBeInTheDocument();
    await user.clear(type);
    await user.type(type, 'تسوية يدوية');
    await waitFor(() => expect(within(dialog).queryByText(/^قد يخصم النظام/)).toBeNull());
  });

  it('Escape closes the list first and the form only after that; the field works when the names fail to load', async () => {
    const api = setup(() => [http.get('*/v1/payroll/entry-names', () => HttpResponse.error())]);
    const { user, dialog, type } = await openDialog(api);
    await user.click(type);
    expect(offers(dialog)).toHaveLength(8);
    // The ready penalty warns also when nothing could be read (q1036-7).
    await user.type(type, 'خصم جزائي');
    expect(await within(dialog).findByText(/^قد يخصم النظام جزاء المخالفة المسجّلة بنفسه/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(offers(dialog)).toEqual([]);
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });
});

describe('a save without an answer (q406-1) and the message after a save (q406-2)', () => {
  it('finds the stored item and does not save it twice', async () => {
    const api = setup((db) => [
      http.post(
        '*/v1/payroll/runs/:runId/entries',
        async ({ request, params }) => {
          const body = (await request.json()) as RunEntryInput;
          db.entries.push({ id: 'stored', run_id: String(params.runId), employee_id: body.employee_id, kind: body.kind, code: 'NAME_1', name_ar: body.name_ar, amount: body.amount ?? null, overtime_minutes: null, note: null, file_count: 0, created_at: '2026-12-16T00:00:00Z' });
          return HttpResponse.error();
        },
        { once: true },
      ),
    ]);
    const { user, dialog, type, amount } = await openDialog(api);
    await user.type(type, TILL);
    await user.type(amount, '50');
    await confirmWith(user, within(dialog), /^احفظ/);
    expect(await within(dialog).findByText(/لم يصل رد النظام على الحفظ/)).toHaveTextContent(`${TILL} 50.00`);
    expect(within(dialog).getByRole('button', { name: 'احفظ بندًا آخر مثله' })).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'نعم، هذا هو البند' }));
    expect(await screen.findByText(/^حُفظ البند/)).toBeInTheDocument();
    expect(api.db.entries).toHaveLength(1);
  });

  it('when the run cannot be read either, the next save looks before it saves', async () => {
    let down = true;
    const posts = vi.fn();
    const api = setup((db) => [
      http.post('*/v1/payroll/runs/:runId/entries', async ({ request, params }) => {
        posts();
        const body = (await request.json()) as RunEntryInput;
        db.entries.push({ id: 'stored', run_id: String(params.runId), employee_id: body.employee_id, kind: body.kind, code: body.code!, amount: body.amount ?? null, overtime_minutes: null, note: null, file_count: 0, created_at: '2026-12-16T00:00:00Z' });
        return HttpResponse.error();
      }),
      http.get('*/v1/payroll/runs/:runId/entries', () => (down ? HttpResponse.error() : undefined)),
    ]);
    const { user, dialog, type, amount } = await openDialog(api);
    await user.type(type, 'مخالفة مرورية');
    await user.type(amount, '50');
    await confirmWith(user, within(dialog), /^احفظ/);
    expect(await within(dialog).findByText(/لا نعرف هل حُفظ البند/)).toBeInTheDocument();
    down = false;
    await confirmWith(user, within(dialog), /^احفظ/);
    expect(await within(dialog).findByText(/لم يصل رد النظام على الحفظ/)).toBeInTheDocument();
    expect(posts).toHaveBeenCalledTimes(1);
  });

  it('a retry sends the same key and stores one item; the next form has a new key', async () => {
    const keys: Array<string | null | undefined> = [];
    const api = setup(() => [
      http.post('*/v1/payroll/runs/:runId/entries', async ({ request }) => {
        keys.push(((await request.clone().json()) as RunEntryInput).idempotency_key);
        return keys.length === 1 ? HttpResponse.error() : undefined;
      }),
    ]);
    const first = await openDialog(api);
    await first.user.type(first.type, TILL);
    await first.user.type(first.amount, '50');
    await confirmWith(first.user, within(first.dialog), /^احفظ/);
    expect(await within(first.dialog).findByText(/لا نعرف هل حُفظ البند/)).toBeInTheDocument();
    await confirmWith(first.user, within(first.dialog), /^احفظ/);
    expect(await screen.findByText(/^حُفظ البند/)).toBeInTheDocument();
    expect(keys[0]).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    expect(keys[1]).toBe(keys[0]);
    expect(api.db.entries).toHaveLength(1);

    await first.user.click(screen.getByRole('button', { name: 'إضافة خصم' }));
    const again = await screen.findByRole('dialog');
    await within(again).findByText(/ · مسودة$/);
    await first.user.type(within(again).getByRole('combobox', { name: /^النوع/ }), TILL);
    await first.user.type(within(again).getByLabelText(/المبلغ بالريال/), '50');
    await confirmWith(first.user, within(again), /^احفظ/);
    await waitFor(() => expect(api.db.entries).toHaveLength(2));
    expect(keys[2]).not.toBe(keys[0]);
  });

  it('the mock refuses the key of a deleted item, as the server does (q412-1)', async () => {
    const api = setup();
    const body = { code: 'PHONE_BILL', idempotency_key: newEntryKey() };
    await api.add(body);
    api.db.entries.length = 0;
    const repeat = await api.add(body);
    expect(repeat.response.status).toBe(409);
    expect(repeat.error).toMatchObject({ error: { details: [{ field: 'idempotency_key', code: 'KEY_REUSED' }] } });
    expect(api.db.entries).toHaveLength(0);
  });

  it('an earlier save that arrives late is shown, not doubled, when the form was changed meanwhile', async () => {
    const bodies: RunEntryInput[] = [];
    const api = setup((db) => [
      http.post('*/v1/payroll/runs/:runId/entries', async ({ request, params }) => {
        bodies.push((await request.clone().json()) as RunEntryInput);
        const [sent] = bodies;
        if (bodies.length === 1) return HttpResponse.error();
        // The first request reaches the server only now, before the second one.
        const entry = { id: 'late', run_id: String(params.runId), employee_id: sent!.employee_id, kind: sent!.kind, code: 'NAME_1', name_ar: sent!.name_ar, amount: sent!.amount ?? null, overtime_minutes: null, note: null, file_count: 0, created_at: '2026-12-16T00:00:00Z' };
        db.entries.push(entry);
        db.entryKeys.set(sent!.idempotency_key!, { entry, sent: 'the first content' });
        return undefined;
      }),
    ]);
    const { user, dialog, type, amount } = await openDialog(api);
    await user.type(type, TILL);
    await user.type(amount, '50');
    await confirmWith(user, within(dialog), /^احفظ/);
    expect(await within(dialog).findByText(/لا نعرف هل حُفظ البند/)).toBeInTheDocument();
    await user.clear(amount);
    await user.type(amount, '60');
    await confirmWith(user, within(dialog), /^احفظ/);
    expect(await within(dialog).findByText(/لم يصل رد النظام على الحفظ/)).toHaveTextContent(`${TILL} 50.00`);
    expect(api.db.entries).toHaveLength(1);
  });

  it('the message follows the run as it is after the save, not as it was when the dialog opened', async () => {
    const api = setup();
    const { user, dialog, type, amount } = await openDialog(api);
    await user.type(type, TILL);
    await user.type(amount, '50');
    await api.calculate();
    await confirmWith(user, within(dialog), /^احفظ/);
    expect(await screen.findByText('حُفظ البند، لكنه لم يدخل الصافي بعد.')).toBeInTheDocument();
  });
});

describe('the run page', () => {
  const tableName = { name: 'رواتب الموظفين في هذا المسير (ر.س)' };

  async function withItems() {
    const api = setup();
    await api.add({ name_ar: TILL, name_en: 'Till shortage' });
    await api.add({ name_ar: 'بطاقة دخول', amount: 2_500 });
    await api.add({ name_ar: TILL, amount: 1_000 }, 1);
    await api.add({ kind: 'ADDITION', code: 'BONUS', amount: 30_000 }, 1);
    await api.calculate();
    return api;
  }

  it('opens the deductions into one named column per item; they add up to the total, and close again', async () => {
    setWidth(true);
    const api = await withItems();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: READER });
    await screen.findByRole('table', tableName);
    // The totals with their chevrons are the compact table (T-0235).
    await customise(user);
    await user.click(screen.getByRole('radio', { name: 'المجاميع فقط' }));
    await saveView(user);
    const table = screen.getByRole('table', tableName);
    const heads = () => within(table).getAllByRole('columnheader').map((head) => head.textContent!.trim());
    expect(heads()).toHaveLength(8);
    const toggle = within(table).getByRole('button', { name: 'الخصومات بندًا بندًا' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    await user.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    await waitFor(() => expect(heads().filter((head) => [TILL, 'بطاقة دخول'].includes(head))).toEqual([TILL, 'بطاقة دخول']));
    // The calculated amount of a cell, without the button below it that opens what was entered.
    const cells = (row: HTMLElement) =>
      within(row).getAllByRole('cell').map((cell) => (cell.querySelector('bdi') ?? cell).textContent!.trim());
    // basic, allowances, overtime, deductions, the two items, GOSI, net, change
    const first = cells(within(table).getByRole('row', { name: new RegExp(api.file(0).name) }));
    expect(first.slice(3, 6)).toEqual(['75.00', '50.00', '25.00']);
    const second = cells(within(table).getByRole('row', { name: new RegExp(api.file(1).name) }));
    expect(second.slice(3, 6)).toEqual(['10.00', '10.00', '0.00']);
    const total = cells(within(table).getByRole('row', { name: /المبلغ الإجمالي/ }));
    expect(total.slice(3, 6)).toEqual(['85.00', '60.00', '25.00']);

    await user.click(within(table).getByRole('button', { name: 'البدلات والإضافات بندًا بندًا' }));
    const added = heads();
    // The company's own component by its name, not PHONE.
    expect(added).toEqual(expect.arrayContaining(['بدل سكن', 'بدل مواصلات', 'بدل الاتصال', 'مكافأة']));
    await user.click(toggle);
    expect(heads()).not.toContain(TILL);
    expect(heads().some((head) => /^من (الخصومات|البدلات)/.test(head))).toBe(false);
  });

  it('a name that is both an addition and a deduction says in its head which of the two it is', async () => {
    setWidth(true);
    const api = setup();
    await api.add({ name_ar: TILL });
    await api.add({ kind: 'ADDITION', name_ar: TILL }, 1);
    await api.add({ name_ar: 'بطاقة دخول' });
    await api.calculate();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: READER });
    await screen.findByRole('table', tableName);
    await customise(user);
    await user.click(screen.getByRole('radio', { name: 'المجاميع فقط' }));
    await saveView(user);
    const table = within(screen.getByRole('table', tableName));
    for (const name of ['الخصومات بندًا بندًا', 'البدلات والإضافات بندًا بندًا']) await user.click(table.getByRole('button', { name }));
    const heads = () => table.getAllByRole('columnheader').map((head) => head.textContent!.trim());
    await waitFor(() => expect(heads()).toEqual(expect.arrayContaining([expect.stringMatching(new RegExp(`^من الخصومات: ${TILL}`)), expect.stringMatching(new RegExp(`^من البدلات والإضافات: ${TILL}`)), 'بطاقة دخول'])));
  });

  it('a phone shows the totals only', async () => {
    setWidth(false);
    const api = await withItems();
    renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: READER });
    const table = await screen.findByRole('table', tableName);
    expect(within(table).getAllByRole('columnheader')).toHaveLength(8);
    expect(within(table).queryByRole('button', { name: /بندًا بندًا$/ })).toBeNull();
  });

  it('without the names the amounts stay, and the page says so', async () => {
    setWidth(true);
    // Broken until the person asks again (the totals at the top read the same names). The list of the company's own names is another answer.
    let broken = true;
    const api = setup(() => [...['runs/:runId/columns', 'company-entry-names'].map((path) => http.get(`*/v1/payroll/${path}`, () => (broken ? HttpResponse.error() : undefined)))]);
    await api.add({ name_ar: TILL });
    await api.calculate();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Employee pay in this run (SAR)' });
    // The items of the run are there by the names the page has; without the server's groups nothing else is claimed.
    expect(await within(table).findByRole('columnheader', { name: /Phone allowance$/ })).toBeInTheDocument();
    expect(within(table).getByRole('columnheader', { name: new RegExp(TILL) })).toBeInTheDocument();
    expect(within(table).queryByRole('columnheader', { name: 'Allowances' })).toBeNull();
    expect(within(table).queryByRole('columnheader', { name: /Commission$/ })).toBeNull();
    broken = false;
    await user.click(await screen.findByRole('button', { name: 'Load the names again' }));
    expect(await within(table).findByRole('columnheader', { name: 'Allowances' })).toBeInTheDocument();
    expect(within(table).getByRole('columnheader', { name: /Commission$/ })).toBeInTheDocument();
    // The compact table says the same when its items are opened.
    await customise(user);
    await user.click(screen.getByRole('radio', { name: 'Totals only' }));
    await saveView(user);
    await user.click(within(table).getByRole('button', { name: 'Allowances and additions item by item' }));
    expect(await within(table).findByRole('columnheader', { name: /Phone allowance$/ })).toBeInTheDocument();
  });

  it('the entries table and the payslip name the item; the note is not on the payslip', async () => {
    const api = setup();
    await api.add({ name_ar: TILL, note: 'وردية المساء' });
    await api.add({ name_ar: 'عجز العهدة' });
    await api.calculate();
    const page = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: ALL });
    await openEntries(page.user);
    expect(await screen.findByRole('cell', { name: new RegExp(`^${TILL}`) })).toBeInTheDocument();
    page.unmount();
    // Another name today does not change a payslip that was already calculated.
    api.db.entryNames[0]!.name_ar = 'اسم آخر';
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.file(0).id} />, { client: api.client });
    expect(await screen.findByRole('rowheader', { name: TILL })).toBeInTheDocument();
    expect(screen.getByRole('rowheader', { name: 'عجز العهدة' })).toBeInTheDocument();
    expect(screen.queryByText('وردية المساء')).toBeNull();
    expect(screen.queryByText(/NAME_/)).toBeNull();
  });

  it('a month without any punch: one notice on the run, and the reason on the payslip (T-0182)', async () => {
    const api = setup();
    api.db.attendanceRecorded = false;
    await api.calculate();
    const page = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: ALL });
    await screen.findByRole('table', tableName);
    // Behind the attendance chip, not on the page and not beside every name.
    expect(screen.queryByText(/^لا توجد أي بصمة لموظفي هذا المسير/)).toBeNull();
    expect((await openSheetState(page.user)).getAllByText(/^لا توجد أي بصمة لموظفي هذا المسير/)).toHaveLength(1);
    page.unmount();
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.file(0).id} />, { client: api.client });
    expect(await screen.findByText(/^لا توجد أي بصمة لموظفي هذا المسير/)).toBeInTheDocument();
    expect(screen.queryByText('NO_ATTENDANCE_RECORDED')).toBeNull();
  });
});
