import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addMockSettlement, createEosDb, createEosHandlers } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { TIME_PATHS } from '@/modules/time/paths';
import { renderScreen } from '@/test/fakeApi';
import { EosRoutePage } from '../EosRoutePage';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';

const P = PERMISSION;
const ENTITY = 'e1000000-0000-4000-8000-000000000001';
const sheet = { legal_entity_id: ENTITY, run_id: 'a7000000-0000-4000-8000-000000000003', month: '2026-03', pay_group_id: null, from: '2026-03-01', to: '2026-03-31' };

beforeEach(() => window.history.replaceState(null, '', '/'));

/** A settlement as the server sends it when attendance still holds something about him. */
function show(patch: Partial<Settlement>, { permissions = [P.eosRead] as string[], locale = 'en' as 'ar' | 'en' } = {}) {
  const people = createPeopleDb({ count: 4 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const settlement = addMockSettlement(db, { employee_id: people.employees[0]!.id, termination_type: 'CONTRACT_END', last_working_day: '2026-03-31' });
  Object.assign(settlement, { status: 'CONFIRMED' });
  window.history.replaceState(null, '', `/eos/settlements/${settlement.id}`);
  const handlers = [...createPeopleHandlers(people), ...createEosHandlers(db)];
  const client = createMockApiClient([
    http.get('*/v1/eos/settlements/:id/document', async () => {
      const whole = (await eosApi.document(createMockApiClient(handlers), settlement.id)).data!;
      return HttpResponse.json({ ...whole, settlement: { ...whole.settlement, ...patch } });
    }),
    ...handlers,
  ]);
  return renderScreen(<EosRoutePage />, { client, permissions: grantedPermissions([P.employeeRead, ...permissions]), locale });
}

describe('what attendance still holds about a leaver (#1127)', () => {
  it('the open differences say both directions apart, the days without an amount, and that nothing pays them by itself', async () => {
    show({ warnings: ['ATTENDANCE_DIFFERENCES_OPEN'], attendance_differences: { count: 4, to_pay: 12_345, to_take: -6_700, without_amount: 1 } });
    expect(await screen.findByText('In favour of the employee:')).toHaveTextContent('123.45');
    expect(screen.getByText('Against the employee:')).toHaveTextContent('67.00');
    expect(screen.getByText('Against the employee:')).not.toHaveTextContent('-');
    expect(screen.getByText('Days without an amount, so in none of the amounts here: 1.')).toBeInTheDocument();
    expect(screen.getByText('What no later payroll run of this employee takes is not paid or deducted by itself: HR settles it by hand.')).toBeInTheDocument();
  });

  it('the state of now is said of a paid and of a cancelled settlement too, with the overtime that waits in hours', async () => {
    const patch = { warnings: ['ATTENDANCE_DIFFERENCES_OPEN', 'PAID_WITHOUT_SHEET'], unconfirmed_sheets: [sheet], attendance_differences: { count: 1, to_pay: 12_345, to_take: 0, without_amount: 0, overtime_waiting_minutes: 90 } };
    const first = show({ ...patch, status: 'CANCELLED' });
    expect(await screen.findByText(/Overtime of these days that waits for a decision, in none of the amounts here: 1.*30/)).toBeInTheDocument();
    expect(screen.queryByText(/If overtime of these days waits/)).toBeNull();
    expect(screen.getByText(/the sheet is still open/)).toBeInTheDocument();
    first.unmount();
    show({ ...patch, attendance_differences: { ...patch.attendance_differences, overtime_waiting_minutes: 0 } });
    expect(await screen.findByText('In favour of the employee:')).toBeInTheDocument();
    expect(screen.queryByText(/vertime of these days/)).toBeNull();
  });

  it('salaries with another unpaid leave than is right now: both directions, what to do, and the way there for who may read runs (T-0294)', async () => {
    const patch: Partial<Settlement> = { warnings: ['LATE_UNPAID_LEAVE'], late_unpaid_leave: { count: 5, to_pay: 20_000, to_take: -50_000, without_amount: 1, without_effect: 2 } };
    const first = show(patch, { permissions: [P.eosRead, P.payrollRunRead] });
    expect(await screen.findByText('In favour of the employee:')).toHaveTextContent('200.00');
    expect(screen.getByText('Against the employee:')).toHaveTextContent('500.00');
    expect(screen.getByText('Salaries whose amount is not known, to check by hand: 1. They are in none of the amounts here.')).toBeInTheDocument();
    expect(screen.getByText('Salaries without a difference, because the correction changes no amount: 2.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Show these salaries' }).getAttribute('href')).toMatch(/^\/payroll\/late-unpaid-leave\?employee=/);
    first.unmount();
    show(patch);
    expect(await screen.findByText(/^Check the payslip: correct it to settle the difference/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Show these salaries' })).toBeNull();
  });

  it('only salaries whose correction changes no amount: nothing is said to be settled (q1161-1)', async () => {
    show({ warnings: ['LATE_UNPAID_LEAVE'], late_unpaid_leave: { count: 1, to_pay: 0, to_take: 0, without_amount: 0, without_effect: 1 } });
    expect(await screen.findByText(/^Correct the payslip so that it gives these days their right name/)).toBeInTheDocument();
    expect(screen.queryByText(/to settle the difference/)).toBeNull();
    expect(screen.queryByText(/the employee:$/)).toBeNull();
  });

  describe('trips no run pays (q1150-1 to q1150-3)', () => {
    const trips = [
      { trip_id: 't1', first_day: '2026-03-02', last_day: '2026-03-04', amount: 60_000 },
      { trip_id: 't2', first_day: '2026-03-20', last_day: '2026-03-20', amount: 30_000 },
    ];
    const patch = (by_hand = 0): Partial<Settlement> => ({ warnings: ['BUSINESS_TRIPS_UNPAID'], unpaid_trips: { count: 2, amount: 90_000, by_hand, trips } });

    it('each by its days and amount; a draft takes them as an addition, or its amount is corrected', async () => {
      const draft = show({ ...patch(), status: 'DRAFT' });
      expect(await screen.findByText(/^Trips: 2\. Together:/)).toHaveTextContent('900.00');
      const [first, second] = within(screen.getByText(/^Trips: 2/).parentElement!).getAllByRole('listitem');
      expect(first).toHaveTextContent(/02 Mar 2026 to .*04 Mar 2026: 600\.00/);
      expect(second).toHaveTextContent(/20 Mar 2026: 300\.00/);
      expect(screen.getByText(/^To pay them, add them under "Additions and deductions" on this page/)).toBeInTheDocument();
      expect(screen.queryByText(/^Typed by hand in this settlement/)).toBeNull();
      draft.unmount();
      show({ ...patch(50_000), status: 'DRAFT' });
      expect(await screen.findByText('Typed by hand in this settlement for business trips:')).toHaveTextContent('500.00');
      expect(screen.getByText(/^What was typed by hand is not their sum/)).toBeInTheDocument();
    });

    it('while it waits for approval it can still become a draft; confirmed, HR settles the rest outside and the note stays', async () => {
      const waiting = show({ ...patch(), status: 'PENDING_APPROVAL' });
      expect(await screen.findByText(/^Additions cannot change while the settlement waits for approval/)).toBeInTheDocument();
      expect(screen.queryByText(/outside it/)).toBeNull();
      waiting.unmount();
      show(patch());
      expect(await screen.findByText(/HR settles the difference with the employee outside it\. This note stays afterwards too/)).toBeInTheDocument();
    });

    it('a cancelled one pays nothing, so its additions are not counted', async () => {
      show({ ...patch(50_000), status: 'CANCELLED', warnings: ['BUSINESS_TRIPS_UNPAID', 'BUSINESS_TRIP_BY_HAND'] });
      expect(await screen.findByText(/^This settlement is cancelled and pays nothing/)).toBeInTheDocument();
      expect(screen.queryByText(/^Typed by hand in this settlement/)).toBeNull();
      expect(screen.queryByText(/nothing is paid twice/)).toBeNull();
    });

    it('more by hand than his unpaid trips is said without any trip to name', async () => {
      show({ warnings: ['BUSINESS_TRIP_BY_HAND'], unpaid_trips: null });
      expect(await screen.findByText(/the addition is more than the trips that are not paid yet.*Check that nothing is paid twice/)).toBeInTheDocument();
    });
  });

  it('tickets no run pays are said like the trips, each by its year; a trip without an amount leads to the trips', async () => {
    show({ status: 'DRAFT', warnings: ['FLIGHT_TICKETS_UNPAID', 'BUSINESS_TRIPS_NO_AMOUNT'], unpaid_tickets: { count: 1, amount: 240_000, by_hand: 0, tickets: [{ ticket_request_id: 'k1', year: 2026, amount: 240_000 }] } }, { permissions: [P.eosRead, P.tripManage] });
    expect(await screen.findByText(/^Ticket requests: 1\. Together:/)).toHaveTextContent('2,400.00');
    expect(screen.getByText(/^Flight tickets of 2026/)).toHaveTextContent('2,400.00');
    expect(screen.getByText(/has an approved business trip without an amount, so nobody pays it/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open the trips of the employees' })).toHaveAttribute('href', '/trips/manage');
  });

  it('overtime paid by hand is said although the two sums are 0 (q1127-4)', async () => {
    show({ warnings: ['ATTENDANCE_DIFFERENCES_OPEN'], attendance_differences: { count: 2, to_pay: 0, to_take: 0, by_hand_to_pay: 25_000, by_hand_to_take: -4_000, without_amount: 0 } });
    expect(await screen.findByText('Overtime paid by hand, in favour of the employee:')).toHaveTextContent('250.00');
    expect(screen.getByText('Overtime paid by hand above what is right, against the employee:')).toHaveTextContent(/: 40\.00/);
    expect(screen.queryByText('In favour of the employee:')).toBeNull();
  });

  it('once it is paid nobody looks any more: the page does not say that they are still open (B1 of #1139)', async () => {
    const payment = { id: 'p1', paid_on: '2026-04-05', method: 'BANK_TRANSFER', reference: 'TRF-1', amount: 1, note: null, recorded_at: '2026-04-05T08:00:00Z', recorded_by: null } as unknown as Settlement['payment'];
    show({ payment, warnings: ['ATTENDANCE_DIFFERENCES_OPEN'], attendance_differences: null });
    expect(await screen.findByText(/^When this settlement was last calculated.*They may have been settled since/)).toBeInTheDocument();
    expect(screen.queryByText(/^Attendance differences of this employee are in no payroll run/)).toBeNull();
    expect(screen.queryByText(/HR settles it by hand/)).toBeNull();
  });

  it('days that have no amount at all are said, and that overtime may still wait (q1139-3)', async () => {
    show({ warnings: ['ATTENDANCE_DIFFERENCES_OPEN'], attendance_differences: { count: 2, to_pay: 0, to_take: 0, without_amount: 0 } });
    expect(await screen.findByText('Days that changed: 2. They have no amount now.')).toBeInTheDocument();
    expect(screen.getByText('If overtime of these days waits for a decision, it is in none of the amounts here.')).toBeInTheDocument();
  });

  it('names the sheets that are still open; only that of a legal entity has a page, for who reads attendance', async () => {
    const patch = { warnings: ['PAID_WITHOUT_SHEET'], unconfirmed_sheets: [sheet, { ...sheet, month: '2026-02', pay_group_id: 'b1' }] };
    const first = show(patch);
    expect(await screen.findByText(/A payroll run with this employee was sent before/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /Open the sheet/ })).toBeNull();
    first.unmount();
    show(patch, { permissions: [P.eosRead, P.timeAttendanceRead] });
    expect(await screen.findByRole('link', { name: 'Open the sheet March 2026' })).toHaveAttribute('href', TIME_PATHS.sheet(ENTITY, '2026-03'));
    expect(screen.getAllByRole('link', { name: /Open the sheet/ })).toHaveLength(1);
    expect(screen.getByText(/sheet of a pay group/)).toBeInTheDocument();
  });

  it('stands there in Arabic too', async () => {
    show({ warnings: ['ATTENDANCE_DIFFERENCES_OPEN'], attendance_differences: { count: 1, to_pay: 100, to_take: 0, without_amount: 0 } }, { locale: 'ar' });
    expect(await screen.findByText('لصالح الموظف:')).toBeInTheDocument();
    expect(screen.queryByText('على الموظف:')).toBeNull();
  });
});
