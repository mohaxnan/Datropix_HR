import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mayListRoute } from '@/app/routePermissions';
import { useMenuPlace } from '@/lib/menuPlace';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { holdInRun } from '@/mocks/loansHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { LoansPage, MyLoansPage } from './LoansPages';
import { payrollConflictKey } from './loansModel';
import { ALL, HR, mockApi } from './loans.testApi';
import { LOANS_PATHS } from './paths';
import { posts } from '@/test/lostAnswers';

vi.setConfig({ testTimeout: 20_000 });

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

/** What the menu would mark instead of the address. */
const MenuPlace = () => <output data-testid="menu-place">{useMenuPlace()}</output>;

describe('the place of a loan in the menu (q981-2)', () => {
  it.each([
    ["the reader's own, though he manages loans too", 0, LOANS_PATHS.mine],
    ["somebody else's", 1, ''],
  ])('%s', async (_whose, meIndex, place) => {
    const { client, db } = mockApi([], { meIndex });
    renderScreen(
      <>
        <LoanPage id={db.loans[0]!.id} />
        <MenuPlace />
      </>,
      { client, permissions: ALL },
    );
    // The way back is to the same list.
    await waitFor(() => expect(screen.getByRole('link', { name: place ? /سلفي/ : /السلف/ })).toBeInTheDocument());
    await waitFor(() => expect(screen.getByTestId('menu-place').textContent).toBe(place));
  });
});

