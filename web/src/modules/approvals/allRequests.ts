import { daysBetween, instantToCivilDate, isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import type { AllRequestsQuery } from './approvalsApi';
import type { RequestOverviewItem, RequestStatus } from './approvalsTypes';
import { APPROVALS_PATHS } from './paths';

/** The server's limits: characters of the search, requests in one Excel file. */
export const SEARCH_MAX = 100;
export const EXCEL_MAX = 5000;

/** The states to choose from. OVERDUE is no status of its own: it waits, and its time limit has passed. */
export const STATES = ['IN_APPROVAL', 'OVERDUE', 'RETURNED', 'APPROVED', 'REJECTED', 'CANCELLED'] as const satisfies ReadonlyArray<
  RequestStatus | 'OVERDUE'
>;
export type StateFilter = (typeof STATES)[number];

/**
 * What the reader looks for. The address carries it, except the search: that is a name or an employee number, and an
 * address stays in the history of the browser. Empty = not asked.
 */
export interface AllFilters {
  q: string;
  state: StateFilter | '';
  type: string;
  from: string;
  to: string;
}

export const NO_FILTERS: AllFilters = { q: '', state: '', type: '', from: '', to: '' };

export function readAllFilters(search: string): AllFilters {
  const params = new URLSearchParams(search);
  const day = (name: string) => {
    const value = params.get(name) ?? '';
    return isCivilDate(value) ? value : '';
  };
  return {
    q: '',
    state: STATES.find((state) => state === params.get('state')) ?? '',
    type: params.get('type') ?? '',
    from: day('from'),
    to: day('to'),
  };
}

export function allRequestsHref(filters: AllFilters): string {
  const set = Object.entries(filters).filter(([name, value]) => name !== 'q' && value !== '') as Array<[string, string]>;
  return set.length === 0 ? APPROVALS_PATHS.all : `${APPROVALS_PATHS.all}?${new URLSearchParams(set).toString()}`;
}

/** The server's question: the list and the Excel file are asked with the very same one. */
export function allRequestsQuery({ q, state, type, from, to }: AllFilters): AllRequestsQuery {
  return {
    ...(q ? { q } : {}),
    ...(state === 'OVERDUE' ? { overdue: true } : state ? { status: state } : {}),
    ...(type ? { request_type_code: type } : {}),
    ...(from ? { from } : {}),
    ...(to ? { to } : {}),
  };
}

/** As typed, without the spaces around it; an employee number typed on an Arabic keyboard is found too. */
export function searchText(typed: string): string {
  return toLatinDigits(typed).trim().slice(0, SEARCH_MAX);
}

/** Whole Saudi days since it waits: 0 = since today. */
export function daysWaiting(since: string, today: string): number {
  return Math.max(0, daysBetween(instantToCivilDate(since), today));
}

/** Whom a request waits for. MEMBER = somebody without an employee record, so without a name. */
export type WaitsFor = 'ME' | 'PERSON' | 'ROLE' | 'MEMBER' | 'NOBODY' | 'REQUESTER' | 'ENDED';

export function waitsFor(item: RequestOverviewItem, me: string | null): WaitsFor {
  if (item.status === 'RETURNED') return 'REQUESTER';
  if (item.status !== 'IN_APPROVAL') return 'ENDED';
  if (me && item.assignee_membership_id === me) return 'ME';
  if (item.assignee) return 'PERSON';
  if (item.assignee_role_code) return 'ROLE';
  return item.assignee_membership_id ? 'MEMBER' : 'NOBODY';
}

/** The request opened from the list, so that its way back leads to the same list, at the same row. In memory only. */
let opened: { id: string; href: string; q: string } | null = null;

export function rememberOpened(id: string, href: string, q: string): void {
  opened = { id, href, q };
}

/** The list this request was opened from, with its filters; null when it was opened from elsewhere. */
export function listOfOpened(id: string): string | null {
  return opened?.id === id ? opened.href : null;
}

/** What was searched for in the list that this address comes back to. */
export function searchOfOpened(href: string): string {
  return opened?.href === href ? opened.q : '';
}

/** On the list: the request to go back to, once. */
export function takeOpened(href: string): string | null {
  const id = opened?.href === href ? opened.id : null;
  opened = null;
  return id;
}
