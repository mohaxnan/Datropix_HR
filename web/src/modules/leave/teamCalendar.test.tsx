import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, maskLeave, seed } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { SessionProvider, useOptionalSession } from '@/modules/auth/session';
import { renderScreen } from '@/test/fakeApi';
import { TeamCalendarPage } from './TeamCalendarPage';
import { calendarViewKey } from './teamCalendarModel';

/** Team calendar, T-0254 S5: the counters per day, the overlap tab, and the view kept for the reader. */

vi.setConfig({ testTimeout: 30_000 });
// Wednesday 10 March 2027: the month on the screen is March 2027 whatever day the tests run.
vi.useFakeTimers({ toFake: ['Date'], now: new Date('2027-03-10T09:00:00Z') });

const OTHER_MEMBERSHIP = '99999999-9999-4999-8999-999999999999';
const day = (n: number) => `2027-03-${String(n).padStart(2, '0')}`;

const sessionOf = (membership: string) =>
  http.get('*/v1/auth/session', () =>
    HttpResponse.json({
      user_id: '33333333-3333-4333-8333-333333333333',
      tenant_id: '11111111-1111-4111-8111-111111111111',
      membership_id: membership,
      membership_kind: 'MEMBER',
      expires_at: '2030-01-01T00:00:00Z',
      idle_expires_at: '2030-01-01T00:00:00Z',
      csrf_token: 'test-csrf',
      memberships: [
        { tenant_id: '11111111-1111-4111-8111-111111111111', tenant_name_ar: 'شركة تجريبية', tenant_name_en: 'Demo Co.', role_codes: ['manager'], mfa_required: false },
      ],
    }),
  );

function mockApi(extra: RequestHandler[] = [], membership: string = MOCK_ME) {
  const people = createPeopleDb({ count: 8 });
  const approvals = createApprovalsDb({ withRequests: false });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, approvals, halfDays: true, withRequests: false });
  const client = createMockApiClient([...extra, sessionOf(membership), ...createPeopleHandlers(people), ...createApprovalsHandlers(approvals), ...createLeaveHandlers(db)]);
  return { client, db };
}

/** Two approved leaves that meet on the 10th, and a pending one on the 10th. */
function threeOnTheTenth(db: LeaveDb) {
  const [a, b, c] = db.employees.slice(1, 4);
  seed(db, a!.id, 'ANNUAL', day(8), day(10), 'APPROVED');
  seed(db, b!.id, 'SICK', day(10), day(11), 'APPROVED');
  seed(db, c!.id, 'ANNUAL', day(10), day(10), 'PENDING');
  return [a!, b!, c!] as const;
}

/** Says when the session has answered, so a test does not judge the view before the person is known. */
function SessionProbe() {
  const state = useOptionalSession()?.state;
  return state?.status === 'signed-in' ? <p>session of {state.session.membership_id}</p> : null;
}

function withSession(ui: ReactNode) {
  return (
    <SessionProvider>
      <SessionProbe />
      {ui}
    </SessionProvider>
  );
}

const keptKeys = () => Object.keys(window.localStorage).filter((key) => key.startsWith('datropix.leave.calendar.'));

/** The counters of a row of the month table, one text per day of the month. */
async function counterRow(name: string): Promise<string[]> {
  const grid = await screen.findByRole('table', { name: /^(Leave in March 2027|إجازات مارس 2027)$/ });
  const row = within(grid).getByRole('rowheader', { name }).closest('tr')!;
  return within(row)
    .getAllByRole('cell')
    .map((cell) => cell.textContent ?? '');
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
});

