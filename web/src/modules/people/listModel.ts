import type { operations, Schemas } from '@datropix/api-client';
import { isCivilDate } from '@datropix/date-utils';
import { type FieldColumn, conditionsFromText, conditionsText, isFieldColumn } from './fields/fieldsModel';
import { EMPLOYEE_STATUSES } from './peopleTypes';

// The employee list as one person works with it (T-0210, T-0243): whom it shows, in which order, which
// columns, and the numbers of the quick cards.

export type EmploymentState = Schemas['EmploymentState'];
export type DocumentExpiry = Schemas['DocumentExpiry'];
export type ExpiryDocument = Schemas['ExpiryDocument'];
export type PaymentDetails = Schemas['PaymentDetails'];
export type UserAccount = Schemas['UserAccount'];
export type EmployeeCounts = Schemas['EmployeeCounts'];
/** The query of the list (and, without paging, of its counts and of its file): the generated contract. */
export type EmployeeListQuery = NonNullable<operations['listEmployees']['parameters']['query']>;

export const EMPLOYMENT_STATES: readonly EmploymentState[] = ['ACTIVE', 'NEW', 'PROBATION', 'NOTICE', 'TERMINATED'];
export const DOCUMENT_EXPIRIES: readonly DocumentExpiry[] = ['EXPIRED', 'EXPIRING', 'EXPIRED_OR_EXPIRING'];
export const EXPIRY_DOCUMENTS: readonly ExpiryDocument[] = ['CONTRACT', 'ID', 'PASSPORT'];
export const PAYMENT_DETAILS: readonly PaymentDetails[] = ['PRESENT', 'MISSING'];
export const USER_ACCOUNTS: readonly UserAccount[] = ['LINKED', 'NONE'];
export const CONTRACT_TYPES = ['FIXED', 'INDEFINITE'] as const;
/** The server's window for "expiring" when none is given, and its bounds. */
export const DEFAULT_WITHIN_DAYS = 30;
export const MAX_WITHIN_DAYS = 365;

// --- filters: in the address (and in a saved view), never remembered on their own -----------------

/** Every filter as the form holds it: text, '' = not set. The names are those of the contract. */
export interface EmployeeFilters {
  q: string;
  legal_entity_id: string;
  org_unit_id: string;
  employment_state: '' | EmploymentState;
  /** The file's own ACTIVE / INACTIVE flag («حالة الملف», D4). */
  status: string;
  position_id: string;
  manager_id: string;
  work_location_id: string;
  /** The company's own catalogues (T-0249 S1). */
  business_unit_id: string;
  grade_id: string;
  /** T-0249 S2: the area of his work location. */
  area_id: string;
  nationality: string;
  contract_end_from: string;
  contract_end_to: string;
  document_expiry: '' | DocumentExpiry;
  expiry_document: '' | ExpiryDocument;
  /** 1–365 as typed digits; only with `document_expiry` (or the documents card). */
  expiry_within_days: string;
  payment_details: '' | PaymentDetails;
  contract_type: string;
  hire_date_from: string;
  hire_date_to: string;
  group_id: string;
  user_account: '' | UserAccount;
  /** Conditions on the company's own fields (T-0238): the contract's JSON text, '' = none. */
  custom_filters: string;
}

export type FilterName = keyof EmployeeFilters;

export const NO_FILTERS: EmployeeFilters = {
  q: '',
  legal_entity_id: '',
  org_unit_id: '',
  employment_state: '',
  status: '',
  position_id: '',
  manager_id: '',
  work_location_id: '',
  business_unit_id: '',
  grade_id: '',
  area_id: '',
  nationality: '',
  contract_end_from: '',
  contract_end_to: '',
  document_expiry: '',
  expiry_document: '',
  expiry_within_days: '',
  payment_details: '',
  contract_type: '',
  hire_date_from: '',
  hire_date_to: '',
  group_id: '',
  user_account: '',
  custom_filters: '',
};

