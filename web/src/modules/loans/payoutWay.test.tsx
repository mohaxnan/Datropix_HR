import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { confirmMockExit, createExitPlansDb } from '@/mocks/exitPlansMock';
import { leaves } from '@/mocks/loansRules';
import { createTaskRulesDb } from '@/mocks/taskRulesMock';
import { createTasksDb } from '@/mocks/tasksHandlers';
import { seedLoanTypes } from '@/mocks/loanTypeHandlers';
import { seedRunPayouts } from '@/mocks/loansHandlers';
import { calculate, sendRun } from '@/mocks/payrollHandlers';
import { NOW, at, label, setup as setupRun } from '@/modules/payroll/run/loans/loanTestKit';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { LoansPage } from './LoansPages';
import type { Loan } from './loanTypes';
import { ALL } from './loans.testApi';
import { type PayoutRun, loanActions, payoutWayChange, recordActions, scheduleStart } from './loansModel';

// How a loan is paid out: with a payroll run or by hand (T-0279 S5).
vi.setConfig({ testTimeout: 30_000 });
configure({ asyncUtilTimeout: 10_000 });

const RIGHTS = [PERMISSION.employeeRead, PERMISSION.loansRead, PERMISSION.loansManage, PERMISSION.loansDisburse];
const PAYROLL = grantedPermissions([...RIGHTS, PERMISSION.payrollRunRead]);
const PAID = { paid_on: `${NOW}-27`, method: 'BANK_TRANSFER', reference: 'TRX-5' } as const;
const refusal = (field: string, code: string) => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field, code }] } }, { status: 409 });

