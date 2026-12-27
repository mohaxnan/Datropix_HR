import { DAY_PARTS } from './halfDayModel';
import type { DayPart, LeaveRequest } from './leaveTypes';

/**
 * Team calendar, T-0254 S5: the counters under the month and the overlap tab. Everything here is counted from the
 * requests the server sent to this reader and from nothing else: nobody is added, guessed or named beyond them.
 */

export type CalendarRequest = Pick<LeaveRequest, 'id' | 'employee_id' | 'start_date' | 'end_date' | 'status' | 'half_day'>;

const SHOWN: ReadonlySet<LeaveRequest['status']> = new Set(['APPROVED', 'PENDING']);

/** The halves of a day a request takes: one for a half-day leave, both for a leave of whole days. */
export function partsOf(request: Pick<LeaveRequest, 'half_day'>): readonly DayPart[] {
  return request.half_day ? [request.half_day.day_part] : DAY_PARTS;
}

/** The approved and pending requests that hold `day` (first and last date included), as the grid marks them. */
export function requestsOn<R extends CalendarRequest>(requests: readonly R[], day: string): R[] {
  return requests.filter((request) => SHOWN.has(request.status) && request.start_date <= day && request.end_date >= day);
}

/** People off on a day. `pending` = those with no approved leave that day, so the two add up to everyone counted. */
export interface DayCount {
  approved: number;
  pending: number;
}

/**
 * How many people are off on each of `days`. A person counts once a day, also with two requests (the two halves) or
 * with half a day only; somebody with an approved and a pending leave on the same day counts as approved.
 */
export function dayCounts(requests: readonly CalendarRequest[], days: readonly string[]): Map<string, DayCount> {
  const counts = new Map<string, DayCount>();
  for (const day of days) {
    const approved = new Set<string>();
    const everyone = new Set<string>();
    for (const request of requestsOn(requests, day)) {
      everyone.add(request.employee_id);
      if (request.status === 'APPROVED') approved.add(request.employee_id);
    }
    counts.set(day, { approved: approved.size, pending: everyone.size - approved.size });
  }
  return counts;
}

/**
 * The requests of a day that overlap with somebody else's. Two people overlap when they are off in the same half of
 * the day: a first half and a second half do not meet, a half and a whole day do (in that half). A person's own two
 * requests never overlap with each other. Somebody off in a half nobody shares is not listed.
 */
export function overlapOn<R extends CalendarRequest>(requests: readonly R[], day: string): R[] {
  const onDay = requestsOn(requests, day);
  const shared = DAY_PARTS.filter(
    (part) => new Set(onDay.filter((request) => partsOf(request).includes(part)).map((request) => request.employee_id)).size >= 2,
  );
  return onDay.filter((request) => partsOf(request).some((part) => shared.includes(part)));
}

/** One or more days in a row on which the same leaves overlap. */
export interface OverlapSpan<R extends CalendarRequest = CalendarRequest> {
  from: string;
  to: string;
  requests: R[];
  /** How many different people the requests belong to (two or more). */
  people: number;
}

/**
 * The overlaps of `days` (the dates of one month, in order): a run of days with exactly the same overlapping leaves
 * is one span. Leaves that start before the month or end after it are cut at its first and last day.
 */
export function overlapSpans<R extends CalendarRequest>(requests: readonly R[], days: readonly string[]): OverlapSpan<R>[] {
  const spans: OverlapSpan<R>[] = [];
  let openKey = '';
  for (const day of days) {
    const found = overlapOn(requests, day);
    const key = found
      .map((request) => request.id)
      .sort()
      .join(' ');
    const open = spans[spans.length - 1];
    if (found.length > 0 && open && key === openKey) open.to = day;
    else if (found.length > 0) spans.push({ from: day, to: day, requests: found, people: new Set(found.map((request) => request.employee_id)).size });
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
