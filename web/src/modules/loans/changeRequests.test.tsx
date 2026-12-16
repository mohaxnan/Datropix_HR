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

  it('is told when another request was sent meanwhile', async () => {
    const api = mockApi();
    const { user, dialog } = await ask(api);
    await filed(api, { kind: 'SETTLE' });
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 5/ }));
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await dialog.findByText(/^A change request for this loan is already waiting for approval/)).toBeInTheDocument();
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
    expect(within(items[0]!).queryByRole('button')).toBeNull();
    expect(within(items[1]!).getByText('تأجيل القسطين 4، 5')).toBeInTheDocument();
    expect(within(items[1]!).getByText('نُفّذ')).toBeInTheDocument();
    expect(within(items[2]!).getByText('تأجيل الأقساط 4، 5، 6')).toBeInTheDocument();
    expect(within(items[2]!).getByText('لم يتغير الجدول: بلغت السلفة حد التأجيل السنوي.')).toBeInTheDocument();
    expect(within(items[3]!).getByText('مرفوض')).toBeInTheDocument();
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