/** A car loan (both ways) and a marriage loan (only with the run) of two people; `calculated` = this month's run has them. */
async function setup({ calculated = false, extra = [] as RequestHandler[] } = {}) {
  let made: Loan[] = [];
  const api = await setupRun({
    count: 10,
    extra: () => extra,
    prepare({ loans, payroll }) {
      seedLoanTypes(loans, null);
      made = seedRunPayouts(loans);
      if (calculated) calculate(payroll, payroll.runs.find((run) => run.month === NOW)!);
    },
  });
  const [car, marriage] = made as [Loan, Loan];
  const open = (loan: Loan = car, permissions: Permissions = PAYROLL, locale: 'ar' | 'en' = 'ar') => renderScreen(<LoanPage id={loan.id} />, { client: api.client, permissions, locale });
  return { ...api, car, marriage, open };
}
const CHANGE = 'تغيير طريقة الصرف';
const fact = async (name: string) => (await screen.findByText(name, { selector: 'dt' })).parentElement!;
async function openDialog(user: ReturnType<typeof renderScreen>['user']) {
  await user.click(await screen.findByRole('button', { name: CHANGE }));
  return within(await screen.findByRole('dialog', { name: 'تغيير طريقة صرف السلفة' }));
}
const noRawCode = () => expect(document.body.textContent).not.toMatch(/IN_RUN|OUTSIDE|PAYOUT_|IN_PAYROLL|payout\.|refused\.|timeline\./);

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the way of payout on the loan', () => {
  it('waits for the next run, is never offered as a payment by hand, and changes to one', async () => {
    const api = await setup();
    const { user } = api.open();
    expect(await fact('طريقة الصرف')).toHaveTextContent('مع مسير الرواتب');
    expect(await fact('المسير')).toHaveTextContent('ينتظر المسير القادم');
    // It is there once it is known who reads the loan; so are the buttons.
    expect(await screen.findByText(/وتُصرف مع مسير الرواتب القادم.*لا تدفعها خارج النظام/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'سجّل الصرف' })).toBeNull();

    const dialog = await openDialog(user);
    expect(dialog.getByRole('radio', { name: /^مع مسير الرواتب/ })).toBeChecked();
    await user.click(dialog.getByRole('radio', { name: /^يدويًا خارج النظام/ }));
    expect(dialog.queryByText(/لزم حساب المسير/)).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظ: تُصرف السلفة يدويًا، ثم يُسجَّل صرفها هنا.')).toBeInTheDocument();
    expect(api.car.payout_way).toBe('OUTSIDE');
    expect(await screen.findByRole('button', { name: 'سجّل الصرف' })).toBeInTheDocument();
    expect(screen.queryByText('المسير', { selector: 'dt' })).toBeNull();
    noRawCode();
  });

  it('an open run: names its month, and says that the loan leaves it', async () => {
    const api = await setup({ calculated: true });
    expect(api.car.payout_run_id).toBe(api.run.id);
    const { user } = api.open();
    const link = await screen.findByRole('link', { name: `ينتظر صرف راتب ${label(NOW)}` });
    expect(link).toHaveAttribute('href', `/payroll/runs/${api.run.id}`);
    expect(await screen.findByText(new RegExp(`^السلفة في مسير رواتب ${label(NOW)}، مضافة`))).toBeInTheDocument();
    const dialog = await openDialog(user);
    await user.click(dialog.getByRole('radio', { name: /^يدويًا خارج النظام/ }));
    expect(dialog.getByText(`السلفة في مسير رواتب ${label(NOW)}. إن صُرفت يدويًا خرجت منه، ولزم حساب المسير من جديد.`)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText(/خرجت من المسير الذي كانت فيه، فأعد حسابه/)).toBeInTheDocument();
    expect(api.run.needs_recalculation).toBe(true);
    expect(api.car.payout_run_id).toBeNull();
  });

  it('a run that was sent: the way stays, the loan is not cancelled, and both are explained', async () => {
    const api = await setup({ calculated: true });
    sendRun(api.payroll, api.run);
    api.open();
    expect(await screen.findByText(new RegExp(`لا تتغير طريقة الصرف ولا تُلغى السلفة الآن: مسير ${label(NOW)}`))).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: CHANGE })).toBeNull();
    expect(screen.queryByRole('button', { name: 'ألغِ السلفة' })).toBeNull();
  });

  it('a type with one way, one without the right, and the loan of the reader himself: each with its reason', async () => {
    const api = await setup();
    const one = api.open(api.marriage);
    expect(await screen.findByText(/نوع هذه السلفة يسمح بهذه الطريقة وحدها/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: CHANGE })).toBeNull();
    one.unmount();
    const reader = api.open(api.car, grantedPermissions([PERMISSION.loansRead, PERMISSION.employeeRead]));
    expect(await screen.findByText(/يغيّرها من يملك صلاحية صرف السلف أو إدارتها/)).toBeInTheDocument();
    reader.unmount();
    api.loans.meEmployeeId = api.car.employee_id;
    const own = api.open();
    expect(await screen.findByText(/هذه سلفتك أنت، فيغيّر طريقة صرفها شخص آخر/)).toBeInTheDocument();
    own.unmount();
    api.open(api.car, grantedPermissions([PERMISSION.loansRead, PERMISSION.loansRequest]));
    expect(await screen.findByText(/اعتُمدت سلفتك، وستُصرف لك مع راتبك/)).toBeInTheDocument();
    expect(screen.queryByText(/فيغيّر طريقة صرفها/)).toBeNull();
  });

  it('without the right to runs the loan is in a run, with no month and no link', async () => {
    const api = await setup({ calculated: true });
    api.open(api.car, ALL);
    expect(await fact('المسير')).toHaveTextContent('في مسير رواتب');
    expect(within(await fact('المسير')).queryByRole('link')).toBeNull();
  });

  it.each([
    ['status', 'IN_PAYROLL', /أُرسل للموافقة مسير الرواتب الذي يصرف هذه السلفة/],
    ['status', 'BANK_FILE_EXPORTED', /صُدِّر ملف البنك لمسير الرواتب الذي يصرف هذه السلفة، وربما دفعها البنك/],
    ['status', 'NOT_AWAITING_PAYOUT', /صُرفت هذه السلفة أو أُغلقت، فلم تتغير طريقة صرفها/],
    ['payout_way', 'NOT_ALLOWED', /لم يعد نوع هذه السلفة يسمح بهذه الطريقة/],
  ])('the refusal %s %s is said in the dialog', async (field, code, text) => {
    const api = await setup({ extra: [http.post('*/v1/loans/:id/payout-way', () => refusal(field, code))] });
    const { user } = api.open();
    const dialog = await openDialog(user);
    await user.click(dialog.getByRole('radio', { name: /^يدويًا خارج النظام/ }));
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await dialog.findByText(text)).toBeInTheDocument();
    noRawCode();
  });

  it('paid with the salary: which month, no correction by hand, and the history in words', async () => {
    const api = await setup({ calculated: true });
    api.payroll.loans!.paid(api.run, api.car.employee_id, PAID);
    const paid = api.open(api.car, PAYROLL, 'en');
    expect(await screen.findByText(/^Paid (out )?with the salary of /i)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Correct the payout record' })).toBeNull();
    expect(screen.queryByRole('button', { name: /Change how/ })).toBeNull();
    paid.unmount();
    api.payroll.loans!.unpaid(api.run, api.car.employee_id);
    api.open();
    expect(await screen.findByRole('link', { name: `ينتظر صرف راتب ${label(NOW)}` })).toBeInTheDocument();
    noRawCode();
  });

  it('the list says which loans nobody pays by hand', async () => {
    const api = await setup();
    renderScreen(<LoansPage />, { client: api.client, permissions: PAYROLL });
    const rows = await screen.findAllByRole('row');
    await waitFor(() => expect(rows.length).toBeGreaterThan(1));
    expect(screen.getAllByText('مع مسير الرواتب')).toHaveLength(3);
  });
});

