import type { ApiClient } from '@datropix/api-client';
import { type ClientResult, callApi } from '@/lib/apiResult';
import { requestX100 } from './halfDayModel';
import { leaveApi } from './leaveApi';
import type { LeaveRequest } from './leaveTypes';

/**
 * T-0200: the leave of one employee as a history in his file. The server gives his requests newest first, by state
 * only, so every page is read and the grouping, the filters and the totals are counted here, from his requests alone.
 */

/** The largest page the list gives. */
const PAGE = 200;
/** 2,000 requests of one person: past that the screen says that the list is not complete. */
const MAX_PAGES = 10;

export interface LeaveHistory {
  items: LeaveRequest[];
  /** A page after the first did not load, or there are more than are followed: nothing may read as a total. */
  complete: boolean;
}

/** Every request of one employee. Only a first page that fails is a failure; `wanted` stops a reader who has left. */
export async function readLeaveHistory(client: ApiClient, employeeId: string, wanted: () => boolean = () => true): Promise<ClientResult<LeaveHistory>> {
  const first = await leaveApi.listRequests(client, { employee_id: employeeId, limit: PAGE });
  if (!first.data) return { error: first.error, response: first.response };
  // A request that moved between two pages is kept once.
  const items = new Map(first.data.items.map((request) => [request.id, request]));
  let page = first.data.page;
  for (let read = 1; page.has_more && page.next_cursor && read < MAX_PAGES && wanted(); read += 1) {
    const cursor = page.next_cursor;
    const next = await callApi(() => leaveApi.listRequests(client, { employee_id: employeeId, limit: PAGE, cursor }));
    if (!next.ok) break;
    for (const request of next.data.items) items.set(request.id, request);
    page = next.data.page;
  }
  return { data: { items: [...items.values()], complete: !page.has_more }, response: first.response };
}

export const LEAVE_TIMES = ['current', 'planned', 'past', 'closed'] as const;
export type LeaveTime = (typeof LEAVE_TIMES)[number];

/** Where a leave stands today. Refused and cancelled ones are no leave any more, whatever their dates. */
export function timeOf(request: Pick<LeaveRequest, 'status' | 'start_date' | 'end_date'>, today: string): LeaveTime {
  if (request.status === 'REJECTED' || request.status === 'CANCELLED') return 'closed';
  if (request.end_date < today) return 'past';
  return request.start_date > today ? 'planned' : 'current';
}

export interface HistoryFilters {
  /** A Gregorian year, or '' for every year. */
  year: string;
  type: string;
}

const inYear = (request: LeaveRequest, year: string): boolean => request.start_date.slice(0, 4) <= year && request.end_date.slice(0, 4) >= year;

/** A leave over the turn of the year belongs to both years. */
export function filterHistory(items: readonly LeaveRequest[], { year, type }: HistoryFilters): LeaveRequest[] {
  return items.filter((request) => (!year || inYear(request, year)) && (!type || request.leave_type_code === type));
}

/** The years his leave touches, newest first. */
export function yearsOf(items: readonly LeaveRequest[]): string[] {
  const years = new Set<string>();
  for (const request of items) for (let year = Number(request.start_date.slice(0, 4)); year <= Number(request.end_date.slice(0, 4)); year += 1) years.add(String(year));
  return [...years].sort().reverse();
}

/** The codes of the types he asked for, in the order of their last leave. */
export const typesOf = (items: readonly LeaveRequest[]): string[] => [...new Set(items.map((request) => request.leave_type_code))];

/** Of one group: what comes is listed nearest first, what was newest first. */
export function inOrder(items: readonly LeaveRequest[], time: LeaveTime | 'all'): LeaveRequest[] {
  const byStart = (a: LeaveRequest, b: LeaveRequest) => a.start_date.localeCompare(b.start_date) || a.created_at.localeCompare(b.created_at);
  return [...items].sort(time === 'planned' ? byStart : (a, b) => byStart(b, a));
}

/**
 * The days of a leave that fall in `year` ('' = all of them), or null when the server kept no counted dates of a leave
 * over the turn of the year: how it divides is then not known.
 */
export function daysIn(request: LeaveRequest, year: string): number | null {
  const all = requestX100(request);
  if (!year || (request.start_date.slice(0, 4) === year && request.end_date.slice(0, 4) === year)) return all;
  if (!request.counted_dates || request.counted_dates.length * 100 !== all) return null;
  return request.counted_dates.filter((date) => date.startsWith(year)).length * 100;
}

export interface TypeTotal {
  code: string;
  /** Approved and begun: over, or under way. */
  takenX100: number;
  /** Approved, still to begin. */
  comingX100: number;
  pendingX100: number;
  /** Leaves over the turn of the year whose days could not be divided; they are not in the numbers. */
  undivided: number;
}

/** Days per type: each type counts its days its own way (calendar or working days), so they are never added together. */
export function totalsOf(items: readonly LeaveRequest[], year: string, today: string): TypeTotal[] {
  const totals = new Map<string, TypeTotal>();
  for (const request of items) {
    const time = timeOf(request, today);
    if (time === 'closed') continue;
    const total = totals.get(request.leave_type_code) ?? { code: request.leave_type_code, takenX100: 0, comingX100: 0, pendingX100: 0, undivided: 0 };
    totals.set(request.leave_type_code, total);
    const x100 = daysIn(request, year);
    if (x100 === null) total.undivided += 1;
    else if (request.status === 'PENDING') total.pendingX100 += x100;
    else if (time === 'planned') total.comingX100 += x100;
    else total.takenX100 += x100;
  }
  return [...totals.values()];
}
