import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { callApi } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, halfWindow, seed } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { InboxPage } from '@/modules/approvals/InboxPage';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { SessionProvider } from '@/modules/auth/session';
import { setting } from '@/test/adminFixtures';
import { renderScreen } from '@/test/fakeApi';
import { LeaveAdminPage } from './LeaveAdminPage';
import { MyLeavePage } from './MyLeavePage';
import { DAY_COUNT_DELAY_MS, RequestLeaveDialog } from './RequestLeaveDialog';
import { TeamCalendarPage } from './TeamCalendarPage';
import { leaveApi } from './leaveApi';

/** Half-day leave on the screens (T-0253 S3): the request form, the lists and calendar, the type's switch, the mocks. */

vi.setConfig({ testTimeout: 30_000 });

const SESSION = http.get('*/v1/auth/session', () =>
  HttpResponse.json({
    user_id: '33333333-3333-4333-8333-333333333333',
    tenant_id: '11111111-1111-4111-8111-111111111111',
    membership_id: MOCK_ME,
    membership_kind: 'MEMBER',
    expires_at: '2030-01-01T00:00:00Z',
    idle_expires_at: '2030-01-01T00:00:00Z',
    csrf_token: 'test-csrf',
    memberships: [
      {
        tenant_id: '11111111-1111-4111-8111-111111111111',
        tenant_name_ar: 'شركة تجريبية',
        tenant_name_en: 'Demo Co.',
        role_codes: ['manager'],
        mfa_required: false,
      },
    ],
  }),
);

function mockApi(options: Parameters<typeof createLeaveDb>[0] = {}, extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, halfDays: true, ...options });
  const client = createMockApiClient([...extra, SESSION, ...createPeopleHandlers(people), ...createApprovalsHandlers(approvals), ...createLeaveHandlers(db)]);
  return { client, db, approvals, people };
}

function withSession(ui: ReactNode) {
  return <SessionProvider>{ui}</SessionProvider>;
}