/** The filters behind "more filters" (counted on its button). */
export const MORE_FILTERS = [
  'position_id',
  'manager_id',
  'work_location_id',
  'business_unit_id',
  'grade_id',
  'area_id',
  'nationality',
  'contract_end_from',
  'contract_end_to',
  'status',
  'document_expiry',
  'payment_details',
  'contract_type',
  'hire_date_from',
  'hire_date_to',
  'group_id',
  'user_account',
] as const satisfies readonly FilterName[];

const ID = /^[0-9a-f-]{36}$/i;
/** A date field sends every year that is typed on the way to the right one (0002, 0020, …). */
const isDay = (value: string) => isCivilDate(value) && value >= '1950';
const oneOf = (values: readonly string[]) => (value: string) => values.includes(value);
export const isWithinDays = (value: string) => /^\d{1,3}$/.test(value) && Number(value) >= 1 && Number(value) <= MAX_WITHIN_DAYS;

const VALID: Record<FilterName, (value: string) => boolean> = {
  q: () => true,
  legal_entity_id: (value) => ID.test(value),
  org_unit_id: (value) => ID.test(value),
  employment_state: oneOf(EMPLOYMENT_STATES),
  status: oneOf(EMPLOYEE_STATUSES),
  position_id: (value) => ID.test(value),
  manager_id: (value) => ID.test(value),
  work_location_id: (value) => ID.test(value),
  business_unit_id: (value) => ID.test(value),
  grade_id: (value) => ID.test(value),
  area_id: (value) => ID.test(value),
  nationality: (value) => /^[A-Z]{3}$/.test(value),
  contract_end_from: isDay,
  contract_end_to: isDay,
  document_expiry: oneOf(DOCUMENT_EXPIRIES),
  expiry_document: oneOf(EXPIRY_DOCUMENTS),
  expiry_within_days: isWithinDays,
  payment_details: oneOf(PAYMENT_DETAILS),
  contract_type: oneOf(CONTRACT_TYPES),
  hire_date_from: isDay,
  hire_date_to: isDay,
  group_id: (value) => ID.test(value),
  user_account: oneOf(USER_ACCOUNTS),
  custom_filters: (value) => conditionsFromText(value).length > 0,
};

/**
 * The filters a request may carry together: a reversed range is dropped, and the document details go
 * with the document choice (the server refuses `expiry_document` alone). The window stays only where it
 * means something: with a document choice.
 */
export function coherentFilters(filters: EmployeeFilters): EmployeeFilters {
  const next = { ...filters };
  if (rangeProblem(next.contract_end_from, next.contract_end_to) === 'reversed') Object.assign(next, { contract_end_from: '', contract_end_to: '' });
  if (rangeProblem(next.hire_date_from, next.hire_date_to) === 'reversed') Object.assign(next, { hire_date_from: '', hire_date_to: '' });
  if (!next.document_expiry) Object.assign(next, { expiry_document: '', expiry_within_days: '' });
  return next;
}

/** Filters from name → text pairs (the address, a saved view); what is not valid is ignored. */
function filtersFrom(read: (name: FilterName) => string): EmployeeFilters {
  const found = (Object.keys(NO_FILTERS) as FilterName[]).flatMap((key) => {
    const value = read(key);
    if (!value || !VALID[key](value)) return [];
    // Only the well-formed conditions are kept, written the one way this page writes them.
    return [[key, key === 'custom_filters' ? conditionsText(conditionsFromText(value)) : value]];
  });
  return coherentFilters({ ...NO_FILTERS, ...Object.fromEntries(found) });
}

/** Links lead here with filters (`?org_unit_id=…` from the org chart); what is not valid is ignored. */
export function filtersFromUrl(search: string): EmployeeFilters {
  const params = new URLSearchParams(search);
  return filtersFrom((key) => params.get(key) ?? '');
}

/** The filters that are set, as text (the address). */
export const setFilters = (filters: EmployeeFilters) =>
  Object.fromEntries(Object.entries(filters).filter(([, value]) => value !== '')) as Partial<Record<FilterName, string>>;

