import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, createPayrollDb, createPayrollHandlers, linkPayrollApprovals, runColumnsOf, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import type { EmployeeRef, HistoryEntry, RequestDetail, StepSpec } from '@/modules/approvals/approvalsTypes';
import { monthOf } from '@/modules/leave/leaveModel';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { fileColumns } from './amountParts';
import { approvalProgress, initials } from './approvalSteps';
import { extraOffered, groupTotal, groupedColumns, groupedItems, isOfPayslip, rowGroupTotals, runGroupTotals, totalAmount } from './groupedTable';
import { PayrollRunPage } from './PayrollRunPage';
import { payrollApi } from './payrollApi';
import { formatSar } from './payrollModel';
import { type PayLine, RUN_STATUSES, type RunStatus } from './payrollTypes';
import { requestPhase } from './ReturnedRun';
import { TOTAL_COLUMNS, viewKey } from './tableView';
import { customise, headText, openNotes, saveView, showNet, toggleColumns } from './run/runPageTestKit';

const line = (code: string, kind: PayLine['kind']) => ({ code, kind, amount: 1 }) as PayLine;

// The pay run page a payroll officer recognises (T-0235): every item a column under its band, the totals he checks
// first, how far the approval is, search by ID number, and one menu per row.
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const READER = grantedPermissions([PERMISSION.payrollRunRead]);
const TABLE = { name: 'رواتب الموظفين في هذا المسير (ر.س)' };

function setWidth(wide: boolean) {
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: wide, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  setWidth(true);
});
afterEach(() => vi.restoreAllMocks());

/** `first`: handlers that answer before the mock (a slow or failing endpoint); a function gets the mock's data. */
async function setup(first: RequestHandler[] | ((db: PayrollDb) => RequestHandler[]) = []) {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...(typeof first === 'function' ? first(db) : first), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  await payrollApi.addEntry(client, run.id, { employee_id: people.employees[0]!.id, kind: 'ADDITION', code: 'BONUS', amount: 25_000 });
  await payrollApi.calculate(client, run.id);
  const slips = db.payslips.get(run.id)!;
  return {
    db,
    run,
    slips,
    person: people.employees[0]!,
    show: (permissions = HR) => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions }),
  };
}

const table = async () => within(await screen.findByRole('table', TABLE));