describe('when the installments start', () => {
  const NOTE = /^لا يبدأ خصم الأقساط إلا بعد/;
  it('before the run: after the month of the run that pays it, above a schedule that still says this month', async () => {
    const api = await setup();
    expect(api.car.installments[0]!.due_month).toBe(NOW);
    const first = api.open();
    // Nobody knows that month yet: whether the months move is a condition, never a fact.
    expect(await screen.findByText('لا يبدأ خصم الأقساط إلا بعد شهر المسير الذي يصرف هذه السلفة. إن لم يكن أول شهر معروض بعد ذلك الشهر، تأخرت الأشهر.')).toBeInTheDocument();
    first.unmount();
    api.car.payout_way = 'OUTSIDE';
    api.open();
    await screen.findByText('جدول الأقساط', { selector: 'h2' });
    expect(screen.queryByText(NOTE)).toBeNull();
  });

  it('in the run: after its month, only for a schedule that starts too early; paid, the months have moved', async () => {
    const api = await setup({ calculated: true });
    const early = api.open();
    expect(await screen.findByText(new RegExp(`^لا يبدأ خصم الأقساط إلا بعد ${label(NOW)}`))).toBeInTheDocument();
    early.unmount();
    const later = api.open(api.marriage);
    expect(await screen.findByRole('link', { name: `ينتظر صرف راتب ${label(NOW)}` })).toBeInTheDocument();
    expect(screen.queryByText(NOTE)).toBeNull();
    later.unmount();
    api.payroll.loans!.paid(api.run, api.car.employee_id, PAID);
    api.open();
    expect(await screen.findByRole('link', { name: `صُرفت مع راتب ${label(NOW)}` })).toBeInTheDocument();
    expect(screen.queryByText(NOTE)).toBeNull();
    expect(scheduleStart(api.car)).toBe(at(1));
    expect(api.car.first_month).toBe(NOW);
  });
});