/** What the API gets: only the filters that are set, in the contract's types. */
export function activeFilters(filters: EmployeeFilters): EmployeeListQuery {
  const { expiry_within_days, ...rest } = setFilters(filters);
  return { ...rest, ...(expiry_within_days ? { expiry_within_days: Number(expiry_within_days) } : {}) } as EmployeeListQuery;
}

/** Why the two days cannot be asked for yet; null = they can. `typing` = not a full date so far, nothing to say. */
export function rangeProblem(from: string, to: string): 'typing' | 'reversed' | null {
  if ((from && !isDay(from)) || (to && !isDay(to))) return 'typing';
  return from && to && from > to ? 'reversed' : null;
}

// --- the count cards (D1–D3): one control with the state filter ------------------------------------

export const CARDS = ['ALL', 'ACTIVE', 'NEW', 'PROBATION', 'NOTICE', 'TERMINATED', 'DOCUMENTS', 'NEVER_SIGNED_IN'] as const;
export type Card = (typeof CARDS)[number];

/** The three filters the cards set; a card = exactly its values in these, the others empty. */
export const CARD_KEYS = ['employment_state', 'document_expiry', 'user_account'] as const satisfies readonly FilterName[];
type CardFilters = Pick<EmployeeFilters, (typeof CARD_KEYS)[number]>;

const NO_CARD: CardFilters = { employment_state: '', document_expiry: '', user_account: '' };
/** D3: the last two count among the people at work only, so their lists ask for those too. */
const CARD_FILTERS: Record<Card, CardFilters> = {
  ALL: NO_CARD,
  ACTIVE: { ...NO_CARD, employment_state: 'ACTIVE' },
  NEW: { ...NO_CARD, employment_state: 'NEW' },
  PROBATION: { ...NO_CARD, employment_state: 'PROBATION' },
  NOTICE: { ...NO_CARD, employment_state: 'NOTICE' },
  TERMINATED: { ...NO_CARD, employment_state: 'TERMINATED' },
  DOCUMENTS: { ...NO_CARD, employment_state: 'ACTIVE', document_expiry: 'EXPIRED_OR_EXPIRING' },
  NEVER_SIGNED_IN: { ...NO_CARD, employment_state: 'ACTIVE', user_account: 'NONE' },
};

/** The number of each card in the counts answer. */
export const CARD_COUNT: Record<Card, keyof Omit<EmployeeCounts, 'limited'>> = {
  ALL: 'all',
  ACTIVE: 'active',
  NEW: 'new',
  PROBATION: 'probation',
  NOTICE: 'notice',
  TERMINATED: 'terminated',
  DOCUMENTS: 'documents',
  NEVER_SIGNED_IN: 'without_user_account',
};

/**
 * The card the filters stand for, never stored on its own. None of the three card filters → ALL;
 * exactly one card's values → that card; any other mix → null (no card pressed). The documents card
 * counts every kind of document: with one kind chosen the filters are no longer that card.
 */
export function activeCard(filters: EmployeeFilters): Card | null {
  return (
    CARDS.find((card) => {
      const wanted = CARD_FILTERS[card];
      return CARD_KEYS.every((key) => filters[key] === wanted[key]) && (card !== 'DOCUMENTS' || filters.expiry_document === '');
    }) ?? null
  );
}

/** The filters after pressing `card`: pressing the pressed card (other than ALL) returns to ALL. */
export function pressCard(filters: EmployeeFilters, card: Card): EmployeeFilters {
  const chosen = activeCard(filters) === card && card !== 'ALL' ? 'ALL' : card;
  const documents = chosen === 'DOCUMENTS';
  return {
    ...filters,
    ...CARD_FILTERS[chosen],
    expiry_document: '',
    // The window of the documents card stays while it is that card.
    expiry_within_days: documents ? filters.expiry_within_days : '',
  };
}

