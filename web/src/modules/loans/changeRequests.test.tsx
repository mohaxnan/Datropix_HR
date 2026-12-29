import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { decideChange } from '@/mocks/loansRules';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { loansApi } from './loansApi';
import { ALL, HR, mockApi } from './loans.testApi';
import type { LoanChangeInput } from './loanTypes';

vi.setConfig({ testTimeout: 20_000 });

type Api = ReturnType<typeof mockApi>;
const EMPLOYEE = grantedPermissions([PERMISSION.loansRead, PERMISSION.loansRequest]);
const open = (api: Api, locale: 'ar' | 'en' = 'en', permissions = EMPLOYEE, index = 0) =>
  renderScreen(<LoanPage id={api.db.loans[index]!.id} />, { client: api.client, permissions, locale });
const button = (name: string) => screen.findByRole('button', { name });
const requests = () => screen.findByRole('region', { name: 'Change requests' });

/** A request of the loan's owner, then the approver's decision. */
async function filed(api: Api, input: LoanChangeInput, approved?: boolean) {
  const { db, client } = api;
  const signedIn = db.meEmployeeId;
  db.meEmployeeId = db.loans[0]!.employee_id;
  await loansApi.requestChange(client, db.loans[0]!.id, input);
  db.meEmployeeId = signedIn;
  if (approved !== undefined) decideChange(db, db.changes[0]!.id, approved);
  return db.changes[0]!;
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('an employee asks for a change to their own loan', () => {
  async function ask(api: Api) {
    const { user } = open(api);
    expect(await screen.findByText('You have not asked for any change to this loan.')).toBeInTheDocument();
    await user.click(await button('Ask for a change'));
    return { user, dialog: within(await screen.findByRole('dialog', { name: 'Ask for a change to your loan' })) };
  }

  it('postpones: sends the request, shows it as waiting, and changes nothing yet', async () => {
    const api = mockApi();
    const { user, dialog } = await ask(api);
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(dialog.getByText('Choose at least one installment.')).toBeInTheDocument();
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 5/ }));
    await user.type(dialog.getByLabelText(/^Reason/), 'Travel');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('Your request was sent for approval. Its state is shown below.')).toBeInTheDocument();
    const list = within(await requests());
    expect(await list.findByText('Postpone installment 5')).toBeInTheDocument();
    expect(list.getByText('Waiting for approval')).toBeInTheDocument();
    expect(list.getByRole('link', { name: 'Open the approval request' })).toHaveAttribute('href', `/requests/${api.db.changes[0]!.approval_request_id}`);
    expect(api.db.loans[0]!.schedule_version).toBe(1);
    // One request at a time.
    expect(screen.queryByRole('button', { name: 'Ask for a change' })).toBeNull();
  });

  it('reschedules: the server shows the plan before the request is sent', async () => {
    const api = mockApi();
    const { user, dialog } = await ask(api);
    await user.click(dialog.getByRole('radio', { name: 'Reschedule what is left' }));
    await user.click(dialog.getByRole('radio', { name: 'Monthly amount' }));
    await user.type(dialog.getByLabelText(/^Monthly installment in SAR/), '1000');
    await user.click(dialog.getByRole('button', { name: 'Show the new plan' }));
    expect(await dialog.findByRole('table', { name: 'Installments after the change' })).toBeInTheDocument();
    expect(api.db.changes).toHaveLength(0);
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await within(await requests()).findByText(/^Reschedule at 1,000\.00 SAR a month from /)).toBeInTheDocument();
    expect(api.db.changes[0]).toMatchObject({ kind: 'RESCHEDULE', monthly_amount: 100_000, installment_count: null, reason: null });
  });

  it('pays a part early: the server checks the amount', async () => {
    const api = mockApi();
    const { user, dialog } = await ask(api);
    await user.click(dialog.getByRole('radio', { name: 'Pay early' }));
    await user.click(dialog.getByRole('radio', { name: 'A part of it' }));
    await user.type(dialog.getByLabelText(/^Amount in SAR/), '9000');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText('This is more than what is left outside calculated payroll runs.')).toBeInTheDocument();
    await user.clear(dialog.getByLabelText(/^Amount in SAR/));
    await user.type(dialog.getByLabelText(/^Amount in SAR/), '2500');
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await within(await requests()).findByText('Pay 2,500.00 SAR early · Fewer installments of the same amount')).toBeInTheDocument();
  });

  it('is not offered a second early payment while an approved one waits for its record', async () => {
    const api = mockApi();
    await filed(api, { kind: 'SETTLE' }, true);
    const { user } = open(api);
    await user.click(await button('Ask for a change'));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByRole('radio', { name: 'Postpone installments' })).toBeInTheDocument();
    expect(dialog.queryByRole('radio', { name: 'Pay early' })).toBeNull();
  });

  it('is told when another request was sent meanwhile', async () => {
    const api = mockApi();
    const { user, dialog } = await ask(api);
    await filed(api, { kind: 'SETTLE' });
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 5/ }));
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText(/^An earlier change request for this loan is still open/)).toBeInTheDocument();
    expect(api.db.changes).toHaveLength(1);
  });

  it('sees the earlier requests and what became of each', async () => {
    const api = mockApi();
    await filed(api, { kind: 'POSTPONE', installment_seqs: [4] }, false);
    await filed(api, { kind: 'POSTPONE', installment_seqs: [6, 4, 5] }, true);
    await filed(api, { kind: 'POSTPONE', installment_seqs: [4, 5] }, true);
    await filed(api, { kind: 'SETTLE' }, true);
    open(api, 'ar');
    const list = within(await screen.findByRole('region', { name: 'طلبات تغيير السلفة' }));
    const items = await list.findAllByRole('listitem');
    expect(items).toHaveLength(4);
    expect(within(items[0]!).getByText('سداد كل المتبقي مبكرًا')).toBeInTheDocument();
    expect(within(items[0]!).getByText('معتمد، بانتظار تسجيل السداد')).toBeInTheDocument();
    expect(within(items[0]!).getByText(/^ادفع المبلغ خارج النظام/)).toBeInTheDocument();
    // Recording the payment is HR's; the employee can only take the request back.
    expect(within(items[0]!).getAllByRole('button').map((item) => item.textContent)).toEqual(['سحب الطلب']);
    expect(within(items[1]!).getByText('تأجيل القسطين 4، 5')).toBeInTheDocument();
    expect(within(items[1]!).getByText('نُفّذ')).toBeInTheDocument();
    expect(within(items[2]!).getByText('تأجيل الأقساط 4، 5، 6')).toBeInTheDocument();
    expect(within(items[2]!).getByText('لم يتغير الجدول: بلغت السلفة حد التأجيل السنوي.')).toBeInTheDocument();
    expect(within(items[3]!).getByText('مرفوض')).toBeInTheDocument();
  });

  it.each([
    ['MONTH_CLOSED', 'لم يتغير الجدول: رواتب أحد الأشهر أُرسلت أو اعتُمدت أو أُقفلت أو تُخطّيت قبل صدور القرار.', /^The schedule did not change: the payroll of one of the months was sent/],
    ['LOCKED_MONTH', 'لم يتغير الجدول: رواتب الشهر المطلوب أو شهر بعده أُرسلت أو اعتُمدت أو أُقفلت أو تُخطّيت.', /^The schedule did not change: the payroll of the requested month, or of a later one, was sent/],
    ['PAYROLL_BUSY', 'لم يتغير الجدول: كان تغيير آخر يُحفظ عند تطبيق القرار.', /^The schedule did not change: another change was being saved/],
  ])('an approved request that was not applied says why: %s', async (code, ar, en) => {
    for (const [locale, text] of [['ar', ar], ['en', en]] as const) {
      const api = mockApi();
      Object.assign(await filed(api, { kind: 'POSTPONE', installment_seqs: [4] }, true), { status: 'NOT_APPLIED', outcome_code: code });
      const { unmount } = open(api, locale);
      expect(await screen.findByText(text)).toBeInTheDocument();
      unmount();
    }
  });

  it.each([
    ['without the permission to request', 0, grantedPermissions([PERMISSION.loansRead])],
    ['on the loan of someone else', 7, EMPLOYEE],
  ])('is not offered %s', async (_case, meIndex, permissions) => {
    open(mockApi([], { meIndex }), 'en', permissions);
    await screen.findByRole('list', { name: 'Loan history' });
    expect(screen.queryByRole('button', { name: 'Ask for a change' })).toBeNull();
  });

  it('a failure to read the requests is said, with a retry, and asking is not offered', async () => {
    const api = mockApi([http.get('*/v1/loans/:loanId/change-requests', () => new HttpResponse(null, { status: 500 }))]);
    open(api);
    expect(await within(await requests()).findByRole('button', { name: /retry|again/i })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Ask for a change' })).toBeNull();
  });
});