describe('counters per day', () => {
  it('says how many are off each day, approved and pending apart', async () => {
    const { client, db } = mockApi();
    threeOnTheTenth(db);
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    const approved = await counterRow('Off: approved');
    const pending = await counterRow('Off: waiting for approval');
    expect(approved).toHaveLength(31);
    expect(approved.slice(6, 12)).toEqual(['', '1', '1', '2', '1', '']);
    expect(pending.slice(6, 12)).toEqual(['', '', '', '1', '', '']);
    expect(screen.getByText('Counted only from the leave you are allowed to see. Someone off for half a day counts as one person on that day.')).toBeInTheDocument();
    expect(screen.queryByText(/not complete/)).toBeNull();
  });

  it('counts the two halves of one person as one person', async () => {
    const { client, db } = mockApi();
    const person = db.employees[1]!;
    seed(db, person.id, 'ANNUAL', day(15), day(15), 'APPROVED', undefined, 'FIRST_HALF');
    seed(db, person.id, 'ANNUAL', day(15), day(15), 'PENDING', undefined, 'SECOND_HALF');
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect((await counterRow('Off: approved'))[14]).toBe('1');
    expect((await counterRow('Off: waiting for approval'))[14]).toBe('');
  });

  it('does not claim to be complete when the server cut the list', async () => {
    const api = mockApi([
      http.get('*/v1/leave/requests', ({ request }) => {
        const status = new URL(request.url).searchParams.get('status');
        return HttpResponse.json({ items: api.db.requests.filter((r) => r.status === status), page: { has_more: true, next_cursor: 'more' } });
      }),
    ]);
    threeOnTheTenth(api.db);
    const { user } = renderScreen(<TeamCalendarPage />, { client: api.client, locale: 'en' });
    expect((await counterRow('Off: approved'))[9]).toBe('2+at least 2');
    expect(screen.getByText(/The list is not complete, so the real numbers may be higher\.$/)).toBeInTheDocument();
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    expect(await screen.findByText('The list is not complete, so some overlaps or people may be missing here.')).toBeInTheDocument();
  });

  it('says so when the pending requests did not load', async () => {
    const api = mockApi([
      http.get('*/v1/leave/requests', ({ request }) => {
        if (new URL(request.url).searchParams.get('status') === 'PENDING') {
          return HttpResponse.json({ error: { code: 'INTERNAL', message: 'INTERNAL', request_id: null, details: [] } }, { status: 500 });
        }
        return HttpResponse.json({ items: api.db.requests.filter((r) => r.status === 'APPROVED'), page: { has_more: false, next_cursor: null } });
      }),
    ]);
    threeOnTheTenth(api.db);
    renderScreen(<TeamCalendarPage />, { client: api.client, locale: 'en' });
    expect((await counterRow('Off: approved'))[9]).toBe('2+at least 2');
    expect((await counterRow('Off: waiting for approval'))[9]).toBe('');
    expect(screen.getByText('Could not load pending requests; only approved leave is shown.')).toBeInTheDocument();
  });

  it('reads right to left in Arabic', async () => {
    const { client, db } = mockApi();
    threeOnTheTenth(db);
    renderScreen(<TeamCalendarPage />, { client, locale: 'ar' });
    expect((await counterRow('العدد: إجازة معتمدة'))[9]).toBe('2');
    expect((await counterRow('العدد: بانتظار الموافقة'))[9]).toBe('1');
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
  });
});

