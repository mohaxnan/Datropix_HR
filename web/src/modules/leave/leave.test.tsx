import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, maskLeave } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { InboxPage } from '@/modules/approvals/InboxPage';
import { NewRequestPage } from '@/modules/approvals/NewRequestPage';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { SessionProvider } from '@/modules/auth/session';
import { renderScreen } from '@/test/fakeApi';
import { LeaveAdminPage } from './LeaveAdminPage';
import { LeaveBalancesPage } from './LeaveBalancesPage';
import { MyLeavePage } from './MyLeavePage';
import { DAY_COUNT_DELAY_MS } from './RequestLeaveDialog';
import { TeamCalendarPage } from './TeamCalendarPage';
import { BalanceCards } from './leaveUi';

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

function mockApi(extra: RequestHandler[] = [], options: Parameters<typeof createLeaveDb>[0] = {}) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, ...options });
  const client = createMockApiClient([
    ...extra,
    SESSION,
    ...createPeopleHandlers(people),
    ...createApprovalsHandlers(approvals),
    ...createLeaveHandlers(db),
  ]);
  return { client, db, approvals, people };
}

function withSession(ui: ReactNode) {
  return <SessionProvider>{ui}</SessionProvider>;
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('My leave', () => {
  it('shows my balances and requests in Arabic', async () => {
    const { client } = mockApi();
    renderScreen(<MyLeavePage />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'إجازاتي' })).toBeInTheDocument();
    const balances = await screen.findByRole('list');
    expect(within(balances).getByRole('heading', { name: 'إجازة سنوية' })).toBeInTheDocument();
    expect(within(balances).getByRole('heading', { name: 'إجازة مرضية' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'طلبات الإجازة' });
    expect(within(table).getByText('معتمدة')).toBeInTheDocument();
    expect(within(table).getByRole('link', { name: /^عرض مسار الموافقة: إجازة سنوية من / })).toBeInTheDocument();
  });

  it('requests leave with the working-day count, in Gregorian or Hijri', async () => {
    const { client, db, approvals } = mockApi();
    const { user } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = await screen.findByRole('dialog', { name: 'Request leave' });

    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText('Check the marked fields before saving.')).toBeInTheDocument();
    await waitFor(() => expect(within(dialog).getByLabelText(/^Leave type/)).toHaveFocus());

    await user.selectOptions(within(dialog).getByLabelText(/^Leave type/), 'ANNUAL');
    await user.type(within(dialog).getByLabelText(/^From/), '2027-03-07');
    await user.type(within(dialog).getByLabelText(/^To/), '2027-03-13');
    // Sun 7 → Sat 13 March 2027: 5 working days (Fri + Sat weekend), 7 calendar days.
    expect(await within(dialog).findByText('Days counted from your balance: 5', {}, { timeout: DAY_COUNT_DELAY_MS + 2000 })).toBeInTheDocument();
    expect(within(dialog).getByText('Working days: 5 · Calendar days: 7')).toBeInTheDocument();

    // Hijri: the typed dates are converted, and the same days are counted.
    await user.click(within(dialog).getByRole('radio', { name: 'Hijri (Umm al-Qura)' }));
    expect((within(dialog).getByLabelText(/^From/) as HTMLInputElement).value).toMatch(/^1448-09-/);

    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await screen.findByText('Your leave request was sent for approval.')).toBeInTheDocument();
    const created = db.requests.at(-1)!;
    expect(created).toMatchObject({ leave_type_code: 'ANNUAL', start_date: '2027-03-07', end_date: '2027-03-13', days: 5, status: 'PENDING' });
    // …and it runs through the approvals engine as a "leave" request with its facts.
    expect(approvals.requests.find((r) => r.id === created.approval_request_id)).toMatchObject({
      request_type_code: 'leave',
      entity_ref: created.id,
      facts: { leave_type_code: 'ANNUAL', days: 5 },
    });
  });

  describe('the balance for the request dates (T-0252 S2/S3, u666-6)', () => {
    // Hired 1 Dec 2026: by Thu 7 Jan 2027 about 2.12 days of annual leave are earned; Sun 3 → Thu 7 counts 5.
    async function askFiveDays(availability?: 'ACCRUED' | 'FULL_YEAR', extra: RequestHandler[] = []) {
      const api = mockApi(extra, { withRequests: false });
      api.db.employees.find((e) => e.id === api.db.me)!.hire_date = '2026-12-01';
      api.db.annualAvailability = availability;
      const { user } = renderScreen(<MyLeavePage />, { client: api.client, locale: 'en' });
      await user.click(await screen.findByRole('button', { name: 'Request leave' }));
      const dialog = await screen.findByRole('dialog', { name: 'Request leave' });
      await user.selectOptions(within(dialog).getByLabelText(/^Leave type/), 'ANNUAL');
      // Before the dates: the balance earned to date, under the type.
      expect(within(dialog).getByText(/days available from leave earned to date$/)).toBeInTheDocument();
      await user.type(within(dialog).getByLabelText(/^From/), '2027-01-03');
      await user.type(within(dialog).getByLabelText(/^To/), '2027-01-07');
      expect(await within(dialog).findByText('Days counted from your balance: 5', {}, { timeout: DAY_COUNT_DELAY_MS + 2000 })).toBeInTheDocument();
      return { ...api, user, dialog };
    }

    it('ACCRUED: shows the day count\'s figure earned by the last day and warns against it; the server refuses', async () => {
      const { db, user, dialog } = await askFiveDays();
      expect(within(dialog).getByText(/^Available for this request: 2\.12 days, earned by its last day \(.+\), pending requests taken off\.$/)).toBeInTheDocument();
      expect(within(dialog).getByText(/^That is more than your balance earned by the last day of the request, so the request will not be accepted/)).toBeInTheDocument();
      // u675-8: one balance figure at a time: the one for today steps back once the one for the dates shows.
      expect(within(dialog).queryByText(/days available from leave earned to date$/)).toBeNull();
      // The old hedge about the company's rule is gone: the figure is the one the server checks.
      expect(within(dialog).queryByText(/unless/)).toBeNull();
      const before = db.requests.length;
      await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
      expect(await within(dialog).findByText('The available balance is not enough.')).toBeInTheDocument();
      expect(db.requests).toHaveLength(before);
    });

    it('FULL_YEAR: shows the whole year\'s figure, no warning, and the server accepts', async () => {
      const { db, user, dialog } = await askFiveDays('FULL_YEAR');
      expect(within(dialog).getByText(/^Available for this request: 21 days, the whole balance year of its last day \(.+\), pending requests taken off\.$/)).toBeInTheDocument();
      expect(within(dialog).queryByText(/^That is more than/)).toBeNull();
      await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
      expect(await screen.findByText('Your leave request was sent for approval.')).toBeInTheDocument();
      expect(db.requests.at(-1)).toMatchObject({ leave_type_code: 'ANNUAL', start_date: '2027-01-03', end_date: '2027-01-07', days: 5 });
    });

    it('says the balance could not be read when the day count gives none (u666-5), and warns about nothing', async () => {
      const bare = http.get('*/v1/leave/day-count', () =>
        HttpResponse.json({ leave_type_code: 'ANNUAL', day_count: 'WORKING', days: 5, working_days: 5, calendar_days: 5, paper_required: false }),
      );
      const { dialog } = await askFiveDays(undefined, [bare]);
      expect(within(dialog).getByText('The balance for these dates could not be read; it will be checked when the request is sent.')).toBeInTheDocument();
      expect(within(dialog).queryByText(/^Available for this request/)).toBeNull();
      expect(within(dialog).queryByText(/^That is more than/)).toBeNull();
    });
  });

  it('shows the server rule on the field (overlap)', async () => {
    const { client, db } = mockApi();
    const mine = db.requests.find((r) => r.employee_id === db.me)!;
    const { user } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Request leave' }));
    const dialog = await screen.findByRole('dialog', { name: 'Request leave' });
    await user.selectOptions(within(dialog).getByLabelText(/^Leave type/), 'EXAM');
    await user.type(within(dialog).getByLabelText(/^From/), mine.start_date);
    await user.type(within(dialog).getByLabelText(/^To/), mine.end_date);
    await user.click(within(dialog).getByRole('button', { name: 'Send request' }));
    expect(await within(dialog).findByText('Overlaps another leave request.')).toBeInTheDocument();
  });

  it('explains when my user is not linked to an employee', async () => {
    const { client } = mockApi([], { me: null });
    renderScreen(<MyLeavePage />, { client, locale: 'en' });
    expect(await screen.findByText('Your account is not linked to an employee record')).toBeInTheDocument();
  });

  it('shows the error state with a retry', async () => {
    const { client } = mockApi([http.get('*/v1/leave/me', () => HttpResponse.error())]);
    renderScreen(<MyLeavePage />, { client, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });
});