describe('HR records the payment of an approved request', () => {
  it('fills in the amount asked for and closes the request', async () => {
    const api = mockApi([], HR);
    const change = await filed(api, { kind: 'SETTLE', amount: 250_000, effect: 'SMALLER_INSTALLMENTS' }, true);
    const { user } = open(api, 'en', ALL);
    const list = within(await requests());
    await user.click(await list.findByRole('button', { name: 'Record payment' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Settle the loan early' }));
    expect(dialog.getByText(/^This payment closes the employee's approved request of /)).toBeInTheDocument();
    expect(dialog.getByLabelText(/^Amount in SAR/)).toHaveValue('2500.00');
    expect(dialog.getByRole('radio', { name: 'The same number at a lower amount' })).toBeChecked();
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    expect(await screen.findByText('A payment of 2,500.00 SAR is recorded. 3,500.00 SAR is left, as the schedule below shows.')).toBeInTheDocument();
    expect(change.status).toBe('APPLIED');
    expect(await within(await requests()).findByText('Applied')).toBeInTheDocument();
  });

  it('the general action answers the approved request too', async () => {
    const api = mockApi([], HR);
    const change = await filed(api, { kind: 'SETTLE' }, true);
    const { user } = open(api, 'en', ALL);
    await within(await requests()).findByRole('button', { name: 'Record payment' });
    await user.click(await button('Early settlement'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    await waitFor(() => expect(change.status).toBe('APPLIED'));
    expect(api.db.loans[0]!.stage).toBe('REPAID');
  });

  const settleDialog = async () => within(await screen.findByRole('dialog', { name: 'Settle the loan early' }));
  const CHANGES = '*/v1/loans/:loanId/change-requests';

  async function pay(api: Api, user: ReturnType<typeof open>['user'], dialog: Awaited<ReturnType<typeof settleDialog>>) {
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
  }

  it('is not offered before the requests are read, then answers the approved one', async () => {
    let answer = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    // Returns nothing once released: the next handler, the mock's own, answers.
    const api = mockApi([http.get(CHANGES, async () => void (await held))], HR);
    const change = await filed(api, { kind: 'SETTLE' }, true);
    const { user } = open(api, 'en', ALL);
    await button('Postpone installments');
    expect(screen.queryByRole('button', { name: 'Early settlement' })).toBeNull();
    answer();
    await user.click(await button('Early settlement'));
    const dialog = await settleDialog();
    expect(dialog.getByText(/^This payment closes the employee's approved request of /)).toBeInTheDocument();
    await pay(api, user, dialog);
    await waitFor(() => expect(change.status).toBe('APPLIED'));
  });

  it('is not offered when the requests cannot be read: says why, and a retry brings it back', async () => {
    let broken = true;
    const api = mockApi([http.get(CHANGES, () => (broken ? new HttpResponse(null, { status: 500 }) : undefined))], HR);
    await filed(api, { kind: 'SETTLE' }, true);
    const { user } = open(api, 'en', ALL);
    const list = within(await requests());
    const retry = await list.findByRole('button', { name: /retry|again/i });
    expect(list.getByText(/^The employee's requests could not be read/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Early settlement' })).toBeNull();
    broken = false;
    await user.click(retry);
    await user.click(await button('Early settlement'));
    expect((await settleDialog()).getByText(/^This payment closes the employee's approved request of /)).toBeInTheDocument();
  });

  it('says that the payment belongs to a request approved meanwhile, then records it there', async () => {
    const api = mockApi([], HR);
    const { user } = open(api, 'en', ALL);
    await user.click(await button('Early settlement'));
    const dialog = await settleDialog();
    const change = await filed(api, { kind: 'SETTLE' }, true);
    await pay(api, user, dialog);
    expect(await dialog.findByText(/^The employee has an approved early-payment request that waits for its payment/)).toBeInTheDocument();
    expect(dialog.queryByText(/is no longer waiting for a payment/)).toBeNull();
    expect(await dialog.findByText(/^This payment closes the employee's approved request of /)).toBeInTheDocument();
    expect(api.db.loans[0]!.stage).toBe('REPAYING');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    await waitFor(() => expect(change.status).toBe('APPLIED'));
  });

  it('a request approved after a payment says that nothing is left to record', async () => {
    const api = mockApi([], HR);
    const loan = api.db.loans[0]!;
    await filed(api, { kind: 'SETTLE', amount: 200_000 });
    await loansApi.settle(api.client, loan.id, {
      amount: 200_000,
      paid_on: api.db.today,
      method: 'CASH',
      schedule_version: loan.schedule_version,
    });
    decideChange(api.db, api.db.changes[0]!.id, true);
    open(api, 'en', ALL);
    const list = within(await requests());
    expect(await list.findByText(/^No payment is left to record for this request/)).toBeInTheDocument();
    expect(list.queryByRole('button', { name: 'Record payment' })).toBeNull();
  });

  it('a request approved meanwhile is answered by the retry after a refusal, never passed by', async () => {
    let broken = false;
    const api = mockApi([http.get(CHANGES, () => (broken ? new HttpResponse(null, { status: 500 }) : undefined))], HR);
    const loan = api.db.loans[0]!;
    const { user } = open(api, 'en', ALL);
    await user.click(await button('Early settlement'));
    const dialog = await settleDialog();
    const change = await filed(api, { kind: 'SETTLE' }, true);
    loan.schedule_version += 1;
    broken = true;
    await pay(api, user, dialog);
    // Refused as out of date; the requests cannot be read again, so nothing can be sent.
    const again = await dialog.findByRole('button', { name: 'Read the requests again' });
    expect(loan.stage).toBe('REPAYING');
    broken = false;
    await user.click(again);
    expect(await dialog.findByText(/^This payment closes the employee's approved request of /)).toBeInTheDocument();
    await user.click(await dialog.findByRole('button', { name: 'Record payment' }));
    await waitFor(() => expect(change.status).toBe('APPLIED'));
  });

  it.each([
    ['en', 'Early settlement', 'A part of it', /no longer deducted from salary/, /The installments that remain are still deducted from salary/],
    ['ar', 'سداد مبكر', 'جزء منه', /لا تُخصم من الراتب بعد ذلك/, /وما يبقى منها يستمر خصمه من الراتب/],
  ] as const)('a part payment does not say that deductions stop (%s)', async (locale, action, part, stops, goesOn) => {
    const { user } = open(mockApi([], HR), locale, ALL);
    await user.click(await button(action));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(stops)).toBeInTheDocument();
    expect(dialog.queryByText(goesOn)).toBeNull();
    await user.click(dialog.getByRole('radio', { name: part }));
    expect(dialog.getByText(goesOn)).toBeInTheDocument();
    expect(dialog.queryByText(stops)).toBeNull();
  });

  it('says so when the request is no longer waiting', async () => {
    const api = mockApi([], HR);
    const change = await filed(api, { kind: 'SETTLE' }, true);
    const { user } = open(api, 'en', ALL);
    await user.click(await within(await requests()).findByRole('button', { name: 'Record payment' }));
    const dialog = within(await screen.findByRole('dialog'));
    change.status = 'APPLIED';
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    expect(await dialog.findByText(/^The employee's request is no longer waiting for a payment/)).toBeInTheDocument();
    expect(api.db.loans[0]!.stage).toBe('REPAYING');
  });

  it('a reader sees the request without the button, and no empty section', async () => {
    const reader = grantedPermissions([PERMISSION.loansRead, PERMISSION.loansRequestOnBehalf]);
    const api = mockApi([], HR);
    const { unmount } = open(api, 'en', reader);
    await screen.findByRole('list', { name: 'Loan history' });
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Change requests' })).toBeNull());
    unmount();
    await filed(api, { kind: 'SETTLE' }, true);
    open(api, 'en', reader);
    const list = within(await requests());
    expect(await list.findByText(/^The request is approved\. Deductions continue as usual/)).toBeInTheDocument();
    expect(list.queryByRole('button')).toBeNull();
    expect(list.queryByRole('link')).toBeNull();
  });
});

describe('the loan history', () => {
  it('says what happened in order, with months and amounts from the server', async () => {
    const api = mockApi([], HR);
    const loan = api.db.loans[0]!;
    const { user } = open(api, 'en', ALL);
    const history = within(await screen.findByRole('list', { name: 'Loan history' }));
    const items = history.getAllByRole('listitem').map((item) => item.textContent);
    expect(items).toHaveLength(6);
    expect(items[0]).toContain('The loan was requested.');
    expect(items[2]).toContain('A payout of 12,000.00 SAR to the employee was recorded.');
    expect(items[3]).toMatch(/installment was deducted: 2,000\.00 SAR\./);

    await user.click(await button('Postpone installments'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 6/ }));
    await user.type(dialog.getByLabelText(/^Reason/), 'Agreed with the employee');
    await user.click(dialog.getByRole('button', { name: 'Postpone the chosen installments' }));
    expect(await screen.findByText(/^The .+ installment was postponed to .+\.$/)).toBeInTheDocument();
    expect(screen.getByText('Reason: Agreed with the employee')).toBeInTheDocument();
    expect(loan.installments.at(-1)!.postponed_from_month).toBe(shiftMonth(loan.installments.at(-1)!.due_month, -1));
  });

  it('a failure offers a retry and keeps the rest of the page', async () => {
    const api = mockApi([http.get('*/v1/loans/:loanId/timeline', () => new HttpResponse(null, { status: 500 }))], HR);
    open(api, 'en', ALL);
    const section = within(await screen.findByRole('region', { name: 'Loan history' }));
    expect(await section.findByRole('button', { name: /retry|again/i })).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'Installment schedule' })).toBeInTheDocument();
  });
});
