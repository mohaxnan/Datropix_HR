import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_HR, MOCK_ME, assignMock, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { storeShortAbsence } from '@/mocks/shortAbsenceHandlers';
import { createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { ShortAbsencesPage } from './ShortAbsencesPage';
import { isoWeekday, toSaudiInstant } from './timeModel';

vi.setConfig({ testTimeout: 30_000 });

const workday = (date: string): string => ([1, 2, 3, 4, 7].includes(isoWeekday(date)) ? date : workday(addDays(date, 1)));
/** A coming work day: nothing of it has begun. */
const DAY = workday(addDays(todayCivilDate(), 2));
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
  const store = (who: number, date: string, from: string, to: string, minutes: number, requester = MOCK_ME) =>
    storeShortAbsence(
      time,
      people.employees[who]!,
      { work_date: date, starts_at: toSaudiInstant(date, from), ends_at: toSaudiInstant(date, to), reason: 'Bank appointment' },
      { minutes, month_minutes: 0, limit_minutes: time.short.limit || null },
      requester,
    );
  const requestOf = (row: ReturnType<typeof store>) => approvals.requests.find((request) => request.id === row.approval_request_id)!;
  const approve = (row: ReturnType<typeof store>) => Object.assign(requestOf(row), { status: 'APPROVED', current_step: null });
  return { client, people, approvals, time, sent, store, requestOf, approve, name: (i: number) => people.employees[i]!.full_name_en };
}
type Setup = ReturnType<typeof setup>;

function open(api: Setup, path: string, permissions: readonly string[] = EMPLOYEE) {
  window.history.replaceState(null, '', path);
  return renderScreen(
    <SessionProvider>
      <ShortAbsencesPage />
    </SessionProvider>,
    { client: api.client, locale: 'en', permissions: grantedPermissions(permissions) },
  );
}

const form = () => screen.findByRole('dialog', { name: /^Ask for a short absence/ });
const posted = (api: Setup) => api.sent.filter((call) => call.path === '/v1/time/short-absences');