const COUNTED = { timeout: DAY_COUNT_DELAY_MS + 2000 };
// Sunday 7 March 2027 is a work day; Friday 12 March is the weekend.
const WORK_DAY = '2027-03-07';
const REST_DAY = '2027-03-12';

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('requesting half a day', () => {
  it('asks for the first half: one day, the times of the shift, half a day from the balance', async () => {
    const { client, db, approvals } = mockApi();
    const { user } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave' }));

    // A type that takes whole days only offers no choice.
    await user.selectOptions(dialog.getByLabelText(/^Leave type/), 'SICK');
    expect(dialog.queryByRole('group', { name: 'How long' })).toBeNull();

    await user.selectOptions(dialog.getByLabelText(/^Leave type/), 'ANNUAL');
    const choice = within(dialog.getByRole('group', { name: 'How long' }));
    expect(choice.getByRole('radio', { name: 'Whole days' })).toBeChecked();
    await user.click(choice.getByRole('radio', { name: 'First half of the day' }));
    // A half is one day: no end date is asked.
    expect(dialog.queryByLabelText(/^To/)).toBeNull();
    await user.type(dialog.getByLabelText(/^Day/), WORK_DAY);
    expect(await dialog.findByText('Days counted from your balance: 0.5', {}, COUNTED)).toBeInTheDocument();
    expect(dialog.getByText('First half: 08:00 to 12:00')).toBeInTheDocument();

    // The other half of the same shift.
    await user.click(choice.getByRole('radio', { name: 'Second half of the day' }));
    expect(await dialog.findByText('Second half: 12:00 to 16:00', {}, COUNTED)).toBeInTheDocument();

    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('Your leave request was sent for approval.')).toBeInTheDocument();
    const created = db.requests.at(-1)!;
    expect(created).toMatchObject({
      leave_type_code: 'ANNUAL',
      start_date: WORK_DAY,
      end_date: WORK_DAY,
      days: 1,
      days_x100: 50,
      half_day: { day_part: 'SECOND_HALF', start_time: '12:00', end_time: '16:00', starts_next_day: false, ends_next_day: false },
    });
    expect(approvals.requests.find((r) => r.id === created.approval_request_id)?.facts).toMatchObject({ days: 1, day_part: 'SECOND_HALF' });

    // My list says the half and its times, and half a day.
    const table = within(await screen.findByRole('table', { name: 'Leave requests' }));
    const row = within((await table.findByText('Second half: 12:00 to 16:00')).closest('tr')!);
    expect(row.getByText('0.5')).toBeInTheDocument();
  });

  it('says why a day cannot be cut in half, under the choice, before the request is sent', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave' }));
    await user.selectOptions(dialog.getByLabelText(/^Leave type/), 'ANNUAL');
    const first = dialog.getByRole('radio', { name: 'First half of the day' });
    await user.click(first);
    await user.type(dialog.getByLabelText(/^Day/), REST_DAY);
    const reason = await dialog.findByText(/^There is no shift on this day to cut in half/, {}, COUNTED);
    expect(reason).toHaveAttribute('role', 'alert');
    expect(first).toHaveAttribute('aria-invalid', 'true');
    expect(first).toHaveAccessibleDescription(/^There is no shift on this day/);

    // Sent anyway: the server refuses it with the same reason and nothing is created.
    const before = db.requests.length;
    await user.click(dialog.getByRole('button', { name: 'Send request' }));
    await waitFor(() => expect(first).toHaveFocus());
    expect(db.requests).toHaveLength(before);
    expect(dialog.getByText(/^There is no shift on this day to cut in half/)).toBeInTheDocument();

    // Back to whole days: the reason goes, and the end date is asked again.
    await user.click(dialog.getByRole('radio', { name: 'Whole days' }));
    expect(dialog.queryByText(/^There is no shift on this day/)).toBeNull();
    expect(dialog.getByLabelText(/^To/)).toBeInTheDocument();
  });

  it('offers no half day while the company switch is off', async () => {
    const { client } = mockApi({ halfDays: false });
    const { user } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Request leave' }));
    await user.selectOptions(dialog.getByLabelText(/^Leave type/), 'ANNUAL');
    expect(dialog.queryByRole('group', { name: 'How long' })).toBeNull();
    expect(dialog.getByLabelText(/^To/)).toBeInTheDocument();
  });

  it('in Arabic: the choice, the times and the half day', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<MyLeavePage />, { client });
    await user.click(await screen.findByRole('button', { name: 'طلب إجازة' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'طلب إجازة' }));
    await user.selectOptions(dialog.getByLabelText(/^نوع الإجازة/), 'ANNUAL');
    await user.click(within(dialog.getByRole('group', { name: 'مدة الإجازة' })).getByRole('radio', { name: 'النصف الأول من اليوم' }));
    await user.type(dialog.getByLabelText(/^اليوم/), WORK_DAY);
    expect(await dialog.findByText('النصف الأول: من 08:00 إلى 12:00', {}, COUNTED)).toBeInTheDocument();
    expect(dialog.getByText('تُحتسب من رصيدك. عدد الأيام: 0.5')).toBeInTheDocument();
  });

  describe('for someone else', () => {
    const HR = grantedPermissions([PERMISSION.leaveSubmitOnBehalf, PERMISSION.settingsRead]);
    const companySwitch = (on: boolean) =>
      http.get('*/v1/tenancy/settings', () => HttpResponse.json({ settings: [setting('leave.half_day_enabled', 'LEAVE', 'BOOLEAN', on, false)] }));

    it('offers the half the type allows and counts it from his shift', async () => {
      const { client, db, people } = mockApi({}, [companySwitch(true)]);
      const target = people.employees[4]!;
      // He works a split day: the two periods are the two halves.
      db.shiftOf = (employee) =>
        employee === target.id
          ? [
              ['08:00', '12:00'],
              ['16:00', '20:00'],
            ]
          : [['08:00', '16:00']];
      const onSubmitted = vi.fn();
      const { user } = renderScreen(
        <RequestLeaveDialog
          types={db.types.filter((type) => type.code === 'ANNUAL')}
          balances={[]}
          employeeId={target.id}
          employeeName="Someone"
          onClose={() => {}}
          onSubmitted={onSubmitted}
        />,
        { client, locale: 'en', permissions: HR },
      );
      const dialog = within(await screen.findByRole('dialog', { name: 'Request leave for Someone' }));
      await user.click(await dialog.findByRole('radio', { name: 'Second half of the day' }));
      await user.type(dialog.getByLabelText(/^Day/), WORK_DAY);
      expect(await dialog.findByText('Second half: 16:00 to 20:00', {}, COUNTED)).toBeInTheDocument();
      expect(dialog.getByText('Days counted from the balance of Someone: 0.5')).toBeInTheDocument();
      await user.click(dialog.getByRole('button', { name: 'Send request' }));
      await waitFor(() => expect(onSubmitted).toHaveBeenCalled());
      expect(db.requests.at(-1)).toMatchObject({ employee_id: target.id, days_x100: 50, half_day: { day_part: 'SECOND_HALF', start_time: '16:00' } });
    });

    it('offers none when the company switch is known to be off', async () => {
      const { client, db, people } = mockApi({}, [companySwitch(false)]);
      renderScreen(
        <RequestLeaveDialog
          types={db.types.filter((type) => type.code === 'ANNUAL')}
          balances={[]}
          employeeId={people.employees[4]!.id}
          employeeName="Someone"
          onClose={() => {}}
          onSubmitted={() => {}}
        />,
        { client, locale: 'en', permissions: HR },
      );
      const dialog = within(await screen.findByRole('dialog', { name: 'Request leave for Someone' }));
      await waitFor(() => expect(dialog.queryByRole('group', { name: 'How long' })).toBeNull());
    });
  });
});

