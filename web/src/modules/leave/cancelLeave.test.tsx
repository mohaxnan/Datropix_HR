import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, maskLeave } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { renderScreen } from '@/test/fakeApi';
import { LeaveBalancesPage } from './LeaveBalancesPage';
import { MyLeavePage } from './MyLeavePage';
import type { LeavePayRun, LeaveRequest } from './leaveTypes';

const HR = [PERMISSION.employeeRead, PERMISSION.leaveManage, PERMISSION.leaveSubmitOnBehalf, PERMISSION.leaveRead];
const REASON = 'Entered for the wrong employee';
const ACTION = 'Cancel approved leave';

/** The colleague's approved annual leave of 7–11 March 2027 (Sunday to Thursday, 5 days) on a fixed day. */
function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, today: '2027-03-20' });
  const leave = (n: number): LeaveRequest => db.requests.find((request) => request.employee_id === db.employees[n]!.id)!;
  Object.assign(leave(1), { leave_type_code: 'ANNUAL', start_date: '2027-03-07', end_date: '2027-03-11', days: 5, days_x100: 500 });
  const sent: unknown[] = [];
  const client = createMockApiClient([
    http.post('*/v1/leave/requests/:id/cancellation', async ({ request }) => {
      sent.push(await request.clone().json());
    }),
    ...extra,
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(db),
  ]);
  return { client, db, leave, sent };
}

function run(status: LeavePayRun['status'], extra: Partial<LeavePayRun> = {}): LeavePayRun {
  return {
    run_id: `80000000-0000-4000-8000-00000000000${status.length}`,
    legal_entity_id: '90000000-0000-4000-8000-000000000001',
    period_start: '2027-03-01',
    period_end: '2027-03-31',
    status,
    ...extra,
  };
}

const requestPage = (request: LeaveRequest) => <RequestDetailPage id={request.approval_request_id!} />;

async function openDialog(api: ReturnType<typeof mockApi>, locale: 'ar' | 'en' = 'en') {
  const view = renderScreen(requestPage(api.leave(1)), { client: api.client, locale, permissions: grantedPermissions(HR) });
  await view.user.click(await screen.findByRole('button', { name: locale === 'ar' ? 'إلغاء الإجازة المعتمدة' : ACTION }));
  return { ...view, dialog: await screen.findByRole('dialog', { name: locale === 'ar' ? /^إلغاء إجازة معتمدة/ : /^Cancel an approved leave/ }) };
}