describe('the grouped table (wide screen, the default)', () => {
  it('a band row over the columns: each band spans exactly its items and ends with its total', async () => {
    const page = await setup();
    page.show();
    const grid = await table();
    const [bandRow, columnRow] = grid.getAllByRole('row');
    await waitFor(() =>
      expect(within(bandRow!).getAllByRole('columnheader').slice(1).map((cell) => cell.textContent)).toEqual([
        'الراتب', 'البدلات', 'الإضافات', 'الخصومات', 'السلف', 'التأمينات', 'معلومات الدفع', 'أخرى', 'ملخص الرواتب',
      ]),
    );
    const bands = within(bandRow!).getAllByRole('columnheader').slice(1);
    bands.forEach((cell) => expect(cell).toHaveAttribute('scope', 'colgroup'));
    // The employee has a band and a head of his own; every other head is under exactly one band.
    expect(within(bandRow!).getAllByRole('columnheader')[0]).toHaveTextContent('بيانات الموظف');
    const [employee, ...heads] = within(columnRow!).getAllByRole('columnheader').map(headText);
    expect(employee).toBe('اسم الموظف');
    const spans = bands.map((cell) => Number(cell.getAttribute('colspan')));
    expect(spans.reduce((sum, span) => sum + span, 0)).toBe(heads.length);
    const under = (title: string) => {
      const band = bands.findIndex((cell) => cell.textContent === title);
      const start = spans.slice(0, band).reduce((sum, span) => sum + span, 0);
      return heads.slice(start, start + spans[band]!);
    };
    expect(under('الراتب')).toContain('الراتب الأساسي');
    expect(under('البدلات')).toEqual(expect.arrayContaining(['بدل سكن', 'بدل الاتصال']));
    expect(under('البدلات').at(-1)).toBe('إجمالي البدلات');
    expect(under('الإضافات')).toEqual(expect.arrayContaining(['مكافأة', 'العمل الإضافي']));
    expect(under('الإضافات').at(-1)).toBe('إجمالي الإضافات');
    // What the total of the deductions holds besides its own band is said under its name.
    expect(under('الخصومات').at(-1)).toMatch(/^إجمالي الخصومات/);
    expect(under('التأمينات').slice(1)).toEqual(['حصة المنشأة في التأمينات', 'الأجر الخاضع للتأمينات', 'إجمالي التأمينات', 'منشأة التأمينات']);
    // The salary stands beside the name, and the net alone at the end.
    expect(bands[0]).toHaveTextContent('الراتب');
    expect(under('ملخص الرواتب')).toEqual(['الراتب الصافي']);
    // Every row of the body and the total has one cell per head, plus the employee.
    const widths = grid.getAllByRole('row').slice(2).map((row) => row.children.length);
    expect(new Set(widths)).toEqual(new Set([heads.length + 1]));
  });

  it('the totals of a row are the payslip itself; the run page leads with salaries, additions, deductions and net', async () => {
    const page = await setup();
    const { user } = page.show();
    const slip = page.slips.find((one) => one.employee_id === page.person.id)!;
    const grid = await table();
    await waitFor(() => expect(grid.getByRole('columnheader', { name: 'إجمالي الإضافات' })).toBeInTheDocument());
    const row = within(grid.getByRole('row', { name: new RegExp(page.person.full_name_ar) }));
    const amount = (halalas: number, column: string) => new RegExp(`^${formatSar(halalas).replace(/[.]/g, '\\.')}.*${column}`);
    expect(row.getByRole('button', { name: amount(slip.deduction_amount, 'إجمالي الخصومات') })).toBeInTheDocument();
    expect(row.getByRole('button', { name: amount(25_000, 'إجمالي الإضافات') })).toBeInTheDocument();
    const basic = slip.lines.find((line) => line.code === 'BASIC')!.amount;
    expect(row.getByRole('button', { name: amount(slip.gross_amount - 25_000 - basic, 'إجمالي البدلات') })).toBeInTheDocument();
    // Every item has its own "+" in its column; an item of another kind is added in the total. Hours have their column.
    const additionsCell = row.getByRole('button', { name: amount(25_000, 'إجمالي الإضافات') }).closest('td')!;
    expect(additionsCell.querySelectorAll('[data-add="ADDITION"]')).toHaveLength(1);
    expect(additionsCell.querySelector('[data-add="OVERTIME"]')).toBeNull();
    expect(row.getAllByRole('cell').flatMap((cell) => [...cell.querySelectorAll('[data-add="OVERTIME"]')])).toHaveLength(1);

    const region = screen.getByRole('region', { name: 'إجماليات المسير' });
    const tile = (key: string) => region.querySelector(`[data-tile="${key}"]`)?.textContent;
    await showNet(user);
    await waitFor(() => expect(tile('earnings')).toBeDefined());
    const bonus = page.slips.flatMap((one) => one.lines).filter((line) => line.code === 'BONUS').reduce((sum, line) => sum + line.amount, 0);
    expect(bonus).toBe(25_000);
    expect(tile('additions')).toContain(formatSar(bonus));
    expect(tile('earnings')).toContain(formatSar(page.run.gross_total - bonus));
    expect(tile('deductions')).toContain(formatSar(page.run.deduction_total));
    expect(tile('net')).toContain(formatSar(page.run.net_total));
  });

  it('tiles, the total row and the row totals are exactly the server\'s numbers, never a sum made on the page (q563-1)', async () => {
    // Sums no page could reach from the payslips: whatever shows them read them from the server.
    const RUN = { fixed_pay: 1_111_101, additions: 222_202, gross: 1_333_303, deductions: 44_404, net: 1_288_899, employer: 5_505 };
    const ROW = { fixed_pay: 700_007, additions: 30_003, gross: 730_010, deductions: 10_001, net: 720_009, employer: 1_001 };
    let who = '';
    const page = await setup((db) => [
      http.get('*/v1/payroll/runs/:runId/columns', ({ params }) => {
        const real = runColumnsOf(db, String(params.runId), db.payslips.get(String(params.runId)) ?? []);
        return HttpResponse.json({ ...real, totals: RUN, rows: real.rows.map((row) => (row.employee_id === who ? { ...row, totals: ROW } : row)) });
      }),
    ]);
    who = page.person.id;
    const { user } = page.show();
    const grid = await table();
    // The gross and the cost are columns on request.
    await toggleColumns(user, 'الراتب الإجمالي', 'التكلفة');
    const region = screen.getByRole('region', { name: 'إجماليات المسير' });
    const tile = (key: string) => region.querySelector(`[data-tile="${key}"]`)?.textContent;
    await showNet(user);
    await waitFor(() => expect(tile('earnings')).toContain(formatSar(RUN.fixed_pay)));
    expect(tile('additions')).toContain(formatSar(RUN.additions));
    expect(tile('deductions')).toContain(formatSar(RUN.deductions));
    expect(tile('net')).toContain(formatSar(RUN.net));

    await waitFor(() => expect(grid.getByRole('columnheader', { name: 'إجمالي الإضافات' })).toBeInTheDocument());
    const cellOf = (row: HTMLElement, column: string) => {
      const index = within(grid.getAllByRole('row')[1]!).getAllByRole('columnheader').findIndex((head) => head.textContent!.startsWith(column));
      return row.children[index]!.textContent;
    };
    const mine = grid.getByRole('row', { name: new RegExp(page.person.full_name_ar) });
    const basicOf = (lines: readonly PayLine[]) => lines.filter(({ code }) => code === 'BASIC').reduce((sum, { amount }) => sum + amount, 0);
    const own = page.slips.find((one) => one.employee_id === page.person.id)!;
    // The allowances are the server's fixed pay without the basic salary; the cost its net and the employer's share.
    expect(cellOf(mine, 'إجمالي البدلات')).toContain(formatSar(ROW.fixed_pay - basicOf(own.lines)));
    expect(cellOf(mine, 'التكلفة')).toContain(formatSar(ROW.net + ROW.employer));
    expect(cellOf(mine, 'إجمالي الإضافات')).toContain(formatSar(ROW.additions));
    expect(cellOf(mine, 'الراتب الإجمالي')).toContain(formatSar(ROW.gross));
    expect(cellOf(mine, 'إجمالي الخصومات')).toContain(formatSar(ROW.deductions));
    // The whole run: the total row is the server's own sum.
    const last = grid.getAllByRole('row').at(-1)!;
    expect(cellOf(last, 'التكلفة')).toContain(formatSar(RUN.net + RUN.employer));
    expect(cellOf(last, 'إجمالي الإضافات')).toContain(formatSar(RUN.additions));
    expect(cellOf(last, 'الراتب الإجمالي')).toContain(formatSar(RUN.gross));
    expect(cellOf(last, 'إجمالي الخصومات')).toContain(formatSar(RUN.deductions));
  });

  it('a reader with the payroll right only sees the employee\'s facts from the payslip list', async () => {
    const page = await setup();
    const { user } = page.show(READER);
    await table();
    expect((await table()).queryByRole('columnheader', { name: 'الجنسية' })).toBeNull();
    await toggleColumns(user, 'الجنسية', 'القسم');
    const grid = await table();
    // They go on under the head of the employee's own group.
    const [name, facts] = grid.getAllByRole('columnheader', { name: 'بيانات الموظف' });
    expect(name).not.toHaveAttribute('colspan');
    expect(facts).toHaveAttribute('colspan', '2');
    const row = within(grid.getByRole('row', { name: new RegExp(page.person.employee_code) }));
    const unit = page.db.people.orgUnits.find((one) => one.id === page.person.org_unit_id)?.name_ar;
    expect(row.getAllByRole('cell')[1]).toHaveTextContent(unit!);
  });

  it('the compact table is one press away, and each person keeps his choice', async () => {
    const page = await setup();
    const { user, unmount } = page.show();
    await table();
    await customise(user);
    await user.click(screen.getByRole('radio', { name: 'المجاميع فقط' }));
    await saveView(user);
    expect(screen.getByRole('columnheader', { name: /^البدلات والإضافات/ })).toBeInTheDocument();
    expect(screen.queryByRole('columnheader', { name: 'الراتب والبدلات' })).toBeNull();
    expect(JSON.parse(window.localStorage.getItem(viewKey('member-1'))!).layout).toBe('compact');
    unmount();
    const again = page.show();
    await table();
    await customise(again.user);
    expect(screen.getByRole('radio', { name: 'المجاميع فقط' })).toBeChecked();
  });

  it('the head stays on top of a long run: the frame scrolls inside, never taller than the screen', async () => {
    const page = await setup();
    page.show();
    const grid = await screen.findByRole('table', TABLE);
    // One sticky head holds both rows, so the band row and the column row move as one.
    expect(grid.querySelector('thead')).toHaveClass('sticky', 'top-0');
    expect(grid.querySelectorAll('thead tr')).toHaveLength(2);
    expect(screen.getByRole('region', TABLE)).toHaveClass('max-h-(--below-topbar-height)', 'overflow-auto');
    // The employee stays in view sideways, in the head and in every row.
    expect(within(grid).getAllByRole('columnheader')[0]).toHaveClass('sticky', 'start-0');
    within(grid).getAllByRole('rowheader').forEach((cell) => expect(cell).toHaveClass('sticky', 'start-0'));
  });

  it('the reader adds facts about the employee from the column chooser; they stand in their own band and are remembered', async () => {
    const page = await setup();
    const { user, unmount } = page.show();
    await table();
    await customise(user);
    // The payment is a column at first; the facts and last month are on request.
    expect(screen.getByRole('checkbox', { name: 'طريقة الدفع' })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'القسم' })).not.toBeChecked();
    expect(screen.getByRole('checkbox', { name: 'الفرق عن الشهر السابق' })).not.toBeChecked();
    // They stand in the order they were ticked.
    for (const name of ['الجنسية', 'المسمى الوظيفي', 'تاريخ الانضمام', 'الموقع أو الفرع', 'نوع الوظيفة']) expect(screen.getByRole('checkbox', { name })).not.toBeChecked();
    await user.click(screen.getByRole('checkbox', { name: 'القسم' }));
    await user.click(screen.getByRole('checkbox', { name: 'المسمى الوظيفي' }));
    // Nothing moves before it is saved.
    expect(screen.queryByRole('columnheader', { name: 'القسم' })).toBeNull();
    await saveView(user);
    const grid = await table();
    const [bandRow, columnRow] = grid.getAllByRole('row');
    expect(within(bandRow!).getAllByRole('columnheader')[1]).toHaveTextContent('بيانات الموظف');
    expect(within(bandRow!).getAllByRole('columnheader')[1]).toHaveAttribute('colspan', '2');
    expect(within(columnRow!).getAllByRole('columnheader').slice(1, 3).map((cell) => cell.textContent)).toEqual(['القسم', 'المسمى الوظيفي']);
    const row = within(grid.getByRole('row', { name: new RegExp(page.person.full_name_ar) }));
    const unit = page.db.people.orgUnits.find((one) => one.id === page.person.org_unit_id)?.name_ar;
    expect(unit).toBeTruthy();
    expect(row.getAllByRole('cell')[0]).toHaveTextContent(unit!);
    // Every row still has one cell per head.
    const heads = within(columnRow!).getAllByRole('columnheader').length;
    expect(new Set(grid.getAllByRole('row').slice(2).map((one) => one.children.length))).toEqual(new Set([heads]));
    expect(JSON.parse(window.localStorage.getItem(viewKey('member-1'))!).extra.slice(-2)).toEqual(['department', 'jobTitle']);
    unmount();

    page.show();
    expect((await table()).getByRole('columnheader', { name: 'القسم' })).toBeInTheDocument();
  });

  it('last month: the difference is a column on request; a run without a month before has none to offer', async () => {
    const page = await setup();
    const { user, unmount } = page.show();
    await table();
    const diff = { name: 'الفرق عن الشهر السابق' };
    expect(screen.queryByRole('columnheader', diff)).toBeNull();
    await toggleColumns(user, diff.name);
    // Before the summary, which stays last.
    const heads = within((await table()).getAllByRole('row')[1]!).getAllByRole('columnheader').map((cell) => cell.textContent);
    expect(heads.indexOf(diff.name)).toBeGreaterThan(-1);
    expect(heads.indexOf(diff.name)).toBeLessThan(heads.length - 1);
    await toggleColumns(user, diff.name);
    expect(screen.queryByRole('columnheader', diff)).toBeNull();
    unmount();

    window.localStorage.clear();
    const first = await setup([
      http.get('*/v1/payroll/runs/:runId/comparison', ({ params }) =>
        HttpResponse.json({ run_id: params.runId, previous_run_id: null, previous_month: '2026-11', previous_net_total: 0, current_net_total: 0, net_difference: 0, items: [], names: [] }),
      ),
    ]);
    const other = first.show();
    await table();
    await customise(other.user);
    await waitFor(() => expect(screen.queryByRole('checkbox', diff)).toBeNull());
  });

  it('the figures wait for the split, and stay three with the gross when it cannot be made', async () => {
    let answer: () => void = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    const page = await setup([http.get('*/v1/payroll/runs/:runId/columns', async () => {
      await held;
      return HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 });
    })]);
    const { user } = page.show();
    const region = await screen.findByRole('region', { name: 'إجماليات المسير' });
    const tiles = () => [...region.querySelectorAll('[data-tile]')].map((tile) => tile.getAttribute('data-tile'));
    // Never the gross under the name of the salaries, not even for a moment.
    expect(tiles()).toEqual([]);
    expect(within(region).getByRole('status')).toBeInTheDocument();
    answer();
    await showNet(user);
    await waitFor(() => expect(tiles()).toEqual(['earnings', 'deductions', 'net']));
    expect(region.querySelector('[data-tile="earnings"]')).toHaveTextContent('إجمالي الاستحقاقات');
    expect(region.querySelector('[data-tile="earnings"]')).toHaveTextContent(formatSar(page.run.gross_total));
    // The table does without the groups too.
    await table();
    // Nothing to open: what the figures are made of is not known.
    expect(region.querySelector('button[data-tile]')).toBeNull();
  });

  it('a phone keeps the short list: no bands and no switch', async () => {
    setWidth(false);
    const page = await setup();
    page.show();
    await table();
    expect(screen.queryByRole('columnheader', { name: 'الراتب والبدلات' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'كل البنود' })).toBeNull();
  });
});

