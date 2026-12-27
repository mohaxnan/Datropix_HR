import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createBalanceYearDb, createBalanceYearHandlers } from '@/mocks/leaveBalanceYearHandlers';
import { createEntitlementDb, createEntitlementHandlers } from '@/mocks/leaveEntitlementHandlers';
import { createLeaveDb, createLeaveHandlers, seed } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeBalanceYearPanel } from './EmployeeBalanceYearPanel';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import { EmployeeLeaveTab } from './EmployeeLeaveTab';
import type { LeaveBalance } from './leaveTypes';
import { BalanceCards } from './leaveUi';

vi.setConfig({ testTimeout: 30_000 });

const TODAY = '2027-05-10';
const HIRE = '2024-09-15';

function mockApi({ settings = false }: { settings?: boolean } = {}) {
  const people = createPeopleDb({ count: 4 });
  people.employees[1]!.hire_date = HIRE;
  const leave = createLeaveDb({ employees: people.employees, withRequests: false, today: TODAY });
  const client = createMockApiClient([
    ...createLeaveHandlers(leave),
    ...createEntitlementHandlers(createEntitlementDb({ employees: people.employees })),
    ...createBalanceYearHandlers(createBalanceYearDb({ employees: people.employees, today: TODAY })),
    ...(settings ? createSettingsHandlers() : []),
  ]);
  return { client, leave, employees: people.employees };
}

function fileOf(api: ReturnType<typeof mockApi>, index: number): EntitlementEmployee {
  const person = api.employees[index]!;
  return { id: person.id, name: person.full_name_en, hireDate: person.hire_date, endDate: null, active: true, self: false };
}

/** The card of one leave type. */
async function card(name: string): Promise<HTMLElement> {
  const heading = await screen.findByRole('heading', { name });
  return heading.closest('li') as HTMLElement;
}

/** The figure next to a label in a card, as a number of days ("−3" → -3): the number itself, without the word a screen reader gets for its sign. */
function figure(within_: HTMLElement, label: RegExp | string): number {
  const term = within(within_).getByText(label, { selector: 'dt' });
  const text = (term.nextElementSibling?.querySelector('bdi')?.textContent ?? '').replace('\u2212', '-').replace('+', '');
  return Number(text);
}

const BREAKDOWN = {
  year_start: '2026-09-15',
  year_last_day: '2027-09-14',
  opening_x100: 3_400,
  earned_x100: 1_368,
  taken_x100: 300,
  booked_x100: 400,
  booked_next_year_x100: 200,
  projected_year_end_x100: 4_300,
  projected_lapse_x100: 1_300,
};

const ANNUAL: LeaveBalance = {
  leave_type_code: 'ANNUAL',
  balance_rule: 'ACCRUAL',
  entitled_x100: 0,
  adjustment_x100: 0,
  used_x100: 0,
  pending_x100: 200,
  forfeited_x100: 0,
  not_counted: null,
  available_x100: 3_868,
  breakdown: BREAKDOWN,
};

const SICK: LeaveBalance = {
  leave_type_code: 'SICK',
  balance_rule: 'SICK_TIERS',
  entitled_x100: 12_000,
  adjustment_x100: 0,
  used_x100: 3_500,
  pending_x100: 0,
  forfeited_x100: 0,
  not_counted: null,
  available_x100: 8_500,
  tiers_left: [
    { days: 30, pay_bp: 10000, left_x100: 0 },
    { days: 60, pay_bp: 7500, left_x100: 5_500 },
    { days: 30, pay_bp: 0, left_x100: 3_000 },
  ],
};

const typeName = (code: string) => (code === 'ANNUAL' ? 'Annual leave' : 'Sick leave');