describe('My loans', () => {
  it('lists my active loan with what is left', async () => {
    const { client } = mockApi();
    renderScreen(<MyLoansPage />, { client, permissions: ALL });
    expect(await screen.findByRole('heading', { level: 1, name: 'سلفي' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'سلفي' });
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(1 + 1 + 1); // header, my loan, total
    expect(within(rows[1]!).getByText('قيد السداد')).toBeInTheDocument();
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
    // Above the limit together with his running loan: he may send it without the tick too.
    await within(dialog).findByRole('checkbox');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.loans).toHaveLength(5));
    const created = db.loans[4]!;
    expect(created).toMatchObject({ employee_id: db.meEmployeeId, kind: 'LOAN', principal: 300_000, installment_count: 7, status: 'PENDING' });
    expect(window.location.pathname).toBe(LOANS_PATHS.loan(created.id));
  });

  it('requests a salary advance in one installment by default', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<MyLoansPage />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'طلب سلفة' }));
    const dialog = await screen.findByRole('dialog', { name: 'طلب سلفة' });
    await user.selectOptions(within(dialog).getByLabelText(/^النوع/), await within(dialog).findByRole('option', { name: 'سلفة على الراتب' }));
    await user.type(within(dialog).getByLabelText(/المبلغ بالريال/), '١٥٠٠');
    await within(dialog).findByRole('checkbox');
    await user.click(within(dialog).getByRole('button', { name: 'أرسل الطلب' }));
    await waitFor(() => expect(db.loans).toHaveLength(5));
    expect(db.loans[4]).toMatchObject({ kind: 'ADVANCE', principal: 150_000, installment_count: 1 });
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
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 4 + 2);
    expect(await within(table).findByRole('link', { name: people.employees[0]!.full_name_ar })).toBeInTheDocument();
    // The totals are the server's, over the whole list; a loan not paid out yet has its own.
    const total = (await within(table).findByRole('rowheader', { name: /^إجمالي المتبقي/ })).closest('tr')!;
    expect(within(total).getByText('6,000.00')).toBeInTheDocument();
    const unpaid = within(table).getByRole('rowheader', { name: /^إجمالي ما ينتظر الصرف/ }).closest('tr')!;
    expect(within(unpaid).getByText('سلفة معتمدة واحدة لم يُسجَّل صرفها بعد')).toBeInTheDocument();
    expect(within(unpaid).getByText('5,000.00')).toBeInTheDocument();
    expect(within(table).getByText('مسددة')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'بانتظار الاعتماد' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'سلف الموظفين' })).getAllByRole('row')).toHaveLength(1 + 1 + 1));
    const filtered = screen.getByRole('table', { name: 'سلف الموظفين' });
    expect(await within(filtered).findByRole('link', { name: people.employees[1]!.full_name_ar })).toBeInTheDocument();
    expect(within(filtered).getByText(/سلفة على الراتب/)).toBeInTheDocument();
  });

  it('shows the loans that await their payout, counted on the filter', async () => {
    const { client, people } = mockApi([], HR);
    const { user } = renderScreen(<LoansPage />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Approved, awaiting payout (1)' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'Employee loans' })).getAllByRole('row')).toHaveLength(1 + 1 + 2));
    const table = screen.getByRole('table', { name: 'Employee loans' });
    expect(within(table).getByText(/^To pay out/)).toHaveTextContent('To pay out 5,000.00');
    expect(await within(table).findByRole('link', { name: people.employees[3]!.full_name_en })).toBeInTheDocument();
    expect(within(table).getByText('Approved, awaiting payout')).toBeInTheDocument();
  });

  it('reads well from a server without the figures of T-0193', async () => {
    const { client, db } = mockApi(
      [
        http.get('*/v1/loans', () => {
          const items = db.loans.map(({ awaiting_payout_amount: unpaid, ...loan }) => ({ ...loan, outstanding: unpaid ?? loan.outstanding }));
          return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
        }),
        http.get('*/v1/loans/summary', () =>
          HttpResponse.json({
            count: 4,
            principal_total: 2_500_000,
            repaid_total: 900_000,
            outstanding_total: 1_100_000,
            this_month_total: 200_000,
            awaiting_payout: 1,
            carried: 0,
            ends_after_exit: 0,
          }),
        ),
      ],
      HR,
    );
    renderScreen(<LoansPage />, { client, permissions: ALL, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Employee loans' });
    expect(within(table).getByText(/^To pay out/)).toHaveTextContent('To pay out 5,000.00');
    expect((await within(table).findByRole('rowheader', { name: /^Total outstanding/ })).closest('tr')).toHaveTextContent('11,000.00');
    // That server counts the loan in the total above: no second amount is made up here.
    expect(within(table).getByRole('rowheader', { name: /^Total waiting for payout/ }).closest('tr')).toHaveTextContent('In the total above');
  });

  it('shows no total when the server does not give one', async () => {
    const { client } = mockApi([http.get('*/v1/loans/summary', () => new HttpResponse(null, { status: 500 }))], HR);
    renderScreen(<LoansPage />, { client, permissions: ALL, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Employee loans' });
    expect(within(table).queryByText(/^Total outstanding/)).toBeNull();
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
    await within(dialog).findByRole('checkbox');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(
      await within(dialog).findByText("No installment can be placed in this month: its payroll, or that of a later month, was sent, approved, locked or skipped. Choose a later month."),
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
    await user.type(await within(dialog).findByLabelText(/^Due date of the payment/), '2026-12-20');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(db.loans).toHaveLength(5));
    expect(db.loans[4]).toMatchObject({ employee_id: people.employees[4]!.id, principal: 120_000, payout_way: 'OUTSIDE', payout_due_on: '2026-12-20' });
  });

  it('shows the denied state on 403, or what can still be done here', async () => {
    const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 });
    const { client } = mockApi([http.get('*/v1/loans', denied), http.get('*/v1/loans/summary', denied)]);
    const { unmount } = renderScreen(<LoansPage />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.loansManage]) });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    unmount();

    renderScreen(<LoansPage />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.loansRequestOnBehalf]) });
    expect(await screen.findByText(/^يمكنك تقديم سلفة لموظف من هنا/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'سلفة لموظف' })).toBeInTheDocument();
  });

  it('is in the menu for whoever can do something on it (q428-3)', () => {
    const listed = (...codes: string[]) => mayListRoute(LOANS_PATHS.manage, (code) => codes.includes(code));
    for (const code of [PERMISSION.loansManage, PERMISSION.loansDisburse, PERMISSION.loansRequestOnBehalf]) expect(listed(code)).toBe(true);
    expect(listed(PERMISSION.loansRead, PERMISSION.loansRequest)).toBe(false);
  });
});

