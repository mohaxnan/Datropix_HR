import { todayCivilDate } from '@datropix/date-utils';
import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, approveRun, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from './paths';
import { PayrollRunPage, lockRefusalOf } from './PayrollRunPage';
import { PayrollRunsPage } from './PayrollRunsPage';
import { PayslipPage } from './PayslipPage';
import { PayTab } from './PayTab';

// Screen flows with many mocked calls: more than the 5 s default on a busy machine.
vi.setConfig({ testTimeout: 20_000 });

const THIS_MONTH = monthOf(todayCivilDate());
const ALL_CODES = [
  PERMISSION.employeeRead,
  PERMISSION.payrollRunRead,
  PERMISSION.payrollRunManage,
  PERMISSION.payrollRunLock,
  PERMISSION.payrollRunExport,
  PERMISSION.payrollComponentManage,
];
const ALL = grantedPermissions(ALL_CODES);

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db: PayrollDb = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { client, db, people };
}

const currentRun = (db: PayrollDb) => db.runs.find((run) => run.month === THIS_MONTH)!;

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('Payroll runs list', () => {
  it('lists the runs in Arabic with status and totals', async () => {
    const { client } = mockApi();
    renderScreen(<PayrollRunsPage />, { client, permissions: ALL });
    expect(await screen.findByRole('heading', { level: 1, name: 'مسيرات الرواتب' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'مسيرات الرواتب' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(2);
    // Newest month first: this month's draft, then last month's locked run with its net.
    expect(within(rows[0]!).getByText('مسودة')).toBeInTheDocument();
    expect(within(rows[1]!).getByText('مقفل')).toBeInTheDocument();
    expect(within(rows[1]!).getAllByText(/^\d{1,3}(,\d{3})*\.\d{2}$/).length).toBeGreaterThanOrEqual(2);
  });

  it('refuses a second run for the same entity and month, then creates a new one', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<PayrollRunsPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'New run' }));
    const dialog = await screen.findByRole('dialog', { name: 'New payroll run' });
    await waitFor(() => expect(within(dialog).getByLabelText(/Legal entity/)).toHaveValue(db.runs[0]!.legal_entity_id));
    await user.click(within(dialog).getByRole('button', { name: 'Create run' }));
    expect(await within(dialog).findByText(/already has a run for this month/)).toBeInTheDocument();

    const month = within(dialog).getByLabelText(/Month/);
    await user.clear(month);
    await user.type(month, shiftMonth(THIS_MONTH, -2));
    await user.click(within(dialog).getByRole('button', { name: 'Create run' }));
    await waitFor(() => expect(db.runs).toHaveLength(3));
    expect(window.location.pathname).toBe(PAYROLL_PATHS.run(db.runs[2]!.id));
  });

  it('shows the denied state on 403', async () => {
    const { client } = mockApi([
      http.get('*/v1/payroll/runs', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    renderScreen(<PayrollRunsPage />, { client });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});

describe('Payroll run', () => {
  it('adds overtime, calculates, and highlights the change from last month', async () => {
    const { client, db, people } = mockApi();
    const run = currentRun(db);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL });
    expect(await screen.findByText(/لم يُحسب المسير بعد\. أضف/)).toBeInTheDocument();

    // One-off overtime for the first employee.
    await user.click(screen.getByRole('button', { name: 'الإضافات والحسميات والعمل الإضافي' }));
    await user.click(await screen.findByRole('button', { name: 'إضافة بند' }));
    const dialog = await screen.findByRole('dialog', { name: 'إضافة بند لهذا الشهر' });
    const first = people.employees[0]!;
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(2));
    await user.selectOptions(within(dialog).getByLabelText(/الموظف/), first.id);
    await user.selectOptions(within(dialog).getByLabelText(/^البند/), 'OVERTIME');
    // Overtime has no type to choose.
    expect(within(dialog).queryByLabelText(/^النوع/)).toBeNull();
    await user.type(within(dialog).getByLabelText(/ساعات العمل الإضافي/), '2:30');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('2:30 ساعة')).toBeInTheDocument();
    expect(db.entries[0]).toMatchObject({ kind: 'OVERTIME', overtime_minutes: 150, amount: null });

    await user.click(screen.getByRole('button', { name: 'احسب المسير' }));
    expect(await screen.findByText('حُسب المسير. راجع الأرقام.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'الموظفون' }));
    const table = await screen.findByRole('table', { name: 'رواتب الموظفين في هذا المسير (ر.س)' });
    // 5 active employees in the first legal entity + the total row.
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 5 + 1);
    const raised = within(table).getByRole('row', { name: new RegExp(people.employees[1]!.full_name_ar) });
    expect(within(raised).getByText('+300.00')).toBeInTheDocument();
    const withOvertime = within(table).getByRole('row', { name: new RegExp(first.full_name_ar) });
    expect(within(withOvertime).queryByText('0.00')).not.toBeNull(); // GOSI etc. columns render
    expect(screen.getByText(/في المسير موظف واحد لديه تنبيهات\. راجعه/)).toBeInTheDocument();

    await user.click(screen.getByRole('checkbox', { name: 'المتغيّر عن الشهر السابق فقط' }));
    // Overtime (employee 1) and the phone allowance (employee 2) changed.
    expect(screen.getByText('يظهر 2 من 5 موظف')).toBeInTheDocument();
  });

  it('saves a deduction by its Arabic type, "other" needs the note, and the name shows in the table and the payslip (T-0167)', async () => {
    const { client, db, people } = mockApi();
    const run = currentRun(db);
    const page = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL });
    const { user } = page;
    await user.click(await screen.findByRole('button', { name: 'الإضافات والحسميات والعمل الإضافي' }));
    const first = people.employees[0]!;

    // A deduction: choose the kind, then a type from the short list (no English code to type).
    await user.click(await screen.findByRole('button', { name: 'إضافة بند' }));
    let dialog = await screen.findByRole('dialog', { name: 'إضافة بند لهذا الشهر' });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(2));
    expect(within(dialog).queryByLabelText(/الرمز/)).toBeNull();
    await user.selectOptions(within(dialog).getByLabelText(/الموظف/), first.id);
    await user.selectOptions(within(dialog).getByLabelText(/^البند/), 'DEDUCTION');
    const type = within(dialog).getByLabelText(/^النوع/);
    await user.click(type);
    const offered = within(dialog).getByRole('listbox', { name: 'الأسماء المقترحة' });
    expect(within(offered).getAllByRole('option').map((option) => option.textContent.trim())).toEqual([
      'استرداد سلفة على الراتب',
      'تلف أو فقدان عهدة',
      'مخالفة مرورية',
      'فاتورة هاتف',
      'استرداد مبلغ صُرف بالزيادة سابقًا',
      'حسم آخر',
    ]);
    await user.type(within(dialog).getByLabelText(/المبلغ بالريال/), '150');
    // No type → asked for one, nothing sent.
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(dialog).findByText('هذا الحقل مطلوب.')).toBeInTheDocument();
    expect(db.entries).toHaveLength(0);
    await user.click(type);
    await user.click(within(dialog).getByRole('option', { name: 'مخالفة مرورية' }));
    expect(type).toHaveValue('مخالفة مرورية');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    const table = await screen.findByRole('table', { name: 'الإضافات والحسميات والعمل الإضافي لهذا الشهر' });
    expect(within(table).getByText('مخالفة مرورية')).toBeInTheDocument();
    expect(within(table).queryByText('TRAFFIC_FINE')).toBeNull();
    expect(db.entries[0]).toMatchObject({ kind: 'DEDUCTION', code: 'TRAFFIC_FINE', amount: 15_000, note: null });

    // "Other" without a note is refused on the form; with it, it saves.
    await user.click(screen.getByRole('button', { name: 'إضافة بند' }));
    dialog = await screen.findByRole('dialog', { name: 'إضافة بند لهذا الشهر' });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(2));
    await user.selectOptions(within(dialog).getByLabelText(/الموظف/), first.id);
    await user.type(within(dialog).getByLabelText(/^النوع/), 'إضافة أخرى');
    await user.type(within(dialog).getByLabelText(/المبلغ بالريال/), '200');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(dialog).findByText('اكتب في الملاحظة ما هذا البند، لأنك اخترت «أخرى».')).toBeInTheDocument();
    expect(db.entries).toHaveLength(1);
    await user.type(within(dialog).getByLabelText(/ملاحظة/), 'بدل زي');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await within(table).findByText('إضافة أخرى')).toBeInTheDocument();
    expect(db.entries[1]).toMatchObject({ kind: 'ADDITION', code: 'OTHER_ADDITION', note: 'بدل زي' });

    // After the calculation the employee's payslip from this run names both lines.
    await user.click(screen.getByRole('button', { name: 'احسب المسير' }));
    expect(await screen.findByText('حُسب المسير. راجع الأرقام.')).toBeInTheDocument();
    page.unmount();
    const { unmount } = renderScreen(<PayslipPage runId={run.id} employeeId={first.id} />, { client });
    const earnings = await screen.findByRole('table', { name: 'الاستحقاقات' });
    expect(within(earnings).getByRole('rowheader', { name: 'إضافة أخرى' })).toBeInTheDocument();
    const deductions = screen.getByRole('table', { name: 'الحسميات' });
    expect(within(deductions).getByRole('rowheader', { name: 'مخالفة مرورية' })).toBeInTheDocument();
    // The HR note is not on the payslip.
    expect(screen.queryByText('بدل زي')).toBeNull();
    unmount();
  });

  it('the mock gives an empty code the "other" code, as the server does (T-0167)', async () => {
    const { client, db, people } = mockApi();
    const run = currentRun(db);
    const post = (kind: 'ADDITION' | 'DEDUCTION', code: string | null) =>
      client.POST('/v1/payroll/runs/{run_id}/entries', {
        params: { path: { run_id: run.id } },
        body: { employee_id: people.employees[0]!.id, kind, code, amount: 100, overtime_minutes: null, note: 'Uniform' },
      });
    expect((await post('DEDUCTION', null)).data?.code).toBe('OTHER_DEDUCTION');
    expect((await post('ADDITION', '')).data?.code).toBe('OTHER_ADDITION');
    expect((await post('ADDITION', 'bonus')).response.status).toBe(400);
  });

  it('links to the payroll report of this run for holders of the report permission', async () => {
    const { client, db } = mockApi();
    const locked = db.runs.find((run) => run.status === 'LOCKED')!;
    const { unmount } = renderScreen(<PayrollRunPage runId={locked.id} />, {
      client,
      permissions: grantedPermissions([...ALL_CODES, 'reports.payroll.read']),
    });
    const link = await screen.findByRole('link', { name: /تقرير المسير/ });
    expect(link).toHaveAttribute('href', `/reports/payroll?entity=${locked.legal_entity_id}&run=${locked.id}`);
    unmount();
    renderScreen(<PayrollRunPage runId={locked.id} />, { client, permissions: ALL });
    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /تقرير المسير/ })).toBeNull();
  });

  it('a lock refused because an objection changed says who and offers the recalculation (T-0140)', async () => {
    const refusal = http.post('*/v1/payroll/runs/:runId/lock', () =>
      HttpResponse.json(
        {
          error: {
            code: 'CONFLICT',
            message: 'changed',
            request_id: 'req-1',
            details: [
              { field: 'run', code: 'PENALTIES_CHANGED' },
              { field: 'employee:EMP-0004', code: 'OBJECTION_CHANGED' },
              { field: 'employee:EMP-0007', code: 'OBJECTION_CHANGED' },
            ],
          },
        },
        { status: 409 },
      ),
    );
    const { client, db } = mockApi([refusal]);
    const run = currentRun(db);
    approveRun(db, run.id);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Lock run' }));
    const confirm = await screen.findByRole('dialog', { name: 'Lock this run?' });
    await user.click(within(confirm).getByRole('button', { name: 'Yes, lock the run' }));
    const message = await screen.findByText(/^Not locked: an objection to a penalty changed/);
    expect(message).toHaveTextContent('Employees affected: EMP-0004, EMP-0007.');
    expect(screen.queryByRole('dialog', { name: 'Lock this run?' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Recalculate now' })).toBeInTheDocument();
  });

  it('a lock refused because a loan changed says who, and the page shows the run back at Calculated (T-0165)', async () => {
    const held: { db?: PayrollDb } = {};
    // The server puts the run back to CALCULATED and answers 409 LOANS_CHANGED (payroll/src/runs.rs).
    const refusal = http.post('*/v1/payroll/runs/:runId/lock', ({ params }) => {
      held.db!.runs.find((candidate) => candidate.id === params.runId)!.status = 'CALCULATED';
      return HttpResponse.json(
        {
          error: {
            code: 'CONFLICT',
            message: 'changed',
            request_id: 'req-2',
            details: [
              { field: 'run', code: 'LOANS_CHANGED' },
              { field: 'employee:EMP-0002', code: 'LOAN_CHANGED' },
            ],
          },
        },
        { status: 409 },
      );
    });
    const api = mockApi([refusal]);
    held.db = api.db;
    const run = currentRun(api.db);
    approveRun(api.db, run.id);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Lock run' }));
    const confirm = await screen.findByRole('dialog', { name: 'Lock this run?' });
    await user.click(within(confirm).getByRole('button', { name: 'Yes, lock the run' }));
    const message = await screen.findByText(/^Not locked: a loan installment changed after this run was calculated/);
    expect(message).toHaveTextContent('Employees affected: EMP-0002. Recalculate the run, send it for approval again, then lock it.');
    expect(screen.queryByText(/an objection to a penalty changed/)).toBeNull();
    // The run's real status, without a manual reload: CALCULATED actions, no lock.
    expect(await screen.findByRole('button', { name: 'Reviewed — send for approval' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Lock run' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Recalculate now' })).toBeInTheDocument();
  });

  it('reads both lock refusals from one 409, and nothing else', () => {
    const failure = (details: Array<{ field: string; code: string }>): ApiFailure => ({ kind: 'error', code: 'CONFLICT', requestId: null, details });
    expect(
      lockRefusalOf(
        failure([
          { field: 'run', code: 'PENALTIES_CHANGED' },
          { field: 'employee:EMP-0004', code: 'OBJECTION_CHANGED' },
          { field: 'run', code: 'LOANS_CHANGED' },
          { field: 'employee:EMP-0002', code: 'LOAN_CHANGED' },
          { field: 'employee:EMP-0003', code: 'LOAN_CHANGED' },
        ]),
      ),
    ).toEqual({ penalties: ['EMP-0004'], loans: ['EMP-0002', 'EMP-0003'] });
    expect(lockRefusalOf(failure([{ field: 'run', code: 'LOANS_CHANGED' }]))).toEqual({ penalties: null, loans: [] });
    expect(lockRefusalOf(failure([{ field: 'employee:EMP-0002', code: 'LOAN_CHANGED' }]))).toBeNull();
    expect(lockRefusalOf(failure([{ field: 'month', code: 'PAYROLL_BUSY' }]))).toBeNull();
  });

  it('sends for approval, locks after a confirm, and downloads the WPS file', async () => {
    const { client, db } = mockApi();
    const run = currentRun(db);
    const create = vi.fn(() => 'blob:wps');
    Object.assign(URL, { createObjectURL: create, revokeObjectURL: vi.fn() });
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
    const { user, unmount } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Calculate run' }));
    // Sending cannot be taken back here: it asks first, with the figures (T-0184).
    await user.click(await screen.findByRole('button', { name: 'Reviewed — send for approval' }));
    let sending = await screen.findByRole('dialog', { name: 'Send this run for approval?' });
    expect(within(sending).getByText(/can't be edited or recalculated/)).toBeInTheDocument();
    expect(within(sending).getByText('Employees').nextElementSibling).toHaveTextContent('5');
    await user.click(within(sending).getByRole('button', { name: 'Cancel' }));
    expect(run.status).toBe('CALCULATED');
    await user.click(screen.getByRole('button', { name: 'Reviewed — send for approval' }));
    sending = await screen.findByRole('dialog', { name: 'Send this run for approval?' });
    await user.click(within(sending).getByRole('button', { name: 'Yes, send for approval' }));
    expect(await screen.findByText('The run was sent for approval.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open the approval request' })).toHaveAttribute('href', `/requests/${run.approval_request_id}`);
    expect(screen.queryByRole('button', { name: 'Recalculate' })).toBeNull();
    unmount();

    approveRun(db, run.id);
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Lock run' }));
    const confirm = await screen.findByRole('dialog', { name: 'Lock this run?' });
    expect(within(confirm).getByText(/can't be undone/)).toBeInTheDocument();
    await user.click(within(confirm).getByRole('button', { name: 'Yes, lock the run' }));
    expect(await screen.findByText('The run was locked.')).toBeInTheDocument();
    expect(db.runs.find((candidate) => candidate.id === run.id)!.status).toBe('LOCKED');

    await user.click(screen.getByRole('button', { name: 'Download WPS file' }));
    expect(await screen.findByText(/WPS file downloaded: 4 employee/)).toBeInTheDocument();
    expect(screen.getByText(/no IBAN/)).toBeInTheDocument();
    expect(create).toHaveBeenCalledTimes(1);
    expect(click).toHaveBeenCalled();
  });

  it('shows what the legal caps carry to next month, with the reason in plain Arabic', async () => {
    const { client, db, people } = mockApi();
    const run = currentRun(db);
    const capped = people.employees[0]!;
    db.carried.set(capped.id, [
      { code: 'DISCIPLINARY_DEDUCTION', amount: 15_000, reason: 'ART_70_MONTHLY_PENALTY_CAP' },
      { code: 'LOAN_INSTALLMENT', amount: 50_000, reason: 'ART_93_HALF_WAGE_CAP' },
    ]);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'احسب المسير' }));
    expect(await screen.findByText('حُسب المسير. راجع الأرقام.')).toBeInTheDocument();
    expect(screen.getByText(/لدى موظف واحد مبالغ لم تُحسم هذا الشهر بسبب الحدود النظامية/)).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'رواتب الموظفين في هذا المسير (ر.س)' });
    const row = within(table).getByRole('row', { name: new RegExp(capped.full_name_ar) });
    expect(within(row).getByText(/يُرحَّل للشهر القادم/)).toHaveTextContent(
      'يُرحَّل للشهر القادم 650.00 ر.س — حد الجزاءات الشهري (المادة 70)، حد نصف الأجر (المادة 93)',
    );
    expect(within(row).getByText('تنبيهان')).toBeInTheDocument();
    // Three warnings, two people (he has two, a colleague has one): the run counts people (T-0187).
    expect(screen.getByText(/في المسير موظفان لديهما تنبيهات/)).toBeInTheDocument();
    const other = within(table).getByRole('row', { name: new RegExp(people.employees[1]!.full_name_ar) });
    expect(within(other).queryByText(/يُرحَّل/)).toBeNull();
  });

  it('hides the actions the user may not take', async () => {
    const { client, db } = mockApi();
    renderScreen(<PayrollRunPage runId={currentRun(db).id} />, {
      client,
      permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead]),
    });
    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'احسب المسير' })).toBeNull();
  });
});

