import { addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { seedOutsidePunches } from '@/mocks/outsidePunchHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { computeDay, createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { PERMISSION, PermissionsProvider } from '@/lib/permissions';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { AttendanceCalendarPage } from './AttendanceCalendarPage';
import { PunchesPage } from './PunchesPage';
import { outsideRangeError, refusedAcceptance, waitingByDay } from './outsidePunchesModel';
import { TIME_PATHS, readPunchesQuery } from './paths';
import { saudiDateOf } from './timeModel';
import type { OutsidePunch } from './timeTypes';

vi.setConfig({ testTimeout: 15_000 });

const TODAY = todayCivilDate();

function setup(extra: (db: ReturnType<typeof createTimeDb>) => RequestHandler[] = () => []) {
  const people = createPeopleDb({ count: 8 });
  const db = createTimeDb({ employees: people.employees, days: 20 });
  seedOutsidePunches(db);
  const client = createMockApiClient([
    ...extra(db),
    ...createPeopleHandlers(people),
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees, withRequests: false })),
    ...createTimeHandlers(db),
  ]);
  const marked = (reason: string | null) => {
    const [id] = [...db.outside.entries()].find(([, mark]) => mark.reason === reason)!;
    const punch = db.punches.find((one) => one.id === id)!;
    return { punch, mark: db.outside.get(id)!, employee: db.employees.find((one) => one.id === punch.employee_id)! };
  };
  return { client, db, marked };
}

beforeEach(() => window.history.replaceState(null, '', '/time/punches?view=outside'));

const rowOf = async (name: string) => (await screen.findByRole('link', { name })).closest('tr')!;

