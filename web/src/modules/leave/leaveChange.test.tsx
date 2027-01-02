import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type HttpHandler, http } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { assignMock, createApprovalsDb, createApprovalsHandlers, MOCK_COLLEAGUE, MOCK_ME } from '@/mocks/approvalsHandlers';
import { sendLeaveChange } from '@/mocks/leaveChangeHandlers';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, seed } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import type { ApiFailure } from '@/lib/apiResult';
import { refusalOf } from '@/modules/approvals/standIn';
import { readFacts } from '@/modules/approvals/requestFacts';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { renderScreen } from '@/test/fakeApi';
import { LeaveBalancesPage } from './LeaveBalancesPage';
import { MyLeavePage } from './MyLeavePage';
import { changeRefusal, dateError, reasonError, toChangeInput } from './leaveChangeModel';
import type { LeavePayRun, LeaveRequest } from './leaveTypes';

vi.setConfig({ testTimeout: 20_000 });

const TODAY = '2027-03-21';
const EMPLOYEE = [PERMISSION.leaveRead, PERMISSION.leaveSubmit];
const MANAGER = [PERMISSION.leaveRead, PERMISSION.leaveSubmit, PERMISSION.employeeRead];
const HR = [...MANAGER, PERMISSION.leaveSubmitOnBehalf];
const REASON = 'The trip ended sooner than planned';

function mockApi(first: HttpHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, today: TODAY, withRequests: false });
  const sent: unknown[] = [];
  const client = createMockApiClient([
    ...first,
    http.post('*/v1/leave/requests/:id/changes', async ({ request }) => {
      sent.push(await request.clone().json());
    }),
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(db),
  ]);
  const add = (n: number, from: string, to: string, code = 'ANNUAL'): LeaveRequest => {
    seed(db, db.employees[n]!.id, code, from, to, 'APPROVED');
    return db.requests.at(-1)!;
  };
  return { client, db, approvals, sent, add };
}

const run = (status: LeavePayRun['status']): LeavePayRun => ({
  run_id: '80000000-0000-4000-8000-000000000001',
  legal_entity_id: '90000000-0000-4000-8000-000000000001',
  period_start: '2027-03-01',
  period_end: '2027-03-31',
  status,
});

const settledAnswer = () =>
  HttpResponse.json({ error: { code: 'CONFLICT', message: 'A final settlement counted this leave.', details: [{ field: 'settlement', code: 'SETTLED', message: '' }] } }, { status: 409 });

const setDate = (dialog: HTMLElement, label: RegExp, value: string) => fireEvent.change(within(dialog).getByLabelText(label), { target: { value } });
const actionsIn = (table: HTMLElement) => within(table).queryAllByRole('button').map((button) => button.textContent);
const openMine = (api: ReturnType<typeof mockApi>, locale: 'ar' | 'en' = 'en') => renderScreen(<MyLeavePage />, { client: api.client, locale, permissions: grantedPermissions(EMPLOYEE) });

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  vi.useFakeTimers({ toFake: ['Date'], now: new Date(`${TODAY}T09:00:00Z`) });
});
afterEach(() => vi.useRealTimers());