describe('the overlap tab', () => {
  it('lists the days two or more are off, who they are, and approved or pending', async () => {
    const { client, db } = mockApi();
    const [a, b, c] = threeOnTheTenth(db);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    const panel = within(screen.getByRole('tabpanel', { name: 'Overlap' }));
    expect(panel.getByRole('heading', { level: 2, name: 'Overlapping leave in March 2027' })).toBeInTheDocument();
    // One span: the 10th, the only day more than one person is off.
    const spans = panel.getAllByRole('heading', { level: 3 });
    expect(spans).toHaveLength(1);
    expect(spans[0]).toHaveTextContent('3 people off at the same time');
    const card = within(spans[0]!.closest('li')!);
    const lines = card.getAllByRole('listitem');
    expect(lines).toHaveLength(3);
    for (const person of [a, b, c]) expect(card.getByText(person.full_name_en!)).toBeInTheDocument();
    expect(within(card.getByText(a.full_name_en!).closest('li')!).getByText('Approved')).toBeInTheDocument();
    expect(within(card.getByText(b.full_name_en!).closest('li')!).getByText('Sick leave')).toBeInTheDocument();
    expect(within(card.getByText(c.full_name_en!).closest('li')!).getByText('Waiting for approval')).toBeInTheDocument();
    // The month view is gone from the panel.
    expect(screen.queryByRole('table', { name: 'Leave in March 2027' })).toBeNull();
  });

  it('a first half and a second half do not overlap; a half and a whole day do', async () => {
    const { client, db } = mockApi();
    const [a, b, c, d] = db.employees.slice(1, 5);
    seed(db, a!.id, 'ANNUAL', day(15), day(15), 'APPROVED', undefined, 'FIRST_HALF');
    seed(db, b!.id, 'ANNUAL', day(15), day(15), 'APPROVED', undefined, 'SECOND_HALF');
    seed(db, c!.id, 'ANNUAL', day(17), day(17), 'PENDING', undefined, 'SECOND_HALF');
    seed(db, d!.id, 'ANNUAL', day(16), day(18), 'APPROVED');
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    const panel = within(screen.getByRole('tabpanel', { name: 'Overlap' }));
    const spans = panel.getAllByRole('heading', { level: 3 });
    expect(spans).toHaveLength(1);
    expect(spans[0]).toHaveTextContent('2 people off at the same time');
    const card = within(spans[0]!.closest('li')!);
    expect(card.getByText(c!.full_name_en!)).toBeInTheDocument();
    expect(card.getByText(d!.full_name_en!)).toBeInTheDocument();
    expect(card.getByText('Second half: 12:00 to 16:00')).toBeInTheDocument();
    // The two halves of the 15th belong to two people who are never off together.
    expect(panel.queryByText(a!.full_name_en!)).toBeNull();
    expect(panel.queryByText(b!.full_name_en!)).toBeNull();
    expect(panel.getByText(/A first half and a second half of the same day do not overlap/)).toBeInTheDocument();
  });

  it('says that nobody overlaps, also when people are off', async () => {
    const { client, db } = mockApi();
    seed(db, db.employees[1]!.id, 'ANNUAL', day(8), day(9), 'APPROVED');
    seed(db, db.employees[2]!.id, 'ANNUAL', day(10), day(11), 'APPROVED');
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    expect(await screen.findByText('No overlap')).toBeInTheDocument();
    expect(screen.queryByRole('heading', { level: 3, name: /people off/ })).toBeNull();
  });

  it('follows the month: an overlap of next month is not in this one', async () => {
    const { client, db } = mockApi();
    seed(db, db.employees[1]!.id, 'ANNUAL', '2027-03-30', '2027-04-06', 'APPROVED');
    seed(db, db.employees[2]!.id, 'ANNUAL', '2027-04-05', '2027-04-08', 'PENDING');
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    expect(await screen.findByText('No overlap')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Next month' }));
    const panel = within(screen.getByRole('tabpanel', { name: 'Overlap' }));
    expect(await panel.findByRole('heading', { level: 2, name: 'Overlapping leave in April 2027' })).toBeInTheDocument();
    expect(panel.getAllByRole('heading', { level: 3 })).toHaveLength(1);
  });

  it.each([
    ['ar', 'إجازة', 'rtl', 'التداخل', 'إجازات مارس 2027'],
    ['en', 'Leave', 'ltr', 'Overlap', 'Leave in March 2027'],
  ] as const)('a private leave type stays the plain word (%s)', async (locale, word, dir, tabName, grid) => {
    const { client, db } = mockApi();
    const [a, b] = threeOnTheTenth(db);
    maskLeave(db, db.requests.find((r) => r.employee_id === a.id)!.id);
    const { user, container } = renderScreen(<TeamCalendarPage />, { client, locale });
    await screen.findByRole('table', { name: grid });
    await user.click(screen.getByRole('tab', { name: tabName }));
    const panel = within(screen.getByRole('tabpanel', { name: tabName }));
    const name = (person: typeof a) => (locale === 'ar' ? person.full_name_ar : person.full_name_en!);
    const line = within((await panel.findByText(name(a))).closest('li')!);
    expect(line.getByText(word)).toBeInTheDocument();
    expect(panel.getByText(name(b))).toBeInTheDocument();
    expect(document.documentElement).toHaveAttribute('dir', dir);
    expect(container.textContent).not.toMatch(/private/i);
  });

  it('reads in Arabic with its counted words', async () => {
    const { client, db } = mockApi();
    const [a, b] = db.employees.slice(1, 3);
    seed(db, a!.id, 'ANNUAL', day(8), day(10), 'APPROVED');
    seed(db, b!.id, 'ANNUAL', day(9), day(12), 'PENDING');
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'ar' });
    await screen.findByRole('table', { name: 'إجازات مارس 2027' });
    await user.click(screen.getByRole('tab', { name: 'التداخل' }));
    const panel = within(screen.getByRole('tabpanel', { name: 'التداخل' }));
    expect(panel.getByRole('heading', { level: 2, name: 'إجازات متداخلة في مارس 2027' })).toBeInTheDocument();
    expect(panel.getByRole('heading', { level: 3 })).toHaveTextContent('شخصان في إجازة معًا');
    expect(panel.getByText('معتمدة')).toBeInTheDocument();
    expect(panel.getByText('بانتظار الموافقة')).toBeInTheDocument();
  });

  it('shows only the people the server sent: nobody is added from the directory', async () => {
    const { client, db } = mockApi();
    const [a, b] = threeOnTheTenth(db);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    const panel = within(screen.getByRole('tabpanel', { name: 'Overlap' }));
    expect(panel.getByText(a.full_name_en!)).toBeInTheDocument();
    expect(panel.getByText(b.full_name_en!)).toBeInTheDocument();
    for (const other of db.employees.slice(4)) expect(panel.queryByText(other.full_name_en!)).toBeNull();
  });
});