async function fill(user: ReturnType<typeof open>['user'], from: string, to: string) {
  const dialog = await form();
  await user.type(within(dialog).getByLabelText(/^From/), from);
  await user.type(within(dialog).getByLabelText(/^To/), to);
  await user.type(within(dialog).getByLabelText(/^Reason/), 'Bank appointment');
  return dialog;
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('asking for a short absence', () => {
  it('in a few presses: the day, "to the end of work", the reason; the minutes and the rest of the limit before sending', async () => {
    const api = setup();
    api.time.short.limit = 240;
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const dialog = await form();
    expect(within(dialog).getByLabelText(/^Day/)).toHaveValue(DAY);
    // Before any hour is typed: what happens above the limit (T-0230).
    expect(await within(dialog).findByText('Above it there is only a warning; the request is sent.')).toBeInTheDocument();
    await user.click(await within(dialog).findByRole('button', { name: 'To the end of work 17:00' }));
    await user.type(within(dialog).getByLabelText(/^From/), '15:00');
    await waitFor(() => expect(within(dialog).getByText('Covers of the work time').nextElementSibling).toHaveTextContent('2 hours'));
    expect(within(dialog).getByText('Left after this request').nextElementSibling).toHaveTextContent('2 hours');
    expect(within(dialog).getByText(/^Once approved, the attendance sheet does not count these hours/)).toBeInTheDocument();
    expect(within(dialog).getByText(/they are not deducted from the salary/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Bank appointment');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('The short absence request was sent for approval.')).toBeInTheDocument();
    expect(posted(api).map((call) => call.body)).toEqual([
      { work_date: DAY, starts_at: `${DAY}T15:00:00+03:00`, ends_at: `${DAY}T17:00:00+03:00`, reason: 'Bank appointment', reason_kind: 'PERSONAL' },
    ]);
    expect(window.location.search).toBe('');
    const list = screen.getByRole('list', { name: 'Short absence requests' });
    expect(within(list).getByText('Waiting for approval')).toBeInTheDocument();
    expect(within(list).getByRole('link', { name: /^Follow the request of / })).toHaveAttribute('href', `/requests/${api.time.short.rows[0]!.approval_request_id}`);
  });

  it('above the limit: a company that warns lets it go, one that stops does not', async () => {
    const api = setup();
    api.time.short.limit = 60;
    const first = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const warned = await fill(first.user, '15:00', '17:00');
    expect(await within(warned).findByText(/^This request is 1 hour above the monthly limit\. You can send it/)).toBeInTheDocument();
    first.unmount();
    api.time.short.stop = true;
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const dialog = await fill(user, '15:00', '17:00');
    expect(await within(dialog).findByText(/the company accepts nothing above it\. Ask for fewer hours/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(posted(api)).toEqual([]);
    expect(dialog).toBeInTheDocument();
  });

  it('says at the field why the day or the hours cannot be asked for', async () => {
    const api = setup();
    api.time.holidays.add(DAY);
    const other = workday(addDays(DAY, 1));
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const dialog = await form();
    expect(await within(dialog).findByText(/^Not a work day for the employee/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Day/)).toHaveAttribute('aria-invalid', 'true');
    await user.clear(within(dialog).getByLabelText(/^Day/));
    await user.type(within(dialog).getByLabelText(/^Day/), other);
    await user.click(await within(dialog).findByRole('button', { name: 'From the start of work 08:00' }));
    await user.click(within(dialog).getByRole('button', { name: 'To the end of work 17:00' }));
    expect(await within(dialog).findByText('Nothing is left of the work day. Ask for a leave instead.')).toBeInTheDocument();
    await user.clear(within(dialog).getByLabelText(/^To/));
    await user.type(within(dialog).getByLabelText(/^To/), '07:00');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'x');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText('The end is before the start or equal to it.')).toBeInTheDocument();
    expect(posted(api)).toEqual([]);
  });

  it('a refusal that arrives only when sending stands at its field', async () => {
    const overlaps = { error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'starts_at', code: 'OVERLAPS' }] } };
    const api = setup([http.post('*/v1/time/short-absences', () => HttpResponse.json(overlaps, { status: 409 }))]);
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const dialog = await fill(user, '09:00', '10:00');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText(/^Another short absence already waits/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^From/)).toHaveAttribute('aria-invalid', 'true');
  });

  it.each([
    ['LATER_DIFFERENCE', /sheet is confirmed, so an approval does not change its numbers/],
    ['PAY_RUN_CLOSED', /an approval changes nothing by itself/],
  ] as const)('a closed month is said before sending: %s', async (effect, words) => {
    const api = setup();
    api.time.short.effect = () => effect;
    open(api, `/time/short-absences?date=${DAY}&ask=1`);
    expect(await within(await form()).findByText(words)).toBeInTheDocument();
  });

  it('HR asks for somebody else, by name; without the right it is said, not offered', async () => {
    const api = setup();
    const target = api.people.employees[2]!;
    const path = `/time/short-absences?employee=${target.id}&ask=1&date=${DAY}`;
    const first = open(api, path, HR);
    await screen.findByRole('dialog', { name: `Ask for a short absence for ${target.full_name_en}` });
    const dialog = await fill(first.user, '09:00', '10:00');
    await first.user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(posted(api)).toHaveLength(1));
    expect(posted(api)[0]!.body).toMatchObject({ employee_id: target.id });
    first.unmount();
    open(api, path, [...EMPLOYEE, PERMISSION.employeeRead]);
    expect(await screen.findByText('Your access does not include asking for another employee.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Ask for a short absence' })).not.toBeInTheDocument();
  });
});