describe('a half-day leave in the lists', () => {
  it('the team calendar marks the half, with its words, and counts half a day', async () => {
    const { client, db } = mockApi();
    const employee = db.employees[5]!;
    const day = `${db.today.slice(0, 7)}-24`;
    seed(db, employee.id, 'ANNUAL', day, day, 'APPROVED', undefined, 'FIRST_HALF');
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    const list = within(await screen.findByRole('table', { name: 'Leave this month' }));
    const row = within((await list.findByText('First half: 08:00 to 12:00')).closest('tr')!);
    expect(row.getByRole('rowheader', { name: employee.full_name_en! })).toBeInTheDocument();
    expect(row.getByText('0.5')).toBeInTheDocument();
    // The day cell says the half to a screen reader; the legend names the mark.
    expect(screen.getByText(/: Annual leave, First half: 08:00 to 12:00, Approved$/)).toBeInTheDocument();
    expect(within(screen.getByRole('list', { name: 'Legend' })).getByText('Half-day leave')).toBeInTheDocument();
  });

  it('the two halves of one day read as two leaves in one cell', async () => {
    const { client, db } = mockApi({ withRequests: false });
    const employee = db.employees[5]!;
    const day = `${db.today.slice(0, 7)}-24`;
    seed(db, employee.id, 'ANNUAL', day, day, 'APPROVED', undefined, 'FIRST_HALF');
    seed(db, employee.id, 'ANNUAL', day, day, 'PENDING', undefined, 'SECOND_HALF');
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave this month' });
    expect(
      screen.getByText(/: Annual leave, First half: 08:00 to 12:00, Approved \/ .+: Annual leave, Second half: 12:00 to 16:00, Waiting for approval$/),
    ).toBeInTheDocument();
  });

  it('my list in Arabic says the half', async () => {
    const { client, db } = mockApi({ withRequests: false });
    seed(db, db.me!, 'ANNUAL', WORK_DAY, WORK_DAY, 'APPROVED', undefined, 'SECOND_HALF');
    renderScreen(<MyLeavePage />, { client });
    const table = within(await screen.findByRole('table', { name: 'طلبات الإجازة' }));
    expect(await table.findByText('النصف الثاني: من 12:00 إلى 16:00')).toBeInTheDocument();
    expect(table.getByText('0.5')).toBeInTheDocument();
  });

  it('the approvals inbox and the leave details say half a day, not one day', async () => {
    const { client, db } = mockApi({ withRequests: false });
    // A colleague asked: the inbox does not list a request of my own.
    seed(db, db.employees[2]!.id, 'ANNUAL', WORK_DAY, WORK_DAY, 'PENDING', MOCK_COLLEAGUE, 'FIRST_HALF');
    const pending = db.requests.at(-1)!;
    const inbox = renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Requests waiting for my decision' });
    expect(await within(table).findByText('Annual leave · half a day (First half)')).toBeInTheDocument();
    inbox.unmount();

    renderScreen(withSession(<RequestDetailPage id={pending.approval_request_id!} />), { client, locale: 'en' });
    const section = within(await screen.findByRole('region', { name: 'Leave details' }));
    expect(await section.findByText('0.5 days')).toBeInTheDocument();
    expect(section.getByText('First half: 08:00 to 12:00')).toBeInTheDocument();
    expect(section.getByText('0.5 days at 100% pay')).toBeInTheDocument();
  });
});