/**
 * D2: the counts are asked for with the list's filters minus those of the card now pressed, so the other
 * cards keep their numbers. With no card pressed every filter counts (ALL = the list's total).
 */
export function countsQuery(filters: EmployeeFilters): EmployeeListQuery {
  const card = activeCard(filters);
  return activeFilters(card && card !== 'ALL' ? { ...filters, ...NO_CARD } : filters);
}

/** How many people the list holds now: the pressed card's number, else ALL (the counts carry every filter). */
export function listTotal(filters: EmployeeFilters, counts: EmployeeCounts): number {
  return counts[CARD_COUNT[activeCard(filters) ?? 'ALL']];
}

/** The window the documents card speaks of. */
export const withinDays = (filters: EmployeeFilters) => Number(filters.expiry_within_days || DEFAULT_WITHIN_DAYS);

// --- the active-filter chips -------------------------------------------------------------------------

/** One removable chip: a card, or one filter (ranges and the document details are one chip each). */
export type Chip =
  | { kind: 'card'; card: Card }
  | { kind: 'filter'; name: Exclude<FilterName, 'q' | 'contract_end_to' | 'hire_date_to' | 'expiry_document' | 'expiry_within_days'> };

/** The chips of the filters that are set, in the order of the form; the search has its own box. */
export function chipsOf(filters: EmployeeFilters): Chip[] {
  const card = activeCard(filters);
  const pressed = card && card !== 'ALL' ? card : null;
  const chips: Chip[] = pressed ? [{ kind: 'card', card: pressed }] : [];
  const skip = new Set<FilterName>(['q', 'contract_end_to', 'hire_date_to', 'expiry_document', 'expiry_within_days', ...(pressed ? CARD_KEYS : [])]);
  for (const name of Object.keys(NO_FILTERS) as FilterName[]) {
    if (skip.has(name)) continue;
    const set = name === 'contract_end_from' ? filters.contract_end_from || filters.contract_end_to : name === 'hire_date_from' ? filters.hire_date_from || filters.hire_date_to : filters[name];
    if (set) chips.push({ kind: 'filter', name } as Chip);
  }
  return chips;
}

/** The filters after taking one chip away. */
export function withoutChip(filters: EmployeeFilters, chip: Chip): EmployeeFilters {
  if (chip.kind === 'card') return pressCard(filters, 'ALL');
  const gone: Partial<EmployeeFilters> =
    chip.name === 'contract_end_from'
      ? { contract_end_from: '', contract_end_to: '' }
      : chip.name === 'hire_date_from'
        ? { hire_date_from: '', hire_date_to: '' }
        : chip.name === 'document_expiry'
          ? { document_expiry: '', expiry_document: '', expiry_within_days: '' }
          : { [chip.name]: '' };
  return { ...filters, ...gone };
}

export const chipKey = (chip: Chip) => (chip.kind === 'card' ? `card:${chip.card}` : chip.name);

// --- order (sort) ------------------------------------------------------------------------------------

/** The codes the server sorts by (contract `sort`); empty values always last. */
export const SORT_CODES = [
  'EMPLOYEE_CODE',
  'NAME_AR',
  'NAME_EN',
  'STATUS',
  'ORG_UNIT',
  'POSITION',
  'MANAGER',
  'WORK_LOCATION',
  'BUSINESS_UNIT',
  // By the company's ladder (`sort_order`), not by name.
  'GRADE',
  'AREA',
  'NATIONALITY',
  'GENDER',
  'CONTRACT_TYPE',
  'WORK_EMAIL',
  'HIRE_DATE',
  'END_DATE',
  'CONTRACT_END',
  'PROBATION_END',
  'ID_EXPIRY',
  'PASSPORT_EXPIRY',
] as const;
export type SortCode = (typeof SORT_CODES)[number];
export const isSortCode = (code: unknown): code is SortCode => (SORT_CODES as readonly unknown[]).includes(code);

