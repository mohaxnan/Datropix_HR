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
import { addPolicy } from '@/mocks/timePoliciesHandlers';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { ShortAbsencesPage } from './ShortAbsencesPage';
import type { ExcuseReasonLimits } from './policies/policyModel';
import { isoWeekday, toSaudiInstant } from './timeModel';
import type { ShortAbsenceDayFigures } from './timeTypes';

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

function open(api: Setup, path: string, permissions: readonly string[] = EMPLOYEE, locale: 'en' | 'ar' = 'en') {
  window.history.replaceState(null, '', path);
  return renderScreen(
    <SessionProvider>
      <ShortAbsencesPage />
    </SessionProvider>,
    { client: api.client, locale, permissions: grantedPermissions(permissions) },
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
    expect(within(dialog).getByText("Left of the company's limit after this request").nextElementSibling).toHaveTextContent('2 hours');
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
    expect(await within(dialog).findByText('These hours leave nothing of the work day. Choose "The whole day", or ask for a leave.')).toBeInTheDocument();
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
    expect(screen.getByText('Cancelled before a decision')).toBeInTheDocument();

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

/** An excuse policy for everybody whose personal reasons are limited; work reasons have no limit. */
function limitPersonal(api: Setup, limits: Partial<ExcuseReasonLimits>) {
  return addPolicy(api.time.policies, 'EXCUSE', {
    name: 'Office staff',
    excuse: {
      kinds: ['LATE_ARRIVAL', 'EARLY_LEAVE', 'MID_DAY'],
      reasons: 'PERSONAL_AND_WORK',
      personal: { monthly_requests: null, monthly_minutes: null, daily_minutes: null, past_days: null, ...limits },
      work: null,
      whole_lateness_over_grace: false,
    },
  });
}

const figures = (patch: Partial<ShortAbsenceDayFigures>): ShortAbsenceDayFigures => ({
  absent: false,
  late_minutes: 0,
  early_leave_minutes: 0,
  short_minutes: 0,
  allowed_minutes: 0,
  deducted_minutes: 0,
  ...patch,
});

describe("the employee's excuse policy and what an approval changes (T-0237 slice 2)", () => {
  it('a limit of the kind of reason refuses before sending and says what is left; the other kind is counted apart and is sent as chosen', async () => {
    const previews: URLSearchParams[] = [];
    const api = setup([
      http.get('*/v1/time/short-absences/preview', ({ request }) => {
        previews.push(new URL(request.url).searchParams);
        return undefined;
      }),
    ]);
    limitPersonal(api, { monthly_minutes: 90 });
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const dialog = await fill(user, '15:00', '17:00');
    expect(within(dialog).getByRole('radio', { name: 'Personal' })).toBeChecked();
    expect(await within(dialog).findByText('The request is above the time a month the excuse policy allows for this kind of reason.')).toBeInTheDocument();
    expect(within(dialog).getByText('Left for this month: 1 hour 30 minutes.')).toBeInTheDocument();
    const box = within(dialog).getByRole('region', { name: 'Excuse policy' });
    expect(within(box).getByText('Policy that applies: Office staff')).toBeInTheDocument();
    expect(within(box).getByText('Time this month: 1 hour 30 minutes')).toBeInTheDocument();
    expect(within(box).getByText(/Personal and work requests are counted apart\.$/)).toBeInTheDocument();
    // A request the policy refuses has no figures of an approval, and is not sent.
    expect(within(dialog).queryByRole('region', { name: 'What an approval changes on this day' })).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(posted(api)).toEqual([]);
    expect(previews.filter((query) => query.get('starts_at')).every((query) => query.get('reason_kind') === 'PERSONAL')).toBe(true);

    await user.click(within(dialog).getByRole('radio', { name: 'For work' }));
    expect(await within(dialog).findByText('It sets no limits for this kind of reason.')).toBeInTheDocument();
    expect(within(dialog).queryByText(/^The request is above the time a month/)).toBeNull();
    expect(previews.at(-1)!.get('reason_kind')).toBe('WORK');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('The short absence request was sent for approval.')).toBeInTheDocument();
    expect(posted(api).map((call) => call.body)).toEqual([
      { work_date: DAY, starts_at: `${DAY}T15:00:00+03:00`, ends_at: `${DAY}T17:00:00+03:00`, reason: 'Bank appointment', reason_kind: 'WORK' },
    ]);
    expect(api.time.short.rows[0]).toMatchObject({ reason_kind: 'WORK', kind: 'EARLY_LEAVE' });
  });

  // u878-1 and u878-3: the refusal names the part of the day that was asked for, and a refused request says nothing of an approval.
  it.each([
    ['en', 'The excuse policy does not allow a short absence for leaving early. Choose other hours, or contact HR.', /arriving late|out during the work day/, /^Once approved/],
    ['ar', 'سياسة الاستئذان لا تسمح بالاستئذان عن الانصراف المبكر. اختر ساعات أخرى، أو تواصل مع الموارد البشرية.', /الحضور المتأخر|الخروج أثناء الدوام/, /^إذا اعتُمد الطلب/],
  ] as const)('a part of the day the policy does not allow is named, and the box of an approval is gone while it refuses (%s)', async (locale, refusal, otherParts, onceApproved) => {
    const api = setup();
    addPolicy(api.time.policies, 'EXCUSE', {
      name: 'Office staff',
      excuse: { kinds: ['LATE_ARRIVAL', 'MID_DAY'], reasons: 'PERSONAL_AND_WORK', personal: null, work: null, whole_lateness_over_grace: false },
    });
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`, EMPLOYEE, locale);
    const dialog = await screen.findByRole('dialog');
    const field = (name: string) => dialog.querySelector<HTMLInputElement>(`input[name="${name}"]`)!;
    // Before any hour: nothing is refused, and what an approval does is said.
    expect(await within(dialog).findByText(onceApproved)).toBeInTheDocument();
    await user.type(field('from'), '15:00');
    await user.type(field('to'), '17:00');
    expect(await within(dialog).findByText(refusal)).toBeInTheDocument();
    expect(field('from')).toHaveAttribute('aria-invalid', 'true');
    expect(within(dialog).queryByText(otherParts)).toBeNull();
    expect(within(dialog).queryByText(onceApproved)).toBeNull();
    // Hours in a part it allows: the refusal goes and the box is back.
    await user.clear(field('from'));
    await user.type(field('from'), '11:00');
    await user.clear(field('to'));
    await user.type(field('to'), '12:00');
    expect(await within(dialog).findByText(onceApproved)).toBeInTheDocument();
    expect(within(dialog).queryByText(refusal)).toBeNull();
    expect(posted(api)).toEqual([]);
  });

  // u878-2 and u878-4: one name for the policy, and each of the two monthly limits says whose it is.
  it.each([
    ['en', "Left of the company's limit after this request", "Left of the policy's limits before this request, for this kind of reason:", 'The excuse policy counts personal and work requests apart.', /attendance policy/i],
    ['ar', 'الباقي من حد الشركة بعد هذا الطلب', 'المتبقي من حدود السياسة قبل هذا الطلب لهذا النوع من الأسباب:', 'تحسب سياسة الاستئذان الطلبات الشخصية وطلبات العمل كلًّا على حدة.', /سياسة الحضور/],
  ] as const)("the company's monthly limit and the policy's are named apart, and the policy has one name (%s)", async (locale, company, policy, hint, oldName) => {
    const api = setup();
    api.time.short.limit = 180;
    limitPersonal(api, { monthly_minutes: 120 });
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`, EMPLOYEE, locale);
    const dialog = await screen.findByRole('dialog');
    const field = (name: string) => dialog.querySelector<HTMLInputElement>(`input[name="${name}"]`)!;
    expect(within(dialog).getByText(hint)).toBeInTheDocument();
    await user.type(field('from'), '15:00');
    await user.type(field('to'), '17:00');
    expect(await within(dialog).findByText(policy)).toBeInTheDocument();
    expect(within(dialog).getByText(company)).toBeInTheDocument();
    expect(dialog).not.toHaveTextContent(oldName);
  });

  it.each([
    [{ monthly_minutes: 180 }, 'Time this month: 3 hours', /^The request is above the time a month the excuse policy allows/, 'Left for this month: 1 hour 30 minutes.'],
    [{ monthly_requests: 1 }, 'Requests this month: 1', /^The request is above the number of requests a month the excuse policy allows/, 'No request is left this month.'],
  ] as const)('a limit reached between the preview and sending (409) is said with what is left now: %o', async (limits, before, refusal, left) => {
    const api = setup();
    limitPersonal(api, limits);
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const dialog = await fill(user, '15:00', '17:00');
    // The preview allows it: the policy box says what is left, nothing refuses.
    expect(await within(dialog).findByText(before)).toBeInTheDocument();
    expect(within(dialog).queryByRole('alert')).toBeNull();
    // Another request of his is stored in between (another tab, or HR for him).
    api.store(0, DAY, '08:30', '10:00', 90);
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText(refusal)).toBeInTheDocument();
    expect(await within(dialog).findByText(left)).toBeInTheDocument();
    expect(posted(api)).toHaveLength(1);
    expect(api.time.short.rows).toHaveLength(1);
    expect(screen.queryByText('The short absence request was sent for approval.')).toBeNull();
  });

  it('before sending: the minutes of a day that is over, without the request and with it approved; a coming day says nothing is counted yet', async () => {
    const api = setup();
    api.time.short.monthLate = () => 25;
    const back = (date: string): string => ([1, 2, 3, 4, 7].includes(isoWeekday(date)) ? date : back(addDays(date, -1)));
    const past = back(addDays(todayCivilDate(), -3));
    const first = open(api, `/time/short-absences?date=${past}&ask=1`);
    const dialog = await form();
    await first.user.click(await within(dialog).findByRole('button', { name: 'From the start of work 08:00' }));
    await first.user.type(within(dialog).getByLabelText(/^To/), '09:00');
    const changes = within(await within(dialog).findByRole('region', { name: 'What an approval changes on this day' }));
    expect(changes.getByRole('columnheader', { name: 'Without this request' })).toBeInTheDocument();
    expect(changes.getByRole('columnheader', { name: 'With it approved' })).toBeInTheDocument();
    expect(changes.getByRole('row', { name: 'Late 1 hour 0 minutes' })).toBeInTheDocument();
    expect(changes.getByRole('row', { name: 'Covered by approved short absences 0 minutes 1 hour' })).toBeInTheDocument();
    expect(changes.getByRole('row', { name: 'Counted for deduction by the attendance rules 1 hour 0 minutes' })).toBeInTheDocument();
    expect(changes.getByText(/^Late minutes in .+ so far$/).nextElementSibling).toHaveTextContent('25 minutes');
    expect(changes.getByText(/^Other short absences in .+, waiting or approved$/).nextElementSibling).toHaveTextContent('0 minutes');
    expect(changes.getByText(/^These are minutes, not money/)).toBeInTheDocument();
    first.unmount();

    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const coming = await fill(user, '15:00', '17:00');
    const later = within(await within(coming).findByRole('region', { name: 'What an approval changes on this day' }));
    expect(later.getByText(/^The day is not over yet, so nothing is counted for it\./)).toBeInTheDocument();
    expect(later.queryByRole('table')).toBeNull();
  });
});

