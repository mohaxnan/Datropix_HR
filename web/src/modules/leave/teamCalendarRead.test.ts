import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it } from 'vitest';
import { callApi } from '@/lib/apiResult';
import { type LeaveDb, createLeaveDb, createLeaveHandlers, maskLeave, seed } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { leaveApi } from './leaveApi';
import { CALENDAR_MAX_PAGES, CALENDAR_PAGE, readLeaveCalendar } from './useLeaveCalendar';

/**
 * The calendar read of the team calendar (T-0254 S5): the mock answers like `leave::team_calendar` (reach, masking,
 * paging, the range refusals), and `readLeaveCalendar` follows the pages to the end. Synthetic people only.
 */

const FROM = '2027-03-01';
const TO = '2027-03-31';
const day = (n: number) => `2027-03-${String(n).padStart(2, '0')}`;

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db: LeaveDb = createLeaveDb({ employees: people.employees, halfDays: true, withRequests: false });
  const calls: URL[] = [];
  // Sees every calendar call and lets it through to the handlers after it.
  const spy = http.get('*/v1/leave/calendar', ({ request }) => {
    calls.push(new URL(request.url));
  });
  const client = createMockApiClient([spy, ...extra, ...createLeaveHandlers(db)]);
  return { client, db, calls };
}

/** `count` single-day leaves in March 2027, spread over the seven colleagues of the signed-in employee. */
function seedMany(db: LeaveDb, count: number) {
  for (let i = 0; i < count; i += 1) {
    seed(db, db.employees[1 + (i % 7)]!.id, 'UNPAID', day(1 + (i % 28)), day(1 + (i % 28)), i % 3 === 0 ? 'PENDING' : 'APPROVED');
  }
}

async function page(client: ReturnType<typeof mockApi>['client'], query: Partial<Parameters<typeof leaveApi.calendar>[1]> = {}) {
  const outcome = await callApi(() => leaveApi.calendar(client, { from: FROM, to: TO, ...query }));
  if (!outcome.ok) throw new Error(`calendar refused: ${JSON.stringify(outcome.failure)}`);
  return outcome.data;
}

async function refusal(client: ReturnType<typeof mockApi>['client'], query: Parameters<typeof leaveApi.calendar>[1]) {
  const outcome = await callApi(() => leaveApi.calendar(client, query));
  if (outcome.ok) throw new Error('the calendar answered');
  return { kind: outcome.failure.kind, code: outcome.failure.code, details: outcome.failure.details };
}

describe('the mock calendar: reach', () => {
  /** Leave of me, of two of my team, and of two people of another manager. */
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
  const people = (items: Array<{ employee: { id: string } }>) => [...new Set(items.map((item) => item.employee.id))].sort();

  it('a company-wide reader gets everybody', async () => {
    const { client, db } = twoTeams();
    expect(people((await page(client)).items)).toEqual(db.employees.slice(0, 5).map((e) => e.id).sort());
  });

  it('a manager gets his team and himself, and nobody of another team', async () => {
    const { client, db, me, mine1, mine2, otherManager, theirs } = twoTeams();
    db.calendarReach = 'TEAM';
    const answer = await page(client);
    expect(people(answer.items)).toEqual([me.id, mine1.id, mine2.id].sort());
    expect(people(answer.items)).not.toContain(otherManager.id);
    expect(people(answer.items)).not.toContain(theirs.id);
    expect(answer.page).toEqual({ has_more: false, next_cursor: null });
  });

  it('an employee gets only himself', async () => {
    const { client, db, mine1 } = twoTeams();
    db.calendarReach = 'SELF';
    db.me = mine1.id;
    expect(people((await page(client)).items)).toEqual([mine1.id]);
  });

  it('somebody without the permission is refused', async () => {
    const { client, db } = twoTeams();
    db.calendarReach = 'NONE';
    expect(await refusal(client, { from: FROM, to: TO })).toMatchObject({ kind: 'denied', code: 'FORBIDDEN' });
  });
});