export interface ListOrder {
  sort: SortCode;
  descending: boolean;
}
export const DEFAULT_ORDER: ListOrder = { sort: 'EMPLOYEE_CODE', descending: false };
export const isDefaultOrder = (order: ListOrder) => order.sort === DEFAULT_ORDER.sort && order.descending === DEFAULT_ORDER.descending;

/** First press ascending, second descending, third back to the default order. */
export function nextOrder(order: ListOrder, sort: SortCode): ListOrder {
  if (order.sort !== sort) return { sort, descending: false };
  return order.descending ? DEFAULT_ORDER : { sort, descending: true };
}

/** An unknown code in an old link = the default order. */
export function orderFrom(sort: string | null | undefined, descending: boolean | string | null | undefined): ListOrder {
  return isSortCode(sort) ? { sort, descending: descending === true || descending === 'true' } : DEFAULT_ORDER;
}
export function orderFromUrl(search: string): ListOrder {
  const params = new URLSearchParams(search);
  return orderFrom(params.get('sort'), params.get('descending'));
}

/** What the API (and the address) gets: nothing for the default order. */
export const orderQuery = (order: ListOrder): Pick<EmployeeListQuery, 'sort' | 'descending'> =>
  isDefaultOrder(order) ? {} : { sort: order.sort, ...(order.descending ? { descending: true } : {}) };

/** The address of the list: filters, order, and the applied view. */
export function listSearch(filters: EmployeeFilters, order: ListOrder, viewId: string | null): string {
  const params = new URLSearchParams({ ...(viewId ? { view: viewId } : {}), ...setFilters(filters) });
  const { sort, descending } = orderQuery(order);
  if (sort) params.set('sort', sort);
  if (descending) params.set('descending', 'true');
  const text = params.toString();
  return text ? `?${text}` : '';
}

// --- columns: remembered per person and company ----------------------------------------------------

/** Every column beside the name, in the standard order. The codes are those of the server (list, views, file). */
export const LIST_COLUMNS = [
  'EMPLOYEE_CODE',
  'POSITION',
  'ORG_UNIT',
  'LEGAL_ENTITY',
  'MANAGER',
  'WORK_LOCATION',
  'BUSINESS_UNIT',
  'GRADE',
  'AREA',
  'NATIONALITY',
  'GENDER',
  'HIRE_DATE',
  'END_DATE',
  'CONTRACT_TYPE',
  'CONTRACT_END',
  'WORK_EMAIL',
  'STATUS',
  'EMPLOYMENT_STATES',
  'PROBATION_END',
  'ID_EXPIRY',
  'PASSPORT_EXPIRY',
  'PAYMENT_DETAILS',
  'USER_ACCOUNT',
  'MOBILE',
  'PERSONAL_EMAIL',
  'BIRTH_DATE',
  'ID_NUMBER',
  'PASSPORT_NUMBER',
  'LEAVING_REASON',
] as const;
export type ListColumn = (typeof LIST_COLUMNS)[number];
export const DEFAULT_COLUMNS: readonly ListColumn[] = ['EMPLOYEE_CODE', 'POSITION', 'ORG_UNIT', 'LEGAL_ENTITY', 'HIRE_DATE', 'EMPLOYMENT_STATES'];

/** Filled only when asked for, each behind a right of its own (D9); showing them is audited. */
export const PERSONAL_COLUMNS = ['MOBILE', 'PERSONAL_EMAIL', 'BIRTH_DATE'] as const satisfies readonly ListColumn[];
export const IDENTITY_COLUMNS = ['ID_NUMBER', 'PASSPORT_NUMBER', 'LEAVING_REASON'] as const satisfies readonly ListColumn[];
const ON_REQUEST: readonly ListColumn[] = [...PERSONAL_COLUMNS, ...IDENTITY_COLUMNS];
export const isPersonalColumn = (column: unknown) => (PERSONAL_COLUMNS as readonly unknown[]).includes(column);
export const isIdentityColumn = (column: unknown) => (IDENTITY_COLUMNS as readonly unknown[]).includes(column);
export const isOnRequest = (column: unknown) => (ON_REQUEST as readonly unknown[]).includes(column);

