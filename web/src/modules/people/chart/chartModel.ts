import type { ApiFailure } from '@/lib/apiResult';
import type { ChartLevel, ChartNode } from './chartApi';

/** People per page of one level (the server takes 1–200). */
export const CHART_PAGE_SIZE = 50;
/** Search results shown under the search box. */
export const SEARCH_LIMIT = 8;
/** The key of the reader's top level in the level map (employee ids are UUIDs, so it never collides). */
export const TOP = 'top';

/** One opened level: the people loaded so far and where the next page starts. */
export interface Level {
  status: 'loading' | 'ready' | 'failed';
  items: ChartNode[];
  next: string | null;
  limited: boolean;
  failure: ApiFailure | null;
  loadingMore: boolean;
  moreFailure: ApiFailure | null;
}

export const loadingLevel = (): Level => ({
  status: 'loading',
  items: [],
  next: null,
  limited: false,
  failure: null,
  loadingMore: false,
  moreFailure: null,
});

export const failedLevel = (failure: ApiFailure): Level => ({ ...loadingLevel(), status: 'failed', failure });

/** The first page of a level. */
export const readyLevel = (page: ChartLevel): Level => ({
  ...loadingLevel(),
  status: 'ready',
  items: page.items,
  next: page.page.has_more ? (page.page.next_cursor ?? null) : null,
  limited: page.limited,
});

/** The next page added under the ones already shown; a person already shown is not shown twice. */
export function appendPage(level: Level, page: ChartLevel): Level {
  const seen = new Set(level.items.map((node) => node.employee.id));
  return {
    ...level,
    items: [...level.items, ...page.items.filter((node) => !seen.has(node.employee.id))],
    next: page.page.has_more ? (page.page.next_cursor ?? null) : null,
    limited: level.limited || page.limited,
    loadingMore: false,
    moreFailure: null,
  };
}

/** `?person=` of the chart page → the person to start from, or null for the reader's top level. */
export function readChartPerson(search: string): string | null {
  const person = new URLSearchParams(search).get('person')?.trim();
  return person ? person : null;
}

/** The levels to read again after an assignment: the top (or the person) and every node still open. */
export function levelsToRefresh(levels: ReadonlyMap<string, Level>, open: ReadonlySet<string>): string[] {
  return [...levels.keys()].filter((key) => key === TOP || open.has(key));
}

/** What a branch needs from the page: the loaded levels, which nodes are open, and the actions. */
export interface ChartControls {
  levels: ReadonlyMap<string, Level>;
  open: ReadonlySet<string>;
  toggle: (id: string) => void;
  load: (id: string) => void;
  more: (id: string) => void;
  /** Null when the reader may not assign a manager. */
  assign: ((node: ChartNode) => void) | null;
}