describe('what the Owner met on the demo (T-0184)', () => {
  it('a locked run does not ask for a review before sending', async () => {
    const { client, db } = mockApi();
    const locked = db.runs.find((run) => run.status === 'LOCKED')!;
    locked.warning_count = 3;
    renderScreen(<PayrollRunPage runId={locked.id} />, { client, permissions: ALL });
    expect(await screen.findByText('في المسير 3 موظفين لديهم تنبيهات، وأسماؤهم معلَّمة في جدول المسير.')).toBeInTheDocument();
    expect(screen.queryByText(/قبل الإرسال/)).toBeNull();
  });

  it('nobody is "new" when there was no run last month; later only who joined in this month', async () => {
    const { client, db, people } = mockApi();
    const run = currentRun(db);
    // The first run of the company.
    const first = db.runs.find((candidate) => candidate.status === 'LOCKED')!;
    const page = renderScreen(<PayrollRunPage runId={first.id} />, { client, permissions: ALL });
    await screen.findByRole('table', { name: /رواتب الموظفين/ });
    await waitFor(() => expect(screen.getByText(/لا يوجد مسير/)).toBeInTheDocument());
    expect(screen.queryByText('جديد هذا الشهر')).toBeNull();
    page.unmount();

    // Two people without a payslip last month: one joined now, one only was not in that run.
    const [joined, returned] = people.employees;
    joined!.hire_date = `${THIS_MONTH}-01`;
    returned!.hire_date = '2024-01-01';
    db.payslips.set(
      first.id,
      db.payslips.get(first.id)!.filter((slip) => ![joined!.id, returned!.id].includes(slip.employee_id)),
    );
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'احسب المسير' }));
    const table = await screen.findByRole('table', { name: /رواتب الموظفين/ });
    const row = (name: string) => within(within(table).getByRole('row', { name: new RegExp(name) }));
    expect(await row(joined!.full_name_ar).findByText('جديد هذا الشهر')).toBeInTheDocument();
    expect(row(returned!.full_name_ar).getByText('ليس في مسير الشهر السابق')).toBeInTheDocument();
  });

  it('says the net beside the name too, for a phone where the net column is off the screen', async () => {
    const { client, db } = mockApi();
    const locked = db.runs.find((run) => run.status === 'LOCKED')!;
    const list = renderScreen(<PayrollRunsPage />, { client, permissions: ALL });
    const header = (await screen.findAllByRole('rowheader')).find((cell) => within(cell).queryByText(/^الصافي/))!;
    expect(within(header).getByText(/^الصافي/)).toHaveClass('md:hidden');
    list.unmount();
    renderScreen(<PayrollRunPage runId={locked.id} />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: /رواتب الموظفين/ });
    expect(within(table).getAllByText(/^الصافي/, { selector: 'span' })).toHaveLength(5);
  });

  it('"required" goes away when the field is filled, not at the next save', async () => {
    const { client, db, people } = mockApi();
    const { user } = renderScreen(<PayrollRunPage runId={currentRun(db).id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'الإضافات والحسميات والعمل الإضافي' }));
    await user.click(await screen.findByRole('button', { name: 'إضافة بند' }));
    const dialog = await screen.findByRole('dialog', { name: 'إضافة بند لهذا الشهر' });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(2));
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    const employee = within(dialog).getByLabelText(/الموظف/);
    const amount = within(dialog).getByLabelText(/المبلغ/);
    expect(employee).toBeInvalid();
    expect(amount).toBeInvalid();
    await user.selectOptions(employee, people.employees[0]!.id);
    expect(employee).toBeValid();
    expect(amount).toBeInvalid();
    await user.type(amount, '100');
    expect(amount).toBeValid();
  });
});

