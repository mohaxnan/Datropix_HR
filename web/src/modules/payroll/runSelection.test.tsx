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
import type { RunEntriesInput } from './payrollTypes';
import { payslipParts, peopleAt } from './runSelectionModel';
import { DEFAULT_VIEW, saveView, viewKey } from './tableView';
import { confirmWith, customise, exportTable, openFilters, pickPeople, rowNote, toggleColumns } from './run/runPageTestKit';

// Ticking employees in the run's table (T-0197 part 2): payslips, one entry for many, facts in the row.
vi.setConfig({ testTimeout: 30_000 });

/** The table is remembered per membership: somebody is signed in. */
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]);
const PDF = '*/v1/payroll/runs/:runId/payslips/pdf';
const BULK = '*/v1/payroll/runs/:runId/entries/bulk';

const refusal = (status: number, code: string, details: Array<{ field: string; code: string }>) =>
  HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status });
const pdf = () => new HttpResponse(new Blob(['%PDF'], { type: 'application/pdf' }), { headers: { 'Content-Type': 'application/pdf' } });

async function setup(extra: RequestHandler[] = [], { count = 8, calculated = true } = {}) {
  const people = createPeopleDb({ count });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  if (calculated) await payrollApi.calculate(client, run.id);
  const slips = db.payslips.get(run.id) ?? [];
  const paid = people.employees.filter((employee) => employee.legal_entity_id === run.legal_entity_id && employee.status === 'ACTIVE');
  const name = (index: number) => paid[index]!.full_name_ar;
  const view = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
  // No boxes until somebody asks for them.
  await screen.findByRole('table');
  expect(screen.queryByRole('checkbox')).toBeNull();
  await pickPeople(view.user);
  await screen.findByRole('checkbox', { name: /^اختر كل الموظفين/ });
  return {
    ...view,
    db,
    run,
    slips,
    paid,
    name,
    tick: (index: number) => view.user.click(screen.getByRole('checkbox', { name: `اختر ${name(index)}` })),
    bar: () => screen.queryByRole('region', { name: 'الموظفون المحددون' }),
  };
}

let files: string[];
beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  // The columns of this file are the compact table's; the grouped one is tested in payRunTable.test.tsx (T-0235).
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