/** The employee's drawer on the leave balances page. */
async function openDrawer(api: ReturnType<typeof mockApi>, n: number, permissions = HR) {
  const view = renderScreen(<LeaveBalancesPage />, { client: api.client, locale: 'en', permissions: grantedPermissions(permissions) });
  const name = api.db.employees[n]!.full_name_en;
  await view.user.click(await screen.findByRole('button', { name: `Details: ${name}` }));
  const drawer = await screen.findByRole('dialog', { name });
  await within(drawer).findByRole('table', { name: 'Leave requests' });
  return { ...view, name, drawer };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('who is offered to cancel an approved leave', () => {
  it('HR on a colleague’s leave, in the employee’s leave list', async () => {
    const api = mockApi();
    const { drawer } = await openDrawer(api, 1);
    expect(await within(drawer).findByRole('button', { name: /^Cancel approved leave: Annual leave from / })).toBeInTheDocument();
  });

  it('never on his own leave', async () => {
    const asked: string[] = [];
    const api = mockApi([
      http.get('*/v1/leave/me', () => {
        asked.push('me');
      }),
    ]);
    const { drawer } = await openDrawer(api, 0);
    await waitFor(() => expect(asked.length).toBeGreaterThan(0));
    // The other HR actions are there: the rights are known, and the leave is an approved one.
    expect(within(drawer).getByRole('button', { name: 'Adjust balance' })).toBeInTheDocument();
    expect(within(drawer).getByText('Approved')).toBeInTheDocument();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(within(drawer).queryByRole('button', { name: new RegExp(ACTION) })).not.toBeInTheDocument();
  });

  it('not without the right, and not for a leave that still waits', async () => {
    const api = mockApi();
    const { drawer, unmount } = await openDrawer(api, 1, [PERMISSION.employeeRead, PERMISSION.leaveSubmitOnBehalf, PERMISSION.leaveRead]);
    await within(drawer).findByRole('button', { name: 'Request leave for them' });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(within(drawer).queryByRole('button', { name: new RegExp(ACTION) })).not.toBeInTheDocument();
    unmount();

    const waiting = await openDrawer(api, 2);
    expect(within(waiting.drawer).getByText('Waiting for approval', { selector: 'td *' })).toBeInTheDocument();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(within(waiting.drawer).queryByRole('button', { name: new RegExp(ACTION) })).not.toBeInTheDocument();
  });
});

describe('cancelling an approved leave', () => {
  it('shows the effect, asks for a reason, sends once and shows who, when and why', async () => {
    const api = mockApi();
    api.db.payRuns = [run('CALCULATED')];
    const { user, dialog } = await openDialog(api);
    const value = (label: string) => within(dialog).getByText(label).nextElementSibling!.textContent!;
    await within(dialog).findByText('Available balance now');
    expect(value('Days')).toBe('5 days');
    const days = (text: string) => Number(text.replace(/ days?$/, ''));
    expect(days(value('Available balance after cancelling')) - days(value('Available balance now'))).toBeCloseTo(5);
    expect(within(dialog).getByText('March 2027 · Calculated')).toBeInTheDocument();
    expect(within(dialog).getByText('It must be calculated again after the cancellation.')).toBeInTheDocument();
    expect(within(dialog).getByText(/every working day of this leave without a punch counts as absence/)).toBeInTheDocument();
    expect(within(dialog).queryByText(/carry-over limit/)).not.toBeInTheDocument();

    const reason = within(dialog).getByLabelText(/^Reason for cancelling/);
    expect(reason).toHaveAccessibleDescription(/The employee can read the reason/);
    await user.type(reason, 'too short');
    await user.click(within(dialog).getByRole('button', { name: 'Confirm cancellation' }));
    expect(await within(dialog).findByText('Write the reason in 10 to 300 characters.')).toBeInTheDocument();
    expect(api.sent).toEqual([]);

    await user.clear(reason);
    await user.type(reason, `  ${REASON} `);
    await user.dblClick(within(dialog).getByRole('button', { name: 'Confirm cancellation' }));
    expect(await screen.findByText('The approved leave was cancelled. Calculate the payroll run again.')).toBeInTheDocument();
    expect(api.sent).toEqual([{ reason: REASON }]);
    expect(api.leave(1).status).toBe('CANCELLED');

    const details = screen.getByRole('region', { name: 'Leave details' });
    expect(await within(details).findByText(`Reason: ${REASON}`)).toBeInTheDocument();
    expect(within(details).getByText(/^Cancelled after approval on .*2027.* Cancelled by: HR\.$/)).toBeInTheDocument();
    expect(within(details).queryByRole('button', { name: ACTION })).not.toBeInTheDocument();
  });

  it('cancels from the employee’s leave list and shows it there', async () => {
    const api = mockApi();
    const { user, drawer, name } = await openDrawer(api, 1);
    await user.click(await within(drawer).findByRole('button', { name: new RegExp(ACTION) }));
    const dialog = await screen.findByRole('dialog', { name: `Cancel an approved leave: ${name}` });
    await user.type(await within(dialog).findByLabelText(/^Reason for cancelling/), REASON);
    expect(within(dialog).getByText('No payroll run has a day of this leave.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Confirm cancellation' }));
    const again = await screen.findByRole('dialog', { name });
    expect(await within(again).findByText('The approved leave was cancelled.')).toBeInTheDocument();
    expect(await within(again).findByText(`Reason: ${REASON}`)).toBeInTheDocument();
  });

  it('says what each run needs, and why the balance grows by less', async () => {
    const api = mockApi([
      http.get('*/v1/leave/requests/:id/cancellation', ({ params }) =>
        HttpResponse.json({
          leave_request_id: params.id,
          employee_id: api.leave(1).employee_id,
          leave_type_code: 'ANNUAL',
          start_date: '2027-03-07',
          end_date: '2027-03-11',
          days: 5,
          balance: { as_of: '2027-03-20', available_before_x100: 1000, available_after_x100: 1250 },
          pay_runs: [run('DRAFT'), run('REVIEWED'), run('APPROVED', { period_start: '2027-02-21', period_end: '2027-03-20' })],
          refusal: null,
        }),
      ),
    ]);
    const { dialog } = await openDialog(api);
    expect(await within(dialog).findByText('12.5 days')).toBeInTheDocument();
    expect(within(dialog).getByText(/The balance grows by less than the days of the leave/)).toBeInTheDocument();
    expect(within(dialog).getByText('It will be calculated without this leave.')).toBeInTheDocument();
    expect(within(dialog).getByText(/then sent for approval again/)).toBeInTheDocument();
    expect(within(dialog).getByText(/then approved again before it is locked/)).toBeInTheDocument();
    // A period that is not a calendar month is written with its two dates.
    expect(within(dialog).getByText(/2027.* to .*2027.* · Approved/)).toBeInTheDocument();
  });

  it('a type without a balance says so', async () => {
    const api = mockApi();
    api.leave(1).leave_type_code = 'UNPAID';
    const { dialog } = await openDialog(api);
    expect(await within(dialog).findByText('This type has no balance, so no balance changes.')).toBeInTheDocument();
    expect(within(dialog).queryByText('Available balance now')).not.toBeInTheDocument();
  });
});

