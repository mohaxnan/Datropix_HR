import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addMockSettlement, createEosDb, createEosHandlers } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { salaryMonth } from '@/mocks/settlementSalaryMock';
import { type MockSheet, giveMockSheet, mockLeaverDay } from '@/mocks/settlementSheetMock';
import { renderScreen } from '@/test/fakeApi';
import { EosRoutePage } from '../EosRoutePage';
import { EosSettlementsPage } from '../EosSettlementsPage';
import type { Settlement } from '../eosTypes';
import type { SalaryMonth } from '../salary/salaryModel';
import { SHEET_STATES, type SettlementAttendance, type SheetState, overtimeWays } from './attendanceModel';
import { SheetsPage } from './SheetsPage';

vi.setConfig({ testTimeout: 20_000 });
const P = PERMISSION;
const HR = [P.employeeRead, P.eosRead, P.eosManage];
const REVIEWER = [P.employeeRead, P.timeSheetConfirm];
const SHEET = '*/v1/eos/settlements/:id/attendance-sheet';

/** Employee 0 leaves; 1 manages settlements; 2 reviews attendance. */
function world(sheet: Partial<MockSheet> = {}) {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const id = (n: number) => people.employees[n]!.id;
  const name = (n: number) => people.employees[n]!.full_name_en;
  const settlement = addMockSettlement(db, { employee_id: id(0), termination_type: 'CONTRACT_END', last_working_day: '2026-03-31' });
  const given = giveMockSheet(db, settlement, {
    days: [mockLeaverDay('2026-03-30', { late_minutes: 25 }), mockLeaverDay('2026-03-31', { day_status: 'ABSENT', check_in: null, check_out: null, items: [{ type: 'ABSENCE', state: 'OPEN' }] })],
    reviewers: [id(2)],
    ...sheet,
  });
  const extra: RequestHandler[] = [];
  const show = (as: number, permissions: readonly string[], page = `/eos/settlements/${settlement.id}/attendance`, locale: 'ar' | 'en' = 'en') => {
    db.me = id(as);
    window.history.replaceState(null, '', page);
    const client = createMockApiClient([...extra, http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.me, requestable_types: [] })), ...createPeopleHandlers(people), ...createEosHandlers(db)]);
    return renderScreen(page === '/eos/settlements' ? <EosSettlementsPage /> : page === '/eos/settlement-sheets' ? <SheetsPage /> : <EosRoutePage />, { client, permissions: grantedPermissions(permissions as string[]), locale });
  };
  /** As if the one who manages settlements had asked. */
  const asked = () => given.requests.unshift({ id: 'd7000000-0000-4000-8000-0000000000aa', state: 'PENDING', asked_at: '2026-04-01T08:00:00Z', asked_by: { id: id(1), employee_code: 'E1', full_name_ar: people.employees[1]!.full_name_ar, full_name_en: name(1) }, by_system: false, decided_at: null, decided_by: null, handed_to: null, reason: null, day_count: null, last_day: null });
  return { db, people, settlement, given, extra, id, name, show, asked };
}
type User = ReturnType<typeof renderScreen>['user'];
const press = (user: User, name: string) => user.click(screen.getByRole('button', { name }));
const inDialog = async (user: User, name: string) => user.click(within(await screen.findByRole('dialog')).getByRole('button', { name }));

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the attendance of the last days before a settlement (T-0290 W9)', () => {
  it('shows each day; who manages settlements asks, and does not decide what he asked for', async () => {
    const w = world();
    const { user } = w.show(1, HR);
    const table = await screen.findByRole('table', { name: 'Last days: 2' });
    expect(within(table).getByRole('row', { name: /Tue/ })).toHaveTextContent('Absence without leave (not decided)');
    expect(within(table).getByRole('row', { name: /Mon/ })).toHaveTextContent('25 min');
    expect(screen.getByRole('link', { name: 'Back to the settlement' })).toHaveAttribute('href', `/eos/settlements/${w.settlement.id}`);
    await press(user, 'Ask for an attendance review');
    await inDialog(user, 'Ask for the review');
    expect(await screen.findByText('The attendance review was asked for.')).toBeInTheDocument();
    expect(screen.getByText('Attendance waiting for review')).toBeInTheDocument();
    expect(screen.getByText('You asked for this review, so somebody else decides it.')).toBeInTheDocument();
    expect(screen.getByText(w.name(2))).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Confirm the days|Go on without|Hand to somebody|Ask for/ })).toBeNull();
  });

  it('the reviewer confirms without reading the settlement, and is told that no day is confirmed for pay', async () => {
    const w = world();
    w.asked();
    const { user } = w.show(2, REVIEWER);
    await screen.findByRole('table');
    expect(screen.queryByRole('link', { name: 'Back to the settlement' })).toBeNull();
    await press(user, 'Confirm the days');
    expect(await screen.findByRole('dialog')).toHaveTextContent('This confirms no day for a payroll run and changes no attendance.');
    await inDialog(user, 'Confirm');
    expect(await screen.findByText(/^The days were confirmed for this settlement\. While it is a draft, recalculate it/)).toBeInTheDocument();
    expect(screen.getByText(/Days confirmed: 2/)).toBeInTheDocument();
    expect(w.given.requests[0]).toMatchObject({ state: 'CONFIRMED', day_count: 2 });
  });

  it('days that changed meanwhile are not confirmed: they are shown as they are now', async () => {
    const w = world();
    w.asked();
    const { user } = w.show(2, REVIEWER);
    await screen.findByRole('table', { name: 'Last days: 2' });
    w.given.days.push(mockLeaverDay('2026-03-29'));
    await press(user, 'Confirm the days');
    await inDialog(user, 'Confirm');
    expect(await screen.findByText(/Not done: the attendance changed after you opened the page/)).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'Last days: 3' })).toBeInTheDocument();
    expect(w.given.requests[0]!.state).toBe('PENDING');
  });

  it('going on without the days needs a reason; a lost answer is looked up and never sent twice', async () => {
    const w = world();
    w.asked();
    let sent = 0;
    const { user } = (() => {
      w.extra.push(
        http.post(`${SHEET}/dismiss`, async ({ request }) => {
          sent += 1;
          Object.assign(w.given.requests[0]!, { state: 'DISMISSED', decided_at: '2026-04-02T08:00:00Z', reason: ((await request.json()) as { reason: string }).reason });
          return HttpResponse.error();
        }),
      );
      return w.show(2, REVIEWER);
    })();
    await screen.findByRole('table');
    await press(user, 'Go on without these days');
    await inDialog(user, 'Go on without them');
    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByText('This field is required.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Reason/), 'ab');
    await inDialog(user, 'Go on without them');
    expect(within(dialog).getByText('Write 3 to 500 characters.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Reason/), 'sence is a leave');
    await inDialog(user, 'Go on without them');
    expect(await screen.findByText(/^The settlement goes on without these days\./)).toBeInTheDocument();
    expect(screen.getByText('Reason: absence is a leave')).toBeInTheDocument();
    expect(sent).toBe(1);
  });

  it('a lost answer of a step that did not arrive says so, and it can be sent again', async () => {
    const w = world();
    let lost = true;
    w.extra.push(http.post(SHEET, () => (lost ? ((lost = false), HttpResponse.error()) : undefined)));
    const { user } = w.show(1, HR);
    await screen.findByRole('table');
    await press(user, 'Ask for an attendance review');
    await inDialog(user, 'Ask for the review');
    expect(await screen.findByText(/when we checked, the step was not done/)).toBeInTheDocument();
    await inDialog(user, 'Ask for the review');
    expect(await screen.findByText('The attendance review was asked for.')).toBeInTheDocument();
    expect(w.given.requests).toHaveLength(1);
  });

  it('with nobody to review it, it is handed to one person: not the leaver, not who asked', async () => {
    const w = world({ reviewers: [] });
    w.asked();
    const { user } = w.show(1, HR);
    expect(await screen.findByText(/Only the employee himself or whoever asked for it could review these days/)).toBeInTheDocument();
    await press(user, 'Hand to somebody');
    const dialog = await screen.findByRole('dialog');
    const choice = await within(dialog).findByRole('combobox', { name: /To whom/ });
    await waitFor(() => expect(choice).toBeEnabled());
    expect(await within(dialog).findByRole('option', { name: new RegExp(w.name(3)) })).toBeInTheDocument();
    expect(screen.queryByRole('option', { name: new RegExp(w.name(0)) })).toBeNull();
    expect(screen.queryByRole('option', { name: new RegExp(w.name(1)) })).toBeNull();
    await user.selectOptions(choice, w.id(3));
    await inDialog(user, 'Hand over');
    expect(await screen.findByText('The review was handed over.')).toBeInTheDocument();
    expect(screen.getByText(`Handed to ${w.name(3)}`)).toBeInTheDocument();
  });

  it('before the last day is over nothing is decided, and why', async () => {
    const w = world();
    w.settlement.last_working_day = '2099-01-31';
    w.asked();
    w.show(2, REVIEWER);
    expect(await screen.findByText(/The days can be confirmed or left out once the last working day/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Confirm the days' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Go on without these days' })).toBeDisabled();
  });

  it('the settlement says what is missing, and why it is not sent, with the way there', async () => {
    const w = world();
    w.db.needsSheet = true;
    const { user } = w.show(1, HR, `/eos/settlements/${w.settlement.id}`);
    expect(await screen.findByText('The attendance of the last days of this employee is not reviewed yet.')).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: 'Send for approval' }));
    await inDialog(user, 'Yes, send for approval');
    const alert = await screen.findByText(/your company sends none before the attendance of the last days is confirmed or left out/);
    expect(within(alert.closest<HTMLElement>('[role=alert]')!).getByRole('link', { name: 'Open the attendance review' })).toHaveAttribute('href', `/eos/settlements/${w.settlement.id}/attendance`);
    expect(w.settlement.status).toBe('DRAFT');
  });

  it('another change of the draft keeps the card and says again that a day changed; not read, it claims nothing (q1120-7)', async () => {
    const w = world();
    w.asked();
    Object.assign(w.given.requests[0]!, { state: 'CONFIRMED', decided_at: '2026-04-02T08:00:00Z', day_count: 2, last_day: '2026-03-31', days_key: 'other days' });
    let broken = false;
    w.extra.push(http.get('*/v1/eos/settlements/:id', () => (broken ? HttpResponse.error() : undefined)));
    const { user } = w.show(1, HR, `/eos/settlements/${w.settlement.id}`);
    const card = () => screen.findByRole('region', { name: 'Attendance review' });
    const changed = (await card()).textContent;
    const recalculate = async () => {
      await press(user, 'Recalculate');
      await inDialog(user, 'Recalculate');
      await screen.findByText("Recalculated with today's data.");
    };
    await recalculate();
    await waitFor(async () => expect((await card()).textContent).toBe(changed));
    broken = true;
    await recalculate();
    expect(await screen.findByText(/couldn't be read again after the last change/)).toBeInTheDocument();
    expect(await card()).toHaveTextContent("this page can't show whether a day changed");
  });

  it('a settlement without days to review says nothing of it; the list shows and filters the state', async () => {
    const w = world({ days: [] });
    const { unmount } = w.show(1, HR, `/eos/settlements/${w.settlement.id}`);
    await screen.findByRole('article');
    expect(screen.queryByRole('heading', { name: 'Attendance review' })).toBeNull();
    unmount();
    w.asked();
    const queries: string[] = [];
    w.extra.push(http.get('*/v1/eos/settlements', ({ request }) => void queries.push(new URL(request.url).searchParams.get('attendance_sheet') ?? '')));
    const { user } = w.show(1, HR, '/eos/settlements');
    expect(await screen.findByRole('row', { name: new RegExp(w.name(0)) })).toHaveTextContent('Attendance waiting for review');
    await press(user, 'Filters');
    await user.selectOptions(within(await screen.findByRole('dialog')).getByLabelText('Attendance review'), 'CONFIRMED');
    await inDialog(user, 'Apply');
    expect(await screen.findByText('No settlements match these filters')).toBeInTheDocument();
    expect(queries.at(-1)).toBe('CONFIRMED');
  });

  it('changed after the review: asking again is advised only where it can be asked for (q1120-1)', async () => {
    const w = world();
    w.asked();
    Object.assign(w.given.requests[0]!, { state: 'CONFIRMED', decided_at: '2026-04-02T08:00:00Z', day_count: 2, last_day: '2026-03-31', days_key: 'other days' });
    for (const [status, page, permissions, may] of [['DRAFT', '', HR, true], ['PENDING_APPROVAL', '', HR, false], ['DRAFT', '/attendance', HR, true], ['DRAFT', '/attendance', REVIEWER, false]] as const) {
      w.settlement.status = status;
      w.db.rights = { read: permissions === HR, manage: permissions === HR };
      const shown = w.show(permissions === HR ? 1 : 2, permissions, `/eos/settlements/${w.settlement.id}${page}`);
      const text = await screen.findByText(/The last days or their attendance changed after the review\./);
      expect(/Ask for the review again\./.test(text.textContent)).toBe(may);
      shown.unmount();
    }
  });

  it('no day yet while the last working day is not over (q1120-2); who may neither read nor review is refused', async () => {
    const w = world({ days: [] });
    w.settlement.last_working_day = '2099-01-31';
    const first = w.show(1, HR);
    expect(await screen.findByText('The last working day is not over yet. Days appear here as they pass.')).toBeInTheDocument();
    first.unmount();
    w.db.rights = { read: false, manage: false };
    w.show(3, REVIEWER);
    expect(await screen.findByRole('heading', { name: /permission|access|not allowed/i })).toBeInTheDocument();
  });

  it('not known whether a step was done: closing the window reads the page again (q1120-3)', async () => {
    const w = world();
    let down = false;
    w.extra.push(
      http.get(SHEET, () => (down ? HttpResponse.error() : undefined)),
      http.post(SHEET, () => {
        down = true;
        w.asked();
        return HttpResponse.error();
      }),
    );
    const { user } = w.show(1, HR);
    await screen.findByRole('table');
    await press(user, 'Ask for an attendance review');
    await inDialog(user, 'Ask for the review');
    expect(await screen.findByText(/we don't know whether the step was done/)).toBeInTheDocument();
    down = false;
    await user.keyboard('{Escape}');
    expect(await screen.findByText('Attendance waiting for review')).toBeInTheDocument();
  });

  it('with overtime it goes on without the days only after the tick; what it is without stays on the settlement (T-0326)', async () => {
    const w = world();
    w.given.days[0] = mockLeaverDay('2026-03-30', { late_minutes: 25, overtime_approved_minutes: 60, overtime_waiting_minutes: 30 });
    w.asked();
    const bodies: unknown[] = [];
    w.extra.push(http.post(`${SHEET}/dismiss`, async ({ request }) => void bodies.push(await request.clone().json())));
    const { user, unmount } = w.show(2, REVIEWER);
    await screen.findByRole('table');
    await press(user, 'Go on without these days');
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('These days have overtime. Approved: 1 hour. Not answered: 30 minutes.');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Settled by agreement');
    await inDialog(user, 'Go on without them');
    expect(within(dialog).getByText('Tick this to go on without these days.')).toBeInTheDocument();
    expect(bodies).toEqual([]);
    await user.click(within(dialog).getByRole('checkbox', { name: 'I know that the settlement does not count this overtime' }));
    await inDialog(user, 'Go on without them');
    expect(await screen.findByText(/^The settlement goes on without these days\./)).toBeInTheDocument();
    expect(bodies).toEqual([{ days_key: expect.any(String), reason: 'Settled by agreement', leave_overtime_unpaid: true }]);
    const out = within(screen.getByRole('region', { name: 'What the settlement is without' }));
    expect(out.getByText(/^Days left out: 2\./)).toBeInTheDocument();
    expect(out.getByText('Days of absence: 1')).toBeInTheDocument();
    expect(out.getByText('Approved overtime: 1 hour')).toBeInTheDocument();
    unmount();
    w.show(1, HR, `/eos/settlements/${w.settlement.id}`);
    const card = within(await screen.findByRole('region', { name: 'Attendance review' }));
    expect(card.getByText('Reason: Settled by agreement')).toBeInTheDocument();
    expect(card.getByText('Overtime recorded for him that this settlement does not count: 1 hour 30 minutes.')).toBeInTheDocument();
    expect(await card.findByText(/^To have it counted while the settlement is a draft: ask for the review again/)).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent(/as an addition/);
  });

  /** A settlement whose sheet was dismissed with overtime in its days. */
  const withoutOvertime = async () => {
    const w = world();
    w.given.days[0] = mockLeaverDay('2026-03-30', { overtime_approved_minutes: 60, overtime_waiting_minutes: 30 });
    w.asked();
    const { user, unmount } = w.show(2, REVIEWER);
    await screen.findByRole('table');
    await press(user, 'Go on without these days');
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Reason/), 'Agreed');
    await user.click(dialog.getByRole('checkbox'));
    await inDialog(user, 'Go on without them');
    await screen.findByText(/^The settlement goes on without these days\./);
    unmount();
    return w;
  };
  const NOT_COUNTED = /^Overtime recorded for him that this settlement does not count/;

  it('a day changed after that: nobody is told to enter the overtime before the review is decided', async () => {
    const w = await withoutOvertime();
    w.given.days[1] = mockLeaverDay('2026-03-31', { late_minutes: 5 });
    w.show(1, HR, `/eos/settlements/${w.settlement.id}`);
    const card = within(await screen.findByRole('region', { name: 'Attendance review' }));
    expect(card.getByText(NOT_COUNTED)).toBeInTheDocument();
    expect(await card.findByText(/^Confirming the days can still bring it into the amounts\. Decide the review first/)).toBeInTheDocument();
    expect(card.queryByText(/open payroll run/)).toBeNull();
  });

  it('a cancelled settlement says nothing about payroll runs or the receipt', async () => {
    const w = await withoutOvertime();
    w.settlement.status = 'CANCELLED';
    w.show(1, HR, `/eos/settlements/${w.settlement.id}`);
    const card = within(await screen.findByRole('region', { name: 'Attendance review' }));
    expect(card.getByText(NOT_COUNTED).parentElement).not.toHaveTextContent(/payroll run|receipt/);
  });

  it('what can still be done follows where the settlement and its sheet stand', () => {
    const sheet = (state: SheetState, changed = false) => ({ state, changed, left_out: null, overtime_unpaid_minutes: 90 });
    const ways = (status: Settlement['status'], state: SheetState, { changed = false, source = 'CONFIRMED_SHEET' as SettlementAttendance['attendance_source'] | null, attendance = 'LEFT_OUT' as SalaryMonth['attendance'], days = [mockLeaverDay('2026-03-31')] } = {}) =>
      overtimeWays({ status, attendance_sheet: sheet(state, changed), salary_months: [salaryMonth('2026-03', { attendance, overtime_unpaid_minutes: 90 })] }, source && { state, days_over: true, days, attendance_source: source });
    expect(ways('DRAFT', 'PENDING')).toEqual(['undecided']);
    expect(ways('DRAFT', 'NOT_ASKED')).toEqual(['undecided']);
    expect(ways('DRAFT', 'CONFIRMED', { changed: true })).toEqual(['undecided']);
    expect(ways('DRAFT', 'DISMISSED')).toEqual(['bySheet', 'after']);
    // A confirmed sheet has the days by now, and may have refused the overtime: asking again promises nothing.
    expect(ways('DRAFT', 'DISMISSED', { days: [] })).toEqual(['after']);
    expect(ways('DRAFT', 'CONFIRMED')).toEqual(['after']);
    expect(ways('DRAFT', 'CONFIRMED', { attendance: 'NOT_REVIEWED' })).toEqual(['monthly', 'after']);
    // Confirming brings no overtime in, whatever became of the sheet.
    for (const state of SHEET_STATES) expect(ways('DRAFT', state, { source: 'LIVE' })).toEqual(['byHand', 'after']);
    // Not read: no way is promised.
    expect(ways('DRAFT', 'DISMISSED', { source: null })).toEqual(['after']);
    expect(ways('PENDING_APPROVAL', 'DISMISSED')).toEqual(['pending', 'after']);
    expect(ways('CONFIRMED', 'DISMISSED')).toEqual(['closed']);
    expect(ways('CANCELLED', 'DISMISSED')).toEqual([]);
  });

  it.each([
    ['CONFIRMED_SHEET', /overtime nobody answered counts as accepted\.$/, /If you confirm the days instead, it counts\./],
    ['LIVE', /Confirming accepts no overtime: only overtime entered by hand in the payroll run of the month counts\.$/, /also when the days are confirmed: only overtime entered by hand/],
    ['NONE', /so confirming changes no amount\.$/, /The settlement does not count it, also when the days are confirmed\./],
  ] as const)('before he decides he reads what confirming does to the overtime: %s', async (source, confirming, leaving) => {
    const w = world({ source });
    w.given.days[0] = mockLeaverDay('2026-03-30', { overtime_waiting_minutes: 30 });
    w.asked();
    const { user } = w.show(2, REVIEWER);
    await screen.findByRole('table');
    await press(user, 'Confirm the days');
    expect(within(await screen.findByRole('dialog')).getByText(confirming)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await press(user, 'Go on without these days');
    expect(within(await screen.findByRole('dialog')).getByText(leaving)).toBeInTheDocument();
  });

  it('a pay group paid by the records: the settlement says to enter the overtime in the open run, not to ask again', async () => {
    const w = await withoutOvertime();
    w.given.source = 'LIVE';
    w.show(1, HR, `/eos/settlements/${w.settlement.id}`);
    const card = within(await screen.findByRole('region', { name: 'Attendance review' }));
    expect(await card.findByText(/^His pay group is paid by the attendance records, .* enter it in his open payroll run of that month/)).toBeInTheDocument();
    expect(card.queryByText(/ask for the review again/)).toBeNull();
  });

  it('left out, and a monthly sheet or a locked run has the days by now: what asking again does is said at the button and in the dialog', async () => {
    const w = await withoutOvertime();
    w.given.days.length = 0;
    const { user } = w.show(1, HR);
    const SAID = /they count as they stand there, and the settlement can no longer go on without them\.$/;
    expect(await screen.findByText(SAID)).toBeInTheDocument();
    await press(user, 'Ask for the review again');
    expect(within(await screen.findByRole('dialog')).getByText(SAID)).toBeInTheDocument();
    await inDialog(user, 'Ask for the review');
    expect(await screen.findByText('The attendance review was asked for.')).toBeInTheDocument();
    expect(screen.queryByText(SAID)).toBeNull();
  });

  it('pay that does not depend on attendance: no days are left for another reason, and nothing is said of a sheet or a run', async () => {
    const w = await withoutOvertime();
    w.given.days.length = 0;
    w.given.source = 'NONE';
    w.show(1, HR);
    expect(await screen.findByRole('button', { name: 'Ask for the review again' })).toBeInTheDocument();
    expect(screen.queryByText(/in a confirmed monthly sheet or a locked payroll run by now/)).toBeNull();
  });

  it('a dismissal from before it meant to go on without the days is shown as a rejection', async () => {
    const w = world();
    w.asked();
    Object.assign(w.given.requests[0]!, { state: 'DISMISSED', decided_at: '2026-04-02T08:00:00Z', reason: 'The days are wrong' });
    w.show(1, HR);
    expect(await screen.findByText('Rejected by')).toBeInTheDocument();
    expect(screen.getByText('It left nothing out of the settlement.')).toBeInTheDocument();
    expect(screen.queryByText('Left out by')).toBeNull();
  });

  it('whoever reaches a sheet finds the way to the list, also without a right of his own', async () => {
    const w = world();
    w.asked();
    w.show(2, [P.employeeRead]);
    await screen.findByRole('table');
    expect(screen.getByRole('link', { name: 'All attendance sheets of settlements' })).toHaveAttribute('href', '/eos/settlement-sheets');
  });

  it('without overtime no tick is asked, and false is sent', async () => {
    const w = world();
    w.asked();
    const bodies: unknown[] = [];
    w.extra.push(http.post(`${SHEET}/dismiss`, async ({ request }) => void bodies.push(await request.clone().json())));
    const { user } = w.show(2, REVIEWER);
    await screen.findByRole('table');
    await press(user, 'Go on without these days');
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).queryByRole('checkbox')).toBeNull();
    await user.type(within(dialog).getByLabelText(/^Reason/), 'Agreed');
    await inDialog(user, 'Go on without them');
    await waitFor(() => expect(bodies).toEqual([{ days_key: expect.any(String), reason: 'Agreed', leave_overtime_unpaid: false }]));
  });

  it('says who asked: the system, and after whose change; names waiting requests and changed days of closed months', async () => {
    const w = world({
      waiting: [{ kind: 'LEAVE', id: 'd7000000-0000-4000-8000-0000000000b1', approval_request_id: 'd7000000-0000-4000-8000-0000000000b2', from: '2026-03-31', to: '2026-03-31' }],
      differences: [{ difference_id: 'd7000000-0000-4000-8000-0000000000b3', month: '2026-02', work_date: '2026-02-10', cause: 'SHORT_ABSENCE', state: 'TAKEN' }],
    });
    w.asked();
    w.given.requests[0]!.by_system = true;
    const first = w.show(1, HR);
    expect(await screen.findByText(new RegExp(`Asked for by the system after a change by ${w.name(1)}`))).toBeInTheDocument();
    expect(await screen.findByText('The system asked for this review because of your change, so somebody else decides it.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /^Leave request: / })).toHaveAttribute('href', '/requests/d7000000-0000-4000-8000-0000000000b2');
    expect(within(screen.getByRole('region', { name: 'Changed days of closed months: 1' })).getByText('In the net')).toBeInTheDocument();
    first.unmount();
    w.given.requests[0]!.asked_by = null;
    w.show(1, HR);
    expect(await screen.findByText(/^Asked for by the system ·/)).toBeInTheDocument();
  });

  it('lists the sheets with where each stands; the state, the search and the filters go to the server', async () => {
    const w = world();
    w.asked();
    const queries: URLSearchParams[] = [];
    w.extra.push(http.get('*/v1/eos/settlement-sheets', ({ request }) => void queries.push(new URL(request.url).searchParams)));
    const { user } = w.show(2, REVIEWER, '/eos/settlement-sheets');
    const list = await screen.findByRole('list', { name: 'Attendance sheets of settlements' });
    const card = within(within(list).getByRole('listitem'));
    expect(card.getByText('Final settlement')).toBeInTheDocument();
    expect(card.getByText('In review')).toBeInTheDocument();
    expect(card.getByText('You can decide it')).toBeInTheDocument();
    expect(card.getByText('Waiting for').nextElementSibling).toHaveTextContent(w.name(2));
    expect(card.getByRole('link', { name: `View the attendance sheet of ${w.name(0)}` })).toHaveAttribute('href', `/eos/settlements/${w.settlement.id}/attendance`);
    expect(screen.getByText('1 attendance sheet')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Settlements' })).toBeNull();
    await press(user, 'Left out');
    expect(await screen.findByText('No attendance sheets match these filters')).toBeInTheDocument();
    expect(queries.at(-1)!.get('state')).toBe('DISMISSED');
    await user.type(screen.getByRole('searchbox'), 'zzz');
    await waitFor(() => expect(queries.at(-1)!.get('q')).toBe('zzz'));
    await press(user, 'Filters');
    const panel = within(await screen.findByRole('dialog'));
    await user.selectOptions(panel.getByLabelText('Type'), 'LEAVE');
    await inDialog(user, 'Apply');
    expect(await screen.findByText('Leave settlements have no attendance sheets yet.')).toBeInTheDocument();
    expect(queries.at(-1)!.get('kind')).toBe('LEAVE');
  });

  it('the list in Arabic; without a right to any of them it is refused', async () => {
    const w = world();
    w.asked();
    const first = w.show(1, HR, '/eos/settlement-sheets', 'ar');
    expect(await screen.findByText('قيد المراجعة', { selector: 'li *' })).toBeInTheDocument();
    expect(screen.getByText('كشف واحد')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'المخالصات' })).toHaveAttribute('href', '/eos/settlements');
    first.unmount();
    w.extra.push(http.get('*/v1/eos/settlement-sheets', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'Not allowed' } }, { status: 403 })));
    w.show(3, [P.employeeRead], '/eos/settlement-sheets');
    expect(await screen.findByRole('heading', { name: /permission|access|not allowed/i })).toBeInTheDocument();
  });

  it('in Arabic', async () => {
    const w = world();
    w.asked();
    w.show(2, REVIEWER, undefined, 'ar');
    const table = await screen.findByRole('table', { name: 'الأيام الأخيرة: 2' });
    expect(table).toHaveTextContent('غياب بلا إجازة');
    expect(screen.getByRole('button', { name: 'أكّد الأيام' })).toBeInTheDocument();
  });
});