describe('HR leave balances', () => {
  it('a manager without the people list sees his own team (T-0141, UAT L7)', async () => {
    const { client, db } = mockApi();
    renderScreen(<LeaveBalancesPage />, { client, locale: 'en', permissions: grantedPermissions([PERMISSION.leaveRead]) });
    expect(await screen.findByText('Your team only: the employees who report to you.')).toBeInTheDocument();
    const table = screen.getByRole('table', { name: 'Employee balances' });
    const member = db.employees.find((employee) => employee.manager_id === db.employees[0]!.id && employee.status === 'ACTIVE')!;
    expect(within(table).getByRole('row', { name: new RegExp(member.full_name_en) })).toBeInTheDocument();
    expect(within(table).queryByRole('row', { name: new RegExp(db.employees[0]!.full_name_en) })).not.toBeInTheDocument();
  });

  it('lists balances, adjusts one and requests on behalf', async () => {
    const counts: URL[] = [];
    const { client, db } = mockApi([
      http.get('*/v1/leave/day-count', ({ request }) => {
        counts.push(new URL(request.url));
      }),
    ]);
    const { user } = renderScreen(<LeaveBalancesPage />, {
      client,
      locale: 'en',
      permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.leaveManage, PERMISSION.leaveSubmitOnBehalf, PERMISSION.leaveRead]),
    });
    const table = await screen.findByRole('table', { name: 'Employee balances' });
    const first = db.employees[0]!;
    const row = within(table).getByRole('row', { name: new RegExp(first.full_name_en) });
    await waitFor(() => expect(within(row).queryByText('Loading…')).not.toBeInTheDocument());

    await user.click(within(row).getByRole('button', { name: `Details: ${first.full_name_en}` }));
    const drawer = await screen.findByRole('dialog', { name: first.full_name_en });
    await user.click(within(drawer).getByRole('button', { name: 'Adjust balance' }));
    const adjust = await screen.findByRole('dialog', { name: `Adjust balance of ${first.full_name_en}` });
    await user.type(within(adjust).getByLabelText(/^Days/), '2.5');
    await user.click(within(adjust).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The balance adjustment was saved.')).toBeInTheDocument();
    expect(db.adjustments).toEqual([{ employee_id: first.id, leave_type_code: 'ANNUAL', days_x100: 250 }]);

    const drawerAgain = await screen.findByRole('dialog', { name: first.full_name_en });
    await user.click(within(drawerAgain).getByRole('button', { name: 'Request leave for them' }));
    const form = within(await screen.findByRole('dialog', { name: `Request leave for ${first.full_name_en}` }));
    // Whose balance it is, and no balance at all for a type that has none (walk 7, fault 6).
    await user.selectOptions(form.getByLabelText(/^Leave type/), 'ANNUAL');
    await user.type(form.getByLabelText(/^From/), '2027-03-07');
    await user.type(form.getByLabelText(/^To/), '2027-03-08');
    const wait = { timeout: DAY_COUNT_DELAY_MS + 2000 };
    expect(await form.findByText(`Days counted from the balance of ${first.full_name_en}: 2`, {}, wait)).toBeInTheDocument();
    // His balance for these dates, asked for him by id (T-0252, u666-6).
    expect(form.getByText(/^Available for this request: .+, earned by its last day/)).toBeInTheDocument();
    expect(counts.some((url) => url.searchParams.get('employee_id') === first.id)).toBe(true);
    await user.selectOptions(form.getByLabelText(/^Leave type/), 'UNPAID');
    expect(await form.findByText('Days counted: 2', {}, wait)).toBeInTheDocument();
  });

  it('lists every request with the employee name', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveBalancesPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'All requests' }));
    const table = await screen.findByRole('table', { name: 'All requests' });
    const pending = db.requests.find((r) => r.status === 'PENDING')!;
    const name = db.employees.find((e) => e.id === pending.employee_id)!.full_name_en;
    expect(await within(table).findByText(name)).toBeInTheDocument();
  });
});

