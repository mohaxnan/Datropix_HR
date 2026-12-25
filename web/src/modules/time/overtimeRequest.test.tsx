import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, assignMock, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { storeOvertimeRequest } from '@/mocks/overtimeRequestHandlers';
import { DEFAULT_OVERTIME, addPolicy } from '@/mocks/timePoliciesHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTimeDb, createTimeHandlers, notChecked } from '@/mocks/timeHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { OvertimeRequestsPage } from './OvertimeRequestsPage';
import { isoWeekday, toSaudiInstant } from './timeModel';

vi.setConfig({ testTimeout: 30_000 });

const workday = (date: string, step: 1 | -1 = 1): string => ([1, 2, 3, 4, 7].includes(isoWeekday(date)) ? date : workday(addDays(date, step), step));
/** A coming work day: it is not over, so nothing is known about what will be worked. */
const DAY = workday(addDays(todayCivilDate(), 2));
/** A past work day. */
const PAST = workday(addDays(todayCivilDate(), -3), -1);
const EMPLOYEE = [PERMISSION.timeCorrectionSubmit, PERMISSION.timeAttendanceRead];
const HR = [...EMPLOYEE, PERMISSION.employeeRead, PERMISSION.timeCorrectionSubmitOnBehalf, PERMISSION.timeSheetManage];
const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 });

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const approvals = createApprovalsDb({ withRequests: false });
  const time = createTimeDb({ employees: people.employees, approvals, withPunches: false });
  const sent: Array<{ path: string; body: unknown }> = [];
  const client = createMockApiClient([
    http.post('*', async ({ request }) => {
      sent.push({ path: new URL(request.url).pathname, body: await request.clone().json() });
      return undefined;
    }),
    ...extra,
    http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: MOCK_ME }))),
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees, approvals, withRequests: false })),
    ...createTimeHandlers(time),
  ]);
  /** He worked from 08:00 to `out` on that day. */
  const worked = (who: number, date: string, out: string) => {
    for (const [direction, at] of [['IN', '08:00'], ['OUT', out]] as const) {
      time.seq += 1;
      time.punches.push({
        id: `81900000-0000-4000-8000-${time.seq.toString(16).padStart(12, '0')}`,
        employee_id: people.employees[who]!.id,
        punched_at: new Date(toSaudiInstant(date, at)).toISOString(),
        direction,
        source: 'MANUAL',
        recorded_by_membership_id: MOCK_ME,
        created_at: '2026-12-01T07:00:00Z',
        ...notChecked(),
      });
    }
  };
  const store = (who: number, date: string, minutes: number, workedMinutes: number | null = null, requester = MOCK_ME) =>
    storeOvertimeRequest(time, people.employees[who]!, { work_date: date, minutes, reason: 'Stock count' }, workedMinutes, requester);
  const requestOf = (row: ReturnType<typeof store>) => approvals.requests.find((request) => request.id === row.approval_request_id)!;
  const approve = (row: ReturnType<typeof store>) => Object.assign(requestOf(row), { status: 'APPROVED', current_step: null });
  return { client, people, approvals, time, sent, worked, store, requestOf, approve, name: (i: number) => people.employees[i]!.full_name_en };
}
type Setup = ReturnType<typeof setup>;

function open(api: Setup, path: string, permissions: readonly string[] = EMPLOYEE) {
  window.history.replaceState(null, '', path);
  return renderScreen(
    <SessionProvider>
      <OvertimeRequestsPage />
    </SessionProvider>,
    { client: api.client, locale: 'en', permissions: grantedPermissions(permissions) },
  );
}