describe('payslips of a selection', () => {
  it('prints the ticked employees in one file, in the order of the table', async () => {
    const sent: unknown[] = [];
    const page = await setup([
      http.post(PDF, async ({ request }) => {
        sent.push(await request.json());
        return pdf();
      }),
    ]);
    expect(within(page.bar()!).getByText('اختر من الجدول الموظفين الذين تريد العمل عليهم.')).toBeInTheDocument();
    expect(within(page.bar()!).queryByRole('button', { name: /طباعة|أضف/ })).toBeNull();
    await page.tick(2);
    await page.tick(0);
    const bar = within(page.bar()!);
    expect(bar.getByText('موظفان محددان')).toBeInTheDocument();
    await page.user.click(bar.getByRole('button', { name: 'طباعة القسائم المحددة' }));
    expect(await bar.findByText('نُزّل ملف فيه قسيمتان. افتحه واطبعه.')).toBeInTheDocument();
    expect(bar.getByText(/على كل صفحة كلمة «مسودة»/)).toBeInTheDocument();
    expect(sent).toEqual([{ employee_ids: [page.paid[0]!.id, page.paid[2]!.id], language: 'AR' }]);
    expect(files).toEqual([`payslips-${page.run.month}-2.pdf`]);
    // Another selection: the old answer is gone.
    await page.tick(1);
    expect(bar.queryByText(/نُزّل ملف/)).toBeNull();
    // Leaving clears the choice: nobody stays chosen out of sight.
    await page.user.click(bar.getByRole('button', { name: 'إنهاء الاختيار' }));
    expect(page.bar()).toBeNull();
    expect(screen.queryByRole('checkbox')).toBeNull();
    await pickPeople(page.user);
    expect(screen.queryAllByRole('checkbox', { checked: true })).toEqual([]);
  });

  it('prints the whole run without a selection, and says what the file does not have yet', async () => {
    const sent: unknown[] = [];
    const page = await setup([
      http.post(PDF, async ({ request }) => {
        sent.push(await request.json());
        return pdf();
      }),
    ]);
    page.run.needs_recalculation = true;
    page.unmount();
    renderScreen(<PayrollRunPage runId={page.run.id} />, {
      client: createMockApiClient([http.post(PDF, pdf), ...createPeopleHandlers(page.db.people), ...createPayrollHandlers(page.db)]),
      permissions: READER,
    });
    await exportTable(page.user, /^طباعة كل قسائم المسير/);
    expect(await screen.findByText(/وهي ليست في هذه القسائم/)).toBeInTheDocument();
    expect(files).toEqual([`payslips-${page.run.month}-${page.slips.length}.pdf`]);
    expect(sent).toEqual([]);
  });

  it('says "busy" in words and keeps the selection for another try', async () => {
    const page = await setup([
      http.post(PDF, () => refusal(429, 'RATE_LIMITED', [{ field: 'employee_ids', code: 'BUSY' }]), { once: true }),
    ]);
    await page.tick(0);
    const bar = within(page.bar()!);
    await page.user.click(bar.getByRole('button', { name: 'طباعة القسائم المحددة' }));
    expect(await bar.findByRole('alert')).toHaveTextContent('يُجهَّز ملف قسائم آخر الآن');
    expect(files).toEqual([]);
    await page.user.click(bar.getByRole('button', { name: 'طباعة القسائم المحددة' }));
    expect(await bar.findByText(/نُزّل ملف فيه قسيمة واحدة/)).toBeInTheDocument();
    expect(bar.queryByRole('alert')).toBeNull();
  });

  it('names who has no payslip in the run, and a choice the server finds too large', async () => {
    const answers = [
      () => refusal(400, 'VALIDATION_FAILED', [{ field: 'employee_ids[1]', code: 'NOT_IN_RUN' }]),
      () => refusal(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'TOO_MANY' }]),
    ];
    const page = await setup([http.post(PDF, () => answers.shift()!())]);
    await page.tick(0);
    await page.tick(1);
    const bar = within(page.bar()!);
    await page.user.click(bar.getByRole('button', { name: 'طباعة القسائم المحددة' }));
    expect(await bar.findByRole('alert')).toHaveTextContent(page.name(1));
    await page.user.click(bar.getByRole('button', { name: 'طباعة القسائم المحددة' }));
    await waitFor(() => expect(bar.getByRole('alert')).toHaveTextContent('الملف الواحد يتسع لـ 200 قسيمة'));
  });

  it('says who of the ticked has no payslip, before the print (q452-3)', async () => {
    const sent: unknown[] = [];
    const page = await setup(
      [
        http.post(PDF, async ({ request }) => {
          sent.push(await request.json());
          return pdf();
        }),
      ],
      { calculated: false },
    );
    await page.tick(0);
    await page.tick(1);
    expect(within(page.bar()!).queryByText(/بلا قسيمة/)).toBeNull();
    // He leaves between the ticks and the calculation.
    page.paid[1]!.status = 'INACTIVE';
    await page.user.click(screen.getByRole('button', { name: 'احسب المسير' }));
    expect(await screen.findByText(`موظف واحد من المحددين بلا قسيمة في هذا المسير ولا تشمله الطباعة: ${page.name(1)}.`)).toBeInTheDocument();
    await page.user.click(within(page.bar()!).getByRole('button', { name: 'طباعة القسائم المحددة' }));
    expect(await screen.findByText('نُزّل ملف فيه قسيمة واحدة. افتحه واطبعه.')).toBeInTheDocument();
    expect(sent).toEqual([expect.objectContaining({ employee_ids: [page.paid[0]!.id] })]);
    // Only he is left ticked: there is nothing to print.
    await page.tick(0);
    expect(within(page.bar()!).queryByRole('button', { name: 'طباعة القسائم المحددة' })).toBeNull();
    expect(within(page.bar()!).getByText(/بلا قسيمة/)).toBeInTheDocument();
  });

  it('a run of more than 200 is printed in parts, each with its own people', async () => {
    const sent: Array<{ employee_ids?: string[] }> = [];
    const many = http.get('*/v1/payroll/runs/:runId/payslips', () => {
      const [first] = held.slips;
      const items = Array.from({ length: 230 }, (_, n) => ({ ...first!, id: `s${n}`, employee_id: `e${n}`, employee_code: `E${1000 + n}` }));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    });
    const held = { slips: [] as unknown as Awaited<ReturnType<typeof setup>>['slips'] };
    const base = await setup();
    held.slips = base.slips;
    base.unmount();
    const client = createMockApiClient([
      many,
      http.post(PDF, async ({ request }) => {
        sent.push((await request.json()) as { employee_ids?: string[] });
        return pdf();
      }),
      ...createPeopleHandlers(base.db.people),
      ...createPayrollHandlers(base.db),
    ]);
    const { user } = renderScreen(<PayrollRunPage runId={base.run.id} />, { client, permissions: READER });
    // By text: the role with a name would compute the names of 230 buttons on every try.
    await user.click(await screen.findByText('تصدير'));
    await user.click(await screen.findByText('طباعة كل قسائم المسير (230)'));
    // Nothing is sent only to be refused.
    expect(sent).toEqual([]);
    expect(screen.getByText(/والمطلوب 230/)).toBeInTheDocument();
    const part = screen.getByText('القسائم 201 إلى 230');
    await user.click(part);
    await waitFor(() => expect(part).toHaveTextContent('القسائم 201 إلى 230 (نُزّلت)'));
    expect(sent[0]!.employee_ids).toHaveLength(30);
    expect(sent[0]!.employee_ids![0]).toBe('e200');
    expect(files).toEqual([`payslips-${base.run.month}-30-part2.pdf`]);
  });

  it('cuts a list into files and finds the refused people by their place', () => {
    expect(payslipParts(['a', 'b', 'c'], 2)).toEqual([['a', 'b'], ['c']]);
    expect(payslipParts([], 2)).toEqual([]);
    const details = [
      { field: 'employee_ids[2]', code: 'NOT_IN_RUN' },
      { field: 'employee_ids[9]', code: 'NOT_IN_RUN' },
      { field: 'employee_ids', code: 'TOO_MANY' },
    ];
    expect(peopleAt(details, ['a', 'b', 'c'])).toEqual(['c']);
  });
});