describe('the annual balance breakdown (T-0252 S4)', () => {
  it('lists the year, the five figures that make up the available balance, the next-year part, year end and lapse', async () => {
    const { client } = mockApi();
    renderScreen(<BalanceCards typeName={typeName} items={[ANNUAL]} />, { client, locale: 'en' });
    const annual = await card('Annual leave');
    expect(within(annual).getByText(/^Balance year: .*15 Sept? 2026 to .*14 Sept? 2027\. Figures are in days\.$/)).toBeInTheDocument();
    expect(figure(annual, /^Balance at the year start \(.*15 Sept? 2026\)$/)).toBe(34);
    expect(figure(annual, 'Earned since the year start')).toBe(13.68);
    expect(figure(annual, 'Taken this year (with leave under way)')).toBe(-3);
    expect(figure(annual, 'Booked for approved leave ahead')).toBe(-4);
    expect(figure(annual, 'Waiting for approval')).toBe(-2);
    expect(figure(annual, 'Available now')).toBe(38.68);
    expect(within(annual).getByText(/^Of the booked days, 2 days fall in the next balance year \(from .*15 Sept? 2027\)\.$/)).toBeInTheDocument();
    expect(figure(annual, /^Expected at the year end/)).toBe(43);
    expect(within(annual).getByText(/^13 days may lapse at the year end under the company's year-end rule, unless used in leave that starts on or before .*14 Sept? 2027\.$/)).toBeInTheDocument();
    // u683-5: the figure is named once, by the total row.
    expect(within(annual).queryByText('Available balance today')).toBeNull();
    // The old entitled / adjustment lines give way to the breakdown.
    expect(within(annual).queryByText('Earned to date')).toBeNull();
  });

  it('says nothing about lapsing when the rule would take nothing, nor a next-year part when there is none', async () => {
    const { client } = mockApi();
    const quiet = { ...ANNUAL, breakdown: { ...BREAKDOWN, projected_lapse_x100: 0, booked_next_year_x100: 0 } };
    renderScreen(<BalanceCards typeName={typeName} items={[quiet]} />, { client, locale: 'en' });
    const annual = await card('Annual leave');
    expect(within(annual).queryByText(/may lapse/)).toBeNull();
    expect(within(annual).queryByText(/next balance year/)).toBeNull();
  });

  it('reads in Arabic', async () => {
    const { client } = mockApi();
    renderScreen(<BalanceCards typeName={() => 'إجازة سنوية'} items={[ANNUAL]} />, { client });
    const annual = await card('إجازة سنوية');
    expect(within(annual).getByText('المكتسب منذ بداية السنة')).toBeInTheDocument();
    expect(within(annual).getByText('محجوز لإجازات معتمدة قادمة')).toBeInTheDocument();
    expect(within(annual).getByText(/^قد تسقط 13 يومًا في نهاية السنة حسب حكم نهاية السنة في المنشأة، إلا إذا استُخدمت في إجازة تبدأ في .+ أو قبله\.$/)).toBeInTheDocument();
    expect(within(annual).getByText(/^سنة الرصيد: من .+ إلى .+\. الأرقام بالأيام\.$/)).toBeInTheDocument();
    expect(within(annual).getByText('المأخوذ هذه السنة (مع الإجازة الجارية)')).toBeInTheDocument();
  });

  it('says each sign in a word for a screen reader and hides the mark itself (u683-3)', async () => {
    const { client } = mockApi();
    renderScreen(<BalanceCards typeName={() => 'إجازة سنوية'} items={[ANNUAL]} />, { client });
    const annual = await card('إجازة سنوية');
    const cell = (label: string | RegExp) => within(annual).getByText(label, { selector: 'dt' }).nextElementSibling as HTMLElement;
    const earned = cell('المكتسب منذ بداية السنة');
    expect(within(earned).getByText('يُضاف')).toHaveClass('sr-only');
    expect(within(earned).getByText('+')).toHaveAttribute('aria-hidden', 'true');
    const taken = cell('المأخوذ هذه السنة (مع الإجازة الجارية)');
    expect(within(taken).getByText('يُطرح')).toHaveClass('sr-only');
    expect(within(taken).getByText('\u2212')).toHaveAttribute('aria-hidden', 'true');
    // The opening balance and the total carry no sign, so no word either.
    expect(cell(/^الرصيد في بداية السنة/)).toHaveTextContent(/^34$/);
    expect(cell('المتاح الآن')).toHaveTextContent(/^38\.68$/);
  });

  it('keeps the old lines for a balance without a breakdown (other readers of the card)', async () => {
    const { client } = mockApi();
    renderScreen(<BalanceCards typeName={typeName} items={[{ ...ANNUAL, breakdown: null }]} />, { client, locale: 'en' });
    const annual = await card('Annual leave');
    expect(within(annual).getByText('Earned to date')).toBeInTheDocument();
    expect(within(annual).queryByText('Available now')).toBeNull();
  });
});

describe('the sick pay tiers left (T-0252 S4)', () => {
  it('lists each tier with its pay and what is left of it, in tier order', async () => {
    const { client } = mockApi();
    renderScreen(<BalanceCards typeName={typeName} items={[SICK]} />, { client, locale: 'en' });
    const sick = await card('Sick leave');
    expect(within(sick).getByText('Left in each pay tier (after approved and pending days)')).toBeInTheDocument();
    const terms = within(sick).getAllByText(/^(Full pay|75% of pay|Unpaid)$/, { selector: 'dt' });
    expect(terms.map((term) => `${term.textContent} ${term.nextElementSibling?.textContent}`)).toEqual([
      'Full pay 0 of 30 days',
      '75% of pay 55 of 60 days',
      'Unpaid 30 of 30 days',
    ]);
  });
});

describe('the employee file balances (T-0252 S4)', () => {
  it('shows annual and sick cards whose figures add up, on a file with an opening balance, a taken, a pending and a future leave', async () => {
    const api = mockApi();
    const person = api.employees[1]!;
    api.leave.adjustments.push({ employee_id: person.id, leave_type_code: 'ANNUAL', days_x100: 500 });
    seed(api.leave, person.id, 'ANNUAL', '2026-11-01', '2026-11-03', 'APPROVED');
    seed(api.leave, person.id, 'ANNUAL', '2027-06-01', '2027-06-02', 'PENDING');
    seed(api.leave, person.id, 'ANNUAL', '2027-07-04', '2027-07-05', 'APPROVED');
    seed(api.leave, person.id, 'ANNUAL', '2027-10-03', '2027-10-04', 'APPROVED');
    renderScreen(<EmployeeLeaveTab employee={fileOf(api, 1)} />, { client: api.client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Leave balances' })).toBeInTheDocument();
    const annual = await card('Annual leave');
    const parts = [
      figure(annual, /^Balance at the year start/),
      figure(annual, 'Earned since the year start'),
      figure(annual, 'Taken this year (with leave under way)'),
      figure(annual, 'Booked for approved leave ahead'),
      figure(annual, 'Waiting for approval'),
    ];
    expect(parts[2]).toBeLessThan(0);
    expect(parts[3]).toBeLessThan(0);
    expect(parts[4]).toBeLessThan(0);
    const sum = parts.reduce((total, part) => total + part, 0);
    expect(sum).toBeCloseTo(figure(annual, 'Available now'), 2);
    expect(within(annual).getByText(/fall in the next balance year/)).toBeInTheDocument();
    const sick = await card('Sick leave');
    expect(within(sick).getByText('Left in each pay tier (after approved and pending days)')).toBeInTheDocument();
    expect(screen.getByText(/Every other leave type has its own limits/)).toBeInTheDocument();
  });

  it('says in one line that the reader may not see the balances (403); the other parts stay', async () => {
    const api = mockApi();
    const denied = createMockApiClient([
      http.get('*/v1/leave/employees/:id/balances', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'FORBIDDEN', request_id: null, details: [] } }, { status: 403 }),
      ),
      ...createLeaveHandlers(api.leave),
      ...createEntitlementHandlers(createEntitlementDb({ employees: api.employees })),
      ...createBalanceYearHandlers(createBalanceYearDb({ employees: api.employees, today: TODAY })),
    ]);
    renderScreen(<EmployeeLeaveTab employee={fileOf(api, 1)} />, { client: denied });
    expect(await screen.findByText('ليست لديك صلاحية الاطلاع على أرصدة إجازات هذا الموظف.')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('heading', { name: 'سنة رصيد الإجازة' })).toBeInTheDocument());
  });
});

