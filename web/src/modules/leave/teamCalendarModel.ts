import { DAY_PARTS } from './halfDayModel';
import type { DayPart, LeaveCalendarEntry, LeaveRequest } from './leaveTypes';

/**
 * Team calendar, T-0254 S5: the counters under the month and the overlap tab. Everything here is counted from the
 * leave the calendar read (`GET /v1/leave/calendar`) sent to this reader and from nothing else: nobody is added,
 * guessed or named beyond it.
 */

/** What the counting needs of a calendar entry. */
export type CalendarLeave = Pick<LeaveCalendarEntry, 'request_id' | 'start_date' | 'end_date' | 'counted_dates' | 'half_day' | 'status'> & {
  employee: Pick<LeaveCalendarEntry['employee'], 'id'>;
};

const SHOWN: ReadonlySet<LeaveRequest['status']> = new Set(['APPROVED', 'PENDING']);

/** The halves of a day a leave takes: one for a half-day leave, both for a leave of whole days. */
export function partsOf(leave: Pick<CalendarLeave, 'half_day'>): readonly DayPart[] {
  return leave.half_day ? [leave.half_day.day_part] : DAY_PARTS;
}

/** `day` lies between the first and the last date of an approved or pending leave (both included). */
export function holds(leave: CalendarLeave, day: string): boolean {
  return SHOWN.has(leave.status) && leave.start_date <= day && leave.end_date >= day;
}

/**
 * The person is off on `day` because of this leave: a date the leave counts (`counted_dates`, kept at submit from the
 * person's own schedule), so a rest day or a holiday inside the leave is not a day off by it. A leave sent before the
 * dates were kept has none: then every day from its first to its last date counts.
 */
export function countsOn(leave: CalendarLeave, day: string): boolean {
  return holds(leave, day) && (!leave.counted_dates || leave.counted_dates.includes(day));
}

/** The approved and pending leaves that count `day`. */
export function leavesOn<L extends CalendarLeave>(leaves: readonly L[], day: string): L[] {
  return leaves.filter((leave) => countsOn(leave, day));
}

/** People off on a day. `pending` = those with no approved leave that day, so the two add up to everyone counted. */
export interface DayCount {
  approved: number;
  pending: number;
}

/**
 * How many people are off on each of `days`. A person counts once a day, also with two leaves (the two halves) or
 * with half a day only; somebody with an approved and a pending leave on the same day counts as approved (the screen
 * says so under the counters, u887-1).
 */
export function dayCounts(leaves: readonly CalendarLeave[], days: readonly string[]): Map<string, DayCount> {
  const counts = new Map<string, DayCount>();
  for (const day of days) {
    const approved = new Set<string>();
    const everyone = new Set<string>();
    for (const leave of leavesOn(leaves, day)) {
      everyone.add(leave.employee.id);
      if (leave.status === 'APPROVED') approved.add(leave.employee.id);
    }
    counts.set(day, { approved: approved.size, pending: everyone.size - approved.size });
  }
  return counts;
}

/**
 * The leaves of a day that overlap with somebody else's. Two people overlap when they are off in the same half of
 * the day, on a day that counts for both: a first half and a second half do not meet, a half and a whole day do (in
 * that half). A person's own two leaves never overlap with each other. Somebody off in a half nobody shares is not listed.
 */
export function overlapOn<L extends CalendarLeave>(leaves: readonly L[], day: string): L[] {
  const onDay = leavesOn(leaves, day);
  const shared = DAY_PARTS.filter(
    (part) => new Set(onDay.filter((leave) => partsOf(leave).includes(part)).map((leave) => leave.employee.id)).size >= 2,
  );
  return onDay.filter((leave) => partsOf(leave).some((part) => shared.includes(part)));
}

/** One or more days in a row on which the same leaves overlap. */
export interface OverlapSpan<L extends CalendarLeave = CalendarLeave> {
  from: string;
  to: string;
  leaves: L[];
  /** How many different people the leaves belong to (two or more). */
  people: number;
}

/**
 * The overlaps of `days` (the dates of one month, in order): a run of days with exactly the same overlapping leaves
 * is one span. Leaves that start before the month or end after it are cut at its first and last day; a day that does
 * not count for the people of a span (their rest day inside the leave) ends it.
 */
export function overlapSpans<L extends CalendarLeave>(leaves: readonly L[], days: readonly string[]): OverlapSpan<L>[] {
  const spans: OverlapSpan<L>[] = [];
  let openKey = '';
  for (const day of days) {
    const found = overlapOn(leaves, day);
    const key = found
      .map((leave) => leave.request_id)
      .sort()
      .join(' ');
    const open = spans[spans.length - 1];
    if (found.length > 0 && open && key === openKey) open.to = day;
    else if (found.length > 0) spans.push({ from: day, to: day, leaves: found, people: new Set(found.map((leave) => leave.employee.id)).size });
    // A day without an overlap ends the run, so the same leaves after a gap start a new span.
    openKey = key;
  }
  return spans;
}

// --- the reader's view, kept in this browser ---------------------------------------------------------

export const CALENDAR_TABS = ['month', 'overlap'] as const;
export type CalendarTab = (typeof CALENDAR_TABS)[number];

/** The month is not part of it: somebody who comes back expects today's month, not the one he left. */
export interface CalendarView {
  tab: CalendarTab;
}

export const DEFAULT_CALENDAR_VIEW: CalendarView = { tab: 'month' };

/** `who` is the membership: one person in one company. */
export const calendarViewKey = (who: string) => `datropix.leave.calendar.${who}`;

/**
 * The view this person left in this browser; the standard one for nobody in particular, when nothing was stored, or
 * when what was stored cannot be read (broken text, an unknown tab). Only the tab's name is stored. Storage may be blocked.
 */
export function loadCalendarView(who: string | undefined): CalendarView {
  if (!who) return DEFAULT_CALENDAR_VIEW;
  try {
    const stored = JSON.parse(window.localStorage.getItem(calendarViewKey(who)) ?? 'null') as { tab?: unknown } | null;
    const tab = CALENDAR_TABS.find((known) => known === stored?.tab);
    return tab ? { tab } : DEFAULT_CALENDAR_VIEW;
  } catch {
    return DEFAULT_CALENDAR_VIEW;
  }
}

export function saveCalendarView(who: string | undefined, view: CalendarView): void {
  if (!who) return;
  try {
    window.localStorage.setItem(calendarViewKey(who), JSON.stringify({ tab: view.tab }));
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}