describe('one entry for the ticked employees', () => {
  it('a deduction with one note for everybody ticked: the sum is said before, each cell shows it after', async () => {
    const page = await setup();
    await page.tick(0);
    await page.tick(1);
    await page.tick(2);
    await page.user.click(within(page.bar()!).getByRole('button', { name: /^أضف: خصم/ }));
    const dialog = within(await screen.findByRole('dialog', { name: 'خصم من رواتب 3 موظفين' }));
    await page.user.type(dialog.getByRole('combobox', { name: /^النوع/ }), 'كسر جهاز');
    await page.user.type(dialog.getByLabelText(/المبلغ بالريال/), '75');
    await page.user.type(dialog.getByLabelText(/^ملاحظة/), 'اتفاق مكتوب');
    expect(dialog.getByText(/يُحفظ لكل واحد من 3 موظفين/)).toHaveTextContent('المجموع 225.00 ر.س.');
    expect(dialog.getByText('أسماء الموظفين (3)').closest('details')).toHaveTextContent(page.name(2));
    await confirmWith(page.user, dialog, 'احفظ الخصم');
    expect(await screen.findByText('حُفظ البند لـ 3 موظفين.')).toBeInTheDocument();
    expect(page.db.entries.map(({ employee_id, amount, note }) => ({ employee_id, amount, note }))).toEqual(
      [0, 1, 2].map((n) => ({ employee_id: page.paid[n]!.id, amount: 7_500, note: 'اتفاق مكتوب' })),
    );
    expect(screen.getAllByText('+75.00')).toHaveLength(3);
    // The group is done: the bar to recalculate takes the place of the selection.
    expect(page.bar()).toBeNull();
    expect(await screen.findByText('لم يُحسب بعد: 3 بنود جديدة')).toBeInTheDocument();
  });

  it('somebody is not paid in this month: nobody gets it, he is named, and one button goes on without him', async () => {
    const sent: RunEntriesInput[] = [];
    const page = await setup([
      http.post(
        BULK,
        async ({ request }) => {
          sent.push((await request.json()) as RunEntriesInput);
          return refusal(400, 'VALIDATION_FAILED', [{ field: 'employee_ids[1]', code: 'NOT_IN_RUN' }]);
        },
        { once: true },
      ),
    ]);
    await page.tick(0);
    await page.tick(1);
    await page.user.click(within(page.bar()!).getByRole('button', { name: /^أضف: ساعات/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await page.user.type(dialog.getByLabelText(/ساعات العمل الإضافي/), '3');
    await confirmWith(page.user, dialog, 'احفظ الساعات');
    expect(await dialog.findByText(/لم يُحفظ البند لأحد/)).toHaveTextContent(page.name(1));
    expect(page.db.entries).toEqual([]);
    await page.user.click(dialog.getByRole('button', { name: 'أكمل دونهم (يبقى موظف واحد)' }));
    await confirmWith(page.user, dialog, 'احفظ الساعات');
    expect(await screen.findByText('حُفظ البند لموظف واحد.')).toBeInTheDocument();
    expect(sent[0]!.employee_ids).toHaveLength(2);
    expect(page.db.entries).toMatchObject([{ employee_id: page.paid[0]!.id, overtime_minutes: 180 }]);
  });

  it('an addition paid outside the run: neither the form nor what is said after it speaks of the net as if it entered', async () => {
    const page = await setup();
    await createMockApiClient(createPayrollHandlers(page.db)).PUT('/v1/payroll/pay-items/{kind}/{code}/setting', { params: { path: { kind: 'ADDITION', code: 'BONUS' } }, body: { expected_version: 0, enabled: true, payment_way: 'OUTSIDE_RUN' } });
    await page.tick(0);
    await page.tick(1);
    await page.user.click(within(page.bar()!).getByRole('button', { name: /^أضف: إضافة/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await page.user.type(dialog.getByRole('combobox', { name: /^النوع/ }), 'مكافأة');
    expect(await dialog.findByText(/يُسجَّل المبلغ ولا يدخل الصافي\.$/)).toBeInTheDocument();
    expect(dialog.queryByText(/بعد إعادة الحساب/)).toBeNull();
    await page.user.type(dialog.getByLabelText(/المبلغ بالريال/), '100');
    await confirmWith(page.user, dialog, 'احفظ الإضافة');
    expect(await screen.findByText('حُفظ البند لموظفَين. يُصرف يدويًا خارج المسير، ولا يدخل في الصافي.')).toBeInTheDocument();
    expect(page.db.entries.map(({ payment_way }) => payment_way)).toEqual(['OUTSIDE_RUN', 'OUTSIDE_RUN']);
  });

  it('an answer that was lost: the same key again, and everybody has the item once', async () => {
    let lose = true;
    const keys: unknown[] = [];
    const page = await setup([
      http.post(BULK, async ({ request }) => {
        keys.push(((await request.clone().json()) as RunEntriesInput).idempotency_key);
        if (!lose) return undefined;
        lose = false;
        // Stored on the server, but the answer never arrives.
        const inner = createMockApiClient(createPayrollHandlers(page.db));
        await payrollApi.addEntries(inner, page.run.id, (await request.json()) as RunEntriesInput);
        return HttpResponse.error();
      }),
    ]);
    await page.tick(0);
    await page.tick(1);
    await page.user.click(within(page.bar()!).getByRole('button', { name: /^أضف: ساعات/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await page.user.type(dialog.getByLabelText(/ساعات العمل الإضافي/), '2');
    await confirmWith(page.user, dialog, 'احفظ الساعات');
    expect(await dialog.findByText(/لن يتكرر البند/)).toBeInTheDocument();
    await confirmWith(page.user, dialog, 'احفظ الساعات');
    expect(await screen.findByText('حُفظ البند لموظفَين.')).toBeInTheDocument();
    expect(keys[0]).toBe(keys[1]);
    expect(page.db.entries).toHaveLength(2);
  });

  it('changed after a lost answer: the server refuses the key, and the form says where to look', async () => {
    const page = await setup([http.post(BULK, () => refusal(409, 'CONFLICT', [{ field: 'idempotency_key', code: 'KEY_REUSED' }]))]);
    await page.tick(0);
    await page.user.click(within(page.bar()!).getByRole('button', { name: /^أضف: ساعات/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await page.user.type(dialog.getByLabelText(/ساعات العمل الإضافي/), '2');
    await confirmWith(page.user, dialog, 'احفظ الساعات');
    expect(await dialog.findByText(/حُفظ هذا البند من محاولة سابقة/)).toBeInTheDocument();
  });

  it('works before the first calculation too; there is nothing to print then', async () => {
    const page = await setup([], { calculated: false });
    await page.user.click(screen.getByRole('checkbox', { name: 'اختر كل الموظفين الظاهرين (5)' }));
    const bar = within(page.bar()!);
    expect(bar.getByText('5 موظفين محددين')).toBeInTheDocument();
    expect(bar.queryByRole('button', { name: /طباعة/ })).toBeNull();
    await page.user.click(bar.getByRole('button', { name: /^أضف: إضافة/ }));
    const dialog = within(await screen.findByRole('dialog', { name: 'إضافة إلى رواتب 5 موظفين' }));
    await page.user.type(dialog.getByRole('combobox', { name: /^النوع/ }), 'مكافأة');
    await page.user.type(dialog.getByLabelText(/المبلغ بالريال/), '100');
    await confirmWith(page.user, dialog, 'احفظ الإضافة');
    await waitFor(() => expect(screen.getAllByText('+100.00')).toHaveLength(5));
  });
});

describe('who is ticked', () => {
  it('the search keeps the ticks and says how many it hides; the box on top ticks only who is shown', async () => {
    const page = await setup();
    await page.tick(0);
    const search = screen.getByRole('searchbox', { name: 'ابحث بالاسم أو الرقم الوظيفي أو القسم أو المسمى أو رقم الهوية أو الإقامة' });
    await page.user.type(search, page.slips[1]!.employee_code);
    expect(within(page.bar()!).getByText(/^منهم واحد ليس في الجدول الظاهر أمامك/)).toBeInTheDocument();
    await page.user.click(screen.getByRole('checkbox', { name: 'اختر كل الموظفين الظاهرين (1)' }));
    expect(within(page.bar()!).getByText('موظفان محددان')).toBeInTheDocument();
    await page.user.clear(search);
    const all = screen.getByRole<HTMLInputElement>('checkbox', { name: 'اختر كل الموظفين الظاهرين (5)' });
    expect(all).not.toBeChecked();
    expect(all.indeterminate).toBe(true);
  });

  it('a run that is closed offers printing only', async () => {
    const page = await setup();
    page.run.status = 'LOCKED';
    page.unmount();
    const { user } = renderScreen(<PayrollRunPage runId={page.run.id} />, {
      client: createMockApiClient([...createPeopleHandlers(page.db.people), ...createPayrollHandlers(page.db)]),
      permissions: HR,
    });
    await screen.findByRole('table');
    await pickPeople(user);
    await screen.findByRole('checkbox', { name: /^اختر كل الموظفين/ });
    await page.tick(0);
    const bar = within(page.bar()!);
    expect(bar.queryByRole('button', { name: /^أضف/ })).toBeNull();
    await page.user.click(bar.getByRole('button', { name: 'طباعة القسائم المحددة' }));
    expect(await bar.findByText(/نُزّل ملف فيه قسيمة واحدة/)).toBeInTheDocument();
    expect(bar.queryByText(/مسودة/)).toBeNull();
  });
});

describe('facts in the row', () => {
  it('the department stands under the name; as a column it moves there, and the choice is remembered', async () => {
    const page = await setup();
    const unit = page.db.people.orgUnits.find((one) => one.id === page.paid[0]!.org_unit_id)!.name_ar;
    const row = () => within(screen.getByRole('row', { name: new RegExp(page.name(0)) }));
    expect(row().getByRole('rowheader')).toHaveTextContent(unit);
    await toggleColumns(page.user, 'القسم', 'طريقة الدفع');
    expect(screen.getByRole('columnheader', { name: 'القسم' })).toBeInTheDocument();
    expect(row().getByRole('cell', { name: unit })).toBeInTheDocument();
    expect(row().getByRole('cell', { name: 'تحويل بنكي' })).toBeInTheDocument();
    expect(screen.getAllByRole('cell', { name: 'لا حساب بنكي مسجل' }).length).toBeGreaterThan(0);
    expect(row().getByRole('rowheader')).not.toHaveTextContent(unit);
    // Every row has the same number of cells, the total too.
    const widths = within(screen.getByRole('table')).getAllByRole('row').map((one) => one.children.length);
    expect(new Set(widths).size).toBe(1);
    expect(JSON.parse(window.localStorage.getItem(viewKey('member-1'))!).columns.slice(0, 3)).toEqual(['department', 'payment', 'basic']);
  });

  it('on a phone there are no columns to choose: the facts stay under the name, with a missing bank account', async () => {
    saveView('member-1', { ...DEFAULT_VIEW, layout: 'compact', columns: ['department', 'payment'], sort: null });
    vi.mocked(window.matchMedia).mockImplementation(
      (query) => ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
    );
    const page = await setup();
    const unit = page.db.people.orgUnits.find((one) => one.id === page.paid[0]!.org_unit_id)!.name_ar;
    expect(screen.queryByRole('button', { name: 'تخصيص العرض' })).toBeNull();
    expect(screen.queryByRole('columnheader', { name: 'القسم' })).toBeNull();
    const head = within(screen.getByRole('row', { name: new RegExp(page.name(0)) })).getByRole('rowheader');
    expect(head).toHaveTextContent(unit);
    expect(head).not.toHaveTextContent('تحويل بنكي');
    const noAccount = page.paid.findIndex((one) => !one.iban);
    expect(await rowNote(page.user, screen.getByRole('row', { name: new RegExp(page.name(noAccount)) }))).toHaveTextContent(/آيبان|لا حساب بنكي مسجل/);
  });

  it('a server without the facts and the days: nothing to filter by, and only the amounts are columns', async () => {
    const page = await setup();
    page.unmount();
    const bare = http.get('*/v1/payroll/runs/:runId/payslips', () =>
      HttpResponse.json({ items: page.slips.map((slip) => ({ ...slip, work_days: undefined })), page: { has_more: false, next_cursor: null } }),
    );
    renderScreen(<PayrollRunPage runId={page.run.id} />, {
      client: createMockApiClient([bare, ...createPeopleHandlers(page.db.people), ...createPayrollHandlers(page.db)]),
      permissions: HR,
    });
    await customise(page.user);
    expect(screen.queryByRole('checkbox', { name: 'القسم' })).toBeNull();
    await page.user.keyboard('{Escape}');
    // The filter keeps what it can tell: changed, with warnings; no facts to choose from.
    const filters = await openFilters(page.user);
    expect(filters.getByRole('checkbox', { name: 'المتغيّر عن الشهر السابق فقط' })).toBeInTheDocument();
    expect(filters.queryByRole('group')).toBeNull();
  });
});