describe('words of the review of #1004', () => {
  it('a way changed before the approval is not promised before it', async () => {
    const api = await setup();
    Object.assign(api.car, { status: 'PENDING', stage: 'AWAITING_APPROVAL' });
    const { user } = api.open();
    const dialog = await openDialog(user);
    await user.click(dialog.getByRole('radio', { name: /^يدويًا خارج النظام/ }));
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('حُفظ: إذا اعتُمدت السلفة صُرفت يدويًا، ثم يُسجَّل صرفها هنا.')).toBeInTheDocument();
  });

  it('cancelling a loan of an open run says that it leaves the run', async () => {
    const api = await setup({ calculated: true });
    const { user } = api.open();
    await screen.findByRole('link', { name: /^ينتظر صرف راتب/ });
    await user.click(await screen.findByRole('button', { name: 'ألغِ السلفة' }));
    expect(within(await screen.findByRole('dialog')).getByText(`السلفة في مسير رواتب ${label(NOW)}. إن أُلغيت خرجت منه، ولزم حساب المسير من جديد.`)).toBeInTheDocument();
  });

  it('correcting a payout that a salary made has its own sentence', async () => {
    const api = await setup({ extra: [http.post('*/v1/loans/:id/disbursement/corrections', () => refusal('status', 'PAID_IN_RUN'))] });
    const loan = api.loans.loans.find((one) => one.disbursement && one.payout_way === 'OUTSIDE' && one.employee_id !== api.loans.meEmployeeId)!;
    const { user } = api.open(loan);
    await user.click(await screen.findByRole('button', { name: 'تصحيح بيانات الصرف' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(dialog.getByLabelText(/^طريقة الدفع|^طريقة الصرف/), 'CHEQUE');
    await user.type(dialog.getByLabelText(/سبب/), 'خطأ في إدخال الطريقة');
    await user.click(dialog.getByRole('button', { name: 'احفظ التصحيح' }));
    expect(await dialog.findByText(/^صُرفت هذه السلفة مع راتب، فلا يُصحَّح صرفها هنا/)).toBeInTheDocument();
  });

  it('the mock: a run whose bank file was exported keeps the loan, and a confirmed exit turns it to by hand', async () => {
    const api = await setup({ calculated: true });
    api.run.wps_exported_at = '2027-01-01T08:00:00Z';
    leaves(api.loans, api.car.employee_id);
    expect(api.car).toMatchObject({ payout_way: 'IN_RUN', payout_run_id: api.run.id });
    const { user, unmount } = api.open();
    const dialog = await openDialog(user);
    await user.click(dialog.getByRole('radio', { name: /^يدويًا خارج النظام/ }));
    await user.click(dialog.getByRole('button', { name: 'حفظ' }));
    expect(await dialog.findByText(/صُدِّر ملف البنك/)).toBeInTheDocument();
    unmount();
    api.run.wps_exported_at = null;
    const tasks = createTasksDb({ people: api.people });
    confirmMockExit(createExitPlansDb({ people: api.people }), createTaskRulesDb(), tasks, api.car.employee_id, 'settlement-1', api.loans);
    expect(api.car).toMatchObject({ payout_way: 'OUTSIDE', payout_run_id: null });
    expect(api.run.needs_recalculation).toBe(true);
  });
});

describe('who may change it (run_payout.rs)', () => {
  const loan = (more: Partial<Loan> = {}) => ({ stage: 'AWAITING_PAYOUT', payout_way: 'IN_RUN', payout_ways: ['IN_RUN', 'OUTSIDE'], installments: [], disbursement: null, ...more }) as unknown as Loan;
  const as = (code: string | null, run: PayoutRun = null, own = false) => ({ own, can: (asked: string) => asked === code, run });
  const sent: PayoutRun = { known: true, month: NOW, open: false };

  it('either right is enough, until the loan is paid or over', () => {
    for (const code of [PERMISSION.loansDisburse, PERMISSION.loansManage]) expect(payoutWayChange(loan(), as(code)).may).toBe(true);
    expect(payoutWayChange(loan({ stage: 'AWAITING_APPROVAL' }), as(PERMISSION.loansManage)).may).toBe(true);
    for (const stage of ['REPAYING', 'REPAID', 'REJECTED', 'CANCELLED'] as const) expect(payoutWayChange(loan({ stage }), as(PERMISSION.loansManage))).toEqual({ may: false, why: null });
  });

  it('a run that is not known is tried; one that was sent is not', () => {
    expect(payoutWayChange(loan(), as(PERMISSION.loansManage, { known: false, loading: false })).may).toBe(true);
    expect(payoutWayChange(loan(), as(PERMISSION.loansManage, { known: false, loading: true }))).toEqual({ may: false, why: null });
    expect(payoutWayChange(loan(), as(PERMISSION.loansManage, sent)).why).toBe('sent');
  });

  it('the run pays it: no payout and no correction by hand', () => {
    const all = { own: false, can: () => true };
    expect(loanActions(loan(), all)).toMatchObject({ disburse: false, cancel: true });
    expect(loanActions(loan({ payout_way: 'OUTSIDE' }), all).disburse).toBe(true);
    const disbursement = { paid_on: '2026-12-01' } as Loan['disbursement'];
    expect(recordActions(loan({ disbursement }), all).correctPayout).toBe(false);
    expect(recordActions(loan({ disbursement, payout_way: 'OUTSIDE' }), all).correctPayout).toBe(true);
  });
});
