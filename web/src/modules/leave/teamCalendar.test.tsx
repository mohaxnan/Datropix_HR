import { formatCivilDate } from '@datropix/date-utils';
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
import { callApi } from '@/lib/apiResult';
import { DEFAULT_DATE_DISPLAY_SETTINGS } from '@/lib/date';
import { leaveApi } from './leaveApi';
import { TeamCalendarPage } from './TeamCalendarPage';
import { calendarViewKey } from './teamCalendarModel';
import { CALENDAR_MAX_PAGES, CALENDAR_PAGE } from './useLeaveCalendar';

/**
 * Team calendar, T-0254 S5: the month read from the calendar of the reader's reach (every page), the counters per day,
 * the overlap tab, and the view kept for the reader.
 */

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
  const calls: URL[] = [];
  // Sees every calendar call and lets it through to the handlers after it.
  const spy = http.get('*/v1/leave/calendar', ({ request }) => {
    calls.push(new URL(request.url));
  });
  const client = createMockApiClient([spy, ...extra, sessionOf(membership), ...createPeopleHandlers(people), ...createApprovalsHandlers(approvals), ...createLeaveHandlers(db)]);
  return { client, db, calls };
}

const failed = (status: number, code: string) => HttpResponse.json({ error: { code, message: code, request_id: null, details: [] } }, { status });

/** `count` single-day leaves on the first 27 days of March 2027, spread over the seven colleagues of the signed-in employee. */
function seedMany(db: LeaveDb, count: number) {
  for (let i = 0; i < count; i += 1) seed(db, db.employees[1 + (i % 7)]!.id, 'UNPAID', day(1 + (i % 27)), day(1 + (i % 27)), 'APPROVED');
}

const NOTE_EN =
  'Each number is people, counted once a day, also when off for half a day only. Someone with an approved half and a half waiting for approval on the same day is counted as approved. A rest day or a holiday inside a leave is not counted.';
const NOTE_AR =
  'كل رقم عدد أشخاص، ويُعدّ الشخص مرة واحدة في اليوم ولو كانت إجازته نصف يوم. مَن له في اليوم نفسه نصف معتمد ونصف بانتظار الموافقة يُعدّ ضمن المعتمدة. يوم الراحة أو العطلة داخل الإجازة لا يُعدّ.';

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
    expect(screen.getByText(NOTE_EN)).toBeInTheDocument();
    expect(screen.getByText('You see your own leave and the leave of the people your permissions let you read.')).toBeInTheDocument();
    expect(screen.queryByText(/not complete/)).toBeNull();
    expect(screen.queryByText(/at least/)).toBeNull();
  });

  it('counts the two halves of one person as one person', async () => {
    const { client, db } = mockApi();
    const person = db.employees[1]!;
    seed(db, person.id, 'ANNUAL', day(15), day(15), 'APPROVED', undefined, 'FIRST_HALF');
    seed(db, person.id, 'ANNUAL', day(15), day(15), 'PENDING', undefined, 'SECOND_HALF');
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect((await counterRow('Off: approved'))[14]).toBe('1');
    expect((await counterRow('Off: waiting for approval'))[14]).toBe('');
    // u887-1: the reader is told why nobody is "waiting" that day.
    expect(screen.getByText(/Someone with an approved half and a half waiting for approval on the same day is counted as approved\./)).toBeInTheDocument();
  });

  it('reads right to left in Arabic', async () => {
    const { client, db } = mockApi();
    threeOnTheTenth(db);
    renderScreen(<TeamCalendarPage />, { client, locale: 'ar' });
    expect((await counterRow('العدد: إجازة معتمدة'))[9]).toBe('2');
    expect((await counterRow('العدد: بانتظار الموافقة'))[9]).toBe('1');
    expect(document.documentElement).toHaveAttribute('dir', 'rtl');
    expect(screen.getByText(NOTE_AR)).toBeInTheDocument();
    expect(screen.getByText('تظهر هنا إجازاتك وإجازات مَن تسمح صلاحياتك بالاطلاع على إجازاتهم.')).toBeInTheDocument();
  });
});