describe('Team calendar', () => {
  it('shows who is off this month with approved and pending leave', async () => {
    const { client, db } = mockApi();
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 1, name: 'Team calendar' })).toBeInTheDocument();
    const list = await screen.findByRole('table', { name: 'Leave this month' });
    const pending = db.requests.find((r) => r.status === 'PENDING')!;
    const name = db.employees.find((e) => e.id === pending.employee_id)!.full_name_en;
    expect(await within(list).findByRole('rowheader', { name })).toBeInTheDocument();
    expect(within(list).getAllByText('Approved').length).toBeGreaterThan(0);
    expect(within(list).getByText('Waiting for approval')).toBeInTheDocument();
  });

  it('moves between months and shows the empty state', async () => {
    const { client } = mockApi([], { withRequests: false });
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect(await screen.findByText('Nobody is off')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Next month' }));
    expect(screen.getByRole('button', { name: 'This month' })).toBeInTheDocument();
  });
});

describe('Leave types and holidays', () => {
  it('shows the law parameters and saves a new type version', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Labour law types' });
    expect(within(table).getByText('21 days a year, then 30 days after 5 years')).toBeInTheDocument();
    expect(within(table).getByText('30 days at 100% pay · 60 days at 75% pay · 30 days at 0% pay')).toBeInTheDocument();
    await user.click(within(table).getByRole('button', { name: 'New version: Annual leave' }));
    const dialog = await screen.findByRole('dialog', { name: 'New version of Annual leave' });
    const from = within(dialog).getByLabelText(/^In force from/);
    await user.clear(from);
    await user.type(from, '2027-01-01');
    const days = within(dialog).getByLabelText(/^Days per year \*/);
    await user.clear(days);
    await user.type(days, '25');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/^A new version of Annual leave was saved/)).toBeInTheDocument();
    expect(db.types.at(-1)).toMatchObject({ code: 'ANNUAL', effective_from: '2027-01-01', annual_days: 25 });
  });

  it('adds and deletes a public holiday', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client });
    await user.click(await screen.findByRole('button', { name: 'العطل الرسمية' }));
    await user.selectOptions(await screen.findByLabelText('السنة'), '2027');
    const table = await screen.findByRole('table', { name: 'العطل الرسمية 2027' });
    expect(within(table).getByText('اليوم الوطني')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'إضافة عطلة' }));
    const dialog = await screen.findByRole('dialog', { name: 'إضافة عطلة رسمية' });
    await user.type(within(dialog).getByLabelText(/^من/), '2027-03-10');
    await user.type(within(dialog).getByLabelText(/^الاسم بالعربية/), 'عيد الفطر');
    await user.type(within(dialog).getByLabelText(/^الاسم بالإنجليزية/), 'Eid al-Fitr');
    await user.type(within(dialog).getByLabelText(/^الرمز/), 'eid_al_fitr');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('أُضيفت العطلة عيد الفطر.')).toBeInTheDocument();
    expect(db.holidays.some((h) => h.code === 'EID_AL_FITR' && h.holiday_date === '2027-03-10')).toBe(true);

    const after = await screen.findByRole('table', { name: 'العطل الرسمية 2027' });
    await user.click(within(after).getByRole('button', { name: /^حذف: اليوم الوطني/ }));
    const confirm = await screen.findByRole('dialog', { name: 'حذف العطلة' });
    await user.click(within(confirm).getByRole('button', { name: 'حذف' }));
    expect(await screen.findByText('حُذفت العطلة اليوم الوطني.')).toBeInTheDocument();
    expect(db.holidays.some((h) => h.holiday_date === '2027-09-23')).toBe(false);
  });
});