describe('search by national ID or iqama number', () => {
  it('finds the holder for a reader who may read employees; the label says so only then', async () => {
    const page = await setup();
    const id = page.person.national_id ?? page.person.iqama_number;
    expect(id).toMatch(/^\d{10}$/);
    const { user, unmount } = page.show();
    await table();
    await user.type(screen.getByLabelText(/رقم الهوية أو الإقامة/), id!);
    await waitFor(async () => expect((await table()).getAllByRole('rowheader').map((cell) => cell.textContent)).toHaveLength(2));
    expect((await table()).getByRole('row', { name: new RegExp(page.person.full_name_ar) })).toBeInTheDocument();
    unmount();
    window.history.replaceState(null, '', window.location.pathname);

    page.show(READER);
    await table();
    expect(screen.queryByLabelText(/رقم الهوية/)).toBeNull();
  });
});

// --- approval progress --------------------------------------------------------------------------------

const person = (name: string): EmployeeRef => ({ id: name, employee_code: name, full_name_ar: name, full_name_en: name });
const step = (role_code: string): StepSpec => ({ actor: 'ROLE', role_code, sla_days: 0, on_timeout: 'ESCALATE' });
const entry = (event: HistoryEntry['event'], at: number | null, round = 1, actor: EmployeeRef | null = null): HistoryEntry => ({
  id: `${event}-${at}-${round}`,
  request_id: 'r',
  event,
  step: at,
  round,
  actor,
  actor_membership_id: actor?.id ?? null,
  comment: null,
  occurred_at: '2026-12-01T08:00:00Z',
  on_behalf_of: null,
  on_behalf_of_membership_id: null,
  reason: null,
  to: null,
  to_membership_id: null,
  to_role_code: null,
});