/** The code each sortable column sorts by; the rest have a plain header (the name column: `nameSortCode`). */
const SORT_OF: Partial<Record<ListColumn, SortCode>> = Object.fromEntries(
  LIST_COLUMNS.filter((column) => isSortCode(column)).map((column) => [column, column]),
);
export const sortCodeOf = (column: ListColumn): SortCode | null => SORT_OF[column] ?? null;
export const nameSortCode = (locale: 'ar' | 'en'): SortCode => (locale === 'ar' ? 'NAME_AR' : 'NAME_EN');

/** A column of the list: a standard one, or one of the company's own fields (T-0238, `field:<id>`). */
export type ShownColumn = ListColumn | FieldColumn;

export const isListColumn = (id: unknown): id is ListColumn => (LIST_COLUMNS as readonly unknown[]).includes(id);
const isColumn = (id: unknown): id is ShownColumn => isListColumn(id) || isFieldColumn(id);

/**
 * The standard columns this reader may be offered (D9): personal ones with `people.personal.read`, the
 * identity ones only once a list answer said he reads the whole company (`limited: false`).
 */
export function offeredListColumns({ personal, companyWide }: { personal: boolean; companyWide: boolean }): ListColumn[] {
  return LIST_COLUMNS.filter((column) => (!isPersonalColumn(column) || personal) && (!isIdentityColumn(column) || companyWide));
}

/** `columns` of the list request: only the on-request codes shown (the others are always filled). */
export const requestColumns = (columns: readonly ShownColumn[]) => columns.filter(isOnRequest).join(',');

/**
 * The name comes first on the screen, in both languages, so also in the file. The company's fields go
 * as `custom_columns`: the file puts them after these.
 */
export const fileColumns = (columns: readonly ShownColumn[]) => ['NAME_AR', 'NAME_EN', ...columns.filter(isListColumn)].join(',');

/** `who` is the membership: one person in one company. */
export const columnsKey = (who: string | undefined) => `datropix.people.list.${who ?? 'local'}`;

export const PAGE_SIZES = [25, 50, 100] as const;
export type PageSize = (typeof PAGE_SIZES)[number];
const isPageSize = (value: unknown): value is PageSize => (PAGE_SIZES as readonly unknown[]).includes(value);

export interface ListLayout {
  columns: readonly ShownColumn[];
  pageSize: PageSize;
}
const DEFAULT_LAYOUT: ListLayout = { columns: DEFAULT_COLUMNS, pageSize: 25 };

/**
 * The columns (and page size, D12) this person chose in this browser. Only their codes (and field ids) are
 * stored; a field that is gone or closed to him is simply not offered. Storage may be blocked.
 */
export function loadLayout(who: string | undefined): ListLayout {
  try {
    const stored = JSON.parse(window.localStorage.getItem(columnsKey(who)) ?? 'null') as { columns?: unknown; pageSize?: unknown } | null;
    return {
      columns: Array.isArray(stored?.columns) ? [...new Set(stored.columns.filter(isColumn))] : DEFAULT_COLUMNS,
      pageSize: isPageSize(stored?.pageSize) ? stored.pageSize : DEFAULT_LAYOUT.pageSize,
    };
  } catch {
    return DEFAULT_LAYOUT;
  }
}
export const loadColumns = (who: string | undefined) => loadLayout(who).columns;

export function saveLayout(who: string | undefined, layout: ListLayout): void {
  try {
    window.localStorage.setItem(columnsKey(who), JSON.stringify(layout.pageSize === DEFAULT_LAYOUT.pageSize ? { columns: layout.columns } : layout));
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}
export const saveColumns = (who: string | undefined, columns: readonly ShownColumn[]) => saveLayout(who, { columns, pageSize: loadLayout(who).pageSize });
