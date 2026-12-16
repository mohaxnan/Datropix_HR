import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { decideChange } from '@/mocks/loansRules';
import { renderScreen } from '@/test/fakeApi';
import { LoanPage } from './LoanPage';
import { loansApi } from './loansApi';
import { ALL, HR, mockApi } from './loans.testApi';

vi.setConfig({ testTimeout: 30_000 });

type Api = ReturnType<typeof mockApi>;
const REASON = 'The bank confirmed another day.';
const EMPLOYEE = grantedPermissions([PERMISSION.loansRead, PERMISSION.loansRequest]);

/** Every write that leaves the screen. */
function watched(options: Parameters<typeof mockApi>[1] = HR) {
  const sent: Array<{ path: string; body: unknown }> = [];
  const spy = http.post('*/v1/loans/*', async ({ request }) => {
    sent.push({ path: new URL(request.url).pathname.replace(/^.*\/v1\/loans\/[^/]+/, ''), body: await request.clone().json() });
    return undefined;
  });
  return { ...mockApi([spy], options), sent };
}
const open = (api: Api, permissions = ALL, index = 0, locale: 'ar' | 'en' = 'en') =>
  renderScreen(<LoanPage id={api.db.loans[index]!.id} />, { client: api.client, permissions, locale });
const button = (name: string) => screen.findByRole('button', { name });

