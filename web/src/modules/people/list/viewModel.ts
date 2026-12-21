import type { Schemas } from '@datropix/api-client';
import { fieldColumn, fieldIdOf, isFieldColumn } from '../fields/fieldsModel';
import {
  type EmployeeFilters,
  type FilterName,
  type ListOrder,
  type ShownColumn,
  NO_FILTERS,
  filtersFromUrl,
  isDefaultOrder,
  isListColumn,
  orderFrom,
  setFilters,
} from '../listModel';

// Saved views of the employee list (T-0243 W3): what a view keeps, and how it comes back on the screen.

export type EmployeeView = Schemas['EmployeeView'];
export type EmployeeViewInput = Schemas['EmployeeViewInput'];
export type EmployeeListParams = Schemas['EmployeeListParams'];

export const VIEW_NAME_MAX = 100;
export const VIEWS_MAX = 50;

/** The filters that are set, never the search. */
function withoutSearch(filters: EmployeeFilters) {
  const set = setFilters(filters);
  delete set.q;
  return set;
}

/** What the screen shows that a view keeps: the shown columns, the filters and the order (never the search). */
export interface ListScreen {
  columns: readonly ShownColumn[];
  filters: EmployeeFilters;
  order: ListOrder;
}

/**
 * The view's body (D6): the standard columns in their order; the company's fields go in
 * `filters.custom_columns` (the server keeps no field codes in `columns`), so they come back after them.
 * The search is never sent: it may be a name or an ID number.
 */
export function viewInput(name: string, shared: boolean, screen: ListScreen): EmployeeViewInput {
  const { expiry_within_days, ...rest } = withoutSearch(screen.filters);
  const fields = screen.columns.filter(isFieldColumn).map(fieldIdOf).join(',');
  const filters: EmployeeListParams = {
    ...rest,
    ...(expiry_within_days ? { expiry_within_days: Number(expiry_within_days) } : {}),
    ...(fields ? { custom_columns: fields } : {}),
  } as EmployeeListParams;
  return {
    name: name.trim(),
    shared,
    columns: screen.columns.filter(isListColumn),
    filters,
    sort: isDefaultOrder(screen.order) ? null : { column: screen.order.sort, descending: screen.order.descending },
  };
}

/** The screen a view asks for; values the screen does not know (an old view) are ignored, as in the address. */
export function screenOfView(view: Pick<EmployeeView, 'columns' | 'filters' | 'sort'>): ListScreen {
  const params = new URLSearchParams();
  for (const name of Object.keys(NO_FILTERS) as FilterName[]) {
    const value = (view.filters as Record<string, unknown>)[name];
    if (name !== 'q' && value !== null && value !== undefined) params.set(name, String(value));
  }
  const fields = String(view.filters.custom_columns ?? '')
    .split(',')
    .filter(Boolean)
    .map(fieldColumn)
    .filter(isFieldColumn);
  return {
    columns: [...new Set<ShownColumn>([...view.columns.filter(isListColumn), ...fields])],
    filters: filtersFromUrl(params.toString()),
    order: orderFrom(view.sort?.column, view.sort?.descending),
  };
}

const keyOf = (screen: ListScreen) => {
  const filters = withoutSearch(screen.filters);
  return JSON.stringify([screen.columns, Object.entries(filters).sort(), screen.order.sort, screen.order.descending]);
};

/** "Modified": the screen differs from the view in its columns, filters or order (the search does not count). */
export const differsFromView = (view: EmployeeView, screen: ListScreen) => keyOf(screenOfView(view)) !== keyOf(screen);

/** D7: the last view a person applied, per membership in this browser. */
export const viewKey = (who: string | undefined) => `datropix.people.list.view.${who ?? 'local'}`;

export function loadViewId(who: string | undefined): string | null {
  try {
    return window.localStorage.getItem(viewKey(who));
  } catch {
    return null;
  }
}

export function saveViewId(who: string | undefined, id: string | null): void {
  try {
    if (id) window.localStorage.setItem(viewKey(who), id);
    else window.localStorage.removeItem(viewKey(who));
  } catch {
    // Without storage the view lasts as long as the page.
  }
}

/** The error a view dialog shows for a refused save; null = the generic save failure. */
export type ViewProblem = 'name' | 'nameTaken' | 'tooMany' | 'shareRefused' | 'notYours' | 'gone' | 'stale';

/**
 * `sharing` = the request asks to share; `existing` = it changes or deletes a stored view. A 403 is then
 * either the share right (not company-wide) or a view that is another person's (shared) by now.
 */
export function viewProblem(failure: { kind: string; code: string; details: ReadonlyArray<{ field: string; code: string }> }, sharing: boolean, existing: boolean): ViewProblem | null {
  const on = (field: string, ...codes: string[]) => failure.details.some((detail) => detail.field === field && codes.includes(detail.code));
  if (failure.code === 'NOT_FOUND') return 'gone';
  if (on('expected_version', 'STALE_VERSION')) return 'stale';
  if (on('name', 'DUPLICATE')) return 'nameTaken';
  if (on('name', 'TOO_MANY')) return 'tooMany';
  if (on('name', 'REQUIRED', 'TOO_LONG', 'INVALID_VALUE')) return 'name';
  if (failure.kind === 'denied') return sharing ? 'shareRefused' : existing ? 'notYours' : null;
  return null;
}
