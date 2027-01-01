import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

// Screen flows with many mocked calls: more than the 5 s default on a busy machine.
vi.setConfig({ testTimeout: 15_000 });
import { MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { type TimeDb, computeDay, createTimeDb, createTimeHandlers, notChecked } from '@/mocks/timeHandlers';
import { addPolicy } from '@/mocks/timePoliciesHandlers';
import { InboxPage } from '@/modules/approvals/InboxPage';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { SessionProvider } from '@/modules/auth/session';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { AttendanceCalendarPage } from './AttendanceCalendarPage';
import { DailyBoardPage } from './DailyBoardPage';
import { PunchesPage } from './PunchesPage';
import { PatternsPage } from './PatternsPage';
import { boardBucket, countBuckets, saudiTimeOf } from './timeModel';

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
        role_codes: ['hr_admin'],
        mfa_required: false,
      },
    ],
  }),
);

const TODAY = todayCivilDate();
const LAST_MONTH = shiftMonth(monthOf(TODAY), -1);

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: TimeDb = createTimeDb({ employees: people.employees, approvals, days: 45 });
  const client = createMockApiClient([
    ...extra,
    SESSION,
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees, approvals, withRequests: false })),
    ...createTimeHandlers(db),
  ]);
  return { client, db, approvals, people };
}

function withSession(ui: ReactNode) {
  return <SessionProvider>{ui}</SessionProvider>;
}

afterEach(() => vi.useRealTimers());

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('Assignment log (legacy, under work patterns)', () => {
  it('assigns a shift to a unit and removes it', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<PatternsPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Assignment log' }));
    expect(await screen.findByText('No assignments')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Assign shift' }));
    const dialog = await screen.findByRole('dialog', { name: 'Assign a shift' });
    await user.click(within(dialog).getByRole('radio', { name: 'Unit' }));
    const unit = within(dialog).getByRole('combobox', { name: /^Unit/ });
    await user.selectOptions(unit, within(unit).getAllByRole('option')[1]!);
    await user.selectOptions(within(dialog).getByLabelText(/^Shift/), 'Night shift (22:00–06:00)');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Assignment saved.')).toBeInTheDocument();
    expect(db.assignments).toHaveLength(1);
    expect(db.assignments[0]!.org_unit_id).not.toBeNull();

    const table = await screen.findByRole('table', { name: 'Shift assignments' });
    await user.click(within(table).getByRole('button', { name: /^Remove the assignment of Unit: / }));
    const confirm = await screen.findByRole('dialog', { name: 'Remove the assignment?' });
    await user.click(within(confirm).getByRole('button', { name: 'Remove' }));
    expect(await screen.findByText('Assignment removed.')).toBeInTheDocument();
    expect(db.assignments).toHaveLength(0);
  });
});

