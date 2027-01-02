import { isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { type ViolationLogEntry, type ViolationLogState, type ViolationSeverity } from './disciplineTypes';
import { DISCIPLINE_PATHS } from './paths';

/** The filters and the order of the violation log (T-0299). They stand in the address, so a violation opened from the list keeps them. */
export const LOG_STATES: readonly ViolationLogState[] = ['OPEN', 'CLOSED', 'EXEMPTED', 'EXPIRED'];
export const LOG_SEARCH_MAX = 100;

/** NAME becomes NAME_AR or NAME_EN with the language of the reader. */
export const LOG_SORTS = ['NUMBER', 'OCCURRED_ON', 'NAME', 'SEVERITY'] as const;
export type LogSort = (typeof LOG_SORTS)[number];

export interface LogFilters {
  q: string;
  state: ViolationLogState | '';
  category: string;
  severity: ViolationSeverity | '';
  employee: string;
  from: string;
  to: string;
  sort: LogSort;
  order: 'ASC' | 'DESC';
}

export const NO_LOG_FILTERS: LogFilters = { q: '', state: '', category: '', severity: '', employee: '', from: '', to: '', sort: 'NUMBER', order: 'DESC' };

export interface LogQuery {
  q?: string;
  state?: ViolationLogState;
  category?: string;
  severity?: ViolationSeverity;
  employee_id?: string;
  from?: string;
  to?: string;
  sort?: 'NUMBER' | 'OCCURRED_ON' | 'NAME_AR' | 'NAME_EN' | 'SEVERITY';
  order?: 'ASC' | 'DESC';
}

/** What was searched for. A name does not belong in an address (history, logs): the address says only that there was a search. */
let searched = '';

/** The code of a severity, as the contract has it. Which ones there are is the company's own list. */
const SEVERITY = /^[A-Z][A-Z0-9_]{1,39}$/;
const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

/** What the address asks for; anything unknown in it is left out. */
export function readLogFilters(search: string): LogFilters {
  const params = new URLSearchParams(search);
  const text = (name: string) => params.get(name)?.trim() ?? '';
  const day = (name: string) => (isCivilDate(text(name)) ? text(name) : '');
  return {
    q: text('searched') ? searched : '',
    state: LOG_STATES.find((state) => state === text('state')) ?? '',
    category: text('category'),
    severity: SEVERITY.test(text('severity')) ? text('severity') : '',
    employee: ID.test(text('employee')) ? text('employee') : '',
    from: day('from'),
    // An end before its beginning is no range: the server refuses it.
    to: day('from') && day('to') && day('to') < day('from') ? '' : day('to'),
    sort: LOG_SORTS.find((sort) => sort === text('sort')) ?? 'NUMBER',
    order: text('order') === 'ASC' ? 'ASC' : 'DESC',
  };
}

/** `?state=OPEN&…`, without what is the default; '' when nothing is asked. */
export function logSearch({ q, ...filters }: LogFilters): string {
  const set = Object.entries(filters).filter(([name, value]) => value !== NO_LOG_FILTERS[name as keyof LogFilters]) as Array<[string, string]>;
  if (q) set.push(['searched', '1']);
  return set.length === 0 ? '' : `?${new URLSearchParams(set).toString()}`;
}

/** Keeps the search for the addresses that say there was one. */
export function keepSearch(q: string): void {
  searched = q;
}

export const logHref = (filters: LogFilters): string => `${DISCIPLINE_PATHS.violations}${logSearch(filters)}`;
export const logEntryHref = (id: string, filters: LogFilters): string => `${DISCIPLINE_PATHS.violation(id)}${logSearch(filters)}`;

/** The server's question; the list and the place of one violation in it are asked with the very same one. */
export function logQuery(filters: LogFilters, locale: 'ar' | 'en'): LogQuery {
  const q = toLatinDigits(filters.q.trim());
  return {
    ...(q ? { q } : {}),
    ...(filters.state ? { state: filters.state } : {}),
    ...(filters.category ? { category: filters.category } : {}),
    ...(filters.severity ? { severity: filters.severity } : {}),
    ...(filters.employee ? { employee_id: filters.employee } : {}),
    ...(filters.from ? { from: filters.from } : {}),
    ...(filters.to ? { to: filters.to } : {}),
    sort: filters.sort === 'NAME' ? (locale === 'ar' ? 'NAME_AR' : 'NAME_EN') : filters.sort,
    order: filters.order,
  };
}

/** How many of the folded filters are set (the state has its tabs and the search its field). */
export const foldedFilters = (filters: LogFilters): number =>
  [filters.category, filters.severity, filters.employee, filters.from || filters.to].filter(Boolean).length;

export const isFiltered = (filters: LogFilters): boolean => !!filters.q || !!filters.state || foldedFilters(filters) > 0;

/** Why a violation is open, closed, exempted or expired: a key of `log.why`. */
export function reasonOfState(entry: Pick<ViolationLogEntry, 'state' | 'status' | 'exempted_at'>): string {
  if (entry.state === 'EXEMPTED') return entry.exempted_at ? 'EXEMPTED' : 'OBJECTION_ACCEPTED';
  if (entry.state === 'EXPIRED') return 'EXPIRED';
  if (entry.status === 'PENDING_APPROVAL') return 'PENDING';
  return entry.state === 'OPEN' ? 'OBJECTION' : entry.status;
}

/** `HH:MM`, as the contract takes it. */
export const isClock = (value: string): boolean => /^([01]\d|2[0-3]):[0-5]\d$/.test(value);