describe('half days in the month grid', () => {
  /** The visible mark of the day cell that says `words` to a screen reader. */
  function markOf(words: RegExp | ((text: string) => boolean)) {
    const cell = screen.getByText(words).parentElement!;
    return { cell, mark: cell.querySelector('[aria-hidden="true"]')!.textContent };
  }

  it.each([
    ['APPROVED', 'PENDING'],
    ['PENDING', 'APPROVED'],
  ] as const)('a day with a waiting half looks waiting, whichever half it is (first %s, second %s) (q880-1)', async (first, second) => {
    const { client, db } = mockApi();
    const person = db.employees[1]!;
    seed(db, person.id, 'ANNUAL', day(15), day(15), first, undefined, 'FIRST_HALF');
    seed(db, person.id, 'ANNUAL', day(15), day(15), second, undefined, 'SECOND_HALF');
    seed(db, db.employees[2]!.id, 'ANNUAL', day(16), day(16), 'APPROVED', undefined, 'FIRST_HALF');
    seed(db, db.employees[2]!.id, 'ANNUAL', day(16), day(16), 'APPROVED', undefined, 'SECOND_HALF');
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    // The two requests of a day come in the order of the lists, so the words are matched in either order.
    const bothHalves = (waiting: boolean) => (text: string) =>
      text.includes('First half: 08:00 to 12:00') && text.includes('Second half: 12:00 to 16:00') && text.includes('Waiting for approval') === waiting;
    const mixed = markOf(bothHalves(true));
    expect(mixed.mark).toBe('○');
    expect(mixed.cell).toHaveClass('border-dashed', 'bg-info-bg');
    expect(mixed.cell).not.toHaveClass('bg-success-bg');
    // Both halves approved: the day is approved.
    const whole = markOf(bothHalves(false));
    expect(whole.mark).toBe('●');
    expect(whole.cell).toHaveClass('bg-success-bg');
  });

  it.each([
    ['en', '◐', '◑', /: Annual leave, First half: 08:00 to 12:00, Approved$/, /: Annual leave, Second half: 12:00 to 16:00, Approved$/, 'Legend', 'Half-day leave◐First half◑Second half'],
    ['ar', '◑', '◐', /النصف الأول: .+، معتمدة$/, /النصف الثاني: .+، معتمدة$/, 'دليل الألوان', 'إجازة نصف يوم◑النصف الأول◐النصف الثاني'],
  ] as const)('the first and the second half have their own marks, named in the legend (%s) (u880-3)', async (locale, firstMark, secondMark, firstWords, secondWords, legendName, legendText) => {
    const { client, db } = mockApi();
    seed(db, db.employees[1]!.id, 'ANNUAL', day(15), day(15), 'APPROVED', undefined, 'FIRST_HALF');
    seed(db, db.employees[2]!.id, 'ANNUAL', day(16), day(16), 'APPROVED', undefined, 'SECOND_HALF');
    renderScreen(<TeamCalendarPage />, { client, locale });
    await screen.findByRole('table', { name: /^(Leave in March 2027|إجازات مارس 2027)$/ });
    expect(markOf(firstWords).mark).toBe(firstMark);
    expect(markOf(secondWords).mark).toBe(secondMark);
    const legend = within(screen.getByRole('list', { name: legendName }));
    expect(legend.getAllByRole('listitem').map((item) => item.textContent)).toContain(legendText);
  });
});