describe('following and taking back', () => {
  it('withdraws a waiting request, and cancels an approved one with a reason', async () => {
    const api = setup();
    api.store(0, DAY, '08:00', '09:00', 60);
    api.approve(api.store(0, workday(addDays(DAY, 1)), '08:00', '09:00', 60));
    const { user } = open(api, '/time/short-absences');
    await user.click(await screen.findByRole('button', { name: /^Withdraw the request of / }));
    const cancel = await screen.findByRole('dialog');
    await user.click(within(cancel).getByRole('button', { name: 'Cancel request' }));
    expect(await screen.findByText('The request was withdrawn. Its minutes no longer count in the month.')).toBeInTheDocument();
    expect(screen.getByText('Withdrawn before a decision')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /^Cancel the short absence of / }));
    const dialog = await screen.findByRole('dialog', { name: 'Cancel an approved short absence' });
    await user.click(within(dialog).getByRole('button', { name: 'Cancel the short absence' }));
    expect(api.sent.some((call) => call.path.endsWith('/withdrawal'))).toBe(false);
    await user.type(within(dialog).getByLabelText(/^Why you cancel it/), 'Moved to January');
    await user.click(within(dialog).getByRole('button', { name: 'Cancel the short absence' }));
    expect(await screen.findByText('The short absence was cancelled. Its hours count again.')).toBeInTheDocument();
    expect(screen.getByText('Reason: Moved to January')).toBeInTheDocument();
  });

  it('once it has begun its owner is not offered it; HR is, for somebody else', async () => {
    const api = setup();
    const past = addDays(todayCivilDate(), -1);
    api.approve(api.store(0, past, '08:00', '09:00', 60));
    api.approve(api.store(2, past, '08:00', '09:00', 60));
    const own = open(api, '/time/short-absences', HR);
    await screen.findByText('Approved');
    expect(screen.queryByRole('button', { name: /^Cancel the short absence of / })).not.toBeInTheDocument();
    own.unmount();
    open(api, `/time/short-absences?employee=${api.people.employees[2]!.id}`, HR);
    expect(await screen.findByRole('button', { name: /^Cancel the short absence of / })).toBeInTheDocument();
  });

  it('a list he may not read shows the denied state', async () => {
    open(setup([http.get('*/v1/time/short-absences', denied)]), '/time/short-absences');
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
  const card = async () => within(await screen.findByRole('region', { name: 'Short absence details' }));

  it('shows who, when, how many minutes, how many this month beside the limit, and his other requests', async () => {
    const api = setup();
    api.time.short.limit = 60;
    const next = workday(addDays(DAY, 1));
    api.store(2, next, '08:00', '09:00', 60, MOCK_COLLEAGUE);
    const row = api.store(2, DAY, '15:00', '17:00', 120, MOCK_COLLEAGUE);
    assignMock(api.requestOf(row), MOCK_ME);
    openRequest(api, row.approval_request_id!);
    const details = await card();
    expect(details.getByText(new RegExp(api.name(2)))).toBeInTheDocument();
    expect(details.getByText('Time', { selector: 'dt' }).nextElementSibling).toHaveTextContent('15:00 – 17:00');
    expect(details.getByText('Work time covered').nextElementSibling).toHaveTextContent('2 hours');
    expect(details.getByText('2 hours of a limit of 1 hour')).toBeInTheDocument();
    expect(details.getByText(/^1 hour above the monthly limit\. The company warns and does not stop/)).toBeInTheDocument();
    expect(await details.findByText('Bank appointment')).toBeInTheDocument();
    const others = next.startsWith(DAY.slice(0, 7)) ? '1 other request of his in this month' : 'He has no other short absence in this month.';
    expect(await details.findByText(others)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Approve' })).toBeInTheDocument();
  });

  it('nobody decides on himself: a request HR sent for me has no decision buttons for me', async () => {
    const api = setup();
    const row = api.store(0, DAY, '15:00', '17:00', 120, MOCK_HR);
    const { id, employee_code, full_name_ar, full_name_en } = api.people.employees[0]!;
    api.requestOf(row).subject = { id, employee_code, full_name_ar, full_name_en };
    openRequest(api, row.approval_request_id!);
    expect(await screen.findByText('This request is about you, so you do not decide it. Somebody else does.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Approve' })).not.toBeInTheDocument();
  });

  it('taken back after the approval: the request says so, with the reason', async () => {
    const api = setup();
    const row = api.store(2, DAY, '15:00', '17:00', 120, MOCK_COLLEAGUE);
    api.approve(row);
    const { user } = openRequest(api, row.approval_request_id!);
    await user.click(await screen.findByRole('button', { name: 'Cancel the short absence' }));
    const dialog = await screen.findByRole('dialog', { name: 'Cancel an approved short absence' });
    expect(within(dialog).getByText(/^The employee is notified and reads the reason/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Why you cancel it/), 'Wrong day');
    await user.click(within(dialog).getByRole('button', { name: 'Cancel the short absence' }));
    expect(await screen.findByText('Reason: Wrong day')).toBeInTheDocument();
    expect(screen.getByText(/stays approved in its history, but the hours count again/)).toBeInTheDocument();
    expect(screen.getByText('Cancelled after approval')).toBeInTheDocument();
  });

  it('an approver who may not read the record still decides from the request', async () => {
    const api = setup([http.get('*/v1/time/short-absences/:id', denied)]);
    const row = api.store(2, DAY, '15:00', '17:00', 120, MOCK_COLLEAGUE);
    openRequest(api, row.approval_request_id!);
    const details = await card();
    expect(await details.findByText(/^The reason and the attendance record couldn't be shown/)).toBeInTheDocument();
    expect(details.getByText('2 hours (the company has no limit)')).toBeInTheDocument();
  });
});