describe('whose leave the reader sees', () => {
  /** Leave of me, of two of my team, and of two people of another manager, all around the 9th. */
  function twoTeams() {
    const api = mockApi();
    const [me, mine1, mine2, otherManager, theirs] = api.db.employees;
    theirs!.manager_id = otherManager!.id;
    otherManager!.manager_id = null;
    seed(api.db, me!.id, 'ANNUAL', day(1), day(2), 'APPROVED');
    seed(api.db, mine1!.id, 'ANNUAL', day(8), day(10), 'APPROVED');
    seed(api.db, mine2!.id, 'SICK', day(9), day(9), 'PENDING');
    seed(api.db, otherManager!.id, 'ANNUAL', day(8), day(9), 'APPROVED');
    seed(api.db, theirs!.id, 'ANNUAL', day(9), day(11), 'PENDING');
    return { ...api, me: me!, mine1: mine1!, mine2: mine2!, otherManager: otherManager!, theirs: theirs! };
  }

  it.each([
    ['en', 'Leave in March 2027', 'Off: approved', 'Off: waiting for approval', 'Overlap', '2 people off at the same time'],
    ['ar', 'إجازات مارس 2027', 'العدد: إجازة معتمدة', 'العدد: بانتظار الموافقة', 'التداخل', 'شخصان في إجازة معًا'],
  ] as const)('a manager sees his team and himself, and nobody of another team (%s)', async (locale, gridName, approvedRow, pendingRow, tabName, together) => {
    const { client, db, me, mine1, mine2, otherManager, theirs } = twoTeams();
    db.calendarReach = 'TEAM';
    const name = (person: typeof me) => (locale === 'ar' ? person.full_name_ar : person.full_name_en!);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale });
    const grid = within(await screen.findByRole('table', { name: gridName }));
    for (const person of [me, mine1, mine2]) expect(grid.getByRole('rowheader', { name: name(person) })).toBeInTheDocument();
    for (const person of [otherManager, theirs]) expect(screen.queryByText(name(person))).toBeNull();
    // The counters are of the team: on the 9th one approved and one waiting, not the four of the company.
    expect((await counterRow(approvedRow)).slice(7, 10)).toEqual(['1', '1', '1']);
    expect((await counterRow(pendingRow)).slice(7, 10)).toEqual(['', '1', '']);
    await user.click(screen.getByRole('tab', { name: tabName }));
    const panel = within(screen.getByRole('tabpanel', { name: tabName }));
    const spans = panel.getAllByRole('heading', { level: 3 });
    expect(spans).toHaveLength(1);
    expect(spans[0]).toHaveTextContent(together);
    expect(panel.getByText(name(mine1))).toBeInTheDocument();
    expect(panel.getByText(name(mine2))).toBeInTheDocument();
    for (const person of [otherManager, theirs]) expect(panel.queryByText(name(person))).toBeNull();
  });

  it.each([
    ['en', 'Leave in March 2027', 'Overlap', 'No overlap', 'You see your own leave and the leave of the people your permissions let you read.'],
    ['ar', 'إجازات مارس 2027', 'التداخل', 'لا يوجد تداخل', 'تظهر هنا إجازاتك وإجازات مَن تسمح صلاحياتك بالاطلاع على إجازاتهم.'],
  ] as const)('an employee sees only himself (%s)', async (locale, gridName, tabName, nobody, reach) => {
    const { client, db, mine1 } = twoTeams();
    db.calendarReach = 'SELF';
    db.me = mine1.id;
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale });
    const grid = within(await screen.findByRole('table', { name: gridName }));
    // The header row, his own row, and the two counter rows.
    expect(grid.getAllByRole('row')).toHaveLength(4);
    expect(grid.getByRole('rowheader', { name: locale === 'ar' ? mine1.full_name_ar : mine1.full_name_en! })).toBeInTheDocument();
    expect(screen.getByText(reach)).toBeInTheDocument();
    await user.click(screen.getByRole('tab', { name: tabName }));
    expect(await screen.findByText(nobody)).toBeInTheDocument();
  });

  it('takes the names from the calendar: the people directory and the type list are not read', async () => {
    const asked: string[] = [];
    const { client, db } = mockApi([
      http.get('*/v1/people/*', ({ request }) => {
        asked.push(new URL(request.url).pathname);
      }),
      http.get('*/v1/leave/types', ({ request }) => {
        asked.push(new URL(request.url).pathname);
      }),
    ]);
    const [a] = threeOnTheTenth(db);
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    const grid = within(await screen.findByRole('table', { name: 'Leave in March 2027' }));
    expect(grid.getByRole('rowheader', { name: a.full_name_en! })).toBeInTheDocument();
    expect(within(screen.getByRole('table', { name: 'Leave this month' })).getAllByText('Annual leave')).toHaveLength(2);
    expect(asked).toEqual([]);
  });
});