describe('the tabs', () => {
  it.each([
    ['en', 'Month', 'Overlap', '{ArrowRight}', '{ArrowLeft}'],
    ['ar', 'الشهر', 'التداخل', '{ArrowLeft}', '{ArrowRight}'],
  ] as const)('move with the arrow keys in the reading direction (%s)', async (locale, monthName, overlapName, forward, back) => {
    const { client, db } = mockApi();
    threeOnTheTenth(db);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale });
    const month = await screen.findByRole('tab', { name: monthName });
    expect(month).toHaveAttribute('aria-selected', 'true');
    month.focus();
    await user.keyboard(forward);
    const overlap = screen.getByRole('tab', { name: overlapName });
    expect(overlap).toHaveAttribute('aria-selected', 'true');
    expect(overlap).toHaveFocus();
    expect(screen.getByRole('tabpanel', { name: overlapName })).toBeInTheDocument();
    await user.keyboard(back);
    expect(screen.getByRole('tab', { name: monthName })).toHaveFocus();
    await user.keyboard('{End}');
    expect(screen.getByRole('tab', { name: overlapName })).toHaveAttribute('aria-selected', 'true');
  });

  it('are not offered when the reader may not read leave (403)', async () => {
    const { client } = mockApi([
      http.get('*/v1/leave/requests', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'FORBIDDEN', request_id: null, details: [] } }, { status: 403 })),
    ]);
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
    expect(screen.queryByRole('tab')).toBeNull();
  });
});

describe('the kept view', () => {
  it('comes back on the next visit of the same person, in this browser', async () => {
    const first = mockApi();
    threeOnTheTenth(first.db);
    const visit = renderScreen(withSession(<TeamCalendarPage />), { client: first.client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await visit.user.click(screen.getByRole('tab', { name: 'Overlap' }));
    await waitFor(() => expect(window.localStorage.getItem(calendarViewKey(MOCK_ME))).toBe('{"tab":"overlap"}'));
    visit.unmount();

    const second = mockApi();
    threeOnTheTenth(second.db);
    renderScreen(withSession(<TeamCalendarPage />), { client: second.client, locale: 'en' });
    expect(await screen.findByRole('heading', { level: 2, name: 'Overlapping leave in March 2027' })).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Overlap' })).toHaveAttribute('aria-selected', 'true');
  });

  it('is not somebody else’s: another person in the same browser starts with the month', async () => {
    window.localStorage.setItem(calendarViewKey(MOCK_ME), '{"tab":"overlap"}');
    const { client, db } = mockApi([], OTHER_MEMBERSHIP);
    threeOnTheTenth(db);
    renderScreen(withSession(<TeamCalendarPage />), { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    expect(await screen.findByText(`session of ${OTHER_MEMBERSHIP}`)).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Month' })).toHaveAttribute('aria-selected', 'true');
    expect(keptKeys()).toEqual([calendarViewKey(MOCK_ME)]);
  });

  it.each(['{broken', '{"tab":"weeks"}', '[]'])('starts with the month when what was stored is %j', async (stored) => {
    window.localStorage.setItem(calendarViewKey(MOCK_ME), stored);
    const { client, db } = mockApi();
    threeOnTheTenth(db);
    const { user } = renderScreen(withSession(<TeamCalendarPage />), { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    expect(screen.getByRole('tab', { name: 'Month' })).toHaveAttribute('aria-selected', 'true');
    // …and a new choice replaces the broken value.
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    await waitFor(() => expect(window.localStorage.getItem(calendarViewKey(MOCK_ME))).toBe('{"tab":"overlap"}'));
  });

  it('keeps nothing for a visit without a signed-in person', async () => {
    const { client, db } = mockApi();
    threeOnTheTenth(db);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    expect(screen.getByRole('tab', { name: 'Overlap' })).toHaveAttribute('aria-selected', 'true');
    expect(keptKeys()).toEqual([]);
  });
});
