import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { DayPart, LeaveRequest } from './leaveTypes';
import { monthDays } from './leaveModel';
import {
  type CalendarLeave,
  DEFAULT_CALENDAR_VIEW,
  calendarViewKey,
  countsOn,
  dayCounts,
  holds,
  leavesOn,
  loadCalendarView,
  overlapOn,
  overlapSpans,
  partsOf,
  saveCalendarView,
} from './teamCalendarModel';

/** Team calendar counters, overlaps and the kept view (T-0254 S5). People are letters; no real data. */

let next = 0;
function leave(employee: string, start: string, end: string, status: LeaveRequest['status'] = 'APPROVED', part?: DayPart, counted?: string[]): CalendarLeave {
  next += 1;
  return {
    request_id: `r${String(next).padStart(3, '0')}`,
    employee: { id: employee },
    start_date: start,
    end_date: end,
    status,
    ...(counted ? { counted_dates: counted } : {}),
    ...(part ? { half_day: { day_part: part, start_time: '08:00', end_time: '12:00', starts_next_day: false, ends_next_day: false } } : {}),
  };
}

const MARCH = monthDays('2027-03');
const who = (leaves: readonly CalendarLeave[]) => leaves.map((one) => one.employee.id).sort();

beforeEach(() => {
  next = 0;
  window.localStorage.clear();
});

describe('who is off on a day', () => {
  it('holds the first and the last date, and nothing outside them', () => {
    const request = leave('a', '2027-03-10', '2027-03-12');
    expect(leavesOn([request], '2027-03-09')).toEqual([]);
    expect(leavesOn([request], '2027-03-10')).toEqual([request]);
    expect(leavesOn([request], '2027-03-12')).toEqual([request]);
    expect(leavesOn([request], '2027-03-13')).toEqual([]);
  });

  it('leaves out rejected and cancelled requests', () => {
    const requests = [leave('a', '2027-03-10', '2027-03-10', 'REJECTED'), leave('b', '2027-03-10', '2027-03-10', 'CANCELLED')];
    expect(leavesOn(requests, '2027-03-10')).toEqual([]);
  });

  it('a half-day leave takes its half, a leave of whole days both', () => {
    expect(partsOf(leave('a', '2027-03-10', '2027-03-10', 'APPROVED', 'SECOND_HALF'))).toEqual(['SECOND_HALF']);
    expect(partsOf(leave('a', '2027-03-10', '2027-03-11'))).toEqual(['FIRST_HALF', 'SECOND_HALF']);
    expect(partsOf({ half_day: null })).toEqual(['FIRST_HALF', 'SECOND_HALF']);
  });
});

describe('the days a leave counts (o-S5-4)', () => {
  // Thursday 11 to Monday 15 March 2027; Friday 12 and Saturday 13 are this person's rest days.
  const counted = ['2027-03-11', '2027-03-14', '2027-03-15'];
  const overWeekend = () => leave('a', '2027-03-11', '2027-03-15', 'APPROVED', undefined, counted);

  it('holds every date from the first to the last, and counts only the counted ones', () => {
    const one = overWeekend();
    expect(['2027-03-10', '2027-03-11', '2027-03-12', '2027-03-13', '2027-03-14', '2027-03-15', '2027-03-16'].map((day) => [holds(one, day), countsOn(one, day)])).toEqual([
      [false, false],
      [true, true],
      [true, false],
      [true, false],
      [true, true],
      [true, true],
      [false, false],
    ]);
  });

  it('falls back to first-to-last date when the counted dates were not kept', () => {
    const old = leave('a', '2027-03-11', '2027-03-15');
    const sentNull = { ...old, counted_dates: null };
    for (const one of [old, sentNull]) expect(countsOn(one, '2027-03-12')).toBe(true);
  });

  it('nobody is off by a leave on his own rest day: the counters skip it', () => {
    const counts = dayCounts([overWeekend(), leave('b', '2027-03-12', '2027-03-12', 'PENDING')], MARCH);
    expect(['2027-03-11', '2027-03-12', '2027-03-13', '2027-03-14'].map((day) => counts.get(day))).toEqual([
      { approved: 1, pending: 0 },
      { approved: 0, pending: 1 },
      { approved: 0, pending: 0 },
      { approved: 1, pending: 0 },
    ]);
  });

  it('two people overlap only on days that count for both', () => {
    // b works on Friday and Saturday (a six-day roster): his leave counts them, a's does not.
    const a = overWeekend();
    const b = leave('b', '2027-03-11', '2027-03-15', 'PENDING', undefined, ['2027-03-11', '2027-03-12', '2027-03-13', '2027-03-14', '2027-03-15']);
    expect(overlapOn([a, b], '2027-03-12')).toEqual([]);
    expect(overlapOn([a, b], '2027-03-14')).toEqual([a, b]);
    expect(overlapSpans([a, b], MARCH).map((span) => [span.from, span.to])).toEqual([
      ['2027-03-11', '2027-03-11'],
      ['2027-03-14', '2027-03-15'],
    ]);
  });

  it('a leave that counts no date at all makes nobody off', () => {
    expect(leavesOn([leave('a', '2027-03-12', '2027-03-13', 'APPROVED', undefined, [])], '2027-03-12')).toEqual([]);
  });
});

