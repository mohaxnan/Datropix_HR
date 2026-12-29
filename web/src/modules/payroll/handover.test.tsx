import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { type MockInstance, afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { approveRun, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { MOCK_ORG_UNITS, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createReportsDb, createReportsHandlers } from '@/mocks/reportsHandlers';
import type { ReportCode } from '@/modules/reports/paths';
import { renderScreen } from '@/test/fakeApi';
import { HandoverPage } from './HandoverPage';
import { formatSar } from './payrollModel';
import { PAYROLL_PATHS } from './paths';
import { PayrollRunPage } from './PayrollRunPage';
import { runActions } from './run/runPageTestKit';

vi.setConfig({ testTimeout: 30_000 });

const CODES = [PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollReportRead];

function setup({ extra = [], allowed }: { extra?: RequestHandler[]; allowed?: ReportCode[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const bodies: Array<{ path: string; body: unknown }> = [];
  const spy = http.post('*/v1/reports/payroll/handover/:kind', async ({ request }) => {
    bodies.push({ path: new URL(request.url).pathname, body: await request.clone().json() });
    return undefined;
  });
  const client = createMockApiClient([
    spy,
    ...extra,
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(db),
    ...createReportsHandlers(createReportsDb({ people, payroll: db, allowed })),
  ]);
  const run = db.runs.find((candidate) => candidate.status === 'LOCKED')!;
  return { client, db, people, run, slips: db.payslips.get(run.id)!, bodies };
}

const open = (api: ReturnType<typeof setup>, locale: 'ar' | 'en' = 'en', runId = api.run.id) =>
  renderScreen(<HandoverPage runId={runId} />, { client: api.client, permissions: grantedPermissions(CODES), locale });

let click: MockInstance<() => void>;
beforeEach(() => {
  window.history.replaceState(null, '', '/');
  Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
  click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
});
afterEach(() => {
  vi.restoreAllMocks();
});

describe('salary handover sheet', () => {
  it('everyone: people, totals equal to the run, and the PDF request', async () => {
    const api = setup();
    const { user } = open(api);
    expect(await screen.findByRole('heading', { level: 1, name: /^Salary handover sheet · / })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'Employees on the sheet' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + api.slips.length + 1);
    const total = within(table).getByRole('row', { name: /^Total · 5 employees/ });
    expect(within(total).getByText(formatSar(api.run.net_total))).toBeInTheDocument();
    const first = api.people.employees[0]!;
    expect(within(table).getByRole('link', { name: first.full_name_en })).toHaveAttribute('href', PAYROLL_PATHS.payslip(api.run.id, first.id));
    expect(screen.queryByText(/Review copy/)).toBeNull();
    expect(screen.queryByText(/The sheet covers/)).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Download PDF to print' }));
    await waitFor(() => expect(click).toHaveBeenCalledTimes(1));
    expect(api.bodies).toEqual([
      { path: '/v1/reports/payroll/handover/pdf', body: { run_id: api.run.id, language: 'EN', layout: 'LIST' } },
    ]);
    expect(await screen.findByText('The file is ready and the download has started.')).toBeInTheDocument();
  });

  it('a department: asked for first, kept in the URL, includes the units under it', async () => {
    const api = setup();
    const { user } = open(api);
    await screen.findByRole('table');
    await user.click(screen.getByRole('radio', { name: 'One department and those under it' }));
    await user.click(screen.getByRole('button', { name: 'Download Excel' }));
    expect(await screen.findByText('Choose the department.')).toBeInTheDocument();
    const select = screen.getByLabelText(/Department/, { selector: 'select' });
    expect(select).toHaveFocus();
    const operations = MOCK_ORG_UNITS[3]!;
    await waitFor(() => expect(within(select).getAllByRole('option').length).toBeGreaterThan(3));
    await user.selectOptions(select, operations.id);
    expect(window.location.search).toBe(`?unit=${operations.id}`);
    const below = new Set([operations.id, MOCK_ORG_UNITS[4]!.id, MOCK_ORG_UNITS[5]!.id]);
    const expected = api.slips.filter((slip) => below.has(api.people.employees.find((e) => e.id === slip.employee_id)!.org_unit_id!));
    expect(expected.length).toBeGreaterThan(0);
    expect(expected.length).toBeLessThan(api.slips.length);
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2 + expected.length));
    await user.click(screen.getByRole('button', { name: 'Download Excel' }));
    await waitFor(() =>
      expect(api.bodies).toEqual([
        { path: '/v1/reports/payroll/handover/xlsx', body: { run_id: api.run.id, org_unit_id: operations.id } },
      ]),
    );
  });

  it('an empty department says so and sends nothing', async () => {
    const api = setup();
    window.history.replaceState(null, '', '/?unit=0a000000-0000-4000-8000-000000000099');
    const { user } = open(api);
    expect(await screen.findByText('This department has no employees in the run.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Download PDF to print' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('This department has no employees in the run.');
    expect(api.bodies).toHaveLength(0);
  });

  it('chosen people: asks for one, keeps the choice through a search, sends only them, one page each', async () => {
    const api = setup();
    const { user } = open(api);
    await screen.findByRole('table');
    await user.click(screen.getByRole('radio', { name: 'Employees I choose' }));
    await user.click(screen.getByRole('button', { name: 'Download PDF to print' }));
    expect(await screen.findByText('Choose at least one employee.')).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Employees on the sheet' })).toHaveFocus();
    expect(api.bodies).toHaveLength(0);
    const [first, second] = [api.people.employees[0]!, api.people.employees[1]!];
    const table = () => screen.getByRole('table');
    await user.click(within(table()).getByRole('checkbox', { name: `Choose ${first.full_name_en}` }));
    const search = screen.getByRole('searchbox');
    await user.type(search, second.employee_code);
    expect(within(table()).getAllByRole('checkbox')).toHaveLength(1);
    await user.click(screen.getByRole('checkbox', { name: 'Select all shown' }));
    await user.clear(search);
    expect(screen.getByText('Chosen: 2')).toBeInTheDocument();
    expect(within(table()).getByRole('checkbox', { name: `Choose ${first.full_name_en}` })).toBeChecked();
    await user.click(screen.getByRole('checkbox', { name: 'One page per employee (in the PDF)' }));
    await user.click(screen.getByRole('button', { name: 'Download PDF to print' }));
    await waitFor(() => expect(api.bodies).toHaveLength(1));
    expect(api.bodies[0]!.body).toEqual({
      run_id: api.run.id,
      employee_ids: [first.id, second.id],
      language: 'EN',
      layout: 'PER_EMPLOYEE',
    });
  });

  it('a person with no net stays on the list, is not counted, and gets no page', async () => {
    const api = setup();
    const slip = api.slips[0]!;
    Object.assign(slip, { net_amount: 0, deduction_amount: slip.gross_amount });
    const { user } = open(api, 'ar');
    const table = await screen.findByRole('table');
    expect(within(table).getByText('لا مبلغ للتسليم')).toBeInTheDocument();
    const due = api.slips.slice(1).reduce((sum, item) => sum + item.net_amount, 0);
    expect(screen.getByText(/المبلغ المطلوب تسليمه/)).toHaveTextContent(`5 موظفين · المبلغ المطلوب تسليمه ${formatSar(due)} ر.س`);
    await user.click(screen.getByRole('checkbox', { name: 'ورقة لكل موظف (في ملف PDF)' }));
    expect(screen.getByText(/بلا ورقة: 1/)).toBeInTheDocument();
  });

  it('approved but not locked: a review copy, with the way to the run', async () => {
    const api = setup();
    api.run.status = 'APPROVED';
    open(api);
    expect(await screen.findByText(/Review copy: the run is approved but not locked/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open run' })).toHaveAttribute('href', PAYROLL_PATHS.run(api.run.id));
  });

  it('not approved yet: says the status, shows no table and no buttons', async () => {
    const api = setup();
    const draft = api.db.runs.find((run) => run.status === 'DRAFT')!;
    open(api, 'en', draft.id);
    expect(
      await screen.findByText('The sheet can be printed once the run is approved. Its status now: Draft.'),
    ).toBeInTheDocument();
    expect(screen.queryByRole('table')).toBeNull();
    expect(screen.queryByRole('button', { name: /Download/ })).toBeNull();
  });

  it('warns when the reader sees fewer people than the run has', async () => {
    const api = setup();
    api.run.employee_count = 7;
    open(api);
    expect(await screen.findByText(/The sheet covers 5 of 7 in the run/)).toBeInTheDocument();
  });

  it('a refused file says what to do; a run that went back shows its real status', async () => {
    let tooMany = true;
    const refuse = http.post('*/v1/reports/payroll/handover/pdf', () =>
      tooMany
        ? HttpResponse.json(
            { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r1', details: [{ field: 'org_unit_id', code: 'TOO_MANY_ROWS' }] } },
            { status: 400 },
          )
        : undefined,
    );
    const api = setup({ extra: [refuse] });
    const { user } = open(api);
    await screen.findByRole('table');
    await user.click(screen.getByRole('button', { name: 'Download PDF to print' }));
    expect(await screen.findByText('Too many people for one file. Choose a department or fewer employees.')).toBeInTheDocument();
    expect(click).not.toHaveBeenCalled();
    tooMany = false;
    api.run.status = 'CALCULATED';
    await user.click(screen.getByRole('button', { name: 'Download PDF to print' }));
    expect(await screen.findByText(/Its status now: Calculated/)).toBeInTheDocument();
  });

  it('403 on the report: the denied state only', async () => {
    const api = setup({ allowed: ['HEADCOUNT'] });
    open(api, 'ar');
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'نزّل Excel' })).toBeNull();
  });

  it('the run page offers it for approved and locked runs, to holders of both permissions', async () => {
    const api = setup();
    const draft = api.db.runs.find((run) => run.status === 'DRAFT')!;
    const show = (runId: string, codes: string[]) =>
      renderScreen(<PayrollRunPage runId={runId} />, { client: api.client, permissions: grantedPermissions(codes) });
    const sheet = 'كشف تسليم الرواتب';
    const locked = show(api.run.id, CODES);
    await locked.user.click(await screen.findByRole('button', { name: 'إجراءات أخرى على المسير' }));
    expect(await screen.findByRole('menuitem', { name: sheet })).toHaveAttribute('href', PAYROLL_PATHS.handover(api.run.id));
    locked.unmount();
    const noReport = show(api.run.id, CODES.slice(0, 2));
    await screen.findByRole('heading', { level: 1 });
    expect(await runActions(noReport.user)).not.toContain(sheet);
    noReport.unmount();
    const notReady = show(draft.id, CODES);
    await screen.findByRole('heading', { level: 1 });
    expect(await runActions(notReady.user)).not.toContain(sheet);
    notReady.unmount();
    approveRun(api.db, draft.id);
    const approved = show(draft.id, CODES);
    await screen.findByRole('heading', { level: 1 });
    expect(await runActions(approved.user)).toContain(sheet);
  });
});
