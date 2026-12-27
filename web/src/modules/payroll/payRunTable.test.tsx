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
import { extraOffered, groupTotal, groupedColumns, groupedItems, rowGroupTotals, runGroupTotals, totalAmount } from './groupedTable';
import { PayrollRunPage } from './PayrollRunPage';
import { payrollApi } from './payrollApi';
import { formatSar } from './payrollModel';
import { type PayLine, RUN_STATUSES, type RunStatus } from './payrollTypes';
import { requestPhase } from './ReturnedRun';
import { TOTAL_COLUMNS, viewKey } from './tableView';

const line = (code: string, kind: PayLine['kind']) => ({ code, kind, amount: 1 }) as PayLine;

// The pay run page a payroll officer recognises (T-0235): every item a column under its band, the totals he checks
// first, how far the approval is, search by ID number, and one menu per row.
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1' } } }),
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
    // The salary and the additions are the server's groups (slice 3): a band and a total each, then the gross alone.
    await waitFor(() => expect(within(bandRow!).getAllByRole('columnheader').slice(1).map((cell) => cell.textContent)).toEqual(['الراتب الثابت', 'الإضافات هذا الشهر', 'المجموع', 'الحسميات', 'الصرف']));
    const bands = within(bandRow!).getAllByRole('columnheader').slice(1);
    bands.forEach((cell) => expect(cell).toHaveAttribute('scope', 'colgroup'));
    // The employee head stands over both rows; every other head is under exactly one band.
    expect(within(bandRow!).getAllByRole('columnheader')[0]).toHaveAttribute('rowspan', '2');
    const heads = within(columnRow!).getAllByRole('columnheader').map((cell) => cell.textContent);
    expect(bands.reduce((sum, cell) => sum + Number(cell.getAttribute('colspan')), 0)).toBe(heads.length);
    const spans = bands.map((cell) => Number(cell.getAttribute('colspan')));
    const under = (band: number) => {
      const start = spans.slice(0, band).reduce((sum, span) => sum + span, 0);
      return heads.slice(start, start + spans[band]!);
    };
    const [fixed, additions, total, deductions] = [under(0), under(1), under(2), under(3)];
    expect(fixed[0]).toBe('الراتب الأساسي');
    expect(fixed).toContain('بدل النقل');
    expect(fixed.at(-1)).toBe('إجمالي الراتب');
    expect(additions).toContain('مكافأة');
    expect(additions.at(-1)).toBe('إجمالي الإضافات');
    expect(total).toEqual(['إجمالي الاستحقاقات']);
    expect(deductions.some((head) => /التأمينات/.test(head ?? ''))).toBe(true);
    expect(deductions.at(-1)).toBe('إجمالي الحسميات');
    // Last month's difference stands after the net it compares (slice 2): the compact table had it.
    expect(heads.slice(-3)).toEqual(['الصافي', 'الفرق عن الشهر السابق', 'طريقة الدفع']);
    // Every row of the body and the total has one cell per head, plus the employee.
    const widths = grid.getAllByRole('row').slice(2).map((row) => row.children.length);
    expect(new Set(widths)).toEqual(new Set([heads.length + 1]));
  });

  it('the totals of a row are the payslip itself; the run page leads with salaries, additions, deductions and net', async () => {
    const page = await setup();
    page.show();
    const slip = page.slips.find((one) => one.employee_id === page.person.id)!;
    const grid = await table();
    await waitFor(() => expect(grid.getByRole('columnheader', { name: 'إجمالي الإضافات' })).toBeInTheDocument());
    const row = within(grid.getByRole('row', { name: new RegExp(page.person.full_name_ar) }));
    const amount = (halalas: number, column: string) => new RegExp(`^${formatSar(halalas).replace(/[.]/g, '\\.')}.*${column}`);
    expect(row.getByRole('button', { name: amount(slip.gross_amount, 'إجمالي الاستحقاقات') })).toBeInTheDocument();
    expect(row.getByRole('button', { name: amount(slip.deduction_amount, 'إجمالي الحسميات') })).toBeInTheDocument();
    expect(row.getByRole('button', { name: amount(25_000, 'إجمالي الإضافات') })).toBeInTheDocument();
    expect(row.getByRole('button', { name: amount(slip.gross_amount - 25_000, 'إجمالي الراتب') })).toBeInTheDocument();
    // What HR adds lands in the additions: the buttons stand in that total now, once per row.
    const additionsCell = row.getByRole('button', { name: amount(25_000, 'إجمالي الإضافات') }).closest('td')!;
    expect(additionsCell.querySelectorAll('[data-add="ADDITION"], [data-add="OVERTIME"]')).toHaveLength(2);
    expect(row.getAllByRole('cell').flatMap((cell) => [...cell.querySelectorAll('[data-add="ADDITION"]')])).toHaveLength(1);

    const totals = within(screen.getByRole('region', { name: 'إجماليات المسير' }));
    const tile = (label: string) => totals.getByText(label).nextElementSibling!.textContent;
    await waitFor(() => expect(totals.getByText('الرواتب الثابتة')).toBeInTheDocument());
    const bonus = page.slips.flatMap((one) => one.lines).filter((line) => line.code === 'BONUS').reduce((sum, line) => sum + line.amount, 0);
    expect(bonus).toBe(25_000);
    expect(tile('الإضافات هذا الشهر')).toContain(formatSar(bonus));
    expect(tile('الرواتب الثابتة')).toContain(formatSar(page.run.gross_total - bonus));
    expect(tile('إجمالي الحسميات')).toContain(formatSar(page.run.deduction_total));
    expect(tile('صافي الرواتب')).toContain(formatSar(page.run.net_total));
    expect(totals.getByText('إجمالي الاستحقاقات:')).toBeInTheDocument();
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
    page.show();
    const grid = await table();
    const totals = within(screen.getByRole('region', { name: 'إجماليات المسير' }));
    const tile = (label: string) => totals.getByText(label).nextElementSibling!.textContent;
    await waitFor(() => expect(tile('الرواتب الثابتة')).toContain(formatSar(RUN.fixed_pay)));
    expect(tile('الإضافات هذا الشهر')).toContain(formatSar(RUN.additions));
    expect(tile('إجمالي الحسميات')).toContain(formatSar(RUN.deductions));
    expect(tile('صافي الرواتب')).toContain(formatSar(RUN.net));
    expect(tile('إجمالي الاستحقاقات:')).toContain(formatSar(RUN.gross));
    expect(tile('حصة المنشأة في التأمينات:')).toContain(formatSar(RUN.employer));

    await waitFor(() => expect(grid.getByRole('columnheader', { name: 'إجمالي الإضافات' })).toBeInTheDocument());
    const cellOf = (row: HTMLElement, column: string) => {
      const index = within(grid.getAllByRole('row')[1]!).getAllByRole('columnheader').findIndex((head) => head.textContent === column);
      // The row's first child is its employee header.
      return row.children[index + 1]!.textContent;
    };
    const mine = grid.getByRole('row', { name: new RegExp(page.person.full_name_ar) });
    expect(cellOf(mine, 'إجمالي الراتب')).toContain(formatSar(ROW.fixed_pay));
    expect(cellOf(mine, 'إجمالي الإضافات')).toContain(formatSar(ROW.additions));
    expect(cellOf(mine, 'إجمالي الاستحقاقات')).toContain(formatSar(ROW.gross));
    expect(cellOf(mine, 'إجمالي الحسميات')).toContain(formatSar(ROW.deductions));
    // The whole run: the total row is the server's own sum.
    const last = grid.getAllByRole('row').at(-1)!;
    expect(cellOf(last, 'إجمالي الراتب')).toContain(formatSar(RUN.fixed_pay));
    expect(cellOf(last, 'إجمالي الإضافات')).toContain(formatSar(RUN.additions));
    expect(cellOf(last, 'إجمالي الاستحقاقات')).toContain(formatSar(RUN.gross));
    expect(cellOf(last, 'إجمالي الحسميات')).toContain(formatSar(RUN.deductions));
  });

  it('a reader with the payroll right only adds the employee\'s department and job title from the payslip list', async () => {
    const page = await setup();
    const { user } = page.show(READER);
    await table();
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    for (const fact of ['القسم', 'المسمى الوظيفي', 'الجنسية']) await user.click(screen.getByRole('checkbox', { name: fact }));
    const grid = await table();
    expect(grid.getByRole('columnheader', { name: 'بيانات الموظف' })).toHaveAttribute('colspan', '3');
    const row = within(grid.getByRole('row', { name: new RegExp(page.person.employee_code) }));
    const unit = page.db.people.orgUnits.find((one) => one.id === page.person.org_unit_id)?.name_ar;
    expect(row.getAllByRole('cell')[0]).toHaveTextContent(unit!);
    expect(grid.getByRole('columnheader', { name: 'طريقة الدفع' })).toBeInTheDocument();
  });

  it('the compact table is one press away, and each person keeps his choice', async () => {
    const page = await setup();
    const { user, unmount } = page.show();
    await table();
    await user.click(screen.getByRole('button', { name: 'المجاميع فقط' }));
    expect(screen.getByRole('button', { name: 'المجاميع فقط' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('columnheader', { name: /^البدلات والإضافات/ })).toBeInTheDocument();
    expect(screen.queryByRole('columnheader', { name: 'الراتب والبدلات' })).toBeNull();
    expect(JSON.parse(window.localStorage.getItem(viewKey('member-1'))!).layout).toBe('compact');
    unmount();
    page.show();
    await table();
    expect(screen.getByRole('button', { name: 'المجاميع فقط' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('the head stays on top of a long run: the frame scrolls inside, never taller than the screen', async () => {
    const page = await setup();
    page.show();
    const grid = await screen.findByRole('table', TABLE);
    // One sticky head holds both rows, so the band row and the column row move as one.
    expect(grid.querySelector('thead')).toHaveClass('sticky', 'top-0');
    expect(grid.querySelectorAll('thead tr')).toHaveLength(2);
    expect(screen.getByRole('region', TABLE)).toHaveClass('max-h-dvh', 'overflow-auto');
    // The employee stays in view sideways, in the head and in every row.
    expect(within(grid).getAllByRole('columnheader')[0]).toHaveClass('sticky', 'start-0');
    within(grid).getAllByRole('rowheader').forEach((cell) => expect(cell).toHaveClass('sticky', 'start-0'));
  });

  it('the reader adds facts about the employee from the column chooser; they stand in their own band and are remembered', async () => {
    const page = await setup();
    const { user, unmount } = page.show();
    await table();
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    // Only what the run's rows carry; the payment method is a column already.
    expect(screen.queryByRole('checkbox', { name: 'طريقة الدفع' })).toBeNull();
    expect(screen.getByRole('checkbox', { name: 'الفرق عن الشهر السابق' })).toBeChecked();
    await user.click(screen.getByRole('checkbox', { name: 'المسمى الوظيفي' }));
    await user.click(screen.getByRole('checkbox', { name: 'القسم' }));
    const grid = await table();
    const [bandRow, columnRow] = grid.getAllByRole('row');
    expect(within(bandRow!).getAllByRole('columnheader')[1]).toHaveTextContent('بيانات الموظف');
    expect(within(bandRow!).getAllByRole('columnheader')[1]).toHaveAttribute('colspan', '2');
    expect(within(columnRow!).getAllByRole('columnheader').slice(0, 2).map((cell) => cell.textContent)).toEqual(['القسم', 'المسمى الوظيفي']);
    const row = within(grid.getByRole('row', { name: new RegExp(page.person.full_name_ar) }));
    const unit = page.db.people.orgUnits.find((one) => one.id === page.person.org_unit_id)?.name_ar;
    expect(unit).toBeTruthy();
    expect(row.getAllByRole('cell')[0]).toHaveTextContent(unit!);
    // Every row still has one cell per head.
    const heads = within(columnRow!).getAllByRole('columnheader').length;
    expect(new Set(grid.getAllByRole('row').slice(2).map((one) => one.children.length))).toEqual(new Set([heads + 1]));
    expect(JSON.parse(window.localStorage.getItem(viewKey('member-1'))!).extra).toEqual(['department', 'jobTitle', 'diff']);
    unmount();

    page.show();
    expect((await table()).getByRole('columnheader', { name: 'بيانات الموظف' })).toBeInTheDocument();
  });

  it('last month: the difference can be taken away; a run without a month before has no such column', async () => {
    const page = await setup();
    const { user, unmount } = page.show();
    await table();
    expect(screen.getByRole('columnheader', { name: 'الفرق عن الشهر السابق' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'الأعمدة' }));
    await user.click(screen.getByRole('checkbox', { name: 'الفرق عن الشهر السابق' }));
    expect(screen.queryByRole('columnheader', { name: 'الفرق عن الشهر السابق' })).toBeNull();
    unmount();

    window.localStorage.clear();
    const first = await setup([
      http.get('*/v1/payroll/runs/:runId/comparison', ({ params }) =>
        HttpResponse.json({ run_id: params.runId, previous_run_id: null, previous_month: '2026-11', previous_net_total: 0, current_net_total: 0, net_difference: 0, items: [], names: [] }),
      ),
    ]);
    first.show();
    await table();
    await waitFor(() => expect(screen.queryByRole('columnheader', { name: 'الفرق عن الشهر السابق' })).toBeNull());
  });

  it('the tiles keep their four places while the split loads, and the gross takes two when it cannot be split', async () => {
    let answer: () => void = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    const page = await setup([http.get('*/v1/payroll/runs/:runId/columns', async () => {
      await held;
      return HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 });
    })]);
    page.show();
    await table();
    const totals = within(screen.getByRole('region', { name: 'إجماليات المسير' }));
    const main = () => [...totals.getAllByRole('definition')].map((cell) => cell.parentElement!.getAttribute('data-tile')).slice(0, 4);
    expect(main()).toEqual(['salaries', 'additions', 'deductions', 'net']);
    expect(totals.getAllByText('جارٍ التحميل…')).toHaveLength(2);
    answer();
    await waitFor(() => expect(main()[0]).toBe('gross'));
    expect(totals.getAllByRole('definition')[0]!.parentElement).toHaveClass('col-span-2');
    expect(totals.queryByText('جارٍ التحميل…')).toBeNull();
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

describe('the menu of a row', () => {
  it('shows what the reader may do: HR adds, opens the payslip and the file; a reader only looks', async () => {
    const page = await setup();
    const { user, unmount } = page.show();
    const row = within((await table()).getByRole('row', { name: new RegExp(page.person.full_name_ar) }));
    // A screen reader tells the rows' menus apart by the name; the name stays the label of the button that opens his pay.
    expect(row.getByRole('button', { name: 'إجراءات أخرى' })).toHaveAccessibleDescription(`${page.person.full_name_ar} ${page.person.employee_code}`);
    await user.click(row.getByRole('button', { name: 'إجراءات أخرى' }));
    const items = (await screen.findAllByRole('menuitem')).map((item) => item.textContent);
    expect(items).toEqual(['افتح راتبه هذا الشهر', 'قسيمة الراتب', 'ملف الموظف: الرواتب', 'أضف إضافة', 'أضف حسمًا', 'أضف عملًا إضافيًا']);
    await user.click(screen.getByRole('menuitem', { name: 'أضف حسمًا' }));
    expect(await screen.findByRole('dialog', { name: `حسم من راتب ${page.person.full_name_ar}` })).toBeInTheDocument();
    unmount();

    const reader = page.show(READER);
    // Without the right to read employees the row is known by its employee number.
    const readerRow = within((await table()).getByRole('row', { name: new RegExp(page.person.employee_code) }));
    expect(readerRow.getByRole('button', { name: 'إجراءات أخرى' })).toHaveAccessibleDescription(new RegExp(`${page.person.employee_code}$`));
    await reader.user.click(readerRow.getByRole('button', { name: 'إجراءات أخرى' }));
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual(['افتح راتبه هذا الشهر', 'قسيمة الراتب']);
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
    const { unmount } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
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
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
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
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: READER });
    expect((await screen.findAllByText(/بانتظار الاعتماد|ينتظر الاعتماد/)).length).toBeGreaterThan(0);
    expect(screen.queryByRole('region', { name: /^اعتمده/ })).toBeNull();
  });
});

describe('the model', () => {
  const items = {
    earnings: [{ code: 'BASIC', kind: 'EARNING' as const }, { code: 'OVERTIME', kind: 'EARNING' as const }],
    deductions: [{ code: 'LOAN_INSTALLMENT', kind: 'DEDUCTION' as const }, { code: 'GOSI_EMPLOYEE', kind: 'DEDUCTION' as const }],
  };

  it('bands in their order, each total last; no payment method without the facts', () => {
    expect(groupedColumns(items, { facts: [], payment: true })).toEqual([
      { band: 'earnings', columns: ['EARNING:BASIC', 'EARNING:OVERTIME', 'gross'] },
      { band: 'deductions', columns: ['DEDUCTION:LOAN_INSTALLMENT', 'DEDUCTION:GOSI_EMPLOYEE', 'deductionTotal'] },
      { band: 'payment', columns: ['net', 'payment'] },
    ]);
    expect(groupedColumns(items, { facts: ['department'], payment: false }).map(({ band }) => band)).toEqual(['employee', 'earnings', 'deductions', 'payment']);
    // Last month's difference right after the net it compares, before the payment method.
    expect(groupedColumns(items, { facts: [], payment: true, diff: true }).at(-1)).toEqual({ band: 'payment', columns: ['net', 'diff', 'payment'] });
    expect(groupedColumns(items, { facts: [], payment: false, diff: true }).at(-1)).toEqual({ band: 'payment', columns: ['net', 'diff'] });
  });

  it('what can be added: the facts the rows carry (never the payment method), and last month unless there is none', () => {
    expect(extraOffered(['department', 'jobTitle', 'nationality', 'payment', 'workDays'], true)).toEqual(['department', 'jobTitle', 'nationality', 'workDays', 'diff']);
    // A server that sends no facts: only last month.
    expect(extraOffered([], true)).toEqual(['diff']);
    // Not known yet: the place stays; known to have no month before: gone.
    expect(extraOffered(['workDays'], null)).toEqual(['workDays', 'diff']);
    expect(extraOffered(['workDays'], false)).toEqual(['workDays']);
  });

  it('the approval request is read while the run waits, after it is decided, or when it came back; never for a draft or a run never sent', () => {
    const run = (status: RunStatus, sent = true) => ({ status, approval_request_id: sent ? 'r-1' : null });
    expect(RUN_STATUSES.map((status) => requestPhase(run(status)))).toEqual(['none', 'back', 'waiting', 'decided', 'decided']);
    expect(RUN_STATUSES.map((status) => requestPhase(run(status, false)))).toEqual(['none', 'none', 'none', 'none', 'none']);
  });

  it('with the server\'s groups: salary and additions a band and a total each, then the gross alone', () => {
    const split = { fixedPay: [items.earnings[0]!], additions: [items.earnings[1]!] };
    expect(groupedColumns({ ...items, split }, { facts: [], payment: false }).map(({ band, columns }) => [band, columns])).toEqual([
      ['fixedPay', ['EARNING:BASIC', 'fixedPay']],
      ['additions', ['EARNING:OVERTIME', 'additionTotal']],
      ['total', ['gross']],
      ['deductions', ['DEDUCTION:LOAN_INSTALLMENT', 'DEDUCTION:GOSI_EMPLOYEE', 'deductionTotal']],
      ['payment', ['net']],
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

  it('a total cell is always an amount the server sent', () => {
    const sums = { fixed_pay: 7, additions: 3, gross: 10, deductions: 4, net: 6, employer: 1 };
    const slip = { gross_amount: 99, deduction_amount: 98 };
    expect(TOTAL_COLUMNS.map((id) => totalAmount(id, slip, sums))).toEqual([7, 3, 10, 4]);
    // Without the groups only the payslip's own figures are known.
    expect(TOTAL_COLUMNS.map((id) => totalAmount(id, slip, undefined))).toEqual([undefined, undefined, 99, 98]);
    expect(TOTAL_COLUMNS.map((id) => groupTotal(id, sums))).toEqual([7, 3, 10, 4]);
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