describe('Punches outside the window (T-0255)', () => {
  it('lists who waits and why, and accepts a punch for the day before', async () => {
    const { client, db, marked } = setup();
    const { punch, mark, employee } = marked('OUTSIDE_DAY');
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    const row = await rowOf(employee.full_name_en);
    expect(within(row).getByText('Outside the windows of every day')).toBeInTheDocument();
    expect(within(row).getByText('01:20')).toBeInTheDocument();
    const before = addDays(saudiDateOf(punch.punched_at), -1);
    expect(computeDay(db, employee, before).check_out).toBeNull();

    await user.click(within(row).getByRole('button', { name: 'Accept punch' }));
    const dialog = await screen.findByRole('dialog', { name: 'Accept a punch outside the window' });
    const days = within(dialog).getAllByRole('radio');
    expect(days).toHaveLength(2);
    expect(days[1]).toBeChecked(); // the day it is shown on
    expect(await within(dialog).findByText('The two days as they count now')).toBeInTheDocument();
    await user.click(days[0]!);
    await user.click(within(dialog).getByRole('button', { name: 'Accept punch' }));

    expect(await screen.findByText(/^Punch accepted\. It counts for/)).toBeInTheDocument();
    expect(mark.accepted?.work_date).toBe(before);
    expect(computeDay(db, employee, before).check_out).toBe(punch.punched_at);
    expect(screen.queryByRole('link', { name: employee.full_name_en })).not.toBeInTheDocument();
  });

  it('shows an accepted punch that a window has by now, and takes it back', async () => {
    const { client, marked } = setup();
    const { mark, employee } = marked(null);
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Accepted' }));
    const row = await rowOf(employee.full_name_en);
    expect(within(row).getByText('Inside a window since the work pattern changed')).toBeInTheDocument();
    await user.click(within(row).getByRole('button', { name: 'Take back' }));
    const dialog = await screen.findByRole('dialog', { name: 'Take the acceptance back' });
    await user.click(within(dialog).getByRole('button', { name: 'Take back' }));
    expect(await screen.findByText('Acceptance taken back.')).toBeInTheDocument();
    expect(mark.accepted).toBeNull();
    expect(await screen.findByText('No punch outside the window was accepted in the chosen period.')).toBeInTheDocument();
  });

  it('says that somebody else was quicker and reads the list again', async () => {
    const { client, marked } = setup();
    const { mark, punch, employee } = marked('BETWEEN_WINDOWS');
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    await user.click(within(await rowOf(employee.full_name_en)).getByRole('button', { name: 'Accept punch' }));
    mark.accepted = { work_date: saudiDateOf(punch.punched_at), at: new Date().toISOString(), by: 'somebody' };
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Accept punch' }));
    expect(await screen.findByText('This punch is already accepted. The list was read again.')).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('link', { name: employee.full_name_en })).not.toBeInTheDocument());
  });

  it('keeps the dialog open when the right on this employee is missing', async () => {
    const { client, marked } = setup(() => [
      http.post('*/v1/time/outside-punches/:id/acceptance', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: '', request_id: null, details: [] } }, { status: 403 })),
    ]);
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    await user.click(within(await rowOf(marked('OUTSIDE_DAY').employee.full_name_en)).getByRole('button', { name: 'Accept punch' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Accept punch' }));
    expect(await within(dialog).findByText('This needs the right to manage the punches of this employee.')).toBeInTheDocument();
  });

  it('names the day that is not worked out yet, and says what a locked run does', async () => {
    const { client, db, marked } = setup();
    const { punch, employee } = marked('OUTSIDE_DAY');
    db.today = saudiDateOf(punch.punched_at); // a punch of today: the server counts up to yesterday
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    await user.click(within(await rowOf(employee.full_name_en)).getByRole('button', { name: 'Accept punch' }));
    const dialog = await screen.findByRole('dialog');
    const list = (await within(dialog).findByText('The two days as they count now')).parentElement!;
    const items = within(list).getAllByRole('listitem');
    expect(items).toHaveLength(2);
    expect(items[1]).toHaveTextContent('Not computed yet');
    expect(within(dialog).getByText(/A locked payroll run does not change\.$/)).toBeInTheDocument();
  });

  it('refuses a period longer than the server takes, without asking', async () => {
    const { client } = setup();
    const { user } = renderScreen(<PunchesPage />, { client, locale: 'en' });
    const from = await screen.findByLabelText('From');
    await user.clear(from);
    await user.type(from, addDays(TODAY, -31));
    await user.click(screen.getByRole('button', { name: 'Show' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('The period is longer than 31 days.');
  });

  it('is not offered without the right to read attendance', async () => {
    const { client } = setup();
    renderScreen(
      <PermissionsProvider value={{ can: (code) => code !== PERMISSION.timeAttendanceRead }}>
        <PunchesPage />
      </PermissionsProvider>,
      { client, locale: 'en' },
    );
    expect(await screen.findByRole('button', { name: 'Import file' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Outside the window' })).not.toBeInTheDocument();
  });

  it('stands on the day of the month calendar, with the way to accept it', async () => {
    const { client, marked } = setup();
    const { punch, employee } = marked('BETWEEN_WINDOWS');
    const day = saudiDateOf(punch.punched_at);
    window.history.replaceState(null, '', TIME_PATHS.employeeMonth(employee.id, monthOf(day)));
    renderScreen(<AttendanceCalendarPage />, { client, locale: 'en' });
    const link = await screen.findByRole('link', { name: /^Punches outside the window on .*: 1$/ });
    expect(link).toHaveAttribute('href', TIME_PATHS.outsidePunches({ employee: employee.id, from: day, to: day }));
  });

  it('speaks Arabic', async () => {
    const { client } = setup();
    renderScreen(<PunchesPage />, { client, locale: 'ar' });
    expect(await screen.findByRole('table', { name: 'بصمات خارج نافذة البصمة' })).toBeInTheDocument();
    expect(screen.getByText('بين نافذتي الدخول والخروج')).toBeInTheDocument();
  });
});

describe('outsidePunchesModel', () => {
  it('takes 31 days, both counted', () => {
    expect(outsideRangeError('2026-12-01', '2026-12-31')).toBeNull();
    expect(outsideRangeError('2026-12-01', '2027-01-01')).toBe('time:outsideWindow.rangeTooLong');
    expect(outsideRangeError('2026-12-02', '2026-12-01')).toBe('time:error.BEFORE_FROM');
    expect(outsideRangeError('', '2026-12-01')).toBe('time:outsideWindow.rangeNeeded');
  });

  it('tells an old list from a failure', () => {
    const failure = (code: string, detail?: string) => ({ kind: 'error' as const, code, requestId: null, details: detail ? [{ field: 'punch_id', code: detail }] : [] });
    expect(refusedAcceptance(failure('CONFLICT', 'INSIDE_WINDOW'))).toBe('outsideWindow.refused.INSIDE_WINDOW');
    expect(refusedAcceptance(failure('NOT_FOUND'))).toBe('outsideWindow.refused.NOT_FOUND');
    expect(refusedAcceptance(failure('INTERNAL'))).toBeNull();
  });

  it('counts by the day a punch is shown on, and reads the link', () => {
    const on = (work_date: string) => ({ work_date }) as OutsidePunch;
    expect([...waitingByDay([on('2026-12-01'), on('2026-12-01'), on('2026-12-03')])]).toEqual([['2026-12-01', 2], ['2026-12-03', 1]]);
    const employee = '33333333-3333-4333-8333-333333333333';
    const link = TIME_PATHS.outsidePunches({ employee, from: '2026-12-01', to: '2026-12-02' });
    expect(readPunchesQuery(link.slice(link.indexOf('?')))).toEqual({ outside: true, employee, days: { from: '2026-12-01', to: '2026-12-02' } });
    expect(readPunchesQuery('?view=outside&employee=x&from=2026-12-05&to=2026-12-01')).toEqual({ outside: true, employee: null, days: null });
  });
});