describe('my leave: asking for a change of an approved leave', () => {
  it('offers what the server says is open, and nothing else', async () => {
    const api = mockApi();
    api.add(0, '2027-03-18', '2027-03-25');
    openMine(api);
    const table = await screen.findByRole('table', { name: 'Leave requests' });
    await waitFor(() => expect(actionsIn(table)).toEqual(expect.arrayContaining(['Extend the leave', 'Return early'])));
    expect(actionsIn(table)).not.toContain('Ask to cancel the leave');
    expect(actionsIn(table)).not.toContain('Confirm the return');
  });

  it('an early return shows the preview, is sent once, and the leave stays as it was', async () => {
    const api = mockApi();
    const leave = api.add(0, '2027-03-18', '2027-03-25');
    api.db.payRuns = [run('LOCKED')];
    const { user } = openMine(api);
    await user.click(await screen.findByRole('button', { name: /^Return early: / }));
    const dialog = await screen.findByRole('dialog', { name: 'Return early' });
    const label = /^First day back at work/;
    await within(dialog).findByLabelText(label);
    // Nothing is said of days or pay before the server was asked.
    expect(within(dialog).queryByText('Effect once approved')).not.toBeInTheDocument();
    setDate(dialog, label, '2027-03-18');
    await user.click(within(dialog).getByRole('button', { name: 'Send for approval' }));
    expect(await within(dialog).findByText(/The day of return is after .* and not later than/)).toBeInTheDocument();
    expect(api.sent).toEqual([]);

    setDate(dialog, label, '2027-03-24');
    // Not before the effect of this very day is shown.
    expect(within(dialog).getByRole('button', { name: 'Send for approval' })).toBeDisabled();
    const effect = await within(dialog).findByRole('region', { name: 'Effect once approved' });
    const days = within(effect).getByRole('row', { name: /^Days of leave/ });
    expect(within(days).getAllByRole('cell').map((cell) => cell.textContent)).toEqual(['6 days', '4 days']);
    expect(within(effect).getByText('March 2027 · Locked')).toBeInTheDocument();
    expect(within(effect).getByText(/locked and does not change/)).toBeInTheDocument();
    expect(within(effect).getByText(/the salary you were paid may not match your leave/)).toBeInTheDocument();
    expect(within(effect).getByText(/^After an early return, every working day .* counts as absence/)).toBeInTheDocument();
    await user.dblClick(within(dialog).getByRole('button', { name: 'Send for approval' }));
    expect(await screen.findByText(/The early return was sent for approval/)).toBeInTheDocument();
    expect(api.sent).toEqual([{ kind: 'EARLY_RETURN', return_date: '2027-03-24' }]);
    expect(leave).toMatchObject({ status: 'APPROVED', end_date: '2027-03-25' });
    expect(await screen.findByText('Waiting for approval: Return early')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Return early: / })).not.toBeInTheDocument();
    const changes = await screen.findByRole('table', { name: 'My leave change requests' });
    expect(within(changes).getByText('2 days fewer')).toBeInTheDocument();
  });

  it('a cancellation shows its effect before the reason is written, and is not sent without it', async () => {
    const api = mockApi();
    api.add(0, '2027-04-04', '2027-04-08');
    const { user } = openMine(api);
    await user.click(await screen.findByRole('button', { name: /^Ask to cancel the leave: / }));
    const dialog = await screen.findByRole('dialog', { name: 'Ask to cancel the leave' });
    const effect = await within(dialog).findByRole('region', { name: 'Effect once approved' });
    expect(within(effect).getByText('No leave')).toBeInTheDocument();
    expect(within(effect).getByText('No payroll run has a changed day.')).toBeInTheDocument();
    expect(within(effect).getByText(/^After the cancellation, every working day .* counts as absence/)).toBeInTheDocument();
    expect(within(effect).queryByText(/may not match/)).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Send for approval' }));
    expect(await within(dialog).findByText('This field is required.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
    await user.click(within(dialog).getByRole('button', { name: 'Send for approval' }));
    await waitFor(() => expect(api.sent).toEqual([{ kind: 'CANCEL', reason: REASON }]));
  });

  it('an extension above the balance is refused with the days left', async () => {
    const api = mockApi();
    api.add(0, '2027-03-18', '2027-03-25');
    const { user } = openMine(api);
    await user.click(await screen.findByRole('button', { name: /^Extend the leave: / }));
    const dialog = await screen.findByRole('dialog', { name: 'Extend the leave' });
    await within(dialog).findByLabelText(/^New last day of the leave/);
    setDate(dialog, /^New last day of the leave/, '2028-02-25');
    expect(await within(dialog).findByText(/not enough for the added days\. Available for them: .*day/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Send for approval' }));
    expect(api.sent).toEqual([]);
  });

  it('a change that is not open any more says so, and the page is read again', async () => {
    const api = mockApi();
    const leave = api.add(0, '2027-03-18', '2027-03-25');
    const { user } = openMine(api);
    const button = await screen.findByRole('button', { name: /^Extend the leave: / });
    sendLeaveChange(api.db, leave, { kind: 'EXTEND', end_date: '2027-03-28' });
    await user.click(button);
    const dialog = await screen.findByRole('dialog', { name: 'Extend the leave' });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('This request is not available for this leave now.');
    expect(within(dialog).queryByRole('button', { name: 'Send for approval' })).not.toBeInTheDocument();
    await user.click(within(dialog).getAllByRole('button', { name: 'Close' })[0]!);
    expect(await screen.findByText('Waiting for approval: Extend the leave')).toBeInTheDocument();
  });

  it('the effect could not be read: it says so, and nothing can be sent', async () => {
    const api = mockApi([http.post('*/v1/leave/requests/:id/changes/preview', () => HttpResponse.json({ error: { code: 'INTERNAL', message: '', details: [] } }, { status: 500 }))]);
    api.add(0, '2027-04-04', '2027-04-08');
    const { user } = openMine(api);
    await user.click(await screen.findByRole('button', { name: /^Ask to cancel the leave: / }));
    const dialog = await screen.findByRole('dialog', { name: 'Ask to cancel the leave' });
    expect(await within(dialog).findByRole('button', { name: /again/i })).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: 'Send for approval' })).toBeDisabled();
  });

  it('an approved change that was not applied sends the employee to HR and promises nothing', async () => {
    const api = mockApi();
    const change = sendLeaveChange(api.db, api.add(0, '2027-03-18', '2027-03-25'), { kind: 'EXTEND', end_date: '2027-03-28' });
    Object.assign(change, { status: 'CANCELLED', not_applied: 'PAYROLL_LOCKED' });
    openMine(api);
    const table = await screen.findByRole('table', { name: 'My leave change requests' });
    expect(await within(table).findByText(/HR was told; ask them about the pay\./)).toBeInTheDocument();
    expect(within(table).queryByText(/entry/)).not.toBeInTheDocument();
  });

  it('days that his final settlement contains: he is sent to HR and told nothing more', async () => {
    const api = mockApi([http.post('*/v1/leave/requests/:id/changes/preview', settledAnswer)]);
    api.add(0, '2027-04-04', '2027-04-08');
    const { user } = openMine(api);
    await user.click(await screen.findByRole('button', { name: /^Ask to cancel the leave: / }));
    const dialog = await screen.findByRole('dialog', { name: 'Ask to cancel the leave' });
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/^Your final settlement already counted this leave, in the salary or in the leave balance\. Please ask HR\.$/);
    expect(within(dialog).queryByRole('button', { name: 'Send for approval' })).not.toBeInTheDocument();
  });

  it('in Arabic', async () => {
    const api = mockApi();
    api.add(0, '2027-03-07', '2027-03-18');
    const { user } = openMine(api, 'ar');
    await user.click(await screen.findByRole('button', { name: /^تأكيد العودة: / }));
    const dialog = await screen.findByRole('dialog', { name: 'تأكيد العودة' });
    expect(await within(dialog).findByText(/يوم العودة المتوقع/)).toBeInTheDocument();
    setDate(dialog, /^يوم العودة إلى العمل/, TODAY);
    expect(await within(dialog).findByText('الأثر بعد الموافقة')).toBeInTheDocument();
  });
});