describe('counters per day', () => {
  it('counts people, approved and pending apart', () => {
    const counts = dayCounts(
      [leave('a', '2027-03-10', '2027-03-11'), leave('b', '2027-03-11', '2027-03-12'), leave('c', '2027-03-11', '2027-03-11', 'PENDING')],
      MARCH,
    );
    expect(counts.get('2027-03-09')).toEqual({ approved: 0, pending: 0 });
    expect(counts.get('2027-03-10')).toEqual({ approved: 1, pending: 0 });
    expect(counts.get('2027-03-11')).toEqual({ approved: 2, pending: 1 });
    expect(counts.get('2027-03-12')).toEqual({ approved: 1, pending: 0 });
    expect(counts.size).toBe(31);
  });

  it('counts a person once a day: two halves, or an approved and a pending leave, are one person (approved)', () => {
    const day = '2027-03-10';
    const counts = dayCounts(
      [leave('a', day, day, 'APPROVED', 'FIRST_HALF'), leave('a', day, day, 'PENDING', 'SECOND_HALF'), leave('b', day, day, 'PENDING', 'FIRST_HALF')],
      [day],
    );
    expect(counts.get(day)).toEqual({ approved: 1, pending: 1 });
  });

  it('counts a leave that crosses the month only on the days inside it', () => {
    const counts = dayCounts([leave('a', '2027-02-25', '2027-03-02'), leave('b', '2027-03-30', '2027-04-04', 'PENDING')], MARCH);
    expect(counts.get('2027-03-01')).toEqual({ approved: 1, pending: 0 });
    expect(counts.get('2027-03-02')).toEqual({ approved: 1, pending: 0 });
    expect(counts.get('2027-03-03')).toEqual({ approved: 0, pending: 0 });
    expect(counts.get('2027-03-31')).toEqual({ approved: 0, pending: 1 });
    expect(counts.has('2027-04-01')).toBe(false);
  });

  it('never counts rejected or cancelled leave', () => {
    const day = '2027-03-10';
    expect(dayCounts([leave('a', day, day, 'REJECTED'), leave('b', day, day, 'CANCELLED')], [day]).get(day)).toEqual({ approved: 0, pending: 0 });
  });
});

describe('overlap on one day', () => {
  const day = '2027-03-10';

  it('one person alone is no overlap, also with two requests of his own', () => {
    expect(overlapOn([leave('a', day, day)], day)).toEqual([]);
    expect(overlapOn([leave('a', day, day, 'APPROVED', 'FIRST_HALF'), leave('a', day, day, 'PENDING', 'FIRST_HALF')], day)).toEqual([]);
  });

  it('two people off the whole day overlap, approved or pending', () => {
    const requests = [leave('a', day, day), leave('b', '2027-03-08', '2027-03-15', 'PENDING')];
    expect(overlapOn(requests, day)).toEqual(requests);
  });

  it('the first half of one and the second half of another do not overlap', () => {
    expect(overlapOn([leave('a', day, day, 'APPROVED', 'FIRST_HALF'), leave('b', day, day, 'APPROVED', 'SECOND_HALF')], day)).toEqual([]);
  });

  it('the same half of two people overlaps', () => {
    const requests = [leave('a', day, day, 'APPROVED', 'SECOND_HALF'), leave('b', day, day, 'PENDING', 'SECOND_HALF')];
    expect(overlapOn(requests, day)).toEqual(requests);
  });

  it('a half overlaps with a whole day', () => {
    const requests = [leave('a', day, day, 'APPROVED', 'FIRST_HALF'), leave('b', '2027-03-09', '2027-03-11')];
    expect(overlapOn(requests, day)).toEqual(requests);
  });

  it('lists only the people of a shared half', () => {
    // a and b share the first half; c is alone in the second.
    const requests = [leave('a', day, day, 'APPROVED', 'FIRST_HALF'), leave('b', day, day, 'APPROVED', 'FIRST_HALF'), leave('c', day, day, 'APPROVED', 'SECOND_HALF')];
    expect(who(overlapOn(requests, day))).toEqual(['a', 'b']);
  });

  it('a whole day joins two people who hold different halves', () => {
    const requests = [leave('a', day, day, 'APPROVED', 'FIRST_HALF'), leave('b', day, day, 'APPROVED', 'SECOND_HALF'), leave('c', day, day, 'PENDING')];
    expect(who(overlapOn(requests, day))).toEqual(['a', 'b', 'c']);
  });

  it('rejected and cancelled leave never makes an overlap', () => {
    expect(overlapOn([leave('a', day, day), leave('b', day, day, 'REJECTED'), leave('c', day, day, 'CANCELLED')], day)).toEqual([]);
  });
});

