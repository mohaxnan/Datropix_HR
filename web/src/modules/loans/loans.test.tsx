import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type LoansDb, approveLoan, createLoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { LoansPage, MyLoansPage } from './LoansPages';
import { payrollConflictKey } from './loansModel';
import { LOANS_PATHS } from './paths';

vi.setConfig({ testTimeout: 20_000 });

const ALL = grantedPermissions([PERMISSION.employeeRead, 
  PERMISSION.loansRead,
  PERMISSION.loansRequest,
  PERMISSION.loansRequestOnBehalf,
  PERMISSION.loansManage,
]);

function mockApi(extra: RequestHandler[] = [], { linked = true }: { linked?: boolean } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db: LoansDb = createLoansDb({ people });
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: linked ? db.meEmployeeId : null }));
  const client = createMockApiClient([...extra, me, ...createPeopleHandlers(people), ...createLoansHandlers(db)]);
  return { client, db, people };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('My loans', () => {
  it('lists my active loan with what is left', async () => {
    const { client } = mockApi();
    renderScreen(<MyLoansPage />, { client, permissions: ALL });
    expect(await screen.findByRole('heading', { level: 1, name: 'سلفي' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'سلفي' });
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(1 + 1 + 1); // header, my loan, total
    expect(within(rows[1]!).getByText('قائمة')).toBeInTheDocument();
    expect(within(rows[1]!).getByText('سُدّد 50٪')).toBeInTheDocument();
    expect(within(rows[1]!).getByText('6,000.00')).toBeInTheDocument();
  });

  it('requests a loan with the plan preview and opens it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<MyLoansPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request a loan' }));
    const dialog = await screen.findByRole('dialog', { name: 'Request a loan' });
    expect(within(dialog).queryByLabelText(/^Employee/)).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(within(dialog).getAllByText('This field is required.')).toHaveLength(2);

    await user.type(within(dialog).getByLabelText(/Amount in SAR/), '3000');
    await user.type(within(dialog).getByLabelText(/Number of monthly installments/), '7');
    expect(within(dialog).getByText(/7 installments from/)).toBeInTheDocument();
    expect(within(dialog).getByText('428.57')).toBeInTheDocument();
    expect(within(dialog).getByText('428.58')).toBeInTheDocument(); // the last one takes the remainder
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.loans).toHaveLength(4));
    const created = db.loans[3]!;
    expect(created).toMatchObject({ employee_id: db.meEmployeeId, kind: 'LOAN', principal: 300_000, installment_count: 7, status: 'PENDING' });
    expect(window.location.pathname).toBe(LOANS_PATHS.loan(created.id));
  });

  it('requests a salary advance in one installment by default', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<MyLoansPage />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'طلب سلفة' }));
    const dialog = await screen.findByRole('dialog', { name: 'طلب سلفة' });
    await user.selectOptions(within(dialog).getByLabelText(/^النوع/), 'ADVANCE');
    await user.type(within(dialog).getByLabelText(/المبلغ بالريال/), '١٥٠٠');
    await user.click(within(dialog).getByRole('button', { name: 'أرسل الطلب' }));
    await waitFor(() => expect(db.loans).toHaveLength(4));
    expect(db.loans[3]).toMatchObject({ kind: 'ADVANCE', principal: 150_000, installment_count: 1 });
  });

  it('explains an account without an employee record', async () => {
    const { client } = mockApi([], { linked: false });
    renderScreen(<MyLoansPage />, { client, permissions: ALL });
    expect(await screen.findByText(/حسابك غير مربوط بملف موظف/)).toBeInTheDocument();
  });

  it('shows the empty state', async () => {
    const { client, db } = mockApi();
    db.loans.splice(0, db.loans.length);
    renderScreen(<MyLoansPage />, { client, permissions: ALL });
    expect(await screen.findByText('لا توجد لديك سلف')).toBeInTheDocument();
  });
});

