import { isCivilDate } from '@datropix/date-utils';
import { type FieldColumn, conditionsFromText, conditionsText, isFieldColumn } from './fields/fieldsModel';
import { EMPLOYEE_STATUSES, type EmployeeStatus } from './peopleTypes';

// The employee list as one person works with it (T-0210): whom it shows, and which columns in which order.

// --- filters: in the address only, never remembered ------------------------------------------------

export interface EmployeeFilters {
  q: string;
  legal_entity_id: string;
  org_unit_id: string;
  status: '' | EmployeeStatus;
  position_id: string;
  manager_id: string;
  work_location_id: string;
  nationality: string;
  contract_end_from: string;
  contract_end_to: string;
  /** Conditions on the company's own fields (T-0238): the contract's JSON text, '' = none. */
  custom_filters: string;
}

export const NO_FILTERS: EmployeeFilters = {
  q: '',
  legal_entity_id: '',
  org_unit_id: '',
  status: '',
  position_id: '',
  manager_id: '',
  work_location_id: '',
  nationality: '',
  contract_end_from: '',
  contract_end_to: '',
  custom_filters: '',
};

/** The filters behind "more filters". */
export const MORE_FILTERS = ['position_id', 'manager_id', 'work_location_id', 'nationality', 'contract_end_from', 'contract_end_to'] as const;

const ID = /^[0-9a-f-]{36}$/i;
/** A date field sends every year that is typed on the way to the right one (0002, 0020, …). */
const isDay = (value: string) => isCivilDate(value) && value >= '1950';
const VALID: Record<keyof EmployeeFilters, (value: string) => boolean> = {
  q: () => true,
  legal_entity_id: (value) => ID.test(value),
  org_unit_id: (value) => ID.test(value),
  status: (value) => (EMPLOYEE_STATUSES as readonly string[]).includes(value),
  position_id: (value) => ID.test(value),
  manager_id: (value) => ID.test(value),
  work_location_id: (value) => ID.test(value),
  nationality: (value) => /^[A-Z]{3}$/.test(value),
  contract_end_from: isDay,
  contract_end_to: isDay,
  custom_filters: (value) => conditionsFromText(value).length > 0,
};

/** Links lead here with filters (`?org_unit_id=…` from the org chart); what is not valid is ignored. */
export function filtersFromUrl(search: string): EmployeeFilters {
  const params = new URLSearchParams(search);
  const found = Object.keys(NO_FILTERS).flatMap((key) => {
    const value = params.get(key) ?? '';
    if (!value || !VALID[key as keyof EmployeeFilters](value)) return [];
    // Only the well-formed conditions are kept, written the one way this page writes them.
    return [[key, key === 'custom_filters' ? conditionsText(conditionsFromText(value)) : value]];
  });
  const filters: EmployeeFilters = { ...NO_FILTERS, ...Object.fromEntries(found) };
  return rangeProblem(filters.contract_end_from, filters.contract_end_to) ? { ...filters, contract_end_from: '', contract_end_to: '' } : filters;
}

/** What the API gets: only the filters that are set. */
export const activeFilters = (filters: EmployeeFilters) =>
  Object.fromEntries(Object.entries(filters).filter(([, value]) => value !== '')) as Partial<Omit<EmployeeFilters, 'status'>> & { status?: EmployeeStatus };

/** Why the two days cannot be asked for yet; null = they can. `typing` = not a full date so far, nothing to say. */
export function rangeProblem(from: string, to: string): 'typing' | 'reversed' | null {
  if ((from && !isDay(from)) || (to && !isDay(to))) return 'typing';
  return from && to && from > to ? 'reversed' : null;
}

// --- columns: remembered per person and company ----------------------------------------------------

/** Every column beside the name, in the standard order. The codes are those of the Excel file. */
export const LIST_COLUMNS = [
  'EMPLOYEE_CODE',
  'POSITION',
  'ORG_UNIT',
  'LEGAL_ENTITY',
  'MANAGER',
  'WORK_LOCATION',
  'NATIONALITY',
  'GENDER',
  'HIRE_DATE',
  'END_DATE',
  'CONTRACT_TYPE',
  'CONTRACT_END',
  'WORK_EMAIL',
  'STATUS',
] as const;
export type ListColumn = (typeof LIST_COLUMNS)[number];
export const DEFAULT_COLUMNS: readonly ListColumn[] = ['EMPLOYEE_CODE', 'POSITION', 'ORG_UNIT', 'LEGAL_ENTITY', 'HIRE_DATE', 'STATUS'];

/** A column of the list: a standard one, or one of the company's own fields (T-0238, `field:<id>`). */
export type ShownColumn = ListColumn | FieldColumn;

export const isListColumn = (id: unknown): id is ListColumn => (LIST_COLUMNS as readonly unknown[]).includes(id);
const isColumn = (id: unknown): id is ShownColumn => isListColumn(id) || isFieldColumn(id);

/**
 * The name comes first on the screen, in both languages, so also in the file. The company's fields go
 * as `custom_columns`: the file puts them after these.
 */
export const fileColumns = (columns: readonly ShownColumn[]) => ['NAME_AR', 'NAME_EN', ...columns.filter(isListColumn)].join(',');

/** `who` is the membership: one person in one company. */
export const columnsKey = (who: string | undefined) => `datropix.people.list.${who ?? 'local'}`;

/**
 * The columns this person chose in this browser. Only their codes (and field ids) are stored; a field
 * that is gone or closed to him is simply not offered. Storage may be blocked.
 */
export function loadColumns(who: string | undefined): readonly ShownColumn[] {
  try {
    const stored = JSON.parse(window.localStorage.getItem(columnsKey(who)) ?? 'null') as { columns?: unknown } | null;
    return Array.isArray(stored?.columns) ? [...new Set(stored.columns.filter(isColumn))] : DEFAULT_COLUMNS;
  } catch {
    return DEFAULT_COLUMNS;
  }
}

export function saveColumns(who: string | undefined, columns: readonly ShownColumn[]): void {
  try {
    window.localStorage.setItem(columnsKey(who), JSON.stringify({ columns }));
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}