describe('Payslip', () => {
  it('shows the lines in Arabic and prints', async () => {
    const { client, db, people } = mockApi();
    const previous = db.runs.find((run) => run.status === 'LOCKED')!;
    const employee = people.employees[0]!;
    const print = vi.spyOn(window, 'print').mockImplementation(() => undefined);
    const { user } = renderScreen(<PayslipPage runId={previous.id} employeeId={employee.id} />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: /قسيمة راتب/ })).toBeInTheDocument();
    const earnings = screen.getByRole('table', { name: 'الاستحقاقات' });
    expect(within(earnings).getByRole('rowheader', { name: 'الراتب الأساسي' })).toBeInTheDocument();
    expect(within(earnings).getByRole('rowheader', { name: 'بدل النقل' })).toBeInTheDocument();
    const deductions = screen.getByRole('table', { name: 'الحسميات' });
    expect(within(deductions).getByText(/التأمينات الاجتماعية \(حصة الموظف\)/)).toBeInTheDocument();
    expect(within(deductions).getByText(/نسبة 9\.75٪/)).toBeInTheDocument();
    expect(screen.getByText('صافي الراتب')).toBeInTheDocument();
    expect(screen.queryByText(/مبدئية/)).toBeNull();
    await user.click(screen.getByRole('button', { name: 'طباعة' }));
    expect(print).toHaveBeenCalled();
    // Nothing carried → no carried section.
    expect(screen.queryByRole('table', { name: 'مبالغ مُرحَّلة إلى الشهر القادم' })).toBeNull();
  });

  it('names loan and penalty lines like the PDF, and an older free code readable (T-0167)', async () => {
    const { client, db, people } = mockApi();
    const previous = db.runs.find((run) => run.status === 'LOCKED')!;
    const employee = people.employees[0]!;
    const slip = db.payslips.get(previous.id)!.find((candidate) => candidate.employee_id === employee.id)!;
    const deduction = (code: string) => ({ code, kind: 'DEDUCTION' as const, amount: 1_000, quantity: null, unit: null, rate_bp: null });
    slip.lines.push(deduction('LOAN_INSTALLMENT'), deduction('DISCIPLINARY_DEDUCTION'), deduction('ADVANCE_RECOVERY'), deduction('OLD_FREE_CODE'));
    renderScreen(<PayslipPage runId={previous.id} employeeId={employee.id} />, { client });
    const deductions = await screen.findByRole('table', { name: 'الحسميات' });
    for (const name of ['قسط سلفة', 'جزاء تأديبي', 'استرداد سلفة على الراتب', 'OLD FREE CODE']) {
      expect(within(deductions).getByRole('rowheader', { name })).toBeInTheDocument();
    }
    expect(within(deductions).queryByText('LOAN_INSTALLMENT')).toBeNull();
  });

  it('shows sick days with the share deducted, and attendance that was not deducted as a warning (T-0169)', async () => {
    const { client, db, people } = mockApi();
    const previous = db.runs.find((run) => run.status === 'LOCKED')!;
    const employee = people.employees[0]!;
    const slip = db.payslips.get(previous.id)!.find((candidate) => candidate.employee_id === employee.id)!;
    const sick = (quantity: number, rate_bp: number, amount: number) => ({ code: 'SICK_LEAVE_REDUCED', kind: 'DEDUCTION' as const, amount, quantity, unit: 'DAYS' as const, rate_bp });
    slip.lines.push(sick(6, 2_500, 45_000), sick(2, 10_000, 60_000));
    Object.assign(slip.facts, { early_leave_minutes: 120, short_minutes: 45, missing_punch_days: 3 });
    slip.warnings = ['ATTENDANCE_NOT_PRICED'];
    const payslip = renderScreen(<PayslipPage runId={previous.id} employeeId={employee.id} />, { client });
    const deductions = await screen.findByRole('table', { name: 'الحسميات' });
    const partly = within(deductions).getByRole('row', { name: /حسم الإجازة المرضية.*25\.00/ });
    expect(partly).toHaveTextContent('6 أيام');
    expect(partly).toHaveTextContent('450.00');
    expect(within(deductions).getByRole('row', { name: /حسم الإجازة المرضية.*100\.00/ })).toHaveTextContent('600.00');
    expect(screen.getByText(/في الحضور ما لم يُحسم من الراتب/)).toHaveTextContent(/120.*45.*3/);
    payslip.unmount();

    renderScreen(<PayrollRunPage runId={previous.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText(/Attendance recorded but not deducted\. Employees: 1\./)).toHaveTextContent(
      'Early leave: 120 min. Short hours: 45 min. Days with a missing punch: 3.',
    );
  });

  it('lists the amounts carried to next month with the reason (printed too)', async () => {
    const { client, db, people } = mockApi();
    const previous = db.runs.find((run) => run.status === 'LOCKED')!;
    const employee = people.employees[0]!;
    const slip = db.payslips.get(previous.id)!.find((candidate) => candidate.employee_id === employee.id)!;
    slip.facts.carried_forward = [{ code: 'SUSPENSION_UNPAID', amount: 30_000, reason: 'ART_70_MONTHLY_PENALTY_CAP' }];
    renderScreen(<PayslipPage runId={previous.id} employeeId={employee.id} />, { client, locale: 'en' });
    const carried = await screen.findByRole('table', { name: 'Amounts carried to next month' });
    const row = within(carried).getByRole('row', { name: /Unpaid suspension/ });
    expect(within(row).getByText('Monthly penalty cap (Art. 70)')).toBeInTheDocument();
    expect(within(row).getByText('300.00')).toBeInTheDocument();
    expect(screen.getByText(/penalties deducted in a month may not exceed five days’ wage/)).toBeInTheDocument();
    expect(carried.closest('section')).not.toHaveClass('print:hidden');
  });
});