describe('Punches', () => {
  it("shows an employee's punches and adds one by hand", async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Choose an employee' })).toBeInTheDocument();
    const employee = db.employees[0]!;
    const picker = (await screen.findAllByLabelText(/^Employee/))[0]!;
    await waitFor(() => expect(within(picker).getAllByRole('option').length).toBeGreaterThan(1));
    await user.selectOptions(picker, employee.id);
    await user.click(screen.getByRole('button', { name: 'Show' }));
    const table = await screen.findByRole('table', { name: 'Employee punches' });
    expect(within(table).getAllByText('Device file').length).toBeGreaterThan(0);

    await user.click(screen.getByRole('button', { name: 'Add punch' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a punch by hand' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('This field is required.')).toBeInTheDocument();
    const yesterday = addDays(TODAY, -1);
    const date = within(dialog).getByLabelText(/^Day/);
    await user.clear(date);
    await user.type(date, yesterday);
    await user.type(within(dialog).getByLabelText(/^Time/), '12:34');
    await user.selectOptions(within(dialog).getByLabelText(/^Type/), 'OUT');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Punch recorded.')).toBeInTheDocument();
    const manual = db.punches.find((p) => p.source === 'MANUAL')!;
    expect(manual).toMatchObject({ employee_id: employee.id, direction: 'OUT' });
    expect(saudiTimeOf(manual.punched_at)).toBe('12:34');
    expect(await screen.findByText('Entered by hand')).toBeInTheDocument();
  });

  it('previews a pasted device file, imports it and lists the refused lines', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Import file' }));
    const code = db.employees[1]!.employee_code;
    const day = addDays(TODAY, -2);
    const text = `code;time;type\n${code};${day} 07:55;IN\n${code};${day} 17:10;OUT\nZ999;${day} 08:00;IN\n`;
    await user.click(screen.getByLabelText(/^Or paste the file content/));
    await user.paste(text);
    await user.click(screen.getByRole('button', { name: 'Preview' }));
    const preview = await screen.findByRole('table', { name: 'First lines of the file' });
    expect(within(preview).getByRole('columnheader', { name: 'time' })).toBeInTheDocument();
    expect(within(preview).getAllByRole('row')).toHaveLength(4);
    expect(screen.getByText(/3 lines · semicolon-separated · has a header line/)).toBeInTheDocument();

    const before = db.punches.length;
    await user.click(screen.getByRole('button', { name: 'Import' }));
    expect(await screen.findByRole('heading', { name: 'Import result' })).toBeInTheDocument();
    expect(screen.getByText('Valid lines: 2, of which 2 new punches.')).toBeInTheDocument();
    const refused = screen.getByRole('table', { name: 'Refused lines' });
    expect(within(refused).getByRole('row', { name: '4 No employee with this code' })).toBeInTheDocument();
    expect(db.punches.length).toBe(before + 2);

    // The same file again adds nothing.
    await user.click(screen.getByRole('button', { name: 'Import another file' }));
    await user.click(screen.getByLabelText(/^Or paste the file content/));
    await user.paste(text);
    await user.click(screen.getByRole('button', { name: 'Preview' }));
    await user.click(await screen.findByRole('button', { name: 'Import' }));
    expect(await screen.findByText('Valid lines: 2, of which 0 new punches.')).toBeInTheDocument();
  });
});

describe('Daily attendance', () => {
  it("shows yesterday's computed buckets and rows", async () => {
    const { client, db } = mockApi();
    renderScreen(<DailyBoardPage />, { client, locale: 'en' });
    const yesterday = addDays(TODAY, -1);
    const active = db.employees.filter((e) => e.status === 'ACTIVE');
    const expected = countBuckets(active.map((e) => computeDay(db, e, yesterday)));
    const table = await screen.findByRole('table', { name: /^Attendance on / });
    await waitFor(() => expect(within(table).queryByText('Loading…')).toBeNull());
    const tiles = screen.getAllByRole('definition');
    expect(tiles.map((tile) => Number(tile.textContent))).toEqual([
      expected.onTime,
      expected.late,
      expected.absent,
      expected.onLeave,
      expected.off,
    ]);
    const late = active.find((e) => boardBucket(computeDay(db, e, yesterday)) === 'late');
    if (late) {
      const row = within(table).getByRole('row', { name: new RegExp(late.full_name_en) });
      expect(within(row).getByText(`${computeDay(db, late, yesterday).late_minutes} min`)).toBeInTheDocument();
    }
  });

  it('shows today live from the punches so far', async () => {
    // At noon in Riyadh: a minute after midnight, the punch of a minute ago is of yesterday.
    vi.useFakeTimers({ toFake: ['Date'], now: new Date(`${todayCivilDate()}T12:00:00+03:00`) });
    const { client, db } = mockApi();
    const employee = db.employees[0]!;
    db.punches.push({
      id: '81000000-0000-4000-8000-ffffffffffff',
      employee_id: employee.id,
      punched_at: new Date(Date.now() - 60_000).toISOString(),
      direction: 'IN',
      source: 'IMPORT',
      recorded_by_membership_id: null,
      created_at: '2026-12-01T07:00:00Z',
      ...notChecked(),
    });
    const { user } = renderScreen(<DailyBoardPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Today' }));
    expect(await screen.findByText(/This shows who has punched so far/)).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: "Today's punches so far" });
    const row = await within(table).findByRole('row', { name: new RegExp(employee.full_name_en) });
    await waitFor(() => expect(within(row).getAllByText(/^\d{2}:\d{2}$/).length).toBeGreaterThan(0));
  });
});