describe('Loan detail', () => {
  it('shows the schedule and settles early', async () => {
    const { client, db } = mockApi([], HR);
    const loan = db.loans[0]!;
    const { user } = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL });
    const table = await screen.findByRole('table', { name: 'جدول الأقساط' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 6);
    expect(within(table).getAllByText('مخصوم من الراتب')).toHaveLength(3);
    expect(within(table).getAllByText('مجدول')).toHaveLength(3);

    await user.click(await screen.findByRole('button', { name: 'سداد مبكر' }));
    const dialog = await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' });
    expect(within(dialog).getByText('6,000.00')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'سجّل السداد' }));
    expect(within(dialog).getAllByText('هذا الحقل مطلوب.')).toHaveLength(2);
    await user.type(within(dialog).getByLabelText(/^تاريخ الدفع/), db.today);
    await user.selectOptions(within(dialog).getByLabelText(/^طريقة الدفع/), 'CASH');
    await user.click(within(dialog).getByRole('button', { name: 'سجّل السداد' }));
    expect(await screen.findByText('سُجّل السداد المبكر وأُغلقت الأقساط المتبقية.')).toBeInTheDocument();
    expect(within(screen.getByRole('table', { name: 'جدول الأقساط' })).getAllByText('مسدد مبكرًا')).toHaveLength(3);
    expect(db.loans[0]!).toMatchObject({ status: 'COMPLETED', outstanding: 0, completed_via: 'EARLY_SETTLEMENT' });
    expect(screen.getByText('بسداد مبكر')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'سداد مبكر' })).toBeNull();
  });

  it('says what a calculated run still deducts after an early settlement', async () => {
    const { client, db } = mockApi([], HR);
    const loan = db.loans[0]!;
    holdInRun(db, loan, 4);
    const { user } = renderScreen(<LoanPage id={loan.id} />, { client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Early settlement' }));
    const dialog = await screen.findByRole('dialog', { name: 'Settle the loan early' });
    expect(within(dialog).getByText('Of it, in a calculated payroll run')).toBeInTheDocument();
    expect(within(dialog).getByText('2,000.00')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Payment date/), db.today);
    await user.selectOptions(within(dialog).getByLabelText(/^Payment method/), 'CASH');
    await user.click(within(dialog).getByRole('button', { name: 'Record payment' }));
    expect(await screen.findByText(/2,000\.00 SAR stays in a calculated payroll run/)).toBeInTheDocument();
    expect(await screen.findByText(/^Every remaining installment is in a calculated payroll run/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Early settlement' })).toBeNull();
  });

  it.each([
    ['ar', 'سداد مبكر', 'سداد مبكر للسلفة', /^تاريخ الدفع/, /^طريقة الدفع/, 'سجّل السداد', /^هذا المبلغ يشمل قسطًا تركه مسير أُرسل ولم يُقفل بعد، فلم يُسجَّل السداد/],
    ['en', 'Early settlement', 'Settle the loan early', /^Payment date/, /^Payment method/, 'Record payment', /^This amount includes an installment that was left over by a payroll run which was sent/],
  ] as const)('says why a payment cannot take what a sent run left over (MONTH_CLOSED, %s)', async (locale, open, title, day, how, record, said) => {
    const closed = http.post('*/v1/loans/:loanId/settle', () =>
      HttpResponse.json({ error: { code: 'CONFLICT', message: 'closed', request_id: 'req-4', details: [{ field: 'month', code: 'MONTH_CLOSED' }] } }, { status: 409 }),
    );
    const { client, db } = mockApi([closed], HR);
    const { user } = renderScreen(<LoanPage id={db.loans[0]!.id} />, { client, permissions: ALL, locale });
    await user.click(await screen.findByRole('button', { name: open }));
    const dialog = within(await screen.findByRole('dialog', { name: title }));
    await user.type(dialog.getByLabelText(day), db.today);
    await user.selectOptions(dialog.getByLabelText(how), 'CASH');
    await user.click(dialog.getByRole('button', { name: record }));
    expect(await dialog.findByText(said)).toBeInTheDocument();
  });

  it('says in words that another change is being saved (PAYROLL_BUSY, T-0165, q972-3)', async () => {
    const busy = http.post('*/v1/loans/:loanId/settle', () =>
      HttpResponse.json(
        { error: { code: 'CONFLICT', message: 'busy', request_id: 'req-3', details: [{ field: 'month', code: 'PAYROLL_BUSY' }] } },
        { status: 409 },
      ),
    );
    const { client, db } = mockApi([busy], HR);
    const { user } = renderScreen(<LoanPage id={db.loans[0]!.id} />, { client, permissions: ALL });
    await user.click(await screen.findByRole('button', { name: 'سداد مبكر' }));
    const dialog = await screen.findByRole('dialog', { name: 'سداد مبكر للسلفة' });
    await user.type(within(dialog).getByLabelText(/^تاريخ الدفع/), db.today);
    await user.selectOptions(within(dialog).getByLabelText(/^طريقة الدفع/), 'CASH');
    await user.click(within(dialog).getByRole('button', { name: 'سجّل السداد' }));
    expect(
      await within(dialog).findByText('يُحفظ الآن تغيير آخر، فلم يُحفظ هذا التغيير. انتظر لحظة ثم حاول مرة أخرى.'),
    ).toBeInTheDocument();
    expect(db.loans[0]!.status).toBe('ACTIVE');
  });

  it('maps the payroll refusals of a loan change to their sentences, and nothing else', () => {
    expect(payrollConflictKey({ details: [{ field: 'month', code: 'PAYROLL_BUSY' }] })).toBe('conflict.PAYROLL_BUSY');
    expect(payrollConflictKey({ details: [{ field: 'from_month', code: 'LOCKED_MONTH' }] })).toBe('conflict.LOCKED_MONTH');
    expect(payrollConflictKey({ details: [{ field: 'loan', code: 'NOTHING_TO_SETTLE' }] })).toBeNull();
    expect(payrollConflictKey({ details: [] })).toBeNull();
  });

  it('links a pending request to its approval and offers no action', async () => {
    const { client, db } = mockApi([], HR);
    const pending = db.loans[1]!;
    renderScreen(<LoanPage id={pending.id} />, { client, permissions: ALL, locale: 'en' });
    expect(await screen.findByRole('link', { name: 'Open the approval request' })).toHaveAttribute('href', `/requests/${pending.approval_request_id}`);
    expect(screen.queryByRole('button')).toBeNull();
  });
});

describe('The payout of an approved loan (T-0154)', () => {
  const open = (api: ReturnType<typeof mockApi>, locale: 'ar' | 'en' = 'en', permissions = ALL) =>
    renderScreen(<LoanPage id={api.db.loans[3]!.id} />, { client: api.client, permissions, locale });

  it('is recorded with date, method and reference, and says that no money moves', async () => {
    const api = mockApi([], HR);
    const { user } = open(api);
    expect(await screen.findByText(/^The loan is approved but its payout is not recorded yet\. Pay the employee outside the system/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Record payout' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Record the loan payout' }));
    expect(await dialog.findByText(new RegExp(`paid to ${api.people.employees[3]!.full_name_en}`))).toBeInTheDocument();
    expect(dialog.getByText('5,000.00')).toBeInTheDocument();
    expect(dialog.getByText(/^This is a record only: the system does not transfer any money/)).toBeInTheDocument();

    await user.click(dialog.getByRole('button', { name: 'Save the payout record' }));
    expect(dialog.getAllByText('This field is required.')).toHaveLength(2);
    expect(api.db.loans[3]!.stage).toBe('AWAITING_PAYOUT');

    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'BANK_TRANSFER');
    await user.click(dialog.getByRole('button', { name: 'Save the payout record' }));
    expect(dialog.getByText('Enter the reference number of the bank transfer.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Reference number/), 'TRX-778');
    await user.click(dialog.getByRole('button', { name: 'Save the payout record' }));

    expect(await screen.findByText('The payout is recorded. Installments are deducted from salary as scheduled.')).toBeInTheDocument();
    expect(api.db.loans[3]!.disbursement).toMatchObject({ paid_on: api.db.today, method: 'BANK_TRANSFER', reference: 'TRX-778', note: null });
    const payout = within(screen.getByRole('region', { name: 'Payout' }));
    expect(payout.getByText('Bank transfer')).toBeInTheDocument();
    expect(payout.getByText('TRX-778')).toBeInTheDocument();
    expect(screen.getByText('Repaying')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Record payout' })).toBeNull();
  });

  it('shows the amount to pay out, not an amount owed', async () => {
    const api = mockApi([], HR);
    open(api);
    const label = await screen.findByText('Amount to pay out', { selector: 'dt' });
    expect(label.nextElementSibling).toHaveTextContent('5,000.00 SAR');
    expect(screen.queryByText('Outstanding', { selector: 'dt' })).toBeNull();
  });

  it('offers nothing when it cannot be checked whose loan it is, until a retry', async () => {
    let broken = true;
    const api = mockApi([http.get('*/v1/leave/me', () => (broken ? new HttpResponse(null, { status: 500 }) : undefined))], HR);
    const { user } = open(api);
    const retry = await screen.findByRole('button', { name: 'Check again' });
    expect(screen.getByText(/^We could not check whether this is your own loan/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Record payout' })).toBeNull();
    broken = false;
    await user.click(retry);
    expect(await screen.findByRole('button', { name: 'Record payout' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Check again' })).toBeNull();
  });

  it('shows the schedule that the server moved, and says so', async () => {
    const api = mockApi([], HR);
    const loan = api.db.loans[3]!;
    const first = loan.installments[0]!.due_month;
    api.db.lockedMonths = new Set([monthOf(api.db.today), first]);
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: 'Record payout' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Save the payout record' }));
    expect(await screen.findByText(/^The payout is recorded\. The first installment moved from .+ to .+, and the others moved with it\.$/)).toBeInTheDocument();
    expect(loan.installments[0]!.due_month).toBe(shiftMonth(first, 1));
  });

  it('reads the loan again when someone recorded the payout meanwhile', async () => {
    const api = mockApi([], HR);
    const { user } = open(api, 'ar');
    await user.click(await screen.findByRole('button', { name: 'سجّل الصرف' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'تسجيل صرف السلفة' }));
    const loan = api.db.loans[3]!;
    loan.disbursement = { paid_on: api.db.today, method: 'CASH', reference: null, note: null, recorded_at: loan.created_at };
    await user.type(dialog.getByLabelText(/^تاريخ الدفع/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^طريقة الدفع/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'احفظ سجل الصرف' }));
    expect(await dialog.findByText('صرف هذه السلفة مسجّل من قبل، فلم يُسجَّل مرة أخرى.')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'إلغاء' }));
    expect(await screen.findByText('قيد السداد')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'سجّل الصرف' })).toBeNull();
  });

  it('is put under the date when it is before the approval', async () => {
    const api = mockApi([], HR);
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: 'Record payout' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Payment date/), '2026-11-30');
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Save the payout record' }));
    expect(await dialog.findByText('The date cannot be before the loan was approved.')).toBeInTheDocument();
    expect(dialog.getByLabelText(/^Payment date/)).toBeInvalid();
  });

  it('is not offered without its permission, and the page says who records it', async () => {
    const reader = grantedPermissions([PERMISSION.employeeRead, PERMISSION.loansRead, PERMISSION.loansRequestOnBehalf]);
    open(mockApi([], HR), 'en', reader);
    expect(await screen.findByText(/until someone with permission to record loan payouts does so/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Record payout' })).toBeNull();
  });

  it("is never offered on one's own loan", async () => {
    const { unmount } = open(mockApi([], { meIndex: 3 }));
    expect(await screen.findByText(/Because it is your own loan, someone else with permission must record its payout/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Record payout' })).toBeNull();
    unmount();

    open(mockApi([], { meIndex: 3 }), 'ar', grantedPermissions([PERMISSION.loansRead, PERMISSION.loansRequest]));
    expect(await screen.findByText('اعتُمدت سلفتك ولم يُسجَّل صرفها بعد. لا يُخصم أي قسط من راتبك قبل تسجيل الصرف.')).toBeInTheDocument();
  });
});

describe('a request for somebody chosen in the form, whose answer is lost (q1029-9)', () => {
  it('stays his until it is known, also after closing', async () => {
    let blind = false;
    const { client, db } = mockApi([http.get('*/v1/loans', () => (blind ? HttpResponse.error() : undefined))], { ...HR, lost: (request) => posts('/v1/loans')(request) && (blind = true) });
    const { user } = renderScreen(<LoansPage />, { client, permissions: ALL, locale: 'en' });
    const count = db.loans.length;
    const LOOK = 'Check whether it was sent';
    const openForm = async () => {
      await user.click(await screen.findByRole('button', { name: 'Loan for an employee' }));
      return within(await screen.findByRole('dialog'));
    };
    const form = await openForm();
    const who = await form.findByLabelText<HTMLSelectElement>(/^Employee/);
    await waitFor(() => expect(who.options.length).toBeGreaterThan(2));
    const id = [...who.options].map(({ value }) => value).find((value) => value !== '' && value !== db.meEmployeeId)!;
    await user.selectOptions(who, id);
    await waitFor(() => expect(form.getByRole('combobox', { name: /type/i })).toBeEnabled());
    await user.type(form.getByLabelText(/Amount in SAR/), '1200');
    await user.type(form.getByLabelText(/Number of monthly installments/), '12');
    await waitFor(async () => {
      if (!form.queryByRole('button', { name: LOOK })) {
        const due = form.queryByLabelText(/^Payout due|due date/i);
        if (due && !(due as HTMLInputElement).value) await user.type(due, db.today);
        await user.click(form.getByRole('button', { name: 'Send request' }));
      }
      expect(form.getByRole('button', { name: LOOK })).toBeInTheDocument();
    }, { timeout: 8_000 });
    expect(who).toBeDisabled();
    await user.click(form.getByRole('button', { name: 'Cancel' }));
    const next = await openForm();
    const now = next.getByLabelText<HTMLSelectElement>(/^Employee/);
    await waitFor(() => expect(now).toHaveValue(id));
    expect(now).toBeDisabled();
    blind = false;
    await user.click(next.getByRole('button', { name: LOOK }));
    await waitFor(() => expect(window.location.pathname).toBe(LOANS_PATHS.loan(db.loans.at(-1)!.id)));
    expect(db.loans).toHaveLength(count + 1);
  });
});

describe('one key for one request, for who may not see the loans (q1040-1)', () => {
  it.each([
    ['the same again is stored once, and its page says that it was there', '1200', null],
    ['something else under it is not sent', '1300', /^The first request was recorded with what was in it then.*ask whoever manages the loans/],
  ])('%s', async (_what, second, said) => {
    let lost = true;
    const keys: unknown[] = [];
    const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', details: [] } }, { status: 403 });
    const { client, db } = mockApi(
      [
        http.get('*/v1/loans', denied),
        http.post('*/v1/loans', async ({ request }) => {
          keys.push(((await request.clone().json()) as Record<string, unknown>).idempotency_key);
          return undefined;
        }),
      ],
      { ...HR, lost: (request) => lost && posts('/v1/loans')(request) },
    );
    const { user } = renderScreen(<LoansPage />, { client, permissions: ALL, locale: 'en' });
    const count = db.loans.length;
    await user.click(await screen.findByRole('button', { name: 'Loan for an employee' }));
    const form = within(await screen.findByRole('dialog'));
    const who = await form.findByLabelText<HTMLSelectElement>(/^Employee/);
    await waitFor(() => expect(who.options.length).toBeGreaterThan(2));
    await user.selectOptions(who, [...who.options].map(({ value }) => value).find((value) => value !== '' && value !== db.meEmployeeId)!);
    await waitFor(() => expect(form.getByRole('combobox', { name: /type/i })).toBeEnabled());
    const amount = form.getByLabelText(/Amount in SAR/);
    await user.type(amount, '1200');
    await user.type(form.getByLabelText(/Number of monthly installments/), '12');
    await waitFor(async () => {
      const due = form.queryByLabelText(/^Payout due|due date/i);
      if (due && !(due as HTMLInputElement).value) await user.type(due, db.today);
      if (db.loans.length === count) await user.click(form.getByRole('button', { name: 'Send request' }));
      expect(form.getByText(/You can send it again: it is recorded once/)).toBeInTheDocument();
    }, { timeout: 8_000 });
    lost = false;
    await user.clear(amount);
    await user.type(amount, second);
    await waitFor(async () => {
      const send = form.queryByRole('button', { name: 'Send request' });
      // Its plan may be shown first.
      if (send && keys.length === 1) await user.click(send);
      expect(keys).toHaveLength(2);
    }, { timeout: 8_000 });
    if (said) {
      expect(await form.findByText(said)).toBeInTheDocument();
      expect(form.getByRole('button', { name: 'Send request' })).toBeDisabled();
    } else {
      await waitFor(() => expect(window.location.pathname + window.location.search).toBe(`${LOANS_PATHS.loan(db.loans.at(-1)!.id)}?repeated=1`));
    }
    expect(db.loans).toHaveLength(count + 1);
    expect(new Set(keys).size).toBe(1);
  }, 20_000);
});

it.each([
  ['1', /^This request was already recorded the first time\. You see it as it is now\.$/],
  ['changed', /What you changed after that was not sent\.$/],
])('the page of a repeated request (%s) says so once, and its address does not keep it (q1045-3, -5)', async (repeated, said) => {
  const { client, db } = mockApi([], HR);
  const id = db.loans[0]!.id;
  window.history.replaceState(null, '', `/loans/${id}?repeated=${repeated}`);
  renderScreen(<LoanPage id={id} />, { client, permissions: ALL, locale: 'en' });
  expect(await screen.findByText(said)).toBeInTheDocument();
  // The effect that replaces the address runs after the words are drawn.
  await waitFor(() => expect(window.location.pathname + window.location.search).toBe(`/loans/${id}`));
});