function detail(status: RequestDetail['request']['status'], current: number | null, history: HistoryEntry[], round = 1): Pick<RequestDetail, 'request' | 'steps' | 'history'> {
  return {
    request: { status, current_step: current, round, assignee: current === 2 ? person('سارة أحمد') : null, assignee_role_code: current === 3 ? 'hr_admin' : null } as RequestDetail['request'],
    steps: [step('manager'), step('owner'), step('hr_admin')],
    history,
  };
}

describe('approved by N of M', () => {
  it('counts the steps of the chain as they stand: decided, waiting, not reached', () => {
    const progress = approvalProgress(detail('IN_APPROVAL', 2, [entry('SUBMIT', null), entry('APPROVE', 1, 1, person('خالد عمر'))]));
    expect([progress.approved, progress.total]).toEqual([1, 3]);
    expect(progress.steps.map(({ state }) => state)).toEqual(['approved', 'waiting', 'later']);
    expect(progress.steps[0]!.person?.full_name_ar).toBe('خالد عمر');
    expect(progress.steps[1]!.person?.full_name_ar).toBe('سارة أحمد');
  });

  it('a role that holds the step is named as a role; a returned step says so', () => {
    expect(approvalProgress(detail('IN_APPROVAL', 3, [entry('APPROVE', 1), entry('APPROVE', 2)])).steps[2]).toMatchObject({ state: 'waiting', roleCode: 'hr_admin', person: null });
    const back = approvalProgress(detail('RETURNED', null, [entry('APPROVE', 1), entry('RETURN', 2, 1, person('سارة أحمد'))]));
    expect(back.steps.map(({ state }) => state)).toEqual(['approved', 'returned', 'later']);
    expect(back.approved).toBe(1);
  });

  it('a resubmitted request starts again: the decisions of an earlier round do not count', () => {
    const progress = approvalProgress(detail('IN_APPROVAL', 1, [entry('APPROVE', 1), entry('RETURN', 2), entry('RESUBMIT', null, 2)], 2));
    expect(progress.steps.map(({ state }) => state)).toEqual(['waiting', 'later', 'later']);
    expect(progress.approved).toBe(0);
  });

  it('an approved request counts every step; a skipped one is not an approval', () => {
    expect(approvalProgress(detail('APPROVED', null, [entry('APPROVE', 1), entry('APPROVE', 2), entry('APPROVE', 3)])).approved).toBe(3);
    const skipped = approvalProgress(detail('APPROVED', null, [entry('APPROVE', 1), entry('SKIP', 2), entry('APPROVE', 3)]));
    expect([skipped.approved, skipped.total]).toEqual([2, 3]);
  });

  it('initials take the first letter of the first and the last word', () => {
    expect(initials('سارة محمد أحمد')).toBe('سأ');
    expect(initials('  khalid  ')).toBe('K');
    expect(initials('')).toBe('');
  });

  it('on the run page: waiting for the role of the chain, then approved by 1 of 1', async () => {
    const people = createPeopleDb({ count: 4 });
    const payroll = createPayrollDb({ people });
    const approvals = createApprovalsDb({ withRequests: false });
    linkPayrollApprovals(payroll, approvals);
    const session = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: MOCK_ME })));
    const client = createMockApiClient([session, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll), ...createApprovalsHandlers(approvals)]);
    const run = payroll.runs.find((candidate) => candidate.status === 'DRAFT')!;
    await payrollApi.calculate(client, run.id);
    sendRun(payroll, run);
    const { unmount, user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    await openNotes(user);
    const progress = within(await screen.findByRole('region', { name: 'اعتمده 0 من 1' }));
    expect(progress.getByText('مالك الشركة')).toBeInTheDocument();
    expect(progress.getByText('بانتظاره')).toBeInTheDocument();
    expect(progress.getByRole('link', { name: 'افتح طلب الاعتماد' })).toHaveAttribute('href', `/requests/${run.approval_request_id}`);
    unmount();

    const request = approvals.requests.at(-1)!;
    approvals.me = MOCK_COLLEAGUE;
    await client.POST('/v1/approvals/requests/{request_id}/decision', {
      params: { path: { request_id: request.id } },
      body: { decision: 'APPROVE', comment: null, activation: request.activation },
    });
    approvals.me = MOCK_ME;
    const again = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    await openNotes(again.user);
    const done = within(await screen.findByRole('region', { name: 'اعتمده 1 من 1' }));
    expect(done.getByText('اعتمد')).toBeInTheDocument();
  });

  it('a reader the server does not let read the request sees no progress, and no error', async () => {
    const people = createPeopleDb({ count: 4 });
    const payroll = createPayrollDb({ people });
    const approvals = createApprovalsDb({ withRequests: false });
    linkPayrollApprovals(payroll, approvals);
    const denied = http.get('*/v1/approvals/requests/:id', () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
    );
    const client = createMockApiClient([denied, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll), ...createApprovalsHandlers(approvals)]);
    const run = payroll.runs.find((candidate) => candidate.status === 'DRAFT')!;
    await payrollApi.calculate(client, run.id);
    sendRun(payroll, run);
    const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: READER });
    await openNotes(user);
    expect((await screen.findAllByText(/أُرسل المسير للاعتماد/)).length).toBeGreaterThan(0);
    expect(screen.queryByRole('region', { name: /^اعتمده/ })).toBeNull();
  });
});