describe('the whole day (T-0237)', () => {
  const back = (date: string): string => ([1, 2, 3, 4, 7].includes(isoWeekday(date)) ? date : back(addDays(date, -1)));
  const PAST = back(addDays(todayCivilDate(), -3));

  it('is sent without times; before sending it says what the approval does to a day without a punch, and the list names it', async () => {
    const api = setup();
    const { user } = open(api, `/time/short-absences?date=${PAST}&ask=1`);
    const dialog = await form();
    await user.type(within(dialog).getByLabelText(/^From/), '15:00');
    await user.click(within(dialog).getByRole('radio', { name: 'The whole day' }));
    expect(within(dialog).queryByLabelText(/^From/)).toBeNull();
    expect(within(dialog).getByText(/uses no leave balance\. If your excuse policy does not allow it, ask for a leave/)).toBeInTheDocument();
    await waitFor(() => expect(within(dialog).getByText('Covers of the work time').nextElementSibling).toHaveTextContent('9 hours'));
    expect(within(dialog).getByText(/^Once approved, a day without a punch is an excused absence/)).toBeInTheDocument();
    expect(within(dialog).getByText(/^No punch on this day: without this request it counts as an absence\./)).toBeInTheDocument();
    expect(within(dialog).queryByText(/stays an absence/)).toBeNull();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Family');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('The short absence request was sent for approval.')).toBeInTheDocument();
    expect(posted(api).map((call) => call.body)).toEqual([{ work_date: PAST, whole_day: true, reason: 'Family', reason_kind: 'PERSONAL' }]);
    const list = screen.getByRole('list', { name: 'Short absence requests' });
    expect(within(list).getByText('A whole day')).toBeInTheDocument();
    expect(list).not.toHaveTextContent('08:00');
  });

  it.each([
    ['LATER_DIFFERENCE', /sheet is confirmed, so an approval does not change its numbers/],
    ['PAY_RUN_CLOSED', /an approval changes nothing by itself/],
  ] as const)('a closed month promises nothing about the deduction: %s', async (effect, words) => {
    const api = setup();
    api.time.short.effect = () => effect;
    const { user } = open(api, `/time/short-absences?date=${PAST}&ask=1`);
    const dialog = await form();
    await user.click(within(dialog).getByRole('radio', { name: 'The whole day' }));
    expect(await within(dialog).findByText(/^No punch on this day: .* Once approved it is an excused absence\.$/)).toBeInTheDocument();
    expect(within(dialog).getByText(words)).toBeInTheDocument();
    expect(dialog).not.toHaveTextContent(/nothing is deducted/);
  });

  it.each([
    ['en', 'The whole day', /^The excuse policy does not allow a short absence for a whole day\./],
    ['ar', 'اليوم كله', /^سياسة الاستئذان لا تسمح باستئذان يوم كامل\./],
  ] as const)('a policy without it refuses at the choice, and hours still go (%s)', async (locale, choice, refusal) => {
    const api = setup();
    addPolicy(api.time.policies, 'EXCUSE', {
      name: 'Office staff',
      excuse: { kinds: ['EARLY_LEAVE'], reasons: 'PERSONAL_AND_WORK', personal: null, work: null, whole_lateness_over_grace: false },
    });
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`, EMPLOYEE, locale);
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: choice }));
    expect(await within(dialog).findByText(refusal)).toBeInTheDocument();
    await user.type(dialog.querySelector('textarea')!, 'Family');
    await user.click(dialog.querySelector<HTMLButtonElement>('button[type="submit"]')!);
    expect(posted(api)).toEqual([]);
    await user.click(within(dialog).getAllByRole('radio')[0]!);
    expect(within(dialog).queryByText(refusal)).toBeNull();
  });

  it('a schedule of hours per week, and a day with another request, say why it cannot be asked for', async () => {
    const api = setup([
      http.get('*/v1/time/short-absences/preview', async ({ request }) => {
        if (api.time.short.rows.length > 0 || new URL(request.url).searchParams.get('whole_day') !== 'true') return undefined;
        const day = { starts_at: toSaudiInstant(DAY, '00:00'), ends_at: toSaudiInstant(addDays(DAY, 1), '00:00') };
        return HttpResponse.json({
          ...{ employee_id: api.people.employees[0]!.id, work_date: DAY, periods: [day], minutes: 1440, month_minutes: 0, limit_minutes: null },
          ...{ limit_stops: false, over_limit: false, problem: 'NOT_A_WORK_DAY', effect: 'SHEET', kind: 'FULL_DAY', reason_kind: 'PERSONAL' },
          ...{ policy: null, policy_problem: null, day_effect: null },
        });
      }),
    ]);
    const first = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const dialog = await form();
    await first.user.click(within(dialog).getByRole('radio', { name: 'The whole day' }));
    expect(await within(dialog).findByText(/^The work schedule on this day sets hours for the week/)).toBeInTheDocument();
    expect(within(dialog).queryByText(/^Not a work day/)).toBeNull();
    expect(within(dialog).queryByText(/^Once approved/)).toBeNull();
    first.unmount();
    api.store(0, DAY, '08:00', '09:00', 60);
    const { user } = open(api, `/time/short-absences?date=${DAY}&ask=1`);
    const again = await form();
    await user.click(within(again).getByRole('radio', { name: 'The whole day' }));
    expect(await within(again).findByText(/^Another short absence already waits or is approved on this day/)).toBeInTheDocument();
    await user.type(within(again).getByLabelText(/^Reason/), 'Family');
    await user.click(within(again).getByRole('button', { name: 'Send request' }));
    expect(posted(api)).toEqual([]);
  });
});

describe('deciding', () => {
  const openRequest = (api: Setup, id: string, locale: 'en' | 'ar' = 'en') =>
    renderScreen(
      <SessionProvider>
        <RequestDetailPage id={id} />
      </SessionProvider>,
      { client: api.client, locale, permissions: grantedPermissions(HR) },
    );
  /** A waiting request of a colleague for work, leaving two hours early on a day that is over, with its figures. */
  const withFigures = (api: Setup, after: Partial<ShortAbsenceDayFigures> = {}) => {
    const row = storeShortAbsence(
      api.time,
      api.people.employees[2]!,
      { work_date: DAY, starts_at: toSaudiInstant(DAY, '15:00'), ends_at: toSaudiInstant(DAY, '17:00'), reason: 'Site visit', reason_kind: 'WORK' },
      {
        minutes: 120,
        month_minutes: 0,
        limit_minutes: null,
        kind: 'EARLY_LEAVE',
        effect: {
          before: figures({ early_leave_minutes: 120, deducted_minutes: 120 }),
          after: figures({ allowed_minutes: 120, ...after }),
          month_excuse_minutes: 60,
          month_late_minutes: 15,
          as_of: '2026-12-01T09:00:00Z',
        },
      },
      MOCK_COLLEAGUE,
    );
    assignMock(api.requestOf(row), MOCK_ME);
    return row;
  };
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

  it('the approver reads the part of the day, the kind of reason and the minutes before and after an approval (T-0237 slice 2)', async () => {
    const api = setup();
    openRequest(api, withFigures(api).approval_request_id!);
    const details = await card();
    expect((await details.findByText('Part of the day')).nextElementSibling).toHaveTextContent('Leaving early');
    expect(details.getByText('Kind of reason').nextElementSibling).toHaveTextContent('For work');
    const changes = within(details.getByRole('region', { name: 'What an approval changes on this day' }));
    expect(changes.getByRole('row', { name: 'Early leave 2 hours 0 minutes' })).toBeInTheDocument();
    expect(changes.getByRole('row', { name: 'Covered by approved short absences 0 minutes 2 hours' })).toBeInTheDocument();
    expect(changes.getByRole('row', { name: 'Counted for deduction by the attendance rules 2 hours 0 minutes' })).toBeInTheDocument();
    expect(changes.getByText(/^Other short absences in .+, waiting or approved$/).nextElementSibling).toHaveTextContent('1 hour');
    expect(changes.getByText(/^Late minutes in .+ so far$/).nextElementSibling).toHaveTextContent('15 minutes');
    expect(changes.queryByText(/^No punch on this day/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Approve' })).toBeInTheDocument();
  });

  it('a day without any punch stays an absence, and the card says so; Arabic shows the same card', async () => {
    const api = setup();
    openRequest(api, withFigures(api, { absent: true }).approval_request_id!, 'ar');
    const details = within(await screen.findByRole('region', { name: 'ما يغيّره الاعتماد في هذا اليوم' }));
    expect(details.getByText('لا بصمة في هذا اليوم: يُحسب غيابًا، لأن المطلوب ساعات منه فقط.')).toBeInTheDocument();
    expect(details.getByRole('columnheader', { name: 'دون هذا الطلب' })).toBeInTheDocument();
    expect(details.getByRole('columnheader', { name: 'بعد اعتماده' })).toBeInTheDocument();
    expect(screen.getByText('انصراف مبكر')).toBeInTheDocument();
    expect(screen.getByText('للعمل')).toBeInTheDocument();
  });

  it('a record without figures (from before they were kept, or unreadable) shows no table and no kind', async () => {
    const api = setup();
    const row = api.store(2, DAY, '15:00', '17:00', 120, MOCK_COLLEAGUE);
    openRequest(api, row.approval_request_id!);
    const details = await card();
    expect(await details.findByText('Bank appointment')).toBeInTheDocument();
    expect(details.queryByRole('region', { name: 'What an approval changes on this day' })).toBeNull();
    expect(details.queryByText('Part of the day')).toBeNull();
  });

  it('the approver reads that it is the whole day, not its hours, and what an approval does', async () => {
    const api = setup();
    const row = withFigures(api);
    Object.assign(row, { kind: 'FULL_DAY', effect: { ...row.effect!, before: figures({ absent: true }), after: figures({ allowed_minutes: 540 }) } });
    openRequest(api, row.approval_request_id!);
    const details = await card();
    await waitFor(() => expect(details.getByText('Time', { selector: 'dt' }).nextElementSibling).toHaveTextContent(/^A whole day$/));
    expect(details.queryByText('Part of the day')).toBeNull();
    expect(details.getByText(/without this request it counts as an absence\. Once approved it is an excused absence\.$/)).toBeInTheDocument();
    expect(details.getByText(/^Once approved, a day without a punch is an excused absence/)).toBeInTheDocument();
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
