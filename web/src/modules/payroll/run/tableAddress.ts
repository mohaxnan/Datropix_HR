import { useEffect, useState } from 'react';
import { keepUntilSignOut, readUntilSignOut } from '@/lib/untilSignOut';
import { FILTER_FACTS, type Filters, type Sort, isColumn } from '../tableView';
import type { PeopleTab } from './runPageModel';

// Whom the run's table shows, kept where the reader finds it again (T-0280 S5): the tab, the filters and the order stand in
// the address, so a link shows the same people, and the tab and the filters come back with the next visit of this person.
// What an address says goes before what is remembered. What is filtered always stands over the table with a button that
// takes it away, so nobody is missed without a reason on screen.

interface Shown {
  tab: PeopleTab;
  filters: Filters;
}

const TAB = 'show';
const SORT = 'sort';
/** What is searched for may be a name or an ID number: it stays with this entry of the history, for this person alone, never in the address or the storage. */
const SEARCH = 'runSearch';

/** All that the table writes into the address. */
export const TABLE_PARAMS: readonly string[] = [TAB, SORT, ...FILTER_FACTS];

const isTab = (value: unknown): value is PeopleTab => value === 'all' || value === 'in' || value === 'out';
const textsOf = (value: unknown) => (Array.isArray(value) ? value.filter((one): one is string => typeof one === 'string') : []);

/** The people the address asks for; null = it says nothing about them. */
export function shownInAddress(search: string): Shown | null {
  const params = new URLSearchParams(search);
  const tab = params.get(TAB);
  const filters: Filters = Object.fromEntries(FILTER_FACTS.flatMap((fact) => (params.has(fact) ? [[fact, [...new Set(params.getAll(fact))]]] : [])));
  return isTab(tab) || Object.keys(filters).length > 0 ? { tab: isTab(tab) ? tab : 'all', filters } : null;
}

/** `net` = the smallest first, `-net` = the largest first; undefined = the address says nothing. */
export function sortInAddress(search: string): Sort | undefined {
  const asked = new URLSearchParams(search).get(SORT);
  if (!asked) return undefined;
  const by = asked.replace(/^-/, '');
  return by === 'employee' || isColumn(by) ? { by, down: asked.startsWith('-') } : undefined;
}

const textOf = (params: URLSearchParams) => {
  // `?report` has no value and needs no "=".
  const text = params.toString().replace(/=(?=&|$)/g, '');
  return text ? `?${text}` : '';
};

/** The address with these people; whatever else stands in it stays. */
export function withShown(search: string, { tab, filters }: Shown): string {
  const params = new URLSearchParams(search);
  for (const key of [TAB, ...FILTER_FACTS]) params.delete(key);
  if (tab !== 'all') params.set(TAB, tab);
  for (const fact of FILTER_FACTS) for (const value of filters[fact] ?? []) params.append(fact, value);
  return textOf(params);
}

/** The address with this order. */
export function withSort(search: string, sort: Sort | null): string {
  const params = new URLSearchParams(search);
  params.delete(SORT);
  if (sort) params.set(SORT, `${sort.down ? '-' : ''}${sort.by}`);
  return textOf(params);
}

/** Changes the entry of the history on screen; no new one, so Back leaves the page. */
function write(search: string, state: Record<string, unknown> = {}) {
  try {
    window.history.replaceState({ ...(window.history.state as Record<string, unknown> | null), ...state }, '', `${window.location.pathname}${search}`);
  } catch {
    // A browser refuses too many changes in a short time: the page shows the right people, the address follows at the next change.
  }
}

export const writeSort = (sort: Sort | null) => write(withSort(window.location.search, sort));

const KEPT = 'payroll.people';

/** The tab and the filters this person left in this browser: names of departments and the like, never of people. */
export function loadShown(who: string | undefined): Shown {
  const kept = readUntilSignOut(KEPT, who) as { tab?: unknown; filters?: Record<string, unknown> | null } | null;
  return {
    tab: isTab(kept?.tab) ? kept.tab : 'all',
    filters: Object.fromEntries(FILTER_FACTS.map((fact) => [fact, textsOf(kept?.filters?.[fact])] as const).filter(([, values]) => values.length > 0)),
  };
}

/** Everybody and nothing searched for, for a table that is about to be built anew. */
export function forgetShown(who: string | undefined) {
  const everybody: Shown = { tab: 'all', filters: {} };
  keepUntilSignOut(KEPT, who, everybody);
  write(withShown(window.location.search, everybody), { [SEARCH]: null });
}

/** The people of the table and what is searched for, as the address, this entry of the history, or the last visit left them. */
export function useTablePeople(who: string | undefined) {
  const [shown, setShown] = useState(() => shownInAddress(window.location.search) ?? loadShown(who));
  const [query, setQuery] = useState(() => {
    const left = (window.history.state as Record<string, unknown> | null)?.[SEARCH] as { who?: unknown; text?: unknown } | undefined;
    return who && left?.who === who && typeof left.text === 'string' ? left.text : '';
  });
  // What the last visit left stands in the address too: a link sent from here shows the same people.
  const [atFirst] = useState(shown);
  useEffect(() => write(withShown(window.location.search, atFirst)), [atFirst]);
  const show = (next: Shown, search = query) => {
    setShown(next);
    setQuery(search);
    keepUntilSignOut(KEPT, who, next);
    write(withShown(window.location.search, next), { [SEARCH]: { who, text: search } });
  };
  return {
    ...shown,
    query,
    onTab: (tab: PeopleTab) => show({ ...shown, tab }),
    onFilters: (filters: Filters) => show({ ...shown, filters }),
    onQuery: (next: string) => {
      setQuery(next);
      write(window.location.search, { [SEARCH]: { who, text: next } });
    },
    /** Everybody of this tab again, or of another one. */
    clear: (tab = shown.tab) => show({ tab, filters: {} }, ''),
  };
}