describe('the mock calendar: what an entry says', () => {
  it('sends the person, the type by name, the dates, the counted dates and the days; nothing else', async () => {
    const { client, db } = mockApi();
    const person = db.employees[1]!;
    // Thursday 11 to Monday 15 March 2027: Friday and Saturday are not counted by a working-day type.
    seed(db, person.id, 'ANNUAL', day(11), day(15), 'APPROVED');
    const [entry] = (await page(client)).items;
    expect(entry).toEqual({
      request_id: db.requests[0]!.id,
      employee: { id: person.id, employee_code: person.employee_code, full_name_ar: person.full_name_ar, full_name_en: person.full_name_en },
      leave_type_code: 'ANNUAL',
      leave_type_name_ar: 'إجازة سنوية',
      leave_type_name_en: 'Annual leave',
      start_date: day(11),
      end_date: day(15),
      counted_dates: [day(11), day(14), day(15)],
      days_x100: 300,
      status: 'APPROVED',
    });
  });

  it('leaves the counted dates out for a request sent before they were kept, and sends the half of a half day', async () => {
    const { client, db } = mockApi();
    seed(db, db.employees[1]!.id, 'ANNUAL', day(11), day(15), 'APPROVED');
    seed(db, db.employees[2]!.id, 'ANNUAL', day(16), day(16), 'PENDING', undefined, 'SECOND_HALF');
    db.withoutCountedDates = new Set([db.requests[0]!.id]);
    const [old, half] = (await page(client)).items;
    expect(old).not.toHaveProperty('counted_dates');
    expect(old).not.toHaveProperty('half_day');
    expect(half).toMatchObject({ counted_dates: [day(16)], days_x100: 50, half_day: { day_part: 'SECOND_HALF', start_time: '12:00', end_time: '16:00' } });
  });

  it('masks a private type outside its circle, and not for the employee herself or a reader of the papers', async () => {
    const { client, db } = mockApi();
    const person = db.employees[1]!;
    seed(db, person.id, 'IDDAH', day(8), day(20), 'APPROVED');
    const masked = { leave_type_code: 'private', leave_type_name_ar: 'إجازة', leave_type_name_en: 'Leave' };
    const [outside] = (await page(client)).items;
    expect(outside).toMatchObject({ ...masked, start_date: day(8), end_date: day(20), days_x100: 1300 });
    expect(JSON.stringify(outside)).not.toMatch(/iddah|عدة/i);

    db.opensPapers = true;
    expect((await page(client)).items[0]).toMatchObject({ leave_type_code: 'IDDAH', leave_type_name_en: 'Iddah leave (4 months and 10 days)' });
    db.opensPapers = false;
    db.me = person.id;
    expect((await page(client)).items[0]).toMatchObject({ leave_type_code: 'IDDAH' });
  });

  it('keeps a request masked by the test helper masked', async () => {
    const { client, db } = mockApi();
    seed(db, db.employees[1]!.id, 'SICK', day(8), day(9), 'APPROVED');
    maskLeave(db, db.requests[0]!.id);
    expect((await page(client)).items[0]).toMatchObject({ leave_type_code: 'private', leave_type_name_ar: 'إجازة', leave_type_name_en: 'Leave' });
  });

  it('takes what touches the range, and only pending and approved leave', async () => {
    const { client, db } = mockApi();
    const [, a, b, c, d, e] = db.employees;
    seed(db, a!.id, 'UNPAID', '2027-02-20', day(1), 'APPROVED');
    seed(db, b!.id, 'UNPAID', day(31), '2027-04-10', 'PENDING');
    seed(db, c!.id, 'UNPAID', '2027-02-20', '2027-02-28', 'APPROVED');
    seed(db, d!.id, 'UNPAID', day(10), day(11), 'REJECTED');
    seed(db, e!.id, 'UNPAID', day(10), day(11), 'CANCELLED');
    const answer = await page(client);
    // Earliest start first; the dates are the leave's own, also outside the range.
    expect(answer.items.map((item) => [item.employee.id, item.start_date, item.end_date])).toEqual([
      [a!.id, '2027-02-20', day(1)],
      [b!.id, day(31), '2027-04-10'],
    ]);
  });
});

describe('the mock calendar: range and pages', () => {
  it('refuses a range that ends before it starts, and one longer than 62 days', async () => {
    const { client } = mockApi();
    const invalid = (field: string, code: string) => ({ kind: 'error', code: 'VALIDATION_FAILED', details: [{ field, code }] });
    expect(await refusal(client, { from: day(10), to: day(9) })).toEqual(invalid('to', 'BEFORE_FROM'));
    // 1 March to 1 May is 62 days, first and last included; one more is too long.
    expect((await callApi(() => leaveApi.calendar(client, { from: FROM, to: '2027-05-01' }))).ok).toBe(true);
    expect(await refusal(client, { from: FROM, to: '2027-05-02' })).toEqual(invalid('to', 'RANGE_TOO_LONG'));
    expect(await refusal(client, { from: FROM, to: TO, limit: 201 })).toEqual(invalid('limit', 'OUT_OF_RANGE'));
    expect(await refusal(client, { from: FROM, to: TO, cursor: 'nowhere' })).toEqual(invalid('cursor', 'INVALID_VALUE'));
  });

  it('checks the range before the permission, like the server', async () => {
    const { client, db } = mockApi();
    db.calendarReach = 'NONE';
    expect(await refusal(client, { from: day(10), to: day(9) })).toMatchObject({ code: 'VALIDATION_FAILED' });
  });

  it('pages without a gap and without a repeat, earliest start first', async () => {
    const { client, db } = mockApi();
    seedMany(db, 23);
    const seen: string[] = [];
    let cursor: string | undefined;
    let pages = 0;
    do {
      const answer = await page(client, { limit: 5, cursor });
      seen.push(...answer.items.map((item) => item.request_id));
      cursor = answer.page.next_cursor ?? undefined;
      expect(answer.page.has_more).toBe(cursor !== undefined);
      pages += 1;
    } while (cursor);
    expect(pages).toBe(5);
    expect(new Set(seen).size).toBe(23);
    const starts = seen.map((id) => db.requests.find((r) => r.id === id)!.start_date);
    expect(starts).toEqual([...starts].sort());
  });
});