describe('HR loans list', () => {
  it('lists every loan with the outstanding total and filters by status', async () => {
    const { client, people } = mockApi();
    const { user } = renderScreen(<LoansPage />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: 'سلف الموظفين' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 3 + 1);
    expect(await within(table).findByRole('link', { name: people.employees[0]!.full_name_ar })).toBeInTheDocument();
    const total = within(table).getByRole('rowheader', { name: 'إجمالي المتبقي على السلف القائمة' }).closest('tr')!;
    expect(within(total).getByText('6,000.00')).toBeInTheDocument();
    expect(within(table).getByText('مسددة')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'بانتظار الاعتماد' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'سلف الموظفين' })).getAllByRole('row')).toHaveLength(1 + 1 + 1));
    const filtered = screen.getByRole('table', { name: 'سلف الموظفين' });
    expect(await within(filtered).findByRole('link', { name: people.employees[1]!.full_name_ar })).toBeInTheDocument();
    expect(within(filtered).getByText(/سلفة على الراتب/)).toBeInTheDocument();
  });

  it('explains a first month whose payroll is approved or locked (LOCKED_MONTH, T-0165)', async () => {
    const locked = http.post('*/v1/loans', () =>
      HttpResponse.json(
        { error: { code: 'CONFLICT', message: 'locked', request_id: null, details: [{ field: 'first_month', code: 'LOCKED_MONTH' }] } },
        { status: 409 },
      ),
    );
    const { client } = mockApi([locked]);
    const { user } = renderScreen(<MyLoansPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request a loan' }));
    const dialog = await screen.findByRole('dialog', { name: 'Request a loan' });
    await user.type(within(dialog).getByLabelText(/Amount in SAR/), '3000');
    await user.type(within(dialog).getByLabelText(/Number of monthly installments/), '3');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(
      await within(dialog).findByText("This month's payroll is already approved or locked, so no installment can be placed in it. Choose a later month."),
    ).toBeInTheDocument();
  });

  it('files a loan for an employee', async () => {
    const { client, db, people } = mockApi();
    const { user } = renderScreen(<LoansPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Loan for an employee' }));
    const dialog = await screen.findByRole('dialog', { name: 'Loan for an employee' });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(3));
    await user.selectOptions(within(dialog).getByLabelText(/^Employee/), people.employees[4]!.id);
    await user.type(within(dialog).getByLabelText(/Amount in SAR/), '١٢٠٠');
    await user.type(within(dialog).getByLabelText(/Number of monthly installments/), '2');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.loans).toHaveLength(4));
    expect(db.loans[3]).toMatchObject({ employee_id: people.employees[4]!.id, principal: 120_000 });
  });

  it('shows the denied state on 403', async () => {
    const { client } = mockApi([
      http.get('*/v1/loans', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 })),
    ]);
    renderScreen(<LoansPage />, { client });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });
});

describe('Loan detail', () => {
  it('shows the schedule and settles early', async () => {
    const { client, db } = mockApi();
    const loan = db.loans[0]!;
    const { user } = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: 'جدول الأقساط' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 6);
    expect(within(table).getAllByText('مخصوم من الراتب')).toHaveLength(3);
    expect(within(table).getAllByText('مستحق')).toHaveLength(3);

    await user.click(screen.getByRole('button', { name: 'سداد مبكر' }));
    const dialog = await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' });
    expect(within(dialog).getByText('6,000.00')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'سجّل السداد' }));
    expect(await screen.findByText('سُجّل السداد المبكر وأُغلقت الأقساط المتبقية.')).toBeInTheDocument();
    expect(within(screen.getByRole('table', { name: 'جدول الأقساط' })).getAllByText('مسدد')).toHaveLength(3);
    expect(db.loans[0]!).toMatchObject({ status: 'COMPLETED', outstanding: 0, completed_via: 'EARLY_SETTLEMENT' });
    expect(screen.getByText('بسداد مبكر')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'سداد مبكر' })).toBeNull();
  });

  it('says in words when a payroll step of the month is running (PAYROLL_BUSY, T-0165)', async () => {
    const busy = http.post('*/v1/loans/:loanId/settle', () =>
      HttpResponse.json(
        { error: { code: 'CONFLICT', message: 'busy', request_id: 'req-3', details: [{ field: 'month', code: 'PAYROLL_BUSY' }] } },
        { status: 409 },
      ),
    );
    const { client, db } = mockApi([busy]);
    const { user } = renderScreen(<LoanPage id={db.loans[0]!.id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'سداد مبكر' }));
    const dialog = await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' });
    await user.click(within(dialog).getByRole('button', { name: 'سجّل السداد' }));
    expect(
      await within(dialog).findByText('يجري الآن تنفيذ خطوة على مسير رواتب هذا الشهر، فلم يُحفظ شيء. انتظر لحظة ثم حاول مرة أخرى.'),
    ).toBeInTheDocument();
    expect(db.loans[0]!.status).toBe('ACTIVE');
  });

  it('maps the payroll refusals of a loan change to their sentences, and nothing else', () => {
    expect(payrollConflictKey({ details: [{ field: 'month', code: 'PAYROLL_BUSY' }] })).toBe('conflict.PAYROLL_BUSY');
    expect(payrollConflictKey({ details: [{ field: 'from_month', code: 'LOCKED_MONTH' }] })).toBe('conflict.LOCKED_MONTH');
    expect(payrollConflictKey({ details: [{ field: 'loan', code: 'NOTHING_TO_SETTLE' }] })).toBeNull();
    expect(payrollConflictKey({ details: [] })).toBeNull();
  });

  it('links a pending request to its approval and offers no settlement', async () => {
    const { client, db } = mockApi();
    const pending = db.loans[1]!;
    const { unmount } = renderScreen(<LoanPage id={pending.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByRole('link', { name: 'Open the approval request' })).toHaveAttribute('href', `/requests/${pending.approval_request_id}`);
    expect(screen.queryByRole('button', { name: 'Early settlement' })).toBeNull();
    unmount();

    approveLoan(db, pending.id);
    renderScreen(<LoanPage id={pending.id} />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.loansRead]), locale: 'en' });
    expect(await screen.findByText('Active')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Early settlement' })).toBeNull();
  });
});