describe('Pay tab', () => {
  it('a late focus after a failed save does not pull the typing into the next field (T-0184)', async () => {
    const { client, people } = mockApi();
    const employee = people.employees[0]!;
    const file = { id: employee.id, legal_entity_id: employee.legal_entity_id, name: employee.full_name_en, code: employee.employee_code };
    const { user } = renderScreen(<PayTab employee={file} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add allowance' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a monthly allowance' });
    const nameAr = within(dialog).getByLabelText(/Name in Arabic/);
    const frames: FrameRequestCallback[] = [];
    const spy = vi.spyOn(window, 'requestAnimationFrame').mockImplementation((frame) => frames.push(frame));
    const save = within(dialog).getByRole('button', { name: 'Save' });
    const runFrames = () => act(() => frames.splice(0).forEach((frame) => frame(0)));

    // Nobody moved: the first invalid field gets the focus.
    await user.click(save);
    await waitFor(() => expect(frames.length).toBeGreaterThan(0));
    runFrames();
    expect(nameAr).toHaveFocus();

    // The first letter came before the frame: the rest of the word stays in the same field.
    await user.click(save);
    await waitFor(() => expect(frames.length).toBeGreaterThan(0));
    await user.type(nameAr, 'ب');
    runFrames();
    await user.keyboard('دل');
    expect(nameAr).toHaveValue('بدل');
    expect(within(dialog).getByLabelText(/Name in English/)).toHaveValue('');
    spy.mockRestore();
  });

  it('shows contract components and adds then removes a monthly allowance', async () => {
    const { client, db, people } = mockApi();
    const employee = people.employees[0]!;
    const file = { id: employee.id, legal_entity_id: employee.legal_entity_id, name: employee.full_name_en, code: employee.employee_code };
    const { user } = renderScreen(<PayTab employee={file} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Contract components' })).toBeInTheDocument();
    expect(screen.getByRole('rowheader', { name: 'Basic salary' })).toBeInTheDocument();
    expect(screen.getByText('Total monthly pay:').closest('p')).toHaveTextContent('11,000.00'); // incl. transport
    expect(screen.getByRole('rowheader', { name: 'Transport allowance' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Add allowance' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a monthly allowance' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getAllByText('This field is required.').length).toBeGreaterThanOrEqual(3);
    await user.type(within(dialog).getByLabelText(/Name in Arabic/), 'بدل الاتصال');
    await user.type(within(dialog).getByLabelText(/Name in English/), 'Phone');
    await user.type(within(dialog).getByLabelText(/^Code/), 'phone');
    await user.type(within(dialog).getByLabelText(/Monthly amount in SAR/), '300');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The allowance was added.')).toBeInTheDocument();
    expect(db.components.find((component) => component.employee_id === employee.id && component.code === 'PHONE')).toMatchObject({ amount: 30000 });

    expect(await screen.findByRole('rowheader', { name: 'Phone' }, { timeout: 5000 })).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: /Delete Phone/ }));
    const confirm = await screen.findByRole('dialog', { name: 'Delete “Phone”?' });
    await user.click(within(confirm).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('The allowance was deleted.')).toBeInTheDocument();
    expect(db.components.some((component) => component.code === 'PHONE' && component.employee_id === employee.id)).toBe(false);
  });
});