describe('HR and managers', () => {
  const openTab = async (api: ReturnType<typeof mockApi>, tab: string, permissions: string[]) => {
    const view = renderScreen(<LeaveBalancesPage />, { client: api.client, locale: 'en', permissions: grantedPermissions(permissions) });
    await view.user.click(await screen.findByRole('button', { name: tab }));
    return view;
  };

  it('HR confirms the return of somebody on the list, with a reason', async () => {
    const api = mockApi();
    api.add(1, '2027-03-07', '2027-03-11');
    const name = api.db.employees[1]!.full_name_en!;
    const { user } = await openTab(api, 'Return not confirmed', HR);
    const row = await screen.findByRole('row', { name: new RegExp(name) });
    expect(within(row).getByText('None yet')).toBeInTheDocument();
    await user.click(await within(row).findByRole('button', { name: /^Confirm the return: / }));
    const dialog = await screen.findByRole('dialog', { name: new RegExp(`^Confirm the return: ${name}`) });
    await within(dialog).findByLabelText(/^Day of return to work/);
    setDate(dialog, /^Day of return to work/, '2027-03-22');
    await user.click(within(dialog).getByRole('button', { name: 'Send for approval' }));
    expect(await within(dialog).findByText(/cannot be in the future/)).toBeInTheDocument();
    expect(within(dialog).getByText('This field is required.')).toBeInTheDocument();
    setDate(dialog, /^Day of return to work/, '2027-03-14');
    await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
    await within(dialog).findByRole('region', { name: 'Effect once approved' });
    expect(within(dialog).queryByText(/counts as absence/)).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Send for approval' }));
    await waitFor(() => expect(api.sent).toEqual([{ kind: 'CONFIRM_RETURN', return_date: '2027-03-14', reason: REASON }]));
    expect(await screen.findByText('Waiting for approval: Confirm the return')).toBeInTheDocument();
  });

  it('the types of the list are the company\'s choice', async () => {
    const api = mockApi();
    api.db.changes = { items: [], confirmTypes: ['UNPAID'] };
    api.add(1, '2027-03-07', '2027-03-11');
    api.add(2, '2027-03-07', '2027-03-11', 'UNPAID');
    await openTab(api, 'Return not confirmed', HR);
    expect(await screen.findByRole('row', { name: new RegExp(api.db.employees[2]!.full_name_en!) })).toBeInTheDocument();
    expect(screen.queryByText(new RegExp(api.db.employees[1]!.full_name_en!))).not.toBeInTheDocument();
  });

  it('offers nothing while it is not known who the reader is', async () => {
    const api = mockApi([http.get('*/v1/leave/me', () => HttpResponse.json({ error: { code: 'INTERNAL', message: '', details: [] } }, { status: 500 }))]);
    api.add(1, '2027-03-07', '2027-03-11');
    await openTab(api, 'Return not confirmed', HR);
    const table = await screen.findByRole('table', { name: 'Return not confirmed' });
    expect(within(table).queryByRole('button')).not.toBeInTheDocument();
  });

  it('a manager without the right reads the list and is offered nothing', async () => {
    const api = mockApi();
    api.db.changes = { items: [], forOthers: false };
    api.add(1, '2027-03-07', '2027-03-11');
    await openTab(api, 'Return not confirmed', MANAGER);
    const table = await screen.findByRole('table', { name: 'Return not confirmed' });
    expect(within(table).queryByRole('button')).not.toBeInTheDocument();
  });

  it('the list says why it is empty', async () => {
    const api = mockApi();
    api.db.changes = { items: [], confirmReturn: false };
    api.add(1, '2027-03-07', '2027-03-11');
    await openTab(api, 'Return not confirmed', HR);
    expect(await screen.findByText(/also empty while confirming the return is off/)).toBeInTheDocument();
  });

  it('a link opens the closed changes, with why an approved one was not applied', async () => {
    const api = mockApi();
    const change = sendLeaveChange(api.db, api.add(1, '2027-04-04', '2027-04-08'), { kind: 'CANCEL', reason: REASON });
    Object.assign(change, { status: 'CANCELLED', not_applied: 'PAYROLL_LOCKED' });
    window.history.replaceState(null, '', '/leave/balances?tab=changes&status=CANCELLED');
    renderScreen(<LeaveBalancesPage />, { client: api.client, locale: 'en', permissions: grantedPermissions(HR) });
    const table = await screen.findByRole('table', { name: 'Leave change requests' });
    expect(await within(table).findByText(/Approved, but not applied: .* If the pay must change, add an entry to the next run\. If the reason is a final settlement .* settle the difference by hand\./)).toBeInTheDocument();
  });

  it('the list of changes names the person and filters by kind', async () => {
    const api = mockApi();
    sendLeaveChange(api.db, api.add(1, '2027-04-04', '2027-04-08'), { kind: 'CANCEL', reason: REASON });
    const { user } = await openTab(api, 'Leave change requests', HR);
    const table = await screen.findByRole('table', { name: 'Leave change requests' });
    expect(within(table).getByText(new RegExp(api.db.employees[1]!.full_name_en!))).toBeInTheDocument();
    expect(within(table).getByText(REASON)).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('Requested change'), 'EXTEND');
    expect(await screen.findByText('No change requests match these filters.')).toBeInTheDocument();
  });
});