/** The owner of the first loan asks to pay early; the approver agrees. */
async function approvedEarlyPayment({ db, client }: Api) {
  const signedIn = db.meEmployeeId;
  db.meEmployeeId = db.loans[0]!.employee_id;
  await loansApi.requestChange(client, db.loans[0]!.id, { kind: 'SETTLE' });
  db.meEmployeeId = signedIn;
  decideChange(db, db.changes[0]!.id, true);
  return db.changes[0]!;
}
const noRawCode = () => expect(document.body.textContent).not.toMatch(/NOT_PAID|WITHDRAWN|DISBURSEMENT_CORRECTED|CHANGE_CLOSED|NOT_APPLIED|(timeline|outcome|status)\./);

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('HR corrects a recorded payout', () => {
  async function start(api: Api) {
    const { user } = open(api);
    await user.click(await button('Correct the payout record'));
    return { user, dialog: within(await screen.findByRole('dialog', { name: 'Correct the payout record of the loan' })) };
  }

  it('shows before and after, says that no money and no payroll run changes, and sends it once', async () => {
    const api = watched();
    const loan = api.db.loans[0]!;
    const before = structuredClone(loan);
    const { user, dialog } = await start(api);
    expect(dialog.getByText('You have not changed anything yet.')).toBeInTheDocument();
    expect(dialog.getByText(/The loan stays 12,000\.00 SAR.*No payroll run changes, whether it is calculated, approved or locked\./)).toBeInTheDocument();
    expect(dialog.queryByLabelText(/^Note/)).toBeNull();

    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CHEQUE');
    const changes = within(dialog.getByRole('region', { name: 'What will change' }));
    expect(changes.getByText('Bank transfer')).toBeInTheDocument();
    expect(changes.getByText('Cheque')).toBeInTheDocument();
    expect(changes.queryByText('Payment date')).toBeNull();

    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(0);

    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.dblClick(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(await screen.findByText('The correction is saved. No amount, installment or payroll run changed.')).toBeInTheDocument();
    expect(api.sent).toEqual([
      {
        path: '/disbursement/corrections',
        body: { paid_on: '2026-12-01', method: 'CHEQUE', reference: before.disbursement!.reference, reason: REASON, corrections_seen: 0 },
      },
    ]);
    expect(api.db.loans[0]!.installments).toEqual(before.installments);

    const payout = within(screen.getByRole('region', { name: 'Payout' }));
    expect(payout.getByText('This record was corrected after it was saved. You see the latest correction.')).toBeInTheDocument();
    await user.click(payout.getByText('The first entry and the corrections'));
    const entries = payout.getAllByRole('listitem').map((item) => item.textContent);
    expect(entries[0]).toMatch(/^First entry, .*Bank transfer/);
    expect(entries[1]).toMatch(/^Correction of .*Cheque.*Reason: The bank confirmed another day\./);
    expect(await screen.findByText('The payout record was corrected. The amount and the schedule did not change.')).toBeInTheDocument();
    noRawCode();
  });

  it('asks for a real change before it sends anything', async () => {
    const api = watched();
    const { user, dialog } = await start(api);
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(dialog.getByText(/^The date, method and reference number are the same as before/)).toBeInTheDocument();
    expect(api.sent).toHaveLength(0);
  });

  it('is refused when somebody else corrected it meanwhile, then shows that correction and can be saved', async () => {
    const api = watched();
    const { user, dialog } = await start(api);
    const loan = api.db.loans[0]!;
    loan.disbursement = {
      ...loan.disbursement!,
      method: 'CASH',
      first_entry: { paid_on: '2026-12-01', method: 'BANK_TRANSFER', reference: loan.disbursement!.reference },
      corrections: [{ paid_on: '2026-12-01', method: 'CASH', reference: loan.disbursement!.reference, reason: REASON, corrected_at: '2026-12-02T08:00:00Z' }],
    };
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CHEQUE');
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(await dialog.findByText(/^Someone else corrected the payout record after you opened it/)).toBeInTheDocument();
    expect(await within(dialog.getByRole('region', { name: 'What will change' })).findByText('Cash')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(await screen.findByText(/^The correction is saved/)).toBeInTheDocument();
    expect(api.sent.at(-1)!.body).toMatchObject({ corrections_seen: 1, method: 'CHEQUE' });
  });

  it('puts a refused date under its field', async () => {
    const api = watched();
    const { user, dialog } = await start(api);
    api.db.loans[0]!.decided_at = '2026-12-03T08:00:00Z';
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CHEQUE');
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(await dialog.findByText('The date cannot be before the loan was approved.')).toBeInTheDocument();
  });

  it.each([
    ['without the right to record payouts', grantedPermissions([PERMISSION.loansRead, PERMISSION.loansManage]), HR, 0, 'Early settlement'],
    ['on their own loan', ALL, { meIndex: 0 }, 0, 'Ask for a change'],
    ['before the payout is recorded', ALL, HR, 3, 'Record payout'],
  ])('is not offered %s', async (_why, permissions, options, index, offered) => {
    const api = watched(options);
    open(api, permissions, index);
    // What this person may do is on the screen, so it is known whose loan it is.
    await button(offered);
    expect(screen.queryByRole('button', { name: 'Correct the payout record' })).toBeNull();
  });
});

describe('an approved early payment that nobody paid', () => {
  it('HR closes it with a reason: the balance stays, it is sent once, and the request says why', async () => {
    const api = watched();
    const request = await approvedEarlyPayment(api);
    const before = api.db.loans[0]!.outstanding;
    api.sent.length = 0;
    const { user } = open(api);
    await user.click(await button('Close without payment'));
    const dialog = within(await screen.findByRole('dialog', { name: 'Close the early-payment request without payment' }));
    expect(dialog.getByText(/^No payment is recorded\..*no payroll run changes.*The next installment is 2,000\.00 SAR in /)).toBeInTheDocument();
    expect(dialog.getByText('6,000.00')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Close the request without payment' }));
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(0);

    await user.type(dialog.getByLabelText(/^Reason/), 'No money came in.');
    await user.dblClick(dialog.getByRole('button', { name: 'Close the request without payment' }));
    expect(await screen.findByText(/^The request is closed without payment/)).toBeInTheDocument();
    expect(api.sent).toEqual([{ path: `/change-requests/${request.id}/close`, body: { reason: 'No money came in.' } }]);
    expect(api.db.loans[0]!.outstanding).toBe(before);
    const list = within(await screen.findByRole('region', { name: 'Change requests' }));
    expect(await list.findByText('Closed without payment')).toBeInTheDocument();
    expect(list.getByText(/^HR closed the request because the amount was not paid/)).toBeInTheDocument();
    expect(list.getByText('Reason for ending it: No money came in.')).toBeInTheDocument();
    expect(list.queryByRole('button')).toBeNull();
    expect(await screen.findByText('The approved early-payment request ended without a payment.')).toBeInTheDocument();
    noRawCode();
  });

  it('the employee withdraws their own, without having to say why, in Arabic', async () => {
    const api = watched({ meIndex: 0 });
    const request = await approvedEarlyPayment(api);
    api.sent.length = 0;
    const { user } = open(api, EMPLOYEE, 0, 'ar');
    await user.click(await button('سحب الطلب'));
    const dialog = within(await screen.findByRole('dialog', { name: 'سحب طلب السداد المبكر' }));
    await user.click(dialog.getByRole('button', { name: 'اسحب الطلب' }));
    expect(await screen.findByText(/^سُحب الطلب\./)).toBeInTheDocument();
    expect(api.sent).toEqual([{ path: `/change-requests/${request.id}/withdraw`, body: { reason: null } }]);
    expect(await screen.findByText('سحبه الموظف')).toBeInTheDocument();
    expect(await screen.findByText('انتهى طلب السداد المبكر المعتمد دون سداد.')).toBeInTheDocument();
    noRawCode();
  });

  it('says so when it was paid, closed or withdrawn meanwhile', async () => {
    const api = watched();
    const request = await approvedEarlyPayment(api);
    const { user } = open(api);
    await user.click(await button('Close without payment'));
    const dialog = within(await screen.findByRole('dialog'));
    request.status = 'APPLIED';
    await user.type(dialog.getByLabelText(/^Reason/), 'No money came in.');
    await user.click(dialog.getByRole('button', { name: 'Close the request without payment' }));
    expect(await dialog.findByText(/^This request no longer waits for a payment/)).toBeInTheDocument();
  });

  it.each([
    ['HR without the right to manage loans', grantedPermissions([PERMISSION.loansRead, PERMISSION.loansDisburse]), HR],
    ['an employee without the right to ask', grantedPermissions([PERMISSION.loansRead]), { meIndex: 0 }],
  ])('%s is offered neither', async (_who, permissions, options) => {
    const api = watched(options);
    await approvedEarlyPayment(api);
    open(api, permissions);
    const list = within(await screen.findByRole('region', { name: 'Change requests' }));
    expect(await list.findByText('Approved, awaiting the payment record')).toBeInTheDocument();
    expect(list.queryByRole('button')).toBeNull();
  });

  it('is not offered while the request still waits for approval', async () => {
    const api = watched();
    await approvedEarlyPayment(api);
    Object.assign(api.db.changes[0]!, { status: 'PENDING' });
    open(api);
    const list = within(await screen.findByRole('region', { name: 'Change requests' }));
    expect(await list.findByText('Waiting for approval')).toBeInTheDocument();
    expect(list.queryByRole('button')).toBeNull();
  });
});

it('an event of a newer server reads as a sentence, not as a code', async () => {
  const api = mockApi([
    http.get('*/v1/loans/:id/timeline', () =>
      HttpResponse.json({ items: [{ at: '2026-12-02T08:00:00Z', kind: 'SOMETHING_NEW', month: null, to_month: null, amount: null, count: null, reason: null, change_request_id: null }] }),
    ),
  ], HR);
  open(api);
  expect(await screen.findByText('Another change to the loan was recorded.')).toBeInTheDocument();
  expect(document.body.textContent).not.toContain('SOMETHING_NEW');
});