describe('overlap spans of a month', () => {
  it('is empty when nobody overlaps', () => {
    expect(overlapSpans([leave('a', '2027-03-01', '2027-03-05'), leave('b', '2027-03-06', '2027-03-09')], MARCH)).toEqual([]);
  });

  it('joins the days in a row with the same leaves; a meeting on one edge day is one day', () => {
    const a = leave('a', '2027-03-08', '2027-03-12');
    const b = leave('b', '2027-03-10', '2027-03-20', 'PENDING');
    const c = leave('c', '2027-03-20', '2027-03-22');
    const spans = overlapSpans([a, b, c], MARCH);
    expect(spans).toEqual([
      { from: '2027-03-10', to: '2027-03-12', leaves: [a, b], people: 2 },
      { from: '2027-03-20', to: '2027-03-20', leaves: [b, c], people: 2 },
    ]);
  });

  it('starts a new span when somebody joins or leaves', () => {
    const a = leave('a', '2027-03-08', '2027-03-12');
    const b = leave('b', '2027-03-08', '2027-03-12');
    const c = leave('c', '2027-03-10', '2027-03-10', 'PENDING', 'FIRST_HALF');
    const spans = overlapSpans([a, b, c], MARCH);
    expect(spans.map((span) => [span.from, span.to, span.people])).toEqual([
      ['2027-03-08', '2027-03-09', 2],
      ['2027-03-10', '2027-03-10', 3],
      ['2027-03-11', '2027-03-12', 2],
    ]);
  });

  it('the same two leaves after a day without overlap are two spans', () => {
    const day1 = '2027-03-10';
    const day2 = '2027-03-12';
    const a = leave('a', day1, day2);
    const spans = overlapSpans([a, leave('b', day1, day1), leave('b', day2, day2)], MARCH);
    expect(spans.map((span) => [span.from, span.to])).toEqual([
      [day1, day1],
      [day2, day2],
    ]);
  });

  it('cuts a span at the first and the last day of the month', () => {
    const a = leave('a', '2027-02-20', '2027-03-03');
    const b = leave('b', '2027-02-27', '2027-03-02');
    const c = leave('c', '2027-03-30', '2027-04-10');
    const d = leave('d', '2027-03-31', '2027-04-02', 'PENDING');
    expect(overlapSpans([a, b, c, d], MARCH).map((span) => [span.from, span.to])).toEqual([
      ['2027-03-01', '2027-03-02'],
      ['2027-03-31', '2027-03-31'],
    ]);
    // The overlap that ended in February is not in March; February of a common year ends on the 28th.
    expect(overlapSpans([a, b], monthDays('2027-02')).map((span) => [span.from, span.to])).toEqual([['2027-02-27', '2027-02-28']]);
  });

  it('counts people, not requests: the two halves of one person against a whole day are two people', () => {
    const day = '2027-03-10';
    const spans = overlapSpans([leave('a', day, day, 'APPROVED', 'FIRST_HALF'), leave('a', day, day, 'PENDING', 'SECOND_HALF'), leave('b', day, day)], MARCH);
    expect(spans).toHaveLength(1);
    expect(spans[0]!.leaves).toHaveLength(3);
    expect(spans[0]!.people).toBe(2);
  });
});

describe('the kept view', () => {
  const WHO = 'membership-1';

  it('is the standard one when nothing was stored, and for nobody in particular', () => {
    expect(loadCalendarView(WHO)).toEqual(DEFAULT_CALENDAR_VIEW);
    saveCalendarView(undefined, { tab: 'overlap' });
    expect(window.localStorage.length).toBe(0);
    expect(loadCalendarView(undefined)).toEqual(DEFAULT_CALENDAR_VIEW);
  });

  it('comes back for the same person, and not for another', () => {
    saveCalendarView(WHO, { tab: 'overlap' });
    expect(loadCalendarView(WHO)).toEqual({ tab: 'overlap' });
    expect(loadCalendarView('membership-2')).toEqual(DEFAULT_CALENDAR_VIEW);
    expect(window.localStorage.getItem(calendarViewKey(WHO))).toBe('{"tab":"overlap"}');
  });

  it.each(['{not json', '"overlap"', 'null', '[]', '{"tab":"weeks"}', '{"tab":7}', ''])('falls back to the standard view on stored %j', (stored) => {
    window.localStorage.setItem(calendarViewKey(WHO), stored);
    expect(loadCalendarView(WHO)).toEqual(DEFAULT_CALENDAR_VIEW);
  });

  it('works without storage: nothing is thrown, the standard view is read', () => {
    const blocked = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked');
    });
    const full = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('full');
    });
    expect(loadCalendarView(WHO)).toEqual(DEFAULT_CALENDAR_VIEW);
    expect(() => saveCalendarView(WHO, { tab: 'overlap' })).not.toThrow();
    blocked.mockRestore();
    full.mockRestore();
  });
});