describe('when the leave cannot be cancelled', () => {
  it('a locked month is said before any form, with what to do (Arabic)', async () => {
    const api = mockApi();
    api.db.payRuns = [run('LOCKED')];
    const { dialog } = await openDialog(api, 'ar');
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('سجّل التصحيح بندًا في مسير الشهر التالي');
    expect(within(dialog).getByText(/مارس 2027 · مقفل/)).toBeInTheDocument();
    expect(within(dialog).queryByRole('textbox')).not.toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: 'تأكيد إلغاء الإجازة' })).not.toBeInTheDocument();
    expect(within(dialog).queryByText('الرصيد المتاح بعد الإلغاء')).not.toBeInTheDocument();
  });

  it('a final settlement that counted the leave is said, with what to do', async () => {
    const api = mockApi([
      http.get('*/v1/leave/requests/:id/cancellation', () =>
        HttpResponse.json({ error: { code: 'CONFLICT', message: '', details: [{ field: 'settlement', code: 'SETTLED', message: '' }] } }, { status: 409 }),
      ),
    ]);
    const { dialog } = await openDialog(api);
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/it has to be returned first\. If it is confirmed, the difference is settled by hand\./);
    expect(within(dialog).queryByRole('textbox')).not.toBeInTheDocument();
  });

  it('a month locked meanwhile replaces the form', async () => {
    const api = mockApi();
    const { user, dialog } = await openDialog(api);
    await user.type(await within(dialog).findByLabelText(/^Reason for cancelling/), REASON);
    api.db.payRuns = [run('LOCKED')];
    await user.click(within(dialog).getByRole('button', { name: 'Confirm cancellation' }));
    expect(await within(dialog).findByText(/in a locked payroll run/)).toBeInTheDocument();
    expect(within(dialog).queryByRole('textbox')).not.toBeInTheDocument();
    expect(api.leave(1).status).toBe('APPROVED');
  });

  it('a busy payroll keeps the reason, and the next press works', async () => {
    const api = mockApi();
    const { user, dialog } = await openDialog(api);
    await user.type(await within(dialog).findByLabelText(/^Reason for cancelling/), REASON);
    api.db.payrollBusy = true;
    await user.click(within(dialog).getByRole('button', { name: 'Confirm cancellation' }));
    expect(await within(dialog).findByText(/being processed now. Nothing was cancelled/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Reason for cancelling/)).toHaveValue(REASON);
    api.db.payrollBusy = false;
    await user.click(within(dialog).getByRole('button', { name: 'Confirm cancellation' }));
    expect(await screen.findByText('The approved leave was cancelled.')).toBeInTheDocument();
  });

  it('a leave that changed meanwhile is read again after closing', async () => {
    const api = mockApi();
    const view = renderScreen(requestPage(api.leave(1)), { client: api.client, locale: 'en', permissions: grantedPermissions(HR) });
    const action = await screen.findByRole('button', { name: ACTION });
    api.leave(1).status = 'REJECTED';
    await view.user.click(action);
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText(/This leave is not approved now/)).toBeInTheDocument();
    await view.user.click(within(dialog).getAllByRole('button', { name: 'Close' })[0]!);
    const details = screen.getByRole('region', { name: 'Leave details' });
    expect(await within(details).findByText('Rejected')).toBeInTheDocument();
  });

  it('says why for an own leave and for imported days, and shows a failure with a retry', async () => {
    const api = mockApi();
    api.db.uncounted.add(api.leave(1).id);
    const { dialog, unmount } = await openDialog(api);
    expect(await within(dialog).findByText(/not in the used days of the balance/)).toBeInTheDocument();
    unmount();

    const own = mockApi();
    const view = renderScreen(requestPage(own.leave(1)), { client: own.client, locale: 'en', permissions: grantedPermissions(HR) });
    const action = await screen.findByRole('button', { name: ACTION });
    own.db.me = own.leave(1).employee_id;
    await view.user.click(action);
    expect(await screen.findByText(/This is your own leave/)).toBeInTheDocument();
    view.unmount();

    const broken = mockApi([http.get('*/v1/leave/requests/:id/cancellation', () => new HttpResponse(null, { status: 500 }))]);
    const failed = await openDialog(broken);
    expect(await within(failed.dialog).findByRole('button', { name: /try again|retry/i })).toBeInTheDocument();
    expect(within(failed.dialog).queryByRole('textbox')).not.toBeInTheDocument();
  });
});