describe('the leave year names the year-end rule (u675-3)', () => {
  it('names the company rule from the settings and links to it', async () => {
    const api = mockApi({ settings: true });
    renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, {
      client: api.client,
      locale: 'en',
      permissions: grantedPermissions([PERMISSION.leaveRead, PERMISSION.settingsRead]),
    });
    expect(await screen.findByText(/^The next year starts on .+; the year-end rule then applies to the balance: Carry up to 30 days\.$/)).toBeInTheDocument();
    // u683-6: a reader who may not change it is not told "change".
    expect(screen.getByRole('link', { name: 'The year-end rule in settings' })).toHaveAttribute(
      'href',
      '/admin/settings/leave?focus=leave.annual_year_end',
    );
    expect(screen.queryByRole('link', { name: 'Change the year-end rule in settings' })).toBeNull();
  });

  it('who holds the right that changes the leave settings reads the rule and is offered to change it (u683-6)', async () => {
    const api = mockApi({ settings: true });
    renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, {
      client: api.client,
      locale: 'en',
      permissions: grantedPermissions([PERMISSION.leaveRead, PERMISSION.leaveManage]),
    });
    expect(await screen.findByText(/the year-end rule then applies to the balance: Carry up to 30 days\.$/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Change the year-end rule in settings' })).toHaveAttribute(
      'href',
      '/admin/settings/leave?focus=leave.annual_year_end',
    );
  });

  it('stays general, with no link, for a reader who may not read the settings', async () => {
    const api = mockApi({ settings: true });
    renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, {
      client: api.client,
      permissions: grantedPermissions([PERMISSION.leaveRead]),
    });
    expect(await screen.findByText(/حكم نهاية السنة المحدد في إعدادات المنشأة\.$/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /حكم نهاية السنة في الإعدادات/ })).toBeNull();
  });
});