describe('the approval of a change', () => {
  it('shows the leave, what is asked and why; approved, the leave ends on the new day', async () => {
    const api = mockApi();
    const leave = api.add(1, '2027-03-18', '2027-03-25');
    api.db.payRuns = [run('LOCKED')];
    const change = sendLeaveChange(api.db, leave, { kind: 'EXTEND', end_date: '2027-03-29', reason: REASON }, MOCK_COLLEAGUE);
    const approval = api.approvals.requests.find((request) => request.id === change.approval_request_id)!;
    approval.steps = approval.steps.slice(0, 1);
    assignMock(approval, MOCK_ME);
    const { user } = renderScreen(<RequestDetailPage id={approval.id} />, { client: api.client, locale: 'en', permissions: grantedPermissions(HR) });
    const card = await screen.findByRole('region', { name: 'Leave change details' });
    expect(await within(card).findByText('Extend the leave')).toBeInTheDocument();
    expect(within(card).getByText(REASON)).toBeInTheDocument();
    expect(within(card).getByText('2 days more')).toBeInTheDocument();
    expect(within(card).getByText(/touches a day of a locked payroll month/)).toBeInTheDocument();
    expect(within(card).getByText('The leave stays as it is until this request is approved.')).toBeInTheDocument();
    expect(screen.queryByText(/leave_|EXTEND/)).not.toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: /^Approve/ }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: /approv/i }));
    await waitFor(() => expect(within(card).queryByText('The leave stays as it is until this request is approved.')).not.toBeInTheDocument());
    await waitFor(() => expect(leave.end_date).toBe('2027-03-29'));
  });

  it('approved and not applied yet: it does not say that it waits for approval', async () => {
    const held: { change?: unknown } = {};
    const api = mockApi([http.get('*/v1/leave/requests/:id/changes', () => HttpResponse.json({ items: [held.change], follow_ups: [], expected_return_date: '2027-03-28' }))]);
    const change = sendLeaveChange(api.db, api.add(1, '2027-03-18', '2027-03-25'), { kind: 'EXTEND', end_date: '2027-03-29', reason: REASON }, MOCK_COLLEAGUE);
    held.change = { ...change };
    const approval = api.approvals.requests.find((request) => request.id === change.approval_request_id)!;
    Object.assign(approval, { status: 'APPROVED', decided_at: `${TODAY}T08:00:00Z` });
    renderScreen(<RequestDetailPage id={approval.id} />, { client: api.client, locale: 'en', permissions: grantedPermissions(HR) });
    const card = await screen.findByRole('region', { name: 'Leave change details' });
    expect(await within(card).findByText('The request is approved, and the change is being applied to the leave.')).toBeInTheDocument();
    expect(within(card).queryByText(/until this request is approved/)).not.toBeInTheDocument();
  });
});