describe('Attendance calendar + corrections', () => {
  it('shows my month with late minutes and sends a correction to the approvals inbox', async () => {
    const { client, db, approvals } = mockApi();
    window.history.replaceState(null, '', `/time/attendance?month=${LAST_MONTH}`);
    const { user } = renderScreen(<AttendanceCalendarPage />, { client, locale: 'en' });
    const me = db.employees[0]!;
    const grid = await screen.findByRole('table', { name: /^Attendance calendar: / });
    const lateDay = Array.from({ length: 28 }, (_, i) => `${LAST_MONTH}-${String(i + 1).padStart(2, '0')}`)
      .map((date) => computeDay(db, me, date))
      .find((day) => day.late_minutes > 0);
    if (lateDay) expect(within(grid).getAllByText(`Late ${lateDay.late_minutes} min`).length).toBeGreaterThan(0);
    expect(screen.getByRole('heading', { name: 'Month totals' })).toBeInTheDocument();

    const absent = Array.from({ length: 28 }, (_, i) => `${LAST_MONTH}-${String(i + 1).padStart(2, '0')}`).find(
      (date) => ['PRESENT', 'ABSENT'].includes(computeDay(db, me, date).status),
    )!;
    const buttons = within(grid).getAllByRole('button', { name: /^Request a correction for / });
    expect(buttons.length).toBeGreaterThan(0);
    await user.click(buttons[0]!);
    const dialog = await screen.findByRole('dialog', { name: 'Request an attendance correction' });
    expect(within(dialog).getByLabelText(/^Work day/)).toHaveValue(absent);
    const checkIn = within(dialog).getByLabelText(/^Real check-in time/);
    await user.clear(checkIn);
    await user.type(checkIn, '07:58');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText('This field is required.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'The device was down');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('The correction request was sent for approval.')).toBeInTheDocument();
    const list = await screen.findByRole('table', { name: 'Correction requests' });
    expect(await within(list).findByText('Waiting for approval')).toBeInTheDocument();
    expect(within(list).getByText('The device was down')).toBeInTheDocument();
    const correction = db.corrections[0]!;
    expect(correction).toMatchObject({ employee_id: me.id, work_date: absent, reason: 'The device was down' });
    expect(saudiTimeOf(correction.check_in_at!)).toBe('07:58');
    const approval = approvals.requests.find((r) => r.id === correction.approval_request_id)!;
    expect(approval.request_type_code).toBe('attendance_correction');
  });

  it('refuses a second pending correction for the same day with a clear message', async () => {
    const { client, db } = mockApi();
    db.corrections.push({
      id: '83000000-0000-4000-8000-00000000aaaa',
      employee_id: db.employees[0]!.id,
      work_date: `${LAST_MONTH}-10`,
      check_in_at: null,
      check_out_at: `${LAST_MONTH}-10T14:00:00Z`,
      reason: 'x',
      status: 'PENDING',
      approval_request_id: null,
      requested_by_membership_id: MOCK_ME,
      decided_at: null,
      created_at: '2026-12-01T07:00:00Z',
    });
    window.history.replaceState(null, '', `/time/attendance?month=${LAST_MONTH}`);
    const { user } = renderScreen(<AttendanceCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: /^Attendance calendar: / });
    const grid = screen.getByRole('table', { name: /^Attendance calendar: / });
    await user.click(within(grid).getAllByRole('button', { name: /^Request a correction for / })[0]!);
    const dialog = await screen.findByRole('dialog', { name: 'Request an attendance correction' });
    const workDay = within(dialog).getByLabelText(/^Work day/);
    await user.clear(workDay);
    await user.type(workDay, `${LAST_MONTH}-10`);
    await user.type(within(dialog).getByLabelText(/^Real check-out time/), '17:00');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'again');
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText('A correction for this day is already waiting for approval.')).toBeInTheDocument();
  });

  it('says his punch-correction policy before sending; a day past its window and a full month are refused at the day (T-0237)', async () => {
    const { client, db } = mockApi();
    const policy = addPolicy(db.policies, 'PUNCH_CORRECTION', { name: 'Field staff', punch_correction: { monthly_requests: 1, submit_within_days: null } });
    db.corrections.push({
      id: '83000000-0000-4000-8000-00000000bbbb',
      employee_id: db.employees[0]!.id,
      work_date: `${LAST_MONTH}-10`,
      check_in_at: null,
      check_out_at: `${LAST_MONTH}-10T14:00:00Z`,
      reason: 'x',
      status: 'PENDING',
      approval_request_id: null,
      requested_by_membership_id: MOCK_ME,
      decided_at: null,
      created_at: '2026-12-01T07:00:00Z',
    });
    window.history.replaceState(null, '', `/time/attendance?month=${LAST_MONTH}`);
    const { user } = renderScreen(<AttendanceCalendarPage />, { client, locale: 'en' });
    const grid = await screen.findByRole('table', { name: /^Attendance calendar: / });
    const ask = async () => {
      await user.click(within(grid).getAllByRole('button', { name: /^Request a correction for / })[0]!);
      const dialog = await screen.findByRole('dialog', { name: 'Request an attendance correction' });
      expect(await within(dialog).findByText('Punch-correction policy: Field staff')).toBeInTheDocument();
      const workDay = within(dialog).getByLabelText(/^Work day/);
      await user.clear(workDay);
      await user.type(workDay, `${LAST_MONTH}-12`);
      await user.type(within(dialog).getByLabelText(/^Real check-out time/), '17:00');
      await user.type(within(dialog).getByLabelText(/^Reason/), 'forgot');
      await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
      return { dialog, workDay };
    };
    // The month already has its one request: the server refuses.
    const full = await ask();
    expect(within(full.dialog).getByText('Most requests for days of one month, waiting and approved: 1.')).toBeInTheDocument();
    expect(await within(full.dialog).findByText('Corrections for days of this month have reached the cap of the punch-correction policy.')).toBeInTheDocument();
    expect(full.workDay).toHaveAttribute('aria-invalid', 'true');
    await user.click(within(full.dialog).getByRole('button', { name: 'Cancel' }));
    // Only on the day itself: said before sending, and nothing is sent.
    policy.punch_correction = { monthly_requests: null, submit_within_days: 0 };
    const late = await ask();
    expect(within(late.dialog).getByText('A request is sent on the work day itself only.')).toBeInTheDocument();
    expect(await within(late.dialog).findByText('The deadline to correct this day has passed under the punch-correction policy.')).toBeInTheDocument();
    expect(db.corrections).toHaveLength(1);
  });

  it('shows HR another employee from the query and says when the user is not linked', async () => {
    const { client, db } = mockApi([http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: null }))]);
    const other = db.employees[2]!;
    window.history.replaceState(null, '', '/time/attendance');
    const first = renderScreen(<AttendanceCalendarPage />, { client, locale: 'en' });
    expect(await screen.findByText('Your user is not linked to an employee')).toBeInTheDocument();
    first.unmount();
    window.history.replaceState(null, '', `/time/attendance?employee=${other.id}&month=${LAST_MONTH}`);
    renderScreen(<AttendanceCalendarPage />, { client, locale: 'en' });
    expect(await screen.findByText(other.full_name_en, { selector: 'p' })).toBeInTheDocument();
    expect(await screen.findByRole('table', { name: /^Attendance calendar: / })).toBeInTheDocument();
  });

  it('shows the correction in the inbox and on the request detail', async () => {
    const { client, db, approvals } = mockApi();
    const me = db.employees[0]!;
    // A colleague asked; I am the approver (direct manager) in the mock.
    const response = await client.POST('/v1/time/corrections', {
      body: { employee_id: db.employees[3]!.id, work_date: `${LAST_MONTH}-12`, check_in_at: `${LAST_MONTH}-12T08:01:00+03:00`, reason: 'Forgot' },
    });
    const correction = response.data!;
    const approval = approvals.requests.find((r) => r.id === correction.approval_request_id)!;
    approval.requester_membership_id = '55555555-5555-4555-8555-555555555555';
    approval.assignee_membership_id = MOCK_ME;
    const inbox = renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Requests waiting for my decision' });
    expect(await within(table).findByText(/^Attendance correction for /)).toBeInTheDocument();
    inbox.unmount();

    renderScreen(withSession(<RequestDetailPage id={approval.id} />), { client, locale: 'en' });
    const section = await screen.findByRole('region', { name: 'Attendance correction details' });
    expect(await within(section).findByText('Forgot')).toBeInTheDocument();
    expect(within(section).getByText('08:01')).toBeInTheDocument();
    expect(within(section).getByText(`${db.employees[3]!.full_name_en} · ${db.employees[3]!.employee_code}`)).toBeInTheDocument();
    expect(within(section).getByRole('link', { name: "Open the employee's attendance for this month" })).toHaveAttribute(
      'href',
      `/time/attendance?employee=${db.employees[3]!.id}&month=${LAST_MONTH}`,
    );
    expect(me).toBeDefined();
  });
});