describe("the type's switch", () => {
  it('is offered on the annual leave and saved with the new version', async () => {
    const { client, db } = mockApi({ halfDays: false, withCompanyType: true });
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const law = await screen.findByRole('table', { name: 'Labour law types' });
    await user.click(within(law).getByRole('button', { name: 'New version: Annual leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'New version of Annual leave' }));
    const from = dialog.getByLabelText(/^In force from/);
    await user.clear(from);
    await user.type(from, '2027-01-01');
    const box = dialog.getByRole('checkbox', { name: 'May be taken as half a day' });
    expect(box).not.toBeChecked();
    expect(box).toHaveAccessibleDescription(/It works only when half-day leave is switched on in the leave settings\./);
    await user.click(box);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/^A new version of Annual leave was saved/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({ code: 'ANNUAL', effective_from: '2027-01-01', half_day_allowed: true });
  });

  it('is not offered on a type of whole days by law', async () => {
    const { client } = mockApi({ withCompanyType: true });
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const law = await screen.findByRole('table', { name: 'Labour law types' });
    // The list names the types that take half days.
    expect(within(law).getByRole('row', { name: /Annual leave/ })).toHaveTextContent('half day allowed');
    await user.click(within(law).getByRole('button', { name: 'New version: Bereavement leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'New version of Bereavement leave' }));
    expect(dialog.queryByRole('checkbox', { name: 'May be taken as half a day' })).toBeNull();
  });

  it('a company type: refused as it is ticked when the type is not paid in full, and nothing is saved', async () => {
    const { client, db } = mockApi({ withCompanyType: true });
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const company = await screen.findByRole('table', { name: 'Company types' });
    await user.click(within(company).getByRole('button', { name: 'New version: Training leave' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'New version of Training leave' }));
    const box = dialog.getByRole('checkbox', { name: 'May be taken as half a day' });
    await user.click(box);
    expect(box).not.toHaveAttribute('aria-invalid');
    const pay = dialog.getByLabelText(/^Pay %/);
    await user.clear(pay);
    await user.type(pay, '50');
    expect(box).toHaveAccessibleDescription(/For now, a type must be paid in full \(100%\) to be taken as half a day\./);
    await user.selectOptions(dialog.getByLabelText(/^Event date/), 'REQUIRED');
    expect(box).toHaveAccessibleDescription(/without an event date or pay tiers, can be taken as half a day\./);
    const before = db.types.length;
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(box).toHaveFocus());
    expect(db.types).toHaveLength(before);
  });
});

describe('the mocks answer like the server', () => {
  const body = (extra: object = {}) => ({ leave_type_code: 'ANNUAL', start_date: WORK_DAY, end_date: WORK_DAY, ...extra });
  const refusal = (outcome: { ok: true } | { ok: false; failure: { details: ReadonlyArray<{ field: string; code: string }> } }) =>
    outcome.ok ? null : outcome.failure.details;

  it('two halves of one day are two requests and one day; the same half or a whole day overlaps', async () => {
    const { client, db } = mockApi({ withRequests: false });
    const send = (extra: object) => callApi(() => leaveApi.submitRequest(client, body(extra)));
    const first = await send({ day_part: 'FIRST_HALF' });
    expect(first.ok && first.data).toMatchObject({ days: 1, days_x100: 50, half_day: { day_part: 'FIRST_HALF', start_time: '08:00', end_time: '12:00' } });
    expect(refusal(await send({ day_part: 'FIRST_HALF' }))).toEqual([{ field: 'start_date', code: 'OVERLAPS' }]);
    expect((await send({ day_part: 'SECOND_HALF' })).ok).toBe(true);
    expect(refusal(await send({}))).toEqual([{ field: 'start_date', code: 'OVERLAPS' }]);
    const balances = await callApi(() => leaveApi.balances(client, db.me!));
    expect(balances.ok && balances.data.items.find((item) => item.leave_type_code === 'ANNUAL')?.pending_x100).toBe(100);
    // A request of whole days carries no half and its days in hundredths.
    const whole = await callApi(() => leaveApi.submitRequest(client, { leave_type_code: 'ANNUAL', start_date: '2027-03-08', end_date: '2027-03-09' }));
    expect(whole.ok && whole.data).toMatchObject({ days: 2, days_x100: 200 });
    expect(whole.ok && whole.data).not.toHaveProperty('half_day');
  });

  it('refuses a half with the reason of the server, in its order', async () => {
    const { client, db } = mockApi({ withRequests: false });
    const send = (extra: object) => callApi(() => leaveApi.submitRequest(client, body(extra)));
    const count = (query: object) =>
      callApi(() => leaveApi.dayCount(client, { leave_type_code: 'ANNUAL', start_date: WORK_DAY, end_date: WORK_DAY, day_part: 'FIRST_HALF', ...query }));
    const day_part = (code: string) => [{ field: 'day_part', code }];

    expect(refusal(await send({ day_part: 'FIRST_HALF', end_date: '2027-03-08' }))).toEqual(day_part('NOT_ONE_DAY'));
    expect(refusal(await count({ end_date: '2027-03-08' }))).toEqual(day_part('NOT_ONE_DAY'));
    expect(refusal(await count({ start_date: REST_DAY, end_date: REST_DAY }))).toEqual(day_part('NO_SHIFT_THAT_DAY'));
    expect(refusal(await count({ leave_type_code: 'SICK' }))).toEqual(day_part('NOT_ALLOWED_FOR_TYPE'));

    db.shiftOf = () => 'OPEN';
    expect(refusal(await count({}))).toEqual(day_part('SHIFT_WITHOUT_FIXED_TIMES'));
    db.shiftOf = () => [
      ['06:00', '09:00'],
      ['10:00', '13:00'],
      ['14:00', '17:00'],
    ];
    expect(refusal(await send({ day_part: 'SECOND_HALF' }))).toEqual(day_part('MORE_THAN_TWO_PERIODS'));
    db.shiftOf = undefined;

    // A type that allows halves but is not paid in full (payroll does not read the half yet).
    db.types = db.types.map((type) => (type.code === 'UNPAID' ? { ...type, half_day_allowed: true } : type));
    expect(refusal(await count({ leave_type_code: 'UNPAID' }))).toEqual(day_part('NEEDS_FULL_PAY'));

    db.halfDay = false;
    expect(refusal(await count({}))).toEqual(day_part('HALF_DAY_DISABLED'));
    expect(db.requests).toHaveLength(0);
  });

  it('the day count gives the half and its times; whole days give their hundredths', async () => {
    const { client } = mockApi({ withRequests: false });
    const half = await callApi(() => leaveApi.dayCount(client, { leave_type_code: 'ANNUAL', start_date: WORK_DAY, end_date: WORK_DAY, day_part: 'SECOND_HALF' }));
    expect(half.ok && half.data).toMatchObject({ days: 1, days_x100: 50, half_day: { day_part: 'SECOND_HALF', start_time: '12:00', end_time: '16:00' } });
    const whole = await callApi(() => leaveApi.dayCount(client, { leave_type_code: 'ANNUAL', start_date: WORK_DAY, end_date: '2027-03-09' }));
    expect(whole.ok && whole.data).toMatchObject({ days: 3, days_x100: 300 });
    expect(whole.ok && whole.data).not.toHaveProperty('half_day');
  });

  it('cuts a night shift across midnight and names the next day', () => {
    const db = createLeaveDb({ halfDays: true, withRequests: false });
    db.shiftOf = () => [['22:00', '06:00']];
    expect(halfWindow(db, db.me!, WORK_DAY, 'FIRST_HALF')).toEqual({
      day_part: 'FIRST_HALF',
      start_time: '22:00',
      end_time: '02:00',
      starts_next_day: false,
      ends_next_day: true,
    });
    expect(halfWindow(db, db.me!, WORK_DAY, 'SECOND_HALF')).toEqual({
      day_part: 'SECOND_HALF',
      start_time: '02:00',
      end_time: '06:00',
      starts_next_day: true,
      ends_next_day: true,
    });
    db.shiftOf = () => [];
    expect(halfWindow(db, db.me!, WORK_DAY, 'FIRST_HALF')).toBe('NO_SHIFT_THAT_DAY');
  });

  it('my own list says which types take half a day; a type refuses the switch like the server', async () => {
    const { client, db } = mockApi({ withCompanyType: true, withRequests: false });
    const me = await callApi(() => leaveApi.me(client));
    const mine = me.ok ? (me.data.requestable_types ?? []) : [];
    expect(mine.find((type) => type.code === 'ANNUAL')?.half_day).toBe(true);
    expect(mine.find((type) => type.code === 'SICK')?.half_day).toBe(false);

    const training = db.types.find((type) => type.code === 'co_training')!;
    const version = (extra: object) =>
      callApi(() =>
        leaveApi.createTypeVersion(client, 'co_training', {
          effective_from: '2027-06-01',
          name_ar: training.name_ar,
          name_en: training.name_en,
          enabled: true,
          balance_rule: 'NONE',
          day_count: 'WORKING',
          pay_bp: 10000,
          once_per_employment: false,
          min_service_days: 0,
          half_day_allowed: true,
          ...extra,
        }),
      );
    expect(refusal(await version({ pay_bp: 0 }))).toEqual([{ field: 'half_day_allowed', code: 'NEEDS_FULL_PAY' }]);
    expect(refusal(await version({ event_rule: 'REQUIRED' }))).toEqual([{ field: 'half_day_allowed', code: 'NOT_ALLOWED' }]);
    const saved = await version({});
    expect(saved.ok && saved.data.half_day_allowed).toBe(true);
  });

  it('the settings mock refuses to switch half days on until attendance reads them', async () => {
    const client = createMockApiClient(createSettingsHandlers());
    const patch = (value: boolean | null) => callApi(() => client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: 'leave.half_day_enabled', value }] } }));
    expect(refusal(await patch(true))).toEqual([{ field: 'changes[0].value', code: 'HALF_DAY_NEEDS_S2' }]);
    expect((await patch(false)).ok).toBe(true);
    expect((await patch(null)).ok).toBe(true);
    const read = await callApi(() => client.GET('/v1/tenancy/settings'));
    expect(read.ok && read.data.settings.find((one) => one.key === 'leave.half_day_enabled')).toMatchObject({ value: false, value_type: 'BOOLEAN', group: 'LEAVE' });
  });
});