it('the employee reads the cancellation on his own leave page', async () => {
  const api = mockApi();
  Object.assign(api.leave(0), {
    status: 'CANCELLED',
    cancellation: { cancelled_at: '2027-03-20T09:30:00Z', cancelled_by_membership_id: 'ffffffff-ffff-4fff-8fff-ffffffffffff', reason: REASON },
  });
  renderScreen(<MyLeavePage />, { client: api.client, locale: 'en', permissions: grantedPermissions([PERMISSION.leaveSubmit]) });
  const table = await screen.findByRole('table', { name: 'Leave requests' });
  expect(within(table).getByText(`Reason: ${REASON}`)).toBeInTheDocument();
  expect(within(table).getByText(/Cancelled by: HR\./)).toBeInTheDocument();
  expect(table).not.toHaveTextContent('ffffffff');
});

describe('the preview of a private leave outside its circle (T-0247)', () => {
  it.each([
    ['ar', 'نوع الإجازة', 'إجازة'],
    ['en', 'Leave type', 'Leave'],
  ] as const)('names the type with the plain word (%s)', async (locale, label, word) => {
    const api = mockApi();
    maskLeave(api.db, api.leave(1).id);
    const { dialog } = await openDialog(api, locale);
    const value = await within(dialog).findByText(label);
    expect(value.nextElementSibling!.textContent).toBe(word);
    expect(dialog.textContent).not.toMatch(/private/i);
  });
});