describe('a month read to the end', () => {
  it('asks for the month shown, and for every page of it', async () => {
    const { client, db, calls } = mockApi();
    seedMany(db, CALENDAR_PAGE + 5);
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    const list = within(await screen.findByRole('table', { name: 'Leave this month' }));
    // The header row and one row per leave, of both pages.
    expect(list.getAllByRole('row')).toHaveLength(CALENDAR_PAGE + 5 + 1);
    expect(calls.map((url) => [url.searchParams.get('from'), url.searchParams.get('to'), url.searchParams.has('cursor')])).toEqual([
      ['2027-03-01', '2027-03-31', false],
      ['2027-03-01', '2027-03-31', true],
    ]);
    // 205 leaves over 27 days and 7 people: the 1st has all seven, counted plainly.
    expect((await counterRow('Off: approved'))[0]).toBe('7');
    expect(screen.queryByText(/not complete/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Load again' })).toBeNull();
  });

  it.each([
    ['en', 'Off: approved', 'at least', "A part of this month's leave could not be loaded, so the list is not complete.", 'Load again', 'Overlap', 'The list is not complete, so some overlaps or people may be missing here.'],
    ['ar', 'العدد: إجازة معتمدة', 'على الأقل', 'تعذّر تحميل جزء من إجازات هذا الشهر، فالقائمة غير كاملة.', 'إعادة التحميل', 'التداخل', 'القائمة غير كاملة، فقد توجد تداخلات أو أشخاص لا يظهرون هنا.'],
  ] as const)('a second page that fails is said, never shown as the whole month, and can be read again (%s)', async (locale, approvedRow, atLeast, message, again, tabName, overlapMessage) => {
    let fail = true;
    const { client, db } = mockApi([http.get('*/v1/leave/calendar', ({ request }) => (fail && new URL(request.url).searchParams.has('cursor') ? failed(500, 'INTERNAL') : undefined))]);
    seedMany(db, CALENDAR_PAGE + 5);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale });
    // The first page is cut in the 27th, the last day with leave: what was read is known as "at least".
    const row = await counterRow(approvedRow);
    expect(row[0]).toMatch(new RegExp(`^7\\+.*${atLeast}`));
    expect(row[26]).toMatch(new RegExp(`^2\\+.*${atLeast}`));
    expect(screen.getByText(message)).toBeInTheDocument();
    await user.click(screen.getByRole('tab', { name: tabName }));
    expect(await screen.findByText(overlapMessage)).toBeInTheDocument();
    // Reading again, now with the second page answering: the month is whole and says nothing.
    fail = false;
    await user.click(screen.getByRole('button', { name: again }));
    await waitFor(() => expect(screen.queryByText(message)).toBeNull());
    await screen.findByRole('tabpanel', { name: tabName });
    await waitFor(() => expect(screen.queryByText(overlapMessage)).toBeNull());
    expect(screen.queryByRole('button', { name: again })).toBeNull();
  });

  it('says the list is not complete when the month has more pages than the screen follows', async () => {
    let n = 0;
    const api = mockApi([
      http.get('*/v1/leave/calendar', async () => {
        n += 1;
        // The real first page, said to go on for ever.
        const real = await callApi(() => leaveApi.calendar(createMockApiClient(createLeaveHandlers(api.db)), { from: day(1), to: day(31), limit: CALENDAR_PAGE }));
        return HttpResponse.json({ items: n === 1 && real.ok ? real.data.items : [], page: { has_more: true, next_cursor: `2027-03-31_${String(n).padStart(32, '0')}` } });
      }),
    ]);
    threeOnTheTenth(api.db);
    const { user } = renderScreen(<TeamCalendarPage />, { client: api.client, locale: 'en' });
    expect((await counterRow('Off: approved'))[9]).toBe('2+at least 2');
    expect(api.calls).toHaveLength(CALENDAR_MAX_PAGES);
    expect(screen.getByText('This month has more leave than the calendar loads at once, so the list is not complete.')).toBeInTheDocument();
    expect(screen.getByText(/The list is not complete, so the real numbers may be higher\.$/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Load again' })).toBeNull();
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    expect(await screen.findByText('The list is not complete, so some overlaps or people may be missing here.')).toBeInTheDocument();
  });

  it('a month left while it loads never mixes into the month shown', async () => {
    let releaseMarch = () => {};
    const marchHeld = new Promise<void>((resolve) => {
      releaseMarch = resolve;
    });
    const { client, db, calls } = mockApi([
      http.get('*/v1/leave/calendar', async ({ request }) => {
        if (new URL(request.url).searchParams.get('from') === '2027-03-01') await marchHeld;
      }),
    ]);
    const [inMarch, inApril] = db.employees.slice(1, 3);
    seed(db, inMarch!.id, 'ANNUAL', day(8), day(10), 'APPROVED');
    seed(db, inApril!.id, 'ANNUAL', '2027-04-05', '2027-04-06', 'APPROVED');
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    // March is still loading when the reader moves on.
    await waitFor(() => expect(calls).toHaveLength(1));
    await user.click(screen.getByRole('button', { name: 'Next month' }));
    const april = within(await screen.findByRole('table', { name: 'Leave in April 2027' }));
    expect(april.getByRole('rowheader', { name: inApril!.full_name_en! })).toBeInTheDocument();
    // March answers late: nothing of it reaches the screen.
    releaseMarch();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.getByRole('table', { name: 'Leave in April 2027' })).toBeInTheDocument();
    expect(screen.queryByRole('table', { name: 'Leave in March 2027' })).toBeNull();
    expect(screen.queryByText(inMarch!.full_name_en!)).toBeNull();
    expect(within(screen.getByRole('table', { name: 'Leave in April 2027' })).getAllByRole('row')).toHaveLength(4);
    // Back in March the month is read again, alone.
    await user.click(screen.getByRole('button', { name: 'Previous month' }));
    const march = within(await screen.findByRole('table', { name: 'Leave in March 2027' }));
    expect(march.getByRole('rowheader', { name: inMarch!.full_name_en! })).toBeInTheDocument();
    expect(screen.queryByText(inApril!.full_name_en!)).toBeNull();
    expect(calls.map((url) => url.searchParams.get('from'))).toEqual(['2027-03-01', '2027-04-01', '2027-03-01']);
  });

  it('keeps the tabs and the month while the next month loads', async () => {
    let releaseApril = () => {};
    const aprilHeld = new Promise<void>((resolve) => {
      releaseApril = resolve;
    });
    const { client, db } = mockApi([
      http.get('*/v1/leave/calendar', async ({ request }) => {
        if (new URL(request.url).searchParams.get('from') === '2027-04-01') await aprilHeld;
      }),
    ]);
    threeOnTheTenth(db);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Leave in March 2027' });
    await user.click(screen.getByRole('button', { name: 'Next month' }));
    expect(screen.getByRole('heading', { level: 2, name: 'April 2027' })).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Month' })).toHaveAttribute('aria-selected', 'true');
    // Nothing of March stands under April's name.
    expect(screen.queryByRole('table')).toBeNull();
    releaseApril();
    expect(await screen.findByText('Nobody is off')).toBeInTheDocument();
  });
});

describe('the days a leave counts (o-S5-4)', () => {
  it.each([
    ['en', 'Off: approved', /: inside Annual leave, Approved, not counted as a day of leave$/, 'Legend', '–Inside a leave but not counted: a rest day or a holiday'],
    ['ar', 'العدد: إجازة معتمدة', /: ضمن إجازة سنوية، معتمدة، ولا يُحسب يوم إجازة$/, 'دليل الألوان', '–داخل الإجازة ولا يُحسب منها: يوم راحة أو عطلة'],
  ] as const)('a leave over a weekend does not count the person as off on the rest days (%s)', async (locale, approvedRow, insideWords, legendName, legendText) => {
    const { client, db } = mockApi();
    // Thursday 11 to Monday 15 March 2027: Friday 12 and Saturday 13 are not counted by the leave.
    seed(db, db.employees[1]!.id, 'ANNUAL', day(11), day(15), 'APPROVED');
    renderScreen(<TeamCalendarPage />, { client, locale });
    expect((await counterRow(approvedRow)).slice(9, 16)).toEqual(['', '1', '', '', '1', '1', '']);
    // The two rest days read as inside the leave: a lighter mark, an outline without the fill of a day off.
    const inside = screen.getAllByText(insideWords);
    expect(inside).toHaveLength(2);
    for (const words of inside) {
      const cell = words.parentElement!;
      expect(cell.querySelector('[aria-hidden="true"]')!.textContent).toBe('–');
      expect(cell).toHaveClass('border-success-border');
      expect(cell).not.toHaveClass('bg-success-bg');
    }
    const legend = within(screen.getByRole('list', { name: legendName }));
    expect(legend.getAllByRole('listitem').map((item) => item.textContent)).toContain(legendText);
  });

  it('counts first to last date when the counted dates were not kept', async () => {
    const { client, db } = mockApi();
    seed(db, db.employees[1]!.id, 'ANNUAL', day(11), day(15), 'APPROVED');
    db.withoutCountedDates = new Set([db.requests[0]!.id]);
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect((await counterRow('Off: approved')).slice(9, 16)).toEqual(['', '1', '1', '1', '1', '1', '']);
    expect(screen.queryByText(/not counted as a day of leave/)).toBeNull();
  });

  it('two people overlap only on days that count for both', async () => {
    const { client, db } = mockApi();
    const [a, b] = db.employees.slice(1, 3);
    // Both hold Thursday to Monday; a's leave counts working days, b's every day (an unpaid leave).
    seed(db, a!.id, 'ANNUAL', day(11), day(15), 'APPROVED');
    seed(db, b!.id, 'UNPAID', day(11), day(15), 'PENDING');
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect((await counterRow('Off: approved')).slice(10, 15)).toEqual(['1', '', '', '1', '1']);
    expect((await counterRow('Off: waiting for approval')).slice(10, 15)).toEqual(['1', '1', '1', '1', '1']);
    await user.click(screen.getByRole('tab', { name: 'Overlap' }));
    const panel = within(screen.getByRole('tabpanel', { name: 'Overlap' }));
    // Thursday, then Sunday and Monday: the weekend between them is a day off for b only.
    expect(panel.getAllByRole('heading', { level: 3 })).toHaveLength(2);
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
    // u887-2: the group's date stands once; a person's own dates only when they differ from it (a: 8 to 10, b: 10 to 11).
    const shown = (n: number) => formatCivilDate(day(n), { locale: 'en', ...DEFAULT_DATE_DISPLAY_SETTINGS });
    const line = (person: typeof a) => within(card.getByText(person.full_name_en!).closest('li')!);
    expect(spans[0]).toHaveTextContent(shown(10));
    expect(line(a).getByText(`${shown(8)} to ${shown(10)}`)).toBeInTheDocument();
    expect(line(b).getByText(`${shown(10)} to ${shown(11)}`)).toBeInTheDocument();
    expect(line(c).queryByText(shown(10))).toBeNull();
    expect(card.getAllByText(shown(10), { exact: false })).toHaveLength(3);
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
      http.get('*/v1/leave/calendar', () => failed(403, 'FORBIDDEN')),
    ]);
    renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
    expect(screen.queryByRole('tab')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Next month' })).toBeNull();
  });

  it('a month that does not load keeps the way to another month, and can be tried again', async () => {
    let fail = true;
    const { client, db } = mockApi([http.get('*/v1/leave/calendar', () => (fail ? failed(500, 'INTERNAL') : undefined))]);
    threeOnTheTenth(db);
    const { user } = renderScreen(<TeamCalendarPage />, { client, locale: 'en' });
    const retry = await screen.findByRole('button', { name: 'Try again' });
    expect(screen.getByRole('button', { name: 'Next month' })).toBeInTheDocument();
    expect(screen.queryByRole('tab')).toBeNull();
    fail = false;
    await user.click(retry);
    expect(await screen.findByRole('table', { name: 'Leave in March 2027' })).toBeInTheDocument();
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