describe('Leave in the approvals screens', () => {
  it('shows the leave type and days in the inbox and the leave details on the request', async () => {
    const { client, db } = mockApi();
    const pending = db.requests.find((r) => r.status === 'PENDING')!;
    renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Requests waiting for my decision' });
    expect(await within(table).findByText(`Annual leave · ${pending.days} days`)).toBeInTheDocument();
    expect(within(table).getByRole('link', { name: 'Leave request' })).toBeInTheDocument();
  });

  it('shows the leave behind an approvals request', async () => {
    const { client, db } = mockApi();
    const pending = db.requests.find((r) => r.status === 'PENDING')!;
    renderScreen(withSession(<RequestDetailPage id={pending.approval_request_id!} />), { client, locale: 'en' });
    const section = await screen.findByRole('region', { name: 'Leave details' });
    expect(await within(section).findByText(`${pending.days} days`)).toBeInTheDocument();
    expect(within(section).getByText('Annual leave')).toBeInTheDocument();
    const name = db.employees.find((e) => e.id === pending.employee_id)!.full_name_en;
    expect(await within(section).findByText(name)).toBeInTheDocument();
  });

  it('sends the leave type from the request picker to the leave screen, not a generic form', async () => {
    const { client } = mockApi();
    renderScreen(withSession(<NewRequestPage />), { client, locale: 'en' });
    // T-0147: leave needs dates, a day count and a balance check — its own screen.
    // Listed under its category and, when used before, under «recently used» — both go to the leave screen.
    const links = await screen.findAllByRole('link', { name: /^Leave request/ });
    for (const link of links) expect(link).toHaveAttribute('href', '/leave/mine');
  });
});