const form = () => screen.findByRole('dialog', { name: /^Ask for overtime/ });
const posted = (api: Setup) => api.sent.filter((call) => call.path === '/v1/time/overtime-requests');

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('asking for overtime', () => {
  it('before the day: hours and reason; it says that the sheet offers the smaller number later and that approval is not payment', async () => {
    const api = setup();
    const { user } = open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const dialog = await form();
    expect(within(dialog).getByLabelText(/^Day/)).toHaveValue(DAY);
    expect(await within(dialog).findByText('This day is not over yet, so it is not known how much was worked.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Hours/), '٢');
    await user.type(within(dialog).getByLabelText(/^Minutes/), '30');
    expect(await within(dialog).findByText(/^Once approved, after the day the sheet offers the smaller of 2 hours/)).toBeInTheDocument();
    expect(within(dialog).getByText(/^Once approved, the monthly attendance sheet offers HR the smaller/)).toBeInTheDocument();
    expect(within(dialog).getByText(/^An approval is not a payment/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Quarter report');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('The overtime request was sent for approval.')).toBeInTheDocument();
    expect(posted(api).map((call) => call.body)).toEqual([{ work_date: DAY, minutes: 150, reason: 'Quarter report' }]);
    const list = screen.getByRole('list', { name: 'Overtime requests' });
    expect(within(list).getByText('Waiting for approval')).toBeInTheDocument();
    expect(within(list).getByText('Asked for: 2 hours 30 minutes')).toBeInTheDocument();
    expect(within(list).getByRole('link', { name: /^Follow the request of / })).toHaveAttribute('href', `/requests/${api.time.overtime.rows[0]!.approval_request_id}`);
  });

  it('after the day: what was worked is offered as the amount, and more than worked is said to be offered less', async () => {
    const api = setup();
    api.worked(0, PAST, '19:00');
    const { user } = open(api, `/time/overtime-requests?date=${PAST}&ask=1`);
    const dialog = await form();
    expect(await within(dialog).findByText('Attendance counted as overtime on this day: 2 hours')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Ask for what was worked: 2 hours' }));
    expect(within(dialog).getByLabelText(/^Hours/)).toHaveValue('2');
    expect(await within(dialog).findByText('Once approved, the sheet offers HR to accept 2 hours.')).toBeInTheDocument();
    await user.clear(within(dialog).getByLabelText(/^Hours/));
    await user.type(within(dialog).getByLabelText(/^Hours/), '3');
    expect(await within(dialog).findByText(/so once approved the sheet offers 2 hours of 3 hours\.$/)).toBeInTheDocument();
  });

  it('says at the field why the day or the amount cannot be asked for, and sends nothing', async () => {
    const api = setup();
    api.time.overtime.notCounted.add(api.people.employees[0]!.id);
    const first = open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const refused = await form();
    expect(await within(refused).findByText(/^No overtime is counted for the employee on this day/)).toBeInTheDocument();
    expect(within(refused).getByLabelText(/^Day/)).toHaveAttribute('aria-invalid', 'true');
    first.unmount();
    api.time.overtime.notCounted.clear();
    const { user } = open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const dialog = await form();
    expect(await within(dialog).findByText(/Less than 30 minutes a day is not counted as overtime/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Minutes/), '20');
    expect(await within(dialog).findByText('Less than his work pattern counts as overtime in a day.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'x');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(posted(api)).toEqual([]);
    await user.clear(within(dialog).getByLabelText(/^Minutes/));
    await user.type(within(dialog).getByLabelText(/^Minutes/), '75');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText('Enter the minutes as a whole number from 0 to 59.')).toBeInTheDocument();
    expect(posted(api)).toEqual([]);
  });

  it('a second request for the day, refused only when sending, stands at the day', async () => {
    const taken = { error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'work_date', code: 'ALREADY_ASKED' }] } };
    const api = setup([http.post('*/v1/time/overtime-requests', () => HttpResponse.json(taken, { status: 409 }))]);
    const { user } = open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const dialog = await form();
    await user.type(within(dialog).getByLabelText(/^Hours/), '1');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Stock count');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText('Another overtime request already waits or is approved for this day.')).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Day/)).toHaveAttribute('aria-invalid', 'true');
  });

  it.each([
    ['ENTERED_BY_HAND', /HR enters the overtime in the payroll run/],
    ['LATER_DIFFERENCE', /sheet is confirmed, so an approval does not change its numbers/],
  ] as const)('how an approval reaches the salary is said before sending: %s', async (effect, words) => {
    const api = setup();
    api.time.overtime.effect = () => effect;
    open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    expect(await within(await form()).findByText(words)).toBeInTheDocument();
  });

  it('a pattern that pays overtime by itself is said', async () => {
    const api = setup();
    api.time.overtime.byPattern.add(api.people.employees[0]!.id);
    open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    expect(await within(await form()).findByText(/accepts overtime by itself, so what is worked is paid with or without a request/)).toBeInTheDocument();
  });

  it('HR asks for somebody else, by name; without the right it is said, not offered', async () => {
    const api = setup();
    const target = api.people.employees[2]!;
    const path = `/time/overtime-requests?employee=${target.id}&ask=1&date=${DAY}`;
    const first = open(api, path, HR);
    const dialog = await screen.findByRole('dialog', { name: `Ask for overtime for ${target.full_name_en}` });
    await first.user.type(within(dialog).getByLabelText(/^Hours/), '1');
    await first.user.type(within(dialog).getByLabelText(/^Reason/), 'Stock count');
    await first.user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(posted(api)).toHaveLength(1));
    expect(posted(api)[0]!.body).toEqual({ work_date: DAY, minutes: 60, reason: 'Stock count', employee_id: target.id });
    first.unmount();
    open(api, path, [...EMPLOYEE, PERMISSION.employeeRead]);
    expect(await screen.findByText('Your access does not include asking for overtime for another employee.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});

describe('following and taking back', () => {
  it('withdraws a waiting request, and cancels an approved one before its day with a reason', async () => {
    const api = setup();
    api.store(0, DAY, 60);
    api.approve(api.store(0, workday(addDays(DAY, 1)), 120));
    const { user } = open(api, '/time/overtime-requests');
    await user.click(await screen.findByRole('button', { name: /^Withdraw the request of / }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Cancel request' }));
    expect(await screen.findByText('The request was withdrawn before a decision.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /^Cancel the overtime request of / }));
    const dialog = await screen.findByRole('dialog', { name: 'Cancel an approved overtime request' });
    expect(within(dialog).getByText(/^What the sheet accepted because of this request is not paid/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Why you cancel it/), 'Not needed');
    await user.click(within(dialog).getByRole('button', { name: 'Cancel the request' }));
    expect(await screen.findByText('The overtime request was cancelled. Its day waits for a decision on the sheet again.')).toBeInTheDocument();
    expect(screen.getByText('Reason: Not needed')).toBeInTheDocument();
    expect(screen.getByText('You cancelled this request after its approval, on', { exact: false })).toBeInTheDocument();
  });

  it('from its day on its owner is not offered it; HR is, for somebody else; an approved one worked less says what is offered', async () => {
    const api = setup();
    api.approve(api.store(0, PAST, 120, 60));
    api.approve(api.store(2, PAST, 120, 60));
    const own = open(api, '/time/overtime-requests', HR);
    expect(await screen.findByText('The sheet offers only 1 hour, because fewer were worked than approved.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Cancel the overtime request of / })).not.toBeInTheDocument();
    own.unmount();
    open(api, `/time/overtime-requests?employee=${api.people.employees[2]!.id}`, HR);
    expect(await screen.findByRole('button', { name: /^Cancel the overtime request of / })).toBeInTheDocument();
  });

  it('empty and denied states', async () => {
    const first = open(setup(), '/time/overtime-requests');
    expect(await screen.findByText('No overtime requests')).toBeInTheDocument();
    first.unmount();
    open(setup([http.get('*/v1/time/overtime-requests', denied)]), '/time/overtime-requests');
    expect(await screen.findByRole('heading', { name: /don't have access/ })).toBeInTheDocument();
  });
});

describe('deciding', () => {
  const openRequest = (api: Setup, id: string) =>
    renderScreen(
      <SessionProvider>
        <RequestDetailPage id={id} />
      </SessionProvider>,
      { client: api.client, locale: 'en', permissions: grantedPermissions(HR) },
    );
  const card = async () => within(await screen.findByRole('region', { name: 'Overtime request details' }));

  it('shows who, which day, how much and what was worked; the decision stays with whoever the path gives it', async () => {
    const api = setup();
    const row = api.store(2, PAST, 180, 120, MOCK_COLLEAGUE);
    assignMock(api.requestOf(row), MOCK_ME);
    openRequest(api, row.approval_request_id!);
    const details = await card();
    expect(details.getByText(new RegExp(api.name(2)))).toBeInTheDocument();
    expect(details.getByText('Asked for', { selector: 'dt' }).nextElementSibling).toHaveTextContent('3 hours');
    expect(details.getByText('Counted when asked', { selector: 'dt' }).nextElementSibling).toHaveTextContent('2 hours');
    expect(details.getByText(/^Fewer minutes were worked than asked for: once approved, the sheet offers 2 hours of 3 hours/)).toBeInTheDocument();
    expect(details.getByText(/^An approval pays nothing by itself/)).toBeInTheDocument();
    expect(await details.findByText('Stock count')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Approve' })).toBeInTheDocument();
  });

  it('an approver who may not read the record still decides from the request', async () => {
    const api = setup([http.get('*/v1/time/overtime-requests/:id', denied)]);
    const row = api.store(2, DAY, 120, null, MOCK_COLLEAGUE);
    openRequest(api, row.approval_request_id!);
    const details = await card();
    expect(await details.findByText(/^The reason and the attendance record couldn't be shown/)).toBeInTheDocument();
    expect(details.getByText('Counted when asked', { selector: 'dt' }).nextElementSibling).toHaveTextContent('The day was not over yet');
  });
});

describe('his overtime policy (T-0237)', () => {
  const limited = (api: Setup, monthly: number) =>
    addPolicy(api.time.policies, 'OVERTIME', {
      name: 'Warehouse overtime',
      overtime: {
        ...DEFAULT_OVERTIME,
        money: { enabled: true, rate: 'DOUBLE', multiplier_bp: 20_000 },
        limits: { daily_minutes: null, weekly_minutes: null, monthly_minutes: monthly },
      },
    });
  /** Another day of the month of DAY. */
  const sameMonth = () => (DAY.endsWith('-01') ? `${DAY.slice(0, 8)}02` : `${DAY.slice(0, 8)}01`);

  it('names the policy, what an hour pays and what is left; more than the monthly limit is said at the amount and nothing is sent', async () => {
    const api = setup();
    limited(api, 180);
    api.store(0, sameMonth(), 120);
    const { user } = open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const dialog = await form();
    const policy = await within(dialog).findByRole('region', { name: 'Overtime policy' });
    expect(within(policy).getByText('Policy that applies: Warehouse overtime')).toBeInTheDocument();
    expect(within(policy).getByText('Rate 2: the hour pays its full wage plus 100% of its basic wage.')).toBeInTheDocument();
    expect(within(policy).getByText(/^Left within the policy's limits before this request: 1 hour/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Hours/), '2');
    expect(await within(dialog).findByText('This passes the monthly limit of the overtime policy.')).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Hours/)).toHaveAttribute('aria-invalid', 'true');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Stock count');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(posted(api)).toEqual([]);
  });

  it('nobody covered: the sentence stands above the fields; a day not over is refused when the policy has conditions', async () => {
    const api = setup();
    addPolicy(api.time.policies, 'OVERTIME', { name: 'Drivers', applies_to_all: false, employee_ids: [api.people.employees[3]!.id] });
    const first = open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const refused = await form();
    expect(await within(refused).findByText(/^No overtime policy of the company covers this employee/)).toBeInTheDocument();
    expect(within(refused).queryByRole('region', { name: 'Overtime policy' })).toBeNull();
    first.unmount();
    api.time.policies.items = [];
    addPolicy(api.time.policies, 'OVERTIME', { overtime: { ...DEFAULT_OVERTIME, conditions: { two_punches: true, full_shift: false } } });
    open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const dialog = await form();
    expect(await within(dialog).findByText("The employee's overtime policy asks for the day to be over first.")).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Day/)).toHaveAttribute('aria-invalid', 'true');
  });

  it('a refusal of the policy that comes only when sending is said too', async () => {
    const none = { error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'employee_id', code: 'NO_POLICY' }] } };
    const api = setup([http.post('*/v1/time/overtime-requests', () => HttpResponse.json(none, { status: 400 }))]);
    const { user } = open(api, `/time/overtime-requests?date=${DAY}&ask=1`);
    const dialog = await form();
    await user.type(within(dialog).getByLabelText(/^Hours/), '1');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Stock count');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText(/^No overtime policy of the company covers this employee/)).toBeInTheDocument();
  });
});
