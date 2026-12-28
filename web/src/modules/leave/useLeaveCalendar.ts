import type { ApiClient } from '@datropix/api-client';
import { useCallback, useEffect, useState } from 'react';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { leaveApi } from './leaveApi';
import { monthRange } from './leaveModel';
import type { LeaveCalendarEntry } from './leaveTypes';

/** The largest page the calendar read gives. */
export const CALENDAR_PAGE = 200;
/** The pages one month is followed for: 2,000 leaves. Past that the screen says the month is not complete. */
export const CALENDAR_MAX_PAGES = 10;

/**
 * Why a month is not complete: `LIMIT` = more pages than the screen follows; `FAILED` = a page after the first did
 * not load (what came before it is kept and shown as a part, never as the month).
 */
export type CalendarStop = 'LIMIT' | 'FAILED';

export type CalendarMonth =
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; items: LeaveCalendarEntry[]; stopped: CalendarStop | null };

/**
 * Every page of the calendar between two dates, earliest start first. `wanted` is asked before each further page: a
 * reader who left the month stops the reading. A leave that moved between two pages is kept once.
 */
export async function readLeaveCalendar(
  client: ApiClient,
  from: string,
  to: string,
  wanted: () => boolean = () => true,
): Promise<Exclude<CalendarMonth, { status: 'loading' }>> {
  const items = new Map<string, LeaveCalendarEntry>();
  const part = (stopped: CalendarStop | null) => ({ status: 'ready' as const, items: [...items.values()], stopped });
  let cursor: string | undefined;
  for (let page = 0; page < CALENDAR_MAX_PAGES && wanted(); page += 1) {
    const outcome = await callApi(() => leaveApi.calendar(client, { from, to, limit: CALENDAR_PAGE, cursor }));
    if (!outcome.ok) return page === 0 ? { status: 'failed', failure: outcome.failure } : part('FAILED');
    for (const entry of outcome.data.items) items.set(entry.request_id, entry);
    if (!outcome.data.page.has_more) return part(null);
    // "More follows" without a place to go on from cannot be followed: the month is a part.
    if (!outcome.data.page.next_cursor) return part('FAILED');
    cursor = outcome.data.page.next_cursor;
  }
  return part('LIMIT');
}

/**
 * The leave of one `YYYY-MM` month for the team calendar. The answer belongs to the month (and the client) it was
 * read for: after a change of month the state is `loading` at once, and pages of the month left behind are dropped,
 * so two months never mix. `seen` = some month was read before, so the reader is known to be allowed.
 */
export function useLeaveCalendar(client: ApiClient, month: string) {
  const [attempt, setAttempt] = useState(0);
  const [read, setRead] = useState<{ client: ApiClient; month: string; attempt: number; result: Exclude<CalendarMonth, { status: 'loading' }> } | null>(null);

  useEffect(() => {
    let active = true;
    const { from, to } = monthRange(month);
    void readLeaveCalendar(client, from, to, () => active).then((result) => {
      if (active) setRead({ client, month, attempt, result });
    });
    return () => {
      active = false;
    };
  }, [client, month, attempt]);

  const current = read !== null && read.client === client && read.month === month && read.attempt === attempt;
  const state: CalendarMonth = current ? read.result : { status: 'loading' };
  const reload = useCallback(() => setAttempt((n) => n + 1), []);
  return { state, reload, seen: read?.result.status === 'ready' };
}