describe('a balance with days not counted (T-0141, UAT L12)', () => {
  it('shows the lost days as a line and why, so the card adds up', async () => {
    const { client } = mockApi();
    renderScreen(
      <BalanceCards
        typeName={() => 'Annual leave'}
        items={[
          {
            leave_type_code: 'ANNUAL',
            balance_rule: 'ACCRUAL',
            entitled_x100: 19_513,
            adjustment_x100: 1_000,
            used_x100: 200,
            pending_x100: 0,
            forfeited_x100: 17_513,
            available_x100: 2_800,
            not_counted: { days_x100: 17_513, reason: 'CARRY_OVER_CAP', carry_over_max_days: 30 },
          },
        ]}
      />,
      { client, locale: 'en' },
    );
    expect(await screen.findByText('Not counted')).toBeInTheDocument();
    expect(screen.getByText('-175.13')).toBeInTheDocument();
    expect(screen.getByText(/above the carry-over limit \(30 days\)/)).toBeInTheDocument();
  });
});

describe('the sick leave year (T-0228)', () => {
  const sick = { leave_type_code: 'SICK', balance_rule: 'SICK_TIERS', entitled_x100: 12_000, adjustment_x100: 0, used_x100: 300, pending_x100: 0, forfeited_x100: 0, available_x100: 11_700, not_counted: null } as const;

  it('says its first and last day, and what happens when none is running', async () => {
    const { client } = mockApi();
    const year = { first_day: '2026-03-10', last_day: '2027-03-09' };
    const first = renderScreen(<BalanceCards typeName={() => 'Sick leave'} items={[{ ...sick, sick_year: year }]} />, { client, locale: 'en' });
    expect(await screen.findByText(/^Sick leave year: .*10 Mar 2026 to .*9 Mar 2027\. It began with the first sick day\.$/)).toBeInTheDocument();
    first.unmount();
    renderScreen(<BalanceCards typeName={() => 'Sick leave'} items={[sick]} />, { client, locale: 'en' });
    expect(await screen.findByText(/^No sick leave year is running today/)).toBeInTheDocument();
  });
});

describe('a private leave outside its circle (T-0247)', () => {
  /** The approved sick leave of employee 1, as a manager without `leave.paper.open` gets it. */
  function masked() {
    const api = mockApi();
    const request = api.db.requests.find((r) => r.employee_id === api.db.employees[1]!.id)!;
    maskLeave(api.db, request.id);
    return { ...api, request };
  }

  it.each([
    ['ar', 'إجازة', 'rtl'],
    ['en', 'Leave', 'ltr'],
  ] as const)('the team calendar reads it as the plain word (%s)', async (locale, word, dir) => {
    const { client, db, request } = masked();
    const { container } = renderScreen(<TeamCalendarPage />, { client, locale });
    const list = await screen.findByRole('table', { name: locale === 'ar' ? 'إجازات هذا الشهر' : 'Leave this month' });
    const name = db.employees.find((e) => e.id === request.employee_id)!;
    const row = (await within(list).findByRole('rowheader', { name: locale === 'ar' ? name.full_name_ar : name.full_name_en })).closest('tr')!;
    expect(within(row).getByText(word)).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', dir);
    expect(container.textContent).not.toMatch(/private/i);
  });

  it('the inbox line and the request details say "Leave", in English and Arabic', async () => {
    const { client, db } = mockApi();
    const pending = db.requests.find((r) => r.status === 'PENDING')!;
    maskLeave(db, pending.id);
    const inbox = renderScreen(withSession(<InboxPage />), { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Requests waiting for my decision' });
    expect(await within(table).findByText(`Leave · ${pending.days} days`)).toBeInTheDocument();
    expect(inbox.container.textContent).not.toMatch(/private/i);
    inbox.unmount();

    const detail = renderScreen(withSession(<RequestDetailPage id={pending.approval_request_id!} />), { client, locale: 'ar' });
    const section = await screen.findByRole('region', { name: 'تفاصيل الإجازة' });
    expect(await within(section).findByText('إجازة')).toBeInTheDocument();
    expect(detail.container.textContent).not.toMatch(/private/i);
  });

  it('the employee herself keeps the real type on her own page', async () => {
    const { client, db } = mockApi();
    db.me = db.employees[1]!.id;
    const { container } = renderScreen(<MyLeavePage />, { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Leave requests' });
    expect(await within(table).findByText('Sick leave')).toBeInTheDocument();
    expect(container.textContent).not.toMatch(/private/i);
  });
});