describe('the rules of the form', () => {
  it('the facts of a request name the locked month only when there is one', () => {
    expect(readFacts('leave_change', { kind: 'EXTEND', pay_may_differ: true }).rows.map((row) => row.key)).toEqual(['kind', 'pay_may_differ']);
    expect(readFacts('leave_change', { kind: 'EXTEND', pay_may_differ: false })).toMatchObject({ rows: [{ key: 'kind' }], hidden: 0 });
    expect(readFacts('leave_change', { kind: 'EXTEND' })).toMatchObject({ rows: [{ key: 'kind' }], hidden: 0 });
  });
  const leave = { start_date: '2027-03-18', end_date: '2027-03-25' };
  it('sends the date of the kind only', () => {
    expect(toChangeInput('CANCEL', '2027-03-20', ' why ')).toEqual({ kind: 'CANCEL', reason: 'why' });
    expect(toChangeInput('EXTEND', '2027-03-29', '')).toEqual({ kind: 'EXTEND', end_date: '2027-03-29' });
    expect(toChangeInput('CONFIRM_RETURN', '2027-03-28', '')).toEqual({ kind: 'CONFIRM_RETURN', return_date: '2027-03-28' });
  });
  it.each([
    ['EARLY_RETURN', '2027-03-18', 'leave:change.range.EARLY_RETURN'],
    ['EARLY_RETURN', '2027-03-19', null],
    ['EARLY_RETURN', '2027-03-25', null],
    ['EARLY_RETURN', '2027-03-26', 'leave:change.range.EARLY_RETURN'],
    ['EXTEND', '2027-03-25', 'leave:change.range.EXTEND'],
    ['EXTEND', '2027-03-26', null],
    ['CONFIRM_RETURN', '2027-03-25', 'leave:change.range.CONFIRM_RETURN'],
    ['CONFIRM_RETURN', '2027-03-31', 'leave:change.refused.IN_FUTURE'],
    ['CANCEL', '', null],
  ] as const)('%s on %s', (kind, date, wrong) => expect(dateError(kind, date, leave, '2027-03-30')).toBe(wrong));
  it('a reason is counted without the spaces around it', () => {
    expect(reasonError('   ', false)).toBeNull();
    expect(reasonError('   ', true)).toBe('leave:form.required');
    expect(reasonError(' 123456789 ', true)).toBe('leave:takeBack.refused.LENGTH');
  });
  it('a final settlement is said in own words, to HR with what to do, and to the approver', () => {
    const details = [{ field: 'settlement', code: 'SETTLED' }];
    expect(changeRefusal('EXTEND', details, true).whole).toBe('leave:settled.mine');
    expect(changeRefusal('EXTEND', details, false).whole).toBe('leave:settled.hr');
    for (const field of ['settlement', 'request_id']) {
      const failure = { kind: 'error', code: 'CONFLICT', details: [{ field, code: 'SETTLED' }] } as unknown as ApiFailure;
      expect(refusalOf(failure, 'you')).toMatchObject({ key: 'approvals:decide.settled', at: 'form' });
    }
  });
  it('puts a refusal where it belongs', () => {
    expect(changeRefusal('EXTEND', [{ field: 'end_date', code: 'OVERLAPS' }], true).date).toBe('leave:error.OVERLAPS');
    expect(changeRefusal('EXTEND', [{ field: 'kind', code: 'CHANGE_OPEN' }], true).whole).toBe('leave:change.refused.CHANGE_OPEN');
    expect(changeRefusal('EXTEND', [{ field: 'end_date', code: 'SOMETHING_NEW' }], true).date).toBe('leave:form.invalid');
    expect(changeRefusal('EXTEND', [], true)).toEqual({ whole: null, date: null, reason: null });
  });
});