describe('the model', () => {
  const items = {
    earnings: [{ code: 'BASIC', kind: 'EARNING' as const }, { code: 'OVERTIME', kind: 'EARNING' as const }],
    deductions: [{ code: 'LOAN_INSTALLMENT', kind: 'DEDUCTION' as const }, { code: 'GOSI_EMPLOYEE', kind: 'DEDUCTION' as const }],
  };

  it('bands in their order, each total last, and the net alone at the end', () => {
    expect(groupedColumns(items, [])).toEqual([
      { band: 'earnings', columns: ['EARNING:BASIC', 'EARNING:OVERTIME', 'gross'] },
      { band: 'deductions', columns: ['DEDUCTION:LOAN_INSTALLMENT', 'DEDUCTION:GOSI_EMPLOYEE', 'deductionTotal'] },
      { band: 'payment', columns: ['net'] },
    ]);
    // What the reader adds: facts first, amounts before the net; the gross is not said twice.
    expect(groupedColumns(items, ['department', 'gross', 'diff', 'payment']).map(({ band, columns }) => [band, columns.length])).toEqual([
      ['facts', 1],
      ['earnings', 3],
      ['deductions', 3],
      ['payInfo', 1],
      ['extra', 1],
      ['payment', 1],
    ]);
  });

  it('what can be added: the facts the rows carry, the gross unless it is a column, and last month unless there is none', () => {
    expect(extraOffered(['department', 'jobTitle', 'nationality', 'payment', 'workDays'], true)).toEqual(['jobTitle', 'department', 'nationality', 'payment', 'workDays', 'gross', 'cost', 'employer', 'diff', 'payslip']);
    // A server that sends no facts and no groups: only last month and the way to the payslip.
    expect(extraOffered([], true, false)).toEqual(['diff', 'payslip']);
    // Not known yet: the place stays; known to have no month before: gone.
    expect(extraOffered(['workDays'], null, false)).toEqual(['workDays', 'diff', 'payslip']);
    expect(extraOffered(['workDays'], false, false)).toEqual(['workDays', 'payslip']);
  });

  it('the approval request is read while the run waits, after it is decided, or when it came back; never for a draft or a run never sent', () => {
    const run = (status: RunStatus, sent = true) => ({ status, approval_request_id: sent ? 'r-1' : null });
    expect(RUN_STATUSES.map((status) => requestPhase(run(status)))).toEqual(['none', 'back', 'waiting', 'decided', 'decided']);
    expect(RUN_STATUSES.map((status) => requestPhase(run(status, false)))).toEqual(['none', 'none', 'none', 'none', 'none']);
  });

  it('with the server\'s groups: salary and additions a band and a total each; the gross only when it is added', () => {
    const split = { fixedPay: [items.earnings[0]!], additions: [items.earnings[1]!] };
    expect(groupedColumns({ ...items, split }, ['gross']).map(({ band, columns }) => [band, columns])).toEqual([
      ['fixedPay', ['EARNING:BASIC', 'fixedPay']],
      ['additions', ['EARNING:OVERTIME', 'additionTotal']],
      ['deductions', ['DEDUCTION:LOAN_INSTALLMENT', 'DEDUCTION:GOSI_EMPLOYEE', 'deductionTotal']],
      ['payment', ['gross', 'net']],
    ]);
  });

  it('the group of an item is the server\'s word; one earning without a group splits nothing', () => {
    const slips = [{ lines: [line('BASIC', 'EARNING'), line('BONUS', 'EARNING'), line('GOSI_EMPLOYEE', 'DEDUCTION')] }];
    const order = [
      { code: 'BASIC', kind: 'EARNING' as const, group: 'FIXED_PAY' as const },
      { code: 'BONUS', kind: 'EARNING' as const, group: 'ADDITION' as const },
      { code: 'GOSI_EMPLOYEE', kind: 'DEDUCTION' as const, group: 'DEDUCTION' as const },
    ];
    const { split } = groupedItems(slips, order);
    expect(split?.fixedPay.map(({ code }) => code)).toEqual(['BASIC']);
    expect(split?.additions.map(({ code }) => code)).toEqual(['BONUS']);
    // An older server: no group on an earning.
    expect(groupedItems(slips, order.map(({ group, ...rest }) => (rest.code === 'BONUS' ? rest : { ...rest, group }))).split).toBeNull();
  });

  it('the new look: every group of its own, in the approved order; the old look keeps its three', () => {
    const items2 = {
      earnings: [],
      deductions: ['ABSENCE', 'GOSI_EMPLOYEE', 'LOAN_INSTALLMENT', 'NAME_ab'].map((code) => ({ code, kind: 'DEDUCTION' as const })),
      split: {
        fixedPay: ['BASIC', 'HOUSING', 'TRANSPORT', 'JOINER_DIFFERENCE_BASIC'].map((code) => ({ code, kind: 'EARNING' as const })),
        additions: ['OVERTIME', 'BONUS'].map((code) => ({ code, kind: 'EARNING' as const })),
      },
    };
    const added = ['jobTitle', 'workDays', 'employer', 'payment', 'payslip', 'gross', 'cost'] as const;
    expect(groupedColumns(items2, added, [], 'new').map(({ band, columns }) => [band, columns])).toEqual([
      ['facts', ['jobTitle']],
      ['salary', ['workDays', 'EARNING:BASIC', 'EARNING:JOINER_DIFFERENCE_BASIC']],
      ['allowances', ['EARNING:HOUSING', 'EARNING:TRANSPORT', 'allowanceTotal']],
      ['additions', ['EARNING:OVERTIME', 'EARNING:BONUS', 'additionTotal']],
      ['deductions', ['DEDUCTION:ABSENCE', 'DEDUCTION:NAME_ab', 'deductionTotal']],
      ['loans', ['DEDUCTION:LOAN_INSTALLMENT']],
      ['insurance', ['DEDUCTION:GOSI_EMPLOYEE', 'employer']],
      ['payInfo', ['payment']],
      ['extra', ['payslip']],
      ['payment', ['gross', 'net', 'cost']],
    ]);
    expect(groupedColumns(items2, []).map(({ band }) => band)).toEqual(['fixedPay', 'additions', 'deductions', 'payment']);
  });

  it('a total cell is an amount the server sent, or two of its sums together', () => {
    const sums = { fixed_pay: 7, additions: 3, gross: 10, deductions: 4, net: 6, employer: 1 };
    const slip = { gross_amount: 99, deduction_amount: 98, lines: [{ code: 'BASIC', kind: 'EARNING', amount: 5 }, { code: 'HOUSING', kind: 'EARNING', amount: 2 }] as PayLine[] };
    expect(TOTAL_COLUMNS.map((id) => totalAmount(id, slip, sums))).toEqual([7, 3, 10, 4, 1, 2, 7, undefined, 0, 0]);
    // Without the groups only the payslip's own figures are known.
    expect(TOTAL_COLUMNS.map((id) => totalAmount(id, slip, undefined))).toEqual([undefined, undefined, 99, 98, undefined, undefined, undefined, undefined, 0, 0]);
    expect(TOTAL_COLUMNS.filter((id) => !isOfPayslip(id)).map((id) => groupTotal(id, sums))).toEqual([7, 3, 10, 4, 1, undefined, 7]);
    // The server's own, when it sends them (T-0278 S11).
    expect([groupTotal('allowanceTotal', { ...sums, allowances: 2, cost: 9 }, []), groupTotal('cost', { ...sums, allowances: 2, cost: 9 })]).toEqual([2, 9]);
    // What the social insurance is counted on is each payslip's own (T-0278 S11).
    const social_insurance = { insurable_wage: 7, employee_share: 1, employer_share: 2, total: 3 };
    expect([totalAmount('insurableWage', { ...slip, social_insurance }, sums), totalAmount('insuranceTotal', { ...slip, social_insurance }, undefined)]).toEqual([7, 3]);
    expect(totalAmount('insurableWage', { ...slip, social_insurance: { ...social_insurance, insurable_wage: null } }, sums)).toBeUndefined();
    // The lines were not sent: the allowances are not known, and never shown as nothing.
    expect(groupTotal('allowanceTotal', sums, [])).toBeUndefined();
    expect(groupTotal('allowanceTotal', { ...sums, fixed_pay: 0 }, [])).toBe(0);
    // Another run's columns give no sums for this one.
    expect(runGroupTotals({ run_id: 'a', totals: sums }, 'b')).toBeNull();
    expect(runGroupTotals({ run_id: 'a', totals: sums }, 'a')).toBe(sums);
    expect(rowGroupTotals({ rows: [{ employee_id: 'e', totals: sums }] }).get('e')).toBe(sums);
  });

  it('the file takes every item, the four totals (the server adds them), the net and the payment method', () => {
    expect(fileColumns(['EARNING:BASIC', 'fixedPay', 'EARNING:BONUS', 'additionTotal', 'gross', 'DEDUCTION:GOSI_EMPLOYEE', 'deductionTotal', 'net', 'payment'])).toEqual([
      { column: 'ITEM', code: 'BASIC', kind: 'EARNING' },
      { column: 'FIXED_PAY_TOTAL' },
      { column: 'ITEM', code: 'BONUS', kind: 'EARNING' },
      { column: 'ADDITIONS_TOTAL' },
      { column: 'GROSS' },
      { column: 'ITEM', code: 'GOSI_EMPLOYEE', kind: 'DEDUCTION' },
      { column: 'DEDUCTIONS_TOTAL' },
      { column: 'NET' },
      { column: 'PAYMENT_METHOD' },
    ]);
  });
});