describe('reading a month to the end', () => {
  it('follows the pages until the server says there is no more', async () => {
    const { client, db, calls } = mockApi();
    seedMany(db, CALENDAR_PAGE * 2 + 5);
    const month = await readLeaveCalendar(client, FROM, TO);
    expect(month).toMatchObject({ status: 'ready', stopped: null });
    expect(month.status === 'ready' && month.items).toHaveLength(CALENDAR_PAGE * 2 + 5);
    expect(calls.map((url) => [url.searchParams.get('from'), url.searchParams.get('to'), url.searchParams.get('limit'), url.searchParams.has('cursor')])).toEqual([
      [FROM, TO, String(CALENDAR_PAGE), false],
      [FROM, TO, String(CALENDAR_PAGE), true],
      [FROM, TO, String(CALENDAR_PAGE), true],
    ]);
  });

  it('a first page that fails is a failure', async () => {
    const { client } = mockApi([http.get('*/v1/leave/calendar', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'FORBIDDEN', request_id: null, details: [] } }, { status: 403 }))]);
    expect(await readLeaveCalendar(client, FROM, TO)).toMatchObject({ status: 'failed', failure: { kind: 'denied' } });
  });

  it('a later page that fails leaves a part, said as stopped, never a whole month', async () => {
    const { client, db } = mockApi([
      http.get('*/v1/leave/calendar', ({ request }) =>
        new URL(request.url).searchParams.has('cursor') ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'INTERNAL', request_id: null, details: [] } }, { status: 500 }) : undefined,
      ),
    ]);
    seedMany(db, CALENDAR_PAGE + 5);
    const month = await readLeaveCalendar(client, FROM, TO);
    expect(month).toMatchObject({ status: 'ready', stopped: 'FAILED' });
    expect(month.status === 'ready' && month.items).toHaveLength(CALENDAR_PAGE);
  });

  it('stops at the bound when the pages never end', async () => {
    let n = 0;
    const { client, calls } = mockApi([
      http.get('*/v1/leave/calendar', () => {
        n += 1;
        return HttpResponse.json({ items: [], page: { has_more: true, next_cursor: `2027-03-01_${String(n).padStart(32, '0')}` } });
      }),
    ]);
    expect(await readLeaveCalendar(client, FROM, TO)).toMatchObject({ status: 'ready', stopped: 'LIMIT' });
    expect(calls).toHaveLength(CALENDAR_MAX_PAGES);
  });

  it('"more follows" without a cursor is a part too', async () => {
    const { client, calls } = mockApi([http.get('*/v1/leave/calendar', () => HttpResponse.json({ items: [], page: { has_more: true, next_cursor: null } }))]);
    expect(await readLeaveCalendar(client, FROM, TO)).toMatchObject({ status: 'ready', stopped: 'FAILED' });
    expect(calls).toHaveLength(1);
  });

  it('asks for no further page once the reader left the month', async () => {
    const { client, db, calls } = mockApi();
    seedMany(db, CALENDAR_PAGE + 5);
    let wanted = true;
    const reading = readLeaveCalendar(client, FROM, TO, () => {
      const go = wanted;
      wanted = false;
      return go;
    });
    await reading;
    expect(calls).toHaveLength(1);
  });

  it('keeps a leave once when it moved between two pages', async () => {
    const { client, db } = mockApi();
    seedMany(db, 3);
    const first = await page(client);
    const twice = createMockApiClient([
      http.get('*/v1/leave/calendar', ({ request }) =>
        HttpResponse.json(
          new URL(request.url).searchParams.has('cursor')
            ? { items: first.items, page: { has_more: false, next_cursor: null } }
            : { items: first.items.slice(0, 2), page: { has_more: true, next_cursor: 'next' } },
        ),
      ),
    ]);
    const month = await readLeaveCalendar(twice, FROM, TO);
    expect(month.status === 'ready' && month.items.map((item) => item.request_id).sort()).toEqual(first.items.map((item) => item.request_id).sort());
  });
});
